use super::*;
pub const SPOTLIGHT_SIDEBAR_WIDTH: f32 = 176.0;

pub const SPOTLIGHT_COLLAPSED_SIDEBAR_WIDTH: f32 = 36.0;

/// Returns the stable activity group used by spotlight ordering.
///
/// Example: manually stopped -> 0; unknown -> 1; busy -> 2.
pub fn spotlight_agent_sort_rank(entry: &SpotlightAgentEntry) -> (u8, u8, u64) {
    let activity_rank = if entry.manually_stopped
        || matches!(
            entry.activity,
            WorkspaceActivity::Idle | WorkspaceActivity::Error
        ) {
        0
    } else if entry.activity == WorkspaceActivity::Unknown {
        1
    } else {
        2
    };
    (
        activity_rank,
        entry.spotlight_level,
        entry.stopped_order.unwrap_or(u64::MAX),
    )
}

/// Returns whether activity belongs to the stopped spotlight group.
///
/// Example: Error -> true; Busy -> false.
pub fn spotlight_activity_is_stopped(activity: WorkspaceActivity) -> bool {
    matches!(activity, WorkspaceActivity::Idle | WorkspaceActivity::Error)
}

/// Returns whether rank mode may automatically focus this entry.
///
/// Example: manually stopped Busy Agent -> true; active Busy Agent -> false.
pub fn spotlight_entry_is_stopped(entry: &SpotlightAgentEntry) -> bool {
    entry.manually_stopped || spotlight_activity_is_stopped(entry.activity)
}

/// Shared spotlight operations for a workspace event loop.
impl WorkspaceController {
    /// Returns the stable id for one workspace Agent slot.
    ///
    /// Example: workspace 0 main slot -> `gsdv-abc`.
    pub fn spotlight_agent_id(&self, workspace_index: usize, slot: &AgentSlotId) -> Option<String> {
        let workspace = self
            .workspace
            .slots
            .get(workspace_index)
            .map(|slot| &slot.data)?;
        match slot {
            AgentSlotId::Main => Some(workspace.agent_id.clone()),
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .find(|subagent| &subagent.id == id)
                .map(|subagent| subagent.agent_id.clone()),
        }
    }
    /// Returns one Agent's persisted spotlight priority level.
    ///
    /// Example: registered at level 1 -> `Some(1)`.
    pub fn spotlight_agent_level(&self, workspace_index: usize, slot: &AgentSlotId) -> Option<u8> {
        let agent_id = self.spotlight_agent_id(workspace_index, slot)?;
        self.spotlight_agents.get(&agent_id).copied()
    }
    /// Adds one Agent to spotlight or changes its persisted priority level.
    ///
    /// Example: ordinary Agent tab -> level 1 -> starred tab at priority 1.
    pub fn set_agent_spotlight_level(
        &mut self,
        workspace_index: usize,
        slot: AgentSlotId,
        level: u8,
    ) {
        let Some(agent_id) = self.spotlight_agent_id(workspace_index, &slot) else {
            return;
        };
        self.spotlight_agents.insert(agent_id, level.clamp(1, 3));
        self.sync_spotlight_slot_stop_order(workspace_index, &slot);
        self.workspace.mark_workspace_store_dirty();
        self.reconcile_spotlight_leader();
        self.request_app_repaint();
    }
    /// Removes one Agent from spotlight without closing its underlying tab.
    ///
    /// Example: registered Agent -> cancel registration -> ordinary Agent tab.
    pub fn remove_agent_spotlight(&mut self, workspace_index: usize, slot: AgentSlotId) {
        let Some(agent_id) = self.spotlight_agent_id(workspace_index, &slot) else {
            return;
        };
        if self.spotlight_agents.remove(&agent_id).is_none() {
            return;
        }
        self.workspace.mark_workspace_store_dirty();
        self.normalize_spotlight_selection();
        self.reconcile_spotlight_leader();
        self.request_app_repaint();
    }
    /// Applies the persisted rank-mode switch and reconciles the current leader.
    ///
    /// Example: disabled -> enabled -> select the first sorted spotlight Agent.
    pub fn set_spotlight_rank_mode(&mut self, enabled: bool) {
        if self.spotlight_rank_mode == enabled {
            return;
        }
        self.spotlight_rank_mode = enabled;
        self.spotlight_leader_agent_id = None;
        self.workspace.mark_workspace_store_dirty();
        self.reconcile_spotlight_leader();
        self.request_app_repaint();
    }
    /// Seeds runtime stop order for persisted stopped Agents during app startup.
    ///
    /// Example: two stored Idle Agents -> deterministic stop order 0 then 1.
    pub fn initialize_spotlight_stopped_order(&mut self) {
        let stopped_ids = self
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .flat_map(|workspace| {
                let main = std::iter::once((workspace.agent_id.clone(), workspace.activity));
                let subagents = workspace
                    .subagents
                    .iter()
                    .map(|subagent| (subagent.agent_id.clone(), subagent.activity));
                main.chain(subagents)
            })
            .filter(|(agent_id, activity)| {
                self.spotlight_agents.contains_key(agent_id)
                    && spotlight_activity_is_stopped(*activity)
            })
            .map(|(agent_id, _)| agent_id)
            .collect::<Vec<_>>();
        for agent_id in stopped_ids {
            self.record_spotlight_stopped_state(&agent_id, true);
        }
    }
    /// Updates runtime stop order from one Agent slot's current state.
    ///
    /// Example: manually stopped Unknown Agent -> assign the next stop sequence.
    pub fn sync_spotlight_slot_stop_order(&mut self, workspace_index: usize, slot: &AgentSlotId) {
        let Some(agent_id) = self.spotlight_agent_id(workspace_index, slot) else {
            return;
        };
        let stopped = self.agent_slot_manually_stopped(workspace_index, slot)
            || spotlight_activity_is_stopped(self.agent_slot_activity(workspace_index, slot));
        self.record_spotlight_stopped_state(&agent_id, stopped);
        self.reconcile_spotlight_leader();
    }
    /// Updates runtime stop order directly from a hook activity transition.
    ///
    /// Example: Busy -> Error -> assign stop sequence; Error -> Busy -> clear it.
    pub fn sync_spotlight_hook_activity(&mut self, agent_id: &str, activity: WorkspaceActivity) {
        let stopped = spotlight_activity_is_stopped(activity)
            || self.spotlight_agent_manually_stopped(agent_id);
        self.record_spotlight_stopped_state(agent_id, stopped);
        self.reconcile_spotlight_leader();
    }
    /// Finds whether one stable Agent id is currently manually stopped.
    ///
    /// Example: a late Busy hook after manual stop -> true keeps its stop order.
    pub fn spotlight_agent_manually_stopped(&self, agent_id: &str) -> bool {
        self.workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .enumerate()
            .find_map(|(workspace_index, workspace)| {
                if workspace.agent_id == agent_id {
                    return Some(
                        self.agent_slot_manually_stopped(workspace_index, &AgentSlotId::Main),
                    );
                }
                workspace
                    .subagents
                    .iter()
                    .find(|subagent| subagent.agent_id == agent_id)
                    .map(|subagent| {
                        self.agent_slot_manually_stopped(
                            workspace_index,
                            &AgentSlotId::Subagent(subagent.id.clone()),
                        )
                    })
            })
            .unwrap_or(false)
    }
    /// Records or clears one Agent's runtime stop sequence.
    ///
    /// Example: first stopped transition -> sequence 4; repeated Idle -> keep 4.
    pub fn record_spotlight_stopped_state(&mut self, agent_id: &str, stopped: bool) {
        if stopped {
            if self.spotlight_stopped_order.contains_key(agent_id) {
                return;
            }
            let order = self.spotlight_next_stopped_order;
            self.spotlight_next_stopped_order = self.spotlight_next_stopped_order.saturating_add(1);
            self.spotlight_stopped_order
                .insert(agent_id.to_string(), order);
        } else {
            self.spotlight_stopped_order.remove(agent_id);
        }
    }
    /// Enters the global Agent browser and temporarily forces its dark theme.
    ///
    /// Example: workspace rail spotlight button -> dark global Agent list.
    pub fn enter_spotlight_mode(&mut self) {
        if self.router.current().spotlight {
            return;
        }
        self.set_spotlight_route(true);
        self.clear_layer_kind(LayerKind::Terminal);
        self.clear_layer_kind(LayerKind::Helix);
        self.close_notifications_without_restore();
        self.close_extra_tools();
        self.sync_spotlight_theme();
        self.spotlight_leader_agent_id = None;
        if self.spotlight_rank_mode {
            self.reconcile_spotlight_leader();
        } else {
            self.normalize_spotlight_selection();
        }
        self.request_app_repaint();
    }
    /// Exits spotlight mode and keeps the selected Agent as the active workspace target.
    ///
    /// Example: selected reader Agent -> exit -> reader workspace Agent tab.
    pub fn exit_spotlight_mode(&mut self) {
        if !self.router.current().spotlight {
            return;
        }
        self.set_spotlight_route(false);
        self.sync_spotlight_theme();
        self.request_app_repaint();
    }
    /// Apply the theme of the selected layout, including on history traversal. Example: Back -> light workspace.
    pub fn sync_spotlight_theme(&mut self) {
        let mode = if self.router.current().spotlight {
            let current = self.workspace.theme_mode;
            self.spotlight_return_theme.get_or_insert(current);
            ThemeMode::Dark
        } else if let Some(mode) = self.spotlight_return_theme.take() {
            mode
        } else {
            return;
        };
        self.workspace.theme_mode = mode;
        self.push_effect(Effect::Theme(mode));
    }
    /// Collects spotlight Agents and orders stopped/error entries before active entries.
    ///
    /// Example: `[Busy A, Idle B]` -> `[Idle B, Busy A]`.
    pub fn spotlight_agents(&self) -> Vec<SpotlightAgentEntry> {
        let mut entries = Vec::new();
        for (workspace_index, workspace) in self
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .enumerate()
        {
            if let Some(level) = self.spotlight_agents.get(&workspace.agent_id).copied() {
                let slot = AgentSlotId::Main;
                entries.push(SpotlightAgentEntry {
                    workspace_index,
                    slot: slot.clone(),
                    agent_id: workspace.agent_id.clone(),
                    spotlight_level: level,
                    title: "main".to_string(),
                    workspace_name: workspace.name.clone(),
                    activity: workspace.activity,
                    manually_stopped: self.agent_slot_manually_stopped(workspace_index, &slot),
                    stopped_order: self
                        .spotlight_stopped_order
                        .get(&workspace.agent_id)
                        .copied(),
                });
            }
            for subagent in &workspace.subagents {
                if subagent.workflow_target.is_some() {
                    continue;
                }
                let Some(level) = self.spotlight_agents.get(&subagent.agent_id).copied() else {
                    continue;
                };
                let slot = AgentSlotId::Subagent(subagent.id.clone());
                entries.push(SpotlightAgentEntry {
                    workspace_index,
                    slot: slot.clone(),
                    agent_id: subagent.agent_id.clone(),
                    spotlight_level: level,
                    title: subagent.name.clone(),
                    workspace_name: workspace.name.clone(),
                    activity: subagent.activity,
                    manually_stopped: self.agent_slot_manually_stopped(workspace_index, &slot),
                    stopped_order: self
                        .spotlight_stopped_order
                        .get(&subagent.agent_id)
                        .copied(),
                });
            }
        }
        entries.sort_by_key(spotlight_agent_sort_rank);
        entries
    }
    /// Selects a new first Agent only when rank mode observes a leader change. The single owner
    /// of "follow the leader" for GUI and TUI; following never adds a history entry.
    ///
    /// Example: level-1 Agent stops before current level-2 leader -> switch once (`Nav::Replace`).
    pub fn reconcile_spotlight_leader(&mut self) {
        if !self.spotlight_rank_mode {
            self.spotlight_leader_agent_id = None;
            return;
        }
        let entries = self.spotlight_agents();
        let leader = entries.into_iter().find(spotlight_entry_is_stopped);
        let next_id = leader.as_ref().map(|entry| entry.agent_id.clone());
        if leader.is_none() {
            self.spotlight_leader_agent_id = None;
            if self.router.current().spotlight {
                self.normalize_spotlight_selection();
            }
            return;
        }
        if self.spotlight_leader_agent_id == next_id {
            return;
        }
        self.spotlight_leader_agent_id = next_id;
        if self.router.current().spotlight
            && let Some(entry) = leader
        {
            // 跟随首位不写路由历史：Back 回到用户自己选过的 Agent。
            self.prepare_spotlight_workspace(entry.workspace_index, entry.slot, Nav::Replace);
        }
    }
    /// Selects the first spotlight Agent when the current target is no longer a member.
    ///
    /// Example: remove selected member -> select the next sorted member.
    pub fn normalize_spotlight_selection(&mut self) {
        let entries = self.spotlight_agents();
        let current_slot = self.active_agent_slot();
        if entries.iter().any(|entry| {
            entry.workspace_index == self.active_workspace() && entry.slot == current_slot
        }) {
            self.prepare_spotlight_workspace(self.active_workspace(), current_slot, Nav::Push);
            return;
        }
        if let Some(entry) = entries.first() {
            self.prepare_spotlight_workspace(entry.workspace_index, entry.slot.clone(), Nav::Push);
        }
    }
    /// Routes Agent input and terminal rendering to one spotlight entry; `nav` says whether the
    /// workspace switch is a history entry.
    ///
    /// Example: click Agent from workspace 2 (`Nav::Push`) -> workspace 2 main terminal owns input;
    /// rank mode follows a new leader with `Nav::Replace` (Back skips it).
    pub fn prepare_spotlight_workspace(
        &mut self,
        workspace_index: usize,
        slot: AgentSlotId,
        nav: Nav,
    ) {
        self.activate_workspace_route(workspace_index, nav);
        self.replace_workspace_page(workspace_index, CenterMode::Agent);
        if let Some(workspace) = self
            .workspace
            .slots
            .get_mut(workspace_index)
            .map(|slot| &mut slot.data)
        {
            let column_slot = slot.to_column_slot();
            let location = workspace
                .agent_rows
                .iter()
                .enumerate()
                .find_map(|(row_index, row)| {
                    row.columns
                        .iter()
                        .position(|column| column.tabs.contains(&column_slot))
                        .map(|column_index| (row_index, column_index))
                });
            if let Some((row_index, column_index)) = location {
                // 专注模式绕过了普通网格点击，必须同步列内 tab 和焦点。
                // 否则 active_agent_slot 会继续优先返回旧 agent_focus。
                workspace.agent_rows[row_index].columns[column_index].active_slot = column_slot;
                workspace.agent_focus = Some(data::AgentFocusViewData {
                    row_index,
                    column_index,
                });
            }
        }
        self.set_active_agent_slot(workspace_index, slot);
    }
}

#[cfg(test)]
#[path = "spotlight_test.rs"]
mod spotlight_test;
