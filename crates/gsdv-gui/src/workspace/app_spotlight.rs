//! Cross-workspace Agent spotlight mode.
//!
//! Membership and priority are persisted by stable Agent id. The visible list
//! remains global and reorders when activity, priority, or stop order changes.

use super::*;

impl GsdvGuiApp {
    /// Checks whether one Agent belongs to spotlight mode.
    ///
    /// Example: persisted id present -> true.
    pub(super) fn agent_slot_in_spotlight(
        &self,
        workspace_index: usize,
        slot: &AgentSlotId,
    ) -> bool {
        self.spotlight_agent_level(workspace_index, slot).is_some()
    }

    /// Draws the fixed dark spotlight sidebar and returns whether exit was requested.
    ///
    /// Example: click top back button -> true.
    pub(super) fn spotlight_sidebar(&mut self, ui: &mut Ui) -> bool {
        let mut exit_requested = false;
        let collapsed = self.spotlight_sidebar_collapsed;
        ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
        if collapsed {
            ui.vertical_centered(|ui| {
                if spotlight_sidebar_toggle_button(ui, false, self.common.app_language).clicked() {
                    self.spotlight_sidebar_collapsed = false;
                }
                if spotlight_back_button(ui, self.common.app_language).clicked() {
                    exit_requested = true;
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                if spotlight_back_button(ui, self.common.app_language).clicked() {
                    exit_requested = true;
                }
                if spotlight_sidebar_toggle_button(ui, true, self.common.app_language).clicked() {
                    self.spotlight_sidebar_collapsed = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(2.0);
                    if spotlight_rank_checkbox(
                        ui,
                        self.common.spotlight_rank_mode,
                        self.common.app_language,
                    )
                    .clicked()
                    {
                        self.queue_app_event(AppEvent::Workspace(
                            WorkspaceEvent::SetSpotlightRank(!self.common.spotlight_rank_mode),
                        ));
                    }
                });
            });
        }
        ui.add_space(2.0);
        egui_antd::divider(ui, None);

        let entries = self.spotlight_agents();
        let active_slot = self.active_agent_slot();
        egui_antd::AntScrollArea::vertical().show(ui, |ui| {
            for entry in entries {
                let selected =
                    entry.workspace_index == self.active_workspace() && entry.slot == active_slot;
                let response = if collapsed {
                    spotlight_compact_agent_row(ui, &entry, selected, &self.repaint_controller)
                } else {
                    spotlight_agent_row(ui, &entry, selected, &self.repaint_controller)
                };
                let mut action = None;
                let menu = self.spotlight_agent_menu_values(&entry);
                egui_antd::context_menu(ui, &response, |ui| {
                    if let Some((
                        kind,
                        model,
                        provider,
                        effort,
                        fast_mode,
                        work_dir,
                        helix_dir,
                        name,
                        session,
                    )) = menu.as_ref()
                    {
                        agent_slot_context_menu(
                            ui,
                            entry.slot.clone(),
                            entry.manually_stopped,
                            *kind,
                            model.as_deref(),
                            provider.as_deref(),
                            effort.as_deref(),
                            *fast_mode,
                            work_dir.as_deref(),
                            helix_dir.as_deref(),
                            name.as_deref(),
                            session.as_deref(),
                            Some(entry.spotlight_level),
                            true,
                            false,
                            &mut action,
                            self.common.app_language,
                        );
                    }
                });
                if response.clicked() || response.secondary_clicked() || action.is_some() {
                    self.queue_app_event(AppEvent::Workspace(
                        WorkspaceEvent::SelectSpotlightAgent {
                            workspace: self.common.workspace.workspaces[entry.workspace_index]
                                .path
                                .clone(),
                            slot: entry.slot,
                            action,
                        },
                    ));
                }
            }
        });
        exit_requested
    }

    /// Draws only the selected Agent surface on the spotlight right side.
    ///
    /// Example: selected stopped Agent -> existing start panel fills the right side.
    pub(super) fn spotlight_agent_surface(&mut self, ui: &mut Ui) {
        let entries = self.spotlight_agents();
        let active_slot = self.active_agent_slot();
        let selected = entries.into_iter().find(|entry| {
            entry.workspace_index == self.active_workspace() && entry.slot == active_slot
        });
        let Some(entry) = selected else {
            ui.centered_and_justified(|ui| {
                egui_antd::typography(
                    ui,
                    egui_antd::TextKind::Secondary,
                    i18n::text(self.common.app_language, "No spotlight agents"),
                );
            });
            return;
        };
        self.agent_terminal_host_surface(ui, entry.slot, None, false);
    }

    /// Copies the small Agent configuration subset needed by a context menu.
    ///
    /// Example: subagent slot -> its own model, paths, name, and session.
    #[allow(clippy::type_complexity)]
    fn spotlight_agent_menu_values(
        &self,
        entry: &SpotlightAgentEntry,
    ) -> Option<(
        AgentKind,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<bool>,
        Option<PathBuf>,
        Option<PathBuf>,
        Option<String>,
        Option<String>,
    )> {
        let workspace = self
            .common
            .workspace
            .workspaces
            .get(entry.workspace_index)?;
        match &entry.slot {
            AgentSlotId::Main => Some((
                workspace.agent_kind,
                workspace.agent_model.clone(),
                workspace.agent_model_provider.clone(),
                workspace.agent_effort.clone(),
                workspace.agent_fast_mode,
                workspace.agent_work_dir.clone(),
                workspace.helix_work_dir.clone(),
                None,
                workspace.session_id.clone(),
            )),
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .find(|subagent| &subagent.id == id)
                .map(|subagent| {
                    (
                        subagent.agent_kind,
                        subagent.agent_model.clone(),
                        subagent.agent_model_provider.clone(),
                        subagent.agent_effort.clone(),
                        subagent.agent_fast_mode,
                        subagent.agent_work_dir.clone(),
                        subagent.helix_work_dir.clone(),
                        Some(subagent.name.clone()),
                        subagent.session_id.clone(),
                    )
                }),
        }
    }
}

/// Draws the spotlight sidebar collapse/expand chevron.
///
/// Example: expanded sidebar -> left chevron that collapses it.
fn spotlight_sidebar_toggle_button(
    ui: &mut Ui,
    expanded: bool,
    language: AppLanguage,
) -> egui::Response {
    let (label, icon) = if expanded {
        ("Collapse spotlight sidebar", "menu-fold")
    } else {
        ("Expand spotlight sidebar", "menu-unfold")
    };
    rail_header_icon_button(ui, i18n::text(language, label), icon)
}

/// Exit the global agent list. Example: left arrow -> active workspace.
fn spotlight_back_button(ui: &mut Ui, language: AppLanguage) -> egui::Response {
    rail_header_icon_button(
        ui,
        i18n::text(language, "Exit spotlight mode"),
        "arrow-left",
    )
}

/// Toggle rank mode with the controlled checkbox. Example: unchecked -> enable rank ordering.
fn spotlight_rank_checkbox(
    ui: &mut Ui,
    mut checked: bool,
    language: AppLanguage,
) -> egui::Response {
    let response = egui_antd::checkbox(ui, "", &mut checked);
    egui_antd::tooltip(response, i18n::text(language, "Spotlight rank mode"))
}

/// Returns the final workspace path segment for compact spotlight rows.
///
/// Example: `tmp/project` -> `project`.
fn spotlight_workspace_leaf(name: &str) -> &str {
    name.rsplit(['/', '\\'])
        .find(|segment| !segment.is_empty())
        .unwrap_or(name)
}

/// Draws one compact dark Agent selector row.
///
/// Example: selected Idle Agent -> blue edge, yellow star, green dot.
fn spotlight_agent_row(
    ui: &mut Ui,
    entry: &SpotlightAgentEntry,
    selected: bool,
    repaint_controller: &repaint_gate::RepaintController,
) -> egui::Response {
    let label = format!(
        "{} · {}",
        entry.title,
        spotlight_workspace_leaf(&entry.workspace_name)
    );
    let response = egui_antd::tree_item(
        ui,
        &truncate_middle(&label, 24),
        egui_antd::TreeItemOptions {
            selected,
            icon: Some(shell_icon("star")),

            ..Default::default()
        },
    );
    spotlight_row_status(ui, response, entry, repaint_controller)
}

/// Show one agent in the collapsed rail. Example: active agent -> highlighted star.
fn spotlight_compact_agent_row(
    ui: &mut Ui,
    entry: &SpotlightAgentEntry,
    selected: bool,
    repaint_controller: &repaint_gate::RepaintController,
) -> egui::Response {
    let button = egui_antd::Button::icon_only(&*entry.title, shell_icon("star"))
        .size(egui_antd::Size::Small)
        .color(if selected {
            egui_antd::ButtonColor::Primary
        } else {
            egui_antd::ButtonColor::Default
        })
        .variant(if selected {
            egui_antd::ButtonVariant::Filled
        } else {
            egui_antd::ButtonVariant::Text
        });
    let response = ui.add(button);
    spotlight_row_status(ui, response, entry, repaint_controller)
}

/// Attach status and identity to an Agent row. Example: Busy -> animated indicator over the row.
fn spotlight_row_status(
    ui: &Ui,
    response: egui::Response,
    entry: &SpotlightAgentEntry,
    repaint_controller: &repaint_gate::RepaintController,
) -> egui::Response {
    let (color, _) = activity_style(entry.activity);
    let center = response.rect.right_bottom() - Vec2::splat(4.0);
    paint_activity_dot(
        ui,
        &response,
        center,
        color,
        entry.activity,
        true,
        repaint_controller,
    );
    egui_antd::tooltip(
        response,
        &format!("{} · {}", entry.title, entry.workspace_name),
    )
}

pub(super) use shared::spotlight::*;
