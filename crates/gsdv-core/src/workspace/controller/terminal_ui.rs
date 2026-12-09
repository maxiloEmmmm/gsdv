use super::*;

/// Shared terminal ui operations for a workspace event loop.
pub trait TerminalUiActions: WorkspaceHost {
    /// 应用后台分类后的终端路径点击动作。
    fn apply_classified_terminal_output_click(
        &mut self,
        ctx: &Self::Context,
        click: TerminalOutputClick,
        helix_work_dir: Option<PathBuf>,
    ) {
        match click {
            TerminalOutputClick::FileLine(click) => {
                self.open_terminal_file_line(ctx, click, helix_work_dir)
            }
            TerminalOutputClick::RevealPath(path) => self.spawn_reveal_path_task(ctx, path),
            TerminalOutputClick::Url(url) => self.open_terminal_url_in_browser(&url),
            TerminalOutputClick::PathCandidate(click) => {
                self.spawn_terminal_output_path_classify_task(
                    ctx,
                    self.active_workspace(),
                    click,
                    helix_work_dir,
                );
            }
        }
    }
    /// Opens a clicked Agent terminal URL in the system browser.
    fn open_terminal_url_in_browser(&mut self, url: &str) {
        if let Err(error) = webbrowser::open(url) {
            self.push_toast(
                i18n::text_with_arg(
                    self.app_language,
                    "Failed to open browser: {error}",
                    "{error}",
                    error.to_string(),
                ),
                ToastLevel::Warning,
            );
        }
    }
    /// Ensures a specific Agent terminal slot exists without changing selection.
    fn ensure_agent_terminal_host(
        &mut self,
        ctx: &Self::Context,
        workspace_index: usize,
        slot_id: &AgentSlotId,
    ) {
        if workspace_index >= self.workspace.slots.len() {
            return;
        }
        let Some(workspace) = self.agent_metadata_for_slot(workspace_index, slot_id) else {
            return;
        };
        let exited = self
            .workspace
            .slots
            .get(workspace_index)
            .map(|slot| &slot.terminals)
            .and_then(|hosts| hosts.agents.get(slot_id))
            .and_then(|slot| slot.host.as_ref())
            .is_some_and(|host| host.has_exited());
        if exited {
            self.mark_agent_slot_idle_after_terminal_exit(workspace_index, slot_id);
        }
        let Some(hosts) = self
            .workspace
            .slots
            .get_mut(workspace_index)
            .map(|slot| &mut slot.terminals)
        else {
            return;
        };
        let slot = hosts.agents.entry(slot_id.clone()).or_default();
        if slot.manually_stopped {
            return;
        }
        if exited {
            slot.host = None;
        }
        match slot.host.as_mut() {
            Some(host) => host.sync_workspace_metadata(&workspace),
            None => {
                let key = TerminalSpawnKey {
                    ws: self.workspace.slots[workspace_index].id,
                    workspace_path: workspace.path.clone(),
                    kind: TerminalSurfaceKind::Agent,
                    agent_slot: slot_id.clone(),
                };
                self.spawn_terminal_host_task(ctx, key, workspace);
            }
        }
    }
    /// Builds terminal launch metadata for an agent slot.
    fn agent_metadata_for_slot(
        &self,
        workspace_index: usize,
        slot: &AgentSlotId,
    ) -> Option<TerminalWorkspaceMetadata> {
        let workspace = self
            .workspace
            .slots
            .get(workspace_index)
            .map(|slot| &slot.data)?;
        let metadata = self.terminal_metadata_for_workspace(workspace_index)?;
        if let AgentSlotId::Subagent(id) = slot {
            let subagent = workspace
                .subagents
                .iter()
                .find(|subagent| &subagent.id == id)?;
            return Some(metadata.for_subagent(subagent));
        }
        Some(metadata)
    }
    /// 构造本地 terminal 的统一启动元数据。
    ///
    /// 适用场景：Agent 和 Workspace Terminal 共用。例：workspace -> 启动元数据。
    fn terminal_metadata_for_workspace(
        &self,
        workspace_index: usize,
    ) -> Option<TerminalWorkspaceMetadata> {
        self.workspace
            .slots
            .get(workspace_index)
            .map(|slot| &slot.data)
            .map(TerminalWorkspaceMetadata::from_workspace)
    }
    /// Returns the last known activity for an agent slot.
    fn agent_slot_activity(&self, workspace_index: usize, slot: &AgentSlotId) -> WorkspaceActivity {
        let Some(workspace) = self
            .workspace
            .slots
            .get(workspace_index)
            .map(|slot| &slot.data)
        else {
            return WorkspaceActivity::Unknown;
        };
        match slot {
            AgentSlotId::Main => workspace.activity,
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .find(|subagent| &subagent.id == id)
                .map(|subagent| subagent.activity)
                .unwrap_or(WorkspaceActivity::Unknown),
        }
    }
    /// Marks an Agent slot idle when its child process exits before hooks settle.
    ///
    /// Example: `Busy + child exit` -> `Idle`; `Unknown + child exit` -> `Unknown`.
    fn mark_agent_slot_idle_after_terminal_exit(
        &mut self,
        workspace_index: usize,
        slot: &AgentSlotId,
    ) {
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(workspace_index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        let changed = match slot {
            AgentSlotId::Main => {
                if workspace.activity != WorkspaceActivity::Busy {
                    false
                } else {
                    workspace.activity = WorkspaceActivity::Idle;
                    true
                }
            }
            AgentSlotId::Subagent(id) => {
                let Some(subagent) = workspace
                    .subagents
                    .iter_mut()
                    .find(|subagent| &subagent.id == id)
                else {
                    return;
                };
                if subagent.activity != WorkspaceActivity::Busy {
                    false
                } else {
                    subagent.activity = WorkspaceActivity::Idle;
                    true
                }
            }
        };
        if changed {
            self.sync_spotlight_slot_stop_order(workspace_index, slot);
            self.mark_workspace_store_dirty();
            self.request_app_repaint();
        }
    }
    fn spawn_terminal_host_for_workspace(
        &mut self,
        ctx: &Self::Context,
        workspace_index: usize,
        kind: TerminalSurfaceKind,
    ) {
        let _repaint_interval = self.max_repaint_interval();
        if workspace_index >= self.workspace.slots.len() {
            return;
        }
        if kind == TerminalSurfaceKind::Helix {
            return;
        };
        match kind {
            TerminalSurfaceKind::Agent => {
                let slot_id = self
                    .workspace
                    .slots
                    .get(workspace_index)
                    .map(|slot| &slot.agent_slot)
                    .cloned()
                    .unwrap_or(AgentSlotId::Main);
                let Some(workspace) = self.agent_metadata_for_slot(workspace_index, &slot_id)
                else {
                    return;
                };
                let exited = self
                    .workspace
                    .slots
                    .get(workspace_index)
                    .map(|slot| &slot.terminals)
                    .and_then(|hosts| hosts.agents.get(&slot_id))
                    .and_then(|slot| slot.host.as_ref())
                    .is_some_and(|host| host.has_exited());
                if exited {
                    self.mark_agent_slot_idle_after_terminal_exit(workspace_index, &slot_id);
                }
                let Some(hosts) = self
                    .workspace
                    .slots
                    .get_mut(workspace_index)
                    .map(|slot| &mut slot.terminals)
                else {
                    return;
                };
                let slot = hosts.agents.entry(slot_id.clone()).or_default();
                if slot.manually_stopped {
                    return;
                }
                if exited {
                    slot.host = None;
                }
                match slot.host.as_mut() {
                    Some(host) => host.sync_workspace_metadata(&workspace),
                    None => {
                        let key = TerminalSpawnKey {
                            ws: self.workspace.slots[workspace_index].id,
                            workspace_path: workspace.path.clone(),
                            kind,
                            agent_slot: slot_id,
                        };
                        self.spawn_terminal_host_task(ctx, key, workspace);
                    }
                }
            }
            TerminalSurfaceKind::Workspace => {
                let Some(workspace) = self.terminal_metadata_for_workspace(workspace_index) else {
                    return;
                };
                let Some(hosts) = self
                    .workspace
                    .slots
                    .get_mut(workspace_index)
                    .map(|slot| &mut slot.terminals)
                else {
                    return;
                };
                if hosts
                    .workspace
                    .as_ref()
                    .is_some_and(|host| host.has_exited())
                {
                    hosts.workspace = None;
                }
                match hosts.workspace.as_mut() {
                    Some(host) => host.sync_workspace_metadata(&workspace),
                    None => {
                        let key = TerminalSpawnKey {
                            ws: self.workspace.slots[workspace_index].id,
                            workspace_path: workspace.path.clone(),
                            kind,
                            agent_slot: AgentSlotId::Main,
                        };
                        self.spawn_terminal_host_task(ctx, key, workspace);
                    }
                }
            }
            TerminalSurfaceKind::Helix => unreachable!("helix is handled by ensure_helix_host"),
        }
    }
    /// 确保 Helix host 符合当前打开策略。
    fn ensure_helix_host(
        &mut self,
        ctx: &Self::Context,
        spec: HelixLaunchSpec,
        reuse_policy: HelixReusePolicy,
    ) {
        if self.active_workspace() >= self.workspace.slots.len() {
            return;
        }
        let workspace_index = self.active_workspace();
        let Some(workspace) = self
            .workspace
            .slots
            .get(workspace_index)
            .map(|slot| &slot.data)
            .map(TerminalWorkspaceMetadata::from_workspace)
        else {
            return;
        };
        let Some(hosts) = self
            .workspace
            .slots
            .get_mut(workspace_index)
            .map(|slot| &mut slot.terminals)
        else {
            return;
        };
        let needs_spawn = helix_spec_needs_spawn(
            hosts.helix.as_ref().and_then(|host| host.helix_spec()),
            &spec,
            reuse_policy,
        );
        if !needs_spawn {
            hosts.helix_error = None;
            return;
        }
        hosts.helix = None;
        let key = TerminalSpawnKey {
            ws: self.workspace.slots[workspace_index].id,
            workspace_path: workspace.path.clone(),
            kind: TerminalSurfaceKind::Helix,
            agent_slot: AgentSlotId::Main,
        };
        self.spawn_helix_host_task(ctx, key, workspace, spec);
    }
    fn copy_to_clipboard_and_paste_to_agent(&mut self, ctx: &Self::Context, text: &str) -> bool {
        let active_index = self.active_workspace();
        crate::hook::hook_info(format_args!(
            "copy-to-agent start workspace={} slot={:?} text={}",
            self.active_workspace(),
            self.focused_agent_slot(self.active_workspace()),
            text
        ));
        let Some(slot_id) = self.focused_agent_slot(self.active_workspace()) else {
            return false;
        };
        self.wake(ctx).copy_text(text.to_string());
        self.ensure_agent_terminal_host(ctx, self.active_workspace(), &slot_id);
        let Some(host) = self
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.terminals)
            .and_then(|hosts| hosts.agents.get_mut(&slot_id))
            .and_then(|slot| slot.host.as_mut())
        else {
            crate::hook::hook_info(format_args!(
                "copy-to-agent missing host workspace={} slot={slot_id:?}",
                self.active_workspace()
            ));
            return false;
        };
        // 触发条件：连续复制多个位置并输入到 Agent。
        // 不能改剪贴板内容：用户复制到外部时需要保持原文。
        // 防止回归：连续粘贴的片段粘在一起，Agent 难以分割引用。
        let agent_text = format!("{text} ");
        host.paste_text(&agent_text);
        crate::hook::hook_info(format_args!(
            "copy-to-agent pasted workspace={} slot={slot_id:?}",
            self.active_workspace()
        ));
        true
    }
    /// Opens a clicked Agent terminal `path:line` with the file-type owner.
    fn open_terminal_file_line(
        &mut self,
        ctx: &Self::Context,
        click: TerminalFileLineClick,
        helix_work_dir: Option<PathBuf>,
    ) {
        let Some((file, target)) = self.terminal_file_line_click_target(&click) else {
            return;
        };
        // 触发条件：Agent 输出里的 Markdown 文件引用被左键点击。
        // 不能走常规 Helix 路径：Markdown 是本应用的原生文档类型。
        // 防止回归：点击 .md 时跳出内置 editor，破坏 recent/diff 记录。
        if terminal_file_line_is_markdown(&file) {
            self.open_terminal_markdown_file(file);
            return;
        }
        self.open_terminal_file_line_in_helix(ctx, click, file, target, helix_work_dir);
    }
    /// Opens a clicked Agent terminal Markdown file in the native editor.
    fn open_terminal_markdown_file(&mut self, file: std::path::PathBuf) {
        let path = self.workspace_relative_or_absolute(&file);
        self.request_open_file(path);
        if let Some(workspace) = self.current_workspace_mut() {
            workspace.previous_center_mode = CenterMode::Editor;
            self.replace_workspace_page(self.active_workspace(), CenterMode::Editor);
        }
        self.persist_workspaces();
    }
    /// Opens a clicked Agent terminal non-Markdown `path:line` in Helix.
    fn open_terminal_file_line_in_helix(
        &mut self,
        ctx: &Self::Context,
        click: TerminalFileLineClick,
        file: std::path::PathBuf,
        target: String,
        helix_work_dir: Option<PathBuf>,
    ) {
        let Some(workspace_dir) = self
            .current_workspace()
            .map(|workspace| workspace.path.clone())
        else {
            return;
        };
        self.wake(ctx).copy_text(target);
        self.spawn_terminal_file_helix_spec_task(
            ctx,
            self.active_workspace(),
            workspace_dir,
            file,
            click.line,
            helix_work_dir,
        );
    }
    /// Formats the final Helix target for a clicked Agent file reference.
    fn terminal_file_line_click_target(
        &self,
        click: &TerminalFileLineClick,
    ) -> Option<(std::path::PathBuf, String)> {
        let workspace_dir = self
            .current_workspace()
            .map(|workspace| workspace.path.clone())?;
        let file = resolve_terminal_file_line_path(&workspace_dir, &click.path);
        let target = if let Some(end_line) = click.end_line {
            format!("{}:{}-{}", file.display(), click.line, end_line)
        } else {
            format!("{}:{}", file.display(), click.line)
        };
        Some((file, target))
    }
}
impl<H: WorkspaceHost> TerminalUiActions for H {}
