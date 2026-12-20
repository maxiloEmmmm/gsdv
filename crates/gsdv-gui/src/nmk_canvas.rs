//! Desktop controls for the NMK workflow tree, manager tabs and worker cards.

pub mod kind_word;
mod navigation;
mod replies;
mod title_activity;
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
    /// Which agents run and are in a turn, for the 进度 board.
    pub live: &'a gsdv_core::nmk_board::Live,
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

/// Draw the compact Workflow tree, the reply area and the active manager group, returning at
/// most one command; a click on a question or document change row sets `open` to that item
/// (its N comes to the center, the item to the right panel).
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
    let side = (ui.available_width() * 0.30)
        .clamp(220.0, 360.0)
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
                    action = navigation::show(ui, &view, graph, &activity, &mut node_menu);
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

/// Draw a virtualized Workflow row with the same Ant Tree item as the normal Workflow sidebar.
fn tree_row<'s>(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    node: &Node,
    activity: &impl Fn(&str) -> NodeActivity<'s>,
    title_active: bool,
    node_menu: &mut impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    const INDENT: f32 = 0.0;
    let document_row = node.depth >= 2;
    const BLOCK_ICON: f32 = 14.0;
    const ICON_GAP: f32 = 2.0;
    let fallback_label = (!node.description.is_empty()).then_some(node.description.as_str());
    let pending = if node.questions > 0 {
        Some(gsdv_core::i18n::text(view.language, "Question"))
    } else if node.hidden > 0 {
        Some(gsdv_core::i18n::text(view.language, "Pending below"))
    } else {
        None
    };
    let blocked = !node.blocked.is_empty();
    let recheck = (node.is_step && node.rechecking)
        .then(|| gsdv_core::i18n::text(view.language, "Merge recheck"));
    // The narrow tree row shows done/total; the blocked count is in the workspace aggregate.
    let coord = node.coord.map(|coord| {
        gsdv_core::nmk_canvas::coord_label(
            gsdv_core::workspace::nmk::coord::Coord {
                blocked: 0,
                ..coord
            },
            view.language,
        )
    });
    let branch_unknown = node
        .branch_unknown
        .then(|| gsdv_core::i18n::text(view.language, "No default branch"));
    let parts = [branch_unknown, recheck, coord.as_deref(), pending];
    let trailing = parts.into_iter().flatten().collect::<Vec<_>>().join("  ");
    let trailing = if trailing.is_empty() {
        fallback_label.map(str::to_owned)
    } else {
        Some(trailing)
    };
    let theme = ant::Theme::current(ui);
    let label = |ui: &mut Ui| {
        ui.push_id(&node.id, |ui| {
            let ctx = ui.ctx().clone();
            ant::tree_item_with_title(
                ui,
                &node.label,
                ant::TreeItemOptions {
                    depth: node.depth,
                    indent: Some(INDENT),
                    selected: view.selected == Some(&node.id),
                    expanded: None,
                    icon: node
                        .completed
                        .then(|| ant::OfficialIcon::find("check", ant::IconStyle::Outlined))
                        .flatten(),
                    color: (node.completed && !node.branch).then_some(theme.warning.normal),
                    trailing: if document_row || blocked {
                        None
                    } else {
                        trailing.as_deref()
                    },
                },
                |title| {
                    if title_active {
                        let id = egui::Id::unique(("nmk-title-activity-tree", &node.id));
                        title_activity::paint(&ctx, id, title, theme.is_dark());
                    }
                },
            )
        })
        .inner
    };
    let (response, open_agent) = if document_row || blocked {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let metrics = ant::ThemeMetrics::current(ui);
            let height = metrics.height(ant::Size::Small);
            let title = ui.painter().layout_no_wrap(
                node.label.clone(),
                metrics.font(ant::Size::Middle),
                theme.text,
            );
            let blocker_ids = blocked.then(|| {
                ui.painter().layout_no_wrap(
                    node.blocked.clone(),
                    metrics.font(ant::Size::Small),
                    theme.warning.normal,
                )
            });
            let blocked_width = blocker_ids
                .as_ref()
                .map_or(0.0, |ids| BLOCK_ICON + ICON_GAP + ids.size().x);
            let badge = trailing.as_ref().map(|text| {
                ui.painter().layout_no_wrap(
                    text.clone(),
                    metrics.font(ant::Size::Small),
                    theme.muted,
                )
            });
            let badge_width = badge.as_ref().map_or(0.0, |text| text.size().x);
            // Match the tree item's side padding, indentation and optional leading icon.
            let indent =
                8.0 + node.depth as f32 * INDENT + if node.completed { height } else { 0.0 };
            // The title keeps at least half the row; long badges (handoff, coordination) are
            // clipped at the row end instead of hiding the title.
            let available = ui.available_width() - if document_row { height } else { 0.0 };
            let width = (indent + title.size().x.ceil())
                .min((available - blocked_width - badge_width).max(available * 0.5))
                .max(1.0);
            let row = ui
                .allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::Min), label)
                .inner;
            let open_agent = document_row && {
                let hint = gsdv_core::i18n::text(view.language, "Open Agent");
                let icon = ant::OfficialIcon::find("code", ant::IconStyle::Outlined)
                    .expect("bundled code icon");
                let button = ui.add(
                    ant::Button::icon_only(hint, icon)
                        .size(ant::Size::Small)
                        .color(ant::ButtonColor::Primary)
                        .variant(ant::ButtonVariant::Text),
                );
                ant::tooltip(button, hint).clicked()
            };
            if let Some(ids) = blocker_ids {
                let width = blocked_width.min(ui.available_width()).max(0.0);
                let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                let size = BLOCK_ICON.min(width);
                let icon_rect = Rect::from_center_size(
                    rect.left_center() + vec2(size / 2.0, 0.0),
                    Vec2::splat(size),
                );
                // The hint lists every block item on this row and below, one per line.
                let hint = format!(
                    "{} · {}\n{}",
                    gsdv_core::i18n::text(view.language, "Blocked"),
                    node.blocked,
                    node.block_reasons
                );
                let icon = ant::OfficialIcon::find("stop", ant::IconStyle::Outlined)
                    .expect("bundled stop icon");
                icon.paint(
                    ui,
                    icon_rect,
                    ant::IconColors {
                        primary: theme.warning.normal,
                        secondary: egui::Color32::TRANSPARENT,
                    },
                );
                ui.painter_at(rect).galley(
                    pos2(
                        icon_rect.right() + ICON_GAP,
                        rect.center().y - ids.size().y / 2.0,
                    ),
                    ids,
                    theme.warning.normal,
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Image, ui.is_enabled(), &hint)
                });
                ant::tooltip(response, &hint);
                if badge.is_some() {
                    ui.add_space(ICON_GAP);
                }
            }
            if let Some(badge) = badge {
                let bounds = ui.available_rect_before_wrap();
                ui.painter_at(bounds).galley(
                    pos2(bounds.left(), row.rect.center().y - badge.size().y / 2.0),
                    badge,
                    theme.muted,
                );
            }
            (row, open_agent)
        })
        .inner
    } else {
        (label(ui), false)
    };
    if open_agent {
        return Some(NmkCanvasAction::Select(node.id.clone()));
    }
    // Document rows animate their title instead of a busy dot; a provider retry is marked on
    // every row (its N may be a Task or Step) and named on hover.
    let state = activity(&node.id);
    let dot = response.rect.left_center() + vec2(5.0, 0.0);
    let response = match state {
        NodeActivity::Busy if !document_row => {
            paint_activity(ui, dot, state, &theme);
            response
        }
        NodeActivity::Attention(status)
        | NodeActivity::Undelivered(status)
        | NodeActivity::Waiting(status) => {
            paint_activity(ui, dot, state, &theme);
            ant::tooltip(response, status)
        }
        NodeActivity::Busy | NodeActivity::Idle => response,
    };
    let mut action = None;
    ant::context_menu(ui, &response, |ui| {
        let commands = view
            .requirements
            .iter()
            .find(|row| row.id == node.id)
            .map(|row| gsdv_core::nmk_canvas::step_menu(row, view.language))
            .unwrap_or_default();
        for (label, command) in &commands {
            if ant::menu_action(ui, label).clicked() {
                action = Some(command.clone());
                ui.close();
            }
        }
        if !commands.is_empty() {
            ant::divider(ui, None);
        }
        node_menu(ui, &node.id);
    });
    if response.clicked() {
        Some(if document_row {
            NmkCanvasAction::PreviewStep(Some(node.id.clone()))
        } else {
            NmkCanvasAction::Select(node.id.clone())
        })
    } else {
        action
    }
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
