//! Desktop controls for the NMK workflow tree, manager tabs and worker cards.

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
    /// Tree and grouping cache for this workspace.
    pub cache: &'a CanvasCache,
    /// Authoritative NMK domain state.
    pub state: &'a NmkState,
    /// Startup work agents wait for, shown under the manager tabs until it is done.
    pub startup: Option<&'a gsdv_core::nmk_startup::StartupTask>,
    /// Requirement tree read from Workflow.
    pub requirements: &'a [NmkRequirement],
    /// Expanded branches keyed by their requirement ID.
    pub expanded: &'a BTreeSet<String>,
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
    let graph = view
        .cache
        .projection(view.state, view.requirements, view.expanded);
    let mut action = None;
    let tree_width = (ui.available_width() * 0.29).clamp(136.0, 240.0);
    egui::Panel::left("nmk-workflow")
        .exact_size(tree_width)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let row_height = ant::ThemeMetrics::current(ui).height(ant::Size::Small);
            ant::AntScrollArea::vertical()
                .id_salt("nmk-workflow-rows")
                .auto_shrink([false, false])
                .show_rows(ui, row_height, graph.demands.len(), |ui, rows| {
                    for index in rows {
                        if let Some(next) =
                            tree_row(ui, &view, &graph.nodes[index], &busy, &mut node_menu)
                        {
                            action = Some(next);
                        }
                    }
                });
        });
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
    node_menu: &mut impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    const INDENT: f32 = 12.0;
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
    let trailing = match (pending, manager.as_deref()) {
        (Some(pending), Some(manager)) => Some(format!("{pending}  {manager}")),
        (pending, manager) => pending.or(manager).or(fallback_label).map(str::to_owned),
    };
    let theme = ant::Theme::current(ui);
    let opened = view.expanded.contains(&node.id);
    let response = ui
        .push_id(&node.id, |ui| {
            ant::tree_item(
                ui,
                &node.label,
                ant::TreeItemOptions {
                    depth: node.depth,
                    indent: Some(INDENT),
                    selected: view.selected == Some(&node.id),
                    expanded: node.branch.then_some(opened),
                    icon: node
                        .completed
                        .then(|| ant::OfficialIcon::find("check", ant::IconStyle::Outlined))
                        .flatten(),
                    color: (node.completed && !node.branch).then_some(theme.warning.normal),
                    trailing: trailing.as_deref(),
                },
            )
        })
        .inner;
    if busy(&node.id) {
        paint_activity(
            ui,
            response.rect.left_center() + vec2(5.0, 0.0),
            true,
            &theme,
        );
    }
    let mut action = None;
    ant::context_menu(ui, &response, |ui| {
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
    let height = response.rect.height();
    if node.branch {
        let marker = Rect::from_min_size(
            response.rect.min + vec2(4.0 + node.depth as f32 * INDENT, 0.0),
            Vec2::splat(height),
        )
        .intersect(response.rect);
        let caret = ui.interact(marker, response.id.with("expand"), Sense::click());
        caret.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("{} {}", if opened { "−" } else { "+" }, node.label),
            )
        });
        if caret.clicked() {
            return Some(NmkCanvasAction::Toggle(node.id.clone()));
        }
        if node.completed {
            ui.painter().text(
                pos2(marker.right() + 2.0, marker.center().y),
                Align2::RIGHT_CENTER,
                "✓",
                ant::ThemeMetrics::current(ui).font(ant::Size::Small),
                theme.warning.normal,
            );
        }
    }
    if response.clicked() {
        Some(NmkCanvasAction::Select(node.id.clone()))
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
