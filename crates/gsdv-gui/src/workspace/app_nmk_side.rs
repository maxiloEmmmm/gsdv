//! The left column of the desktop NMK view (docs/nmk-v2.md §7): 「概览」 and the NS list with
//! 「+ NS」, the shown NS's vertical tabs N / M / 文档 and the tab's rows, and below the global 待确认 list
//! grouped by NS and the document change feed. Painting only: it reports the row clicked
//! ([`Hit`]); the view applies it.
use super::app_nmk::NmkGui;
use super::*;
use gsdv_core::ago::ago;
use gsdv_core::nmk_read::{Flight, Live};
use gsdv_core::nmk_view::{Center, NmkView, NsView, OpEntry, QuestionView};

/// Width of the NS list in points, e.g. "Main  ?2 Δ1".
const NS_WIDTH: f32 = 168.0;

/// Width of the tab column in points, e.g. "Documents".
const TAB_WIDTH: f32 = 84.0;

/// Indent of one document tree level in points.
const INDENT: f32 = 16.0;

/// The tabs of an NS, e.g. Documents for 文档.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Tab {
    /// Its N.
    #[default]
    N,
    /// Its M.
    M,
    /// 文档: its unfinished document tree.
    Documents,
}

/// What a click in the view does, e.g. Pending("d1").
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Hit {
    /// 「概览」: the overview page opens in the center.
    Overview,
    /// An NS row: its tabs show and its main dialogue opens, e.g. Ns("main").
    Ns(String),
    /// 「+ NS」: the form for a new NS.
    NewNs,
    /// 「角色设置」: the role settings dialog.
    Settings,
    /// 「暂停工作区」: asks, then landing and `--cmd` runs stop.
    Pause,
    /// An entry of an agent's menu (right click on its row or terminal), e.g. ("m1", Stop).
    Op(String, OpEntry),
    /// A tab of the shown NS.
    Tab(Tab),
    /// `>_` of an N or M: its terminal opens, e.g. Agent("n1").
    Agent(String),
    /// A document of tab N without an N yet: its N is created and opens, e.g. Node("shop#p1/t1").
    Node(String),
    /// The fold caret of a document node, by spec ID, or 「已完成 N 个」, e.g. Fold("shop#p1").
    Fold(String),
    /// A document node: its document opens in the center, e.g. Doc("shop#p1/t1").
    Doc(String),
    /// A 待确认 item: the click flow, e.g. Pending("d1").
    Pending(String),
    /// A 文档变更 row: its commit's revision opens in the center, e.g. Revision(17).
    Revision(u64),
    /// 「确认恢复」 of the workspace pause.
    Resume,
    /// 「Close」 of the detail panel.
    CloseDetail,
    /// 「Close」 of the center (the agent keeps running).
    CloseCenter,
}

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
        /// Leading icon, e.g. an agent's process state.
        icon: Option<egui_antd::OfficialIcon>,
        /// What a click does.
        hit: Hit,
        /// Highlighted, e.g. the item whose detail is open.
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
        /// What a click beside the caret does, e.g. Doc("shop#p1/t1").
        hit: Hit,
        /// Highlighted: what the center shows.
        selected: bool,
        /// Dimmed text at the right edge, e.g. "In use >_"; empty shows none.
        trailing: String,
    },
}

/// Paint the column into `ui` and report a click into `hit`. Example: Main with tab N ->
/// "NS", "Overview", "Main ?1 Δ0", "+ NS", "N", "M", "Documents", "Main / N", "n1 · ui" "In use >_", …,
/// "Pending (1)", "Main", "d1 m1 …".
pub(super) fn side(
    ui: &mut Ui,
    model: &NmkView,
    state: &mut NmkGui,
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    let height = ui.available_height();
    StripBuilder::new(ui)
        .clip(true)
        .size(Size::exact((height * 0.6).max(160.0).min(height)))
        .size(Size::exact(9.0))
        .size(Size::remainder())
        .vertical(|mut strip| {
            strip.strip(|builder| {
                builder
                    .size(Size::exact(NS_WIDTH))
                    .size(Size::exact(TAB_WIDTH))
                    .size(Size::remainder())
                    .horizontal(|mut strip| {
                        strip.cell(|ui| ns_list(ui, model, state, language, hit));
                        strip.cell(|ui| tabs(ui, state, language, hit));
                        strip.cell(|ui| tab_rows(ui, model, state, language, hit));
                    });
            });
            strip.cell(|ui| {
                egui_antd::divider(ui, None);
            });
            strip.cell(|ui| {
                let lines = bottom_lines(model, language);
                paint_lines(ui, "nmk-pending-list", &lines, (model, language), hit);
            });
        });
}

/// The age of `at` for a row, e.g. 12 min ago -> "12 min ago"; None -> "".
fn age(at: Option<u64>, language: AppLanguage) -> String {
    at.map_or_else(String::new, |at| {
        ago(language, gsdv_core::file_sink::now_ms(), at)
    })
}

/// The entries of agent `id`'s menu inside an open context menu. Example: m1 with c34 open ->
/// "Restart", "New session…", "Stop"; a click on Stop -> Op("m1", Stop with its question).
pub(super) fn agent_menu(
    ui: &mut Ui,
    model: &NmkView,
    id: &str,
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    for entry in model.agent_ops(id, language) {
        if egui_antd::menu_action(ui, entry.label).clicked() {
            *hit = Some(Hit::Op(id.to_owned(), entry));
            ui.close();
        }
    }
}

/// 「概览」, the NS rows (main dialogue state icon, name, pending and in-flight counts, marks), then
/// 「+ NS」, 「角色设置」 and 「暂停工作区」 (gone while paused). Example: ["NS", "Overview", "Main ?2 Δ1 !",
/// "Search ?0 Δ0", "+ NS", "Role settings", "Pause workspace"].
fn ns_list(
    ui: &mut Ui,
    model: &NmkView,
    state: &NmkGui,
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    egui_antd::typography(ui, egui_antd::TextKind::Strong, "NS");
    egui_antd::AntScrollArea::vertical()
        .id_salt("nmk-ns-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let options = egui_antd::TreeItemOptions {
                selected: model.center == Center::Overview,
                icon: egui_antd::OfficialIcon::find("dashboard", egui_antd::IconStyle::Outlined),
                ..Default::default()
            };
            if egui_antd::tree_item(ui, i18n::text(language, "Overview"), options).clicked() {
                *hit = Some(Hit::Overview);
            }
            for ns in &model.ns {
                let counts = ns_counts(ns);
                let response = egui_antd::tree_item(
                    ui,
                    &ns.label,
                    egui_antd::TreeItemOptions {
                        selected: ns.id == state.ns,
                        icon: Some(live_icon(ns.main_live)),
                        trailing: Some(&counts),
                        ..Default::default()
                    },
                );
                if response.clicked() {
                    *hit = Some(Hit::Ns(ns.id.clone()));
                }
                egui_antd::context_menu(ui, &response, |ui| {
                    agent_menu(ui, model, &ns.main, language, hit);
                });
            }
            let mut actions = vec![
                ("+ NS", Hit::NewNs),
                (i18n::text(language, "Role settings"), Hit::Settings),
            ];
            if model.pause.is_none() {
                actions.push((i18n::text(language, "Pause workspace"), Hit::Pause));
            }
            for (label, action) in actions {
                let options = egui_antd::TreeItemOptions {
                    color: Some(theme::primary()),
                    ..Default::default()
                };
                if egui_antd::tree_item(ui, label, options).clicked() {
                    *hit = Some(action);
                }
            }
        });
}

/// The vertical tabs of the shown NS. Example: tab M on -> "N", ["M"], "Documents".
fn tabs(ui: &mut Ui, state: &NmkGui, language: AppLanguage, hit: &mut Option<Hit>) {
    ui.add_space(egui_antd::ThemeMetrics::current(ui).height(egui_antd::Size::Small));
    for tab in [Tab::N, Tab::M, Tab::Documents] {
        let response = egui_antd::tree_item(
            ui,
            tab_name(tab, language),
            egui_antd::TreeItemOptions {
                selected: state.tab == tab,
                ..Default::default()
            },
        );
        if response.clicked() {
            *hit = Some(Hit::Tab(tab));
        }
    }
}

/// The shown tab's title and rows. Example: Main on M -> "Main / M", "m1 · alpha  >_
/// Running", "   K 1 · Unread 0 [Stalled]", "   c3 Developing k13".
fn tab_rows(
    ui: &mut Ui,
    model: &NmkView,
    state: &NmkGui,
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    let Some(ns) = model.ns(&state.ns) else {
        return;
    };
    egui_antd::typography(
        ui,
        egui_antd::TextKind::Strong,
        format!("{} / {}", ns.label, tab_name(state.tab, language)),
    );
    // The main dialogue has no row of its own in the tabs: what it needs comes first in each.
    let mut lines: Vec<Line> = note_lines(ns, &ns.main).collect();
    lines.extend(match state.tab {
        Tab::N => n_lines(model, ns, &state.unfolded, language),
        Tab::M => m_lines(model, ns, language),
        Tab::Documents => doc_lines(model, ns, &state.unfolded, language),
    });
    paint_lines(ui, "nmk-tab-rows", &lines, (model, language), hit);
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
fn live_icon(live: Live) -> egui_antd::OfficialIcon {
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

/// An NS row's counts and marks (Δ in flight, ! 停摆, ~ 疑似空转, R a "which M" question).
/// Example: 2 pending, 1 in flight, stalled -> "?2 Δ1 !".
fn ns_counts(ns: &NsView) -> String {
    let mut text = format!("?{} Δ{}", ns.pending.len(), ns.in_flight.len());
    let marks: String = [(ns.stall, '!'), (ns.spin, '~'), (ns.route > 0, 'R')]
        .into_iter()
        .filter_map(|(on, mark)| on.then_some(mark))
        .collect();
    if !marks.is_empty() {
        text.push(' ');
        text.push_str(&marks);
    }
    text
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
/// c3 developing by k13 for 12 min) -> "   c3 Developing k13 · 12 min ago".
fn flight_line(lead: &str, flight: &Flight, k: &str, language: AppLanguage) -> Line {
    let mut text = format!("{lead} {}{k}", flight.state.text(language));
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

/// The N tab ([`NmkView::n_lines`]): each document with its N's 在用 / 已休眠 and `>_` at the right
/// edge (「没有 M」 in place of the state: the icon tells that too), 「已完成 N 个」, the other N; a launch
/// failure under its N. Example: ["shop" ">_", "导出" "In use >_", "2 finished" (closed)].
fn n_lines(
    model: &NmkView,
    ns: &NsView,
    unfolded: &BTreeSet<String>,
    language: AppLanguage,
) -> Vec<Line> {
    let rows = model.n_lines(ns, unfolded, language);
    if rows.is_empty() {
        return vec![Line::Text(
            i18n::text(language, "No N yet").to_owned(),
            Tone::Muted,
        )];
    }
    let mut lines = Vec::new();
    for row in rows {
        let running = row.n.as_ref().is_some_and(|n| n.live.running);
        let trailing = match &row.n {
            _ if row.no_m => format!("{} >_", i18n::text(language, "No M")),
            Some(_) if running => format!("{} >_", i18n::text(language, "In use")),
            Some(_) => format!("{} >_", i18n::text(language, "Parked")),
            None if row.node => ">_".to_owned(),
            None => String::new(),
        };
        lines.push(Line::Node {
            text: row.text,
            tone: match row.n {
                _ if row.no_m => Tone::Warn,
                Some(_) if !running => Tone::Muted,
                None if !row.node => Tone::Muted,
                _ => Tone::Normal,
            },
            depth: row.depth,
            fold: row.fold,
            icon: row
                .n
                .as_ref()
                .map_or_else(|| outlined("file-text"), |n| live_icon(n.live)),
            hit: match (&row.n, row.node) {
                (Some(n), _) => Hit::Agent(n.id.clone()),
                (None, true) => Hit::Node(row.key.clone()),
                (None, false) => Hit::Fold(row.key.clone()),
            },
            selected: row
                .n
                .as_ref()
                .is_some_and(|n| model.center.agent() == Some(n.id.as_str())),
            key: row.key,
            trailing,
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

/// The M tab: each M with `>_`, its process, declared K, unread mail and marks, then its open
/// changes. Example: ["m1 · alpha  >_ Running", "   K 1 · Unread 0 [Unclaimed work]",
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
        lines.push(Line::Row {
            text: format!("{} · {}  >_ {}", m.id, m.label, i18n::text(language, state)),
            tone: if m.live.running {
                Tone::Normal
            } else {
                Tone::Muted
            },
            icon: Some(live_icon(m.live)),
            hit: Hit::Agent(m.id.clone()),
            selected: model.center.agent() == Some(m.id.as_str()),
            age: String::new(),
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
            let k = flight
                .k
                .as_deref()
                .map(|k| format!(" {k}"))
                .unwrap_or_default();
            let lead = format!("   {}", flight.change);
            lines.push(flight_line(&lead, flight, &k, language));
        }
        if let Some(status) = model.statuses.get(&m.id) {
            lines.push(Line::Text(format!("   {status}"), Tone::Muted));
        }
    }
    lines
}

/// 文档: the NS's unfinished document tree (folded until unfolded). Example: ["workspace"
/// (folded)].
fn doc_lines(
    model: &NmkView,
    ns: &NsView,
    unfolded: &BTreeSet<String>,
    language: AppLanguage,
) -> Vec<Line> {
    let mut lines = Vec::new();
    for (at, fold) in model.doc_rows(ns, unfolded) {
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
            hit: Hit::Doc(row.node.clone()),
            selected: false,
            trailing: if no_m {
                i18n::text(language, "No M").to_owned()
            } else {
                String::new()
            },
        });
    }
    lines
}

/// A 待确认 row: » marks its NS's focus, its age at the right edge, highlighted while its detail
/// is open. Example: "»d1 m1:k13 只导出 CSV 吗？   12 min ago".
fn question_line(model: &NmkView, question: &QuestionView, language: AppLanguage) -> Line {
    let text = question.text.lines().next().unwrap_or_default();
    Line::Row {
        text: format!(
            "{}{} {} {text}",
            if question.focus { "»" } else { "" },
            question.id,
            question.asker
        ),
        tone: Tone::Normal,
        icon: None,
        hit: Hit::Pending(question.id.clone()),
        selected: model
            .detail
            .as_ref()
            .is_some_and(|detail| detail.id == question.id),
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
            lines.push(question_line(model, question, language));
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
            icon: None,
            hit: Hit::Revision(change.id),
            selected: model.center.revision() == Some(change.id),
            age: String::new(),
        });
    }
    lines
}

/// Paint `lines` in a vertical scroll area and report a click. A click on a node's caret
/// folds it; elsewhere on the node does what the row is for; a right click on an agent's row opens
/// its menu. Example: a click on "d1 m1 …" -> Some(Pending("d1")).
fn paint_lines(
    ui: &mut Ui,
    id: &str,
    lines: &[Line],
    (model, language): (&NmkView, AppLanguage),
    hit: &mut Option<Hit>,
) {
    egui_antd::AntScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let color = |tone: Tone| match tone {
                Tone::Normal => None,
                Tone::Muted => Some(theme::muted()),
                Tone::Warn => Some(theme::warning()),
            };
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
                        icon,
                        hit: row_hit,
                        selected,
                        age,
                    } => {
                        let options = egui_antd::TreeItemOptions {
                            selected: *selected,
                            icon: *icon,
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
                        hit: row_hit,
                        selected,
                        trailing,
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
                            ..Default::default()
                        };
                        let response = egui_antd::tree_item(ui, text, options);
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
                            *hit = Some(if on_caret {
                                Hit::Fold(key.clone())
                            } else {
                                row_hit.clone()
                            });
                        }
                        (response, row_hit)
                    }
                };
                if let Hit::Agent(id) = row_hit {
                    egui_antd::context_menu(ui, &response, |ui| {
                        agent_menu(ui, model, id, language, hit);
                    });
                }
            }
        });
}
