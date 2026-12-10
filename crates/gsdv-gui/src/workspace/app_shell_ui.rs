//! App shell 布局 UI。
//!
//! 本模块绘制 rail、outline panel、center panel、bottom bar 和 drawer 容器；
//! 具体 route surface 继续交给各自模块。

use super::*;

impl GsdvGuiApp {
    pub(super) fn bottom_bar(&mut self, ui: &mut Ui) {
        let language = self.common.app_language;
        let center_mode = self.common.router.current().center_mode();
        let nmk = self
            .current_workspace()
            .is_some_and(|ws| ws.nmk.mode.is_nmk())
            && !self.common.router.current().spotlight;
        let (workspace_name, mode, file_label) = self
            .current_workspace()
            .map(|workspace| {
                let mode = match center_mode {
                    CenterMode::Agent => "Agent",
                    CenterMode::Terminal => "Agent",
                    CenterMode::Editor => "Editor",
                    CenterMode::Preview => "Preview",
                };
                let file_label = workspace
                    .selected_file
                    .as_ref()
                    .map(|path| workspace_title_path(workspace, path))
                    .unwrap_or_else(|| i18n::text(language, "No file").to_string());
                (
                    workspace.name.clone(),
                    i18n::text(language, mode),
                    file_label,
                )
            })
            .unwrap_or_else(|| {
                (
                    i18n::text(language, "no workspace").to_string(),
                    i18n::text(language, "Agent"),
                    i18n::text(language, "No file").to_string(),
                )
            });
        let dirty = self
            .active_document()
            .is_some_and(|document| document.is_dirty());
        let md_state = i18n::text(language, if dirty { "[md]-Unsaved" } else { "[md]-Saved" });
        let memo_save_failed = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.memo_error)
            .and_then(Option::as_ref)
            .is_some();
        let memo_state = if memo_save_failed {
            i18n::text(language, "[memo]-Error")
        } else {
            i18n::text(language, "[memo]-Saved")
        };
        let work_remaining = self.pomodoro_work_remaining_footer_state();
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), ui.available_height()),
            Layout::left_to_right(Align::Center),
            |ui| {
                egui_antd::typography(
                    ui,
                    egui_antd::TextKind::Secondary,
                    if nmk { "N:M:K" } else { mode },
                );
                if let Some((remaining_fraction, warning)) = work_remaining {
                    separator_dot(ui);
                    pomodoro_work_remaining_footer_bar(ui, remaining_fraction, warning);
                }
                if !nmk && matches!(center_mode, CenterMode::Editor | CenterMode::Preview) {
                    separator_dot(ui);
                    if dirty {
                        egui_antd::typography(ui, egui_antd::TextKind::Warning, md_state);
                    } else {
                        egui_antd::typography(ui, egui_antd::TextKind::Secondary, md_state);
                    }
                }
                if self.layer(LayerKind::Notifications).is_some() {
                    separator_dot(ui);
                    if memo_save_failed {
                        egui_antd::typography(ui, egui_antd::TextKind::Danger, memo_state);
                    } else {
                        egui_antd::typography(ui, egui_antd::TextKind::Secondary, memo_state);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    egui_antd::typography(
                        ui,
                        egui_antd::TextKind::Secondary,
                        &truncate_middle(&workspace_name, 28),
                    );
                    if !nmk {
                        separator_dot(ui);
                        egui_antd::typography(
                            ui,
                            egui_antd::TextKind::Secondary,
                            &truncate_middle(&file_label, 48),
                        );
                    }
                });
            },
        );
    }

    /// 返回 footer 工作剩余进度条的渲染状态。
    fn pomodoro_work_remaining_footer_state(&self) -> Option<(f32, bool)> {
        if !self.common.runtime_settings.pomodoro_enabled
            || self.common.pomodoro.phase != PomodoroPhase::Working
        {
            return None;
        }
        let total = pomodoro_work_duration(&self.common.runtime_settings);
        let elapsed = Instant::now().duration_since(self.common.pomodoro.phase_started_at);
        let remaining = total.saturating_sub(elapsed);
        let remaining_fraction =
            (remaining.as_secs_f32() / total.as_secs_f32().max(1.0)).clamp(0.0, 1.0);
        let warning = pomodoro_work_progress(
            &self.common.runtime_settings,
            self.common.pomodoro.phase_started_at,
        ) >= pomodoro_warning_progress(&self.common.runtime_settings);
        Some((remaining_fraction, warning))
    }

    /// Draws the full-window bottom bar after panels and drawers.
    pub(super) fn bottom_bar_overlay(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        let height = BOTTOM_BAR_HEIGHT;
        let rect = egui::Rect::from_min_size(
            egui::pos2(screen.left(), screen.bottom() - height),
            Vec2::new(screen.width(), height),
        );
        egui::Area::new(egui::Id::unique("window_bottombar_overlay"))
            .order(egui::Order::Tooltip)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                bottom_bar_frame().show(ui, |ui| {
                    ui.set_min_size(rect.size());
                    ui.set_max_size(rect.size());
                    self.bottom_bar(ui);
                });
            });
    }

    pub(super) fn workspace_rail(&mut self, ui: &mut Ui) {
        if self.common.rail_collapsed {
            self.compact_workspace_rail(ui);
            return;
        }

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(ui.max_rect())
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(ui.max_rect());
                ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                let mut toggle_theme = false;
                let mut collapse_rail = false;
                let mut primary_header_action = false;
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 24.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        if theme_mode_switch(
                            ui,
                            self.common.workspace.theme_mode,
                            self.common.app_language,
                        )
                        .clicked()
                        {
                            toggle_theme = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(RAIL_EDGE_INSET);
                            if rail_header_add_button(ui).clicked() {
                                primary_header_action = true;
                            }
                            ui.add_space(2.0);
                            if rail_header_collapse_button(ui, true).clicked() {
                                collapse_rail = true;
                            }
                        });
                    },
                );
                if toggle_theme {
                    self.request_theme_switch(ui.ctx());
                }
                if collapse_rail {
                    self.common.rail_collapsed = true;
                    self.persist_workspaces();
                } else if primary_header_action {
                    self.add_workspace_from_dialog(ui.ctx());
                }
                ui.add_space(4.0);
                egui_antd::typography(
                    ui,
                    egui_antd::TextKind::Secondary,
                    i18n::text(self.common.app_language, "WORKSPACES"),
                );
                ui.add_space(2.0);

                self.workspace_rail_list(ui, false);
                self.workspace_mode_menu(ui, false);
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 24.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.add_space(RAIL_EDGE_INSET);
                        if workspace_focus_filter_switch(
                            ui,
                            self.common.focus_filter_enabled,
                            self.common.app_language,
                        )
                        .clicked()
                        {
                            self.queue_app_event(AppEvent::Workspace(
                                WorkspaceEvent::ToggleWorkspaceFocusFilter,
                            ));
                        }
                    },
                );
                ui.add_space(2.0);
                if rail_nav_row(
                    ui,
                    "star",
                    i18n::text(self.common.app_language, "Spotlight mode"),
                )
                .clicked()
                {
                    self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::SetSpotlight(true)));
                }
                ui.add_space(2.0);
                if rail_nav_row(
                    ui,
                    "plus",
                    i18n::text(self.common.app_language, "New Workspace"),
                )
                .clicked()
                {
                    self.add_workspace_from_dialog(ui.ctx());
                }
                ui.add_space(2.0);
                if rail_nav_row(
                    ui,
                    "setting",
                    i18n::text(self.common.app_language, "Settings"),
                )
                .clicked()
                {
                    self.set_active_app_dialog(Some(AppDialog::Settings));
                }
            },
        );
    }

    pub(super) fn compact_workspace_rail(&mut self, ui: &mut Ui) {
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(ui.max_rect())
                .layout(Layout::top_down(Align::Center)),
            |ui| {
                ui.set_clip_rect(ui.max_rect());
                ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                if theme_mode_switch(
                    ui,
                    self.common.workspace.theme_mode,
                    self.common.app_language,
                )
                .clicked()
                {
                    self.request_theme_switch(ui.ctx());
                }
                if rail_header_collapse_button(ui, false).clicked() {
                    self.common.rail_collapsed = false;
                    self.persist_workspaces();
                }
                ui.add_space(4.0);

                egui_antd::divider(ui, None);
                self.workspace_rail_list(ui, true);
                self.workspace_mode_menu(ui, true);
                if workspace_focus_filter_switch(
                    ui,
                    self.common.focus_filter_enabled,
                    self.common.app_language,
                )
                .clicked()
                {
                    self.queue_app_event(AppEvent::Workspace(
                        WorkspaceEvent::ToggleWorkspaceFocusFilter,
                    ));
                }
                ui.add_space(2.0);
                if rail_header_icon_button(
                    ui,
                    i18n::text(self.common.app_language, "Spotlight mode"),
                    "star",
                )
                .clicked()
                {
                    self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::SetSpotlight(true)));
                }
                ui.add_space(2.0);
                if rail_header_icon_button(
                    ui,
                    i18n::text(self.common.app_language, "New workspace"),
                    "plus",
                )
                .clicked()
                {
                    self.add_workspace_from_dialog(ui.ctx());
                }
                ui.add_space(2.0);
                if rail_header_icon_button(
                    ui,
                    i18n::text(self.common.app_language, "Settings"),
                    "setting",
                )
                .clicked()
                {
                    self.set_active_app_dialog(Some(AppDialog::Settings));
                }
            },
        );
    }

    /// Switch modes for the displayed workspace. Example: N:M:K -> relationship graph, Agents -> previous route.
    fn workspace_mode_menu(&self, ui: &mut Ui, compact: bool) {
        let Some(workspace) = self.current_workspace() else {
            return;
        };
        let (label, icon) = if workspace.nmk.mode.is_nmk() {
            ("Agents", "code")
        } else {
            ("N:M:K", "apartment")
        };
        let response = if compact {
            rail_header_icon_button(ui, label, icon)
        } else {
            rail_nav_row(ui, icon, label)
        };
        if response.clicked() {
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Mode(workspace.path.clone(), workspace.nmk.mode.toggled()),
            )));
        }
    }

    /// Leave the rail commands visible and scroll surplus workspaces. Example: a short window keeps Settings reachable.
    fn workspace_rail_list(&self, ui: &mut Ui, compact: bool) {
        let toggle_height = if compact { 16.0 } else { 24.0 };
        let button_height = egui_antd::ThemeMetrics::current(ui).height(egui_antd::Size::Small);
        let spacing = ui.spacing().item_spacing.y;
        let footer_height = toggle_height
            + 3.0 * (button_height + 2.0 + spacing)
            + if self.common.workspace.slots.is_empty() {
                0.0
            } else {
                button_height + spacing
            };
        let list_height = (ui.available_height() - footer_height - spacing).max(1.0);
        egui_antd::AntScrollArea::vertical()
            .id_salt(("workspace-rail-list", compact))
            .auto_shrink([false, compact])
            .max_height(list_height)
            .show(ui, |ui| {
                for (index, workspace) in self
                    .common
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| &slot.data)
                    .enumerate()
                {
                    if self.common.focus_filter_enabled && !workspace.focused {
                        continue;
                    }
                    let active = index == self.active_workspace();
                    let held = if workspace.nmk.mode.is_nmk() {
                        gsdv_core::nmk_replies::block_count(&workspace.nmk)
                    } else {
                        0
                    };
                    let blocked = (held > 0).then(|| {
                        format!("{} {held}", i18n::text(self.common.app_language, "Blocked"))
                    });
                    let response = if compact {
                        compact_workspace_rail_row(
                            ui,
                            workspace,
                            active,
                            blocked.as_deref(),
                            &self.repaint_controller,
                        )
                    } else {
                        workspace_rail_row(
                            ui,
                            workspace,
                            active,
                            blocked.as_deref(),
                            &self.repaint_controller,
                        )
                    };
                    egui_antd::context_menu(ui, &response, |ui| {
                        if egui_antd::menu_action(
                            ui,
                            if workspace.focused {
                                i18n::text(self.common.app_language, "Unfocus workspace")
                            } else {
                                i18n::text(self.common.app_language, "Focus workspace")
                            },
                        )
                        .clicked()
                        {
                            self.queue_app_event(AppEvent::WorkspaceAction(
                                workspace.path.clone(),
                                WorkspaceAction::ToggleFocus,
                            ));
                            ui.close();
                        }
                        if egui_antd::menu_action(
                            ui,
                            i18n::text(self.common.app_language, "Change workspace directory"),
                        )
                        .clicked()
                        {
                            self.queue_app_event(AppEvent::WorkspaceAction(
                                workspace.path.clone(),
                                WorkspaceAction::ChangeDirectory,
                            ));
                            ui.close();
                        }
                        if egui_antd::menu_danger(
                            ui,
                            i18n::text(self.common.app_language, "Close workspace"),
                        )
                        .clicked()
                        {
                            self.queue_app_event(AppEvent::WorkspaceAction(
                                workspace.path.clone(),
                                WorkspaceAction::Close,
                            ));
                            ui.close();
                        }
                    });
                    if response.clicked() {
                        self.queue_app_event(AppEvent::WorkspaceAction(
                            workspace.path.clone(),
                            WorkspaceAction::Switch,
                        ));
                    }
                }
            });
    }

    pub(super) fn outline_panel(&mut self, ui: &mut Ui) {
        let index = self.active_workspace();
        if self
            .common
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .is_some_and(|workspace| workspace.outline_panel_collapsed)
        {
            if outline_panel_collapse_button(ui, false).clicked() {
                self.queue_app_event(AppEvent::InputUiCommand(
                    UiCommand::SetOutlinePanelCollapsed(false),
                ));
            }
            return;
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
            let mut workflow_header_dialog = None;
            let mut init_workflow_root = false;
            let mut scan_sub_workflows = false;
            ui.horizontal(|ui| {
                let active_tab = self
                    .common
                    .workspace
                    .slots
                    .get(self.active_workspace())
                    .map(|slot| &slot.outline_tab)
                    .copied()
                    .unwrap_or_default();
                let outline_label = i18n::text(self.common.app_language, "Outline");
                let workflow_label = i18n::text(self.common.app_language, "Work-flow");
                let metrics = egui_antd::ThemeMetrics::current(ui);
                let font = metrics.font(egui_antd::Size::Small);
                let tabs_width = [outline_label, workflow_label]
                    .into_iter()
                    .map(|label| {
                        ui.painter()
                            .layout_no_wrap(label.to_owned(), font.clone(), Color32::PLACEHOLDER)
                            .size()
                            .x
                            + 8.0
                    })
                    .sum::<f32>();
                // Reserve the command targets before drawing localized tab names.
                // Collapse and refresh on both tabs; the outline also offers Add.
                let actions = if active_tab == OutlinePanelTab::Outline {
                    3.0
                } else {
                    2.0
                };
                let icons_only = tabs_width
                    + actions * metrics.height(egui_antd::Size::Small)
                    + (actions + 2.0) * ui.spacing().item_spacing.x
                    > ui.available_width();
                if outline_header_tab(
                    ui,
                    active_tab == OutlinePanelTab::Outline,
                    outline_label,
                    "unordered-list",
                    icons_only,
                )
                .clicked()
                {
                    self.set_outline_panel_tab(ui.ctx(), OutlinePanelTab::Outline);
                }
                let workflow_root_missing = workflow_root_missing(
                    self.common
                        .workspace
                        .slots
                        .get(self.active_workspace())
                        .and_then(|slot| slot.workflow.tree.as_ref()),
                );
                // 虚拟根（工作区根没有规格）没有 gsdv-spec 可加 project。
                let workflow_can_add_project = self
                    .common
                    .workspace
                    .slots
                    .get(self.active_workspace())
                    .and_then(|slot| slot.workflow.tree.as_ref())
                    .is_some_and(|tree| !tree.is_virtual());
                let workflow_response = outline_header_tab(
                    ui,
                    active_tab == OutlinePanelTab::Workflow,
                    workflow_label,
                    "apartment",
                    icons_only,
                );
                egui_antd::context_menu(ui, &workflow_response, |ui| {
                    if workflow_root_missing
                        && egui_antd::menu_action(
                            ui,
                            i18n::text(self.common.app_language, "Create root.md"),
                        )
                        .clicked()
                    {
                        init_workflow_root = true;
                        ui.close();
                    }
                    if workflow_can_add_project
                        && egui_antd::menu_action(
                            ui,
                            i18n::text(self.common.app_language, "Add project"),
                        )
                        .clicked()
                    {
                        workflow_header_dialog = Some(AppDialog::WorkflowAddProject {
                            spec_path: PathBuf::from("gsdv-spec"),
                            key: String::new(),
                        });
                        ui.close();
                    }
                    if egui_antd::menu_action(
                        ui,
                        i18n::text(self.common.app_language, "Scan sub-workflows"),
                    )
                    .clicked()
                    {
                        scan_sub_workflows = true;
                        ui.close();
                    }
                });
                if workflow_response.clicked() {
                    self.set_outline_panel_tab(ui.ctx(), OutlinePanelTab::Workflow);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if outline_panel_collapse_button(ui, true).clicked() {
                        self.queue_app_event(AppEvent::InputUiCommand(
                            UiCommand::SetOutlinePanelCollapsed(true),
                        ));
                    }
                    if rail_header_icon_button(
                        ui,
                        i18n::text(self.common.app_language, "Refresh"),
                        "reload",
                    )
                    .clicked()
                    {
                        self.queue_force_file_check();
                    }
                    if active_tab == OutlinePanelTab::Outline
                        && rail_header_icon_button(
                            ui,
                            i18n::text(self.common.app_language, "Add"),
                            "plus",
                        )
                        .clicked()
                        && let Some(workspace) = self.current_workspace()
                    {
                        self.common
                            .set_active_app_dialog(Some(AppDialog::CreateMarkdown {
                                dir: workspace.path.clone(),
                                name: String::new(),
                            }));
                    }
                });
            });
            if let Some(dialog) = workflow_header_dialog {
                self.set_active_app_dialog(Some(dialog));
            } else if init_workflow_root {
                self.request_workflow_mutation(WorkflowMutationRequest::InitRoot);
            } else if scan_sub_workflows {
                self.request_sub_workflow_scan(ui.ctx(), self.active_workspace());
            }
            ui.add_space(2.0);
            match self
                .common
                .workspace
                .slots
                .get(self.active_workspace())
                .map(|slot| &slot.outline_tab)
                .copied()
                .unwrap_or_default()
            {
                OutlinePanelTab::Outline => self.outline_tree_panel(ui),
                OutlinePanelTab::Workflow => self.workflow_tree_panel(ui),
            }
        });
    }

    /// 绘制原始 Markdown outline tree。
    fn outline_tree_panel(&mut self, ui: &mut Ui) {
        let tree_height = ui.available_height().max(120.0);
        let tree_rect = ui.available_rect_before_wrap();
        let active_ws = self.active_workspace_id();
        self.outline_tree_rects.insert(active_ws, tree_rect);
        let tree_panel_hovered = ui.ctx().input(|input| {
            input
                .pointer
                .hover_pos()
                .is_some_and(|pos| tree_rect.contains(pos))
        });
        egui_antd::AntScrollArea::both()
            .max_height(tree_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let collapse_tree = ui.ctx().input(tree_collapse_shortcut_pressed);
                let toggle_favorites_only =
                    ui.ctx().input(outline_favorite_filter_shortcut_pressed);
                let selected = self
                    .current_workspace()
                    .and_then(|workspace| workspace.selected_file.clone());
                let favorites_only = self
                    .outline_favorites_only
                    .contains(&self.active_workspace_id());
                let workspace_favorites = self
                    .current_workspace()
                    .map(|workspace| workspace.outline_favorites.clone())
                    .unwrap_or_default();
                let global_favorites = self.global_outline_favorites.clone();
                let language = self.common.app_language;
                let mut action = None;
                let mut tree_hovered = false;
                let mut rendered_any = false;
                if let Some(workspace) = self.current_workspace_mut() {
                    for node in &mut workspace.outline {
                        rendered_any |= if favorites_only {
                            render_favorite_outline_node(
                                ui,
                                node,
                                0,
                                selected.as_deref(),
                                &workspace_favorites,
                                &global_favorites,
                                &mut action,
                                &mut tree_hovered,
                                language,
                            )
                        } else {
                            render_outline_node(
                                ui,
                                node,
                                0,
                                selected.as_deref(),
                                &workspace_favorites,
                                &global_favorites,
                                &mut action,
                                &mut tree_hovered,
                                language,
                            );
                            true
                        };
                    }
                    if favorites_only && !rendered_any {
                        egui_antd::typography(
                            ui,
                            egui_antd::TextKind::Secondary,
                            i18n::text(language, "No favorites"),
                        );
                    }
                    if tree_hovered && collapse_tree {
                        collapse_outline_to_first_level(&mut workspace.outline);
                    }
                }

                if tree_hovered && collapse_tree {
                    self.suppress_default_agent_input = true;
                }
                if (tree_hovered || tree_panel_hovered) && toggle_favorites_only {
                    self.toggle_outline_favorites_only();
                    self.suppress_default_agent_input = true;
                    self.suppress_editor_input = true;
                }
                if let Some(action) = action {
                    self.handle_outline_action(ui.ctx(), action);
                }
            });
    }

    /// 绘制 gsdv-spec workflow tree。
    fn workflow_tree_panel(&mut self, ui: &mut Ui) {
        let tree_height = ui.available_height().max(120.0);
        let tree_rect = ui.available_rect_before_wrap();
        let active_ws = self.active_workspace_id();
        self.outline_tree_rects.insert(active_ws, tree_rect);
        let (loading, load_error, tree, selected, collapsed_project_keys, notices) = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .map(|state| {
                (
                    state.loading,
                    state.load_error.clone(),
                    state.tree.clone(),
                    state.selected.clone(),
                    state.collapsed_project_keys.clone(),
                    state.notices.clone(),
                )
            })
            .unwrap_or_default();
        let workflow_not_initialized = workflow_root_missing(tree.as_ref());
        if tree.is_none() && !loading && load_error.is_none() {
            self.common
                .request_workflow_tree_refresh(self.active_workspace());
        }
        let mut target = None;
        let mut toggled_project_key = None;
        let mut context_dialog = None;
        let mut copy_path = None;
        let mut init_workflow_root = false;
        let mut scan_sub_workflows = false;
        let mut agent_action = None;
        egui_antd::AntScrollArea::both()
            .max_height(tree_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if loading && tree.is_none() {
                    egui_antd::typography(
                        ui,
                        egui_antd::TextKind::Secondary,
                        i18n::text(self.common.app_language, "Loading workflow..."),
                    );
                }
                if workflow_not_initialized {
                    if primary_action(ui, i18n::text(self.common.app_language, "Create root.md"))
                        .clicked()
                    {
                        init_workflow_root = true;
                    }
                } else if let Some(error) = load_error {
                    egui_antd::typography(ui, egui_antd::TextKind::Warning, error);
                }
                // 不致命的加载提示（如「顶层规格不参与 NMK」），load_error 之外单独成行。
                for notice in &notices {
                    egui_antd::typography(ui, egui_antd::TextKind::Secondary, notice);
                }
                let Some(tree) = tree.as_ref() else {
                    return;
                };
                if !tree.is_virtual() {
                    self.render_workflow_root_node(
                        ui,
                        tree,
                        selected.as_ref(),
                        &mut target,
                        &mut context_dialog,
                        &mut copy_path,
                        &mut scan_sub_workflows,
                        &mut agent_action,
                    );
                }
                for project in &tree.projects {
                    let collapsed = collapsed_project_keys
                        .contains(&workflow_project_state_key(tree, &project.key));
                    self.render_workflow_project_node(
                        ui,
                        tree,
                        project,
                        collapsed,
                        selected.as_ref(),
                        &mut target,
                        &mut toggled_project_key,
                        &mut context_dialog,
                        &mut copy_path,
                        &mut agent_action,
                    );
                }
                for sub_workflow in &tree.sub_workflows {
                    ui.add_space(8.0);
                    egui_antd::divider(ui, None);
                    ui.add_space(6.0);
                    egui_antd::typography(
                        ui,
                        egui_antd::TextKind::Secondary,
                        display_path(&sub_workflow.repo_path),
                    );
                    self.render_workflow_root_node(
                        ui,
                        sub_workflow,
                        selected.as_ref(),
                        &mut target,
                        &mut context_dialog,
                        &mut copy_path,
                        &mut scan_sub_workflows,
                        &mut agent_action,
                    );
                    for project in &sub_workflow.projects {
                        let collapsed = collapsed_project_keys
                            .contains(&workflow_project_state_key(sub_workflow, &project.key));
                        self.render_workflow_project_node(
                            ui,
                            sub_workflow,
                            project,
                            collapsed,
                            selected.as_ref(),
                            &mut target,
                            &mut toggled_project_key,
                            &mut context_dialog,
                            &mut copy_path,
                            &mut agent_action,
                        );
                    }
                }
                if workflow_projects(tree).next().is_none() && !tree.is_virtual() {
                    let response = egui_antd::typography(
                        ui,
                        egui_antd::TextKind::Secondary,
                        i18n::text(self.common.app_language, "No workflow projects"),
                    );
                    egui_antd::context_menu(ui, &response, |ui| {
                        if egui_antd::menu_action(
                            ui,
                            i18n::text(self.common.app_language, "Add project"),
                        )
                        .clicked()
                        {
                            context_dialog = Some(AppDialog::WorkflowAddProject {
                                spec_path: tree.spec_path.clone(),
                                key: String::new(),
                            });
                            ui.close();
                        }
                    });
                }
            });
        if let (Some(action), Some(tree)) = (agent_action, tree.as_ref()) {
            self.apply_workflow_agent_ui_action(ui.ctx(), tree, action);
        } else if let Some(dialog) = context_dialog {
            self.set_active_app_dialog(Some(dialog));
        } else if init_workflow_root {
            self.request_workflow_mutation(WorkflowMutationRequest::InitRoot);
        } else if scan_sub_workflows {
            self.request_sub_workflow_scan(ui.ctx(), self.active_workspace());
        } else if let Some(path) = copy_path {
            ui.ctx().copy_text(path);
            self.push_toast(
                i18n::text(self.common.app_language, "Workflow path copied"),
                ToastLevel::Success,
            );
        } else if let Some(key) = toggled_project_key {
            let active_index = self.active_workspace();
            if let Some(state) = self
                .common
                .workspace
                .slots
                .get_mut(active_index)
                .map(|slot| &mut slot.workflow)
                && !state.collapsed_project_keys.remove(&key)
            {
                state.collapsed_project_keys.insert(key);
            }
            self.request_app_repaint();
        } else if let Some(target) = target {
            self.request_workflow_target(ui.ctx(), target);
        }
    }

    /// 绘制 workspace 级 workflow root.md 节点。
    fn render_workflow_root_node(
        &self,
        ui: &mut Ui,
        tree: &WorkflowTree,
        selected: Option<&WorkflowSelectionTarget>,
        target: &mut Option<WorkflowSelectionTarget>,
        context_dialog: &mut Option<AppDialog>,
        copy_path: &mut Option<String>,
        scan_sub_workflows: &mut bool,
        agent_action: &mut Option<WorkflowAgentUiAction>,
    ) {
        let root_target = WorkflowSelectionTarget::WorkspaceRoot {
            root_path: tree.root_path.clone(),
        };
        let (response, _) = workflow_tree_row(
            ui,
            0,
            None,
            None,
            false,
            "root.md",
            selected == Some(&root_target),
            Some(if self.workflow_selection_is_busy(tree, &root_target) {
                "BUSY"
            } else {
                "ROOT"
            }),
        );
        egui_antd::context_menu(ui, &response, |ui| {
            self.workflow_agent_context_items(ui, tree, &root_target, agent_action);
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Copy path"))
                .clicked()
            {
                *copy_path = Some(workflow_root_copy_path(tree));
                ui.close();
            }
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Open root.md"))
                .clicked()
            {
                *target = Some(root_target.clone());
                ui.close();
            }
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Add project"))
                .clicked()
            {
                *context_dialog = Some(AppDialog::WorkflowAddProject {
                    spec_path: tree.spec_path.clone(),
                    key: String::new(),
                });
                ui.close();
            }
            if egui_antd::menu_action(
                ui,
                i18n::text(self.common.app_language, "Scan sub-workflows"),
            )
            .clicked()
            {
                *scan_sub_workflows = true;
                ui.close();
            }
        });
        if response.clicked() {
            *target = Some(root_target);
        }
    }

    /// 绘制 workflow 项目节点。
    fn render_workflow_project_node(
        &self,
        ui: &mut Ui,
        tree: &WorkflowTree,
        project: &WorkflowProjectNode,
        collapsed: bool,
        selected: Option<&WorkflowSelectionTarget>,
        target: &mut Option<WorkflowSelectionTarget>,
        toggled_project_key: &mut Option<String>,
        context_dialog: &mut Option<AppDialog>,
        copy_path: &mut Option<String>,
        agent_action: &mut Option<WorkflowAgentUiAction>,
    ) {
        let project_target = WorkflowSelectionTarget::Project {
            root_path: project.root_path.clone(),
        };
        let project_state_key = workflow_project_state_key(tree, &project.key);
        let (response, marker_clicked) = workflow_tree_row(
            ui,
            0,
            Some(!collapsed),
            Some(
                ui.scope_id()
                    .with(("workflow-project-marker", &project_state_key)),
            ),
            false,
            &project.label,
            selected == Some(&project_target),
            Some(if self.workflow_selection_is_busy(tree, &project_target) {
                "BUSY"
            } else {
                "PROJECT"
            }),
        );
        egui_antd::context_menu(ui, &response, |ui| {
            self.workflow_agent_context_items(ui, tree, &project_target, agent_action);
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Copy path"))
                .clicked()
            {
                *copy_path = Some(workflow_project_copy_path(tree, project));
                ui.close();
            }
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Open project"))
                .clicked()
            {
                *target = Some(project_target.clone());
                ui.close();
            }
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Rename project"))
                .clicked()
            {
                *context_dialog = Some(AppDialog::WorkflowRenameProject {
                    project_path: workflow_project_path(tree, project),
                    key: project.label.clone(),
                });
                ui.close();
            }
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Add task"))
                .clicked()
            {
                *context_dialog = Some(AppDialog::WorkflowAddTask {
                    spec_path: tree.spec_path.clone(),
                    project_key: project.key.clone(),
                    key: String::new(),
                });
                ui.close();
            }
            if egui_antd::menu_danger(ui, i18n::text(self.common.app_language, "Delete project"))
                .clicked()
            {
                *context_dialog = Some(AppDialog::WorkflowDeleteConfirm {
                    target: WorkflowDeleteTarget::Project {
                        project_path: workflow_project_path(tree, project),
                        project_key: project.key.clone(),
                    },
                });
                ui.close();
            }
        });
        if marker_clicked || response.clicked() {
            *toggled_project_key = Some(project_state_key);
        }
        if !collapsed {
            for task in &project.tasks {
                self.render_workflow_task_node(
                    ui,
                    tree,
                    project,
                    task,
                    selected,
                    target,
                    context_dialog,
                    copy_path,
                    agent_action,
                );
            }
        }
    }

    /// 绘制 workflow task 节点。
    fn render_workflow_task_node(
        &self,
        ui: &mut Ui,
        tree: &WorkflowTree,
        project: &WorkflowProjectNode,
        task: &WorkflowTaskNode,
        selected: Option<&WorkflowSelectionTarget>,
        target: &mut Option<WorkflowSelectionTarget>,
        context_dialog: &mut Option<AppDialog>,
        copy_path: &mut Option<String>,
        agent_action: &mut Option<WorkflowAgentUiAction>,
    ) {
        let task_target = WorkflowSelectionTarget::Task {
            task_path: task.path.clone(),
        };
        let selected = workflow_task_is_selected(task, selected);
        let done = workflow_task_done(task);
        let (response, _) = workflow_tree_row(
            ui,
            1,
            None,
            None,
            done,
            &task.label,
            selected,
            self.workflow_selection_is_busy(tree, &task_target)
                .then_some("BUSY"),
        );
        egui_antd::context_menu(ui, &response, |ui| {
            self.workflow_agent_context_items(ui, tree, &task_target, agent_action);
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Copy path"))
                .clicked()
            {
                *copy_path = Some(workflow_task_copy_path(tree, project, task));
                ui.close();
            }
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Rename task"))
                .clicked()
            {
                *context_dialog = Some(AppDialog::WorkflowRenameTask {
                    task_path: task.path.clone(),
                    key: workflow_task_dialog_key(task),
                });
                ui.close();
            }
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Add step"))
                .clicked()
            {
                *context_dialog = Some(AppDialog::WorkflowAddStep {
                    task_path: task.path.clone(),
                    key: String::new(),
                    desc: String::new(),
                });
                ui.close();
            }
            if egui_antd::menu_danger(ui, i18n::text(self.common.app_language, "Delete task"))
                .clicked()
            {
                *context_dialog = Some(AppDialog::WorkflowDeleteConfirm {
                    target: WorkflowDeleteTarget::Task {
                        task_path: task.path.clone(),
                        label: task.label.clone(),
                    },
                });
                ui.close();
            }
        });
        if response.clicked() {
            *target = Some(task_target);
        }
    }

    /// 绘制 workflow step 节点。
    fn render_workflow_step_node(
        &self,
        ui: &mut Ui,
        tree: &WorkflowTree,
        task: &WorkflowTaskNode,
        step: &WorkflowStepNode,
        depth: usize,
        selected_target: Option<&WorkflowSelectionTarget>,
        selected_step_paths: &BTreeSet<Vec<usize>>,
        target: &mut Option<WorkflowSelectionTarget>,
        step_select: &mut Option<WorkflowStepSelect>,
        context_dialog: &mut Option<AppDialog>,
        merge_step_paths: &mut Option<Vec<Vec<usize>>>,
        copy_path: &mut Option<String>,
        path_parts: &[String],
        language: AppLanguage,
        agent_action: &mut Option<WorkflowAgentUiAction>,
    ) {
        let step_target = WorkflowSelectionTarget::Step {
            task_path: task.path.clone(),
            step_path: step.path.clone(),
        };
        let mut step_path_parts = path_parts.to_vec();
        step_path_parts.push(step.title.clone());
        let step_selected = selected_step_paths.contains(&step.path);
        let selected = step_selected || selected_target == Some(&step_target);
        let (response, _) = workflow_tree_row(
            ui,
            depth,
            None,
            None,
            step.checked,
            &step.title,
            selected,
            self.workflow_selection_is_busy(tree, &step_target)
                .then_some("BUSY"),
        );
        egui_antd::context_menu(ui, &response, |ui| {
            self.workflow_agent_context_items(ui, tree, &step_target, agent_action);
            if step_selected
                && selected_step_paths.len() >= 2
                && egui_antd::menu_action(ui, i18n::text(language, "Merge steps")).clicked()
            {
                *merge_step_paths = Some(selected_step_paths.iter().cloned().collect());
                ui.close();
            }
            if egui_antd::menu_action(ui, i18n::text(language, "Copy path")).clicked() {
                *copy_path = Some(workflow_path_from_parts(&step_path_parts));
                ui.close();
            }
            if egui_antd::menu_action(ui, i18n::text(language, "Rename step")).clicked() {
                *context_dialog = Some(AppDialog::WorkflowRenameStep {
                    task_path: task.path.clone(),
                    step_path: step.path.clone(),
                    key: step.title.clone(),
                });
                ui.close();
            }
            if egui_antd::menu_danger(ui, i18n::text(language, "Delete step")).clicked() {
                *context_dialog = Some(AppDialog::WorkflowDeleteConfirm {
                    target: WorkflowDeleteTarget::Step {
                        task_path: task.path.clone(),
                        step_path: step.path.clone(),
                        title: step.title.clone(),
                    },
                });
                ui.close();
            }
        });
        if response.clicked() {
            if ui.input(|input| input.modifiers.ctrl) {
                *step_select = Some(WorkflowStepSelect::Toggle {
                    step_path: step.path.clone(),
                });
            } else if ui.input(|input| input.modifiers.shift) {
                *step_select = Some(WorkflowStepSelect::Range {
                    step_path: step.path.clone(),
                });
            } else {
                *step_select = Some(WorkflowStepSelect::Single {
                    step_path: step.path.clone(),
                });
                *target = Some(step_target);
            }
        }
    }

    pub(super) fn center_panel(&mut self, ui: &mut Ui) {
        if self.common.workspace.slots.is_empty() {
            self.empty_workspace_surface(ui);
            return;
        }

        let content_rect = ui.max_rect().shrink(2.0);
        let mut content_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(content_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        content_ui.set_clip_rect(content_rect);
        let ui = &mut content_ui;

        let location = self.common.router.current();
        let index = self.active_workspace();
        let current_mode = location.center_mode();
        if self.common.workspace.slots[index].data.nmk.mode.is_nmk() {
            // The NMK view shares the work area with Live Panels (e.g. the NMK overview).
            self.workspace_center_with_live_panel(ui, current_mode);
            return;
        }
        let markdown_outline_collapsed = self.common.workspace.slots[index]
            .data
            .markdown_outline_collapsed;

        let mut agent_tab_action = None;
        if self.app_fullscreen {
            self.workspace_center_with_live_panel(ui, current_mode);
        } else {
            StripBuilder::new(ui)
                .clip(true)
                .size(Size::exact(26.0))
                .size(Size::remainder())
                .vertical(|mut strip| {
                    strip.strip(|builder| {
                        builder
                            .size(Size::remainder())
                            .size(Size::exact(248.0))
                            .horizontal(|mut strip| {
                                strip.cell(|ui| {
                                    agent_tab_action = workspace_mode_tabs(
                                        ui,
                                        current_mode,
                                        markdown_outline_collapsed,
                                        self.common.app_language,
                                        |mode| {
                                            self.queue_app_event(AppEvent::WorkspaceAction(
                                                self.common.workspace.slots[index]
                                                    .data
                                                    .path
                                                    .clone(),
                                                WorkspaceAction::SetMode(mode),
                                            ));
                                        },
                                    );
                                });
                                strip.cell(|ui| {
                                    self.workspace_header_actions(ui);
                                });
                            });
                    });
                    strip.cell(|ui| self.workspace_center_with_live_panel(ui, current_mode));
                });
        }
        if let Some(action) = agent_tab_action {
            self.handle_agent_tab_action(action);
        }
    }

    /// 绘制全屏 Alt 临时操作浮层。
    pub(super) fn fullscreen_workspace_action_overlay(&mut self, ctx: &egui::Context) {
        const WIDTH: f32 = 248.0;
        const HEIGHT: f32 = 26.0;
        const MARGIN: f32 = 12.0;

        let screen = ctx.content_rect();
        let pos = egui::pos2(screen.right() - WIDTH - MARGIN, screen.top() + MARGIN);
        let interactive = self.top_input_layer().is_none();
        egui::Area::new(egui::Id::unique("fullscreen-workspace-action-overlay"))
            .enabled(interactive)
            .interactable(interactive)
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                ui.set_min_size(Vec2::new(WIDTH, HEIGHT));
                ui.set_max_size(Vec2::new(WIDTH, HEIGHT));
                self.workspace_header_actions(ui);
            });
    }

    /// 绘制 workspace header 右侧的 Rest/Reset/Help 操作。
    fn workspace_header_actions(&mut self, ui: &mut Ui) {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if help_entry_button(ui, self.common.app_language).clicked() {
                self.queue_app_event(AppEvent::InputUiCommand(UiCommand::OpenHelp));
            }

            let reset_work = self.common.pomodoro.phase == PomodoroPhase::Working;
            if work_entry_button(
                ui,
                self.common.runtime_settings.pomodoro_enabled,
                reset_work,
                self.common.app_language,
            )
            .clicked()
            {
                self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::StartPomodoroWork));
            }

            if rest_entry_button(
                ui,
                self.common.runtime_settings.pomodoro_enabled,
                self.common.app_language,
            )
            .clicked()
            {
                self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::StartPomodoroRest));
            }
        });
    }

    /// Renders the route content that remains visible in F11 app fullscreen; an NMK workspace
    /// shows its NMK view. Example: N:M:K on -> tree, manager group and work pane.
    pub(super) fn workspace_center_surface(&mut self, ui: &mut Ui, current_mode: CenterMode) {
        if self.common.workspace.slots[self.active_workspace()]
            .data
            .nmk
            .mode
            .is_nmk()
        {
            self.nmk_surface(ui);
            return;
        }
        let workflow_context = (self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.outline_tab)
            == Some(&OutlinePanelTab::Workflow))
        .then(|| {
            self.common
                .workspace
                .slots
                .get(self.active_workspace())
                .map(|slot| &slot.workflow)
                .and_then(|state| Some((state.tree.clone()?, state.selected.clone())))
        })
        .flatten();
        if let Some((tree, selected)) = workflow_context
            && self.workflow_agent_workbench_surface(ui, &tree, selected.as_ref())
        {
            return;
        }
        match current_mode {
            CenterMode::Agent => self.agent_surface(ui, current_mode),
            CenterMode::Terminal => self.agent_surface(ui, current_mode),
            CenterMode::Editor | CenterMode::Preview => {
                if self.workflow_task_surface_visible() {
                    self.workflow_task_surface(ui)
                } else {
                    self.markdown_surface(ui, current_mode)
                }
            }
        }
    }

    pub(super) fn agent_surface(&mut self, ui: &mut Ui, mode: CenterMode) {
        match mode {
            CenterMode::Agent | CenterMode::Terminal => self.agent_columns_surface(ui),
            CenterMode::Editor | CenterMode::Preview => {}
        }
    }

    /// Renders all visible Agent rows and columns for the active workspace.
    pub(super) fn agent_columns_surface(&mut self, ui: &mut Ui) {
        let Some(workspace) = self
            .current_workspace()
            .map(AgentSurfaceSnapshot::from_workspace)
        else {
            return;
        };
        let rows = workspace.agent_rows.clone();
        if rows.is_empty() {
            return;
        }
        let width = ui.available_width();
        let total_height = ui.available_height().max(1.0);
        let row_splitter_height = 6.0;
        let collapsed_row_height = 28.0;
        let collapsed_height =
            rows.iter().filter(|row| row.collapsed).count() as f32 * collapsed_row_height;
        let row_splitters = row_splitter_height * rows.len().saturating_sub(1) as f32;
        let expanded_height = (total_height - collapsed_height - row_splitters).max(1.0);
        let expanded_weight = rows
            .iter()
            .filter(|row| !row.collapsed)
            .map(|row| row.height_weight.max(0.01))
            .sum::<f32>()
            .max(0.01);
        let workspace_targets = self
            .common
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .enumerate()
            .filter(|(index, _)| *index != self.active_workspace())
            .map(|(index, workspace)| (index, workspace.name.clone()))
            .collect::<Vec<_>>();
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (row_index, row) in rows.iter().enumerate() {
                let row_height = if row.collapsed {
                    collapsed_row_height
                } else {
                    expanded_height * row.height_weight.max(0.01) / expanded_weight
                };
                let (row_rect, _) =
                    ui.allocate_exact_size(Vec2::new(width, row_height), Sense::hover());
                let mut row_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("agent-row-cell", row_index))
                        .max_rect(row_rect)
                        .layout(Layout::top_down(Align::Min)),
                );
                row_ui.set_clip_rect(row_rect);
                if row.collapsed {
                    self.collapsed_agent_row(&mut row_ui, row_index);
                } else {
                    self.agent_row_surface(
                        &mut row_ui,
                        &workspace,
                        row,
                        row_index,
                        &workspace_targets,
                    );
                }
                if row_index + 1 < rows.len() {
                    let response = ui
                        .allocate_response(
                            Vec2::new(width, row_splitter_height),
                            Sense::click_and_drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::ResizeVertical);
                    if response.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                    }
                    let stroke = if response.hovered() || response.dragged() {
                        Stroke::new(2.0, theme::primary())
                    } else {
                        Stroke::new(1.0, theme::border())
                    };
                    let center_y = response.rect.center().y;
                    ui.painter().line_segment(
                        [
                            egui::pos2(response.rect.left() + 8.0, center_y),
                            egui::pos2(response.rect.right() - 8.0, center_y),
                        ],
                        stroke,
                    );
                    if response.dragged() {
                        let delta_y = ui.input(|input| input.pointer.delta().y);
                        self.resize_agent_rows(row_index, delta_y, expanded_height);
                    }
                }
            }
        });
    }

    /// Renders a collapsed Agent row restore strip.
    fn collapsed_agent_row(&mut self, ui: &mut Ui, row_index: usize) {
        let response = ui
            .add_sized(
                [ui.available_width(), 24.0],
                egui_antd::Button::icon_only("Expand row", shell_icon("down"))
                    .size(egui_antd::Size::Small)
                    .block(true),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            self.common
                .set_agent_row_collapsed(self.active_workspace(), row_index, false);
        }
    }

    /// Renders one Agent row with horizontal columns.
    fn agent_row_surface(
        &mut self,
        ui: &mut Ui,
        workspace: &AgentSurfaceSnapshot,
        row: &data::AgentRowViewData,
        row_index: usize,
        workspace_targets: &[(usize, String)],
    ) {
        let width = ui.available_width();
        let height = ui.available_height().max(1.0);
        let splitter_width = 6.0;
        let collapsed_col_width = 28.0;
        let collapsed_width = row.columns.iter().filter(|column| column.collapsed).count() as f32
            * collapsed_col_width;
        let col_splitters = splitter_width * row.columns.len().saturating_sub(1) as f32;
        let expanded_width = (width - collapsed_width - col_splitters).max(1.0);
        let expanded_weight = row
            .columns
            .iter()
            .filter(|column| !column.collapsed)
            .map(|column| column.width_weight.max(0.01))
            .sum::<f32>()
            .max(0.01);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (column_index, column) in row.columns.iter().enumerate() {
                let col_width = if column.collapsed {
                    collapsed_col_width
                } else {
                    expanded_width * column.width_weight.max(0.01) / expanded_weight
                };
                let (column_rect, _) =
                    ui.allocate_exact_size(Vec2::new(col_width, height), Sense::hover());
                let mut column_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt((
                            "agent-column-cell",
                            row_index,
                            column_index,
                            column.id.clone(),
                        ))
                        .max_rect(column_rect)
                        .layout(Layout::top_down(Align::Min)),
                );
                column_ui.set_clip_rect(column_rect);
                if column.collapsed {
                    self.collapsed_agent_column(&mut column_ui, row_index, column_index);
                } else {
                    self.agent_column_surface(
                        &mut column_ui,
                        workspace,
                        column,
                        row_index,
                        column_index,
                        column_rect,
                        workspace_targets,
                    );
                }
                if column_index + 1 < row.columns.len() {
                    let response = ui
                        .allocate_response(
                            Vec2::new(splitter_width, height),
                            Sense::click_and_drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                    if response.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                    let stroke = if response.hovered() || response.dragged() {
                        Stroke::new(2.0, theme::primary())
                    } else {
                        Stroke::new(1.0, theme::border())
                    };
                    let center_x = response.rect.center().x;
                    ui.painter().line_segment(
                        [
                            egui::pos2(center_x, response.rect.top() + 8.0),
                            egui::pos2(center_x, response.rect.bottom() - 8.0),
                        ],
                        stroke,
                    );
                    if response.dragged() {
                        let delta_x = ui.input(|input| input.pointer.delta().x);
                        self.resize_agent_columns(row_index, column_index, delta_x, expanded_width);
                    }
                }
            }
        });
    }

    /// Renders a collapsed Agent column restore strip.
    fn collapsed_agent_column(&mut self, ui: &mut Ui, row_index: usize, column_index: usize) {
        let response = ui
            .add_sized(
                [24.0, ui.available_height().max(24.0)],
                egui_antd::Button::icon_only("Expand column", shell_icon("right"))
                    .size(egui_antd::Size::Small)
                    .block(true),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            self.common.set_agent_column_collapsed(
                self.active_workspace(),
                row_index,
                column_index,
                false,
            );
        }
    }

    /// Renders one Agent column, including its local tabs and active terminal.
    fn agent_column_surface(
        &mut self,
        ui: &mut Ui,
        workspace: &AgentSurfaceSnapshot,
        column: &data::AgentColumnViewData,
        row_index: usize,
        column_index: usize,
        column_rect: Rect,
        workspace_targets: &[(usize, String)],
    ) {
        let active_slot = AgentSlotId::from_column_slot(&column.active_slot);
        let mut next_slot = None;
        let mut agent_tab_action = None;
        let column_id = column.id.clone();
        let focused = workspace.agent_focus.is_some_and(|focus| {
            focus.row_index == row_index && focus.column_index == column_index
        });
        let content_rect = column_rect.shrink(2.0);
        let single_cell = workspace.agent_rows.len() == 1
            && workspace
                .agent_rows
                .first()
                .is_some_and(|row| row.columns.len() == 1);
        let clicked_inside = ui.input(|input| {
            input
                .pointer
                .interact_pos()
                .is_some_and(|pos| input.pointer.any_pressed() && column_rect.contains(pos))
        });
        if clicked_inside {
            self.common
                .set_agent_focus(self.active_workspace(), row_index, column_index);
        }
        let tab_top_gap = 0.0;
        let tab_height = 34.0;
        let tab_bottom_gap = 2.0;
        let tab_rect = Rect::from_min_size(
            egui::pos2(content_rect.left(), content_rect.top() + tab_top_gap),
            Vec2::new(content_rect.width(), tab_height),
        );
        let body_top = (tab_rect.bottom() + tab_bottom_gap).min(content_rect.bottom());
        let body_rect = Rect::from_min_max(
            egui::pos2(content_rect.left(), body_top),
            content_rect.right_bottom(),
        );
        let mut tab_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt((
                    "agent-column-tabs",
                    row_index,
                    column_index,
                    column_id.clone(),
                ))
                .max_rect(tab_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        tab_ui.set_clip_rect(Rect::from_min_max(
            egui::pos2(tab_rect.left(), tab_rect.top() - 2.0),
            egui::pos2(tab_rect.right(), tab_rect.bottom() + 2.0),
        ));
        tab_ui.spacing_mut().item_spacing.x = 4.0;
        for (tab_index, tab) in column.tabs.iter().enumerate() {
            self.agent_column_tab(
                &mut tab_ui,
                workspace,
                &column_id,
                row_index,
                column_index,
                tab_index,
                tab,
                &active_slot,
                workspace_targets,
                &mut next_slot,
                &mut agent_tab_action,
            );
        }
        let add_response = tab_ui
            .add_sized(
                [30.0, 30.0],
                egui_antd::Button::icon_only("Add subagent", shell_icon("plus"))
                    .size(egui_antd::Size::Small)
                    .block(true),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if add_response.clicked() {
            agent_tab_action = Some(AgentTabAction::AddSubagentToColumn {
                column_id: column_id.clone(),
            });
        }
        if let Some(slot) = next_slot.take() {
            self.select_agent_column_slot(row_index, column_index, slot);
        }
        if let Some(action) = agent_tab_action.take() {
            self.handle_agent_tab_action(action);
        }
        if body_rect.height() > 1.0 {
            let mut body_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt((
                        "agent-column-body",
                        row_index,
                        column_index,
                        column_id.clone(),
                    ))
                    .max_rect(body_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            body_ui.set_clip_rect(body_rect);
            if column.tabs.is_empty() {
                empty_document_panel(
                    &mut body_ui,
                    i18n::text(self.common.app_language, "No agent tab."),
                    self.common.app_language,
                );
            } else {
                self.agent_terminal_host_surface(
                    &mut body_ui,
                    active_slot,
                    Some(AgentGridMenuContext {
                        row_index,
                        column_index,
                        column_id: &column_id,
                        workspace,
                        workspace_targets,
                    }),
                    false,
                );
            }
        }
        if focused && !single_cell {
            ui.painter().rect_stroke(
                column_rect.shrink(1.0),
                CornerRadius::same(theme::RADIUS_SM),
                Stroke::new(1.0, Color32::from_rgb(34, 197, 94)),
                egui::StrokeKind::Inside,
            );
        }
    }

    /// Renders one tab inside an Agent column.
    fn agent_column_tab(
        &mut self,
        ui: &mut Ui,
        workspace: &AgentSurfaceSnapshot,
        column_id: &str,
        row_index: usize,
        column_index: usize,
        tab_index: usize,
        tab: &data::AgentColumnSlot,
        active_slot: &AgentSlotId,
        workspace_targets: &[(usize, String)],
        next_slot: &mut Option<AgentSlotId>,
        agent_tab_action: &mut Option<AgentTabAction>,
    ) {
        match tab {
            data::AgentColumnSlot::Main => {
                let slot = AgentSlotId::Main;
                let manually_stopped =
                    self.agent_slot_manually_stopped(self.active_workspace(), &slot);
                let response = agent_slot_tab_button(
                    ui,
                    "main",
                    if manually_stopped {
                        WorkspaceActivity::Unknown
                    } else {
                        workspace.activity
                    },
                    active_slot == &slot,
                    self.common
                        .spotlight_agents
                        .get(&workspace.agent_id)
                        .copied(),
                    &self.repaint_controller,
                );
                egui_antd::context_menu(ui, &response, |ui| {
                    agent_slot_context_menu(
                        ui,
                        slot.clone(),
                        manually_stopped,
                        workspace.agent_kind,
                        workspace.agent_model.as_deref(),
                        workspace.agent_model_provider.as_deref(),
                        workspace.agent_effort.as_deref(),
                        workspace.agent_fast_mode,
                        workspace.agent_work_dir.as_deref(),
                        workspace.helix_work_dir.as_deref(),
                        None,
                        workspace.session_id.as_deref(),
                        self.common
                            .spotlight_agents
                            .get(&workspace.agent_id)
                            .copied(),
                        true,
                        false,
                        agent_tab_action,
                        self.common.app_language,
                    );
                });
                if response.clicked() {
                    *next_slot = Some(slot);
                }
            }
            data::AgentColumnSlot::Subagent(id) => {
                let Some(subagent) = workspace
                    .subagents
                    .iter()
                    .find(|subagent| &subagent.id == id)
                else {
                    return;
                };
                let slot = AgentSlotId::Subagent(id.clone());
                let manually_stopped =
                    self.agent_slot_manually_stopped(self.active_workspace(), &slot);
                let response = agent_slot_tab_button(
                    ui,
                    &subagent.name,
                    if manually_stopped {
                        WorkspaceActivity::Unknown
                    } else {
                        subagent.activity
                    },
                    active_slot == &slot,
                    self.common
                        .spotlight_agents
                        .get(&subagent.agent_id)
                        .copied(),
                    &self.repaint_controller,
                );
                egui_antd::context_menu(ui, &response, |ui| {
                    agent_slot_context_menu(
                        ui,
                        slot.clone(),
                        manually_stopped,
                        subagent.agent_kind,
                        subagent.agent_model.as_deref(),
                        subagent.agent_model_provider.as_deref(),
                        subagent.agent_effort.as_deref(),
                        subagent.agent_fast_mode,
                        subagent.agent_work_dir.as_deref(),
                        subagent.helix_work_dir.as_deref(),
                        Some(subagent.name.as_str()),
                        subagent.session_id.as_deref(),
                        self.common
                            .spotlight_agents
                            .get(&subagent.agent_id)
                            .copied(),
                        true,
                        false,
                        agent_tab_action,
                        self.common.app_language,
                    );
                    egui_antd::divider(ui, None);
                    self.agent_grid_menu_items(
                        ui,
                        row_index,
                        column_index,
                        column_id,
                        false,
                        Some((id.clone(), tab_index)),
                        agent_tab_action,
                        workspace,
                        workspace_targets,
                    );
                });
                if response.clicked() {
                    *next_slot = Some(slot);
                }
            }
        }
    }

    /// Renders structural Agent grid menu actions.
    pub(super) fn agent_grid_menu_items(
        &self,
        ui: &mut Ui,
        row_index: usize,
        column_index: usize,
        column_id: &str,
        include_structure: bool,
        subagent: Option<(String, usize)>,
        agent_tab_action: &mut Option<AgentTabAction>,
        workspace: &AgentSurfaceSnapshot,
        workspace_targets: &[(usize, String)],
    ) {
        if include_structure {
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Add row")).clicked()
            {
                *agent_tab_action = Some(AgentTabAction::AddRow { row_index });
                ui.close();
            }
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Add col")).clicked()
            {
                *agent_tab_action = Some(AgentTabAction::AddColumn { row_index });
                ui.close();
            }
            if row_index > 0
                && egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Close row"))
                    .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::CloseRow { row_index });
                ui.close();
            }
            if (row_index != 0 || column_index != 0)
                && egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Close col"))
                    .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::CloseColumn {
                    row_index,
                    column_index,
                });
                ui.close();
            }
            egui_antd::divider(ui, None);
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Collapse col"))
                .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::CollapseColumn {
                    row_index,
                    column_index,
                });
                ui.close();
            }
            if egui_antd::menu_action(
                ui,
                i18n::text(self.common.app_language, "Collapse other cols"),
            )
            .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::CollapseOtherColumns {
                    row_index,
                    column_index,
                });
                ui.close();
            }
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Collapse row"))
                .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::CollapseRow { row_index });
                ui.close();
            }
            if egui_antd::menu_action(
                ui,
                i18n::text(self.common.app_language, "Collapse other rows"),
            )
            .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::CollapseOtherRows { row_index });
                ui.close();
            }
            let row_col_count = workspace
                .agent_rows
                .get(row_index)
                .map(|row| row.columns.len())
                .unwrap_or_default();
            if row_col_count > 1
                && egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Equalize cols"))
                    .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::EqualizeColumns { row_index });
                ui.close();
            }
            if workspace.agent_rows.len() > 1
                && egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Equalize rows"))
                    .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::EqualizeRows);
                ui.close();
            }
        }
        if let Some((id, tab_index)) = subagent {
            if include_structure {
                egui_antd::divider(ui, None);
            }
            if egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Close subagent"))
                .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::CloseSubagent { id: id.clone() });
                ui.close();
            }
            egui_antd::divider(ui, None);
            let row_count = workspace.agent_rows.len();
            let column_count = workspace
                .agent_rows
                .get(row_index)
                .map(|row| row.columns.len())
                .unwrap_or_default();
            if column_index > 0
                && egui_antd::menu_action(
                    ui,
                    i18n::text(self.common.app_language, "Move to left col"),
                )
                .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::MoveSubagentToLeftColumn {
                    row_index,
                    column_index,
                    id: id.clone(),
                });
                ui.close();
            }
            if column_index + 1 < column_count
                && egui_antd::menu_action(
                    ui,
                    i18n::text(self.common.app_language, "Move to right col"),
                )
                .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::MoveSubagentToRightColumn {
                    row_index,
                    column_index,
                    id: id.clone(),
                });
                ui.close();
            }
            if row_index > 0
                && workspace
                    .agent_rows
                    .get(row_index - 1)
                    .is_some_and(|row| !row.columns.is_empty())
                && egui_antd::menu_action(
                    ui,
                    i18n::text(self.common.app_language, "Move to upper row"),
                )
                .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::MoveSubagentToUpperRow {
                    row_index,
                    column_index,
                    id: id.clone(),
                });
                ui.close();
            }
            if row_index + 1 < row_count
                && workspace
                    .agent_rows
                    .get(row_index + 1)
                    .is_some_and(|row| !row.columns.is_empty())
                && egui_antd::menu_action(
                    ui,
                    i18n::text(self.common.app_language, "Move to lower row"),
                )
                .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::MoveSubagentToLowerRow {
                    row_index,
                    column_index,
                    id: id.clone(),
                });
                ui.close();
            }
            egui_antd::divider(ui, None);
            egui_antd::submenu(
                ui,
                i18n::text(self.common.app_language, "Move to workspace"),
                |ui| {
                    if workspace_targets.is_empty() {
                        ui.add_enabled_ui(false, |ui| {
                            egui_antd::menu_action(
                                ui,
                                i18n::text(self.common.app_language, "No other workspace"),
                            )
                        })
                        .inner;
                    }
                    for (target_index, target_name) in workspace_targets {
                        if egui_antd::menu_action(ui, target_name).clicked() {
                            *agent_tab_action = Some(AgentTabAction::MoveSubagentToWorkspace {
                                id: id.clone(),
                                target_index: *target_index,
                            });
                            ui.close();
                        }
                    }
                },
            );
            let first_movable = usize::from(row_index == 0 && column_index == 0);
            let tab_count = workspace
                .agent_rows
                .get(row_index)
                .and_then(|row| row.columns.get(column_index))
                .map(|column| column.tabs.len())
                .unwrap_or_default();
            if ui
                .add_enabled_ui(tab_index > first_movable, |ui| {
                    egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Move left"))
                })
                .inner
                .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::MoveSubagentLeft {
                    row_index,
                    column_id: column_id.to_string(),
                    id: id.clone(),
                });
                ui.close();
            }
            if ui
                .add_enabled_ui(tab_index + 1 < tab_count, |ui| {
                    egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Move right"))
                })
                .inner
                .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::MoveSubagentRight {
                    row_index,
                    column_id: column_id.to_string(),
                    id: id.clone(),
                });
                ui.close();
            }
            if ui
                .add_enabled_ui(tab_index > first_movable, |ui| {
                    egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Move to head"))
                })
                .inner
                .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::MoveSubagentToHead {
                    row_index,
                    column_id: column_id.to_string(),
                    id: id.clone(),
                });
                ui.close();
            }
            if ui
                .add_enabled_ui(tab_index + 1 < tab_count, |ui| {
                    egui_antd::menu_action(ui, i18n::text(self.common.app_language, "Move to tail"))
                })
                .inner
                .clicked()
            {
                *agent_tab_action = Some(AgentTabAction::MoveSubagentToTail {
                    row_index,
                    column_id: column_id.to_string(),
                    id: id.clone(),
                });
                ui.close();
            }
        }
    }

    /// Selects the active tab for one Agent column and global keyboard focus.
    fn select_agent_column_slot(
        &mut self,
        row_index: usize,
        column_index: usize,
        slot: AgentSlotId,
    ) {
        let active_index = self.active_workspace();
        let Some(workspace) = self
            .common
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        if let Some(column) = workspace
            .agent_rows
            .get_mut(row_index)
            .and_then(|row| row.columns.get_mut(column_index))
        {
            column.active_slot = slot.to_column_slot();
        }
        self.common
            .set_agent_focus(self.active_workspace(), row_index, column_index);
        self.persist_workspaces();
        self.request_app_repaint();
    }

    /// Adjusts adjacent Agent column width weights from a splitter drag.
    fn resize_agent_columns(
        &mut self,
        row_index: usize,
        left_index: usize,
        delta_x: f32,
        content_width: f32,
    ) {
        let active_index = self.active_workspace();
        let Some(workspace) = self
            .common
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        let Some(row) = workspace.agent_rows.get_mut(row_index) else {
            return;
        };
        if left_index + 1 >= row.columns.len() || content_width <= 1.0 {
            return;
        }
        let min_weight = (80.0 / content_width).min(0.2);
        let (left, right) = row.columns.split_at_mut(left_index + 1);
        if !termframe::widgets::grid::transfer_weight(
            &mut left[left_index].width_weight,
            &mut right[0].width_weight,
            delta_x / content_width,
            min_weight,
        ) {
            return;
        }
        data::normalize_agent_column_widths(&mut row.columns);
        self.persist_workspaces();
        self.request_app_repaint();
    }

    /// Adjusts adjacent Agent row height weights from a splitter drag.
    fn resize_agent_rows(&mut self, top_index: usize, delta_y: f32, content_height: f32) {
        let active_index = self.active_workspace();
        let Some(workspace) = self
            .common
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        if top_index + 1 >= workspace.agent_rows.len() || content_height <= 1.0 {
            return;
        }
        let min_weight = (90.0 / content_height).min(0.2);
        let (top, bottom) = workspace.agent_rows.split_at_mut(top_index + 1);
        if !termframe::widgets::grid::transfer_weight(
            &mut top[top_index].height_weight,
            &mut bottom[0].height_weight,
            delta_y / content_height,
            min_weight,
        ) {
            return;
        }
        data::normalize_agent_row_heights(&mut workspace.agent_rows);
        self.persist_workspaces();
        self.request_app_repaint();
    }

    /// 绘制 workflow task 专属工作台。
    pub(super) fn workflow_task_surface(&mut self, ui: &mut Ui) {
        let Some(tree) = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .and_then(|state| state.tree.clone())
        else {
            return;
        };
        let Some((repo_path, project_label, task)) = self.current_workflow_task_context() else {
            empty_document_panel(
                ui,
                i18n::text(self.common.app_language, "Select a workflow task."),
                self.common.app_language,
            );
            return;
        };
        let selected = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .and_then(|state| state.selected.clone());
        let selected_step_paths = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .filter(|state| state.step_selection_task_path.as_deref() == Some(task.path.as_path()))
            .map(|state| state.selected_step_paths.clone())
            .unwrap_or_default();
        let mut target = None;
        let mut step_select = None;
        let mut context_dialog = None;
        let mut merge_step_paths = None;
        let mut agent_action = None;
        let available = ui.available_size();
        if available.x <= 1.0 || available.y <= 1.0 {
            return;
        }
        let mut copy_path = None;
        let left_width = (ui.available_width() * 0.32).clamp(220.0, 360.0);
        let desc_height = (available.y * 0.28)
            .clamp(110.0, 220.0)
            .min((available.y - 160.0).max(80.0));
        StripBuilder::new(ui)
            .size(Size::exact(desc_height))
            .size(Size::exact(10.0))
            .size(Size::remainder())
            .vertical(|mut strip| {
                strip.cell(|ui| {
                    self.workflow_task_desc_editor_surface(ui);
                });
                strip.empty();
                strip.strip(|builder| {
                    builder
                        .size(Size::exact(left_width))
                        .size(Size::exact(10.0))
                        .size(Size::remainder())
                        .horizontal(|mut strip| {
                            strip.cell(|ui| {
                                workflow_task_step_tree_panel(
                                    self,
                                    ui,
                                    &tree,
                                    &task,
                                    selected.as_ref(),
                                    &selected_step_paths,
                                    &mut target,
                                    &mut step_select,
                                    &mut context_dialog,
                                    &mut merge_step_paths,
                                    &mut copy_path,
                                    &repo_path,
                                    &project_label,
                                    self.common.app_language,
                                    &mut agent_action,
                                );
                            });
                            strip.empty();
                            strip.cell(|ui| {
                                self.workflow_step_editor_surface(ui);
                            });
                        });
                });
            });
        if let Some(action) = agent_action {
            self.apply_workflow_agent_ui_action(ui.ctx(), &tree, action);
        } else if let Some(dialog) = context_dialog {
            self.set_active_app_dialog(Some(dialog));
        } else if let Some(step_paths) = merge_step_paths {
            let title = workflow_merge_default_title(&task, &step_paths);
            self.set_active_app_dialog(Some(AppDialog::WorkflowMergeSteps {
                task_path: task.path.clone(),
                step_paths,
                title,
            }));
        } else if let Some(path) = copy_path {
            ui.ctx().copy_text(path);
            self.push_toast(
                i18n::text(self.common.app_language, "Workflow path copied"),
                ToastLevel::Success,
            );
        } else if let Some(target) = target {
            self.request_workflow_target(ui.ctx(), target);
        } else if let Some(step_select) = step_select {
            self.apply_workflow_step_selection(&task, step_select);
        }
    }

    /// Renders the fullscreen workflow quick modal with tree, steps, and editors.
    ///
    /// Example: fullscreen `Alt+Z` -> compact project/task tree, step tree, task and step editors.
    pub(super) fn workflow_quick_modal_surface(&mut self, ui: &mut Ui) {
        let (loading, load_error) = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .map(|state| (state.loading, state.load_error.clone()))
            .unwrap_or((false, None));
        let selected = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .and_then(|state| state.selected.clone());
        let tree = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .and_then(|state| state.tree.clone());
        let Some(tree) = tree else {
            if loading {
                workflow_empty_editor_message(
                    ui,
                    i18n::text(self.common.app_language, "Loading workflow..."),
                );
                return;
            }
            let Some(error) = load_error else {
                workflow_empty_editor_message(
                    ui,
                    i18n::text(self.common.app_language, "Loading workflow..."),
                );
                return;
            };
            ui.vertical_centered(|ui| {
                egui_antd::typography(ui, egui_antd::TextKind::Danger, &error);
            });
            return;
        };
        if workflow_root_missing(Some(&tree)) {
            ui.vertical_centered(|ui| {
                ui.add_space(10.0);
                if primary_action(ui, i18n::text(self.common.app_language, "Create root.md"))
                    .clicked()
                {
                    self.request_workflow_mutation(WorkflowMutationRequest::InitRoot);
                }
            });
            return;
        }

        let mut target = None;
        let mut toggled_project_key = None;
        let mut context_dialog = None;
        let mut copy_path = None;
        let mut scan_sub_workflows = false;
        let mut step_select = None;
        let mut merge_step_paths = None;
        let mut agent_action = None;
        let task_context = self.current_workflow_task_context();
        let selected_step_paths = task_context
            .as_ref()
            .and_then(|(_, _, task)| {
                self.common
                    .workspace
                    .slots
                    .get(self.active_workspace())
                    .map(|slot| &slot.workflow)
                    .filter(|state| {
                        state.step_selection_task_path.as_deref() == Some(task.path.as_path())
                    })
                    .map(|state| state.selected_step_paths.clone())
            })
            .unwrap_or_default();

        let available = ui.available_size();
        if available.x <= 1.0 || available.y <= 1.0 {
            return;
        }
        let first_width = available.x.clamp(220.0, 260.0);
        let second_width = available.x.clamp(240.0, 300.0);
        StripBuilder::new(ui)
            .size(Size::exact(first_width))
            .size(Size::exact(8.0))
            .size(Size::exact(second_width))
            .size(Size::exact(8.0))
            .size(Size::remainder())
            .horizontal(|mut strip| {
                strip.cell(|ui| {
                    self.workflow_quick_tree_column(
                        ui,
                        &tree,
                        selected.as_ref(),
                        &mut target,
                        &mut toggled_project_key,
                        &mut context_dialog,
                        &mut copy_path,
                        &mut scan_sub_workflows,
                        &mut agent_action,
                    );
                });
                strip.empty();
                strip.cell(|ui| {
                    if let Some((repo_path, project_label, task)) = task_context.as_ref() {
                        workflow_task_step_tree_panel(
                            self,
                            ui,
                            &tree,
                            task,
                            selected.as_ref(),
                            &selected_step_paths,
                            &mut target,
                            &mut step_select,
                            &mut context_dialog,
                            &mut merge_step_paths,
                            &mut copy_path,
                            repo_path,
                            project_label,
                            self.common.app_language,
                            &mut agent_action,
                        );
                    } else {
                        workflow_empty_editor_message(
                            ui,
                            i18n::text(self.common.app_language, "Select a workflow task."),
                        );
                    }
                });
                strip.empty();
                strip.cell(|ui| {
                    if self.workflow_agent_workbench_surface(ui, &tree, selected.as_ref()) {
                        return;
                    }
                    StripBuilder::new(ui)
                        .size(Size::remainder())
                        .size(Size::exact(8.0))
                        .size(Size::remainder())
                        .vertical(|mut strip| {
                            strip.cell(|ui| self.workflow_task_desc_editor_surface_inner(ui, true));
                            strip.empty();
                            strip.cell(|ui| self.workflow_step_editor_surface_inner(ui, true));
                        });
                });
            });

        if let Some(action) = agent_action {
            self.apply_workflow_agent_ui_action(ui.ctx(), &tree, action);
        } else if let Some(dialog) = context_dialog {
            self.set_active_app_dialog(Some(dialog));
        } else if let Some(step_paths) = merge_step_paths {
            if let Some((_, _, task)) = task_context.as_ref() {
                let title = workflow_merge_default_title(task, &step_paths);
                self.set_active_app_dialog(Some(AppDialog::WorkflowMergeSteps {
                    task_path: task.path.clone(),
                    step_paths,
                    title,
                }));
            }
        } else if let Some(path) = copy_path {
            ui.ctx().copy_text(path);
            self.push_toast(
                i18n::text(self.common.app_language, "Workflow path copied"),
                ToastLevel::Success,
            );
        } else if scan_sub_workflows {
            self.request_sub_workflow_scan(ui.ctx(), self.active_workspace());
        } else if let Some(key) = toggled_project_key {
            let active_index = self.active_workspace();
            if let Some(state) = self
                .common
                .workspace
                .slots
                .get_mut(active_index)
                .map(|slot| &mut slot.workflow)
                && !state.collapsed_project_keys.remove(&key)
            {
                state.collapsed_project_keys.insert(key);
            }
            self.request_app_repaint();
        } else if let Some(target) = target {
            self.request_workflow_quick_target(ui.ctx(), target);
        } else if let Some(step_select) = step_select
            && let Some((_, _, task)) = task_context.as_ref()
        {
            self.apply_workflow_step_selection(task, step_select);
        }
    }

    /// Renders the modal's first workflow tree column and preserves existing copy actions.
    ///
    /// Example: right-click task -> `Copy path` uses the same copied text as the outline tree.
    fn workflow_quick_tree_column(
        &self,
        ui: &mut Ui,
        tree: &WorkflowTree,
        selected: Option<&WorkflowSelectionTarget>,
        target: &mut Option<WorkflowSelectionTarget>,
        toggled_project_key: &mut Option<String>,
        context_dialog: &mut Option<AppDialog>,
        copy_path: &mut Option<String>,
        scan_sub_workflows: &mut bool,
        agent_action: &mut Option<WorkflowAgentUiAction>,
    ) {
        let collapsed_project_keys = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .map(|state| state.collapsed_project_keys.clone())
            .unwrap_or_default();
        egui_antd::AntScrollArea::vertical()
            .id_salt(("workflow-quick-tree", self.active_workspace()))
            .max_height(ui.available_height().max(1.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                self.render_workflow_root_node(
                    ui,
                    tree,
                    selected,
                    target,
                    context_dialog,
                    copy_path,
                    scan_sub_workflows,
                    agent_action,
                );
                for project in &tree.projects {
                    self.render_workflow_project_node(
                        ui,
                        tree,
                        project,
                        collapsed_project_keys
                            .contains(&workflow_project_state_key(tree, &project.key)),
                        selected,
                        target,
                        toggled_project_key,
                        context_dialog,
                        copy_path,
                        agent_action,
                    );
                }
                for sub_workflow in &tree.sub_workflows {
                    ui.add_space(8.0);
                    egui_antd::divider(ui, None);
                    ui.add_space(6.0);
                    egui_antd::typography(
                        ui,
                        egui_antd::TextKind::Secondary,
                        display_path(&sub_workflow.repo_path),
                    );
                    self.render_workflow_root_node(
                        ui,
                        sub_workflow,
                        selected,
                        target,
                        context_dialog,
                        copy_path,
                        scan_sub_workflows,
                        agent_action,
                    );
                    for project in &sub_workflow.projects {
                        self.render_workflow_project_node(
                            ui,
                            sub_workflow,
                            project,
                            collapsed_project_keys
                                .contains(&workflow_project_state_key(sub_workflow, &project.key)),
                            selected,
                            target,
                            toggled_project_key,
                            context_dialog,
                            copy_path,
                            agent_action,
                        );
                    }
                }
                if workflow_projects(tree).next().is_none() {
                    egui_antd::typography(
                        ui,
                        egui_antd::TextKind::Secondary,
                        i18n::text(self.common.app_language, "No workflow projects"),
                    );
                }
            });
    }

    /// 应用 task 工作台里的 step 单选或 Shift 范围选择。
    pub(super) fn apply_workflow_step_selection(
        &mut self,
        task: &WorkflowTaskNode,
        select: WorkflowStepSelect,
    ) {
        let active_index = self.active_workspace();
        let Some(state) = self
            .common
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.workflow)
        else {
            return;
        };
        match select {
            WorkflowStepSelect::Single { step_path } => {
                state.selected_step_paths.clear();
                state.selected_step_paths.insert(step_path.clone());
                state.step_selection_anchor = Some(step_path);
                state.step_selection_task_path = Some(task.path.clone());
            }
            WorkflowStepSelect::Range { step_path } => {
                let anchor = state
                    .step_selection_task_path
                    .as_deref()
                    .filter(|path| *path == task.path.as_path())
                    .and_then(|_| state.step_selection_anchor.clone())
                    .unwrap_or_else(|| step_path.clone());
                state.selected_step_paths = workflow_step_path_range(task, &anchor, &step_path);
                state.step_selection_anchor = Some(anchor);
                state.step_selection_task_path = Some(task.path.clone());
            }
            WorkflowStepSelect::Toggle { step_path } => {
                if state.step_selection_task_path.as_deref() != Some(task.path.as_path()) {
                    state.selected_step_paths.clear();
                }
                if !state.selected_step_paths.remove(&step_path) {
                    state.selected_step_paths.insert(step_path.clone());
                }
                state.step_selection_anchor = Some(step_path);
                state.step_selection_task_path = Some(task.path.clone());
            }
        }
        self.request_app_repaint();
    }

    /// 返回当前 workflow task 工作台对应的项目名和 task 节点。
    fn current_workflow_task_context(&self) -> Option<(PathBuf, String, WorkflowTaskNode)> {
        let state = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)?;
        let selected = state.selected.as_ref()?;
        let task_path = match selected {
            WorkflowSelectionTarget::Task { task_path }
            | WorkflowSelectionTarget::Step { task_path, .. } => task_path,
            WorkflowSelectionTarget::WorkspaceRoot { .. }
            | WorkflowSelectionTarget::Project { .. } => {
                return None;
            }
        };
        workflow_trees(state.tree.as_ref()?).find_map(|tree| {
            tree.projects.iter().find_map(|project| {
                project
                    .tasks
                    .iter()
                    .find(|task| task.path == *task_path)
                    .cloned()
                    .map(|task| (tree.repo_path.clone(), project.label.clone(), task))
            })
        })
    }

    /// 绘制 workflow task 说明编辑器。
    pub(super) fn workflow_task_desc_editor_surface(&mut self, ui: &mut Ui) {
        let interactive = self.center_surface_accepts_keyboard_input();
        self.workflow_task_desc_editor_surface_inner(ui, interactive);
    }

    /// Renders the task description editor with caller-controlled interactivity.
    ///
    /// Example: center surface uses normal keyboard ownership; quick modal passes `true`.
    pub(super) fn workflow_task_desc_editor_surface_inner(
        &mut self,
        ui: &mut Ui,
        interactive: bool,
    ) {
        let Some(editor) = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .and_then(|state| state.task_editor.as_ref())
            .cloned()
        else {
            workflow_empty_editor_message(
                ui,
                i18n::text(self.common.app_language, "Select a workflow task."),
            );
            return;
        };
        let editor_font = effective_editor_font_id(&self.font_settings);
        let mut next_task_text = editor.task_text.clone();
        let save_error = editor.save_error.clone();
        let preview = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .is_some_and(|state| state.preview_fragments);
        let available = ui.available_size();
        if available.x <= 1.0 || available.y <= 1.0 {
            return;
        }
        if let Some(error) = save_error {
            document_error_strip(ui, &error);
            ui.add_space(8.0);
        }
        if preview {
            let preview_blocks = self.workflow_preview_blocks(&next_task_text, &editor.task_path);
            workflow_fragment_preview(
                ui,
                (
                    "workflow-task-desc-preview",
                    self.active_workspace(),
                    editor.task_path.clone(),
                ),
                &preview_blocks,
                self.common.workspace.theme_mode,
                ui.available_height().max(1.0),
            );
        } else {
            let ime_dirty = workflow_fragment_editor(
                ui,
                (
                    "workflow-task-desc-editor",
                    self.active_workspace(),
                    editor.task_path.clone(),
                ),
                &mut next_task_text,
                editor_font,
                interactive,
                ui.available_height().max(1.0),
            );
            if ime_dirty {
                self.pending_input_repaint = true;
            }
            let active_index = self.active_workspace();
            if let Some(state) = self
                .common
                .workspace
                .slots
                .get_mut(active_index)
                .map(|slot| &mut slot.workflow)
                && let Some(current) = state.task_editor.as_mut()
            {
                current.task_text = next_task_text;
            }
        }
    }

    /// 绘制 workflow step 片段编辑器。
    pub(super) fn workflow_step_editor_surface(&mut self, ui: &mut Ui) {
        let interactive = self.center_surface_accepts_keyboard_input();
        self.workflow_step_editor_surface_inner(ui, interactive);
    }

    /// Renders the step description editor with caller-controlled interactivity.
    ///
    /// Example: quick modal passes `true` so text editing works while the modal is open.
    pub(super) fn workflow_step_editor_surface_inner(&mut self, ui: &mut Ui, interactive: bool) {
        let Some(editor) = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .and_then(|state| state.editor.as_ref())
            .cloned()
        else {
            workflow_empty_editor_message(
                ui,
                i18n::text(self.common.app_language, "Select a workflow step to edit."),
            );
            return;
        };
        let editor_font = effective_editor_font_id(&self.font_settings);
        let mut next_step_text = editor.step_text.clone();
        let save_error = editor.save_error.clone();
        let preview = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .is_some_and(|state| state.preview_fragments);
        let available = ui.available_size();
        if available.x <= 1.0 || available.y <= 1.0 {
            return;
        }
        if let Some(error) = save_error {
            document_error_strip(ui, &error);
            ui.add_space(8.0);
        }
        if preview {
            let preview_blocks = self.workflow_preview_blocks(&next_step_text, &editor.task_path);
            workflow_fragment_preview(
                ui,
                (
                    "workflow-step-preview",
                    self.active_workspace(),
                    editor.task_path.clone(),
                    editor.step_path.clone(),
                ),
                &preview_blocks,
                self.common.workspace.theme_mode,
                ui.available_height().max(1.0),
            );
        } else {
            let ime_dirty = workflow_fragment_editor(
                ui,
                (
                    "workflow-step-editor",
                    self.active_workspace(),
                    editor.task_path.clone(),
                    editor.step_path.clone(),
                ),
                &mut next_step_text,
                editor_font,
                interactive,
                ui.available_height().max(1.0),
            );
            if ime_dirty {
                self.pending_input_repaint = true;
            }
            let active_index = self.active_workspace();
            if let Some(state) = self
                .common
                .workspace
                .slots
                .get_mut(active_index)
                .map(|slot| &mut slot.workflow)
                && let Some(current) = state.editor.as_mut()
            {
                current.step_text = next_step_text;
            }
        }
    }

    /// Present the Terminal drawer inside the workspace. Example: open -> bounded Ant Drawer.
    pub(super) fn workspace_terminal_overlay(&mut self, ctx: &egui::Context) {
        self.workspace_drawer(ctx, LayerKind::Terminal, Self::workspace_terminal_drawer);
    }

    /// Present the Helix drawer inside the workspace. Example: open -> bounded Ant Drawer.
    pub(super) fn helix_overlay(&mut self, ctx: &egui::Context) {
        self.workspace_drawer(ctx, LayerKind::Helix, Self::helix_drawer);
    }

    /// Present the Notifications drawer inside the workspace. Example: open -> bounded Ant Drawer.
    pub(super) fn notification_overlay(&mut self, ctx: &egui::Context) {
        self.workspace_drawer(ctx, LayerKind::Notifications, Self::notification_drawer);
    }

    pub(super) fn workspace_terminal_drawer(&mut self, ui: &mut Ui) {
        ui.set_min_width(ui.available_width());
        self.terminal_host_surface(ui, TerminalSurfaceKind::Workspace);
    }

    pub(super) fn helix_drawer(&mut self, ui: &mut Ui) {
        ui.set_min_width(ui.available_width());
        self.helix_host_surface(ui);
    }

    pub(super) fn notification_drawer(&mut self, ui: &mut Ui) {
        ui.set_min_width(ui.available_width());
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 2.0);
        let mut split_x = ui.cursor().left();
        StripBuilder::new(ui)
            .size(Size::relative(0.42))
            .size(Size::remainder())
            .clip(true)
            .horizontal(|mut strip| {
                strip.cell(|ui| {
                    split_x = ui.max_rect().right() + ui.spacing().item_spacing.x * 0.5;
                    self.notification_lines_panel(ui);
                });
                strip.cell(|ui| self.workspace_memo_panel(ui));
            });
        ui.painter().vline(
            split_x,
            ui.max_rect().y_range(),
            Stroke::new(1.0, theme::border()),
        );
    }

    /// Renders the existing notification stream in the left drawer column.
    pub(super) fn notification_lines_panel(&mut self, ui: &mut Ui) {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                egui_antd::typography(
                    ui,
                    egui_antd::TextKind::Strong,
                    i18n::text(self.common.app_language, "Notifications"),
                );
                egui_antd::typography(
                    ui,
                    egui_antd::TextKind::Secondary,
                    i18n::text_with_arg(
                        self.common.app_language,
                        "{count} lines",
                        "{count}",
                        self.common.notifications.lines.len().to_string(),
                    ),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui_antd::Button::new(i18n::text(self.common.app_language, "Clear"))
                                .color(egui_antd::ButtonColor::Primary)
                                .variant(egui_antd::ButtonVariant::Text)
                                .size(egui_antd::Size::Small),
                        )
                        .clicked()
                    {
                        self.common.notifications.clear();
                    }
                });
            });
            ui.add_space(2.0);
            egui_antd::divider(ui, None);
            ui.add_space(2.0);

            let scroll_to_bottom = self.common.notifications.scroll_to_bottom;
            egui_antd::AntScrollArea::vertical()
                .id_salt("notification-lines")
                .max_height(ui.available_height().max(1.0))
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if self.common.notifications.lines.is_empty() {
                        egui_antd::typography(
                            ui,
                            egui_antd::TextKind::Secondary,
                            i18n::text(self.common.app_language, "No notifications"),
                        );
                    } else {
                        for line in &self.common.notifications.lines {
                            egui_antd::paint_text(
                                ui,
                                line,
                                notification_font_id(&effective_font_surface_settings(
                                    &self.font_settings,
                                    &self.font_settings.terminal,
                                )),
                                theme::notification_text(),
                            );
                        }
                    }
                    if scroll_to_bottom {
                        ui.scroll_to_cursor(Some(Align::BOTTOM));
                    }
                });
            self.common.notifications.scroll_to_bottom = false;
        });
    }

    /// Renders and persists the workspace-scoped Markdown memo editor.
    pub(super) fn workspace_memo_panel(&mut self, ui: &mut Ui) {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                egui_antd::typography(
                    ui,
                    egui_antd::TextKind::Strong,
                    i18n::text(self.common.app_language, "Memo"),
                );
            });
            ui.add_space(2.0);
            egui_antd::divider(ui, None);
            ui.add_space(2.0);

            let editor_font = effective_editor_font_id(&self.font_settings);
            let workspace_index = self.active_workspace();
            let Some(workspace) = self.current_workspace_mut() else {
                empty_document_panel(
                    ui,
                    i18n::text(self.common.app_language, "No active workspace."),
                    self.common.app_language,
                );
                return;
            };
            let editor_width = ui.available_width().max(80.0);
            let editor_height = ui.available_height().max(120.0);
            let editor_id = (
                "workspace-memo-editor",
                workspace_index,
                workspace.path.clone(),
            );
            let mut memo_changed = false;
            let mut memo_ime_repaint = false;

            egui_antd::AntScrollArea::vertical()
                .id_salt(("workspace-memo-scroll", workspace_index))
                .max_width(editor_width)
                .max_height(editor_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(editor_width);
                    ui.set_max_width(editor_width);
                    // 触发条件：中文 IME commit 让 TextEdit 状态变化但文本没变。
                    // 不能只看 response.changed：它不等价于已插入文本。
                    // 防止 memo 中文提交被 fallback 误判为已处理。
                    let text_before_ime =
                        Self::markdown_editor_has_ime_commit(ui).then(|| workspace.memo.clone());
                    let gutter_width = editor_line_number_gutter_width(&workspace.memo);
                    let text_width = (editor_width - gutter_width - 8.0).max(80.0);
                    let mut editor_output = ui
                        .horizontal_top(|ui| {
                            let gutter_rect = reserve_editor_line_number_gutter(ui, gutter_width);
                            let editor_output = egui::TextEdit::multiline(&mut workspace.memo)
                                .id_salt(editor_id)
                                .font(editor_font.clone())
                                .text_color(theme::markdown_text())
                                .desired_width(text_width)
                                .desired_rows(24)
                                .lock_focus(true)
                                .show(ui);
                            stabilize_text_edit_ime_output(ui, &editor_output, &editor_font);
                            paint_editor_line_number_gutter(
                                ui,
                                gutter_rect,
                                &editor_output,
                                editor_font,
                            );
                            editor_output
                        })
                        .inner;
                    let text_changed = editor_output.response.changed();
                    let text_unchanged_after_edit = text_before_ime
                        .as_deref()
                        .is_some_and(|before| before == workspace.memo);
                    let memo_ime_dirty = Self::apply_markdown_editor_ime_commit_fallback(
                        ui,
                        &mut editor_output.state,
                        &editor_output.response,
                        text_unchanged_after_edit,
                        &mut workspace.memo,
                    );
                    memo_changed = text_changed || memo_ime_dirty;
                    if memo_ime_dirty {
                        memo_ime_repaint = true;
                    }
                });

            if memo_changed {
                self.common.workspace.slots[workspace_index].memo_save_pending = true;
            }
            if memo_ime_repaint {
                self.pending_input_repaint = true;
            }
        });
    }

    pub(super) fn empty_workspace_surface(&mut self, ui: &mut Ui) {
        let rect = ui.available_rect_before_wrap();
        let (_, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme::bg());

        let panel_width = rect.width().clamp(320.0, 620.0);
        let panel_height = 232.0_f32.min(rect.height().max(1.0));
        let panel_top = rect.top() + ((rect.height() - panel_height) * 0.38).max(24.0);
        let panel_rect = Rect::from_center_size(
            egui::pos2(rect.center().x, panel_top + panel_height * 0.5),
            Vec2::new(panel_width, panel_height),
        );
        let radius = CornerRadius::same(theme::RADIUS_LG);
        ui.painter()
            .rect_filled(panel_rect, radius, theme::surface_elevated());
        ui.painter().rect_stroke(
            panel_rect,
            radius,
            Stroke::new(1.0, theme::border()),
            egui::StrokeKind::Inside,
        );
        let accent_rect = Rect::from_min_size(panel_rect.min, Vec2::new(panel_rect.width(), 3.0));
        ui.painter()
            .rect_filled(accent_rect, CornerRadius::same(2), theme::primary());

        let icon_rect =
            Rect::from_min_size(panel_rect.min + egui::vec2(28.0, 30.0), Vec2::splat(42.0));
        ui.painter().rect_filled(
            icon_rect,
            CornerRadius::same(theme::RADIUS_MD),
            theme::primary_soft(),
        );
        ui.painter().rect_stroke(
            icon_rect,
            CornerRadius::same(theme::RADIUS_MD),
            Stroke::new(1.0, theme::primary_border()),
            egui::StrokeKind::Inside,
        );
        shell_icon("plus").paint(
            ui,
            Rect::from_center_size(icon_rect.center(), Vec2::splat(18.0)),
            egui_antd::IconColors {
                primary: theme::primary(),
                secondary: theme::surface(),
            },
        );

        let content_rect = Rect::from_min_max(
            egui::pos2(icon_rect.right() + 18.0, panel_rect.top() + 28.0),
            egui::pos2(panel_rect.right() - 28.0, panel_rect.bottom() - 24.0),
        );
        let mut content_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(content_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        content_ui.set_clip_rect(content_rect);
        egui_antd::typography(
            &mut content_ui,
            egui_antd::TextKind::Title,
            i18n::text(self.common.app_language, "Open a workspace"),
        );
        content_ui.add_space(8.0);
        egui_antd::typography(
            &mut content_ui,
            egui_antd::TextKind::Secondary,
            i18n::text(
                self.common.app_language,
                "Add a project directory to start an agent session or browse Markdown.",
            ),
        );
        content_ui.add_space(20.0);
        content_ui.horizontal(|ui| {
            if primary_action(ui, i18n::text(self.common.app_language, "Add workspace")).clicked() {
                self.add_workspace_from_dialog(ui.ctx());
            }
            if secondary_action(ui, i18n::text(self.common.app_language, "Help")).clicked() {
                self.set_active_app_dialog(Some(AppDialog::Help));
            }
        });
    }
}

/// 绘制 footer 上的工作剩余进度条。
fn pomodoro_work_remaining_footer_bar(ui: &mut Ui, remaining_fraction: f32, warning: bool) {
    egui_antd::progress_with(
        ui,
        remaining_fraction,
        egui_antd::ProgressOptions {
            width: 132.0,
            stroke_width: 8.0,
            show_info: false,
            stroke_color: Some(if warning {
                theme::warning()
            } else {
                theme::success()
            }),
            ..Default::default()
        },
    );
}

/// 绘制 workflow 单个片段 editor。
fn workflow_fragment_editor(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug + Clone,
    text: &mut String,
    editor_font: egui::FontId,
    interactive: bool,
    height: f32,
) -> bool {
    let width = ui.available_width().max(120.0);
    let height = height.min(ui.available_height().max(1.0)).max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let radius = CornerRadius::same(6);
    ui.painter().rect_filled(rect, radius, theme::surface());
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, theme::border()),
        egui::StrokeKind::Inside,
    );
    let inner_rect = rect.shrink(8.0);
    if inner_rect.width() <= 1.0 || inner_rect.height() <= 1.0 {
        return false;
    }
    let mut editor_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("workflow-fragment-inner", id_salt.clone()))
            .max_rect(inner_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    editor_ui.set_clip_rect(inner_rect);
    let text_before_ime =
        GsdvGuiApp::markdown_editor_has_ime_commit(&editor_ui).then(|| text.clone());
    let inner_width = inner_rect.width();
    let inner_height = inner_rect.height();
    let row_height = ui
        .fonts_mut(|fonts| fonts.row_height(&editor_font))
        .max(1.0);
    let desired_rows = (inner_height / row_height).floor().max(1.0) as usize;
    let mut ime_dirty = false;
    ScrollArea::both()
        .id_salt(("workflow-fragment-scroll", id_salt.clone()))
        .max_width(inner_width)
        .max_height(inner_height)
        .auto_shrink([false, false])
        .show(&mut editor_ui, |ui| {
            ui.set_min_width(inner_width);
            ui.set_max_width(inner_width);
            let mut output = egui::TextEdit::multiline(text)
                .id_salt(id_salt)
                .font(editor_font.clone())
                .text_color(theme::markdown_text())
                .desired_width(inner_width)
                .desired_rows(desired_rows)
                .lock_focus(true)
                .interactive(interactive)
                // 0.31 的 frame(false)：不画背景/边框，内边距仍是默认的 4x2。
                .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 2)))
                .show(ui);
            stabilize_text_edit_ime_output(ui, &output, &editor_font);
            let text_unchanged_after_edit = text_before_ime
                .as_deref()
                .is_some_and(|before| before == text.as_str());
            ime_dirty = GsdvGuiApp::apply_markdown_editor_ime_commit_fallback(
                ui,
                &mut output.state,
                &output.response,
                text_unchanged_after_edit,
                text,
            );
        });
    ime_dirty
}

/// 绘制 workflow 单个片段的 Markdown preview。
fn workflow_fragment_preview(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug + Clone,
    blocks: &[markdown_preview::MarkdownBlock],
    theme_mode: theme::ThemeMode,
    height: f32,
) {
    let width = ui.available_width().max(120.0);
    let height = height.min(ui.available_height().max(1.0)).max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let radius = CornerRadius::same(6);
    ui.painter().rect_filled(rect, radius, theme::surface());
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, theme::border()),
        egui::StrokeKind::Inside,
    );
    let inner_rect = rect.shrink(12.0);
    if inner_rect.width() <= 1.0 || inner_rect.height() <= 1.0 {
        return;
    }
    let mut preview_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("workflow-fragment-preview-inner", id_salt.clone()))
            .max_rect(inner_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    preview_ui.set_clip_rect(inner_rect);
    preview_ui.scope(|ui| {
        ui.set_style(theme::markdown_style(theme_mode));
        ScrollArea::both()
            .id_salt(("workflow-fragment-preview-scroll", id_salt))
            .max_width(inner_rect.width())
            .max_height(inner_rect.height())
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(inner_rect.width());
                ui.set_max_width(inner_rect.width());
                if blocks.is_empty() {
                    ui.label(muted(""));
                } else {
                    markdown_preview::render_blocks_with_heading_offsets(
                        ui,
                        blocks,
                        inner_rect.width(),
                        theme_mode,
                    );
                }
            });
    });
}

/// 绘制 workflow editor 的轻量空态，不复用 Markdown 主视图卡片。
fn workflow_empty_editor_message(ui: &mut Ui, message: &str) {
    ui.centered_and_justified(|ui| {
        egui_antd::typography(ui, egui_antd::TextKind::Secondary, message);
    });
}

/// 绘制 task 工作台左侧 step tree。
fn workflow_task_step_tree_panel(
    app: &GsdvGuiApp,
    ui: &mut Ui,
    tree: &WorkflowTree,
    task: &WorkflowTaskNode,
    selected: Option<&WorkflowSelectionTarget>,
    selected_step_paths: &BTreeSet<Vec<usize>>,
    target: &mut Option<WorkflowSelectionTarget>,
    step_select: &mut Option<WorkflowStepSelect>,
    context_dialog: &mut Option<AppDialog>,
    merge_step_paths: &mut Option<Vec<Vec<usize>>>,
    copy_path: &mut Option<String>,
    repo_path: &Path,
    project_label: &str,
    language: AppLanguage,
    agent_action: &mut Option<WorkflowAgentUiAction>,
) {
    let mut path_parts = workflow_repo_copy_parts(repo_path);
    path_parts.push(project_label.to_string());
    path_parts.push(task.label.clone());
    egui_antd::AntScrollArea::vertical()
        .id_salt(("workflow-task-step-tree", task.path.clone()))
        .max_height(ui.available_height().max(1.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if task.steps.is_empty() {
                egui_antd::typography(
                    ui,
                    egui_antd::TextKind::Secondary,
                    i18n::text(language, "No steps"),
                );
                return;
            }
            for step in workflow_steps_for_display(&task.steps) {
                app.render_workflow_step_node(
                    ui,
                    tree,
                    task,
                    step,
                    0,
                    selected,
                    selected_step_paths,
                    target,
                    step_select,
                    context_dialog,
                    merge_step_paths,
                    copy_path,
                    &path_parts,
                    language,
                    agent_action,
                );
            }
        });
}

/// task 工作台中的 step 选择动作。
pub(super) enum WorkflowStepSelect {
    /// 普通点击，只保留当前 step。
    Single {
        /// 被点击的 step 路径。
        step_path: Vec<usize>,
    },
    /// Shift 点击，从锚点到当前 step 做范围选择。
    Range {
        /// 被点击的 step 路径。
        step_path: Vec<usize>,
    },
    /// Ctrl 点击，切换当前 step 是否被选中。
    Toggle {
        /// 被点击的 step 路径。
        step_path: Vec<usize>,
    },
}

/// 返回两个 step 路径之间的闭区间路径集合。
fn workflow_step_path_range(
    task: &WorkflowTaskNode,
    anchor: &[usize],
    clicked: &[usize],
) -> BTreeSet<Vec<usize>> {
    let displayed_steps = workflow_steps_for_display(&task.steps);
    let anchor_index = displayed_steps.iter().position(|step| step.path == anchor);
    let clicked_index = displayed_steps.iter().position(|step| step.path == clicked);
    let (Some(anchor_index), Some(clicked_index)) = (anchor_index, clicked_index) else {
        return BTreeSet::from([clicked.to_vec()]);
    };
    let (start, end) = if anchor_index <= clicked_index {
        (anchor_index, clicked_index)
    } else {
        (clicked_index, anchor_index)
    };
    displayed_steps[start..=end]
        .iter()
        .map(|step| step.path.clone())
        .collect()
}

/// 返回合并弹窗默认标题。
fn workflow_merge_default_title(task: &WorkflowTaskNode, step_paths: &[Vec<usize>]) -> String {
    step_paths
        .first()
        .and_then(|path| task.steps.iter().find(|step| step.path == *path))
        .map(|step| step.title.clone())
        .unwrap_or_else(|| "merged-step".to_string())
}

/// Render a workflow node with an independent expansion target. Example: clicking the caret only collapses the project.
fn workflow_tree_row(
    ui: &mut Ui,
    depth: usize,
    expanded: Option<bool>,
    marker_id: Option<egui::Id>,
    done: bool,
    label: &str,
    selected: bool,
    badge: Option<&str>,
) -> (egui::Response, bool) {
    let response = egui_antd::tree_item(
        ui,
        label,
        egui_antd::TreeItemOptions {
            depth,
            selected,
            expanded,
            trailing: badge,
            color: done.then(theme::success),
            ..Default::default()
        },
    );
    let marker_clicked = marker_id.is_some_and(|id| {
        let height = response.rect.height();
        let left = response.rect.left_top() + Vec2::new(4.0 + depth as f32 * height, 0.0);
        let marker = Rect::from_min_size(left, Vec2::splat(height));
        ui.interact(marker, id, Sense::click()).clicked()
    });
    (response, marker_clicked)
}

/// 返回 task 重命名弹窗里显示和编辑的 key。
fn workflow_task_dialog_key(task: &WorkflowTaskNode) -> String {
    task.label.clone()
}

/// 返回 project 目录相对 workspace 的路径。
///
/// 适用场景：子 repo project mutation 精确定位目标目录。
/// 例：`services/api/gsdv-spec + main -> services/api/gsdv-spec/ps/main`。
fn workflow_project_path(tree: &WorkflowTree, project: &WorkflowProjectNode) -> PathBuf {
    tree.spec_path.join("ps").join(&project.key)
}

/// 判断 task 是否是当前 workflow 选择。
fn workflow_task_is_selected(
    task: &WorkflowTaskNode,
    selected: Option<&WorkflowSelectionTarget>,
) -> bool {
    match selected {
        Some(WorkflowSelectionTarget::Task { task_path })
        | Some(WorkflowSelectionTarget::Step { task_path, .. }) => task_path == &task.path,
        Some(WorkflowSelectionTarget::WorkspaceRoot { .. })
        | Some(WorkflowSelectionTarget::Project { .. })
        | None => false,
    }
}

/// 判断 task 下所有可勾选 step 是否都已完成。
fn workflow_task_done(task: &WorkflowTaskNode) -> bool {
    let (has_checkable, all_checked) = workflow_steps_done_state(&task.steps);
    has_checkable && all_checked
}

/// 汇总 step 子树中的 checkbox 完成状态。
fn workflow_steps_done_state(steps: &[WorkflowStepNode]) -> (bool, bool) {
    let mut has_checkable = false;
    let mut all_checked = true;
    for step in steps {
        if step.checkable {
            has_checkable = true;
            all_checked &= step.checked;
        }
        let (child_has_checkable, child_all_checked) = workflow_steps_done_state(&step.children);
        has_checkable |= child_has_checkable;
        all_checked &= child_all_checked;
    }
    (has_checkable, all_checked)
}

pub(super) use gsdv_core::workspace::workflow_paths::*;
