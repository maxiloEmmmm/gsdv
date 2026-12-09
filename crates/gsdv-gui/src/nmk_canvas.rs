//! Desktop controls for the NMK workflow tree, manager tabs and worker cards.

mod navigation;
mod title_activity;

use egui::{
    Align, Align2, Layout, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use egui_antd as ant;
use gsdv_core::data::AppLanguage;
use gsdv_core::nmk_canvas::{CanvasCache, Graph, NmkCanvasAction, Node};
use gsdv_core::nmk_model::{NmkRequirement, NmkState};
use std::collections::BTreeSet;

/// Localize labels and accessibility names. Example: Chinese -> 待验收.
fn caption<'a>(language: AppLanguage, en: &'a str, zh: &'a str, ja: &'a str) -> &'a str {
    match language {
        AppLanguage::English => en,
        AppLanguage::Chinese => zh,
        AppLanguage::Japanese => ja,
    }
}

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
    /// Last workflow node selected, e.g. keep its project visible when switching to a K.
    pub navigation: Option<&'a str>,
    /// Currently presented conversation.
    pub selected: Option<&'a str>,
    /// Active manager tab.
    pub active_manager: &'a str,
    /// Labels use the app's active language.
    pub language: AppLanguage,
}

/// Draw the compact Workflow tree and the active manager group, returning at most one command.
pub fn show(
    ui: &mut Ui,
    view: DesktopView<'_>,
    busy: impl Fn(&str) -> bool,
    mut node_menu: impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    let graph = view.cache.columns(view.state, view.requirements);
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
                    action = navigation::show(ui, &view, graph, &busy, &mut node_menu);
                },
            );
            ui.separator();
            let replies = gsdv_core::nmk_replies::pending_tabs(view.state, view.requirements);
            if replies.is_empty() {
                if let Some(next) = manager_group(ui, &view, graph, &busy, &mut node_menu) {
                    action = Some(next);
                }
            } else {
                ui.strong(caption(
                    view.language,
                    "Awaiting reply",
                    "待确认",
                    "返信待ち",
                ));
                ant::AntScrollArea::vertical()
                    .id_salt("nmk-replies")
                    .show(ui, |ui| {
                        for reply in replies {
                            let description = reply.description(view.language);
                            let text = format!(
                                "{}  ({})\n{}",
                                reply.requirement.path, reply.count, description
                            );
                            if ui
                                .selectable_label(
                                    view.selected == Some(&reply.requirement.id),
                                    text,
                                )
                                .clicked()
                            {
                                action =
                                    Some(NmkCanvasAction::Select(reply.requirement.id.clone()));
                            }
                            // A block item shown first is continued right here.
                            if let Some((change, id)) = reply.block() {
                                let label = gsdv_core::i18n::text(view.language, "Continue");
                                let hint = gsdv_core::i18n::text(
                                    view.language,
                                    "Retry the blocked action once",
                                );
                                let button = ui.add(
                                    ant::Button::new(label)
                                        .size(ant::Size::Small)
                                        .color(ant::ButtonColor::Primary),
                                );
                                if ant::tooltip(button, hint).clicked() {
                                    action =
                                        Some(NmkCanvasAction::Continue(change.to_owned(), id));
                                }
                            }
                        }
                    });
            }
        });
    action
}

/// Draw the manager and worker group when its pane has no pending replies, e.g. M1 -> K1.
fn manager_group(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    graph: &Graph,
    busy: &impl Fn(&str) -> bool,
    mut node_menu: impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    let mut action = None;
    ui.spacing_mut().item_spacing.y = 4.0;
    if let Some(next) = manager_bar(ui, &view, graph, &busy, &mut node_menu) {
        action = Some(next);
    }
    if let Some(pause) = &view.state.environment_pause {
        ui.horizontal(|ui| {
            if pause.manager == view.active_manager
                && ui
                    .add(
                        ant::Button::new(caption(
                            view.language,
                            "Confirm recovery",
                            "确认恢复",
                            "復旧を確認",
                        ))
                        .size(ant::Size::Small),
                    )
                    .clicked()
            {
                action = Some(NmkCanvasAction::ResumeEnvironment(pause.manager.clone()));
            }
            ant::typography(
                ui,
                ant::TextKind::Secondary,
                format!(
                    "{} · {} · {}",
                    caption(
                        view.language,
                        "Workspace paused",
                        "工作区已暂停",
                        "作業領域を一時停止中"
                    ),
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
                                vec2(width, HEIGHT),
                                view.selected == Some(&node.id),
                                busy(&node.id),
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
fn tree_row(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    node: &Node,
    busy: &impl Fn(&str) -> bool,
    title_active: bool,
    node_menu: &mut impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    const INDENT: f32 = 0.0;
    let document_row = node.depth >= 2;
    const BLOCK_ICON: f32 = 14.0;
    const ICON_GAP: f32 = 2.0;
    let other = node.manager != view.active_manager;
    let fallback_label = (!node.description.is_empty()).then_some(node.description.as_str());
    let pending = if node.questions > 0 {
        Some(caption(view.language, "Decision", "待确认", "確認待ち"))
    } else if node.reviews > 0 {
        Some(caption(view.language, "Review", "待验收", "検収待ち"))
    } else if node.hidden > 0 {
        Some(caption(
            view.language,
            "Pending",
            "子树待办",
            "配下の未処理",
        ))
    } else {
        None
    };
    let manager = other.then(|| format!("◇ {}", node.manager.to_uppercase()));
    let blocked = !node.blocked.is_empty();
    let recheck = (node.is_step && node.rechecking)
        .then(|| gsdv_core::i18n::text(view.language, "Merge recheck"));
    let parts = [recheck, pending, manager.as_deref()];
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
            let width = (indent + title.size().x.ceil())
                .min(
                    ui.available_width()
                        - if document_row { height } else { 0.0 }
                        - blocked_width
                        - badge_width,
                )
                .max(1.0);
            let row = ui
                .allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::Min), label)
                .inner;
            let open_agent = document_row && {
                let hint = caption(view.language, "Open Agent", "打开 Agent", "Agent を開く");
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
    if !document_row && busy(&node.id) {
        paint_activity(
            ui,
            response.rect.left_center() + vec2(5.0, 0.0),
            true,
            &theme,
        );
    }
    let mut action = None;
    ant::context_menu(ui, &response, |ui| {
        if let Some(row) = view.requirements.iter().find(|row| row.id == node.id) {
            for (label, command) in gsdv_core::nmk_canvas::step_menu(row, view.language) {
                if ant::menu_action(ui, label).clicked() {
                    action = Some(command);
                    ui.close();
                }
            }
        }
        ant::submenu(
            ui,
            caption(
                view.language,
                "Assign scheduler",
                "指派调度",
                "調整役を割当",
            ),
            |ui| {
                for (manager, name) in &view.state.managers {
                    if ant::menu_option(ui, node.manager == *manager, name).clicked() {
                        action = Some(NmkCanvasAction::AssignManager {
                            requirement: node.id.clone(),
                            manager: manager.clone(),
                        });
                        ui.close();
                    }
                }
            },
        );
        ant::divider(ui, None);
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
fn manager_bar(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    graph: &Graph,
    busy: &impl Fn(&str) -> bool,
    node_menu: &mut impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    let theme = ant::Theme::current(ui);
    let mut action = None;
    let row = ui
        .horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let more = ui.add(
                    ant::Button::new("⋯")
                        .size(ant::Size::Small)
                        .variant(ant::ButtonVariant::Text),
                );
                let entries = [ant::DropdownItem::new(caption(
                    view.language,
                    "New scheduler",
                    "新建调度",
                    "調整役を追加",
                ))];
                if ant::dropdown_on(
                    ui,
                    &more,
                    &entries,
                    ant::DropdownOptions {
                        trigger: ant::DropdownTrigger::Click,
                        ..Default::default()
                    },
                )
                .is_some()
                {
                    action = Some(NmkCanvasAction::CreateManager);
                }
                if ui
                    .add(
                        ant::Button::new(caption(
                            view.language,
                            "NMK Settings",
                            "NMK 设置",
                            "NMK 設定",
                        ))
                        .size(ant::Size::Small)
                        .variant(ant::ButtonVariant::Text),
                    )
                    .clicked()
                {
                    action = Some(NmkCanvasAction::Models);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ant::AntScrollArea::horizontal()
                        .id_salt("nmk-manager-tabs")
                        .show_scrollbars(false)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for node in &graph.nodes[graph.managers.clone()] {
                                let selected = node.id == view.active_manager;
                                let open = view.selected == Some(node.id.as_str());
                                let confirmation = view
                                    .state
                                    .environment_pause
                                    .as_ref()
                                    .is_some_and(|pause| pause.manager == node.id);
                                let name = if confirmation {
                                    format!(
                                        "{} · {}",
                                        node.label,
                                        caption(view.language, "Confirm", "待确认", "要確認")
                                    )
                                } else {
                                    node.label.clone()
                                };
                                let tab = ui.add(
                                    ant::Button::new(name.as_str())
                                        .size(ant::Size::Small)
                                        .variant(if selected {
                                            ant::ButtonVariant::Filled
                                        } else {
                                            ant::ButtonVariant::Text
                                        }),
                                );
                                let dot = pos2(tab.rect.left() + 3.0, tab.rect.center().y);
                                if confirmation {
                                    ui.painter().circle_filled(dot, 2.5, theme.warning.normal);
                                } else {
                                    paint_activity(ui, dot, busy(&node.id), &theme);
                                }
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
                                    caption(
                                        view.language,
                                        "Open Agent terminal",
                                        "打开 Agent 终端",
                                        "Agent ターミナルを開く",
                                    ),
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

/// Render a worker card with optional dispatch text. Example: idle K2 shows its title once.
fn worker_card(ui: &mut Ui, node: &Node, size: Vec2, selected: bool, busy: bool) -> Response {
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
    let title_y = if node.description.is_empty() {
        rect.height() / 2.0
    } else {
        15.0
    };
    painter.text(
        rect.min + vec2(8.0, title_y),
        Align2::LEFT_CENTER,
        &node.label,
        metrics.font(ant::Size::Middle),
        theme.text,
    );
    if !node.description.is_empty() {
        painter.text(
            rect.min + vec2(8.0, 35.0),
            Align2::LEFT_CENTER,
            &node.description,
            metrics.font(ant::Size::Small),
            theme.muted,
        );
    }
    paint_activity(
        ui,
        pos2(rect.right() - 10.0, rect.top() + title_y),
        busy,
        &theme,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &node.label));
    let tooltip = if node.description.is_empty() {
        &node.label
    } else {
        &node.description
    };
    ant::tooltip(response, tooltip)
}

/// Draw a muted or animated activity dot. Example: a running turn pulses in the primary color.
fn paint_activity(ui: &Ui, center: egui::Pos2, busy: bool, theme: &ant::Theme) {
    let radius = if busy {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(75));
        let now = ui.input(|input| input.time);
        3.0 + (now * 7.0).sin() as f32 * 0.7
    } else {
        2.5
    };
    ui.painter().circle_filled(
        center,
        radius,
        if busy {
            theme.primary.normal
        } else {
            theme.muted
        },
    );
}
