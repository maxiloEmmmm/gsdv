use super::*;
/// 规范化 Helix 当前光标 hook 数据。
pub fn normalize_helix_current_hook_data(data: &str) -> Option<String> {
    let (file, line) = data.rsplit_once(':')?;
    if file.trim().is_empty() || line.trim().is_empty() {
        return None;
    }
    Some(format!("{file}:{line}"))
}

/// 将 hook status 字符串转为 workspace activity。
pub fn workspace_activity_from_hook_status(status: &str) -> WorkspaceActivity {
    match status.trim().to_ascii_lowercase().as_str() {
        "busy" => WorkspaceActivity::Busy,
        "idle" => WorkspaceActivity::Idle,
        "error" => WorkspaceActivity::Error,
        _ => WorkspaceActivity::Unknown,
    }
}

/// Shared commands operations for a workspace event loop.
impl WorkspaceController {
    /// Show the Helix drawer of the active workspace after its host started.
    ///
    /// The terminal shows Helix as its own page, never as a drawer. Example: desktop -> drawer opens.
    pub fn open_helix_drawer_for_active_workspace(&mut self) {
        if self.router.current().page.is_some() || self.workspace.slots.is_empty() {
            return;
        }
        self.set_layer(LayerKind::Terminal, None);
        self.set_layer(LayerKind::Helix, Some(AppLayer::Helix));
        self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
    }
    /// 将 Helix 选中的位置复制给 Agent，例如 main.rs:12。
    pub fn copy_text_to_agent(&mut self, text: &str) {
        if self.copy_to_clipboard_and_paste_to_agent(text) {
            self.push_toast(
                i18n::text(self.app_language, "Copied and pasted to agent"),
                ToastLevel::Success,
            );
        } else {
            self.push_toast(
                i18n::text(
                    self.app_language,
                    "Copied, but agent terminal is unavailable",
                ),
                ToastLevel::Warning,
            );
        }
    }
    /// 处理外部 hook 事件。
    pub fn handle_external_hook(&mut self, event: hook::ExternalHookEvent) {
        hook::hook_info(format_args!(
            "app handle key={} data={}",
            event.key, event.data
        ));
        match event.key.as_str() {
            hook::HELIX_CURRENT_KEY => {
                let Some(text) = normalize_helix_current_hook_data(&event.data) else {
                    hook::hook_info(format_args!(
                        "helix.current ignored invalid data={}",
                        event.data
                    ));
                    return;
                };
                hook::hook_info(format_args!("helix.current paste text={text}"));
                self.copy_text_to_agent(&text);
            }
            hook::AGENT_STATUS_KEY => {
                if let Ok(status) = serde_json::from_str::<AgentStatusHookData>(&event.data) {
                    self.apply_agent_status_hook_data(status);
                }
            }
            hook::AGENT_FILES_KEY => {
                if let Ok(files) = serde_json::from_str::<AgentFilesHookData>(&event.data) {
                    // A plain agent (NMK nodes never send this) wrote a spec document directly:
                    // NMK reads the spec branch, so the user should know it went nowhere (O-18).
                    if let Some(path) = files.paths.iter().find(|path| {
                        path.components()
                            .any(|part| part.as_os_str() == crate::workflow::GSDV_SPEC_DIR)
                    }) {
                        self.push_toast(
                            format!(
                                "An agent edited {} directly: specs are written only by `gsdv spec` commands (to the spec branch); NMK does not see this edit",
                                path.display()
                            ),
                            ToastLevel::Warning,
                        );
                    }
                    self.queue_agent_file_check(&files.workspace, &files.paths);
                }
            }
            hook::IMAGE_SHOW_KEY => {
                let path = PathBuf::from(&event.data);
                if path.is_absolute() {
                    self.queue_app_event(AppEvent::RequestLocalImage {
                        path,
                        gallery: true,
                    });
                }
            }
            _ => {}
        }
    }
    /// 应用 socket 直达的 Agent 状态变化。
    pub fn apply_agent_status_hook_data(&mut self, status: AgentStatusHookData) {
        // Old globally installed hooks can still send classic status from NMK processes.
        // NMK nodes report through their own socket; these scoped ids feed nothing here.
        if self
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .enumerate()
            .any(|(index, ws)| {
                ws.path == Path::new(&status.workspace)
                    && self.workspace.nmk_node_exists(index, &status.agent_id)
            })
        {
            return;
        }
        // Only the slot's current process may report: a replaced process that still runs (or
        // is still exiting), or a CLI the Agent ran in its shell, must not overwrite the session
        // the slot resumes next.
        if let Some((index, slot)) = self.agent_slot_by_agent_id(&status.agent_id)
            && !self.workspace.slots[index]
                .terminals
                .agents
                .get(&slot)
                .map_or(status.launch.is_empty(), |host| {
                    host.accepts_report(&status.launch, &status.agent_pids)
                })
        {
            hook::hook_info(format_args!(
                "agent.status ignored launch={} pids={:?} agent={}",
                status.launch, status.agent_pids, status.agent_id
            ));
            return;
        }
        let activity = workspace_activity_from_hook_status(&status.status);
        let workspace_path = PathBuf::from(&status.workspace);
        // A plain agent's turn and user message feed its `ok` check for `gsdv spec` writes.
        if let Some(prompt) = &status.prompt {
            self.workspace
                .spec_agent_prompt(&workspace_path, &status.agent_id, None, prompt);
        }
        // Only turn boundaries count: a failed model request (status error) is retried by the
        // provider inside the same turn, so it neither ends the turn nor its ok (O-22).
        match activity {
            crate::data::WorkspaceActivity::Busy => {
                self.workspace
                    .spec_agent_activity(&workspace_path, &status.agent_id, true)
            }
            crate::data::WorkspaceActivity::Idle => {
                self.workspace
                    .spec_agent_activity(&workspace_path, &status.agent_id, false)
            }
            crate::data::WorkspaceActivity::Error | crate::data::WorkspaceActivity::Unknown => {}
        }
        let mut render_changed = false;
        let mut session_changed = false;
        let mut workflow_sidecars = BTreeSet::new();
        for (index, workspace) in self
            .workspace
            .slots
            .iter_mut()
            .map(|slot| &mut slot.data)
            .enumerate()
        {
            if let Some(subagent) = workspace
                .subagents
                .iter_mut()
                .find(|subagent| subagent.agent_id == status.agent_id)
            {
                if subagent.activity != activity {
                    subagent.activity = activity;
                    render_changed = true;
                }
                if !status.session_id.is_empty()
                    && subagent.session_id.as_deref() != Some(status.session_id.as_str())
                {
                    subagent.session_id = Some(status.session_id.clone());
                    render_changed = true;
                    session_changed = true;
                    if let Some(path) = subagent.workflow_sidecar_path.clone() {
                        workflow_sidecars.insert((index, path));
                    }
                }
                continue;
            }
            if workspace.agent_id != status.agent_id {
                continue;
            }
            if workspace.activity != activity {
                workspace.activity = activity;
                render_changed = true;
            }
            if !status.session_id.is_empty()
                && workspace.session_id.as_deref() != Some(status.session_id.as_str())
            {
                workspace.session_id = Some(status.session_id.clone());
                render_changed = true;
                session_changed = true;
            }
        }
        if session_changed {
            self.workspace.mark_workspace_store_dirty();
            for (index, sidecar_path) in workflow_sidecars {
                self.request_workflow_agent_sidecar_save(index, sidecar_path);
            }
        }
        if render_changed {
            self.sync_spotlight_hook_activity(&status.agent_id, activity);
            self.request_app_repaint();
        }
    }
    /// The workspace and slot whose Agent has this hook id.
    ///
    /// Example: the main Agent of workspace 1 -> Some((1, Main)); an unknown id -> None.
    fn agent_slot_by_agent_id(&self, agent_id: &str) -> Option<(usize, AgentSlotId)> {
        self.workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .enumerate()
            .find_map(|(index, workspace)| {
                if workspace.agent_id == agent_id {
                    return Some((index, AgentSlotId::Main));
                }
                workspace
                    .subagents
                    .iter()
                    .find(|subagent| subagent.agent_id == agent_id)
                    .map(|subagent| (index, AgentSlotId::Subagent(subagent.id.clone())))
            })
    }
    /// Handles commands requested from the Agent tab context menu.
    pub fn handle_agent_tab_action(&mut self, action: AgentTabAction) {
        match action {
            AgentTabAction::AddSubagentToColumn { column_id } => {
                let agent_kind = self
                    .current_workspace()
                    .map(|workspace| workspace.agent_kind)
                    .unwrap_or(self.default_agent_kind);
                self.set_active_app_dialog(Some(AppDialog::AddSubagent {
                    index: self.active_workspace(),
                    column_id,
                    name: String::new(),
                    agent_kind,
                    agent_model: String::new(),
                    agent_model_provider: String::new(),
                    model_providers: data::load_codex_model_provider_names(),
                    agent_effort: String::new(),
                    agent_fast_mode: None,
                    agent_work_dir: String::new(),
                    helix_work_dir: String::new(),
                    session_id: String::new(),
                }));
            }
            AgentTabAction::AddRow { row_index } => {
                let Some(column_id) = self.add_agent_row(self.active_workspace(), row_index) else {
                    return;
                };
                let agent_kind = self
                    .current_workspace()
                    .map(|workspace| workspace.agent_kind)
                    .unwrap_or(self.default_agent_kind);
                self.set_active_app_dialog(Some(AppDialog::AddSubagent {
                    index: self.active_workspace(),
                    column_id,
                    name: String::new(),
                    agent_kind,
                    agent_model: String::new(),
                    agent_model_provider: String::new(),
                    model_providers: data::load_codex_model_provider_names(),
                    agent_effort: String::new(),
                    agent_fast_mode: None,
                    agent_work_dir: String::new(),
                    helix_work_dir: String::new(),
                    session_id: String::new(),
                }));
            }
            AgentTabAction::AddColumn { row_index } => {
                let Some(column_id) = self.add_agent_column(self.active_workspace(), row_index)
                else {
                    return;
                };
                let agent_kind = self
                    .current_workspace()
                    .map(|workspace| workspace.agent_kind)
                    .unwrap_or(self.default_agent_kind);
                self.set_active_app_dialog(Some(AppDialog::AddSubagent {
                    index: self.active_workspace(),
                    column_id,
                    name: String::new(),
                    agent_kind,
                    agent_model: String::new(),
                    agent_model_provider: String::new(),
                    model_providers: data::load_codex_model_provider_names(),
                    agent_effort: String::new(),
                    agent_fast_mode: None,
                    agent_work_dir: String::new(),
                    helix_work_dir: String::new(),
                    session_id: String::new(),
                }));
            }
            AgentTabAction::CloseRow { row_index } => {
                self.set_active_app_dialog(Some(AppDialog::CloseAgentRow {
                    index: self.active_workspace(),
                    row_index,
                }));
            }
            AgentTabAction::CloseColumn {
                row_index,
                column_index,
            } => {
                let Some(column_id) = self
                    .current_workspace()
                    .and_then(|workspace| workspace.agent_rows.get(row_index))
                    .and_then(|row| row.columns.get(column_index))
                    .map(|column| column.id.clone())
                else {
                    return;
                };
                self.set_active_app_dialog(Some(AppDialog::CloseAgentColumn {
                    index: self.active_workspace(),
                    column_id,
                }));
            }
            AgentTabAction::CloseSubagent { id } => {
                self.set_active_app_dialog(Some(AppDialog::CloseAgentSubagent {
                    index: self.active_workspace(),
                    id,
                }));
            }
            AgentTabAction::CollapseRow { row_index } => {
                self.set_agent_row_collapsed(self.active_workspace(), row_index, true);
            }
            AgentTabAction::CollapseOtherRows { row_index } => {
                self.collapse_other_agent_rows(self.active_workspace(), row_index);
            }
            AgentTabAction::CollapseColumn {
                row_index,
                column_index,
            } => {
                self.set_agent_column_collapsed(
                    self.active_workspace(),
                    row_index,
                    column_index,
                    true,
                );
            }
            AgentTabAction::CollapseOtherColumns {
                row_index,
                column_index,
            } => {
                self.collapse_other_agent_columns(self.active_workspace(), row_index, column_index);
            }
            AgentTabAction::EqualizeColumns { row_index } => {
                self.equalize_agent_columns(self.active_workspace(), row_index);
            }
            AgentTabAction::EqualizeRows => {
                self.equalize_agent_rows(self.active_workspace());
            }
            AgentTabAction::Start(slot) => {
                self.queue_app_event(AppEvent::AgentStartRequested {
                    ws: self.active_workspace_id(),
                    agent_slot: slot,
                });
            }
            AgentTabAction::Stop(slot) => {
                self.queue_app_event(AppEvent::AgentStopRequested {
                    ws: self.active_workspace_id(),
                    agent_slot: slot,
                });
            }
            AgentTabAction::SetSpotlightLevel(slot, level) => {
                self.set_agent_spotlight_level(self.active_workspace(), slot, level);
            }
            AgentTabAction::RemoveSpotlight(slot) => {
                self.remove_agent_spotlight(self.active_workspace(), slot);
            }
            AgentTabAction::Restart(slot) => {
                self.set_active_app_dialog(Some(AppDialog::RestartAgent {
                    index: self.active_workspace(),
                    slot,
                }));
            }
            AgentTabAction::Switch { slot, next_kind } => {
                self.set_active_app_dialog(Some(AppDialog::SwitchAgent {
                    index: self.active_workspace(),
                    slot,
                    next_kind,
                }));
            }
            AgentTabAction::SetModel { slot, model } => {
                self.set_active_agent_slot(self.active_workspace(), slot.clone());
                self.set_active_app_dialog(Some(AppDialog::SetAgentModel {
                    index: self.active_workspace(),
                    slot,
                    model,
                }));
            }
            AgentTabAction::SetModelProvider {
                slot,
                model_provider,
            } => {
                let model_providers = match self.agent_slot_kind(self.active_workspace(), &slot) {
                    Some(AgentKind::Claude) => self.claude_provider_names.clone(),
                    _ => data::load_codex_model_provider_names(),
                };
                self.set_active_agent_slot(self.active_workspace(), slot.clone());
                self.set_active_app_dialog(Some(AppDialog::SetAgentModelProvider {
                    index: self.active_workspace(),
                    slot,
                    model_provider,
                    model_providers,
                }));
            }
            AgentTabAction::SetEffort { slot, effort } => {
                self.set_active_agent_slot(self.active_workspace(), slot.clone());
                self.set_agent_slot_effort(self.active_workspace(), slot, effort);
            }
            AgentTabAction::SetFastMode { slot, fast_mode } => {
                self.set_active_agent_slot(self.active_workspace(), slot.clone());
                self.set_agent_slot_fast_mode(self.active_workspace(), slot, fast_mode);
            }
            AgentTabAction::SetWorkDir { slot, work_dir } => {
                self.set_active_agent_slot(self.active_workspace(), slot.clone());
                self.set_active_app_dialog(Some(AppDialog::SetAgentWorkDir {
                    index: self.active_workspace(),
                    slot,
                    work_dir,
                }));
            }
            AgentTabAction::SetHelixWorkDir { slot, work_dir } => {
                self.set_active_agent_slot(self.active_workspace(), slot.clone());
                self.set_active_app_dialog(Some(AppDialog::SetAgentHelixWorkDir {
                    index: self.active_workspace(),
                    slot,
                    work_dir,
                }));
            }
            AgentTabAction::RenameSubagent { id, name } => {
                self.set_active_app_dialog(Some(AppDialog::RenameSubagent {
                    index: self.active_workspace(),
                    id,
                    name,
                }));
            }
            AgentTabAction::CopySessionId(session_id) => {
                self.port.copy_text(session_id);
                self.push_toast(
                    i18n::text(self.app_language, "Session ID copied"),
                    ToastLevel::Success,
                );
            }
            AgentTabAction::SetMarkdownOutlineCollapsed(collapsed) => {
                if let Some(document) = self.active_document_mut() {
                    document.markdown_outline_collapsed = collapsed;
                }
                if let Some(workspace) = self.current_workspace_mut() {
                    workspace.markdown_outline_collapsed = collapsed;
                    self.persist_workspaces();
                }
            }
            AgentTabAction::MoveSubagentLeft { column_id, id, .. } => {
                self.move_subagent_left(self.active_workspace(), &column_id, &id);
            }
            AgentTabAction::MoveSubagentRight { column_id, id, .. } => {
                self.move_subagent_right(self.active_workspace(), &column_id, &id);
            }
            AgentTabAction::MoveSubagentToHead { column_id, id, .. } => {
                self.move_subagent_to_head(self.active_workspace(), &column_id, &id);
            }
            AgentTabAction::MoveSubagentToTail { column_id, id, .. } => {
                self.move_subagent_to_tail(self.active_workspace(), &column_id, &id);
            }
            AgentTabAction::MoveSubagentToLeftColumn {
                row_index,
                column_index,
                id,
            } => {
                self.move_subagent_to_adjacent_column(
                    self.active_workspace(),
                    row_index,
                    column_index,
                    &id,
                    -1,
                );
            }
            AgentTabAction::MoveSubagentToRightColumn {
                row_index,
                column_index,
                id,
            } => {
                self.move_subagent_to_adjacent_column(
                    self.active_workspace(),
                    row_index,
                    column_index,
                    &id,
                    1,
                );
            }
            AgentTabAction::MoveSubagentToUpperRow {
                row_index,
                column_index,
                id,
            } => {
                self.move_subagent_to_adjacent_row(
                    self.active_workspace(),
                    row_index,
                    column_index,
                    &id,
                    -1,
                );
            }
            AgentTabAction::MoveSubagentToLowerRow {
                row_index,
                column_index,
                id,
            } => {
                self.move_subagent_to_adjacent_row(
                    self.active_workspace(),
                    row_index,
                    column_index,
                    &id,
                    1,
                );
            }
            AgentTabAction::MoveSubagentToWorkspace { id, target_index } => {
                self.move_subagent_to_workspace(self.active_workspace(), &id, target_index);
            }
        }
    }
    pub fn open_workspace_helix_drawer(&mut self) {
        if !self.helix_binary_available {
            self.spawn_helix_binary_check_task(HelixOpenRequest::WorkspaceRoot);
            return;
        }
        self.open_checked_helix_request(HelixOpenRequest::WorkspaceRoot);
    }
    /// Opens Helix for a file target resolved by the terminal surface.
    pub fn open_terminal_file_helix_drawer(&mut self, spec: HelixLaunchSpec) {
        self.record_recent_agent_helix_target(spec.clone());
        if !self.helix_binary_available {
            self.spawn_helix_binary_check_task(HelixOpenRequest::TerminalFile(spec));
            return;
        }
        self.ensure_helix_host(spec, HelixReusePolicy::ExactTarget);
        self.open_helix_drawer_for_active_workspace();
    }
    pub fn open_checked_workspace_helix_drawer(&mut self) {
        let Some(workdir) = self.active_agent_or_workspace_work_dir() else {
            return;
        };
        self.ensure_helix_host(
            HelixLaunchSpec {
                workdir,
                file: None,
                line: None,
            },
            HelixReusePolicy::SameWorkdir,
        );
        self.open_helix_drawer_for_active_workspace();
    }
    pub fn open_checked_helix_request(&mut self, request: HelixOpenRequest) {
        match request {
            HelixOpenRequest::WorkspaceRoot => self.open_checked_workspace_helix_drawer(),
            HelixOpenRequest::TerminalFile(spec) => {
                self.ensure_helix_host(spec, HelixReusePolicy::ExactTarget);
                self.open_helix_drawer_for_active_workspace();
            }
        }
    }
    /// 记录最近通过 Agent 文件行打开的 Helix 目标。
    pub fn record_recent_agent_helix_target(&mut self, spec: HelixLaunchSpec) {
        let active_index = self.active_workspace();
        let Some(targets) = self
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.helix_recent)
        else {
            return;
        };
        let target = RecentHelixTarget {
            workdir: spec.workdir,
            file: spec.file,
            line: spec.line,
        };
        if let Some(index) = targets.iter().position(|current| current == &target) {
            targets.remove(index);
        }
        targets.insert(0, target);
        targets.truncate(10);
    }
    /// Returns the workdir used for opening the generic Helix drawer.
    pub fn active_agent_or_workspace_work_dir(&self) -> Option<PathBuf> {
        let workspace_path = self
            .current_workspace()
            .map(|workspace| workspace.path.clone())?;
        let slot = self.active_agent_slot();
        self.agent_slot_work_dir(self.active_workspace(), &slot)
            .filter(|path| path.is_dir())
            .or(Some(workspace_path))
    }
}
