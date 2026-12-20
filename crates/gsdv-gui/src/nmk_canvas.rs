//! Desktop controls for the NMK document tree, manager tabs and worker cards.

pub mod kind_word;
mod replies;
mod title_activity;
mod tree;
mod workspace;
pub use workspace::summary as workspace_summary;

use egui::{
    Align, Align2, Layout, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use egui_antd as ant;
use gsdv_core::data::AppLanguage;
use gsdv_core::nmk_canvas::{CanvasCache, Graph, NmkCanvasAction, Node};
use gsdv_core::nmk_model::{NmkRequirement, NmkState};
use std::collections::BTreeSet;

/// The inputs from the workspace for one GUI render. Example: active M2 exposes only its K slots.
pub struct DesktopView<'a> {
    /// Rows with direct or descendant activity, e.g. a Task with an active Step N.
    pub active_titles: BTreeSet<&'a str>,
    /// Tree and grouping cache for this workspace.
    pub cache: &'a CanvasCache,
    /// Authoritative NMK domain state.
    pub state: &'a NmkState,
    /// Startup work agents wait for, shown under the manager tabs until it is done.
    pub startup: Option<&'a gsdv_core::nmk_startup::StartupTask>,
    /// Requirement tree read from Workflow.
    pub requirements: &'a [NmkRequirement],
    /// Repositories and reference graph of the same workflow load (coordination badges and the
    /// workspace aggregate).
    pub facts: &'a gsdv_core::workspace::nmk::SpecFacts,
    /// Last workflow node selected, e.g. keep its project visible when switching to a K.
    pub navigation: Option<&'a str>,
    /// Currently presented conversation.
    pub selected: Option<&'a str>,
    /// Active manager tab.
    pub active_manager: &'a str,
    /// Labels use the app's active language.
    pub language: AppLanguage,
    /// The workspace's path, which keys the tree's folds, e.g. "/w/orbitws".
    pub workspace: &'a std::path::Path,
    /// Ledger revision of this frame; a new one rebuilds the tree's rows, e.g. 42.
    pub ledger_rev: u64,
}

/// How a node's turns are going, painted as its activity dot (and status text where there is
/// room). Example: k4's turn ended with a 429 -> `Attention("provider 繁忙，30 秒后重试（第 1 次）：…")`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeActivity<'a> {
    /// No turn is running.
    Idle,
    /// A turn is running: the dot pulses in the primary color.
    Busy,
    /// The node needs attention: a provider failure ended its last turn and gsdv re-delivers
    /// after a backoff (O-21), or it is not ready (never connected, or its start failed, O-30);
    /// the text is the status the TUI shows in the terminal header.
    Attention(&'a str),
    /// A K idles after a turn without any protocol command while it holds an undelivered
    /// assignment (O-29); the text is the shared status 「空闲 · 未交付」.
    Undelivered(&'a str),
    /// A K waits for a free worktree, gave its tree up while held (O-47), or is held by a hold
    /// naming a change or decision (O-53); the text names its place or what it waits for, e.g.
    /// 「等 worktree：前面 1 个」, 「已让出 worktree · 等 c20」, 「等 d24」.
    Waiting(&'a str),
}

impl<'a> NodeActivity<'a> {
    /// Combine the runtime's busy flag, attention status (provider retry, not ready), the
    /// wait status and the undelivered mark; the attention wins, as in M's K profile.
    /// Example: `(true, Some("provider 繁忙…"), None, false)` -> `Attention`,
    /// `(false, None, Some("等 worktree：前面 0 个"), false)` -> `Waiting`,
    /// `(false, None, None, true)` -> `Undelivered("空闲 · 未交付")`.
    pub fn of(
        busy: bool,
        retry: Option<&'a str>,
        waiting: Option<&'a str>,
        undelivered: bool,
    ) -> Self {
        match (retry, waiting) {
            (Some(status), _) => Self::Attention(status),
            (None, _) if busy => Self::Busy,
            (None, Some(status)) => Self::Waiting(status),
            (None, None) if undelivered => {
                Self::Undelivered(gsdv_core::workspace::nmk::UNDELIVERED)
            }
            (None, None) => Self::Idle,
        }
    }

    /// The warning status shown on the card, if any. Example: `Attention("…429…")` ->
    /// `Some("…429…")`, `Undelivered("空闲 · 未交付")` -> `Some("空闲 · 未交付")`.
    fn retry(self) -> Option<&'a str> {
        match self {
            Self::Attention(status) | Self::Undelivered(status) | Self::Waiting(status) => {
                Some(status)
            }
            Self::Idle | Self::Busy => None,
        }
    }
}

/// Draw the cross-repository document tree, the reply area and the active manager group,
/// returning at most one command; a click on a question or document change row sets `open` to
/// that item (its N comes to the center, the item to the right panel).
pub fn show<'s>(
    ui: &mut Ui,
    view: DesktopView<'_>,
    open: &mut Option<gsdv_core::workspace::controller::ReplyItem>,
    activity: impl Fn(&str) -> NodeActivity<'s>,
    mut node_menu: impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    let graph = view
        .cache
        .columns(view.state, view.requirements, view.facts);
    let mut action = None;
    // Wide enough for the tree's full titles beside their statuses.
    let side = (ui.available_width() * 0.34)
        .clamp(300.0, 460.0)
        .min(ui.available_width() * 0.55);
    egui::Panel::left("nmk-workflow")
        .exact_size(side)
        .show(ui, |ui| {
            let upper = (ui.available_height() * 0.5).floor();
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), upper),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_height(upper);
                    ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                    action = tree::show(ui, &view, graph, &activity, &mut node_menu);
                },
            );
            ui.separator();
            // The reply area takes at most half of the lower area and scrolls; the manager
            // group (M tabs, K cards and their terminals) stays reachable below it (O-27).
            if let Some(restart) = replies::reply_area(ui, &view, open) {
                action = Some(restart);
            }
            if let Some(next) = manager_group(ui, &view, graph, &activity, &mut node_menu) {
                action = Some(next);
            }
        });
    action
}

/// Laid-out width of one line in `font`, e.g. "  (2)" in the button font -> about 30 px.
fn text_width(ui: &Ui, text: &str, font: &egui::FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::PLACEHOLDER)
        .size()
        .x
}

/// Fit a title into `room` px keeping its end, since the node name is last: drop leading
/// characters until "…" plus the rest fits; returns the text and whether it was cut. Example:
/// ("webapp / … / 读取设置", narrow) -> ("…/ 读取设置", true).
fn left_elide(ui: &Ui, text: &str, font: &egui::FontId, room: f32) -> (String, bool) {
    if text_width(ui, text, font) <= room {
        return (text.to_owned(), false);
    }
    let starts: Vec<usize> = text.char_indices().map(|(index, _)| index).collect();
    if starts.len() < 2 {
        return (text.to_owned(), false);
    }
    // Binary search the first start whose "…" + suffix fits; the last character always stays.
    let (mut low, mut high) = (1, starts.len() - 1);
    while low < high {
        let middle = (low + high) / 2;
        if text_width(ui, &format!("…{}", &text[starts[middle]..]), font) <= room {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    (format!("…{}", &text[starts[high]..]), true)
}

/// Fit a line into `room` px keeping its start, since the marker and the question lead: drop
/// trailing characters until the rest plus "…" fits; the hover holds the whole line. Example:
/// (" [详情] 任务存 JSON 文件还是 SQLite？（推荐：SQLite）", narrow) -> " [详情] 任务存 JSON…".
fn right_elide(ui: &Ui, text: &str, font: &egui::FontId, room: f32) -> String {
    if text_width(ui, text, font) <= room {
        return text.to_owned();
    }
    let ends: Vec<usize> = text.char_indices().map(|(index, _)| index).collect();
    // Binary search the longest prefix whose prefix + "…" fits; at least "…" stays.
    let (mut low, mut high) = (0, ends.len());
    while low < high {
        let middle = (low + high).div_ceil(2);
        let end = ends.get(middle).copied().unwrap_or(text.len());
        if text_width(ui, &format!("{}…", &text[..end]), font) <= room {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    let end = ends.get(low).copied().unwrap_or(text.len());
    format!("{}…", &text[..end])
}

/// Horizontal padding of a Small Ant button on each side, in px.
const TAB_PADDING: f32 = 8.0;

/// A manager tab's caption: its name, with the pause's confirmation request when it is that M's
/// and the question mark when it asked the user. Example: m2 "M2 · dark-mode" with the pause ->
/// "M2 · dark-mode · Needs confirmation"; m1 with a question -> "M1 · 问题".
fn manager_tab_name(view: &DesktopView<'_>, node: &Node) -> String {
    let confirmation = view
        .state
        .environment_pause
        .as_ref()
        .is_some_and(|pause| pause.manager == node.id);
    let name = if confirmation {
        format!(
            "{} · {}",
            node.label,
            gsdv_core::i18n::text(view.language, "Needs confirmation")
        )
    } else {
        node.label.clone()
    };
    asking_title(view.language, node, name)
}

/// An M's or K's caption with 「· 问题」 while it has a question for the user (its badge, like an
/// N row's). Example: (Chinese, k1 with d3, "K1 ui") -> "K1 ui · 问题"; without one -> "K1 ui".
fn asking_title(language: AppLanguage, node: &Node, name: String) -> String {
    if node.questions > 0 {
        format!("{name} · {}", gsdv_core::i18n::text(language, "Question"))
    } else {
        name
    }
}

/// The widest a tab name may be (px) so that every tab, each taking `chrome` px besides its
/// name, fits `room` px: unlimited when all fit whole, else the cap that cuts only the longer
/// names, all to the same width. Example: names [20, 150, 170], chrome 60, room 400 -> 100
/// (20 + 100 + 100 + 3 × 60 = 400); room 600 -> infinity.
fn tab_name_cap(names: &[f32], chrome: f32, room: f32) -> f32 {
    let mut sorted = names.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = room - chrome * names.len() as f32;
    if sorted.iter().sum::<f32>() <= left {
        return f32::INFINITY;
    }
    // Water-fill: the shorter names keep their width while the rest share what is left.
    for (index, width) in sorted.iter().enumerate() {
        let rest = (sorted.len() - index) as f32;
        if width * rest > left {
            return (left / rest).max(0.0);
        }
        left -= width;
    }
    f32::INFINITY
}

/// Draw the manager and worker group below any pending replies, e.g. M1 -> K1.
fn manager_group<'s>(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    graph: &Graph,
    activity: &impl Fn(&str) -> NodeActivity<'s>,
    mut node_menu: impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    let mut action = None;
    ui.spacing_mut().item_spacing.y = 4.0;
    if let Some(next) = manager_bar(ui, view, graph, activity, &mut node_menu) {
        action = Some(next);
    }
    if let Some(pause) = &view.state.environment_pause {
        ui.horizontal(|ui| {
            // The pause is the workspace's: any M's tab confirms the recovery.
            if ui
                .add(
                    ant::Button::new(gsdv_core::i18n::text(view.language, "Confirm recovery"))
                        .size(ant::Size::Small),
                )
                .clicked()
            {
                action = Some(NmkCanvasAction::ResumeEnvironment(
                    view.active_manager.to_owned(),
                ));
            }
            ant::typography(
                ui,
                ant::TextKind::Secondary,
                format!(
                    "{} · {} · {}",
                    gsdv_core::i18n::text(view.language, "Workspace paused"),
                    pause.reported_by,
                    pause.reason,
                ),
            );
        });
    }
    if let Some(task) = view.startup {
        ant::typography(ui, ant::TextKind::Warning, task.text(view.language));
    }
    let workers = graph.workers(view.active_manager);
    if !workers.is_empty() {
        const GAP: f32 = 8.0;
        const HEIGHT: f32 = 52.0;
        let columns = ((ui.available_width() + GAP) / (150.0 + GAP))
            .floor()
            .clamp(1.0, 4.0) as usize;
        let width = ((ui.available_width() - GAP * (columns - 1) as f32) / columns as f32).max(1.0);
        ui.spacing_mut().item_spacing.y = GAP;
        ant::AntScrollArea::vertical()
            .id_salt(("nmk-workers", view.active_manager))
            .auto_shrink([false, false])
            .show_rows(ui, HEIGHT, workers.len().div_ceil(columns), |ui, rows| {
                for row in rows {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        let first = workers.start + row * columns;
                        for node in &graph.nodes[first..(first + columns).min(workers.end)] {
                            let target = worker_card(
                                ui,
                                node,
                                &asking_title(view.language, node, node.label.clone()),
                                vec2(width, HEIGHT),
                                view.selected == Some(&node.id),
                                activity(&node.id),
                            );
                            if target.clicked() {
                                action = Some(NmkCanvasAction::Select(node.id.clone()));
                            }
                            ant::context_menu(ui, &target, |ui| node_menu(ui, &node.id));
                        }
                    });
                }
            });
    }
    action
}

/// Show compact manager tabs plus the visible settings and overflow entries.
fn manager_bar<'s>(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    graph: &Graph,
    activity: &impl Fn(&str) -> NodeActivity<'s>,
    node_menu: &mut impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    let theme = ant::Theme::current(ui);
    let mut action = None;
    let row = ui
        .horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        ant::Button::new(gsdv_core::i18n::text(view.language, "NMK Settings"))
                            .size(ant::Size::Small)
                            .variant(ant::ButtonVariant::Text),
                    )
                    .clicked()
                {
                    action = Some(NmkCanvasAction::Models);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    // Names ("M2 · dark-mode") show whole while the row has room for every
                    // tab; only when it has not are the longest cut, all to the same width,
                    // and their hover names them.
                    const GAP: f32 = 4.0;
                    let metrics = ant::ThemeMetrics::current(ui);
                    let font = metrics.font(ant::Size::Small);
                    let height = metrics.height(ant::Size::Small);
                    let terminal_width =
                        (text_width(ui, ">_", &font) + 2.0 * TAB_PADDING).max(height);
                    let chrome = 2.0 * TAB_PADDING + terminal_width + 2.0 * GAP;
                    let names: Vec<String> = graph.nodes[graph.managers.clone()]
                        .iter()
                        .map(|node| manager_tab_name(view, node))
                        .collect();
                    let widths: Vec<f32> = names
                        .iter()
                        .map(|name| text_width(ui, name, &font))
                        .collect();
                    let cap = tab_name_cap(&widths, chrome, ui.available_width())
                        .max(text_width(ui, "M2…", &font));
                    ant::AntScrollArea::horizontal()
                        .id_salt("nmk-manager-tabs")
                        .show_scrollbars(false)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = GAP;
                            for (node, name) in
                                graph.nodes[graph.managers.clone()].iter().zip(&names)
                            {
                                let selected = node.id == view.active_manager;
                                let open = view.selected == Some(node.id.as_str());
                                let confirmation = view
                                    .state
                                    .environment_pause
                                    .as_ref()
                                    .is_some_and(|pause| pause.manager == node.id);
                                let shown = right_elide(ui, name, &font, cap);
                                let cut = shown != *name;
                                let tab = ui.add(
                                    ant::Button::new(shown.as_str())
                                        .size(ant::Size::Small)
                                        .variant(if selected {
                                            ant::ButtonVariant::Filled
                                        } else {
                                            ant::ButtonVariant::Text
                                        }),
                                );
                                let dot = pos2(tab.rect.left() + 3.0, tab.rect.center().y);
                                let state = activity(&node.id);
                                if confirmation {
                                    ui.painter().circle_filled(dot, 2.5, theme.warning.normal);
                                } else {
                                    paint_activity(ui, dot, state, &theme);
                                }
                                // The tab is too narrow for the retry text: hovering names it,
                                // under the whole name when that was cut.
                                let tab = match (state.retry(), cut) {
                                    (Some(status), true) => ant::tooltip(
                                        tab,
                                        &format!(
                                            "{name}
{status}"
                                        ),
                                    ),
                                    (Some(status), false) => ant::tooltip(tab, status),
                                    (None, true) => ant::tooltip(tab, name),
                                    (None, false) => tab,
                                };
                                if tab.clicked() {
                                    action =
                                        Some(NmkCanvasAction::ActivateManager(node.id.clone()));
                                }
                                let terminal =
                                    ui.add(ant::Button::new(">_").size(ant::Size::Small).variant(
                                        if open {
                                            ant::ButtonVariant::Filled
                                        } else {
                                            ant::ButtonVariant::Text
                                        },
                                    ));
                                if terminal.clicked() {
                                    action = Some(NmkCanvasAction::Select(node.id.clone()));
                                }
                                ant::tooltip(
                                    terminal.clone(),
                                    gsdv_core::i18n::text(view.language, "Open Agent terminal"),
                                );
                                ant::context_menu(ui, &tab, |ui| node_menu(ui, &node.id));
                                ant::context_menu(ui, &terminal, |ui| node_menu(ui, &node.id));
                                if selected {
                                    let bounds = tab.rect.union(terminal.rect);
                                    ui.painter().hline(
                                        bounds.x_range(),
                                        bounds.bottom(),
                                        Stroke::new(2.0, theme.primary.normal),
                                    );
                                }
                            }
                        });
                });
            });
        })
        .response
        .rect;
    ui.painter()
        .hline(row.x_range(), row.bottom(), Stroke::new(1.0, theme.border));
    action
}

/// Render a worker card with optional dispatch text; a provider retry, the wait status or the
/// undelivered mark takes the second line in the warning color. Example: idle K2 shows its title
/// once; k4 after a 429 -> "K4" over "provider 繁忙，30 秒后重试（第 1 次）：…"; k2 after a quiet
/// turn -> "空闲 · 未交付"; k3 queued for a worktree -> "等 worktree：前面 0 个"; k5 after
/// `depend d24` -> "等 d24"; `title` is its caption with the question mark, e.g. "K1 · 问题".
fn worker_card(
    ui: &mut Ui,
    node: &Node,
    title: &str,
    size: Vec2,
    selected: bool,
    activity: NodeActivity<'_>,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let theme = ant::Theme::current(ui);
    let fill = if selected {
        theme.primary.background
    } else if response.hovered() || response.has_focus() {
        theme.hover_fill
    } else {
        theme.surface
    };
    ui.painter().rect(
        rect,
        5.0,
        fill,
        Stroke::new(1.0, theme.border),
        StrokeKind::Inside,
    );
    let metrics = ant::ThemeMetrics::current(ui);
    let text_bounds = Rect::from_min_max(rect.min + vec2(8.0, 0.0), rect.max - vec2(18.0, 0.0));
    let painter = ui
        .painter()
        .with_clip_rect(text_bounds.intersect(ui.clip_rect()));
    // Second line: the provider retry (warning) wins over the dispatch text (muted).
    let detail = match activity.retry() {
        Some(status) => Some((status, theme.warning.normal)),
        None => (!node.description.is_empty()).then_some((node.description.as_str(), theme.muted)),
    };
    let title_y = if detail.is_none() {
        rect.height() / 2.0
    } else {
        15.0
    };
    painter.text(
        rect.min + vec2(8.0, title_y),
        Align2::LEFT_CENTER,
        title,
        metrics.font(ant::Size::Middle),
        theme.text,
    );
    if let Some((text, color)) = detail {
        painter.text(
            rect.min + vec2(8.0, 35.0),
            Align2::LEFT_CENTER,
            text,
            metrics.font(ant::Size::Small),
            color,
        );
    }
    paint_activity(
        ui,
        pos2(rect.right() - 10.0, rect.top() + title_y),
        activity,
        &theme,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &node.label));
    // The card clips its second line; the tooltip carries the whole text.
    match (activity.retry(), node.description.is_empty()) {
        (Some(status), false) => ant::tooltip(response, &format!("{}\n{status}", node.description)),
        (Some(status), true) => ant::tooltip(response, status),
        (None, true) => ant::tooltip(response, &node.label),
        (None, false) => ant::tooltip(response, &node.description),
    }
}

/// Draw a node's activity dot: a running turn pulses in the primary color, a provider retry is
/// a steady warning dot, an idle node a muted one. Example: `Busy` -> pulsing blue dot.
fn paint_activity(ui: &Ui, center: egui::Pos2, activity: NodeActivity<'_>, theme: &ant::Theme) {
    let (radius, color) = match activity {
        NodeActivity::Busy => {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(75));
            let now = ui.input(|input| input.time);
            (3.0 + (now * 7.0).sin() as f32 * 0.7, theme.primary.normal)
        }
        NodeActivity::Attention(_) | NodeActivity::Undelivered(_) | NodeActivity::Waiting(_) => {
            (3.0, theme.warning.normal)
        }
        NodeActivity::Idle => (2.5, theme.muted),
    };
    ui.painter().circle_filled(center, radius, color);
}
