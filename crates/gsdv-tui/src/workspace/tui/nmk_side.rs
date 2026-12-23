//! The left column of the TUI NMK view (docs/nmk-v2.md §7): the workspace pause with
//! 「确认恢复」, 「概览」 and the NS list with each NS's vertical tabs N / M / 文档 and the tab's rows, and
//! below the global 待确认 list grouped by NS and the document change feed. Painting only: it
//! returns what each row does when clicked ([`Hit`]); the view applies it. Paging through the
//! lists is [`nmk_paging`].
use super::nmk_paging::Rows;
use super::*;
use gsdv_core::ago::ago;
use gsdv_core::data::WorkspaceActivity;
use gsdv_core::nmk_read::Flight;
use gsdv_core::nmk_read::Live;
use gsdv_core::nmk_view::{Center, NmkView, NsView, QuestionView};
use std::collections::BTreeSet;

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
/// The workspace pause.
const RED: (u8, u8, u8) = (248, 113, 113);
/// Marks: 停摆, 疑似空转, 有在途变更没人做.
const AMBER: (u8, u8, u8) = (251, 191, 36);
/// Width of the NS column, e.g. "● Main     ?2 ↻1 !~R".
const NS_WIDTH: u16 = 21;

/// The tabs of an NS, e.g. Documents for 文档.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(super) enum Tab {
    /// Its N.
    #[default]
    N,
    /// Its M.
    M,
    /// 文档: its unfinished document tree.
    Documents,
}

/// What a click on a painted row does, e.g. Pending("d1").
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Hit {
    /// 「概览」: the overview page opens in the center.
    Overview,
    /// An NS row: its tabs show and its main dialogue opens, e.g. Ns("main").
    Ns(String),
    /// 「+ NS」: the form for a new NS.
    NewNs,
    /// 「角色设置」: the menu of the role settings.
    Settings,
    /// 「暂停工作区」: asks, then landing and `--cmd` runs stop.
    Pause,
    /// `⋯` of an agent's row or its open terminal: its menu (mouse; `m` with the keyboard), e.g.
    /// Menu("m1").
    Menu(String),
    /// A tab of the shown NS.
    Tab(Tab),
    /// `>_` of an N or M: its terminal opens, e.g. Agent("n1").
    Agent(String),
    /// A document of tab N without an N yet: its N is created and opens, e.g. Node("shop#p1/t1").
    Node(String),
    /// The fold mark of a tree node, by spec ID (mouse only), or 「已完成 N 个」, e.g. Fold("shop#p1").
    Fold(String),
    /// A tree node: its document opens in the center, e.g. Doc("shop#p1/t1").
    Doc(String),
    /// A 待确认 item: the click flow, e.g. Pending("d1").
    Pending(String),
    /// A 文档变更 row: its commit's revision opens in the center, e.g. Revision(17).
    Revision(u64),
    /// 「确认恢复」 of the workspace pause.
    Resume,
    /// The close button of the detail panel.
    CloseDetail,
}

/// The column's own state: which NS and tab show, the unfolded tree nodes, scrolling and the
/// keyboard cursor. Example: NS "main", tab Documents, {"shop"} unfolded.
#[derive(Default)]
pub(super) struct Side {
    /// NS whose tabs show, e.g. "main"; empty picks the first.
    pub ns: String,
    /// The shown tab.
    pub tab: Tab,
    /// Unfolded tree nodes by spec ID (every node starts folded), e.g. {"shop"}.
    pub unfolded: BTreeSet<String>,
    /// First shown line of the tab's rows.
    pub tab_scroll: usize,
    /// First shown line of the 待确认 / 文档变更 list.
    pub list_scroll: usize,
    /// The row under the keyboard cursor, e.g. Some(Ns("main")).
    pub cursor: Option<Hit>,
    /// The keyboard moved the cursor: the next paint scrolls to it (the wheel scrolls freely).
    pub follow: bool,
    /// Everything the keyboard walks, scrolled out rows too, in screen order, as last painted.
    pub order: Vec<Hit>,
    /// Every row of the shown tab as last painted.
    pub tab_rows: Rows,
    /// Every row of the 待确认 / 文档变更 list as last painted.
    pub list_rows: Rows,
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
    /// Bold, e.g. a header.
    bold: bool,
    /// What a click on the line does.
    hit: Option<Hit>,
    /// A fold mark at this cell of the line and its node, e.g. (4, "shop#p1").
    fold: Option<(u16, String)>,
    /// Dimmed text at the right edge, e.g. "12 min ago", "In use >_".
    age: String,
    /// Amber text left of `age`, e.g. "No M"; the title may be cut, this is not.
    mark: &'static str,
    /// The agent whose menu opens from a `⋯` at the right edge, e.g. Some("m1").
    menu: Option<String>,
}

impl Line {
    /// A line without a click, e.g. a header. Example: plain("In flight", HEAD, true).
    fn plain(text: impl Into<String>, fg: (u8, u8, u8), bold: bool) -> Self {
        Self {
            text: text.into(),
            fg,
            bold,
            hit: None,
            fold: None,
            age: String::new(),
            mark: "",
            menu: None,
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

/// Paint the column into `area` and return its clickable rows. Example: Main with tab N ->
/// [(row, Overview), (row, Ns("main")), (tab, Tab(N)), …, (row, Pending("d1"))].
pub(super) fn draw(
    frame: &mut [RenderLine],
    area: TuiRect,
    model: &NmkView,
    side: &mut Side,
    language: AppLanguage,
) -> Vec<(TuiRect, Hit)> {
    let mut hits = Vec::new();
    if area.is_empty() {
        return hits;
    }
    if model.ns(&side.ns).is_none() {
        side.ns = model.ns.first().map(|ns| ns.id.clone()).unwrap_or_default();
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
        let note = i18n::text(language, "Landing and --cmd runs wait; agents keep running");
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
    draw_top(frame, top, model, side, language, &mut hits);
    let rule_y = top.bottom();
    if rule_y < area.bottom() {
        put(
            frame,
            TuiRect::new(area.x, rule_y, area.width, 1),
            &"─".repeat(usize::from(area.width)),
            DIM,
            BG,
            false,
        );
    }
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

/// 「概览」 and the NS column, the tab column and the shown tab's rows. Example: NS Main and download, tab
/// M of Main -> m1 with its changes.
fn draw_top(
    frame: &mut [RenderLine],
    top: TuiRect,
    model: &NmkView,
    side: &mut Side,
    language: AppLanguage,
    hits: &mut Vec<(TuiRect, Hit)>,
) {
    if top.is_empty() {
        return;
    }
    let ns_width = NS_WIDTH.min(top.width);
    put(
        frame,
        TuiRect::new(top.x, top.y, ns_width, 1),
        "NS",
        HEAD,
        BG,
        true,
    );
    let overview = TuiRect::new(top.x, top.y + 1, ns_width, 1);
    if overview.y < top.bottom() {
        let shown = model.center == Center::Overview;
        let cursor = side.cursor.as_ref() == Some(&Hit::Overview);
        let bg = if shown || cursor { SELECTED } else { BG };
        let text = format!("≡ {}", i18n::text(language, "Overview"));
        put(frame, overview, &text, FG, bg, shown);
        hits.push((overview, Hit::Overview));
        side.order.push(Hit::Overview);
    }
    for (offset, ns) in model.ns.iter().enumerate() {
        let y = top.y + 2 + offset as u16;
        if y >= top.bottom() {
            break;
        }
        let shown = ns.id == side.ns;
        let cursor = side.cursor.as_ref() == Some(&Hit::Ns(ns.id.clone()));
        let bg = if shown || cursor { SELECTED } else { BG };
        put(
            frame,
            TuiRect::new(top.x, y, ns_width, 1),
            &ns_text(ns),
            FG,
            bg,
            shown,
        );
        hits.push((TuiRect::new(top.x, y, ns_width, 1), Hit::Ns(ns.id.clone())));
        side.order.push(Hit::Ns(ns.id.clone()));
    }
    let mut actions = vec![
        ("+ NS".to_owned(), Hit::NewNs),
        (
            format!("⚙ {}", i18n::text(language, "Role settings")),
            Hit::Settings,
        ),
    ];
    if model.pause.is_none() {
        let label = i18n::text(language, "Pause workspace");
        actions.push((format!("⏸ {label}"), Hit::Pause));
    }
    for (offset, (label, hit)) in actions.into_iter().enumerate() {
        let y = top.y + 2 + (model.ns.len() + offset) as u16;
        if y >= top.bottom() {
            break;
        }
        let on = side.cursor.as_ref() == Some(&hit);
        put(
            frame,
            TuiRect::new(top.x, y, ns_width, 1),
            &label,
            DIM,
            if on { SELECTED } else { BG },
            false,
        );
        hits.push((TuiRect::new(top.x, y, ns_width, 1), hit.clone()));
        side.order.push(hit);
    }
    let tabs_x = top.x + ns_width + 1;
    // Wide enough for the longest tab name and a space either side, e.g. " Documents ".
    let longest = [Tab::N, Tab::M, Tab::Documents]
        .map(|tab| termframe::text::display_width(names_of(tab, language)))
        .into_iter()
        .max()
        .unwrap_or(1) as u16;
    let tab_width = (longest + 2).min(top.right().saturating_sub(tabs_x));
    for y in top.y..top.bottom() {
        put(
            frame,
            TuiRect::new(top.x + ns_width, y, 1, 1),
            "│",
            DIM,
            BG,
            false,
        );
        put(
            frame,
            TuiRect::new(tabs_x + tab_width, y, 1, 1),
            "│",
            DIM,
            BG,
            false,
        );
    }
    for (offset, tab) in [Tab::N, Tab::M, Tab::Documents].into_iter().enumerate() {
        let name = names_of(tab, language);
        let y = top.y + 1 + offset as u16;
        if y >= top.bottom() {
            break;
        }
        let on = side.tab == tab;
        let cursor = side.cursor.as_ref() == Some(&Hit::Tab(tab));
        let bg = if on || cursor { SELECTED } else { BG };
        put(
            frame,
            TuiRect::new(tabs_x, y, tab_width, 1),
            &format!(" {name}"),
            FG,
            bg,
            on,
        );
        hits.push((TuiRect::new(tabs_x, y, tab_width, 1), Hit::Tab(tab)));
        side.order.push(Hit::Tab(tab));
    }
    let content_x = tabs_x + tab_width + 1;
    let content = TuiRect::new(
        content_x,
        top.y,
        top.right().saturating_sub(content_x),
        top.height,
    );
    let Some(ns) = model.ns(&side.ns) else {
        return;
    };
    let title = format!("{} / {}", ns.label, names_of(side.tab, language));
    put(
        frame,
        TuiRect::new(content.x, content.y, content.width, 1),
        &title,
        HEAD,
        BG,
        true,
    );
    let rows = TuiRect::new(
        content.x,
        content.y + 1,
        content.width,
        content.height.saturating_sub(1),
    );
    side.tab_rect = rows;
    // The main dialogue has no row of its own in the tabs: what it needs comes first in each.
    let mut lines = note_lines(ns, &ns.main, rows.width);
    lines.extend(match side.tab {
        Tab::N => n_lines(model, ns, &side.unfolded, rows.width, language),
        Tab::M => m_lines(model, ns, rows.width, language),
        Tab::Documents => doc_lines(model, ns, &side.unfolded, language),
    });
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
/// [None, Some(Pending("d1"))], height: 14}.
fn rows_of(lines: &[Line], rect: TuiRect) -> Rows {
    Rows {
        lines: lines.iter().map(|line| line.hit.clone()).collect(),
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
/// c3 developing by k13 for 12 min) -> "   c3 Developing k13    12 min ago".
fn flight_line(lead: String, flight: &Flight, k: &str, language: AppLanguage) -> Line {
    Line::plain(
        format!("{lead} {}{k}", flight.state.text(language)),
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
    }
}

/// An NS row: its main dialogue, name, pending and in-flight counts and marks (! 停摆, ~
/// 疑似空转, R a "which M" question). Example: "● Main     ?2 ↻1 !".
fn ns_text(ns: &NsView) -> String {
    let mut marks = String::new();
    if ns.stall {
        marks.push('!');
    }
    if ns.spin {
        marks.push('~');
    }
    if ns.route > 0 {
        marks.push('R');
    }
    format!(
        "{} {} ?{} ↻{} {marks}",
        glyph(ns.main_live),
        termframe::text::pad_to_width(&ns.label, 8),
        ns.pending.len(),
        ns.in_flight.len()
    )
}

/// The N tab ([`NmkView::n_lines`]): each document with its N's 在用 / 已休眠 and `>_` at the right
/// edge (「没有 M」 in place of the state: the glyph tells that too), 「已完成 N 个」, the other N; a launch
/// failure under its N. Example: ["  shop          >_", "● 导出   In use >_ ⋯", "▸ 2 finished"].
fn n_lines(
    model: &NmkView,
    ns: &NsView,
    unfolded: &BTreeSet<String>,
    width: u16,
    language: AppLanguage,
) -> Vec<Line> {
    let rows = model.n_lines(ns, unfolded, language);
    if rows.is_empty() {
        return vec![Line::plain(i18n::text(language, "No N yet"), DIM, false)];
    }
    let mut lines = Vec::new();
    for row in rows {
        let indent = "  ".repeat(row.depth);
        let caret = match row.fold {
            Some(true) => "▾ ",
            Some(false) => "▸ ",
            None if ns.n_tab.folds => "  ",
            None => "",
        };
        let running = row.n.as_ref().is_some_and(|n| n.live.running);
        let state = row.n.as_ref().map_or(" ", |n| glyph(n.live));
        let hit = match (&row.n, row.node) {
            (Some(n), _) => Hit::Agent(n.id.clone()),
            (None, true) => Hit::Node(row.key.clone()),
            (None, false) => Hit::Fold(row.key.clone()),
        };
        let bright = running || (row.node && row.n.is_none());
        let text = match hit {
            Hit::Fold(_) => format!("{indent}{caret}{}", row.text),
            _ => format!("{indent}{caret}{state} {}", row.text),
        };
        let fg = match (row.no_m, bright) {
            (true, _) => AMBER,
            (false, true) => FG,
            (false, false) => DIM,
        };
        let mut line = Line::hit(text, fg, hit);
        if row.fold.is_some() {
            line.fold = Some(((row.depth * 2) as u16, row.key.clone()));
        }
        if row.no_m {
            line.mark = i18n::text(language, "No M");
        }
        if row.node || row.n.is_some() {
            let state = match &row.n {
                Some(_) if row.no_m => "",
                Some(_) if running => i18n::text(language, "In use"),
                Some(_) => i18n::text(language, "Parked"),
                None => "",
            };
            // Without a `⋯` its place stays empty, so every `>_` is in one column.
            let menu = if row.n.is_some() { "" } else { "   " };
            line.age = format!("{state} >_{menu}").trim_start().to_owned();
        }
        line.menu = row.n.as_ref().map(|n| n.id.clone());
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
            let k = flight.k.as_deref().map(|k| format!(" {k}"));
            lines.push(flight_line(
                format!("   {}", flight.change),
                flight,
                &k.unwrap_or_default(),
                language,
            ));
        }
        if let Some(status) = model.statuses.get(&m.id) {
            lines.push(Line::plain(format!("   {status}"), DIM, false));
        }
    }
    lines
}

/// 文档: the NS's unfinished document tree (folded until unfolded). Example: ["▸ workspace"].
fn doc_lines(
    model: &NmkView,
    ns: &NsView,
    unfolded: &BTreeSet<String>,
    language: AppLanguage,
) -> Vec<Line> {
    let mut lines = Vec::new();
    for (at, fold) in model.doc_rows(ns, unfolded) {
        let row = &model.tree[at];
        let indent = "  ".repeat(row.depth);
        let caret = match fold {
            Some(true) => "▾",
            Some(false) => "▸",
            None => " ",
        };
        let mut text = format!(
            "{indent}{caret} {}{}",
            if row.reference { "↗ " } else { "" },
            row.title
        );
        let open_changes = row.flights.len() + row.in_flight_below;
        if open_changes > 0 {
            text.push_str(&format!(" ↻{open_changes}"));
        }
        let no_m = row.marks_no_m(fold);
        let fg = match (row.reference, no_m) {
            (true, _) => DIM,
            (false, true) => AMBER,
            (false, false) => FG,
        };
        let mut line = Line::hit(text, fg, Hit::Doc(row.node.clone()));
        if no_m {
            line.mark = i18n::text(language, "No M");
        }
        if fold.is_some() {
            line.fold = Some(((row.depth * 2) as u16, row.node.clone()));
        }
        lines.push(line);
    }
    lines
}

/// A 待确认 row: ▶ marks its NS's focus, its age at the right edge. Example: "  ▶d1 m1:k13
/// 只导出 CSV 吗？   12 min ago".
fn question_line(question: &QuestionView, language: AppLanguage) -> Line {
    let text = question.text.lines().next().unwrap_or_default();
    Line::hit(
        format!(
            "  {}{} {} {text}",
            if question.focus { "▶" } else { "" },
            question.id,
            question.asker
        ),
        FG,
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

/// Paint `lines` into `rect` from line `scroll` (clamped, and moved so the row to follow shows)
/// and record their clicks. `cursor` is the highlighted row and the one to follow. Example: 30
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
        if at < *scroll {
            *scroll = at;
        } else if at >= *scroll + height {
            *scroll = at + 1 - height;
        }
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
        let bg = if on { SELECTED } else { BG };
        put(
            frame,
            TuiRect::new(rect.x, y, rect.width, 1),
            &line.text,
            line.fg,
            bg,
            line.bold,
        );
        // What stands at the right edge covers the end of a long text.
        let mut right = rect.right();
        let mut edge = |text: &str, fg, frame: &mut [RenderLine]| {
            let width = termframe::text::display_width(text) as u16;
            if width == 0 || width >= right - rect.x {
                return None;
            }
            right -= width;
            let at = TuiRect::new(right, y, width, 1);
            put(frame, at, text, fg, bg, false);
            Some(at)
        };
        if let Some(id) = &line.menu
            && let Some(at) = edge(" ⋯ ", DIM, frame)
        {
            hits.push((at, Hit::Menu(id.clone())));
        }
        if !line.age.is_empty() {
            edge(&format!(" {}", line.age), DIM, frame);
        }
        if !line.mark.is_empty() {
            edge(&format!(" {}", line.mark), AMBER, frame);
        }
        if let Some((cell, node)) = &line.fold
            && *cell < rect.width
        {
            hits.push((
                TuiRect::new(rect.x + cell, y, 1, 1),
                Hit::Fold(node.clone()),
            ));
        }
        if let Some(hit) = &line.hit {
            hits.push((TuiRect::new(rect.x, y, rect.width, 1), hit.clone()));
        }
    }
}
