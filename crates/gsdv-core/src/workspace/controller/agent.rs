use super::*;
/// Normalizes a model override entered by the user.
pub fn normalized_agent_model_value(model: &str) -> Option<String> {
    let model = model.trim();
    (!model.is_empty()).then(|| model.to_string())
}

/// Normalizes a per-slot provider override. Example: `""` -> default provider.
pub fn normalized_agent_model_provider_value(kind: AgentKind, provider: &str) -> Option<String> {
    if !kind.supports_model_provider() {
        return None;
    }
    let provider = provider.trim();
    (!provider.is_empty()).then(|| provider.to_string())
}

/// Normalizes a working directory override entered by the user.
pub fn normalized_agent_work_dir_value(work_dir: &str) -> Option<PathBuf> {
    let work_dir = work_dir.trim();
    if work_dir.is_empty() {
        return None;
    }
    data::normalize_stored_agent_work_dir(Some(PathBuf::from(work_dir)))
}

/// Normalizes an effort override for one agent kind.
pub fn normalized_agent_effort_value(kind: AgentKind, effort: Option<&str>) -> Option<String> {
    effort
        .map(str::trim)
        .filter(|value| kind.supports_effort(value))
        .map(str::to_string)
}

/// Keeps fast mode scoped to Codex slots because Claude has no service tier.
pub fn normalized_agent_fast_mode_value(kind: AgentKind, fast_mode: Option<bool>) -> Option<bool> {
    kind.supports_fast_mode().then_some(fast_mode).flatten()
}

/// Normalized fields of a new Agent (ordinary subagent or Workflow Agent), one rule for GUI and TUI.
///
/// Example: form `name=" reviewer "`, `model=""` -> `name: "reviewer"`, `model: None`.
#[derive(Debug, Clone, PartialEq)]
pub struct NewAgentSpec {
    /// Tab label, trimmed.
    pub name: String,
    /// Agent CLI.
    pub kind: AgentKind,
    /// Model override; `None` keeps the CLI default.
    pub model: Option<String>,
    /// Provider override; only for kinds that support providers.
    pub model_provider: Option<String>,
    /// Reasoning effort; only a level the kind supports.
    pub effort: Option<String>,
    /// Codex fast mode; `None` for other kinds.
    pub fast_mode: Option<bool>,
    /// Agent working directory override.
    pub work_dir: Option<PathBuf>,
    /// Code lookup (Helix) directory override.
    pub helix_work_dir: Option<PathBuf>,
    /// Session to resume.
    pub session_id: Option<String>,
}

impl NewAgentSpec {
    /// Normalize the raw strings of an add-agent form.
    ///
    /// Example: `(" r ", Codex, "", " p ", " high ", Some(true), "", "", " s1 ")` ->
    /// `name "r"`, `model None`, `provider Some("p")`, `effort Some("high")`, `fast Some(true)`,
    /// `session Some("s1")`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_form(
        name: &str,
        kind: AgentKind,
        model: &str,
        model_provider: &str,
        effort: &str,
        fast_mode: Option<bool>,
        work_dir: &str,
        helix_work_dir: &str,
        session_id: &str,
    ) -> Self {
        let helix_work_dir = helix_work_dir.trim();
        let session_id = session_id.trim();
        Self {
            name: name.trim().to_string(),
            kind,
            model: normalized_agent_model_value(model),
            model_provider: normalized_agent_model_provider_value(kind, model_provider),
            effort: normalized_agent_effort_value(kind, Some(effort)),
            fast_mode: normalized_agent_fast_mode_value(kind, fast_mode),
            work_dir: normalized_agent_work_dir_value(work_dir),
            helix_work_dir: (!helix_work_dir.is_empty())
                .then(|| data::normalize_stored_helix_work_dir(Some(PathBuf::from(helix_work_dir))))
                .flatten(),
            session_id: (!session_id.is_empty()).then(|| session_id.to_string()),
        }
    }
}

/// Shared agent operations for a workspace event loop.
impl WorkspaceController {
    /// Returns the selected agent slot for the active workspace.
    pub fn active_agent_slot(&self) -> AgentSlotId {
        if let Some(slot) = self.focused_agent_slot(self.active_workspace()) {
            return slot;
        }
        let slot = self
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.agent_slot)
            .cloned()
            .unwrap_or(AgentSlotId::Main);
        if self.ordinary_agent_slot_exists(self.active_workspace(), &slot) {
            slot
        } else {
            AgentSlotId::Main
        }
    }
    /// Returns the focused Agent slot, or none when every Agent cell is folded.
    pub fn focused_agent_slot(&self, index: usize) -> Option<AgentSlotId> {
        let workspace = self.workspace.slots.get(index).map(|slot| &slot.data)?;
        let focus = workspace.agent_focus?;
        if workspace.agent_rows.get(focus.row_index)?.collapsed {
            return None;
        }
        let column = workspace
            .agent_rows
            .get(focus.row_index)?
            .columns
            .get(focus.column_index)?;
        if column.collapsed {
            return None;
        }
        let slot = AgentSlotId::from_column_slot(&column.active_slot);
        self.ordinary_agent_slot_exists(index, &slot)
            .then_some(slot)
    }
    /// 设置指定 workspace 的 Agent 槽位，适用于槽位右键菜单动作。
    pub fn set_active_agent_slot(&mut self, index: usize, slot: AgentSlotId) {
        if !self.ordinary_agent_slot_exists(index, &slot) {
            return;
        }
        if let Some(active) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.agent_slot)
        {
            *active = slot;
        }
    }
    /// Stop an Agent by hand: its process ends and it stays stopped until started again.
    ///
    /// Example: Stop on `main` of workspace 1 -> host dropped, `manually_stopped = true`.
    pub fn stop_agent_slot(&mut self, index: usize, slot: AgentSlotId) {
        if !self.agent_slot_exists(index, &slot) {
            return;
        }
        self.set_agent_slot_activity(index, &slot, WorkspaceActivity::Unknown);
        if let Some(hosts) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
        {
            let host_slot = hosts.agents.entry(slot.clone()).or_default();
            host_slot.manually_stopped = true;
            host_slot.error = None;
            if let Some(mut host) = host_slot.host.take() {
                host.stop_process();
            }
        }
        self.sync_spotlight_slot_stop_order(index, &slot);
        if let Some(states) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.busy_watchdogs)
        {
            states.remove(&slot);
        }
        self.request_app_repaint();
    }
    /// Checks whether an agent slot still exists in the workspace model.
    pub fn agent_slot_exists(&self, index: usize, slot: &AgentSlotId) -> bool {
        let Some(workspace) = self.workspace.slots.get(index).map(|slot| &slot.data) else {
            return false;
        };
        match slot {
            AgentSlotId::Main => true,
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .any(|subagent| &subagent.id == id),
        }
    }
    /// 判断槽位是否允许出现在一级 Agent 界面。
    ///
    /// 适用场景：恢复当前槽位或处理普通 Agent 菜单。例：Workflow Agent -> false。
    pub fn ordinary_agent_slot_exists(&self, index: usize, slot: &AgentSlotId) -> bool {
        let Some(workspace) = self.workspace.slots.get(index).map(|slot| &slot.data) else {
            return false;
        };
        match slot {
            AgentSlotId::Main => true,
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .any(|subagent| &subagent.id == id && subagent.workflow_target.is_none()),
        }
    }
    /// 返回 Agent 是否被用户手动停止，仅用于本次应用运行期间。
    ///
    /// 适用场景：tab 和内容区选择停止态 UI。示例：stopped slot -> true。
    pub fn agent_slot_manually_stopped(&self, index: usize, slot: &AgentSlotId) -> bool {
        self.workspace
            .slots
            .get(index)
            .map(|slot| &slot.terminals)
            .and_then(|hosts| hosts.agents.get(slot))
            .is_some_and(|host_slot| host_slot.manually_stopped)
    }
    /// 重新启动手动停止的 Agent，并沿用已有 session id。
    ///
    /// 适用场景：用户点击停止占位区按钮。示例：stopped -> starting。
    pub fn start_agent_slot(&mut self, index: usize, slot: AgentSlotId) {
        if !self.agent_slot_exists(index, &slot) {
            return;
        }
        if let Some(hosts) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
        {
            let host_slot = hosts.agents.entry(slot.clone()).or_default();
            host_slot.manually_stopped = false;
            host_slot.error = None;
        }
        self.sync_spotlight_slot_stop_order(index, &slot);
        self.ensure_agent_terminal_host(index, &slot);
        self.request_app_repaint();
    }
    /// Clears an agent slot session when a restart should not resume.
    pub fn clear_agent_slot_session(&mut self, index: usize, slot: &AgentSlotId, resume: bool) {
        if resume {
            return;
        }
        match slot {
            AgentSlotId::Main => {
                if let Some(workspace) = self
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.data)
                {
                    workspace.session_id = None;
                    workspace.activity = WorkspaceActivity::Unknown;
                }
            }
            AgentSlotId::Subagent(id) => {
                if let Some(subagent) = self
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.data)
                    .and_then(|workspace| {
                        workspace
                            .subagents
                            .iter_mut()
                            .find(|subagent| &subagent.id == id)
                    })
                {
                    subagent.session_id = None;
                    subagent.activity = WorkspaceActivity::Unknown;
                }
            }
        }
    }
    /// Returns the configured agent kind for one slot.
    pub fn agent_slot_kind(&self, index: usize, slot: &AgentSlotId) -> Option<AgentKind> {
        let workspace = self.workspace.slots.get(index).map(|slot| &slot.data)?;
        match slot {
            AgentSlotId::Main => Some(workspace.agent_kind),
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .find(|subagent| &subagent.id == id)
                .map(|subagent| subagent.agent_kind),
        }
    }
    /// Updates the configured agent kind and starts a fresh session for one slot.
    pub fn set_agent_slot_kind(&mut self, index: usize, slot: &AgentSlotId, next_kind: AgentKind) {
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        match slot {
            AgentSlotId::Main => {
                if workspace.agent_kind != next_kind {
                    // Codex and Claude interpret provider names in separate namespaces.
                    workspace.agent_model_provider = None;
                }
                workspace.agent_kind = next_kind;
                if !workspace
                    .agent_effort
                    .as_deref()
                    .is_some_and(|effort| next_kind.supports_effort(effort))
                {
                    workspace.agent_effort = None;
                }
                if !next_kind.supports_fast_mode() {
                    workspace.agent_fast_mode = None;
                }
                workspace.session_id = None;
                workspace.activity = WorkspaceActivity::Unknown;
            }
            AgentSlotId::Subagent(id) => {
                if let Some(subagent) = workspace
                    .subagents
                    .iter_mut()
                    .find(|subagent| &subagent.id == id)
                {
                    if subagent.agent_kind != next_kind {
                        subagent.agent_model_provider = None;
                    }
                    subagent.agent_kind = next_kind;
                    if !subagent
                        .agent_effort
                        .as_deref()
                        .is_some_and(|effort| next_kind.supports_effort(effort))
                    {
                        subagent.agent_effort = None;
                    }
                    if !next_kind.supports_fast_mode() {
                        subagent.agent_fast_mode = None;
                    }
                    subagent.session_id = None;
                    subagent.activity = WorkspaceActivity::Unknown;
                }
            }
        }
    }
    /// Updates one agent slot model override without clearing its session id.
    pub fn set_agent_slot_model(&mut self, index: usize, slot: AgentSlotId, model: String) {
        let next_model = normalized_agent_model_value(&model);
        if self.agent_slot_model(index, &slot) == next_model {
            return;
        }
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        match &slot {
            AgentSlotId::Main => {
                workspace.agent_model = next_model.clone();
            }
            AgentSlotId::Subagent(id) => {
                let Some(subagent) = workspace
                    .subagents
                    .iter_mut()
                    .find(|subagent| &subagent.id == id)
                else {
                    return;
                };
                subagent.agent_model = next_model.clone();
            }
        }
        self.persist_agent_slot_change(index, &slot);
        if let Some(hosts) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
        {
            hosts.agents.remove(&slot);
        }
        self.ensure_agent_terminal_host(index, &slot);
        self.push_toast(
            if next_model.is_some() {
                i18n::text(self.app_language, "Agent model set")
            } else {
                i18n::text(self.app_language, "Agent model override cleared")
            },
            ToastLevel::Success,
        );
    }
    /// Updates one agent slot model provider override and restarts that slot.
    pub fn set_agent_slot_model_provider(
        &mut self,
        index: usize,
        slot: AgentSlotId,
        model_provider: String,
    ) {
        let Some(kind) = self.agent_slot_kind(index, &slot) else {
            return;
        };
        let next_provider = normalized_agent_model_provider_value(kind, &model_provider);
        if self.agent_slot_model_provider(index, &slot) == next_provider {
            return;
        }
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        // A Codex thread stays on the provider it was created on: another provider means a
        // new session, told where the old record is so it carries on (O-38).
        let fresh = kind == AgentKind::Codex;
        let old_session = match &slot {
            AgentSlotId::Main => {
                workspace.agent_model_provider = next_provider.clone();
                fresh.then(|| workspace.session_id.take()).flatten()
            }
            AgentSlotId::Subagent(id) => {
                let Some(subagent) = workspace
                    .subagents
                    .iter_mut()
                    .find(|subagent| &subagent.id == id)
                else {
                    return;
                };
                subagent.agent_model_provider = next_provider.clone();
                fresh.then(|| subagent.session_id.take()).flatten()
            }
        };
        self.persist_agent_slot_change(index, &slot);
        if let Some(dirty_at) = self.workspace.workspace_store_dirty_at.as_mut() {
            // Provider changes are discrete. Let the existing async writer take this snapshot
            // on the next pass so the persisted provider follows the restarted process promptly.
            *dirty_at = Instant::now() - WORKSPACE_STORE_SAVE_DEBOUNCE;
        }
        if let Some(hosts) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
        {
            hosts.agents.remove(&slot);
            if old_session.is_some() {
                hosts
                    .agents
                    .entry(slot.clone())
                    .or_default()
                    .continue_session = old_session;
            }
        }
        self.ensure_agent_terminal_host(index, &slot);
        self.push_toast(
            if next_provider.is_some() {
                i18n::text(self.app_language, "Agent model provider set")
            } else {
                i18n::text(self.app_language, "Agent model provider override cleared")
            },
            ToastLevel::Success,
        );
    }
    /// Updates one agent slot working directory override and restarts that slot.
    pub fn set_agent_slot_work_dir(&mut self, index: usize, slot: AgentSlotId, work_dir: String) {
        let trimmed_work_dir = work_dir.trim();
        let next_work_dir = normalized_agent_work_dir_value(&work_dir);
        if !trimmed_work_dir.is_empty() && next_work_dir.is_none() {
            self.push_toast(
                i18n::text(self.app_language, "Directory not found"),
                ToastLevel::Warning,
            );
            return;
        }
        if self.agent_slot_work_dir(index, &slot) == next_work_dir {
            return;
        }
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        match &slot {
            AgentSlotId::Main => {
                workspace.agent_work_dir = next_work_dir.clone();
            }
            AgentSlotId::Subagent(id) => {
                let Some(subagent) = workspace
                    .subagents
                    .iter_mut()
                    .find(|subagent| &subagent.id == id)
                else {
                    return;
                };
                subagent.agent_work_dir = next_work_dir.clone();
            }
        }
        self.persist_agent_slot_change(index, &slot);
        if let Some(hosts) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
        {
            hosts.agents.remove(&slot);
        }
        self.ensure_agent_terminal_host(index, &slot);
        self.push_toast(
            if next_work_dir.is_some() {
                i18n::text(self.app_language, "Agent work-dir set")
            } else {
                i18n::text(self.app_language, "Agent work-dir override cleared")
            },
            ToastLevel::Success,
        );
    }
    /// Updates one Agent slot Helix lookup directory without changing its Agent cwd.
    pub fn set_agent_slot_helix_work_dir(
        &mut self,
        index: usize,
        slot: AgentSlotId,
        work_dir: String,
    ) {
        let trimmed_work_dir = work_dir.trim();
        let next_work_dir = normalized_agent_work_dir_value(&work_dir);
        if !trimmed_work_dir.is_empty() && next_work_dir.is_none() {
            self.push_toast(
                i18n::text(self.app_language, "Directory not found"),
                ToastLevel::Warning,
            );
            return;
        }
        if self.agent_slot_helix_work_dir(index, &slot) == next_work_dir {
            return;
        }
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        match &slot {
            AgentSlotId::Main => workspace.helix_work_dir = next_work_dir.clone(),
            AgentSlotId::Subagent(id) => {
                let Some(subagent) = workspace
                    .subagents
                    .iter_mut()
                    .find(|subagent| &subagent.id == id)
                else {
                    return;
                };
                subagent.helix_work_dir = next_work_dir.clone();
            }
        }
        self.persist_agent_slot_change(index, &slot);
        self.push_toast(
            if next_work_dir.is_some() {
                i18n::text(self.app_language, "Code work-dir set")
            } else {
                i18n::text(self.app_language, "Code work-dir override cleared")
            },
            ToastLevel::Success,
        );
    }
    /// Updates one agent slot effort override without clearing its session id.
    pub fn set_agent_slot_effort(
        &mut self,
        index: usize,
        slot: AgentSlotId,
        effort: Option<String>,
    ) {
        let Some(kind) = self.agent_slot_kind(index, &slot) else {
            return;
        };
        let next_effort = normalized_agent_effort_value(kind, effort.as_deref());
        if self.agent_slot_effort(index, &slot) == next_effort {
            return;
        }
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        match &slot {
            AgentSlotId::Main => {
                workspace.agent_effort = next_effort.clone();
            }
            AgentSlotId::Subagent(id) => {
                let Some(subagent) = workspace
                    .subagents
                    .iter_mut()
                    .find(|subagent| &subagent.id == id)
                else {
                    return;
                };
                subagent.agent_effort = next_effort.clone();
            }
        }
        self.persist_agent_slot_change(index, &slot);
        if let Some(hosts) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
        {
            hosts.agents.remove(&slot);
        }
        self.ensure_agent_terminal_host(index, &slot);
        self.push_toast(
            if next_effort.is_some() {
                i18n::text(self.app_language, "Agent effort set")
            } else {
                i18n::text(self.app_language, "Agent effort override cleared")
            },
            ToastLevel::Success,
        );
    }
    /// Updates one agent slot fast-mode override without touching other slots.
    pub fn set_agent_slot_fast_mode(
        &mut self,
        index: usize,
        slot: AgentSlotId,
        fast_mode: Option<bool>,
    ) {
        let Some(kind) = self.agent_slot_kind(index, &slot) else {
            return;
        };
        let next_fast_mode = normalized_agent_fast_mode_value(kind, fast_mode);
        if self.agent_slot_fast_mode(index, &slot) == next_fast_mode {
            return;
        }
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        match &slot {
            AgentSlotId::Main => {
                workspace.agent_fast_mode = next_fast_mode;
            }
            AgentSlotId::Subagent(id) => {
                let Some(subagent) = workspace
                    .subagents
                    .iter_mut()
                    .find(|subagent| &subagent.id == id)
                else {
                    return;
                };
                subagent.agent_fast_mode = next_fast_mode;
            }
        }
        self.persist_agent_slot_change(index, &slot);
        if let Some(hosts) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
        {
            hosts.agents.remove(&slot);
        }
        self.ensure_agent_terminal_host(index, &slot);
        self.push_toast(
            if next_fast_mode.is_some() {
                i18n::text(self.app_language, "Agent fast mode set")
            } else {
                i18n::text(self.app_language, "Agent fast mode override cleared")
            },
            ToastLevel::Success,
        );
    }
    /// Returns the configured model override for one agent slot.
    pub fn agent_slot_model(&self, index: usize, slot: &AgentSlotId) -> Option<String> {
        let workspace = self.workspace.slots.get(index).map(|slot| &slot.data)?;
        match slot {
            AgentSlotId::Main => workspace.agent_model.clone(),
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .find(|subagent| &subagent.id == id)
                .and_then(|subagent| subagent.agent_model.clone()),
        }
    }
    /// Returns the configured model provider override for one agent slot.
    pub fn agent_slot_model_provider(&self, index: usize, slot: &AgentSlotId) -> Option<String> {
        let workspace = self.workspace.slots.get(index).map(|slot| &slot.data)?;
        match slot {
            AgentSlotId::Main => workspace.agent_model_provider.clone(),
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .find(|subagent| &subagent.id == id)
                .and_then(|subagent| subagent.agent_model_provider.clone()),
        }
    }
    /// Returns the configured working directory override for one agent slot.
    pub fn agent_slot_work_dir(&self, index: usize, slot: &AgentSlotId) -> Option<PathBuf> {
        let workspace = self.workspace.slots.get(index).map(|slot| &slot.data)?;
        match slot {
            AgentSlotId::Main => workspace.agent_work_dir.clone(),
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .find(|subagent| &subagent.id == id)
                .and_then(|subagent| subagent.agent_work_dir.clone()),
        }
    }
    /// Returns the configured Helix lookup directory for one Agent slot.
    pub fn agent_slot_helix_work_dir(&self, index: usize, slot: &AgentSlotId) -> Option<PathBuf> {
        let workspace = self.workspace.slots.get(index).map(|slot| &slot.data)?;
        match slot {
            AgentSlotId::Main => workspace.helix_work_dir.clone(),
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .find(|subagent| &subagent.id == id)
                .and_then(|subagent| subagent.helix_work_dir.clone()),
        }
    }
    /// Returns the configured effort override for one agent slot.
    pub fn agent_slot_effort(&self, index: usize, slot: &AgentSlotId) -> Option<String> {
        let workspace = self.workspace.slots.get(index).map(|slot| &slot.data)?;
        match slot {
            AgentSlotId::Main => workspace.agent_effort.clone(),
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .find(|subagent| &subagent.id == id)
                .and_then(|subagent| subagent.agent_effort.clone()),
        }
    }
    /// Session id recorded for one agent slot, the one Resume continues and the menu copies.
    ///
    /// Example: main Agent that reported `s-42` -> Some("s-42"); a fresh subagent -> None.
    pub fn agent_slot_session_id(&self, index: usize, slot: &AgentSlotId) -> Option<&str> {
        let workspace = self.workspace.slots.get(index).map(|slot| &slot.data)?;
        match slot {
            AgentSlotId::Main => workspace.session_id.as_deref(),
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .find(|subagent| &subagent.id == id)
                .and_then(|subagent| subagent.session_id.as_deref()),
        }
    }
    /// Returns the configured fast-mode override for one agent slot.
    pub fn agent_slot_fast_mode(&self, index: usize, slot: &AgentSlotId) -> Option<bool> {
        let workspace = self.workspace.slots.get(index).map(|slot| &slot.data)?;
        match slot {
            AgentSlotId::Main => workspace.agent_fast_mode,
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .find(|subagent| &subagent.id == id)
                .and_then(|subagent| subagent.agent_fast_mode),
        }
    }
    /// 重启所有已经打开的 PTY，让新的网络代理配置进入子进程环境。
    pub fn restart_open_terminal_hosts_for_network_settings(&mut self) {
        let mut agent_requests = Vec::new();
        let mut workspace_requests = Vec::new();
        let mut helix_requests = Vec::new();

        for index in 0..self.workspace.slots.len() {
            let agent_slots = self.workspace.slots[index]
                .terminals
                .agents
                .iter()
                .filter(|(_, slot)| slot.host.is_some())
                .map(|(slot_id, _)| slot_id.clone())
                .collect::<Vec<_>>();
            for slot_id in agent_slots {
                if let Some(workspace) = self.agent_metadata_for_slot(index, &slot_id) {
                    agent_requests.push((index, slot_id, workspace));
                }
            }

            if self.workspace.slots[index].terminals.workspace.is_some()
                && let Some(workspace) = self.terminal_metadata_for_workspace(index)
            {
                workspace_requests.push((index, workspace));
            }

            let helix_spec = self.workspace.slots[index]
                .terminals
                .helix
                .as_ref()
                .and_then(|host| host.helix_spec().cloned());
            if let Some(spec) = helix_spec
                && let Some(workspace) = self
                    .workspace
                    .slots
                    .get(index)
                    .map(|slot| &slot.data)
                    .map(TerminalWorkspaceMetadata::from_workspace)
            {
                helix_requests.push((index, workspace, spec));
            }
        }

        let restart_count = agent_requests.len() + workspace_requests.len() + helix_requests.len();

        for (index, slot_id, workspace) in agent_requests {
            if let Some(slot) = self
                .workspace
                .slots
                .get_mut(index)
                .map(|slot| &mut slot.terminals)
                .and_then(|hosts| hosts.agents.get_mut(&slot_id))
            {
                slot.host = None;
                slot.error = None;
            }
            let key = TerminalSpawnKey {
                ws: self.workspace.slots[index].id,
                workspace_path: workspace.path.clone(),
                kind: TerminalSurfaceKind::Agent,
                agent_slot: slot_id,
            };
            self.spawn_terminal_host_task(key, workspace);
        }

        for (index, workspace) in workspace_requests {
            if let Some(hosts) = self
                .workspace
                .slots
                .get_mut(index)
                .map(|slot| &mut slot.terminals)
            {
                hosts.workspace = None;
                hosts.workspace_error = None;
            }
            let key = TerminalSpawnKey {
                ws: self.workspace.slots[index].id,
                workspace_path: workspace.path.clone(),
                kind: TerminalSurfaceKind::Workspace,
                agent_slot: AgentSlotId::Main,
            };
            self.spawn_terminal_host_task(key, workspace);
        }

        for (index, workspace, spec) in helix_requests {
            if let Some(hosts) = self
                .workspace
                .slots
                .get_mut(index)
                .map(|slot| &mut slot.terminals)
            {
                hosts.helix = None;
                hosts.helix_error = None;
            }
            let key = TerminalSpawnKey {
                ws: self.workspace.slots[index].id,
                workspace_path: workspace.path.clone(),
                kind: TerminalSurfaceKind::Helix,
                agent_slot: AgentSlotId::Main,
            };
            self.spawn_helix_host_task(key, workspace, spec);
        }

        if restart_count > 0 {
            self.push_toast(
                i18n::text_with_arg(
                    self.app_language,
                    "Restarted {count} terminal-backed session(s) for proxy changes",
                    "{count}",
                    restart_count.to_string(),
                ),
                ToastLevel::Success,
            );
        }
    }
    /// Restarts a specific workspace agent slot, optionally keeping its session id.
    ///
    /// Resume on a slot that never recorded a session starts a new one and says so.
    /// Example: resume, session None -> "No session to resume — started a new session".
    pub fn restart_agent_slot(&mut self, index: usize, slot: AgentSlotId, resume: bool) {
        let resumable = self
            .agent_metadata_for_slot(index, &slot)
            .and_then(|metadata| metadata.session_id)
            .is_some_and(|session| !session.is_empty());
        self.clear_agent_slot_session(index, &slot, resume);
        self.persist_agent_slot_change(index, &slot);

        if let Some(hosts) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
        {
            hosts.agents.remove(&slot);
        }
        self.ensure_agent_terminal_host(index, &slot);
        let (message, level) = match (resume, resumable) {
            (true, true) => ("Agent restarted with resume", ToastLevel::Success),
            (true, false) => (
                "No session to resume — started a new session",
                ToastLevel::Warning,
            ),
            (false, _) => ("Agent restarted with a new session", ToastLevel::Success),
        };
        self.push_toast(i18n::text(self.app_language, message), level);
    }
    /// Switches a specific agent slot kind and starts a fresh session for it.
    pub fn switch_agent_slot_kind(
        &mut self,
        index: usize,
        slot: AgentSlotId,
        next_kind: AgentKind,
    ) {
        if self.agent_slot_kind(index, &slot) == Some(next_kind) {
            return;
        }
        self.set_agent_slot_kind(index, &slot, next_kind);
        self.persist_agent_slot_change(index, &slot);
        if let Some(hosts) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
        {
            hosts.agents.remove(&slot);
        }
        self.ensure_agent_terminal_host(index, &slot);
        self.push_toast(
            i18n::text_with_arg(
                self.app_language,
                "Switched agent to {kind}",
                "{kind}",
                next_kind.title(),
            ),
            ToastLevel::Success,
        );
    }
    pub fn finish_pending_agent_theme_restarts(&mut self) {
        let now = Instant::now();
        let mut restart_indexes = Vec::new();
        for (index, pending) in self
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.theme_restart_at)
            .enumerate()
        {
            let Some(deadline) = *pending else {
                continue;
            };
            if now >= deadline {
                restart_indexes.push(index);
            }
        }
        for index in restart_indexes {
            let slot = self
                .workspace
                .slots
                .get(index)
                .map(|slot| &slot.agent_slot)
                .cloned()
                .unwrap_or(AgentSlotId::Main);
            if let Some(hosts) = self
                .workspace
                .slots
                .get_mut(index)
                .map(|slot| &mut slot.terminals)
            {
                hosts.agents.remove(&slot);
            }
            self.spawn_terminal_host_for_workspace(index, TerminalSurfaceKind::Agent);
            if let Some(pending) = self
                .workspace
                .slots
                .get_mut(index)
                .map(|slot| &mut slot.theme_restart_at)
            {
                *pending = None;
            }
            self.push_toast(
                i18n::text(self.app_language, "Agent resumed after theme switch"),
                ToastLevel::Success,
            );
        }
    }
}

#[cfg(test)]
#[path = "agent_test.rs"]
mod agent_test;
