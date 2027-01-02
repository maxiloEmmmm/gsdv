//! The left part of the desktop NMK view (docs/nmk-v2.md §7): the NS as tabs
//! ([`app_nmk_ns_tabs`](super::app_nmk_ns_tabs)), the shown NS's tabs N / M / 文档 / 机器 side by side, the
//! filters of tab N as chips and the tab's rows, and below the global 待确认 list grouped by NS and the
//! document change feed. It says what the rows are ([`super::app_nmk_rows`] paints them) and reports
//! what is clicked ([`Hit`]); the view applies it.
use super::app_nmk::NmkGui;
use super::app_nmk_keys::{Row, Rows, TABS, mark};
use super::app_nmk_rows::{Chip, Item, Lead, Line, Tag, Tone, chips, list, outlined};
use super::*;
use gsdv_core::ago::ago;
use gsdv_core::nmk_machines::{MachineLine, Machines, Taken};
use gsdv_core::nmk_model::NmkFolds;
use gsdv_core::nmk_read::{Flight, Live};
use gsdv_core::nmk_view::{
    ACTIVE_KEY, DocKind, IDLE_KEY, MenuEntry, NmkView, NsView, QuestionView, Shown, Tint,
};

/// Height of the bar with the tabs N / M / 文档 / 机器 in points.
const TABS_HEIGHT: f32 = 22.0;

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
    ui.spacing_mut().item_spacing.y = 0.0;
    let whole = ui.available_height();
    let top = ui.cursor().top();
    super::app_nmk_ns_tabs::ns_tabs(ui, model, state, language, hit);
    ui.add_space(4.0);
    tabs(ui, state, language, hit);
    ui.add_space(4.0);
    let mut rows = Vec::new();
    if state.tab == Tab::N
        && let Some(ns) = model.ns(&state.ns)
    {
        let filters = filters(model, ns, folds, language);
        chips(ui, &filters, &state.keys, &mut rows, hit);
        ui.add_space(4.0);
    }
    // The lists under the NS keep their share of the whole height.
    let used = ui.cursor().top() - top;
    let height = ui.available_height();
    let upper = (whole * 0.6 - used).max(140.0).min(height);
    StripBuilder::new(ui)
        .clip(true)
        .size(Size::exact(upper))
        .size(Size::exact(7.0))
        .size(Size::remainder())
        .vertical(|mut strip| {
            strip.cell(|ui| tab_rows(ui, model, (state, folds), rows, language, hit));
            strip.cell(|ui| {
                let rule = ui.max_rect();
                let line = Stroke::new(1.0, theme::border());
                ui.painter().hline(rule.x_range(), rule.top() + 3.0, line);
            });
            strip.cell(|ui| {
                let lines = bottom_lines(model, language);
                let mut shown = Rows::default();
                let cursor = (&state.keys, false);
                list(ui, "nmk-pending-list", &lines, cursor, &mut shown, hit);
                state.keys.list = shown;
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

/// The tabs of the shown NS, side by side on one ground as wide as the lists, the chosen one raised.
/// Example: tab M on -> "N", ["M"], "Documents", "Machines".
fn tabs(ui: &mut Ui, state: &NmkGui, language: AppLanguage, hit: &mut Option<Hit>) {
    let size = egui::vec2(ui.available_width() - 8.0, TABS_HEIGHT);
    let (bar, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(bar, 5.0, theme::surface());
    let width = bar.width() / TABS.len() as f32;
    for (at, tab) in TABS.into_iter().enumerate() {
        let left = bar.left() + width * at as f32;
        let rect = Rect::from_min_size(egui::pos2(left, bar.top()), egui::vec2(width, TABS_HEIGHT));
        let rect = rect.shrink(2.0);
        let name = tab_name(tab, language);
        let on = state.tab == tab;
        let id = ui.scope_id().with(("nmk-tab", name));
        let response = ui.interact(rect, id, Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
        let ink = match on {
            true => {
                let edge = Stroke::new(1.0, theme::primary_border());
                let ground = theme::primary_soft();
                let inside = egui::StrokeKind::Inside;
                ui.painter().rect(rect, 4.0, ground, edge, inside);
                theme::primary()
            }
            false if response.hovered() => {
                ui.painter().rect_filled(rect, 4.0, theme::hover());
                theme::text()
            }
            false => theme::muted(),
        };
        let font = egui::FontId::proportional(12.0);
        let center = egui::Align2::CENTER_CENTER;
        ui.painter().text(rect.center(), center, name, font, ink);
        if state.keys.on(&Hit::Tab(tab)) {
            mark(ui, rect);
        }
        if response.clicked() {
            *hit = Some(Hit::Tab(tab));
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
}

/// The filters of tab N: the boxes among its lines, by a short name. Example: 3 steps not begun, 1 N
/// running -> [未激活 3, 活跃 1].
fn filters(model: &NmkView, ns: &NsView, folds: &NmkFolds, language: AppLanguage) -> Vec<Chip> {
    let rows = model.n_lines(ns, folds, language).into_iter();
    rows.filter_map(|row| {
        let name = match row.key.as_str() {
            IDLE_KEY => "Inactive",
            ACTIVE_KEY => "Running N",
            _ => "Finished",
        };
        Some(Chip {
            name: i18n::text(language, name),
            tip: row.text,
            count: row.count,
            on: row.check?,
            hit: Hit::Fold(row.key),
        })
    })
    .collect()
}

/// The shown tab's rows; `above` are those of the filters, for the keyboard. Example: Main on M ->
/// "m1 · alpha", "Running", then "K 1 · Unread 0", then "c3 导出按钮" "Developing".
fn tab_rows(
    ui: &mut Ui,
    model: &NmkView,
    (state, folds): (&mut NmkGui, &NmkFolds),
    above: Vec<Row>,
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
        Tab::Machines => machine_lines(&state.machines, folds, language),
    });
    // The open agent's row comes into view once: then the wheel is the user's.
    let center = model.center.agent();
    let own = lines
        .iter()
        .any(|line| matches!(line, Line::Item(item) if item.has_center()));
    let reveal = own && state.revealed.as_deref() != center;
    if reveal {
        state.revealed = center.map(str::to_owned);
    }
    let mut rows = Rows {
        rows: above,
        ..Rows::default()
    };
    let cursor = (&state.keys, reveal);
    list(ui, "nmk-tab-rows", &lines, cursor, &mut rows, hit);
    state.keys.tab = rows;
}

/// A tab's name, e.g. Documents -> "Documents" (文档 in Chinese).
fn tab_name(tab: Tab, language: AppLanguage) -> &'static str {
    match tab {
        Tab::N => "N",
        Tab::M => "M",
        Tab::Documents => i18n::text(language, "Documents"),
        Tab::Machines => i18n::text(language, "Machines"),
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

/// An open change under its M: the step it is of, its state, who works on it and since when. Example:
/// c3 of 「导出按钮」, developing by k13 for 12 min -> "c3" "导出按钮", [Developing], "◐ k13 · 12 min ago",
/// without the ◐ while m1 is in no turn.
fn flight_line(model: &NmkView, flight: &Flight, language: AppLanguage) -> Line {
    let step = model.tree.iter().find(|row| row.node == flight.node);
    let mut item = Item::new(step.map_or("", |row| row.title.as_str()), None);
    item.before.clone_from(&flight.change);
    item.depth = 1;
    let color = Tint::of(&flight.state).map(tint);
    item.lead = Lead::Dot(color);
    item.tags.push(Tag {
        text: flight.state.text(language),
        color: match flight.unclaimed {
            true => Some(theme::warning()),
            false => color,
        },
    });
    let since = age(flight.since, language);
    let who = [flight.k_text(), since];
    let who: Vec<&str> = who
        .iter()
        .map(String::as_str)
        .filter(|part| !part.is_empty())
        .collect();
    if !who.is_empty() {
        item.tags.push(Tag::quiet(who.join(" · ")));
    }
    Line::Item(Box::new(item))
}

/// The N tab ([`NmkView::n_lines`]) without its filters: each document with its caret and title, what
/// is under and with it as tags, its N's state and the button that opens it, then the other N; a
/// launch failure under its N. Example: ["shop", "导出" [7] [Developing] "Active" ●].
fn n_lines(model: &NmkView, ns: &NsView, folds: &NmkFolds, language: AppLanguage) -> Vec<Line> {
    let rows = model.n_lines(ns, folds, language);
    if rows.is_empty() {
        return vec![empty("No N yet", language)];
    }
    let word = |source| i18n::text(language, source);
    let mut lines = Vec::new();
    for row in rows.into_iter().filter(|row| row.check.is_none()) {
        let below = row.below.clone().unwrap_or_default();
        let hit = match (&row.n, &row.file) {
            (_, Some(file)) => Hit::File(file.clone()),
            // Its text is the document; its agent opens by the button.
            _ if row.node => Hit::Doc(row.key.clone()),
            (Some(n), None) => Hit::Agent(n.id.clone()),
            (None, None) => Hit::Fold(row.key.clone()),
        };
        let color = row.tint.map(tint);
        let quiet = row.done || row.removed || row.folder || row.file.is_some();
        let mut item = Item::new(row.text, Some(hit));
        item.tone = match (row.no_m, quiet) {
            (true, _) => Tone::Warn,
            (false, true) => Tone::Muted,
            (false, false) => Tone::Normal,
        };
        item.depth = row.depth;
        item.fold = row.fold;
        item.lead = match (row.step, row.done, row.file.is_some(), row.node) {
            (true, false, ..) => Lead::Dot(color),
            (_, true, ..) => Lead::Empty,
            (_, _, true, _) => Lead::Icon(outlined("file-markdown"), theme::muted()),
            (_, _, _, true) => Lead::Icon(outlined("file-text"), theme::muted()),
            // An N by its name, without a document.
            _ => Lead::Icon(outlined("robot"), theme::muted()),
        };
        if below.steps > 0 {
            item.tags
                .push(Tag::new(below.steps.to_string(), theme::muted()));
        }
        if row.no_m {
            item.tags.push(Tag::new(word("No M"), theme::warning()));
        }
        // (The UI fonts have no ↻.)
        let progress = below.progress("Δ");
        if !progress.is_empty() {
            let color = below.tint.map_or(theme::muted(), tint);
            item.tags.push(Tag::new(progress, color));
        }
        if let Some(state) = row.state.filter(|state| !row.no_m && !state.is_empty()) {
            item.tags.push(Tag { text: state, color });
        }
        if row.active && !row.no_m {
            item.tags.push(Tag::quiet(word("Active")));
        }
        item.agent = below.live.or(row.n.as_ref().map(|n| n.live));
        (item.open, item.open_tip) = match (&row.n, row.node) {
            (Some(n), _) => (
                Some(Hit::Agent(n.id.clone())),
                word("Open the terminal of its N"),
            ),
            (None, true) => (
                Some(Hit::Node(row.key.clone())),
                word("Talk about it with an N of its own"),
            ),
            (None, false) => (None, ""),
        };
        item.key = row.key;
        item.selected = row.shown == Some(Shown::Here);
        item.hides = row.shown == Some(Shown::Below);
        lines.push(Line::Item(Box::new(item)));
        let Some(n) = &row.n else {
            continue;
        };
        lines.extend(notes(model.n_notes(&n.id)));
        if let Some(status) = model.statuses.get(&n.id) {
            lines.push(Line::Text(status.clone(), Tone::Muted));
        }
    }
    lines
}

/// What an empty list says, e.g. "No M yet".
fn empty(source: &'static str, language: AppLanguage) -> Line {
    Line::Text(i18n::text(language, source).to_owned(), Tone::Muted)
}

/// The M tab: each M with its process and the button that opens it, under it its declared K, unread mail
/// and marks, then its open changes. Example: ["m1 · alpha" "Running" ●, "K 1 · Unread 0" [Unclaimed
/// work], "c3" "导出按钮" [Developing]].
fn m_lines(model: &NmkView, ns: &NsView, language: AppLanguage) -> Vec<Line> {
    if ns.m.is_empty() {
        return vec![empty("No M yet", language)];
    }
    let word = |source| i18n::text(language, source);
    let mut lines = Vec::new();
    for m in &ns.m {
        let state = if m.live.running {
            "Running"
        } else if m.stopped_by_main {
            "Stopped"
        } else {
            "Not running"
        };
        let open = Hit::Agent(m.id.clone());
        let mut item = Item::new(format!("{} · {}", m.id, m.label), Some(open.clone()));
        item.lead = Lead::Icon(outlined("robot"), theme::muted());
        item.tags.push(Tag::quiet(word(state)));
        item.agent = Some(m.live);
        item.open = Some(open);
        item.open_tip = word("Open its terminal");
        item.key.clone_from(&m.id);
        item.selected = model.center.agent() == Some(m.id.as_str());
        lines.push(Line::Item(Box::new(item)));
        lines.extend(note_lines(ns, &m.id));
        let unread = m.unread.to_string();
        let unread = i18n::text_with_arg(language, "Unread {count}", "{count}", unread);
        let mut info = Item::new("", None);
        info.before = format!("K {} · {unread}", m.ks.len());
        info.depth = 1;
        let marks = [
            (m.stall, "Stalled"),
            (m.live.spinning, "Suspected spin"),
            (m.idle_unclaimed, "Unclaimed work"),
        ];
        for (_, mark) in marks.into_iter().filter(|(on, _)| *on) {
            info.tags.push(Tag::new(word(mark), theme::warning()));
        }
        lines.push(Line::Item(Box::new(info)));
        for flight in &m.flights {
            lines.push(flight_line(model, flight, language));
            if let Some(at) = &flight.at {
                lines.push(Line::Text(at.clone(), Tone::Muted));
            }
        }
        if let Some(status) = model.statuses.get(&m.id) {
            lines.push(Line::Text(status.clone(), Tone::Muted));
        }
    }
    lines
}

/// 文档: the NS's unfinished document tree and its `docs/` folders (folded until unfolded). Example: ["workspace"
/// (folded)].
fn doc_lines(model: &NmkView, ns: &NsView, folds: &NmkFolds, language: AppLanguage) -> Vec<Line> {
    let mut lines = Vec::new();
    for doc in model.doc_lines(ns, folds) {
        let (hit, icon) = match &doc.kind {
            DocKind::Node(at) => (Hit::Doc(model.tree[*at].node.clone()), "file-text"),
            DocKind::Folder => (Hit::Fold(doc.key.clone()), "folder"),
            DocKind::File(path) => (Hit::File(path.clone()), "file-markdown"),
        };
        let mut item = Item::new(doc.title.clone(), Some(hit));
        item.tone = Tone::Muted;
        item.depth = doc.depth;
        item.fold = doc.fold;
        item.lead = Lead::Icon(outlined(icon), theme::muted());
        item.key.clone_from(&doc.key);
        if let DocKind::Node(at) = &doc.kind {
            let row = &model.tree[*at];
            let no_m = row.marks_no_m(doc.fold);
            if row.reference {
                item.lead = Lead::Icon(outlined("link"), theme::muted());
            } else {
                item.tone = if no_m { Tone::Warn } else { Tone::Normal };
            }
            item.key.clone_from(&row.node);
            if no_m {
                let text = i18n::text(language, "No M");
                item.tags.push(Tag::new(text, theme::warning()));
            }
            let open_changes = row.flights.len() + row.in_flight_below;
            if open_changes > 0 {
                let text = format!("Δ{open_changes}");
                item.tags.push(Tag::new(text, theme::primary()));
            }
        }
        lines.push(Line::Item(Box::new(item)));
    }
    lines
}

/// 机器: each machine with how much of it is taken and who holds something there, what for and since
/// when, marked once their time is over; an opened one says where it is and what each holds; then who waits
/// for one and why. Example: ["lab1" [Free], "lab2" [Partly in use], "m1 / k4" "c12 upload" "12 min
/// ago", "Queue (1)", "t12" "c34 k13：tasks", "等 lab2：…"].
fn machine_lines(machines: &Machines, folds: &NmkFolds, language: AppLanguage) -> Vec<Line> {
    let color = |taken| match taken {
        Taken::Free => theme::success(),
        Taken::Partly => theme::warning(),
        Taken::Whole => theme::danger(),
        Taken::Off => theme::muted(),
    };
    let lines = gsdv_core::nmk_machines::lines(machines, folds, language);
    let lines = lines.into_iter().map(|line| match line {
        MachineLine::Say(text, problem) => match problem {
            true => Line::Text(text, Tone::Warn),
            false => Line::Text(text, Tone::Muted),
        },
        MachineLine::Machine(machine, open) => {
            let hit = Hit::Fold(machine.name.clone());
            let mut item = Item::new(machine.name.clone(), Some(hit));
            item.key.clone_from(&machine.name);
            item.fold = Some(open);
            let state = machine.taken.text(language);
            item.tags.push(Tag::new(state, color(machine.taken)));
            Line::Item(Box::new(item))
        }
        MachineLine::Holder(holder) => {
            let mut item = Item::new(holder.what.clone(), None);
            item.before.clone_from(&holder.who);
            item.depth = 1;
            if holder.late {
                item.tone = Tone::Warn;
                item.lead = Lead::Dot(Some(theme::danger()));
            }
            item.tags.push(Tag::quiet(age(holder.since, language)));
            Line::Item(Box::new(item))
        }
        MachineLine::Queue(text, stopped) => match stopped {
            true => Line::Text(text, Tone::Warn),
            false => Line::Group(text),
        },
        MachineLine::Wait(wait) => {
            let mut item = Item::new(wait.what.clone(), None);
            item.before.clone_from(&wait.id);
            item.tags.push(Tag::quiet(age(wait.since, language)));
            Line::Item(Box::new(item))
        }
        MachineLine::Why(text) => Line::Under(text.to_owned()),
        MachineLine::About(text) | MachineLine::Claims(text) => Line::Under(text),
    });
    lines.collect()
}

/// A 待确认 row, its age at the right edge. Example: "d1 m1:k13" "只导出 CSV 吗？" "12 min ago"; one that is
/// talked about is quiet and says so.
fn question_line(question: &QuestionView, language: AppLanguage) -> Line {
    let text = question.text.lines().next().unwrap_or_default();
    let mut item = Item::new(text, Some(Hit::Pending(question.id.clone())));
    item.before = format!("{} {}", question.id, question.asker);
    let color = match question.talking {
        true => theme::primary(),
        false => theme::warning(),
    };
    item.lead = Lead::Dot(Some(color));
    if question.talking {
        item.tone = Tone::Muted;
        let text = i18n::text(language, "in talk ");
        item.tags.push(Tag::new(text.trim(), color));
    }
    item.tags.push(Tag::quiet(age(Some(question.at), language)));
    Line::Item(Box::new(item))
}

/// The lower list: the global 待确认 grouped by NS, then the document change feed (what the user has not
/// opened with a dot, and counted; the one shown highlighted). Example: ["Pending" 2, "Main", "d1 …",
/// "d2 …", "Document changes" 1, "n1" "导出: …"].
fn bottom_lines(model: &NmkView, language: AppLanguage) -> Vec<Line> {
    let word = |source| i18n::text(language, source);
    let mut lines = vec![Line::Section {
        title: word("Pending").to_owned(),
        count: model.pending_total(),
        waits: true,
    }];
    for ns in model.pending_groups() {
        lines.push(Line::Group(ns.label.clone()));
        let questions = ns.pending.iter();
        lines.extend(questions.map(|question| question_line(question, language)));
    }
    if model.pending_total() == 0 {
        lines.push(empty("Nothing pending", language));
    }
    lines.push(Line::Section {
        title: word("Document changes").to_owned(),
        count: model.unread_changes(),
        waits: false,
    });
    if model.doc_changes.is_empty() {
        lines.push(empty("Nothing changed yet", language));
    }
    for change in &model.doc_changes {
        let text = format!("{}: {}", change.label, change.why);
        let mut item = Item::new(text, Some(Hit::Revision(change.id)));
        item.before.clone_from(&change.n);
        item.selected = model.center.revision() == Some(change.id);
        (item.tone, item.lead) = match change.read {
            true => (Tone::Muted, Lead::Dot(None)),
            false => (Tone::Normal, Lead::Dot(Some(theme::primary()))),
        };
        lines.push(Line::Item(Box::new(item)));
    }
    lines
}
