//! The left column of the desktop NMK view (docs/nmk-v2.md §7): the NS list with 「+ NS」, the
//! shown NS's vertical tabs N / M / 概览 and the tab's rows, and below the global 待确认 list
//! grouped by NS and the document change feed. Painting only: it reports the row clicked
//! ([`Hit`]); the view applies it.
use super::app_nmk::NmkGui;
use super::*;
use gsdv_core::nmk_read::Live;
use gsdv_core::nmk_view::{NmkView, NsView, QuestionView};

/// Width of the NS list in points, e.g. "Main  ?2 Δ1".
const NS_WIDTH: f32 = 168.0;

/// Width of the tab column in points, e.g. "Overview".
const TAB_WIDTH: f32 = 84.0;

/// Indent of one 概览 tree level in points.
const INDENT: f32 = 16.0;

/// The tabs of an NS, e.g. Overview for 概览.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Tab {
    /// Its N.
    #[default]
    N,
    /// Its M.
    M,
    /// 概览: in-flight changes, its 待确认, its unfinished document tree.
    Overview,
}

/// What a click in the view does, e.g. Pending("d1").
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Hit {
    /// An NS row: its tabs show and its main dialogue opens, e.g. Ns("main").
    Ns(String),
    /// 「+ NS」: the form for a new NS.
    NewNs,
    /// A tab of the shown NS.
    Tab(Tab),
    /// `>_` of an N or M: its terminal opens, e.g. Agent("n1").
    Agent(String),
    /// The fold caret of a 概览 node, by spec ID, e.g. Fold("shop#p1").
    Fold(String),
    /// A 概览 node: its document opens in the center, e.g. Doc("shop#p1/t1").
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
    },
    /// A 概览 document node, e.g. "导出 Δ1" at depth 2, folded.
    Node {
        /// Its text with marks, e.g. "导出 Δ1 R".
        text: String,
        /// Its depth under the tree's top.
        depth: usize,
        /// Some(open) when shown rows sit under it; None for a leaf or a reference.
        fold: Option<bool>,
        /// Its spec ID, e.g. "shop#p1/t1".
        node: String,
        /// A reference row: a part in another repository (dimmed, link icon).
        reference: bool,
    },
}

/// Paint the column into `ui` and report a click into `hit`. Example: Main with tab N ->
/// "NS", "Main ?1 Δ0", "+ NS", "N", "M", "Overview", "Main / N", "n1 · ui  >_ In use", …,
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
                        strip.cell(|ui| ns_list(ui, model, state, hit));
                        strip.cell(|ui| tabs(ui, state, language, hit));
                        strip.cell(|ui| tab_rows(ui, model, state, language, hit));
                    });
            });
            strip.cell(|ui| {
                egui_antd::divider(ui, None);
            });
            strip.cell(|ui| {
                let lines = bottom_lines(model, language);
                paint_lines(ui, "nmk-pending-list", &lines, hit);
            });
        });
}

/// The NS rows (main dialogue state icon, name, pending and in-flight counts, marks) and
/// 「+ NS」. Example: ["NS", "Main ?2 Δ1 !", "Search ?0 Δ0", "+ NS"].
fn ns_list(ui: &mut Ui, model: &NmkView, state: &NmkGui, hit: &mut Option<Hit>) {
    egui_antd::typography(ui, egui_antd::TextKind::Strong, "NS");
    egui_antd::AntScrollArea::vertical()
        .id_salt("nmk-ns-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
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
            }
            let add = egui_antd::tree_item(
                ui,
                "+ NS",
                egui_antd::TreeItemOptions {
                    color: Some(theme::primary()),
                    ..Default::default()
                },
            );
            if add.clicked() {
                *hit = Some(Hit::NewNs);
            }
        });
}

/// The vertical tabs of the shown NS. Example: tab M on -> "N", ["M"], "Overview".
fn tabs(ui: &mut Ui, state: &NmkGui, language: AppLanguage, hit: &mut Option<Hit>) {
    ui.add_space(egui_antd::ThemeMetrics::current(ui).height(egui_antd::Size::Small));
    for tab in [Tab::N, Tab::M, Tab::Overview] {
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
    let lines = match state.tab {
        Tab::N => n_lines(model, ns, language),
        Tab::M => m_lines(model, ns, language),
        Tab::Overview => overview_lines(model, ns, &state.unfolded, language),
    };
    paint_lines(ui, "nmk-tab-rows", &lines, hit);
}

/// A tab's name, e.g. Overview -> "Overview" (概览 in Chinese).
fn tab_name(tab: Tab, language: AppLanguage) -> &'static str {
    match tab {
        Tab::N => "N",
        Tab::M => "M",
        Tab::Overview => i18n::text(language, "Overview"),
    }
}

/// A process as an icon (the UI fonts have no status glyphs): sync in a turn, check running,
/// pause not running. Example: idle -> check-circle.
fn live_icon(live: Live) -> egui_antd::OfficialIcon {
    let (name, style) = if live.busy {
        ("sync", egui_antd::IconStyle::Outlined)
    } else if live.running {
        ("check-circle", egui_antd::IconStyle::Filled)
    } else {
        ("pause-circle", egui_antd::IconStyle::Outlined)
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

/// The N tab: each N with `>_` and 在用 / 已休眠, and a launch failure under it.
/// Example: ["n1 · ui  >_ In use"].
fn n_lines(model: &NmkView, ns: &NsView, language: AppLanguage) -> Vec<Line> {
    if ns.n.is_empty() {
        return vec![Line::Text(
            i18n::text(language, "No N yet").to_owned(),
            Tone::Muted,
        )];
    }
    let mut lines = Vec::new();
    for n in &ns.n {
        let state = if n.live.running { "In use" } else { "Parked" };
        lines.push(Line::Row {
            text: format!("{} · {}  >_ {}", n.id, n.label, i18n::text(language, state)),
            tone: if n.live.running {
                Tone::Normal
            } else {
                Tone::Muted
            },
            icon: Some(live_icon(n.live)),
            hit: Hit::Agent(n.id.clone()),
            selected: model.center.agent() == Some(n.id.as_str()),
        });
        if let Some(status) = model.statuses.get(&n.id) {
            lines.push(Line::Text(format!("   {status}"), Tone::Muted));
        }
    }
    lines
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
        });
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
            lines.push(Line::Text(
                format!("   {} {}{k}", flight.change, flight.state.text(language)),
                if flight.unclaimed {
                    Tone::Warn
                } else {
                    Tone::Normal
                },
            ));
        }
        if let Some(status) = model.statuses.get(&m.id) {
            lines.push(Line::Text(format!("   {status}"), Tone::Muted));
        }
    }
    lines
}

/// 概览: the NS's in-flight changes, its 待确认 and its unfinished document tree (folded until
/// unfolded). Example: ["In flight", "  c3 m1 Developing", "Pending (1)", "d1 …",
/// "Documents", "workspace" (folded)].
fn overview_lines(
    model: &NmkView,
    ns: &NsView,
    unfolded: &BTreeSet<String>,
    language: AppLanguage,
) -> Vec<Line> {
    let mut lines = vec![Line::Head(i18n::text(language, "In flight").to_owned())];
    for flight in &ns.in_flight {
        lines.push(Line::Text(
            format!(
                "  {} {} {}",
                flight.change,
                flight.m,
                flight.state.text(language)
            ),
            if flight.unclaimed {
                Tone::Warn
            } else {
                Tone::Normal
            },
        ));
    }
    lines.push(Line::Head(i18n::text_with_arg(
        language,
        "Pending ({count})",
        "{count}",
        ns.pending.len().to_string(),
    )));
    for question in &ns.pending {
        lines.push(question_line(model, question));
    }
    lines.push(Line::Head(i18n::text(language, "Documents").to_owned()));
    for (at, fold) in model.overview_rows(ns, unfolded) {
        let row = &model.tree[at];
        let mut text = row.title.clone();
        let open_changes = row.flights.len() + row.in_flight_below;
        if open_changes > 0 {
            text.push_str(&format!(" Δ{open_changes}"));
        }
        if row.route.is_some() {
            text.push_str(" R");
        }
        lines.push(Line::Node {
            text,
            depth: row.depth,
            fold,
            node: row.node.clone(),
            reference: row.reference,
        });
    }
    lines
}

/// A 待确认 row: » marks its NS's focus, highlighted while its detail is open.
/// Example: "»d1 m1:k13 只导出 CSV 吗？".
fn question_line(model: &NmkView, question: &QuestionView) -> Line {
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
            lines.push(question_line(model, question));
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
        });
    }
    lines
}

/// Paint `lines` in a vertical scroll area and report a click. A click on a node's caret
/// folds it; elsewhere on the node opens its document. Example: a click on "d1 m1 …" ->
/// Some(Pending("d1")).
fn paint_lines(ui: &mut Ui, id: &str, lines: &[Line], hit: &mut Option<Hit>) {
    egui_antd::AntScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for line in lines {
                match line {
                    Line::Head(text) => {
                        egui_antd::typography(ui, egui_antd::TextKind::Strong, text);
                    }
                    Line::Text(text, tone) => {
                        let kind = match tone {
                            Tone::Normal => egui_antd::TextKind::Body,
                            Tone::Muted => egui_antd::TextKind::Secondary,
                            Tone::Warn => egui_antd::TextKind::Warning,
                        };
                        egui_antd::typography(ui, kind, text);
                    }
                    Line::Row {
                        text,
                        tone,
                        icon,
                        hit: row_hit,
                        selected,
                    } => {
                        let color = match tone {
                            Tone::Normal => None,
                            Tone::Muted => Some(theme::muted()),
                            Tone::Warn => Some(theme::warning()),
                        };
                        let response = egui_antd::tree_item(
                            ui,
                            text,
                            egui_antd::TreeItemOptions {
                                selected: *selected,
                                icon: *icon,
                                color,
                                ..Default::default()
                            },
                        );
                        if response.clicked() {
                            *hit = Some(row_hit.clone());
                        }
                    }
                    Line::Node {
                        text,
                        depth,
                        fold,
                        node,
                        reference,
                    } => {
                        // Leaves carry an icon in the caret's slot so titles line up.
                        let leaf = if *reference { "link" } else { "file-text" };
                        let response = egui_antd::tree_item(
                            ui,
                            text,
                            egui_antd::TreeItemOptions {
                                depth: *depth,
                                indent: Some(INDENT),
                                expanded: *fold,
                                icon: egui_antd::OfficialIcon::find(
                                    leaf,
                                    egui_antd::IconStyle::Outlined,
                                ),
                                color: reference.then(theme::muted),
                                ..Default::default()
                            },
                        );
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
                                Hit::Fold(node.clone())
                            } else {
                                Hit::Doc(node.clone())
                            });
                        }
                    }
                }
            }
        });
}
