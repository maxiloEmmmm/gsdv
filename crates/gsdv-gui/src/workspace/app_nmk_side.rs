//! The left part of the desktop NMK view (docs/nmk-v2.md §7): the NS as tabs
//! ([`app_nmk_ns_tabs`](super::app_nmk_ns_tabs)), the shown NS's vertical tabs N / M / 文档 and the
//! tab's rows, and below the global 待确认 list grouped by NS and the document change feed. Painting
//! only: it reports what is clicked ([`Hit`]); the view applies it.
use super::app_nmk::NmkGui;
use super::app_nmk_keys::{Keys, Row, Rows};
use super::*;
use gsdv_core::ago::ago;
use gsdv_core::nmk_model::NmkFolds;
use gsdv_core::nmk_read::{Flight, Live};
use gsdv_core::nmk_view::{DocKind, MenuEntry, NmkView, NsView, QuestionView, Shown, Tint};

/// Width of the tab column in points, e.g. "Documents".
const TAB_WIDTH: f32 = 84.0;

/// Indent of one document tree level in points.
const INDENT: f32 = 16.0;

pub(super) use gsdv_core::nmk_model::NsTab as Tab;

/// What a click in the view does, e.g. Pending("d1").
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Hit {
    /// An NS tab: its tabs show and its main dialogue opens, e.g. Ns("main").
    Ns(String),
    /// A right click on an agent's row: the menu opens on it, e.g. Menu("m1").
    Menu(String),
    /// A right click on the row of a document or step without an agent, by spec ID.
    DocMenu(String),
    /// An entry of the menu, e.g. "Stop" of m1.
    Op(MenuEntry),
    /// A tab of the shown NS.
    Tab(Tab),
    /// `>_` of an N or M: its terminal opens, e.g. Agent("n1").
    Agent(String),
    /// `>_` of a document or step of tab N without an N yet: its N is created and opens, e.g.
    /// Node("shop#p1/t1").
    Node(String),
    /// The fold caret of a document node, by spec ID, or the box 「显示已完成」, e.g. Fold("shop#p1").
    Fold(String),
    /// The text of a document or step, in tab N as in 文档: it opens in a panel, no agent starts and
    /// the center stays, e.g. Doc("shop#p1/t1").
    Doc(String),
    /// A file of a `docs/` folder: it shows in a panel, e.g. File("app/gsdv-spec/docs/a.md").
    File(std::path::PathBuf),
    /// The other document of a repository shown as one with its only project, in the center where
    /// this one is edited, e.g. EditDoc("shop#p1").
    EditDoc(String),
    /// A 待确认 item: the click flow, e.g. Pending("d1").
    Pending(String),
    /// A 文档变更 row: its commit's revision opens in the center, e.g. Revision(17).
    Revision(u64),
    /// 「确认恢复」 of the workspace pause.
    Resume,
    /// 「Close」 of the center (the agent keeps running).
    CloseCenter,
}

/// What stands at the right end of a row with an agent; a click there opens it.
const OPEN: &str = ">_";

/// How a plain line reads, e.g. Warn for 停摆.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    /// Normal text.
    Normal,
    /// Secondary text, e.g. a parked N.
    Muted,
    /// A mark that wants attention: 停摆, 疑似空转, 有在途变更没人做.
    Warn,
}

/// One line of a list, e.g. a clickable 待确认 row.
enum Line {
    /// A section header, e.g. "In flight".
    Head(String),
    /// A line without a click, e.g. "   K 1 · Unread 0".
    Text(String, Tone),
    /// A clickable row, e.g. "»d1 m1:k13 只导出 CSV 吗？" -> Pending("d1").
    Row {
        /// Its text.
        text: String,
        /// Its tone.
        tone: Tone,
        /// The agent whose process state leads the row as an icon; None shows none.
        live: Option<Live>,
        /// What a click does.
        hit: Hit,
        /// Highlighted, e.g. the document change that shows.
        selected: bool,
        /// Dimmed text at the right edge, e.g. "12 min ago"; empty shows none.
        age: String,
    },
    /// A row of a document tree, e.g. "导出 Δ1" at depth 2, folded.
    Node {
        /// Its text with marks, e.g. "导出 Δ1".
        text: String,
        /// Its tone, e.g. Warn for one without an M.
        tone: Tone,
        /// Its depth under the tree's top.
        depth: usize,
        /// Some(open) when shown rows sit under it; None for a leaf or a reference.
        fold: Option<bool>,
        /// What the caret folds, e.g. "shop#p1/t1".
        key: String,
        /// Leading icon in the place of a leaf's caret.
        icon: egui_antd::OfficialIcon,
        /// The process whose state stands as an icon before its `>_`; None leaves that place empty.
        agent: Option<Live>,
        /// It is closed and hides the open agent's row: a bar at its left edge says so.
        hides: bool,
        /// What a click beside the caret does, e.g. Doc("shop#p1/t1").
        hit: Hit,
        /// Highlighted: what the center shows.
        selected: bool,
        /// Dimmed text at the right edge, e.g. "7 Developing"; empty shows none.
        trailing: String,
        /// The words in it that say where the work is, with their color, e.g. ("Developing", blue).
        word: Option<(String, egui::Color32)>,
        /// What a click on its `>_` does, e.g. Some(Agent("n3")) for the N of a document; None: it
        /// has no `>_`.
        open: Option<Hit>,
    },
}

impl Line {
    /// Whether it is the open agent's row or the closed one that hides it.
    fn has_center(&self) -> bool {
        match self {
            Self::Row { selected, .. } => *selected,
            Self::Node {
                selected, hides, ..
            } => *selected || *hides,
            _ => false,
        }
    }
}

/// The bar beside what has the open agent out of sight: a closed row, the tab of another NS.
/// Example: a closed task that hides n5 -> a blue bar at its left edge.
pub(super) fn hides_bar(ui: &Ui, rect: Rect) {
    let bar = Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height()));
    ui.painter().rect_filled(bar, 1.0, theme::primary());
}

/// Paint the left part into `ui` and report a click into `hit`. Example: Main with tab N ->
/// "Main", "?1 Δ0", "N", "M", "Documents", "n1 · ui" ">_", …, "Pending (1)", "Main",
/// "d1 m1 …".
pub(super) fn side(
    ui: &mut Ui,
    model: &NmkView,
    (state, folds): (&mut NmkGui, &NmkFolds),
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    let whole = ui.available_height();
    let top = ui.cursor().top();
    super::app_nmk_ns_tabs::ns_tabs(ui, model, state, hit);
    ui.add_space(8.0);
    // The lists under the NS keep their share of the whole height.
    let used = ui.cursor().top() - top;
    let height = ui.available_height();
    let rows = (whole * 0.6 - used).max(160.0).min(height);
    StripBuilder::new(ui)
        .clip(true)
        .size(Size::exact(rows))
        .size(Size::exact(9.0))
        .size(Size::remainder())
        .vertical(|mut strip| {
            strip.strip(|builder| {
                builder
                    .size(Size::exact(TAB_WIDTH))
                    .size(Size::remainder())
                    .horizontal(|mut strip| {
                        strip.cell(|ui| tabs(ui, state, language, hit));
                        strip.cell(|ui| tab_rows(ui, model, (state, folds), language, hit));
                    });
            });
            strip.cell(|ui| {
                egui_antd::divider(ui, None);
            });
            strip.cell(|ui| {
                let lines = bottom_lines(model, language);
                let cursor = (&state.keys, false);
                state.keys.list = paint_lines(ui, "nmk-pending-list", &lines, cursor, hit);
                state.keys.follow = false;
            });
        });
}

/// The age of `at` for a row, e.g. 12 min ago -> "12 min ago"; None -> "".
fn age(at: Option<u64>, language: AppLanguage) -> String {
    at.map_or_else(String::new, |at| {
        ago(language, gsdv_core::file_sink::now_ms(), at)
    })
}

/// The vertical tabs of the shown NS. Example: tab M on -> "N", ["M"], "Documents".
fn tabs(ui: &mut Ui, state: &NmkGui, language: AppLanguage, hit: &mut Option<Hit>) {
    for tab in [Tab::N, Tab::M, Tab::Documents] {
        let response = egui_antd::tree_item(
            ui,
            tab_name(tab, language),
            egui_antd::TreeItemOptions {
                selected: state.tab == tab,
                ..Default::default()
            },
        );
        if state.keys.on(&Hit::Tab(tab)) {
            super::app_nmk_keys::mark(ui, response.rect);
        }
        if response.clicked() {
            *hit = Some(Hit::Tab(tab));
        }
    }
}

/// The shown tab's rows. Example: Main on M -> "m1 · alpha  >_ Running", "   K 1 · Unread 0
/// [Stalled]", "   c3 Developing k13".
fn tab_rows(
    ui: &mut Ui,
    model: &NmkView,
    (state, folds): (&mut NmkGui, &NmkFolds),
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    state.keys.tab = Rows::default();
    let Some(ns) = model.ns(&state.ns) else {
        return;
    };
    // The main dialogue has no row of its own in the tabs: what it needs comes first in each.
    let mut lines: Vec<Line> = note_lines(ns, &ns.main).collect();
    lines.extend(match state.tab {
        Tab::N => n_lines(model, ns, folds, language),
        Tab::M => m_lines(model, ns, language),
        Tab::Documents => doc_lines(model, ns, folds, language),
    });
    // The open agent's row comes into view once: then the wheel is the user's.
    let center = model.center.agent();
    let own = lines.iter().any(Line::has_center);
    let reveal = own && state.revealed.as_deref() != center;
    if reveal {
        state.revealed = center.map(str::to_owned);
    }
    state.keys.tab = paint_lines(ui, "nmk-tab-rows", &lines, (&state.keys, reveal), hit);
}

/// A tab's name, e.g. Documents -> "Documents" (文档 in Chinese).
fn tab_name(tab: Tab, language: AppLanguage) -> &'static str {
    match tab {
        Tab::N => "N",
        Tab::M => "M",
        Tab::Documents => i18n::text(language, "Documents"),
    }
}

/// A process as an icon (the UI fonts have no status glyphs): sync at work, question waiting for
/// the user, exclamation after a failed turn, check running, pause not running.
/// Example: idle -> check-circle.
pub(super) fn live_icon(live: Live) -> egui_antd::OfficialIcon {
    use egui_antd::IconStyle::{Filled, Outlined};
    let (name, style) = match live.activity {
        _ if !live.running => ("pause-circle", Outlined),
        WorkspaceActivity::Busy => ("sync", Outlined),
        WorkspaceActivity::Waiting => ("question-circle", Outlined),
        WorkspaceActivity::Error => ("exclamation-circle", Outlined),
        WorkspaceActivity::Idle | WorkspaceActivity::Running | WorkspaceActivity::Unknown => {
            ("check-circle", Filled)
        }
    };
    egui_antd::OfficialIcon::find(name, style).expect("bundled Ant icon")
}

/// The color of the words that say where work is, readable on the page. Example: Dev -> primary.
fn tint(tint: Tint) -> egui::Color32 {
    let back = theme::bg();
    let dark = u16::from(back.r()) + u16::from(back.g()) + u16::from(back.b()) < 384;
    match (tint, dark) {
        (Tint::Idle, true) => egui::Color32::from_rgb(0xC4, 0xB5, 0xFD),
        (Tint::Idle, false) => egui::Color32::from_rgb(0x7C, 0x3A, 0xED),
        (Tint::Wait, true) => egui::Color32::from_rgb(0x5E, 0xD6, 0xE0),
        (Tint::Wait, false) => egui::Color32::from_rgb(0x0E, 0x74, 0x90),
        (Tint::Need, _) => theme::warning(),
        (Tint::Dev | Tint::Verify, _) => theme::primary(),
        (Tint::Land, _) => theme::success(),
        (Tint::Stuck, _) => theme::danger(),
    }
}

/// The color of [`live_icon`]: amber at work or waiting for the user, red after a failed turn,
/// green idle, grey not running. Example: idle -> success green.
pub(super) fn live_color(live: Live) -> egui::Color32 {
    match live.activity {
        _ if !live.running => theme::muted(),
        WorkspaceActivity::Busy | WorkspaceActivity::Waiting => theme::warning(),
        WorkspaceActivity::Error => theme::danger(),
        WorkspaceActivity::Idle | WorkspaceActivity::Running | WorkspaceActivity::Unknown => {
            theme::success()
        }
    }
}

/// What the user has to see to on agent `id` of `ns`. Example: "m1" -> its [`notes`].
fn note_lines(ns: &NsView, id: &str) -> impl Iterator<Item = Line> {
    notes(ns.notes.get(id).into_iter().flatten())
}

/// Notes (no git identity, 没连上, a target branch behind its remote), one wrapped warning each.
/// Example: m1 without an identity -> ["没有 git 身份：…"].
fn notes<'a>(notes: impl Iterator<Item = &'a String>) -> impl Iterator<Item = Line> {
    notes.map(|note| Line::Text(note.clone(), Tone::Warn))
}

/// An open change under its M, with how long it is in its state. Example: ("   c3",
/// c3 developing by k13 for 12 min) -> "   c3 Developing ◐ k13 · 12 min ago", without the
/// ◐ while m1 is in no turn.
fn flight_line(lead: &str, flight: &Flight, language: AppLanguage) -> Line {
    let text = format!("{lead} {} {}", flight.state.text(language), flight.k_text());
    let mut text = text.trim_end().to_owned();
    if flight.since.is_some() {
        text.push_str(" · ");
        text.push_str(&age(flight.since, language));
    }
    let tone = if flight.unclaimed {
        Tone::Warn
    } else {
        Tone::Normal
    };
    Line::Text(text, tone)
}

/// The N tab ([`NmkView::n_lines`]): the box that shows the finished and removed ones, each document with its
/// caret and title, at the right edge its N's state as a colored icon and `>_`, the other N; a
/// launch failure under its N. A closed row says what is under it. Example: ["Show finished (2)"
/// (off), "shop" ">_", "导出" "7 Developing Active" "● >_"].
fn n_lines(model: &NmkView, ns: &NsView, folds: &NmkFolds, language: AppLanguage) -> Vec<Line> {
    let rows = model.n_lines(ns, folds, language);
    if rows.is_empty() {
        return vec![Line::Text(
            i18n::text(language, "No N yet").to_owned(),
            Tone::Muted,
        )];
    }
    let mut lines = Vec::new();
    for row in rows {
        if let Some(ticked) = row.check {
            lines.push(Line::Node {
                text: row.text,
                tone: Tone::Muted,
                depth: row.depth,
                fold: None,
                icon: outlined(if ticked { "check-square" } else { "border" }),
                agent: None,
                hides: false,
                hit: Hit::Fold(row.key.clone()),
                selected: false,
                key: row.key,
                trailing: String::new(),
                word: None,
                open: None,
            });
            continue;
        }
        let running = row.n.as_ref().is_some_and(|n| n.live.running);
        let agent = row.live();
        let below = row.below.clone().unwrap_or_default();
        let steps = match below.steps {
            0 => String::new(),
            steps => steps.to_string(),
        };
        let word = |on: bool, word| if on { i18n::text(language, word) } else { "" };
        // (The UI fonts have no ↻.)
        let trailing = [
            steps.as_str(),
            word(row.no_m, "No M"),
            &below.progress("Δ"),
            row.state.as_deref().filter(|_| !row.no_m).unwrap_or(""),
            word(row.active && !row.no_m, "Active"),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        let progress = below.progress("Δ");
        let word = match (below.tint, row.tint) {
            (Some(color), _) => Some((progress, tint(color))),
            (None, Some(color)) => row.state.clone().map(|state| (state, tint(color))),
            (None, None) => None,
        };
        let selected = row.shown == Some(Shown::Here);
        lines.push(Line::Node {
            text: row.text,
            tone: match row.n {
                _ if row.no_m => Tone::Warn,
                _ if selected => Tone::Normal,
                _ if row.removed => Tone::Muted,
                Some(_) if !running => Tone::Muted,
                None if !row.node || row.state.is_some() => Tone::Muted,
                _ => Tone::Normal,
            },
            depth: row.depth,
            fold: row.fold,
            // (A row that folds has its caret there.)
            icon: match (row.step, row.file.is_some(), row.node) {
                (true, ..) => outlined("unordered-list"),
                (_, true, _) => outlined("file-markdown"),
                (_, _, true) => outlined("file-text"),
                // An N by its name, without a document.
                _ => outlined("robot"),
            },
            agent,
            hides: row.shown == Some(Shown::Below),
            hit: match (&row.n, row.node) {
                _ if row.file.is_some() => Hit::File(row.file.unwrap_or_default()),
                // Its text is the document; its agent opens by the `>_`.
                (_, true) => Hit::Doc(row.key.clone()),
                (Some(n), false) => Hit::Agent(n.id.clone()),
                (None, false) => Hit::Fold(row.key.clone()),
            },
            selected,
            open: match (&row.n, row.node) {
                (Some(n), _) => Some(Hit::Agent(n.id.clone())),
                (None, true) => Some(Hit::Node(row.key.clone())),
                (None, false) => None,
            },
            key: row.key,
            trailing,
            word,
        });
        let Some(n) = &row.n else {
            continue;
        };
        lines.extend(notes(model.n_notes(&n.id)));
        if let Some(status) = model.statuses.get(&n.id) {
            lines.push(Line::Text(format!("   {status}"), Tone::Muted));
        }
    }
    lines
}

/// An outlined Ant icon, e.g. "link".
fn outlined(name: &'static str) -> egui_antd::OfficialIcon {
    egui_antd::OfficialIcon::find(name, egui_antd::IconStyle::Outlined).expect("bundled Ant icon")
}

/// The M tab: each M with its process and `>_` at the right edge, declared K, unread mail and marks,
/// then its open changes. Example: ["m1 · alpha   Running ● >_", "   K 1 · Unread 0 [Unclaimed work]",
/// "   c3 Developing k13"].
fn m_lines(model: &NmkView, ns: &NsView, language: AppLanguage) -> Vec<Line> {
    if ns.m.is_empty() {
        return vec![Line::Text(
            i18n::text(language, "No M yet").to_owned(),
            Tone::Muted,
        )];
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
        lines.push(Line::Node {
            text: format!("{} · {}", m.id, m.label),
            tone: if m.live.running {
                Tone::Normal
            } else {
                Tone::Muted
            },
            depth: 0,
            fold: None,
            key: m.id.clone(),
            icon: outlined("robot"),
            agent: Some(m.live),
            hides: false,
            hit: Hit::Agent(m.id.clone()),
            selected: model.center.agent() == Some(m.id.as_str()),
            trailing: i18n::text(language, state).to_owned(),
            word: None,
            open: Some(Hit::Agent(m.id.clone())),
        });
        lines.extend(note_lines(ns, &m.id));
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
        lines.push(Line::Text(
            info,
            if marked { Tone::Warn } else { Tone::Muted },
        ));
        for flight in &m.flights {
            let lead = format!("   {}", flight.change);
            lines.push(flight_line(&lead, flight, language));
        }
        if let Some(status) = model.statuses.get(&m.id) {
            lines.push(Line::Text(format!("   {status}"), Tone::Muted));
        }
    }
    lines
}

/// 文档: the NS's unfinished document tree and its `docs/` folders (folded until unfolded). Example: ["workspace"
/// (folded)].
fn doc_lines(model: &NmkView, ns: &NsView, folds: &NmkFolds, language: AppLanguage) -> Vec<Line> {
    let mut lines = Vec::new();
    for doc in model.doc_lines(ns, folds) {
        let (depth, fold) = (doc.depth, doc.fold);
        let plain = |icon, hit| Line::Node {
            text: doc.title.clone(),
            tone: Tone::Muted,
            depth,
            fold,
            key: doc.key.clone(),
            icon: outlined(icon),
            agent: None,
            hides: false,
            hit,
            selected: false,
            trailing: String::new(),
            word: None,
            open: None,
        };
        let at = match &doc.kind {
            DocKind::Node(at) => *at,
            DocKind::Folder => {
                lines.push(plain("folder", Hit::Fold(doc.key.clone())));
                continue;
            }
            DocKind::File(path) => {
                lines.push(plain("file-markdown", Hit::File(path.clone())));
                continue;
            }
        };
        let row = &model.tree[at];
        let mut text = row.title.clone();
        let open_changes = row.flights.len() + row.in_flight_below;
        if open_changes > 0 {
            text.push_str(&format!(" Δ{open_changes}"));
        }
        let no_m = row.marks_no_m(fold);
        lines.push(Line::Node {
            text,
            tone: match (row.reference, no_m) {
                (true, _) => Tone::Muted,
                (false, true) => Tone::Warn,
                (false, false) => Tone::Normal,
            },
            depth: row.depth,
            fold,
            key: row.node.clone(),
            icon: outlined(if row.reference { "link" } else { "file-text" }),
            agent: None,
            hides: false,
            hit: Hit::Doc(row.node.clone()),
            selected: false,
            trailing: if no_m {
                i18n::text(language, "No M").to_owned()
            } else {
                String::new()
            },
            word: None,
            open: None,
        });
    }
    lines
}

/// A 待确认 row, its age at the right edge. Example: "d1 m1:k13 只导出 CSV 吗？   12 min ago".
fn question_line(question: &QuestionView, language: AppLanguage) -> Line {
    Line::Row {
        text: question.line(language),
        tone: match question.talking {
            true => Tone::Muted,
            false => Tone::Normal,
        },
        live: None,
        hit: Hit::Pending(question.id.clone()),
        selected: false,
        age: age(Some(question.at), language),
    }
}

/// The lower list: the global 待确认 grouped by NS, then the document change feed
/// (rows the user has not opened in normal text, and counted; the one shown highlighted).
/// Example: ["Pending (2)", "Main", "d1 …", "d2 …", "Document changes · Unread 1", "n1 导出: …"].
fn bottom_lines(model: &NmkView, language: AppLanguage) -> Vec<Line> {
    let mut lines = vec![Line::Head(i18n::text_with_arg(
        language,
        "Pending ({count})",
        "{count}",
        model.pending_total().to_string(),
    ))];
    let mut any = false;
    for ns in model.pending_groups() {
        any = true;
        lines.push(Line::Text(ns.label.clone(), Tone::Muted));
        for question in &ns.pending {
            lines.push(question_line(question, language));
        }
    }
    if !any {
        lines.push(Line::Text(
            format!("  {}", i18n::text(language, "Nothing pending")),
            Tone::Muted,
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
    lines.push(Line::Head(header));
    for change in &model.doc_changes {
        lines.push(Line::Row {
            text: change.line(),
            tone: if change.read {
                Tone::Muted
            } else {
                Tone::Normal
            },
            live: None,
            hit: Hit::Revision(change.id),
            selected: model.center.revision() == Some(change.id),
            age: String::new(),
        });
    }
    lines
}

/// Paint `lines` in a vertical scroll area and report a click. A click on a node's caret
/// folds it, on the `>_` of a document opens its agent alone; elsewhere on the node does what the row
/// is for; a right click on an agent's row is
/// its menu's. Example: a click on "d1 m1 …" -> Some(Pending("d1")).
/// The result is its clickable rows for the keyboard, whose cursor is marked; `reveal` scrolls to
/// the open agent's row.
fn paint_lines(
    ui: &mut Ui,
    id: &str,
    lines: &[Line],
    (keys, reveal): (&Keys, bool),
    hit: &mut Option<Hit>,
) -> Rows {
    let row = egui_antd::ThemeMetrics::current(ui).height(egui_antd::Size::Small)
        + ui.spacing().item_spacing.y;
    let mut rows = Rows {
        rows: Vec::new(),
        page: ((ui.available_height() / row) as usize).max(1),
    };
    egui_antd::AntScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let color = |tone: Tone| match tone {
                Tone::Normal => None,
                Tone::Muted => Some(theme::muted()),
                Tone::Warn => Some(theme::warning()),
            };
            let end = |agent: &Option<Live>| egui_antd::TreeItemEnd {
                text: OPEN,
                icon: agent.map(|live| (live_icon(live), live_color(live))),
            };
            // With what is around it: it is a small target.
            let mark = end(&None).width(ui) + 8.0;
            for line in lines {
                let (response, row_hit) = match line {
                    Line::Head(text) => {
                        egui_antd::typography(ui, egui_antd::TextKind::Strong, text);
                        continue;
                    }
                    Line::Text(text, tone) => {
                        let kind = match tone {
                            Tone::Normal => egui_antd::TextKind::Body,
                            Tone::Muted => egui_antd::TextKind::Secondary,
                            Tone::Warn => egui_antd::TextKind::Warning,
                        };
                        egui_antd::typography(ui, kind, text);
                        continue;
                    }
                    Line::Row {
                        text,
                        tone,
                        live,
                        hit: row_hit,
                        selected,
                        age,
                    } => {
                        let options = egui_antd::TreeItemOptions {
                            selected: *selected,
                            icon: live.map(live_icon),
                            icon_color: live.map(live_color),
                            color: color(*tone),
                            trailing: (!age.is_empty()).then_some(age),
                            ..Default::default()
                        };
                        let response = egui_antd::tree_item(ui, text, options);
                        if response.clicked() {
                            *hit = Some(row_hit.clone());
                        }
                        (response, row_hit)
                    }
                    Line::Node {
                        text,
                        tone,
                        depth,
                        fold,
                        key,
                        icon,
                        agent,
                        hides,
                        hit: row_hit,
                        selected,
                        trailing,
                        word,
                        open,
                    } => {
                        // Leaves carry an icon in the caret's slot so titles line up.
                        let options = egui_antd::TreeItemOptions {
                            selected: *selected,
                            depth: *depth,
                            indent: Some(INDENT),
                            expanded: *fold,
                            icon: Some(*icon),
                            color: color(*tone),
                            trailing: (!trailing.is_empty()).then_some(trailing),
                            trailing_color: word.as_ref().map(|(text, ink)| (text.as_str(), *ink)),
                            end: open.is_some().then(|| end(agent)),
                            ..Default::default()
                        };
                        let response = egui_antd::tree_item(ui, text, options);
                        if *hides {
                            hides_bar(ui, response.rect);
                        }
                        if response.clicked() {
                            // The caret sits in the first row-height of the node's indent.
                            let caret = response.rect.left()
                                + 4.0
                                + *depth as f32 * INDENT
                                + response.rect.height();
                            let on_caret = fold.is_some()
                                && response
                                    .interact_pointer_pos()
                                    .is_some_and(|pos| pos.x < caret);
                            let on_open = open.is_some()
                                && response
                                    .interact_pointer_pos()
                                    .is_some_and(|pos| pos.x > response.rect.right() - mark);
                            *hit = Some(match row_hit {
                                _ if on_caret => Hit::Fold(key.clone()),
                                // `>_` opens the agent alone.
                                _ if on_open => open.clone().unwrap_or(row_hit.clone()),
                                row_hit => row_hit.clone(),
                            });
                        }
                        (response, row_hit)
                    }
                };
                rows.rows.push(Row {
                    hit: row_hit.clone(),
                    fold: match line {
                        Line::Node { fold, key, .. } => fold.map(|open| (key.clone(), open)),
                        _ => None,
                    },
                    open: match line {
                        Line::Node { open, .. } => open.clone(),
                        _ => None,
                    },
                });
                if reveal && line.has_center() {
                    response.scroll_to_me(None);
                }
                if keys.on(row_hit) {
                    super::app_nmk_keys::mark(ui, response.rect);
                    if keys.follow {
                        response.scroll_to_me(None);
                    }
                }
                if response.secondary_clicked() {
                    match row_hit {
                        Hit::Agent(id) => {
                            *hit = Some(Hit::Menu(id.clone()));
                        }
                        Hit::Node(node) | Hit::Doc(node) => {
                            *hit = Some(Hit::DocMenu(node.clone()));
                        }
                        _ => {}
                    }
                }
            }
        });
    rows
}
