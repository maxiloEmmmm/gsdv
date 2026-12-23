//! The overview page in the center of the TUI NMK view: tabs per NS, the timeline (one row per
//! piece of work, bars in eighths of a cell, the now line, what waiting rows want and the next
//! steps right of it) and the strip of the selected row. The model, the axis and the words are
//! core's ([`gsdv_core::nmk_overview`]); this pane owns tab, window, selection and scrolling and
//! returns what a key or click opens.
use super::nmk_overview_cells::{Ink, Strip};
use super::nmk_side::{BG, DIM, FG, HEAD, SELECTED};
use super::*;
use gsdv_core::nmk_overview::{
    Axis, Group, Link, NsOverview, Overview, PageState, WorkRow, clock, words,
};
use gsdv_core::nmk_read::Phase;
use gsdv_core::nmk_view::NmkAction;
use std::sync::Arc;

/// Background of the selected row.
const ROW: Ink = (24, 36, 58);
/// Bar of a step not started, and of work that waits for other work.
const GRAY: Ink = (71, 85, 105);
/// The now line.
const NOW: Ink = (226, 232, 240);
/// The rule under the axis.
const RULE: Ink = (51, 65, 85);
/// Cells between two times on the axis, e.g. "21:30" and room.
const TICK: f64 = 9.0;

/// The bar color of a phase, e.g. Dev -> the primary blue.
fn color(phase: Phase) -> Ink {
    match phase {
        Phase::Dev => (59, 130, 246),
        Phase::Verify => (147, 197, 253),
        Phase::Land => (34, 160, 90),
        Phase::You => (245, 158, 11),
        Phase::Stuck => (220, 50, 50),
        Phase::Wait => GRAY,
    }
}

/// `ink` with a share of `other` in it, e.g. ((255, 255, 255), black, 0.5) -> (128, 128, 128).
fn mix(ink: Ink, other: Ink, share: f64) -> Ink {
    let part = |a: u8, b: u8| (f64::from(a) * (1.0 - share) + f64::from(b) * share).round() as u8;
    (
        part(ink.0, other.0),
        part(ink.1, other.1),
        part(ink.2, other.2),
    )
}

/// The color of a word on a bar of `phase`, readable on it, e.g. Verify -> dark.
fn on_bar(phase: Phase) -> Ink {
    match phase {
        Phase::Verify | Phase::You => (15, 23, 42),
        _ => (255, 255, 255),
    }
}

/// The color of a phase's words on the page, e.g. Stuck -> a red readable on the background.
fn ink(phase: Phase) -> Ink {
    match phase {
        Phase::Dev => (96, 165, 250),
        Phase::Stuck => (248, 113, 113),
        Phase::Wait => DIM,
        other => color(other),
    }
}

/// What a click on a painted part does, e.g. Open(Answer("d7")).
#[derive(Debug, Clone, PartialEq)]
enum Hit {
    /// A tab, e.g. Tab("download").
    Tab(String),
    /// A row: it is selected.
    Row(String),
    /// A waiting row's text or a link of the strip.
    Open(Link),
    /// `[-]` (out) or `[+]`.
    Zoom(bool),
    /// 「现在」: follow now again.
    Now,
    /// `[F7 Back]`.
    Close,
}

/// What the page wants done after a key or click.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Ask {
    /// Nothing outside the page.
    Nothing,
    /// An action for the runtime, e.g. Pending("d7").
    Act(NmkAction),
    /// Close the page.
    Close,
}

/// The page as this front end keeps it. Example: tab download, last 2 h, c12 selected.
#[derive(Default)]
pub(super) struct OverviewPane {
    /// Tab, window and selection.
    page: PageState,
    /// First shown row.
    scroll: usize,
    /// The keyboard moved the selection: the next paint scrolls to it.
    follow: bool,
    /// The model last painted.
    model: Arc<Overview>,
    /// Rows a page of the keyboard moves by, as last painted.
    page_rows: usize,
    /// The axis last painted, for dragging.
    axis: Option<Axis>,
    /// Painted parts and what a click on them does; later ones lie on top.
    hits: Vec<(TuiRect, Hit)>,
    /// Where the page was painted; empty while it does not show.
    pub rect: TuiRect,
    /// The plot, where a drag moves time.
    plot: TuiRect,
    /// The column a drag last stood at.
    drag: Option<u16>,
    /// When the page looks different though nothing happened; None while nothing on it grows.
    pub due: Option<Instant>,
}

/// Shorten `text` to `width` cells, e.g. ("断点续传协议", 8) -> "断点续…".
pub(super) fn shorten(text: &str, width: usize) -> String {
    if termframe::text::display_width(text) <= width {
        return text.to_owned();
    }
    let kept = termframe::text::clip_text_to(text, width.saturating_sub(1));
    format!("{}…", kept.trim_end())
}

impl OverviewPane {
    /// The page opens: on its last tab, at first on `ns`. Example: open("download").
    pub(super) fn open(&mut self, ns: &str) {
        self.page.open(ns);
        self.follow = true;
    }

    /// Paint the page into `area`. Example: 133 x 44 cells -> tabs, axis, rows, strip.
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        model: Arc<Overview>,
        focused: bool,
        language: AppLanguage,
    ) {
        self.model = model.clone();
        self.rect = area;
        self.hits.clear();
        self.due = None;
        if area.width < 20 || area.height < 4 {
            return;
        }
        termframe::frame::fill(
            frame,
            area,
            termframe::Style::new().bg(termframe::Rgb(BG.0, BG.1, BG.2)),
        );
        let Some(ns) = self.page.ns(&model) else {
            return;
        };
        self.tabs(frame, area, ns, language);
        let now = gsdv_core::file_sink::now_ms();
        let body = TuiRect::new(area.x, area.y + 2, area.width, area.height - 2);
        if ns.rows.is_empty() {
            let note = i18n::text(language, "Nothing to do yet");
            styled_overlay_text(frame, body.y, body.x + 1, note, DIM, BG, false);
            return;
        }
        let strip = self.strip(frame, area, ns, now, language);
        // One line for the keys while they work here.
        let keys = u16::from(focused);
        let height = body.height.saturating_sub(strip + keys);
        let body = TuiRect::new(body.x, body.y, body.width, height);
        // As wide as the longest title, within a quarter of the page.
        let longest = ns
            .rows
            .iter()
            .map(|row| termframe::text::display_width(&row.title))
            .max()
            .unwrap_or(0) as u16;
        let title = (longest + 3).clamp(15, (area.width / 4).clamp(15, 34));
        let plot = TuiRect::new(area.x + title, body.y, area.width - title - 1, body.height);
        let axis = self
            .page
            .window
            .axis(f64::from(plot.x), f64::from(plot.width), now);
        self.timeline(frame, body, plot, &axis, ns, language);
        if focused {
            let y = body.bottom();
            self.keys(frame, TuiRect::new(area.x, y, area.width, 1), language);
        }
        self.plot = plot;
        if ns.live() {
            let mut wait = axis.next_change(1.0 / 8.0);
            // The strip counts seconds in a phase's first minute.
            let young = |row: &WorkRow| {
                let last = row.bars.last();
                last.is_some_and(|bar| bar.to.is_none() && now.saturating_sub(bar.from) < 60_000)
            };
            if self.page.row(ns).is_some_and(young) {
                wait = Duration::from_secs(1);
            }
            self.due = Some(Instant::now() + wait);
        }
        self.axis = Some(axis);
    }

    /// The page's title, then every NS with its orange and red counts, scrolled so that the shown
    /// one is seen; right of them the finished steps and 「Back」. Example: " Overview   Main
    /// ▌download ●1 ●1▐  12/18 [F7 Back]".
    fn tabs(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        shown: &NsOverview,
        language: AppLanguage,
    ) {
        let back = format!("[F7 {}]", i18n::text(language, "Back"));
        let back_width = termframe::text::display_width(&back) as u16;
        let progress = format!("{}/{}", shown.done, shown.steps);
        let right = back_width + progress.len() as u16 + 3;
        let title = i18n::text(language, "Overview");
        styled_overlay_text(frame, area.y, area.x + 1, title, HEAD, BG, true);
        let left = area.x + termframe::text::display_width(title) as u16 + 3;
        let width = usize::from(area.right().saturating_sub(left + right));
        let mut strip = Strip::new(width, BG);
        let size = |ns: &NsOverview| {
            let counts = [ns.you, ns.stuck].into_iter().filter(|count| *count > 0);
            let counts: usize = counts.map(|count| 2 + count.to_string().len()).sum();
            termframe::text::display_width(&ns.label) + 2 + counts
        };
        let all = &self.model.clone().ns;
        let at = all.iter().position(|ns| ns.id == shown.id).unwrap_or(0);
        // The first tab from which the shown one still fits, with a mark for those left out.
        let mut first = 0;
        while first < at && all[first..=at].iter().map(|ns| size(ns) + 1).sum::<usize>() + 4 > width
        {
            first += 1;
        }
        let mut x = 0;
        if first > 0 {
            x = strip.text(0, "‹ ", DIM, None, false);
        }
        for (offset, ns) in all.iter().enumerate().skip(first) {
            let wide = size(ns);
            if x + wide + 2 > width && offset > at {
                strip.text(x, "›", DIM, None, false);
                break;
            }
            let on = ns.id == shown.id;
            let bg = if on { SELECTED } else { BG };
            let from = x;
            strip.fill(x, (x + wide).min(width), bg);
            x = strip.text(x + 1, &ns.label, if on { FG } else { DIM }, None, on);
            for (count, phase) in [(ns.you, Phase::You), (ns.stuck, Phase::Stuck)] {
                if count > 0 {
                    x = strip.text(x + 1, &format!("●{count}"), ink(phase), None, true);
                }
            }
            x = from + wide + 1;
            let rect = TuiRect::new(left + from as u16, area.y, wide as u16, 1);
            self.hits.push((rect, Hit::Tab(ns.id.clone())));
        }
        strip.paint(frame, left, area.y);
        let at = area.right().saturating_sub(right) + 1;
        styled_overlay_text(frame, area.y, at, &progress, DIM, BG, false);
        let at = area.right().saturating_sub(back_width + 1);
        styled_overlay_text(frame, area.y, at, &back, HEAD, BG, false);
        self.hits
            .push((TuiRect::new(at, area.y, back_width, 1), Hit::Close));
    }

    /// The axis line and its rule, then the rows. Example: "[-] 2h [+]  21:00  21:30  21:57",
    /// "c12 重名处理  ███ 开发 ███▌▌███ 开发 ██▌等你│ 等你：覆盖还是改名？".
    fn timeline(
        &mut self,
        frame: &mut [RenderLine],
        body: TuiRect,
        plot: TuiRect,
        axis: &Axis,
        ns: &NsOverview,
        language: AppLanguage,
    ) {
        if body.height < 3 {
            return;
        }
        self.axis_line(frame, body, plot, axis, language);
        let (rows, earlier) = ns.shown(axis.from());
        let space = usize::from(body.height - 2);
        let total = rows.len() + usize::from(earlier > 0);
        // An empty line between the rows while everything fits that way.
        let pitch = if total * 2 <= space + 1 { 2 } else { 1 };
        let fits = space.div_ceil(pitch);
        self.page_rows = fits.max(2) - 1;
        let selected = self
            .page
            .selected
            .as_ref()
            .and_then(|key| rows.iter().position(|row| row.key == *key));
        if std::mem::take(&mut self.follow)
            && let Some(at) = selected
        {
            self.scroll = self.scroll.clamp((at + 1).saturating_sub(fits), at);
        }
        self.scroll = self.scroll.min(total.saturating_sub(fits));
        let now_cell = (axis.now_x - axis.left).floor();
        let now_cell = (now_cell >= 0.0 && now_cell < axis.width).then_some(now_cell as usize);
        let columns = ns.rows.iter().filter_map(|row| row.column).max();
        for line in 0..space {
            let y = body.y + 2 + line as u16;
            let mut strip = Strip::new(usize::from(plot.width), BG);
            let row = (line % pitch == 0)
                .then(|| rows.get(self.scroll + line / pitch))
                .flatten();
            if let Some(row) = row {
                let on = selected == Some(self.scroll + line / pitch);
                let bg = if on { ROW } else { BG };
                strip.fill(0, usize::from(plot.width), bg);
                let title_width = usize::from(plot.x - body.x);
                let mut title = Strip::new(title_width, bg);
                let fg = if row.group == Group::Done { DIM } else { FG };
                title.text(1, &shorten(&row.title, title_width - 2), fg, None, on);
                title.paint(frame, body.x, y);
                let whole = TuiRect::new(body.x, y, body.width, 1);
                self.hits.push((whole, Hit::Row(row.key.clone())));
                self.row(
                    &mut strip,
                    plot,
                    y,
                    axis,
                    row,
                    (columns.unwrap_or(0), now_cell),
                    // Without lines between them, every other row is a shade darker.
                    pitch == 1 && (self.scroll + line) % 2 == 1,
                    language,
                );
            }
            // The now line ends with the rows.
            if let Some(cell) = now_cell.filter(|_| self.scroll + line / pitch < rows.len()) {
                strip.glyph(cell, '│', NOW);
            }
            strip.paint(frame, plot.x, y);
            if line % pitch == 0 && self.scroll + line / pitch == rows.len() && earlier > 0 {
                let text = i18n::text_with_arg(
                    language,
                    "{count} finished earlier",
                    "{count}",
                    earlier.to_string(),
                );
                styled_overlay_text(frame, y, body.x + 1, &text, DIM, BG, false);
            }
        }
        if total > fits {
            let last = (self.scroll + fits).min(total);
            let text = format!(" {}-{last}/{total} ", self.scroll + 1);
            let x = body.right().saturating_sub(text.len() as u16 + 1);
            styled_overlay_text(frame, body.y + 1, x, &text, DIM, BG, false);
        }
    }

    /// Zoom, local times and the clock of now, over a rule. Example: "[-] 2h [+]" | "21:00 …
    /// 21:57" | "■开发 ■验证 ■合入".
    fn axis_line(
        &mut self,
        frame: &mut [RenderLine],
        body: TuiRect,
        plot: TuiRect,
        axis: &Axis,
        language: AppLanguage,
    ) {
        let mut x = body.x + 1;
        let label = format!(" {} ", self.page.window.label());
        for (text, hit) in [
            ("[-]", Some(Hit::Zoom(true))),
            (label.as_str(), None),
            ("[+]", Some(Hit::Zoom(false))),
        ] {
            let fg = if hit.is_some() { HEAD } else { FG };
            styled_overlay_text(frame, body.y, x, text, fg, BG, false);
            if let Some(hit) = hit {
                self.hits.push((TuiRect::new(x, body.y, 3, 1), hit));
            }
            x += text.len() as u16;
        }
        let width = usize::from(plot.width);
        let mut line = Strip::new(width, BG);
        let mut rule = Strip::new(width, BG);
        for cell in 0..width {
            rule.glyph(cell, '─', RULE);
        }
        let now = axis.now_x - axis.left;
        let shown = now >= 0.0 && now < axis.width;
        for (label, x) in axis.ticks(TICK) {
            let cell = (x - axis.left).round().max(0.0) as usize;
            // The clock of now has the last word near its line.
            if !shown || (cell + label.len() + 3) as f64 <= now {
                line.text(cell, &label, DIM, None, false);
                rule.glyph(cell, '┴', RULE);
            }
        }
        if shown {
            let cell = now as usize;
            rule.glyph(cell, '┼', NOW);
            let end = line.text(cell.saturating_sub(2), &clock(axis.now), NOW, None, true);
            let phases = [Phase::Dev, Phase::Verify, Phase::Land];
            let wide: usize = phases
                .iter()
                .map(|phase| 3 + termframe::text::display_width(words::phase(*phase, language)))
                .sum();
            if end + 2 + wide <= width {
                let mut x = width - wide;
                for phase in phases {
                    x = line.text(x + 1, "■", color(phase), None, false);
                    x = line.text(x, words::phase(phase, language), DIM, None, false) + 1;
                }
            }
        }
        line.paint(frame, plot.x, body.y);
        rule.paint(frame, plot.x, body.y + 1);
        if !self.page.window.live() {
            let text = format!("[0 {}]", i18n::text(language, "now"));
            let wide = termframe::text::display_width(&text) as u16;
            let at = TuiRect::new(body.right().saturating_sub(wide + 1), body.y, wide, 1);
            styled_overlay_text(frame, at.y, at.x, &text, HEAD, BG, true);
            self.hits.push((at, Hit::Now));
        }
    }

    /// One row's bars, the next step's gray bar and the text after them. `next` is the last
    /// column any step stands in and the now line's cell.
    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        strip: &mut Strip,
        plot: TuiRect,
        y: u16,
        axis: &Axis,
        row: &WorkRow,
        (columns, now_cell): (usize, Option<usize>),
        darker: bool,
        language: AppLanguage,
    ) {
        let shade = |ink: Ink| if darker { mix(ink, BG, 0.16) } else { ink };
        strip.bars(row.bars.iter().map(|bar| {
            let from = axis.x(bar.from) - axis.left;
            // A phase of seconds still leaves a mark.
            let to = (axis.x(bar.to.unwrap_or(axis.now)) - axis.left).max(from + 1.0 / 8.0);
            (from, to, shade(color(bar.phase)))
        }));
        for bar in &row.bars {
            let from = (axis.x(bar.from) - axis.left).max(0.0).ceil() as usize;
            let to = (axis.x(bar.to.unwrap_or(axis.now)) - axis.left).min(axis.width);
            let word = words::phase(bar.phase, language);
            let wide = termframe::text::display_width(word);
            if to > 0.0 && from + wide + 3 <= to as usize {
                strip.text(from + 1, word, on_bar(bar.phase), None, false);
            }
        }
        let Some(now) = now_cell else {
            return;
        };
        // The cell of the now line shows what is going on, however short it is at this zoom.
        if let Some(bar) = row.bars.last().filter(|bar| bar.to.is_none()) {
            strip.fill(now, now + 1, shade(color(bar.phase)));
        }
        let width = usize::from(plot.width);
        let mut x = now + 2;
        let phase = match row.group {
            Group::You => Phase::You,
            Group::Stuck => Phase::Stuck,
            _ => Phase::Wait,
        };
        if let Some(column) = row.column {
            // Equal bars, narrower the more columns there are, so that words still fit behind.
            let room = width.saturating_sub(x + 18);
            let each = (room / (columns + 1)).clamp(3, 10);
            let column = column.min(room.saturating_sub(each) / each);
            x += column * each;
            strip.bars([(x as f64, (x + each - 1) as f64, shade(GRAY))]);
            x += each;
        }
        if row.text.is_empty() || x + 2 >= width {
            return;
        }
        let text = shorten(&row.text, width - x);
        let end = strip.text(x, &text, ink(phase), None, phase == Phase::You);
        if let Some(question) = &row.question {
            let rect = TuiRect::new(plot.x + x as u16, y, (end - x) as u16, 1);
            self.hits
                .push((rect, Hit::Open(Link::Answer(question.clone()))));
        }
    }

    /// The strip of the selected row at the bottom: a rule, its title, M and time with the links,
    /// then its story. Returns its height, 0 when nothing is selected. Example: "c12 重名处理 · m1 ·
    /// 1h10m   [Enter 回答] [d 文档] [t 对话]", "开发 32m → 验证 3m 没过：用例「重名」 → …".
    fn strip(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        ns: &NsOverview,
        now: u64,
        language: AppLanguage,
    ) -> u16 {
        let Some(row) = self.page.row(ns) else {
            return 0;
        };
        let width = usize::from(area.width.saturating_sub(2));
        // The story in lines: parts wrap as words do, the last one says everything.
        let mut lines: Vec<Vec<(String, Ink)>> = vec![Vec::new()];
        let mut used = 0;
        for (at, part) in row.story(now, language).into_iter().enumerate() {
            let fg = part.phase.map_or(FG, ink);
            let lead = if at > 0 { " → " } else { "" };
            let wide =
                termframe::text::display_width(&part.text) + termframe::text::display_width(lead);
            if used > 0 && used + wide > width {
                lines.push(Vec::new());
                used = 0;
            }
            // On a new line the arrow comes first.
            let lead = if used > 0 { lead } else { lead.trim_start() };
            lines.last_mut().unwrap().push((lead.to_owned(), DIM));
            used += termframe::text::display_width(lead);
            let mut chunks =
                termframe::text::wrap_display_text(&part.text, (width - 2) as u16).into_iter();
            if let Some(chunk) = chunks.next() {
                used += termframe::text::display_width(&chunk);
                lines.last_mut().unwrap().push((chunk, fg));
            }
            for chunk in chunks {
                used = termframe::text::display_width(&chunk);
                lines.push(vec![(chunk, fg)]);
            }
        }
        lines.truncate(usize::from(area.height / 3).clamp(1, 4));
        let height = lines.len() as u16 + 2;
        let y = area.bottom().saturating_sub(height);
        let rule = "─".repeat(usize::from(area.width));
        styled_overlay_text(frame, y, area.x, &rule, RULE, BG, false);
        let mut head = Strip::new(width, BG);
        let links = row.links();
        let mut right = width;
        for (at, link) in links.iter().enumerate().rev() {
            let key = match (at, link) {
                (0, _) => "Enter",
                (_, Link::Terminal(_)) => "t",
                _ => "d",
            };
            let text = format!("[{key} {}]", i18n::text(language, link.name()));
            let wide = termframe::text::display_width(&text);
            right = right.saturating_sub(wide + 1);
            head.text(right, &text, HEAD, None, false);
            let rect = TuiRect::new(area.x + 1 + right as u16, y + 1, wide as u16, 1);
            self.hits.push((rect, Hit::Open(link.clone())));
        }
        let title = shorten(&row.head(now), right.saturating_sub(1));
        head.text(0, &title, FG, None, true);
        head.paint(frame, area.x + 1, y + 1);
        for (at, parts) in lines.iter().enumerate() {
            let mut x = area.x + 1;
            for (text, fg) in parts {
                styled_overlay_text(frame, y + 2 + at as u16, x, text, *fg, BG, false);
                x += termframe::text::display_width(text) as u16;
            }
        }
        height
    }

    /// The keys that work here, dimmed. Example: "↑↓ Row  Enter Open  ←→ Time  +- Zoom  [ ] NS".
    fn keys(&self, frame: &mut [RenderLine], line: TuiRect, language: AppLanguage) {
        let text = i18n::text(
            language,
            "↑↓ Row   Enter Open   ←→ Time   +- Zoom   0 Now   [ ] NS   Tab List",
        );
        let text = shorten(text, usize::from(line.width.saturating_sub(2)));
        styled_overlay_text(frame, line.y, line.x + 1, &text, GRAY, BG, false);
    }

    /// The rows a key walks, in their order on the page.
    fn walk(&self) -> Vec<String> {
        let from = self.axis.map_or(0, |axis| axis.from());
        self.page.ns(&self.model).map_or_else(Vec::new, |ns| {
            let (rows, _) = ns.shown(from);
            rows.iter().map(|row| row.key.clone()).collect()
        })
    }

    /// Move the selection. Example: PageDown with 20 rows shown -> 19 rows down.
    fn step(&mut self, code: KeyCode) {
        let rows = self.walk();
        let at = self
            .page
            .selected
            .as_ref()
            .and_then(|key| rows.iter().position(|row| row == key));
        let last = rows.len().saturating_sub(1);
        let next = match (code, at) {
            (KeyCode::Home, _) => 0,
            (KeyCode::End, _) => last,
            (_, None) => self.scroll.min(last),
            (KeyCode::Up, Some(at)) => at.saturating_sub(1),
            (KeyCode::Down, Some(at)) => at + 1,
            (KeyCode::PageUp, Some(at)) => at.saturating_sub(self.page_rows),
            (_, Some(at)) => at + self.page_rows,
        };
        self.page.selected = rows.get(next.min(last)).cloned();
        self.follow = true;
    }

    /// Move the window by a quarter of what it shows, or by `cells` of a drag. Example: Left in
    /// the 2 h window -> 30 min back.
    fn pan(&mut self, cells: Option<i32>, back: bool) {
        let now = gsdv_core::file_sink::now_ms();
        let oldest = self.page.ns(&self.model).map_or(now, |ns| ns.oldest(now));
        let by = match (cells, self.axis) {
            (Some(cells), Some(axis)) => (f64::from(cells) / axis.per_ms) as i64,
            _ => {
                let quarter = (self.page.window.span() / 4) as i64;
                if back { quarter } else { -quarter }
            }
        };
        self.page.window.pan(by, now, oldest);
    }

    /// The link `pick` finds on the selected row as something to do. Example: the first of c12
    /// with d7 pending -> Act(Pending("d7")); nothing selected -> Nothing.
    fn link(&self, pick: impl Fn(&Link) -> bool) -> Ask {
        let ns = self.page.ns(&self.model);
        let row = ns.and_then(|ns| self.page.row(ns));
        row.and_then(|row| row.links().into_iter().find(pick))
            .map_or(Ask::Nothing, |link| Ask::Act(link.action()))
    }

    /// A key while the page has the keyboard. Example: Down, Enter on c12 -> Act(Pending("d7")).
    pub(super) fn key(&mut self, code: KeyCode) -> Ask {
        match code {
            KeyCode::Up
            | KeyCode::Down
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Home
            | KeyCode::End => self.step(code),
            KeyCode::Left => self.pan(None, true),
            KeyCode::Right => self.pan(None, false),
            KeyCode::Char('+' | '=') => self.page.window.zoom(false),
            KeyCode::Char('-') => self.page.window.zoom(true),
            KeyCode::Char('0') => self.page.window.follow(),
            KeyCode::Char('[') => self.turn(-1),
            KeyCode::Char(']') => self.turn(1),
            KeyCode::Esc => self.page.selected = None,
            KeyCode::Enter => return self.link(|_| true),
            KeyCode::Char('d') => return self.link(|link| matches!(link, Link::Document(_))),
            KeyCode::Char('t') => return self.link(|link| matches!(link, Link::Terminal(_))),
            _ => {}
        }
        Ask::Nothing
    }

    /// The tab `by` places further, from its top. Example: turn(1) on Main -> download.
    fn turn(&mut self, by: isize) {
        self.page.turn(&self.model, by);
        self.scroll = 0;
    }

    /// The pointer over the page: a click selects, opens or switches; a drag over the plot moves
    /// time, the wheel the rows (Shift: time, Ctrl: zoom). Example: a click on "等你：…" of c12 ->
    /// Act(Pending("d7")).
    pub(super) fn mouse(&mut self, event: MouseEvent) -> Ask {
        let (x, y) = (event.column, event.row);
        match event.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = event.kind == MouseEventKind::ScrollUp;
                if event.modifiers.contains(KeyModifiers::CONTROL) {
                    self.page.window.zoom(!up);
                } else if event.modifiers.contains(KeyModifiers::SHIFT) {
                    self.pan(None, up);
                } else {
                    let by = if up { -3 } else { 3 };
                    self.scroll = self.scroll.saturating_add_signed(by);
                }
            }
            MouseEventKind::ScrollLeft => self.pan(None, true),
            MouseEventKind::ScrollRight => self.pan(None, false),
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(from) = self.drag {
                    self.pan(Some(i32::from(x) - i32::from(from)), true);
                    self.drag = Some(x);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                self.drag = self.plot.contains(x, y).then_some(x);
                let hit = self.hits.iter().rev();
                let hit = hit.clone().find(|(rect, _)| rect.contains(x, y));
                match hit.map(|(_, hit)| hit.clone()) {
                    Some(Hit::Tab(ns)) => {
                        self.page.choose(&ns);
                        self.scroll = 0;
                    }
                    Some(Hit::Row(key)) => self.page.selected = Some(key),
                    Some(Hit::Open(link)) => return Ask::Act(link.action()),
                    Some(Hit::Zoom(out)) => self.page.window.zoom(out),
                    Some(Hit::Now) => self.page.window.follow(),
                    Some(Hit::Close) => return Ask::Close,
                    None => {}
                }
            }
            MouseEventKind::Up(_) => self.drag = None,
            _ => {}
        }
        Ask::Nothing
    }
}
