//! The left part of the TUI NMK view (docs/nmk-v2.md §7): the workspace pause with 「确认恢复」, the
//! NS as horizontal tabs, the shown NS's vertical tabs N / M / 文档 / 机器 with the tab's rows, and below
//! the global 待确认 list grouped by NS and the document change feed. Painting only: it returns what
//! each part does when clicked ([`Hit`]); the view applies it. The keyboard's way through it is
//! [`nmk_paging`].
use super::nmk_overview::shorten;
use super::nmk_paging::Rows;
use super::*;
use gsdv_core::ago::ago;
use gsdv_core::data::WorkspaceActivity;
use gsdv_core::nmk_machines::{MachineLine, Machines, Taken};
use gsdv_core::nmk_model::NmkFolds;
use gsdv_core::nmk_read::Flight;
use gsdv_core::nmk_read::Live;
use gsdv_core::nmk_view::{DocKind, NmkView, NsLines, NsView, QuestionView, Shown, Tint};

/// Page background, e.g. behind every row.
pub(super) const BG: (u8, u8, u8) = (11, 16, 22);
/// Normal text.
pub(super) const FG: (u8, u8, u8) = (216, 225, 237);
/// Secondary text, e.g. a parked N.
pub(super) const DIM: (u8, u8, u8) = (151, 166, 184);
/// Section headers.
pub(super) const HEAD: (u8, u8, u8) = (147, 197, 253);
/// Background of the selected row or tab.
pub(super) const SELECTED: (u8, u8, u8) = (30, 58, 138);
/// Background of the row under the keyboard cursor.
const CURSOR_BG: (u8, u8, u8) = (45, 55, 72);
/// Cells of a title in tab N that the words at the right edge leave, e.g. "只写改动".
const TITLE_KEEP: usize = 8;
/// Background of a closed row that hides the open agent's, behind its [`HIDES`].
const HIDES_BG: (u8, u8, u8) = (20, 34, 66);
/// The title of the open agent's row.
const BRIGHT: (u8, u8, u8) = (255, 255, 255);
/// The bar beside what has the open agent out of sight: a closed row, the tab of another NS.
const HIDES_INK: (u8, u8, u8) = (96, 165, 250);
/// The workspace pause.
const RED: (u8, u8, u8) = (248, 113, 113);
/// Marks: 停摆, 疑似空转, 有在途变更没人做.
const AMBER: (u8, u8, u8) = (251, 191, 36);
/// An idle process.
const GREEN: (u8, u8, u8) = (74, 222, 128);
/// What stands before the NS tabs.
const NS_LEAD: &str = "NS: ";
/// Cells at the right end of the NS tabs for how many are hidden, e.g. " ▾12".
const NS_MORE: u16 = 4;
/// Marks the NS or tab under the keyboard cursor: the shown one is highlighted either way.
const CURSOR: &str = "›";
/// The bar in [`HIDES_INK`].
const HIDES: &str = "▎";

/// The tabs of an NS, top first.
pub(super) const TABS: [Tab; 4] = [Tab::N, Tab::M, Tab::Documents, Tab::Machines];

pub(super) use gsdv_core::nmk_model::NsTab as Tab;

/// What a click on a painted row does, e.g. Pending("d1").
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Hit {
    /// An NS tab: its tabs show and its main dialogue opens, e.g. Ns("main").
    Ns(String),
    /// `▾4` (true) or `▴3` beside the NS tabs: they scroll a line.
    MoreNs(bool),
    /// `⋯` of an agent's row or its open terminal: its menu (mouse; `m` with the keyboard), e.g.
    /// Menu("m1").
    Menu(String),
    /// A tab of the shown NS.
    Tab(Tab),
    /// `>_` of an N or M: its terminal opens, e.g. Agent("n1").
    Agent(String),
    /// `>_` of a document or step of tab N without an N yet: its N is created and opens, e.g.
    /// Node("shop#p1/t1").
    Node(String),
    /// The fold mark of a tree node, by spec ID (mouse only), or the box 「显示已完成」, e.g. Fold("shop#p1").
    Fold(String),
    /// The text of a document or step, in tab N as in 文档: it opens in a panel, no agent starts and
    /// the center stays, e.g. Doc("shop#p1/t1").
    Doc(String),
    /// A file of a `docs/` folder: it shows in a panel, e.g. File("app/gsdv-spec/docs/a.md").
    File(std::path::PathBuf),
    /// A reference in the revision shown, e.g. {link: "docs/a.md"}.
    Reference {
        /// The file the revision is of.
        document: Option<std::path::PathBuf>,
        /// What it refers to.
        link: String,
    },
    /// The other document of a repository shown as one with its only project, in the center where
    /// this one is edited, e.g. EditDoc("shop#p1").
    EditDoc(String),
    /// A 待确认 item: the click flow, e.g. Pending("d1").
    Pending(String),
    /// A 文档变更 row: its commit's revision opens in the center, e.g. Revision(17).
    Revision(u64),
    /// 「F7 返回」 of the center: what F7 does.
    Back,
    /// 「确认恢复」 of the workspace pause.
    Resume,
}

/// The left part's own state: which NS and tab show, scrolling and the keyboard cursor; the folds
/// are the workspace's ([`NmkFolds`]). Example: NS "main", tab Documents.
#[derive(Default)]
pub(super) struct Side {
    /// NS whose tabs show, e.g. "main"; empty picks the first.
    pub ns: String,
    /// Which line of NS tabs shows beside the chosen one's, when they take more than two.
    pub ns_scroll: usize,
    /// The shown tab.
    pub tab: Tab,
    /// The machines as last read, while the tab 「机器」 shows.
    pub machines: Arc<Machines>,
    /// The agent whose row has been scrolled into view since the center shows it, e.g. "n3".
    pub revealed: Option<String>,
    /// First shown line of the tab's rows.
    pub tab_scroll: usize,
    /// First shown line of the 待确认 / 文档变更 list.
    pub list_scroll: usize,
    /// The row under the keyboard cursor, e.g. Some(Ns("main")).
    pub cursor: Option<Hit>,
    /// The keyboard moved the cursor: the next paint scrolls to it (the wheel scrolls freely).
    pub follow: bool,
    /// What Up and Down walk, scrolled out rows too, in screen order, as last painted: 「确认恢复」,
    /// the chosen NS, the rows of the tab, the lower list.
    pub order: Vec<Hit>,
    /// Every row of the shown tab as last painted.
    pub tab_rows: Rows,
    /// Every row of the 待确认 / 文档变更 list as last painted.
    pub list_rows: Rows,
    /// Painted NS tabs (for wheel scrolling).
    pub ns_rect: TuiRect,
    /// Painted rows of the tab (for wheel scrolling).
    pub tab_rect: TuiRect,
    /// Painted rows of the 待确认 list (for wheel scrolling).
    pub list_rect: TuiRect,
}

/// One painted line of a list: text, color and what clicking it does.
struct Line {
    /// The text, e.g. "  d1 m1:k13 只导出 CSV 吗？".
    text: String,
    /// Text color.
    fg: (u8, u8, u8),
    /// The process whose glyph stands at this cell of the text, in its own color, e.g. (2, idle).
    live: Option<(u16, Live)>,
    /// Bold, e.g. a header.
    bold: bool,
    /// What a click on the line does.
    hit: Option<Hit>,
    /// A fold mark at this cell of the line, its node and whether it is open, e.g. (4, "shop#p1",
    /// true).
    fold: Option<(u16, String, bool)>,
    /// How it stands to the agent in the center.
    shown: Option<Shown>,
    /// Steps to do under a closed row, dimmed left of `mark`, e.g. "7".
    steps: String,
    /// Text at the right edge, e.g. "12 min ago", a step's "Developing".
    age: String,
    /// Its color, e.g. blue for "Developing"; dimmed at first.
    age_fg: (u8, u8, u8),
    /// Dimmed text right of `age`, the first to go when the title has no room, e.g. "Active".
    note: &'static str,
    /// Amber text left of `age`, the last to go when the title has no room, e.g. "No M".
    mark: &'static str,
    /// The agent whose menu opens from a `⋯` at the right edge, e.g. Some("m1").
    menu: Option<String>,
    /// What the `>_` at the right edge does, on a row of tab N, e.g. Some(Agent("n3")).
    open: Option<Hit>,
    /// The process whose glyph stands before that `>_`; None leaves its cell empty.
    agent: Option<Live>,
    /// Cells from the start of the text that nothing at the right edge covers, e.g. 12 for a title
    /// at cell 4 of which 8 always show.
    keep: u16,
}

impl Line {
    /// A line without a click, e.g. a header. Example: plain("In flight", HEAD, true).
    fn plain(text: impl Into<String>, fg: (u8, u8, u8), bold: bool) -> Self {
        Self {
            text: text.into(),
            fg,
            live: None,
            bold,
            hit: None,
            fold: None,
            shown: None,
            steps: String::new(),
            age: String::new(),
            age_fg: DIM,
            note: "",
            mark: "",
            menu: None,
            open: None,
            agent: None,
            keep: 0,
        }
    }

    /// A clickable line. Example: hit("  d1 …", FG, Hit::Pending("d1")).
    fn hit(text: impl Into<String>, fg: (u8, u8, u8), hit: Hit) -> Self {
        Self {
            hit: Some(hit),
            ..Self::plain(text, fg, false)
        }
    }

    /// The line with how long ago `at` (Unix ms) was at its right edge. Example: c3 developing
    /// for 12 min -> "… 12 min ago"; None -> unchanged.
    fn since(mut self, at: Option<u64>, language: AppLanguage) -> Self {
        if let Some(at) = at {
            self.age = ago(language, gsdv_core::file_sink::now_ms(), at);
        }
        self
    }
}

/// Paint one line into `row` (its first line), the background filling it. Example:
/// put(f, (0, 3, 20, 1), "Main", FG, BG, true).
pub(super) fn put(
    frame: &mut [RenderLine],
    row: TuiRect,
    text: &str,
    fg: (u8, u8, u8),
    bg: (u8, u8, u8),
    bold: bool,
) {
    if row.width == 0 {
        return;
    }
    let text = termframe::text::pad_to_width(text, row.width);
    styled_overlay_text(frame, row.y, row.x, &text, fg, bg, bold);
}

/// The color of the words that say where work is, readable on every row. Example: Dev -> blue.
fn tint(tint: Tint) -> (u8, u8, u8) {
    match tint {
        Tint::Idle => (196, 181, 253),
        Tint::Need => AMBER,
        Tint::Dev => (96, 165, 250),
        Tint::Verify => (147, 197, 253),
        Tint::Land => GREEN,
        Tint::Wait => (94, 214, 224),
        Tint::Stuck => RED,
    }
}

/// A process as a glyph: ◐ at work, ? waiting for the user, ! after a failed turn, ● running,
/// ○ not running. Example: idle -> "●".
fn glyph(live: Live) -> &'static str {
    match live.activity {
        _ if !live.running => "○",
        WorkspaceActivity::Busy => "◐",
        WorkspaceActivity::Waiting => "?",
        WorkspaceActivity::Error => "!",
        WorkspaceActivity::Idle | WorkspaceActivity::Running | WorkspaceActivity::Unknown => "●",
    }
}

/// The color of a process's glyph: amber at work or waiting for the user, red after a failed
/// turn, green idle, grey not running. Example: idle -> GREEN.
fn live_color(live: Live) -> (u8, u8, u8) {
    match live.activity {
        _ if !live.running => DIM,
        WorkspaceActivity::Busy | WorkspaceActivity::Waiting => AMBER,
        WorkspaceActivity::Error => RED,
        WorkspaceActivity::Idle | WorkspaceActivity::Running | WorkspaceActivity::Unknown => GREEN,
    }
}

/// Paint the glyph of a process over its place in a painted line. Example: idle at (3, 5) -> a
/// green "●" there.
fn put_live(
    frame: &mut [RenderLine],
    (x, y): (u16, u16),
    live: Live,
    bg: (u8, u8, u8),
    bold: bool,
) {
    let at = TuiRect::new(x, y, 1, 1);
    put(frame, at, glyph(live), live_color(live), bg, bold);
}

/// Paint the left part into `area` and return what is clickable. Example: Main with tab N ->
/// [(tab, Ns("main")), (tab, Tab(N)), …, (row, Pending("d1"))].
pub(super) fn draw(
    frame: &mut [RenderLine],
    area: TuiRect,
    model: &NmkView,
    (side, folds): (&mut Side, &NmkFolds),
    language: AppLanguage,
) -> Vec<(TuiRect, Hit)> {
    let mut hits = Vec::new();
    if area.is_empty() {
        return hits;
    }
    if model.ns(&side.ns).is_none() {
        side.ns = model.ns.first().map(|ns| ns.id.clone()).unwrap_or_default();
    }
    if matches!(side.cursor, None | Some(Hit::Ns(_))) {
        side.cursor = Some(Hit::Ns(side.ns.clone()));
    }
    side.order.clear();
    let mut y = area.y;
    if let Some(pause) = &model.pause {
        let text = format!("⏸ {}", pause.line(language));
        put(
            frame,
            TuiRect::new(area.x, y, area.width, 1),
            &text,
            RED,
            BG,
            true,
        );
        y += 1;
        let note = i18n::text(
            language,
            "Every M and K is stopped; nothing lands and no test starts",
        );
        put(
            frame,
            TuiRect::new(area.x, y, area.width, 1),
            &format!("  {note}"),
            DIM,
            BG,
            false,
        );
        y += 1;
        let button = format!("[{}]", i18n::text(language, "Confirm resume"));
        let width = termframe::text::display_width(&button) as u16;
        put(
            frame,
            TuiRect::new(area.x, y, area.width, 1),
            "",
            FG,
            BG,
            false,
        );
        put(
            frame,
            TuiRect::new(area.x + 2, y, width, 1),
            &button,
            FG,
            SELECTED,
            true,
        );
        hits.push((TuiRect::new(area.x + 2, y, width, 1), Hit::Resume));
        side.order.push(Hit::Resume);
        y += 1;
    }
    let left = area.bottom().saturating_sub(y);
    let top_height = (left * 3 / 5).max(6).min(left);
    let top = TuiRect::new(area.x, y, area.width, top_height);
    draw_top(frame, top, model, (side, folds), language, &mut hits);
    let rule_y = top.bottom();
    rule(frame, area, rule_y);
    let bottom = TuiRect::new(
        area.x,
        rule_y + 1,
        area.width,
        area.bottom().saturating_sub(rule_y + 1),
    );
    side.list_rect = bottom;
    let lines = bottom_lines(model, language);
    let follow = side.follow.then_some(side.cursor.as_ref()).flatten();
    paint_lines(
        frame,
        bottom,
        &lines,
        &mut side.list_scroll,
        (side.cursor.as_ref(), follow),
        &mut hits,
    );
    side.list_rows = rows_of(&lines, bottom);
    let listed = side.tab_rows.lines.iter().chain(&side.list_rows.lines);
    side.order.extend(listed.flatten().cloned());
    side.follow = false;
    hits
}

/// Paint a rule at line `y` of `area`, nothing below its end. Example: y 4 -> "─────".
fn rule(frame: &mut [RenderLine], area: TuiRect, y: u16) {
    if y < area.bottom() {
        let line = "─".repeat(usize::from(area.width));
        let row = TuiRect::new(area.x, y, area.width, 1);
        put(frame, row, &line, DIM, BG, false);
    }
}

/// The NS tabs over the shown NS's tab column and rows. Example: NS Main and download, tab M of
/// Main -> both NS, a rule, m1 with its changes.
fn draw_top(
    frame: &mut [RenderLine],
    top: TuiRect,
    model: &NmkView,
    (side, folds): (&mut Side, &NmkFolds),
    language: AppLanguage,
    hits: &mut Vec<(TuiRect, Hit)>,
) {
    let below = ns_tabs(frame, top, model, side, hits);
    side.order.push(Hit::Ns(side.ns.clone()));
    rule(frame, top, below);
    // Wide enough for the longest tab name and a space either side, e.g. " Documents ".
    let longest = TABS
        .map(|tab| termframe::text::display_width(names_of(tab, language)))
        .into_iter()
        .max()
        .unwrap_or(1) as u16;
    let tab_width = (longest + 2).min(top.width);
    let y = (below + 1).min(top.bottom());
    for (offset, y) in (y..top.bottom()).enumerate() {
        let edge = TuiRect::new(top.x + tab_width, y, 1, 1);
        put(frame, edge, "│", DIM, BG, false);
        let row = TuiRect::new(top.x, y, tab_width, 1);
        let Some(&tab) = TABS.get(offset) else {
            put(frame, row, "", FG, BG, false);
            continue;
        };
        let on = side.tab == tab;
        let cursor = side.cursor.as_ref() == Some(&Hit::Tab(tab));
        let lead = if cursor { CURSOR } else { " " };
        let text = format!("{lead}{}", names_of(tab, language));
        put(frame, row, &text, FG, if on { SELECTED } else { BG }, on);
        hits.push((row, Hit::Tab(tab)));
    }
    let Some(ns) = model.ns(&side.ns) else {
        return;
    };
    let x = top.x + tab_width + 1;
    let rows = TuiRect::new(
        x,
        y,
        top.right().saturating_sub(x),
        top.bottom().saturating_sub(y),
    );
    side.tab_rect = rows;
    // The main dialogue has no row of its own in the tabs: what it needs comes first in each.
    let width = rows.width.saturating_sub(1);
    let mut lines = note_lines(ns, &ns.main, width);
    lines.extend(match side.tab {
        Tab::N => n_lines(model, ns, folds, width, language),
        Tab::M => m_lines(model, ns, width, language),
        Tab::Documents => doc_lines(model, ns, folds, language),
        Tab::Machines => machine_lines(&side.machines, folds, width, language),
    });
    // The open agent's row, once: then the wheel is the user's.
    let center = model.center.agent();
    let own = lines.iter().position(|line| line.shown.is_some());
    if side.revealed.as_deref() != center
        && let Some(at) = own.filter(|_| rows.height > 0)
    {
        side.revealed = center.map(str::to_owned);
        scroll_to(&mut side.tab_scroll, at, usize::from(rows.height));
    }
    let follow = side.follow.then_some(side.cursor.as_ref()).flatten();
    paint_lines(
        frame,
        rows,
        &lines,
        &mut side.tab_scroll,
        (side.cursor.as_ref(), follow),
        hits,
    );
    side.tab_rows = rows_of(&lines, rows);
}

/// What the keyboard pages through of painted `lines`, e.g. [header, d1] in 14 rows -> {lines:
/// [None, Some(Pending("d1"))], folds: [None, None], height: 14}.
fn rows_of(lines: &[Line], rect: TuiRect) -> Rows {
    let fold = |line: &Line| line.fold.clone().map(|(_, node, open)| (node, open));
    Rows {
        lines: lines.iter().map(|line| line.hit.clone()).collect(),
        folds: lines.iter().map(fold).collect(),
        height: usize::from(rect.height),
    }
}

/// The amber lines of what the user has to see to on agent `id` of `ns`. Example: "m1" -> its
/// [`notes`].
fn note_lines(ns: &NsView, id: &str, width: u16) -> Vec<Line> {
    notes(ns.notes.get(id).into_iter().flatten(), width)
}

/// Notes (no git identity, 没连上, a target branch behind its remote) as amber lines, wrapped to
/// `width` so the reason and the command to run stay readable. Example: m1 without an identity,
/// width 33 -> ["   没有 git 身份：/w 没有设置", "   git 的 user.name…"]; none -> [].
fn notes<'a>(notes: impl Iterator<Item = &'a String>, width: u16) -> Vec<Line> {
    notes
        .flat_map(|note| termframe::text::wrap_display_text(note, width.saturating_sub(3)))
        .map(|text| Line::plain(format!("   {text}"), AMBER, false))
        .collect()
}

/// An open change under its M, with how long it is in its state. Example: ("   c3",
/// c3 developing by k13 for 12 min) -> "   c3 Developing ◐ k13    12 min ago", without the ◐ while
/// m1 is in no turn.
fn flight_line(lead: String, flight: &Flight, language: AppLanguage) -> Line {
    let text = format!("{lead} {} {}", flight.state.text(language), flight.k_text());
    Line::plain(
        text.trim_end(),
        if flight.unclaimed { AMBER } else { FG },
        false,
    )
    .since(flight.since, language)
}

/// A tab's name, e.g. Documents -> "Documents" (文档 in Chinese).
fn names_of(tab: Tab, language: AppLanguage) -> &'static str {
    match tab {
        Tab::N => "N",
        Tab::M => "M",
        Tab::Documents => i18n::text(language, "Documents"),
        Tab::Machines => i18n::text(language, "Machines"),
    }
}

/// An NS tab's two lines: its main dialogue's state and name, under the name its pending and open
/// change counts and marks. Example: ("● Main", "  ?2 ↻1 !").
fn ns_text(ns: &NsView, width: u16) -> [String; 2] {
    let name = shorten(&ns.label, usize::from(width.saturating_sub(4)));
    let counts = format!("?{} ↻{}", ns.pending.len(), ns.in_flight.len());
    [
        format!("{} {name}", glyph(ns.main_live)),
        format!("  {counts} {}", ns.marks()).trim_end().to_owned(),
    ]
}

/// The NS as tabs of two lines each, in up to two rows of tabs ([`NsLines`]); returns the line
/// under them. Example: Main and search -> "NS: ● Main   ○ search" over "      ?2 ↻1   ?0 ↻0".
fn ns_tabs(
    frame: &mut [RenderLine],
    top: TuiRect,
    model: &NmkView,
    side: &mut Side,
    hits: &mut Vec<(TuiRect, Hit)>,
) -> u16 {
    let lead = NS_LEAD.len() as u16;
    let room = top.width.saturating_sub(lead);
    let texts: Vec<[String; 2]> = model.ns.iter().map(|ns| ns_text(ns, room)).collect();
    let widths: Vec<u16> = texts
        .iter()
        .map(|lines| {
            let width = |line: &String| termframe::text::display_width(line) as u16;
            lines.iter().map(width).max().unwrap_or(0) + 2
        })
        .collect();
    let chosen = model.ns.iter().position(|ns| ns.id == side.ns).unwrap_or(0);
    let cells: Vec<f32> = widths.iter().map(|width| f32::from(*width)).collect();
    let shown = NsLines::new(
        &cells,
        f32::from(room),
        f32::from(NS_MORE),
        chosen,
        &mut side.ns_scroll,
    );
    let center = model.center_ns();
    let below = (top.y + 2 * shown.lines.len() as u16).min(top.bottom());
    side.ns_rect = TuiRect::new(top.x, top.y, top.width, below - top.y);
    for y in top.y..below {
        let text = if y == top.y { NS_LEAD } else { "" };
        put(
            frame,
            TuiRect::new(top.x, y, top.width, 1),
            text,
            HEAD,
            BG,
            true,
        );
    }
    for (row, line) in shown.lines.iter().enumerate() {
        let y = top.y + 2 * row as u16;
        let mut x = top.x + lead;
        for at in line.clone() {
            let (hit, on) = (Hit::Ns(model.ns[at].id.clone()), at == chosen);
            let bg = if on { SELECTED } else { BG };
            let cursor = side.cursor.as_ref() == Some(&hit);
            for (offset, text) in texts[at].iter().enumerate() {
                let y = y + offset as u16;
                if y < below {
                    let mark = if cursor && offset == 0 { CURSOR } else { " " };
                    let fg = if offset == 0 || on { FG } else { DIM };
                    let row = TuiRect::new(x, y, widths[at], 1);
                    put(
                        frame,
                        row,
                        &format!("{mark}{text}"),
                        fg,
                        bg,
                        on && offset == 0,
                    );
                    if !on && center == Some(model.ns[at].id.as_str()) {
                        let bar = TuiRect::new(x, y, 1, 1);
                        put(frame, bar, HIDES, HIDES_INK, bg, false);
                    }
                    if offset == 0 && widths[at] > 1 {
                        put_live(frame, (x + 1, y), model.ns[at].main_live, bg, on);
                    }
                }
            }
            hits.push((TuiRect::new(x, y, widths[at], (below - y).min(2)), hit));
            x += widths[at];
        }
    }
    let last = shown.lines.len().saturating_sub(1) as u16;
    for (count, mark, row, down) in [
        (shown.before, "▴", 0, false),
        (shown.after, "▾", last, true),
    ] {
        if count > 0 {
            let y = top.y + 2 * row;
            let at = TuiRect::new(top.right().saturating_sub(NS_MORE), y, NS_MORE, 1);
            if y < below {
                put(frame, at, &format!(" {mark}{count}"), HEAD, BG, false);
                hits.push((at, Hit::MoreNs(down)));
            }
        }
    }
    below
}

/// The N tab ([`NmkView::n_lines`]): the box that shows the finished and removed ones, each document with its
/// fold mark and title, at the right edge its N's state as a colored glyph and `>_`, the other N; a
/// launch failure under its N. A closed row says what is under it. Example: ["[ ] Show finished
/// (2)", "▾ shop   >_", "  ▸ 导出   7 Developing Active ● >_ ⋯"].
fn n_lines(
    model: &NmkView,
    ns: &NsView,
    folds: &NmkFolds,
    width: u16,
    language: AppLanguage,
) -> Vec<Line> {
    let rows = model.n_lines(ns, folds, language);
    if rows.is_empty() {
        return vec![Line::plain(i18n::text(language, "No N yet"), DIM, false)];
    }
    let mut lines = Vec::new();
    for row in rows {
        if let Some(ticked) = row.check {
            let text = format!("{} {}", if ticked { "[✓]" } else { "[ ]" }, row.text);
            lines.push(Line::hit(text, DIM, Hit::Fold(row.key)));
            continue;
        }
        // Every row has the columns of the fold mark and the title.
        let indent = 2 * row.depth;
        let caret = match row.fold {
            Some(true) => "▾",
            Some(false) => "▸",
            None => " ",
        };
        let agent = row.live();
        let title = termframe::text::display_width(&row.text).min(TITLE_KEEP);
        let text = format!("{:indent$}{caret} {}", "", row.text);
        let hit = match (&row.n, row.file) {
            (_, Some(file)) => Hit::File(file),
            // Its text is the document; its agent opens by the `>_`.
            _ if row.node => Hit::Doc(row.key.clone()),
            (Some(n), None) => Hit::Agent(n.id.clone()),
            // A `docs/` folder.
            (None, None) => Hit::Fold(row.key.clone()),
        };
        let running = row.n.as_ref().is_some_and(|n| n.live.running);
        // A step nobody opened stays behind the documents.
        let bright =
            !row.removed && (running || row.node && row.n.is_none() && row.state.is_none());
        let fg = match (row.no_m, bright) {
            (true, _) => AMBER,
            (false, true) => FG,
            (false, false) => DIM,
        };
        let mut line = Line::hit(text, fg, hit);
        line.agent = agent;
        line.keep = (indent + 2 + title) as u16;
        line.fold = row.fold.map(|open| (indent as u16, row.key.clone(), open));
        line.shown = row.shown;
        if row.no_m {
            line.mark = i18n::text(language, "No M");
        }
        let below = row.below.unwrap_or_default();
        if below.steps > 0 {
            line.steps = below.steps.to_string();
        }
        if row.node || row.n.is_some() {
            if row.active && !row.no_m {
                line.note = i18n::text(language, "Active");
            }
            let word = row.state.filter(|_| !row.no_m).unwrap_or_default();
            line.age_fg = below.tint.or(row.tint).map_or(DIM, tint);
            line.age = [below.progress("↻"), word]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
        }
        line.menu = row.n.as_ref().map(|n| n.id.clone());
        line.open = match (&row.n, row.node) {
            (Some(n), _) => Some(Hit::Agent(n.id.clone())),
            (None, true) => Some(Hit::Node(row.key)),
            (None, false) => None,
        };
        lines.push(line);
        let Some(n) = &row.n else {
            continue;
        };
        lines.extend(notes(model.n_notes(&n.id), width));
        if let Some(status) = model.statuses.get(&n.id) {
            lines.push(Line::plain(format!("   {status}"), DIM, false));
        }
    }
    lines
}

/// The M tab: each M with `>_`, its process, declared K, unread mail and marks, then its open
/// changes. Example: ["● m1 · alpha  >_ Running", "   K 1 · Unread 0 [Unclaimed work]",
/// "   c3 Developing k13"].
fn m_lines(model: &NmkView, ns: &NsView, width: u16, language: AppLanguage) -> Vec<Line> {
    if ns.m.is_empty() {
        return vec![Line::plain(i18n::text(language, "No M yet"), DIM, false)];
    }
    let mut lines = Vec::new();
    for m in &ns.m {
        let state = if m.live.running {
            "Running"
        } else if m.stopped_by_main {
            "Stopped"
        } else {
            "Not running"
        };
        let mut line = Line::hit(
            format!(
                "{} {} · {}  >_ {}",
                glyph(m.live),
                m.id,
                m.label,
                i18n::text(language, state)
            ),
            if m.live.running { FG } else { DIM },
            Hit::Agent(m.id.clone()),
        );
        line.live = Some((0, m.live));
        line.shown = (model.center.agent() == Some(m.id.as_str())).then_some(Shown::Here);
        line.menu = Some(m.id.clone());
        lines.push(line);
        lines.extend(note_lines(ns, &m.id, width));
        let mut info = format!(
            "   K {} · {}",
            m.ks.len(),
            i18n::text_with_arg(language, "Unread {count}", "{count}", m.unread.to_string())
        );
        let marks = [
            (m.stall, "Stalled"),
            (m.live.spinning, "Suspected spin"),
            (m.idle_unclaimed, "Unclaimed work"),
        ];
        let marked = marks.iter().any(|(on, _)| *on);
        for (on, mark) in marks {
            if on {
                info.push_str(&format!(" [{}]", i18n::text(language, mark)));
            }
        }
        lines.push(Line::plain(info, if marked { AMBER } else { DIM }, false));
        for flight in &m.flights {
            lines.push(flight_line(
                format!("   {}", flight.change),
                flight,
                language,
            ));
            if let Some(at) = &flight.at {
                let at = shorten(at, usize::from(width.saturating_sub(6)));
                lines.push(Line::plain(format!("      {at}"), DIM, false));
            }
        }
        if let Some(status) = model.statuses.get(&m.id) {
            lines.push(Line::plain(format!("   {status}"), DIM, false));
        }
    }
    lines
}

/// 文档: the NS's unfinished document tree and its `docs/` folders (folded until unfolded).
/// Example: ["▸ workspace"].
fn doc_lines(model: &NmkView, ns: &NsView, folds: &NmkFolds, language: AppLanguage) -> Vec<Line> {
    let mut lines = Vec::new();
    for doc in model.doc_lines(ns, folds) {
        let indent = "  ".repeat(doc.depth);
        let caret = match doc.fold {
            Some(true) => "▾",
            Some(false) => "▸",
            None => " ",
        };
        let at = match doc.kind {
            DocKind::Node(at) => at,
            DocKind::Folder => {
                let text = format!("{indent}{caret} {}/", doc.title);
                let mut line = Line::hit(text, DIM, Hit::Fold(doc.key.clone()));
                line.fold = doc.fold.map(|open| ((doc.depth * 2) as u16, doc.key, open));
                lines.push(line);
                continue;
            }
            DocKind::File(path) => {
                let text = format!("{indent}{caret} {}", doc.title);
                lines.push(Line::hit(text, DIM, Hit::File(path)));
                continue;
            }
        };
        let row = &model.tree[at];
        let mut text = format!(
            "{indent}{caret} {}{}",
            if row.reference { "↗ " } else { "" },
            doc.title
        );
        let open_changes = row.flights.len() + row.in_flight_below;
        if open_changes > 0 {
            text.push_str(&format!(" ↻{open_changes}"));
        }
        let no_m = row.marks_no_m(doc.fold);
        let fg = match (row.reference, no_m) {
            (true, _) => DIM,
            (false, true) => AMBER,
            (false, false) => FG,
        };
        let mut line = Line::hit(text, fg, Hit::Doc(row.node.clone()));
        if no_m {
            line.mark = i18n::text(language, "No M");
        }
        line.fold = doc.fold.map(|open| ((doc.depth * 2) as u16, doc.key, open));
        lines.push(line);
    }
    lines
}

/// 机器: each machine with how much of it is taken and who holds something there, what for and since
/// when, red once their time is over; an opened one says where it is and what each holds; then who waits
/// for one and why. Example: ["▸ lab1   ● Free", "▸ lab2
///  ◐ Partly in use", "    m1 / k4  c12 upload   12 min ago"].
fn machine_lines(
    machines: &Machines,
    folds: &NmkFolds,
    width: u16,
    language: AppLanguage,
) -> Vec<Line> {
    let wrapped = |text: &str, indent: usize, fg| -> Vec<Line> {
        let room = width.saturating_sub(indent as u16);
        let parts = termframe::text::wrap_display_text(text, room).into_iter();
        let line = |part: String| Line::plain(format!("{:indent$}{part}", ""), fg, false);
        parts.map(line).collect()
    };
    let lines = gsdv_core::nmk_machines::lines(machines, folds, language);
    let lines = lines.into_iter().flat_map(|line| match line {
        MachineLine::Say(text, problem) => wrapped(&text, 1, if problem { AMBER } else { DIM }),
        MachineLine::Machine(machine, open) => {
            let text = format!("{} {}", if open { "▾" } else { "▸" }, machine.name);
            let name = termframe::text::display_width(&text) as u16;
            let mut line = Line::hit(text, FG, Hit::Fold(machine.name.clone()));
            line.fold = Some((0, machine.name.clone(), open));
            line.keep = name;
            let taken = machine.taken;
            line.age = format!("{} {}", taken.glyph(), taken.text(language));
            line.age_fg = match taken {
                Taken::Free => GREEN,
                Taken::Partly => AMBER,
                Taken::Whole => RED,
                Taken::Off => DIM,
            };
            vec![line]
        }
        MachineLine::Holder(holder) => {
            let text = format!("    {}  {}", holder.who, holder.what);
            let fg = if holder.late { RED } else { FG };
            vec![Line::plain(text.trim_end(), fg, false).since(holder.since, language)]
        }
        MachineLine::Queue(text, stopped) => {
            vec![Line::plain(text, if stopped { AMBER } else { HEAD }, true)]
        }
        MachineLine::Wait(wait) => {
            let text = format!("  {}  {}", wait.id, wait.what);
            vec![Line::plain(text, FG, false).since(wait.since, language)]
        }
        MachineLine::Why(text) => wrapped(text, 4, DIM),
        MachineLine::About(text) => wrapped(&text, 4, DIM),
        MachineLine::Claims(text) => wrapped(&text, 6, DIM),
    });
    lines.collect()
}

/// A 待确认 row, its age at the right edge. Example: "  d1 m1:k13
/// 只导出 CSV 吗？   12 min ago".
fn question_line(question: &QuestionView, language: AppLanguage) -> Line {
    Line::hit(
        format!("  {}", question.line(language)),
        if question.talking { DIM } else { FG },
        Hit::Pending(question.id.clone()),
    )
    .since(Some(question.at), language)
}

/// The lower list: the global 待确认 grouped by NS, then the document change feed
/// (rows the user has not opened in normal text, and counted). Example: ["Pending (2)", "Main",
/// "  d1 …", "  d2 …", "Document changes · Unread 1", "  n1 导出: …"].
fn bottom_lines(model: &NmkView, language: AppLanguage) -> Vec<Line> {
    let header = i18n::text_with_arg(
        language,
        "Pending ({count})",
        "{count}",
        model.pending_total().to_string(),
    );
    let mut lines = vec![Line::plain(header, HEAD, true)];
    let mut any = false;
    for ns in model.pending_groups() {
        any = true;
        lines.push(Line::plain(ns.label.clone(), DIM, true));
        for question in &ns.pending {
            lines.push(question_line(question, language));
        }
    }
    if !any {
        lines.push(Line::plain(
            format!("  {}", i18n::text(language, "Nothing pending")),
            DIM,
            false,
        ));
    }
    let mut header = i18n::text(language, "Document changes").to_owned();
    let unread = model.unread_changes();
    if unread > 0 {
        let count = unread.to_string();
        header.push_str(" · ");
        header.push_str(&i18n::text_with_arg(
            language,
            "Unread {count}",
            "{count}",
            count,
        ));
    }
    lines.push(Line::plain(header, HEAD, true));
    for change in &model.doc_changes {
        lines.push(Line::hit(
            format!("  {}", change.line()),
            if change.read { DIM } else { FG },
            Hit::Revision(change.id),
        ));
    }
    lines
}

/// Move `scroll` just as far as line `at` needs to show in `height` lines. Example: (0, 25, 10) ->
/// 16; a line in sight -> as it was.
fn scroll_to(scroll: &mut usize, at: usize, height: usize) {
    *scroll = (*scroll).clamp((at + 1).saturating_sub(height), at);
}

/// What of a row's words fits into `room` cells beside its title: the mark first, then its state,
/// shortened when it is too long, the number of steps, the note. Example: 14 cells for "No M" and
/// "Waiting for a K" -> ["", "Waitin…", "No M", ""], the order from the right edge.
fn fit_words(line: &Line, room: u16) -> [String; 4] {
    let mut room = usize::from(room);
    let mut fit = |text: &str, least: usize| {
        let width = termframe::text::display_width(text);
        let taken = match text.is_empty() {
            true => String::new(),
            false if width < room => text.to_owned(),
            // (A cell in front parts it from what is left of it.)
            false if room > least => shorten(text, room - 1),
            false => String::new(),
        };
        if !taken.is_empty() {
            room -= termframe::text::display_width(&taken) + 1;
        }
        taken
    };
    let whole = usize::MAX;
    let mark = fit(line.mark, whole);
    let age = fit(&line.age, 4);
    let steps = fit(&line.steps, whole);
    let note = fit(line.note, whole);
    [note, age, mark, steps]
}

/// Paint `lines` into `rect` from line `scroll` (clamped, and moved so the row to follow shows)
/// and record their clicks. `cursor` is the row under the keyboard and the one to follow; its mark
/// stands in the first column, as does the bar of a closed row that hides the open agent's; the
/// open agent's own row has the background of a chosen tab and a bright title. Example: 30
/// lines in 10 rows, the keyboard just moved to line 25 -> lines 16..26 painted.
fn paint_lines(
    frame: &mut [RenderLine],
    rect: TuiRect,
    lines: &[Line],
    scroll: &mut usize,
    (cursor, follow): (Option<&Hit>, Option<&Hit>),
    hits: &mut Vec<(TuiRect, Hit)>,
) {
    let height = usize::from(rect.height);
    if height == 0 {
        return;
    }
    if let Some(at) =
        follow.and_then(|row| lines.iter().position(|line| line.hit.as_ref() == Some(row)))
    {
        scroll_to(scroll, at, height);
    }
    *scroll = (*scroll).min(lines.len().saturating_sub(height));
    for row in 0..rect.height {
        let y = rect.y + row;
        let Some(line) = lines.get(*scroll + usize::from(row)) else {
            put(
                frame,
                TuiRect::new(rect.x, y, rect.width, 1),
                "",
                FG,
                BG,
                false,
            );
            continue;
        };
        let on = line.hit.is_some() && line.hit.as_ref() == cursor;
        let bg = match line.shown {
            Some(Shown::Here) => SELECTED,
            Some(Shown::Below) => HIDES_BG,
            None if on => CURSOR_BG,
            None => BG,
        };
        let here = line.shown == Some(Shown::Here);
        let (lead, ink) = match line.shown {
            _ if on => (CURSOR, FG),
            Some(Shown::Below) => (HIDES, HIDES_INK),
            _ => (" ", FG),
        };
        put(frame, TuiRect::new(rect.x, y, 1, 1), lead, ink, bg, false);
        let x = rect.x + 1;
        put(
            frame,
            TuiRect::new(x, y, rect.width.saturating_sub(1), 1),
            &line.text,
            if here && line.mark.is_empty() {
                BRIGHT
            } else {
                line.fg
            },
            bg,
            line.bold || here,
        );
        if let Some((cell, live)) = line.live
            && x + cell < rect.right()
        {
            put_live(frame, (x + cell, y), live, bg, line.bold);
        }
        // What stands at the right edge covers the end of a long text.
        let mut right = rect.right();
        let edge = |right: &mut u16, text: &str, fg, frame: &mut [RenderLine]| {
            let width = termframe::text::display_width(text) as u16;
            if width == 0 || width >= *right - rect.x {
                return None;
            }
            *right -= width;
            let at = TuiRect::new(*right, y, width, 1);
            put(frame, at, text, fg, bg, false);
            Some(at)
        };
        if let Some(id) = &line.menu
            && let Some(at) = edge(&mut right, " ⋯ ", DIM, frame)
        {
            hits.push((at, Hit::Menu(id.clone())));
        }
        if let Some(open) = &line.open {
            if line.menu.is_none() {
                // Its place stays empty, so every `>_` is in one column.
                edge(&mut right, "   ", DIM, frame);
            }
            let text = format!(" {} >_", line.agent.map_or(" ", glyph));
            if let Some(at) = edge(&mut right, &text, DIM, frame) {
                if let Some(live) = line.agent {
                    put_live(frame, (at.x + 1, y), live, bg, false);
                }
                // From the glyph to the cell behind it: it is a small target.
                let mark = TuiRect::new(at.x + 1, y, at.width.min(rect.right() - at.x - 1), 1);
                hits.push((mark, open.clone()));
            }
        }
        let room = right.saturating_sub(x + line.keep);
        let words = fit_words(line, room);
        for (text, fg) in words.iter().zip([DIM, line.age_fg, AMBER, DIM]) {
            if !text.is_empty() {
                edge(&mut right, &format!(" {text}"), fg, frame);
            }
        }
        if let Some((cell, node, _)) = &line.fold
            && x + *cell < rect.right()
        {
            // The blank beside the mark counts too: it is a small target.
            let mark = TuiRect::new(x + cell, y, 2.min(rect.right() - x - cell), 1);
            hits.push((mark, Hit::Fold(node.clone())));
        }
        if let Some(hit) = &line.hit {
            hits.push((TuiRect::new(rect.x, y, rect.width, 1), hit.clone()));
        }
    }
}
