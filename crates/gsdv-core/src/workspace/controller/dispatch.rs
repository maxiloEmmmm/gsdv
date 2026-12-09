use super::*;
/// 每批消费 AppEvent 的时间上限；有帧要画时会更早停下。
pub const APP_EVENT_BUDGET: Duration = Duration::from_millis(200);

/// 返回 AppEvent 层 terminal runtime 事件的性能日志标签。
pub fn terminal_runtime_app_event_label(kind: TerminalRuntimeEventKind) -> &'static str {
    match kind {
        TerminalRuntimeEventKind::Output => "app.terminal_runtime.output",
        TerminalRuntimeEventKind::StateChanged => "app.terminal_runtime.state_changed",
        TerminalRuntimeEventKind::Repaint => "app.terminal_runtime.repaint",
    }
}

/// Shared dispatch operations for a workspace event loop.
pub trait DispatchActions: WorkspaceHost {
    /// 投递 AppEvent，是跨线程/跨模块请求 UI 状态变化的唯一入口。
    ///
    /// channel 关闭只会发生在 app 退出阶段，丢弃错误即可。
    /// 入队后由 sender 的 waker 唤醒 UI，避免 render/handler 后半段产生的事件滞留。
    fn queue_app_event(&self, event: AppEvent) {
        crate::perf_log::count("app.queue_event");
        let _ = self.events.send(event);
    }
    /// 判断是否存在 settings 保存副作用。
    fn has_pending_settings_side_effects(&self) -> bool {
        self.pending_runtime_settings_save
            || self.pending_language_settings_save
            || self.pending_network_settings_save
            || self.pending_remote_server_restart
            || self.pending_default_agent_kind_save
    }
    /// 根据当前前台 route 开关 terminal 事件 repaint。
    fn sync_terminal_event_repaint_flags(&mut self) {
        let active_workspace = self.active_workspace();
        let workspace_terminal_open = self.workspace_terminal_drawer_is_open();
        let helix_open = self.helix_drawer_is_open();
        let mode = self.workspace.theme_mode;
        for (index, hosts) in self
            .workspace
            .slots
            .iter_mut()
            .map(|slot| &mut slot.terminals)
            .enumerate()
        {
            let is_active = index == active_workspace;
            for agent in hosts.agents.values() {
                if let Some(host) = agent.host.as_ref() {
                    host.set_runtime_theme_mode(mode);
                    // 触发条件：subagent 可能隐藏在别的 slot 或 workspace 后。
                    // 不能关掉事件唤醒：隐藏输出也要推动状态流消费。
                    // 防止回归：Agent 输出要等无关 UI 输入后才被处理。
                    host.set_event_repaint_enabled(true);
                }
            }
            if let Some(host) = hosts.workspace.as_ref() {
                host.set_runtime_theme_mode(mode);
                host.set_event_repaint_enabled(is_active && workspace_terminal_open);
            }
            if let Some(host) = hosts.helix.as_ref() {
                host.set_runtime_theme_mode(mode);
                host.set_event_repaint_enabled(is_active && helix_open);
            }
        }
    }
    /// 应用 terminal runtime 的粗粒度 UI 通知。
    ///
    /// 原始 PTY event 已由 terminal 自有 runtime 处理完成；这里不能
    /// 再 drain terminal 内部队列，只能更新 app 级轻量状态。
    fn apply_terminal_runtime_event(&mut self, _ctx: &Self::Context, event: TerminalRuntimeEvent) {
        crate::perf_log::count(terminal_runtime_app_event_label(event.kind));
        if std::env::var_os("GSDV_AGENT_ESC_DEBUG").is_some()
            && let Some((workspace_index, slot)) = self.agent_terminal_slot_by_id(event.id)
        {
            eprintln!(
                "[gsdv][agent-esc][app-event-runtime] workspace={} slot={:?} id={} kind={:?}",
                workspace_index, slot, event.id, event.kind
            );
        }
        if event.kind == TerminalRuntimeEventKind::Output {
            self.record_agent_terminal_output(event.id);
        }
        if crate::perf_log::enabled() {
            if self.terminal_runtime_event_visible(event.id) {
                crate::perf_log::count("app.terminal_runtime.visible");
            } else {
                crate::perf_log::count("app.terminal_runtime.hidden");
            }
        }
        self.request_app_repaint();
    }
    /// 判断 terminal runtime 事件是否来自当前可见 terminal surface。
    fn terminal_runtime_event_visible(&self, terminal_id: u64) -> bool {
        let Some(workspace) = self.current_workspace() else {
            return false;
        };
        if matches!(
            self.router.current().center_mode(),
            CenterMode::Agent | CenterMode::Terminal
        ) && self
            .agent_terminal_slot_by_id(terminal_id)
            .is_some_and(|(index, slot)| {
                index == self.active_workspace()
                    && workspace.agent_rows.iter().any(|row| {
                        !row.collapsed
                            && row.columns.iter().any(|column| {
                                !column.collapsed
                                    && AgentSlotId::from_column_slot(&column.active_slot) == slot
                            })
                    })
            })
        {
            return true;
        }
        if self.workspace_terminal_drawer_is_open()
            && self
                .workspace
                .slots
                .get(self.active_workspace())
                .map(|slot| &slot.terminals)
                .and_then(|hosts| hosts.workspace.as_ref())
                .is_some_and(|host| host.id() == terminal_id)
        {
            return true;
        }
        self.helix_drawer_is_open()
            && self
                .workspace
                .slots
                .get(self.active_workspace())
                .map(|slot| &slot.terminals)
                .and_then(|hosts| hosts.helix.as_ref())
                .is_some_and(|host| host.id() == terminal_id)
    }
    /// 记录指定 terminal 的 Agent 输出，用于 busy watchdog。
    fn record_agent_terminal_output(&mut self, terminal_id: u64) {
        let now = Instant::now();
        let Some((index, slot)) = self.agent_terminal_slot_by_id(terminal_id) else {
            return;
        };
        if let Some(states) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.busy_watchdogs)
        {
            states.entry(slot).or_default().record_output(now);
        }
    }
    /// 查找 terminal id 对应的 Agent slot。
    fn agent_terminal_slot_by_id(&self, terminal_id: u64) -> Option<(usize, AgentSlotId)> {
        for (index, hosts) in self
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.terminals)
            .enumerate()
        {
            for (slot, agent) in hosts.agents.iter() {
                if agent
                    .host
                    .as_ref()
                    .is_some_and(|host| host.id() == terminal_id)
                {
                    return Some((index, slot.clone()));
                }
            }
        }
        None
    }
    /// 处理 Busy Agent 的无输出自动继续。
    fn process_agent_busy_watchdogs(&mut self, _ctx: &Self::Context) {
        let now = Instant::now();
        let delay = agent_busy_auto_go_delay(&self.runtime_settings);
        let mut sends = Vec::new();
        let workspace_count = self.workspace.slots.len();

        for index in 0..workspace_count {
            let slots = agent_slots_for_workspace(&self.workspace.slots[index].data);
            for slot in slots {
                let is_busy = self.agent_slot_activity(index, &slot) == WorkspaceActivity::Busy;
                let Some(states) = self
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.busy_watchdogs)
                else {
                    continue;
                };
                let state = states.entry(slot.clone()).or_default();

                if !is_busy {
                    state.reset_idle();
                    continue;
                }
                if state.busy_started_at.is_none() {
                    state.start_busy(now);
                    continue;
                }
                if state.auto_go_sent || !state.auto_go_due(now, delay) {
                    continue;
                }

                state.auto_go_sent = true;
                sends.push((index, slot));
            }
        }

        for (index, slot) in sends {
            let Some(host) = self
                .workspace
                .slots
                .get_mut(index)
                .map(|slot| &mut slot.terminals)
                .and_then(|hosts| hosts.agents.get_mut(&slot))
                .and_then(|slot| slot.host.as_mut())
            else {
                continue;
            };
            if host.has_exited() {
                continue;
            }
            // 触发条件：Busy 超过阈值且期间没有 PTY Wakeup 输出。
            // 不能走普通按键路径：当前焦点可能在别的 workspace 或弹窗里。
            // 防止后台 Codex 卡在等待继续输入时无人值守。
            host.write_bytes(AGENT_BUSY_AUTO_GO_INPUT);
            self.request_app_repaint();
        }
    }
    /// Advances the pomodoro timer and handles ready-to-work input.
    fn process_pomodoro_state(&mut self, _ctx: &Self::Context) {
        if !self.runtime_settings.pomodoro_enabled {
            self.sync_pomodoro_overlay();
            return;
        }
        let now = Instant::now();
        match self.pomodoro.phase {
            PomodoroPhase::Working => {
                if now.duration_since(self.pomodoro.phase_started_at)
                    >= pomodoro_work_duration(&self.runtime_settings)
                {
                    self.pomodoro.start_resting(now);
                    self.push_pomodoro_notification(i18n::text_with_arg(
                        self.app_language,
                        "Work ended, resting for {minutes} minutes",
                        "{minutes}",
                        self.runtime_settings.pomodoro_rest_minutes.to_string(),
                    ));
                    self.request_app_repaint();
                }
            }
            PomodoroPhase::WaitingForRestQuiet => {
                if now.duration_since(self.pomodoro.phase_started_at)
                    >= POMODORO_REST_QUIET_DURATION
                {
                    self.pomodoro.start_resting(now);
                    self.push_pomodoro_notification(i18n::text(
                        self.app_language,
                        "Quiet now, continue resting",
                    ));
                    self.request_app_repaint();
                }
            }
            PomodoroPhase::Resting => {
                if now.duration_since(self.pomodoro.phase_started_at)
                    >= pomodoro_rest_duration(&self.runtime_settings)
                {
                    self.pomodoro.wait_for_work_input(now);
                    self.push_pomodoro_notification(i18n::text(
                        self.app_language,
                        "Rest ended, press any key to start work",
                    ));
                    self.request_app_repaint();
                }
            }
            PomodoroPhase::ReadyToWork => {}
            PomodoroPhase::ReturningToWork => {
                if now.duration_since(self.pomodoro.phase_started_at)
                    >= POMODORO_RETURN_TO_WORK_DURATION
                {
                    self.pomodoro.start_working(now);
                    self.push_pomodoro_notification(i18n::text_with_arg(
                        self.app_language,
                        "Working for {minutes} minutes",
                        "{minutes}",
                        self.runtime_settings.pomodoro_work_minutes.to_string(),
                    ));
                    self.request_app_repaint();
                }
            }
        }
        self.sync_pomodoro_overlay();
    }
    /// 处理 input runtime 检测到的番茄钟相关输入。
    fn process_pomodoro_input_detected(&mut self, _ctx: &Self::Context) {
        if !self.runtime_settings.pomodoro_enabled {
            return;
        }
        let now = Instant::now();
        match self.pomodoro.phase {
            PomodoroPhase::WaitingForRestQuiet => {
                self.pomodoro.wait_for_rest_quiet(now);
                self.request_app_repaint();
            }
            PomodoroPhase::Resting => {
                self.pomodoro.wait_for_rest_quiet(now);
                self.push_pomodoro_notification(i18n::text(
                    self.app_language,
                    "Input detected, waiting for quiet to continue rest",
                ));
                self.request_app_repaint();
            }
            PomodoroPhase::ReadyToWork => {
                self.pomodoro.start_returning_to_work(now);
                self.push_pomodoro_notification(i18n::text(
                    self.app_language,
                    "Input detected, returning to work",
                ));
                self.request_app_repaint();
            }
            PomodoroPhase::Working | PomodoroPhase::ReturningToWork => {}
        }
    }
    /// 将单个原始文件系统 watcher 事件转成粗粒度 dirty 状态。
    fn apply_fs_watch_event(&mut self, event: notify::Result<notify::Event>) {
        let mut events = Vec::new();
        let mut watcher = match self.fs_watcher.try_lock() {
            Ok(watcher) => watcher,
            Err(std::sync::TryLockError::WouldBlock) => {
                self.queue_app_event(AppEvent::FsWatch(event));
                return;
            }
            Err(std::sync::TryLockError::Poisoned(_)) => return,
        };
        match event {
            Ok(event) => watcher.map_notify_event(event, &mut events),
            Err(error) => {
                let error = error.to_string();
                watcher.last_error = Some(error.clone());
                events.push(FsWatchAppEvent::WatcherError(error));
            }
        }
        drop(watcher);
        for event in events {
            match event {
                FsWatchAppEvent::WorkspaceChanged {
                    ws,
                    outline,
                    workflow,
                } => {
                    if let Some(index) = self.workspace.slot_index(ws) {
                        self.mark_fs_dirty(index, outline, workflow);
                    }
                }
                FsWatchAppEvent::WatcherError(error) => log::warn!("filesystem watcher: {error}"),
            }
        }
    }
    /// 应用文件系统修改结果里轻量的 UI 状态部分。
    fn apply_file_mutation_result(&mut self, ctx: &Self::Context, result: FileMutationResult) {
        let (FileMutationResult::CreateMarkdown { ws, .. }
        | FileMutationResult::CreateFolder { ws, .. }
        | FileMutationResult::Rename { ws, .. }
        | FileMutationResult::DeletePath { ws, .. }) = &result;
        // 结果回来前 workspace 已关闭：丢弃。
        let Some(index) = self.workspace.slot_index(*ws) else {
            return;
        };
        match result {
            FileMutationResult::CreateMarkdown { target, result, .. } => match result {
                Ok(()) => {
                    self.activate_workspace_route(index);
                    self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
                    self.spawn_outline_refresh_tasks(ctx, BTreeSet::from([index]));
                    self.open_file_now(target);
                    self.push_toast(
                        i18n::text(self.app_language, "Created markdown file"),
                        ToastLevel::Success,
                    );
                }
                Err(error) => self.set_active_app_dialog(Some(AppDialog::Message {
                    title: i18n::text(self.app_language, "Create Markdown Failed").to_string(),
                    message: error,
                })),
            },
            FileMutationResult::CreateFolder { result, .. } => match result {
                Ok(()) => {
                    self.spawn_outline_refresh_tasks(ctx, BTreeSet::from([index]));
                    self.push_toast(
                        i18n::text(self.app_language, "Created folder"),
                        ToastLevel::Success,
                    );
                }
                Err(error) => self.set_active_app_dialog(Some(AppDialog::Message {
                    title: i18n::text(self.app_language, "Create Folder Failed").to_string(),
                    message: error,
                })),
            },
            FileMutationResult::Rename {
                old_relative,
                new_relative,
                result,
                ..
            } => match result {
                Ok(()) => {
                    if let Some(document) = self
                        .workspace
                        .slots
                        .get_mut(index)
                        .map(|slot| &mut slot.document)
                        && document.path.as_ref() == Some(&old_relative)
                    {
                        document.path = Some(new_relative.clone());
                    }
                    if let Some(workspace) = self
                        .workspace
                        .slots
                        .get_mut(index)
                        .map(|slot| &mut slot.data)
                        && workspace.selected_file.as_ref() == Some(&old_relative)
                    {
                        workspace.selected_file = Some(new_relative.clone());
                    }
                    self.rename_recent_markdown_path(index, &old_relative, &new_relative);
                    self.spawn_outline_refresh_tasks(ctx, BTreeSet::from([index]));
                    self.push_toast(
                        i18n::text(self.app_language, "Renamed item"),
                        ToastLevel::Success,
                    );
                }
                Err(error) => self.set_active_app_dialog(Some(AppDialog::Message {
                    title: i18n::text(self.app_language, "Rename Failed").to_string(),
                    message: error,
                })),
            },
            FileMutationResult::DeletePath {
                path,
                is_dir,
                result,
                ..
            } => match result {
                Ok(()) => {
                    let mut removed_recent_markdowns = false;
                    let deleted_selected_file = self
                        .workspace
                        .slots
                        .get(index)
                        .map(|slot| &slot.document)
                        .and_then(|document| document.path.as_ref())
                        .is_some_and(|selected| {
                            selected == &path || (is_dir && selected.starts_with(&path))
                        });
                    if deleted_selected_file
                        && let Some(document) = self
                            .workspace
                            .slots
                            .get_mut(index)
                            .map(|slot| &mut slot.document)
                    {
                        *document = DocumentState::default();
                    }
                    if let Some(workspace) = self
                        .workspace
                        .slots
                        .get_mut(index)
                        .map(|slot| &mut slot.data)
                    {
                        if workspace.selected_file.as_ref().is_some_and(|selected| {
                            selected == &path || (is_dir && selected.starts_with(&path))
                        }) {
                            workspace.selected_file = None;
                        }
                        let before = workspace.recent_markdowns.len();
                        workspace.recent_markdowns.retain(|entry| {
                            entry.path != path && (!is_dir || !entry.path.starts_with(&path))
                        });
                        removed_recent_markdowns = workspace.recent_markdowns.len() != before;
                    }
                    if removed_recent_markdowns {
                        self.mark_workspace_store_dirty();
                    }
                    self.spawn_outline_refresh_tasks(ctx, BTreeSet::from([index]));
                    self.push_toast(
                        i18n::text(self.app_language, "Deleted item"),
                        ToastLevel::Success,
                    );
                }
                Err(error) => self.set_active_app_dialog(Some(AppDialog::Message {
                    title: i18n::text(self.app_language, "Delete Failed").to_string(),
                    message: error,
                })),
            },
        }
    }
    /// 写入 input runtime 解析出的 terminal 输入字节。
    fn apply_input_terminal_bytes(
        &mut self,
        ctx: &Self::Context,
        ws: WorkspaceId,
        target: TerminalSurfaceKind,
        agent_slot: AgentSlotId,
        bytes: Vec<u8>,
    ) {
        let Some(workspace_index) = self.workspace.slot_index(ws) else {
            return;
        };
        if bytes.is_empty() {
            return;
        }
        if target == TerminalSurfaceKind::Agent && terminal_agent_input_submit_bytes(&bytes) {
            crate::perf_log::count("app.input_terminal_submitted");
        }
        if target == TerminalSurfaceKind::Agent {
            // The plain agent's prompt line feeds its `ok` check for `gsdv spec` writes.
            let data = &self.workspace.slots[workspace_index].data;
            let found = match &agent_slot {
                AgentSlotId::Main => Some((
                    data.agent_id.clone(),
                    data.agent_kind,
                    data.session_id.clone(),
                )),
                AgentSlotId::Subagent(id) => data
                    .subagents
                    .iter()
                    .find(|agent| &agent.id == id)
                    .map(|agent| {
                        (
                            agent.agent_id.clone(),
                            agent.agent_kind,
                            agent.session_id.clone(),
                        )
                    }),
            };
            if let Some((agent, kind, session)) = found {
                let path = data.path.clone();
                self.workspace
                    .spec_agent_input(&path, &agent, kind, session, &bytes);
            }
        }
        if target != TerminalSurfaceKind::Helix {
            self.spawn_terminal_host_for_workspace(ctx, workspace_index, target);
        }
        let Some(hosts) = self
            .workspace
            .slots
            .get_mut(workspace_index)
            .map(|slot| &mut slot.terminals)
        else {
            return;
        };
        let host = match target {
            TerminalSurfaceKind::Agent => hosts
                .agents
                .get_mut(&agent_slot)
                .and_then(|slot| slot.host.as_mut()),
            TerminalSurfaceKind::Workspace => hosts.workspace.as_mut(),
            TerminalSurfaceKind::Helix => hosts.helix.as_mut(),
        };
        if let Some(host) = host {
            if target == TerminalSurfaceKind::Agent
                && bytes.contains(&0x1b)
                && std::env::var_os("GSDV_AGENT_ESC_DEBUG").is_some()
            {
                eprintln!(
                    "[gsdv][agent-esc][app-event-write] workspace={} slot={:?} target={:?} host={} bytes={:?}",
                    workspace_index,
                    agent_slot,
                    target,
                    host.id(),
                    bytes
                );
            }
            host.write_bytes(&bytes);
        }
    }
    /// Consume shared workspace events, forwarding native UI input to its frontend.
    fn handle_workspace_event(&mut self, ctx: &Self::Context, event: AppEvent) {
        match event {
            AppEvent::LivePanelCommand(id, command) => self.handle_live_panel_command(id, command),
            AppEvent::Nmk(event) => {
                let active = self.active_workspace();
                let visible = self.nmk_view_visible();
                self.workspace.handle(event, active, visible);
            }
            AppEvent::NmkPresentation(event) => self.apply_nmk_presentation(ctx, event),
            AppEvent::WorkspaceStoreSaved(result) => self.workspace_store_saved(result),
            AppEvent::RequestLocalImage { path, gallery } => {
                self.request_local_image(path, gallery);
            }
            AppEvent::LocalImageLoaded { path, result } => {
                self.apply_local_image_loaded(ctx, path, result);
            }
            AppEvent::MemoSaved { ws, error } => {
                if let Some(slot) = self.workspace.slots.iter_mut().find(|slot| slot.id == ws) {
                    slot.memo_error = error;
                }
            }
            AppEvent::WorkspaceOutlineRefreshed {
                ws,
                workspace_path,
                outline,
                selected_file,
            } => {
                let Some(index) = self.workspace.slot_index(ws) else {
                    return;
                };
                let slot = &mut self.workspace.slots[index];
                let again = slot.outline_refresh == RefreshState::RunningAgain;
                slot.outline_refresh = RefreshState::Idle;
                let current = &mut slot.data;
                // 切换目录后 id 不变，旧 root 的结果按路径丢弃。
                if current.path == workspace_path {
                    current.outline = outline;
                    // 后台刷新带回的是派发时的快照（缺省时补第一个 Markdown）。期间用户打开的文件更新：
                    // 只在仍未选择时补默认值，否则过期快照会盖掉新路径，外部改写后文档不再重载。
                    if current.selected_file.is_none() {
                        current.selected_file = selected_file;
                    }
                    // TUI 只在标脏后出帧：外部增删文件后列表不能等到下一次按键才更新。
                    self.mark_render_dirty();
                }
                self.sync_fs_watches();
                if again {
                    self.spawn_outline_refresh_tasks(ctx, BTreeSet::from([index]));
                }
            }
            AppEvent::WorkflowTreeLoaded {
                requirements,
                repos,
                graph,
                origin_heads,
                spec_branches,
                sources,
                notices,
                ws,
                workspace_path,
                scanned_sub_workflows,
                result,
            } => {
                let Some(index) = self.workspace.slot_index(ws) else {
                    return;
                };
                if self.workflow_request_identity_matches(index, &workspace_path) {
                    self.install_nmk_requirements(
                        &workspace_path,
                        requirements,
                        crate::workspace::nmk::SpecFacts {
                            repos: repos.clone(),
                            graph,
                            origin_heads,
                            loaded: true,
                            spec_branches,
                        },
                    );
                }
                self.apply_workflow_tree_loaded(
                    ctx,
                    index,
                    workspace_path,
                    WorkflowLoadOutcome {
                        scanned: scanned_sub_workflows,
                        repos,
                        sources,
                        notices,
                    },
                    result,
                );
                self.mark_render_dirty();
            }
            AppEvent::SpecCheckoutCommitted {
                ws,
                workspace_path,
                result,
            } => {
                let Some(index) = self.workspace.slot_index(ws) else {
                    return;
                };
                self.apply_spec_checkout_committed(ctx, index, workspace_path, result);
            }
            AppEvent::WorkspaceAddPrepared { result } => {
                self.apply_workspace_add_result(ctx, result);
            }
            AppEvent::WorkspaceDirectoryChangePrepared { result } => {
                self.apply_workspace_directory_change_result(ctx, result);
            }
            AppEvent::ExtraToolsScanned {
                workspace_path,
                result,
            } => {
                self.apply_extra_tools_scan_result(ctx, workspace_path, result);
            }
            AppEvent::ExtraToolValueLoaded { key, result } => {
                self.apply_extra_tool_value_result(ctx, key, result);
            }
            AppEvent::ExtraToolActionFinished {
                key,
                action,
                result,
            } => {
                self.apply_extra_tool_action_result(ctx, key, action, result);
            }
            AppEvent::ExtraToolActionRequested { key, action } => {
                self.start_extra_tool_action(ctx, key, action);
            }
            AppEvent::ExtraToolInterruptRequested { key } => {
                self.interrupt_extra_tool_action(ctx, key);
            }
            AppEvent::DocumentSaved {
                ws,
                path,
                text,
                result,
                diff_history_error,
            } => {
                if let Some(document) = self
                    .workspace
                    .slots
                    .iter_mut()
                    .find(|slot| slot.id == ws)
                    .map(|slot| &mut slot.document)
                    && document.path.as_ref() == Some(&path)
                {
                    match result {
                        Ok(()) => {
                            if let Some(index) = self.workspace.slot_index(ws) {
                                self.commit_spec_checkout_after_save(index, &path);
                            }
                            let Some(document) = self
                                .workspace
                                .slots
                                .iter_mut()
                                .find(|slot| slot.id == ws)
                                .map(|slot| &mut slot.document)
                            else {
                                return;
                            };
                            if document.text == text {
                                document.saved_text = text;
                            }
                            document.invalidate_dirty();
                            document.save_error = None;
                            if let Some(error) = diff_history_error {
                                self.push_toast(
                                    format!("Saved markdown; diff history failed: {error}"),
                                    ToastLevel::Warning,
                                );
                            } else {
                                self.push_toast(
                                    i18n::text(self.app_language, "Saved markdown file"),
                                    ToastLevel::Success,
                                );
                            }
                        }
                        Err(error) => {
                            document.save_error = Some(error);
                            self.push_toast(
                                i18n::text(self.app_language, "Save failed"),
                                ToastLevel::Error,
                            );
                        }
                    }
                }
            }
            AppEvent::WorkflowStepSaved {
                ws,
                workspace_path,
                target,
                result,
            } => {
                let Some(index) = self.workspace.slot_index(ws) else {
                    return;
                };
                self.apply_workflow_step_saved(ctx, index, workspace_path, target, result);
            }
            AppEvent::WorkflowMutationFinished {
                ws,
                workspace_path,
                request,
                result,
            } => {
                let Some(index) = self.workspace.slot_index(ws) else {
                    return;
                };
                self.apply_workflow_mutation_finished(ctx, index, workspace_path, request, result);
            }
            AppEvent::WorkflowAgentSidecarSaved {
                workspace_path,
                sidecar_path,
                revision,
                result,
            } => {
                let final_result = self.finish_workflow_agent_sidecar_save(
                    workspace_path,
                    sidecar_path.clone(),
                    revision,
                );
                if final_result && let Err(error) = result {
                    self.push_toast(
                        format!(
                            "Workflow Agent save failed: {}: {error}",
                            sidecar_path.display()
                        ),
                        ToastLevel::Error,
                    );
                } else if final_result {
                    self.request_app_repaint();
                }
            }
            AppEvent::MarkdownDiffPromptBuilt { result } => match result {
                Ok(text) if text.trim().is_empty() => {
                    self.push_toast(
                        i18n::text(self.app_language, "No recent Markdown diffs"),
                        ToastLevel::Warning,
                    );
                }
                Ok(text) => {
                    if self.copy_to_clipboard_and_paste_to_agent(ctx, &text) {
                        self.push_toast(
                            i18n::text(self.app_language, "Markdown diffs pasted to Agent"),
                            ToastLevel::Success,
                        );
                    } else {
                        self.push_toast(
                            i18n::text(self.app_language, "Agent not ready; Markdown diffs copied"),
                            ToastLevel::Warning,
                        );
                    }
                }
                Err(error) => {
                    self.push_toast(
                        format!("Markdown diff paste failed: {error}"),
                        ToastLevel::Error,
                    );
                }
            },
            AppEvent::FileMutationFinished(result) => {
                self.apply_file_mutation_result(ctx, result);
            }
            AppEvent::WorkspaceCloseSidecarsDeleted { ws, result } => {
                self.apply_workspace_close_sidecar_result(ctx, ws, result);
            }
            AppEvent::TerminalHostSpawned { key, result } => {
                let spawned = result.is_ok();
                if let Some(slot) = self
                    .workspace
                    .slots
                    .iter_mut()
                    .find(|slot| slot.id == key.ws)
                {
                    slot.terminal_spawns.remove(&key);
                }
                let bootstrap_key = key.clone();
                self.apply_terminal_spawn_result(key, result);
                if spawned {
                    self.submit_workflow_agent_bootstrap(&bootstrap_key);
                    self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
                }
            }
            AppEvent::AgentStopRequested { ws, agent_slot } => {
                let Some(index) = self.workspace.slot_index(ws) else {
                    return;
                };
                self.stop_agent_slot(index, agent_slot);
                self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
            }
            AppEvent::AgentStartRequested { ws, agent_slot } => {
                let Some(index) = self.workspace.slot_index(ws) else {
                    return;
                };
                self.start_agent_slot(ctx, index, agent_slot);
                self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
            }
            AppEvent::TerminalRuntime(event) => {
                let terminal_id = event.id;
                self.apply_terminal_runtime_event(ctx, event);
                self.submit_workflow_agent_bootstrap_for_terminal(terminal_id);
            }
            AppEvent::TerminalFileHelixSpecBuilt { ws, spec } => {
                if ws == self.active_workspace_id() {
                    self.open_terminal_file_helix_drawer(ctx, spec);
                }
            }
            AppEvent::TerminalOutputPathClassified {
                ws,
                click,
                helix_work_dir,
                origin,
            } => {
                if ws == self.active_workspace_id() {
                    // TUI consumes its classified clicks in TuiLoop so it can update the directory selection.
                    if matches!(origin, TerminalOutputClickOrigin::Gui) {
                        self.apply_classified_terminal_output_click(ctx, click, helix_work_dir);
                    }
                }
            }
            AppEvent::HelixBinaryChecked { available } => {
                self.helix_binary_check_in_flight = false;
                self.helix_binary_available = available;
                if available {
                    if let Some(request) = self.pending_helix_open_request.take() {
                        self.open_checked_helix_request(ctx, request);
                    }
                } else {
                    self.pending_helix_open_request = None;
                    self.push_toast(
                        i18n::text(self.app_language, "Helix executable `hx` was not found"),
                        ToastLevel::Warning,
                    );
                }
            }
            AppEvent::RevealPathFinished { result } => {
                if let Err(error) = result {
                    self.set_active_app_dialog(Some(AppDialog::Message {
                        title: i18n::text(self.app_language, "Reveal Failed").to_string(),
                        message: error,
                    }));
                }
            }
            AppEvent::RemoteServerStarted {
                generation,
                address,
            } => {
                self.apply_remote_server_started(generation, address);
            }
            AppEvent::RemoteServerFailed { generation, error } => {
                self.apply_remote_server_failed(generation, error);
            }
            AppEvent::RemoteApiRequest(envelope) => {
                self.handle_remote_api_envelope(ctx, envelope);
            }
            AppEvent::RemoteAgentOutputClosed { target, session_id } => {
                self.apply_remote_agent_output_closed(target, session_id);
            }
            AppEvent::FsWatch(event) => {
                self.apply_fs_watch_event(event);
            }
            AppEvent::Notification(line) => {
                self.push_notification_line(line);
            }
            AppEvent::SelectSpotlightAgent {
                workspace,
                slot,
                action,
            } => {
                if self.router.current().spotlight
                    && let Some(index) = self
                        .workspace
                        .slots
                        .iter()
                        .map(|slot| &slot.data)
                        .position(|ws| ws.path == workspace)
                {
                    self.prepare_spotlight_workspace(index, slot);
                    if let Some(action) = action {
                        self.handle_agent_tab_action(ctx, action);
                    }
                }
            }
            AppEvent::SetSpotlightRank(enabled) => self.set_spotlight_rank_mode(enabled),
            AppEvent::SetSpotlight(true) => self.enter_spotlight_mode(ctx),
            AppEvent::SetSpotlight(false) => self.exit_spotlight_mode(ctx),
            AppEvent::CloseOverlay(id) => self.close_overlay(id),
            AppEvent::MoveImageGallery(id, delta) => {
                if self.top_input_layer() == Some((id, LayerKind::ImageGallery)) {
                    self.move_image_gallery(id, delta);
                }
            }
            AppEvent::NavigateHistory { forward } => {
                // 输入从快照异步送达。若这时弹层刚打开，侧键不能切走它背后的页面。
                if self.top_input_layer().is_none() {
                    let was_spotlight = self.router.current().spotlight;
                    self.navigate_history(forward);
                    if was_spotlight != self.router.current().spotlight {
                        self.sync_spotlight_theme(ctx);
                    }
                }
            }
            AppEvent::ToggleWorkspaceFocusFilter => self.toggle_workspace_focus_filter(),
            AppEvent::InputTerminalBytes {
                ws,
                target,
                agent_slot,
                bytes,
            } => {
                self.apply_input_terminal_bytes(ctx, ws, target, agent_slot, bytes);
            }
            AppEvent::PomodoroInputDetected => {
                self.process_pomodoro_input_detected(ctx);
            }
            AppEvent::ProcessPendingSettingsSideEffects => {
                self.process_pending_settings_side_effects(ctx);
            }
            AppEvent::ProcessPendingMemoSaves => {
                self.process_pending_memo_saves(ctx);
            }
            AppEvent::ProcessFsWatchDirty => {
                self.process_fs_watch_dirty(ctx);
            }
            AppEvent::FinishPendingAgentThemeRestarts => {
                self.finish_pending_agent_theme_restarts(ctx);
            }
            AppEvent::SyncTerminalEventRepaintFlags => {
                self.sync_terminal_event_repaint_flags();
            }
            AppEvent::ProcessAgentBusyWatchdogs => {
                self.process_agent_busy_watchdogs(ctx);
            }
            AppEvent::StartPomodoroRest => {
                if self.runtime_settings.pomodoro_enabled {
                    self.pomodoro.start_resting(Instant::now());
                    self.sync_pomodoro_overlay();
                    self.request_app_repaint();
                }
            }
            AppEvent::StartPomodoroWork => {
                if self.runtime_settings.pomodoro_enabled {
                    self.pomodoro.start_working(Instant::now());
                    self.sync_pomodoro_overlay();
                    self.request_app_repaint();
                }
            }
            AppEvent::ProcessPomodoroState => {
                self.process_pomodoro_state(ctx);
            }
            AppEvent::ProcessExtraTools => {
                self.process_extra_tools(ctx);
            }
            AppEvent::ShowToast(message, level) => {
                self.push_global_layer(AppLayer::Toast(Toast {
                    message,
                    level,
                    created_at: Instant::now(),
                }));
                self.request_app_repaint();
            }
            AppEvent::ExpireToast(id) => {
                if self.overlays.remove(id).is_some() {
                    self.request_app_repaint();
                }
            }
            AppEvent::ExternalHook(event) => {
                self.handle_external_hook(ctx, event);
            }
            AppEvent::LivePanelFit(fit) => {
                self.panel_modal_fit = fit;
                self.sync_live_panel_overlay();
            }
            AppEvent::Panel(event) => self.handle_panel_event(event),
        }
    }
}
impl<H: WorkspaceHost> DispatchActions for H {}
