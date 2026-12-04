//! AppEvent 唯一队列和事件处理。
//!
//! 本模块是 UI 状态变更的核心通道：只能 drain `AppEvent`、修改内存
//! 中的渲染状态，或者派发后台任务；不能在这里做阻塞 IO 或长计算。

use super::*;

/// 每批消费 AppEvent 的时间上限；有帧要画时会更早停下。
const APP_EVENT_BUDGET: Duration = Duration::from_millis(200);

/// 把 uiloop 的批次接到 `GsdvGuiApp`：GUI 与 TUI 共用的 AppEvent 消费入口。
///
/// - `batch_start`：把本批到期信号转成 AppEvent，本批内即被消费。
/// - `handle`：唯一的 UI 状态修改入口。
pub(super) struct AppEventHandler<'a> {
    pub(super) app: &'a mut GsdvGuiApp,
    pub(super) ctx: &'a egui::Context,
}

impl uiloop::Handler<AppEvent> for AppEventHandler<'_> {
    fn handle(&mut self, event: AppEvent, _loop_ctx: &mut uiloop::Ctx<'_, AppEvent>) {
        crate::gui::perf_log::count("app.drain_event");
        self.app.handle_app_event(self.ctx, event);
    }

    fn batch_start(&mut self, _loop_ctx: &mut uiloop::Ctx<'_, AppEvent>) {
        self.app.enqueue_workspace_action_visibility(self.ctx);
        self.app.enqueue_update_events(self.ctx);
        if self.app.layer_id(LayerKind::Pomodoro).is_some()
            && self.app.pomodoro.last_animation_at.elapsed() >= POMODORO_ANIMATION_FRAME
        {
            self.app.queue_app_event(AppEvent::AdvancePomodoroAnimation);
        }
    }

    /// 登记下一个业务截止时间：窗口隐藏（只跑 logic）时也能按时醒来。
    fn batch_end(&mut self, loop_ctx: &mut uiloop::Ctx<'_, AppEvent>) {
        // The route may have changed while Alt stayed held during this batch.
        self.app.enqueue_workspace_action_visibility(self.ctx);
        if let Some(delay) = self.app.next_update_delay() {
            loop_ctx.wake_after(delay);
        }
    }
}

impl GsdvGuiApp {
    /// 事件总控入口，只允许通过唯一队列修改跨组件 UI 状态。
    ///
    /// 帧已到点：只消费已排队事件（预算 `min(200ms, 帧间隔)`）。
    /// 帧没到点（eframe 被输入或 egui 自己的重绘请求提前唤醒）：一边等帧时间一边
    /// 消费事件，代替 sleep，保证完整绘制不超过配置的 FPS。
    pub(super) fn process_update_events(&mut self, ctx: &egui::Context) {
        if ctx.current_pass_index() > 0 {
            // multipass 后续遍只为重新布局：不发输入、不等帧、不消费事件。
            return;
        }
        crate::gui::perf_log::count("app.process_update_events");
        let started_at = Instant::now();

        // 到期检查（enqueue_update_events）在事件循环的 batch_start 里执行。
        self.send_input_runtime_request(ctx);
        let Some(mut event_loop) = self.event_loop.take() else {
            return;
        };
        event_loop.set_config(self.event_loop_config());
        let frames = self.event_frames.clone();
        // 本帧马上就要完整绘制：handler 的渲染请求由这一帧满足，不再额外请求下一帧。
        self.rendering_frame = true;
        let frame = frames.begin_ui(
            &mut event_loop,
            ctx,
            &mut AppEventHandler { app: self, ctx },
        );
        self.rendering_frame = false;
        self.event_loop = Some(event_loop);
        if let Some(frame) = &frame {
            self.last_paint_gate_wait = frame.waited;
        }
        if let Some(frame) = frame
            && !frame.waited.is_zero()
        {
            crate::gui::perf_log::count("app.paint_gate_wait");
            crate::gui::perf_log::duration_us("app.paint_gate_wait_us", frame.waited);
        }
        crate::gui::perf_log::duration_us("app.process_update_events_us", started_at.elapsed());
    }

    /// `App::logic`：每帧开始重置帧内输入标记，然后不等待地消费已排队事件。
    ///
    /// 输入标记必须在消费前重置：事件处理（例如快捷键）会在这里重新设置它们，
    /// 随后的绘制读取。窗口隐藏时 eframe 只调这里，状态照样推进。
    pub(super) fn process_logic_events(&mut self, ctx: &egui::Context) {
        if ctx.current_pass_index() == 0 {
            self.suppress_default_agent_input = false;
            self.suppress_editor_input = false;
        }
        let Some(mut event_loop) = self.event_loop.take() else {
            return;
        };
        event_loop.set_config(self.event_loop_config());
        let frames = self.event_frames.clone();
        // 可见时紧接着绘制；隐藏时没有可画的，渲染请求都不需要额外唤醒。
        self.rendering_frame = true;
        frames.logic(&mut event_loop, &mut AppEventHandler { app: self, ctx });
        self.rendering_frame = false;
        self.event_loop = Some(event_loop);
    }

    /// 事件循环参数：帧率上限取运行时设置，事件预算固定。
    pub(super) fn event_loop_config(&self) -> uiloop::Config {
        let max_frame_rate = self
            .runtime_settings
            .max_frame_rate
            .clamp(data::MIN_MAX_FRAME_RATE, data::MAX_MAX_FRAME_RATE);
        uiloop::Config {
            event_budget: APP_EVENT_BUDGET,
            max_frame_rate: u32::from(max_frame_rate),
        }
    }

    /// 把本帧到期信号转换成 AppEvent，避免 update 分散消费多路状态。
    ///
    /// 这里只允许做轻量到期判断和事件入队。
    /// 不能在这里直接改业务状态，也不能 drain 子系统队列。
    pub(super) fn enqueue_update_events(&self, ctx: &egui::Context) {
        if self.has_pending_settings_side_effects() {
            self.queue_app_event(AppEvent::ProcessPendingSettingsSideEffects);
        }
        if !self.pending_reviewer_loads.is_empty() {
            self.queue_app_event(AppEvent::ProcessPendingReviewerLoads);
        }
        if !self.pending_markdown_reparse.is_empty() {
            self.queue_app_event(AppEvent::ProcessPendingMarkdownReparse);
        }
        if !self.pending_markdown_outline_collapse.is_empty() {
            self.queue_app_event(AppEvent::ProcessPendingMarkdownOutlineCollapse);
        }
        if !self.pending_memo_saves.is_empty() {
            self.queue_app_event(AppEvent::ProcessPendingMemoSaves);
        }
        if self.pending_input_repaint {
            self.queue_app_event(AppEvent::ProcessPendingInputRepaint);
        }
        if self.screenshot_request_poll_due() {
            self.queue_app_event(AppEvent::HandleScreenshotRequestFile);
        }
        if self
            .next_fs_watch_dirty_delay()
            .is_some_and(|delay| delay.is_zero())
        {
            self.queue_app_event(AppEvent::ProcessFsWatchDirty);
        }
        if self
            .next_pending_agent_theme_restart_delay()
            .is_some_and(|delay| delay.is_zero())
        {
            self.queue_app_event(AppEvent::FinishPendingAgentThemeRestarts);
        }
        if self
            .next_agent_busy_watchdog_delay()
            .is_some_and(|delay| delay.is_zero())
        {
            self.queue_app_event(AppEvent::ProcessAgentBusyWatchdogs);
        }
        if self.pomodoro_state_event_due() {
            self.queue_app_event(AppEvent::ProcessPomodoroState);
        }
        if self.extra_tools_event_due() {
            self.queue_app_event(AppEvent::ProcessExtraTools);
        }
        let now = Instant::now();
        for (id, _) in self.toasts().take_while(|(_, toast)| {
            now.duration_since(toast.created_at) >= app_notifications::TOAST_LIFETIME
        }) {
            self.queue_app_event(AppEvent::ExpireToast(id));
        }
    }

    /// 投递 AppEvent，是跨线程/跨模块请求 UI 状态变化的唯一入口。
    ///
    /// channel 关闭只会发生在 app 退出阶段，丢弃错误即可。
    /// 入队后由 sender 的 waker 唤醒 UI，避免 render/handler 后半段产生的事件滞留。
    pub(super) fn queue_app_event(&self, event: AppEvent) {
        crate::gui::perf_log::count("app.queue_event");
        let _ = self.app_event_tx.send(event);
    }

    /// 将本帧 egui 原生输入快照交给 input runtime 解析。
    pub(super) fn send_input_runtime_request(&self, ctx: &egui::Context) {
        let input = ctx.input(Clone::clone);
        if input.events.is_empty() {
            return;
        }
        let Some(request) = self.input_runtime_request(ctx, input) else {
            return;
        };
        let _ = self.input_runtime_tx.send(request);
    }

    /// 构建 input runtime 所需的只读 UI 状态快照。
    pub(super) fn input_runtime_request(
        &self,
        ctx: &egui::Context,
        mut input: egui::InputState,
    ) -> Option<InputRuntimeRequest> {
        let workspace = self.current_workspace();
        let nmk_mode = workspace.is_some_and(|workspace| workspace.nmk.enabled)
            && !self.router.current().spotlight;
        let input_layer = self.top_input_layer();
        if workspace.is_none() && input_layer.is_none() {
            return None;
        }
        let layer_kind = input_layer.map(|(_, kind)| kind);
        if matches!(
            layer_kind,
            Some(LayerKind::App | LayerKind::Quick | LayerKind::Reviewer)
        ) && input.key_pressed(egui::Key::Escape)
            && egui::Popup::is_any_open(ctx)
        {
            // The open picker receives the original egui event when painted. Keep this Escape
            // out of the app snapshot so the drain cannot unmount its parent form first.
            input.events.retain(|event| {
                !matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        ..
                    }
                )
            });
        }
        let app_dialog = match layer_kind.and_then(|kind| self.layer(kind)) {
            Some(AppLayer::App(dialog)) => Some(dialog),
            _ => None,
        };
        let active_workspace = self.active_workspace();
        let wants_keyboard_input = ctx.egui_wants_keyboard_input();
        let workflow_quick_dialog_open = matches!(app_dialog, Some(AppDialog::WorkflowQuickModal));
        let agent_translation_dialog_open = matches!(
            app_dialog,
            Some(AppDialog::Message { title, .. }) if title.starts_with("Agent Input Translation")
        );
        let route = self.router.current().route;
        let outline_visible =
            workspace.is_some() && !nmk_mode && !self.app_fullscreen && route == Route::Workspace;
        let recent_markdown_dialog_open =
            matches!(app_dialog, Some(AppDialog::RecentMarkdownOutline { .. }));
        let recent_agent_helix_targets_dialog_open =
            matches!(app_dialog, Some(AppDialog::RecentAgentHelixTargets));
        let center_mode = self.router.current().center_mode();
        let keyboard_layer_can_close_with_escape = self.keyboard_layer_can_close_with_escape();
        let in_reviewer_route = route == Route::Reviewer;
        let helix_shortcut_allowed =
            self.helix_shortcut_allowed(in_reviewer_route, wants_keyboard_input);
        let mut terminal_input_target = match layer_kind {
            Some(LayerKind::Terminal) => Some(TerminalSurfaceKind::Workspace),
            None if !nmk_mode => {
                workspace.and_then(|ws| default_terminal_input_target(ws, false, false))
            }
            _ => None,
        };
        let focused_agent_slot = self.focused_agent_slot(active_workspace);
        if terminal_input_target == Some(TerminalSurfaceKind::Agent) {
            let agent_can_receive_input = focused_agent_slot
                .as_ref()
                .is_some_and(|slot| !self.agent_slot_manually_stopped(active_workspace, slot));
            if !agent_can_receive_input {
                terminal_input_target = None;
            }
        }
        let terminal_surface_owns_input = terminal_input_target.is_some();
        let active_agent_slot = focused_agent_slot.unwrap_or_else(|| self.active_agent_slot());
        let terminal_kitty_keyboard_protocol = terminal_input_target.is_some_and(|target| {
            self.terminal_input_kitty_keyboard_protocol(
                active_workspace,
                target,
                &active_agent_slot,
            )
        });
        let active_agent_busy = self.agent_slot_activity(active_workspace, &active_agent_slot)
            == WorkspaceActivity::Busy;
        Some(InputRuntimeRequest {
            nmk_mode,
            input,
            wants_keyboard_input,
            active_workspace,
            active_agent_slot,
            active_agent_busy,
            route,
            center_mode,
            app_fullscreen: self.app_fullscreen,
            input_layer,
            workflow_quick_dialog_open,
            agent_translation_dialog_open,
            outline_visible,
            recent_markdown_dialog_open,
            recent_agent_helix_targets_dialog_open,
            keyboard_layer_can_close_with_escape,
            outline_tree_rect: self
                .outline_tree_rects
                .get(active_workspace)
                .copied()
                .flatten(),
            helix_shortcut_allowed,
            selected_reviewer_diff_row: self.selected_reviewer_diff_row_for_keyboard(),
            live_panel: (!nmk_mode && route == Route::Workspace
                || layer_kind == Some(LayerKind::LivePanel))
            .then(|| self.live_panel_key_context(wants_keyboard_input))
            .flatten(),
            terminal_input_target,
            terminal_surface_owns_input,
            terminal_kitty_keyboard_protocol,
            repaint_ctx: ctx.clone(),
            repaint_controller: self.repaint_controller.clone(),
            pomodoro_enabled: self.runtime_settings.pomodoro_enabled,
            pomodoro_phase: self.pomodoro.phase,
        })
    }

    /// 判断是否存在 settings 保存副作用。
    pub(super) fn has_pending_settings_side_effects(&self) -> bool {
        self.pending_runtime_settings_save
            || self.pending_language_settings_save
            || self.pending_font_settings_save
            || self.pending_network_settings_save
            || self.pending_remote_server_restart
            || self.pending_default_agent_kind_save
    }

    /// 查询 input runtime 默认 terminal 目标的 kitty 协议状态。
    fn terminal_input_kitty_keyboard_protocol(
        &self,
        workspace_index: usize,
        target: TerminalSurfaceKind,
        agent_slot: &AgentSlotId,
    ) -> bool {
        let Some(hosts) = self.terminal_hosts.get(workspace_index) else {
            return false;
        };
        let host = match target {
            TerminalSurfaceKind::Agent => hosts
                .agents
                .get(agent_slot)
                .and_then(|slot| slot.host.as_ref()),
            TerminalSurfaceKind::Workspace => hosts.workspace.as_ref(),
            TerminalSurfaceKind::Helix => hosts.helix.as_ref(),
        };
        // 触发条件：input runtime 在绘制路径之外补发 terminal 输入。
        // 不能默认旧协议：Codex working 时已可能启用 kitty 增强键盘。
        // 防止回归：事件队列先写裸 Esc，破坏后续 CSI-u 解析。
        host.is_some_and(GuiTerminalHost::kitty_keyboard_protocol_enabled)
    }

    /// 判断截图请求文件轮询是否到期。
    pub(super) fn screenshot_request_poll_due(&self) -> bool {
        self.screenshot_request_poll_enabled
            && !self.screenshot_request_read_in_flight
            && self.last_screenshot_request_poll.elapsed() >= SCREENSHOT_REQUEST_POLL_INTERVAL
    }

    /// 根据当前前台 route 开关 terminal 事件 repaint。
    pub(super) fn sync_terminal_event_repaint_flags(&mut self) {
        let active_workspace = self.active_workspace();
        let workspace_terminal_open = self.workspace_terminal_drawer_is_open();
        let reviewer_helix_open = self.reviewer_helix_drawer_is_open();
        for (index, hosts) in self.terminal_hosts.iter_mut().enumerate() {
            let is_active = index == active_workspace;
            for agent in hosts.agents.values() {
                if let Some(host) = agent.host.as_ref() {
                    host.set_runtime_theme_mode(self.theme_mode);
                    // 触发条件：subagent 可能隐藏在别的 slot 或 workspace 后。
                    // 不能关掉事件唤醒：隐藏输出也要推动状态流消费。
                    // 防止回归：Agent 输出要等无关 UI 输入后才被处理。
                    host.set_event_repaint_enabled(true);
                }
            }
            if let Some(host) = hosts.workspace.as_ref() {
                host.set_runtime_theme_mode(self.theme_mode);
                host.set_event_repaint_enabled(is_active && workspace_terminal_open);
            }
            if let Some(host) = hosts.helix.as_ref() {
                host.set_runtime_theme_mode(self.theme_mode);
                host.set_event_repaint_enabled(is_active && reviewer_helix_open);
            }
        }
    }

    /// 应用 terminal runtime 的粗粒度 UI 通知。
    ///
    /// 原始 PTY event 已由 terminal 自有 runtime 处理完成；这里不能
    /// 再 drain terminal 内部队列，只能更新 app 级轻量状态。
    pub(super) fn apply_terminal_runtime_event(
        &mut self,
        ctx: &egui::Context,
        event: TerminalRuntimeEvent,
    ) {
        crate::gui::perf_log::count(terminal_runtime_app_event_label(event.kind));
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
        if crate::gui::perf_log::enabled() {
            if self.terminal_runtime_event_visible(event.id) {
                crate::gui::perf_log::count("app.terminal_runtime.visible");
            } else {
                crate::gui::perf_log::count("app.terminal_runtime.hidden");
            }
        }
        self.request_app_repaint();
    }

    /// 判断 terminal runtime 事件是否来自当前可见 terminal surface。
    pub(super) fn terminal_runtime_event_visible(&self, terminal_id: u64) -> bool {
        let Some(workspace) = self.current_workspace() else {
            return false;
        };
        if self.router.current().route == Route::Workspace
            && matches!(
                self.router.current().center_mode(),
                CenterMode::Agent | CenterMode::Terminal
            )
            && self
                .agent_terminal_slot_by_id(terminal_id)
                .is_some_and(|(index, slot)| {
                    index == self.active_workspace()
                        && workspace.agent_rows.iter().any(|row| {
                            !row.collapsed
                                && row.columns.iter().any(|column| {
                                    !column.collapsed
                                        && AgentSlotId::from_column_slot(&column.active_slot)
                                            == slot
                                })
                        })
                })
        {
            return true;
        }
        if self.workspace_terminal_drawer_is_open()
            && self
                .terminal_hosts
                .get(self.active_workspace())
                .and_then(|hosts| hosts.workspace.as_ref())
                .is_some_and(|host| host.id() == terminal_id)
        {
            return true;
        }
        self.reviewer_helix_drawer_is_open()
            && self
                .terminal_hosts
                .get(self.active_workspace())
                .and_then(|hosts| hosts.helix.as_ref())
                .is_some_and(|host| host.id() == terminal_id)
    }

    /// 记录指定 terminal 的 Agent 输出，用于 busy watchdog。
    pub(super) fn record_agent_terminal_output(&mut self, terminal_id: u64) {
        let now = Instant::now();
        let Some((index, slot)) = self.agent_terminal_slot_by_id(terminal_id) else {
            return;
        };
        if let Some(states) = self.agent_busy_watchdogs.get_mut(index) {
            states.entry(slot).or_default().record_output(now);
        }
    }

    /// 查找 terminal id 对应的 Agent slot。
    pub(super) fn agent_terminal_slot_by_id(
        &self,
        terminal_id: u64,
    ) -> Option<(usize, AgentSlotId)> {
        for (index, hosts) in self.terminal_hosts.iter().enumerate() {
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
    pub(super) fn process_agent_busy_watchdogs(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let delay = agent_busy_auto_go_delay(&self.runtime_settings);
        let mut sends = Vec::new();
        let workspace_count = self.workspaces.len().min(self.agent_busy_watchdogs.len());

        for index in 0..workspace_count {
            let slots = agent_slots_for_workspace(&self.workspaces[index]);
            for slot in slots {
                let is_busy = self.agent_slot_activity(index, &slot) == WorkspaceActivity::Busy;
                let Some(states) = self.agent_busy_watchdogs.get_mut(index) else {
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
                .terminal_hosts
                .get_mut(index)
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
    pub(super) fn process_pomodoro_state(&mut self, ctx: &egui::Context) {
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
    pub(super) fn process_pomodoro_input_detected(&mut self, ctx: &egui::Context) {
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

    /// Schedules another update when lightweight event handling used its slice.
    pub(super) fn event_budget_spent(
        &mut self,
        ctx: &egui::Context,
        started_at: Instant,
        budget: Duration,
    ) -> bool {
        if started_at.elapsed() < budget {
            return false;
        }
        self.request_app_repaint();
        true
    }

    /// 在当前帧预算内只负责取事件和调度消费。
    ///
    /// 这里不能直接做业务判断、IO、扫描或同步等待。
    /// 触发界面变化的 producer 必须先投 AppEvent。
    /// 每消费一个事件就检查预算，避免长队列独占 UI 线程。
    pub(super) fn drain_app_events(
        &mut self,
        ctx: &egui::Context,
        started_at: Instant,
        budget: Duration,
    ) {
        let Some(mut event_loop) = self.event_loop.take() else {
            return;
        };
        let remaining = budget.saturating_sub(started_at.elapsed());
        let handled = event_loop.drain(&mut AppEventHandler { app: self, ctx }, remaining);
        let budget_exhausted = handled > 0 && started_at.elapsed() >= budget;
        self.event_loop = Some(event_loop);
        if budget_exhausted {
            // 预算用完时队列里可能还有事件：保证还有下一次 update。
            self.request_app_repaint();
        }
    }

    /// 消费单个 AppEvent，只允许轻量改状态或派发后台任务。
    ///
    /// 禁止在这里做阻塞 IO、重 CPU、递归扫描或等待后台结果。
    /// 需要慢操作时只能 spawn，完成后再投递新的 AppEvent。
    /// 这里的 match 是业务路由边界，不是第二套事件循环。
    pub(super) fn handle_app_event(&mut self, ctx: &egui::Context, event: AppEvent) {
        match event {
            AppEvent::NmkMode(path, enabled) => self.set_nmk_mode(ctx, &path, enabled),
            AppEvent::NmkAgentAction(path, id, action) => {
                self.apply_nmk_agent_action(&path, &id, action);
            }
            AppEvent::NmkWorkspaceModels(path, models) => {
                self.apply_nmk_workspace_models(&path, models);
            }
            AppEvent::NmkAgentDirectoryValidated(path, id, helix, generation, result) => {
                self.nmk_directory_validated(&path, &id, helix, generation, result);
            }
            AppEvent::NmkSocketReady => {
                self.nmk_socket_ready = true;
                self.start_nmk_guards();
                self.enter_nmk_workspace();
            }
            AppEvent::NmkCanvas(path, action) => self.nmk_canvas_action(&path, action),
            AppEvent::NmkClose(path, id, kind) => self.nmk_close(&path, &id, kind),
            AppEvent::NmkTerminalSpawned(path, id, generation, result) => {
                self.nmk_terminal_spawned(&path, &id, generation, result)
            }
            AppEvent::NmkSessionProvider(path, id, generation, found, configured) => {
                self.nmk_session_provider(&path, &id, generation, &found, &configured)
            }
            AppEvent::NmkTerminalEvent(path, id, generation, event) => {
                if event.kind == TerminalRuntimeEventKind::StateChanged {
                    self.nmk_terminal_changed(&path, &id, generation);
                }
            }
            AppEvent::NmkTerminalError(path, id, generation, error) => {
                self.nmk_terminal_error(&path, &id, generation, error)
            }
            AppEvent::NmkFlush(path, agent) => self.nmk_flush(&path, &agent),
            AppEvent::NmkDelivered(path, agent, generation, entries, result) => {
                self.nmk_delivered(&path, &agent, generation, entries, result)
            }
            AppEvent::NmkTick(report) => self.nmk_tick(report),
            AppEvent::NmkWorktreeReady(path, worker, result) => {
                self.nmk_worktree_ready(&path, &worker, result)
            }
            AppEvent::NmkMerged(path, job, result) => self.nmk_merged(&path, job, result),
            AppEvent::NmkGitChecked(path, checked) => self.nmk_git_checked(&path, *checked),
            AppEvent::NmkMigrationCleaned(path, outcome) => self.nmk_migration_cleaned(&path, outcome),
            AppEvent::NmkTrunkProbed(path, probe) => self.nmk_trunk_probed(&path, probe),
            AppEvent::NmkResultChecked(check) => self.nmk_result_checked(*check),
            AppEvent::NmkSubmitChecked(check) => self.nmk_submit_checked(*check),
            AppEvent::NmkAudited(path, actor, findings) => self.nmk_audited(&path, &actor, findings),
            AppEvent::NmkDiscardDraft(path, actor, id) => self.nmk_discard_clicked(&path, &actor, id),
            AppEvent::NmkDraftPrompt(path, actor, time, prompt) => self.nmk_confirm_drafts(&path, &actor, time, &prompt),
            AppEvent::NmkSuiteProbe(path, actor, change, plan, result) => {
                self.nmk_suite_probe_finished(&path, &actor, &change, plan, result);
            }
            AppEvent::NmkProfiled(path, change, purpose, took, result) => {
                self.nmk_profiled(&path, &change, purpose, took, result)
            }
            AppEvent::NmkStartup(path, task) => self.nmk_startup_progress(&path, task),

            AppEvent::NmkRequest(request, reply) => {
                self.reply_to_nmk_request(request, reply);
            }
            AppEvent::WorkspaceStoreSaved(result) => self.workspace_store_saved(result),
            // TUI 循环在这里之前已经消费；GUI 不产生，直接忽略。
            AppEvent::TuiInput(_)
            | AppEvent::TuiTerminalOutput
            | AppEvent::TuiChartBuilt(_)
            | AppEvent::TuiDiagramBuilt(_) => {}
            AppEvent::MarkdownParsed {
                index,
                source_hash,
                outline_entries,
                preview_blocks,
            } => {
                if let Some(document) = self.documents.get_mut(index)
                    && markdown_text_hash(&document.text) == source_hash
                {
                    document.markdown_outline_entries = outline_entries;
                    document.markdown_preview_blocks = preview_blocks;
                    document.markdown_preview_metrics = None;
                    document.markdown_preview_metrics_width = 0.0;
                    document.markdown_preview_heading_offsets.clear();
                    document.markdown_preview_max_scroll_y = 0.0;
                }
                self.sync_document_charts(index);
                self.request_document_local_images(index);
            }
            AppEvent::MarkdownChartPrepared {
                workspace,
                id,
                background,
                result,
                deps,
            } => {
                if let Some(index) = self.workspace_document_index(&workspace)
                    && self.apply_markdown_chart_prepared(index, id, background, result)
                {
                    self.chart_file_watch.watch(
                        chart_watch::ChartWatchOwner::Markdown { workspace },
                        id,
                        deps,
                    );
                }
            }
            AppEvent::ChartFilesChanged {
                owner: chart_watch::ChartWatchOwner::Markdown { workspace },
                ids,
            } => self.apply_markdown_chart_files_changed(workspace, ids),
            // TUI 工作台的块由 TUI 循环消费（GUI 不登记）。
            AppEvent::ChartFilesChanged {
                owner: chart_watch::ChartWatchOwner::Tui { .. },
                ..
            } => {}
            AppEvent::MarkdownChartImageLoaded {
                workspace,
                src,
                result,
            } => {
                if let Some(index) = self.workspace_document_index(&workspace) {
                    self.apply_markdown_chart_image(index, &src, result);
                }
            }
            AppEvent::MarkdownChartCommand { index, id, command } => {
                self.apply_markdown_chart_command(index, id, command);
            }
            AppEvent::ChartGpuReady(gpu) => {
                self.apply_chart_gpu_ready(*gpu);
            }
            AppEvent::ChartGpuLost(reason) => {
                self.apply_chart_gpu_lost(&reason);
            }
            AppEvent::ChartSceneReady {
                owner,
                generation,
                scene,
            } => {
                self.apply_chart_scene_ready(owner, generation, scene);
            }
            AppEvent::DiagramRelaid {
                owner,
                id,
                job,
                result,
            } => {
                self.apply_diagram_relaid(owner, id, &job, result);
            }
            AppEvent::RequestLocalImage { path, gallery } => {
                self.request_local_image(path, gallery);
            }
            AppEvent::LocalImageLoaded { path, result } => {
                self.apply_local_image_loaded(ctx, path, result);
            }
            AppEvent::MemoSaved { index, error } => {
                if let Some(slot) = self.memo_save_errors.get_mut(index) {
                    *slot = error;
                }
            }
            AppEvent::WorkspaceOutlineRefreshed {
                index,
                workspace_path,
                outline,
                selected_file,
            } => {
                self.outline_refreshes_in_flight.remove(&index);
                if let Some(current) = self.workspaces.get_mut(index)
                    && current.path == workspace_path
                {
                    current.outline = outline;
                    current.selected_file = selected_file;
                    // TUI 只在标脏后出帧：外部增删文件后列表不能等到下一次按键才更新。
                    self.mark_render_dirty();
                }
                self.sync_fs_watches();
                if self.pending_outline_refreshes.remove(&index) {
                    self.spawn_outline_refresh_tasks(ctx, BTreeSet::from([index]));
                }
            }
            AppEvent::WorkflowTreeLoaded {
                requirements,
                index,
                workspace_path,
                scanned_sub_workflows,
                result,
            } => {
                if self.workflow_request_identity_matches(index, &workspace_path) {
                    self.install_nmk_requirements(&workspace_path, requirements);
                }
                self.apply_workflow_tree_loaded(
                    ctx,
                    index,
                    workspace_path,
                    scanned_sub_workflows,
                    result,
                );
                self.mark_render_dirty();
            }
            AppEvent::WorkspaceAddPrepared { result } => {
                self.apply_workspace_add_result(ctx, result);
            }
            AppEvent::WorkspaceDirectoryChangePrepared { result } => {
                self.apply_workspace_directory_change_result(ctx, result);
            }
            AppEvent::ReviewerScriptsLoaded { result } => match result {
                Ok(scripts) => {
                    self.reviewer_scripts.scripts = scripts;
                    self.reviewer_scripts.last_error = None;
                }
                Err(error) => {
                    self.reviewer_scripts.scripts.clear();
                    self.reviewer_scripts.last_error = Some(error);
                }
            },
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
            AppEvent::DocumentLoaded {
                index,
                path,
                absolute,
                markdown_outline_collapsed,
                result,
            } => {
                if let Some(document) = self.documents.get_mut(index)
                    && document.loading_path.as_ref().map_or_else(
                        // 文件监视器在后台读盘期间，用户可能刚输入了新的修改。
                        || document.path.as_ref() == Some(&path) && !document.is_dirty(),
                        |loading| loading == &path,
                    )
                {
                    document.markdown_outline_collapsed = markdown_outline_collapsed;
                    let same_document = document.path.as_ref() == Some(&path);
                    document.path = Some(path.clone());
                    document.absolute_path = Some(absolute.clone());
                    document.loading_path = None;
                    match result {
                        Ok(loaded) => {
                            if same_document {
                                document
                                    .editor
                                    .replace_document(&mut document.text, loaded.text.clone());
                            } else {
                                // 不同文件的选区与撤销基线各自独立。
                                document.editor = Default::default();
                                document.text = loaded.text.clone();
                            }
                            document.saved_text = loaded.text;
                            document.markdown_outline_entries = loaded.outline_entries;
                            document.markdown_preview_blocks = loaded.preview_blocks;
                            document.markdown_preview_metrics = None;
                            document.markdown_preview_metrics_width = 0.0;
                            document.load_error = None;
                        }
                        Err(error) => {
                            document.editor = Default::default();
                            document.text.clear();
                            document.saved_text.clear();
                            document.markdown_outline_entries.clear();
                            document.markdown_preview_blocks.clear();
                            document.markdown_preview_metrics = None;
                            document.markdown_preview_metrics_width = 0.0;
                            document.load_error =
                                Some(format!("Failed to read {}: {error}", absolute.display()));
                        }
                    }
                    document.markdown_preview_heading_offsets.clear();
                    document.markdown_preview_max_scroll_y = 0.0;
                    document.markdown_editor_max_scroll_y = 0.0;
                    document.invalidate_dirty();
                }
                self.sync_document_charts(index);
                self.request_document_local_images(index);
            }
            AppEvent::DocumentSaved {
                index,
                path,
                text,
                result,
                diff_history_error,
            } => {
                if let Some(document) = self.documents.get_mut(index)
                    && document.path.as_ref() == Some(&path)
                {
                    match result {
                        Ok(()) => {
                            if document.text == text {
                                document.saved_text = text;
                            }
                            document.invalidate_dirty();
                            document.save_error = None;
                            if let Some(error) = diff_history_error {
                                self.push_toast(
                                    format!("Saved markdown; diff history failed: {error}"),
                                    theme::warning(),
                                );
                            } else {
                                self.push_toast(
                                    i18n::text(self.app_language, "Saved markdown file"),
                                    theme::success(),
                                );
                            }
                        }
                        Err(error) => {
                            document.save_error = Some(error);
                            self.push_toast(
                                i18n::text(self.app_language, "Save failed"),
                                theme::danger(),
                            );
                        }
                    }
                }
            }
            AppEvent::WorkflowStepSaved {
                index,
                workspace_path,
                target,
                result,
            } => {
                self.apply_workflow_step_saved(ctx, index, workspace_path, target, result);
            }
            AppEvent::WorkflowMutationFinished {
                index,
                workspace_path,
                request,
                result,
            } => {
                self.apply_workflow_mutation_finished(ctx, index, workspace_path, request, result);
            }
            AppEvent::WorkflowAgentSidecarSaved {
                index,
                sidecar_path,
                revision,
                result,
            } => {
                let final_result =
                    self.finish_workflow_agent_sidecar_save(index, sidecar_path.clone(), revision);
                if final_result && let Err(error) = result {
                    self.push_toast(
                        format!(
                            "Workflow Agent save failed: {}: {error}",
                            sidecar_path.display()
                        ),
                        theme::danger(),
                    );
                } else if final_result && index < self.workspaces.len() {
                    self.request_app_repaint();
                }
            }
            AppEvent::MarkdownDiffPromptBuilt { result } => match result {
                Ok(text) if text.trim().is_empty() => {
                    self.push_toast(
                        i18n::text(self.app_language, "No recent Markdown diffs"),
                        theme::warning(),
                    );
                }
                Ok(text) => {
                    if self.copy_to_clipboard_and_paste_to_agent(ctx, &text) {
                        self.push_toast(
                            i18n::text(self.app_language, "Markdown diffs pasted to Agent"),
                            theme::success(),
                        );
                    } else {
                        self.push_toast(
                            i18n::text(self.app_language, "Agent not ready; Markdown diffs copied"),
                            theme::warning(),
                        );
                    }
                }
                Err(error) => {
                    self.push_toast(
                        format!("Markdown diff paste failed: {error}"),
                        theme::danger(),
                    );
                }
            },
            AppEvent::TranslateIdleAgentDraft {
                workspace_index,
                agent_slot,
                text,
            } => {
                if self.active_agent_translation_source_matches(workspace_index, &agent_slot, &text)
                {
                    self.start_agent_input_translation(
                        ctx,
                        workspace_index,
                        agent_slot,
                        text,
                        false,
                    );
                }
            }
            AppEvent::DismissAgentTranslation(id) => {
                if self.layer_id(LayerKind::AgentTranslation) == Some(id) {
                    self.overlays.remove(id);
                }
            }
            AppEvent::AgentInputTranslationFinished {
                popup_id,
                workspace_index,
                agent_slot,
                source_text,
                source_has_images,
                result,
            } => {
                let key = (workspace_index, agent_slot.clone());
                if self.agent_input_translation_in_flight.get(&key) != Some(&popup_id) {
                    return;
                }
                self.agent_input_translation_in_flight.remove(&key);
                // A result from a replaced preview must never modify the new one.
                if self.layer_id(LayerKind::AgentTranslation) != Some(popup_id) {
                    return;
                }
                if !self.active_agent_translation_source_matches(
                    workspace_index,
                    &agent_slot,
                    &source_text,
                ) {
                    self.overlays.remove(popup_id);
                    return;
                }
                let message = match result {
                    Ok(text) if text.trim().is_empty() => {
                        i18n::text(self.app_language, "No translation returned.").to_string()
                    }
                    Ok(text) => {
                        self.last_agent_input_translation = Some(AgentInputTranslation {
                            workspace_index,
                            agent_slot: agent_slot.clone(),
                            source_text,
                            source_has_images,
                            text: text.clone(),
                        });
                        text
                    }
                    Err(error) => error,
                };
                if let Some(ScopedLayer {
                    layer:
                        AppLayer::AgentTranslation {
                            message: current, ..
                        },
                    ..
                }) = self.overlays.get_mut(popup_id)
                {
                    *current = message;
                }
            }
            AppEvent::RuntimeFontsPrepared { settings, fonts } => {
                if self.font_settings == settings {
                    theme::apply_runtime_font_definitions(ctx, fonts);
                }
            }
            AppEvent::FileMutationFinished(result) => {
                self.apply_file_mutation_result(ctx, result);
            }
            AppEvent::WorkspaceCloseSidecarsDeleted {
                index,
                workspace_path,
                result,
            } => {
                self.apply_workspace_close_sidecar_result(ctx, index, workspace_path, result);
            }
            AppEvent::ScreenshotSaved { path, result } => match result {
                Ok(()) => {
                    self.last_screenshot_path = Some(path);
                }
                Err(error) => {
                    self.push_toast(
                        i18n::text_with_arg(
                            self.app_language,
                            "Screenshot failed: {error}",
                            "{error}",
                            error,
                        ),
                        theme::danger(),
                    );
                }
            },
            AppEvent::ScreenshotCaptured { purpose, image } => {
                self.handle_screenshot_captured(ctx, purpose, image);
            }
            AppEvent::ScreenshotRequestLoaded { result } => {
                self.screenshot_request_read_in_flight = false;
                match result {
                    Ok(Some(command)) => {
                        let source = self.apply_debug_capture_command(ctx, command.trim());
                        if debug_capture_waits_for_charts(source) {
                            // 切到预览的那一帧图表还没派发构建：等图表画好（或超时）再截。
                            self.pending_debug_capture =
                                Some((source, Instant::now() + DEBUG_CAPTURE_SETTLE_TIMEOUT));
                        } else {
                            self.request_egui_screenshot(ctx, source);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => self.push_toast(
                        i18n::text_with_arg(
                            self.app_language,
                            "Screenshot request file failed: {error}",
                            "{error}",
                            error,
                        ),
                        theme::danger(),
                    ),
                }
            }
            AppEvent::TerminalHostSpawned { key, result } => {
                let spawned = result.is_ok();
                self.pending_terminal_spawns.remove(&key);
                let bootstrap_key = key.clone();
                self.apply_terminal_spawn_result(key, result);
                if spawned {
                    self.submit_workflow_agent_bootstrap(&bootstrap_key);
                    self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
                }
            }
            AppEvent::AgentStopRequested {
                workspace_index,
                agent_slot,
            } => {
                self.stop_agent_slot(workspace_index, agent_slot);
                self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
            }
            AppEvent::AgentStartRequested {
                workspace_index,
                agent_slot,
            } => {
                self.start_agent_slot(ctx, workspace_index, agent_slot);
                self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
            }
            AppEvent::TerminalRuntime(event) => {
                let terminal_id = event.id;
                self.apply_terminal_runtime_event(ctx, event);
                self.submit_workflow_agent_bootstrap_for_terminal(terminal_id);
            }
            AppEvent::TerminalFileHelixSpecBuilt {
                workspace_index,
                spec,
            } => {
                if workspace_index == self.active_workspace() {
                    self.open_terminal_file_helix_drawer(ctx, spec);
                }
            }
            AppEvent::TerminalOutputPathClassified {
                workspace_index,
                click,
                helix_work_dir,
                origin,
            } => {
                if workspace_index == self.active_workspace() {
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
                        theme::warning(),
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
            AppEvent::ReviewerBranchChoicesLoaded { repo, result } => {
                self.apply_reviewer_branch_choices_result(repo, result);
            }
            AppEvent::ReviewerBranchSwitchFinished {
                repo,
                target,
                result,
            } => {
                self.apply_reviewer_branch_switch_result(repo, target, result);
            }
            AppEvent::ReviewerAdapterLoaded { index, result } => {
                self.reviewer_loads_in_flight.remove(&index);
                let mut next_reviewer_task = None;
                match result {
                    Ok(adapter) => {
                        // TODO: reviewer adapter 不是热路径，但这里同时保存
                        // adapter 和 snapshot。后续确认两者是否重复持有大数据。
                        if let Some(snapshot_slot) = self.reviewer_snapshots.get_mut(index) {
                            *snapshot_slot = Some(adapter.snapshot().clone());
                        }
                        if let Some(slot) = self.reviewer_adapters.get_mut(index) {
                            *slot = Some(adapter);
                        }
                        if let Some((task, effect)) = self.pop_pending_reviewer_adapter_task(index)
                        {
                            next_reviewer_task = Some((index, task, effect));
                        }
                    }
                    Err(error) => {
                        self.push_toast(
                            i18n::text_with_arg(
                                self.app_language,
                                "Reviewer failed to load: {error}",
                                "{error}",
                                error,
                            ),
                            theme::danger(),
                        );
                    }
                }
                if let Some((index, task, effect)) = next_reviewer_task {
                    self.spawn_indexed_reviewer_adapter_task(ctx, index, task, effect);
                } else if let Some((row_budget, load_more)) =
                    self.pending_reviewer_git_data_budget.remove(&index)
                {
                    self.spawn_indexed_reviewer_git_data_task(ctx, index, row_budget, load_more);
                }
            }
            AppEvent::ReviewerAdapterTaskFinished {
                index,
                result,
                effect,
            } => {
                self.reviewer_adapter_tasks_in_flight.remove(&index);
                let mut next_reviewer_task = None;
                match result {
                    Ok(adapter) => {
                        // TODO: reviewer adapter 不是热路径，但这里同时保存
                        // adapter 和 snapshot。后续确认两者是否重复持有大数据。
                        if let Some(snapshot_slot) = self.reviewer_snapshots.get_mut(index) {
                            *snapshot_slot = Some(adapter.snapshot().clone());
                        }
                        if let Some(slot) = self.reviewer_adapters.get_mut(index) {
                            *slot = Some(adapter);
                        }
                        match effect {
                            ReviewerAdapterTaskEffect::None => {}
                            ReviewerAdapterTaskEffect::Reloaded => {
                                self.push_toast(
                                    i18n::text(self.app_language, "Reviewer reloaded"),
                                    theme::success(),
                                );
                            }
                            ReviewerAdapterTaskEffect::SyncDiffScroll => {
                                self.queue_reviewer_diff_scroll_sync();
                            }
                        }
                    }
                    Err(error) => {
                        self.push_toast(
                            i18n::text_with_arg(
                                self.app_language,
                                "Reviewer action failed: {error}",
                                "{error}",
                                error,
                            ),
                            theme::danger(),
                        );
                        self.pending_reviewer_loads.insert(index);
                    }
                }
                if let Some((task, effect)) = self.pop_pending_reviewer_adapter_task(index) {
                    next_reviewer_task = Some((index, task, effect));
                }
                if let Some((index, task, effect)) = next_reviewer_task {
                    self.spawn_indexed_reviewer_adapter_task(ctx, index, task, effect);
                } else if let Some((row_budget, load_more)) =
                    self.pending_reviewer_git_data_budget.remove(&index)
                {
                    self.spawn_indexed_reviewer_git_data_task(ctx, index, row_budget, load_more);
                }
            }
            AppEvent::ReviewerGitDataLoaded { index, result } => {
                self.reviewer_git_data_in_flight.remove(&index);
                match result {
                    Ok(result) => {
                        if let Some(adapter) = self
                            .reviewer_adapters
                            .get_mut(index)
                            .and_then(Option::as_mut)
                        {
                            adapter.apply_git_data_result(result);
                            if let Some(snapshot_slot) = self.reviewer_snapshots.get_mut(index) {
                                *snapshot_slot = Some(adapter.snapshot().clone());
                            }
                        }
                    }
                    Err(error) => {
                        self.push_toast(
                            i18n::text_with_arg(
                                self.app_language,
                                "Reviewer git load failed: {error}",
                                "{error}",
                                error,
                            ),
                            theme::danger(),
                        );
                    }
                }
                if let Some((row_budget, load_more)) =
                    self.pending_reviewer_git_data_budget.remove(&index)
                {
                    self.spawn_indexed_reviewer_git_data_task(ctx, index, row_budget, load_more);
                }
            }
            AppEvent::CodexAuthFinished { result } => {
                self.codex_auth.in_flight = false;
                self.codex_auth.auth_url = None;
                self.codex_auth.started_at = None;
                self.raise_window_for_codex_auth_result(ctx);
                match result {
                    Ok(info) => {
                        self.codex_auth.info = Some(info);
                        self.codex_auth.error = None;
                        self.push_toast(
                            i18n::text(self.app_language, "Codex authorized"),
                            theme::success(),
                        );
                    }
                    Err(error) => {
                        self.codex_auth.error = Some(error);
                        self.push_toast(
                            i18n::text(self.app_language, "Codex auth failed"),
                            theme::danger(),
                        );
                    }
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
            AppEvent::SetWorkspaceActionsVisible(visible) => {
                if visible != self.layer_id(LayerKind::WorkspaceActions).is_some() {
                    self.set_layer(
                        LayerKind::WorkspaceActions,
                        visible.then_some(AppLayer::WorkspaceActions),
                    );
                    self.request_app_repaint();
                }
            }
            AppEvent::SelectSpotlightAgent {
                workspace,
                slot,
                action,
            } => {
                if self.router.current().spotlight
                    && let Some(index) = self.workspaces.iter().position(|ws| ws.path == workspace)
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
            AppEvent::ResizeImageGallery(id, size) => {
                if self.top_input_layer() == Some((id, LayerKind::ImageGallery))
                    && let Some(ScopedLayer {
                        layer: AppLayer::ImageGallery(gallery),
                        ..
                    }) = self.overlays.get_mut(id)
                {
                    gallery.window_size = Some(size);
                }
            }
            AppEvent::MoveImageGallery(id, delta) => {
                if self.top_input_layer() == Some((id, LayerKind::ImageGallery)) {
                    self.move_image_gallery(id, delta);
                }
            }
            AppEvent::DialogAction(id, action) => self.apply_dialog_action(ctx, id, action),
            AppEvent::InputUiCommand(command) => {
                self.dispatch_ui_command(ctx, command);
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
            AppEvent::WorkspaceAction(path, action) => {
                self.handle_workspace_action(ctx, &path, action);
            }
            AppEvent::ToggleWorkspaceFocusFilter => self.toggle_workspace_focus_filter(),
            AppEvent::InputReviewerDiffAction(action) => {
                self.dispatch_reviewer_diff_action(ctx, action);
            }
            AppEvent::InputTerminalBytes {
                workspace_index,
                target,
                agent_slot,
                bytes,
            } => {
                self.apply_input_terminal_bytes(ctx, workspace_index, target, agent_slot, bytes);
            }
            AppEvent::TuiAction(action) => {
                self.apply_tui_action(ctx, action);
            }
            AppEvent::PomodoroInputDetected => {
                self.process_pomodoro_input_detected(ctx);
            }
            AppEvent::ProcessPendingSettingsSideEffects => {
                self.process_pending_settings_side_effects(ctx);
            }
            AppEvent::ProcessPendingReviewerLoads => {
                self.process_pending_reviewer_loads(ctx);
            }
            AppEvent::ProcessPendingMarkdownReparse => {
                self.process_pending_markdown_reparse(ctx);
            }
            AppEvent::ProcessPendingMarkdownOutlineCollapse => {
                self.process_pending_markdown_outline_collapse(ctx);
            }
            AppEvent::ProcessPendingMemoSaves => {
                self.process_pending_memo_saves(ctx);
            }
            AppEvent::ProcessPendingInputRepaint => {
                self.process_pending_input_repaint(ctx);
            }
            AppEvent::HandleScreenshotRequestFile => {
                self.handle_screenshot_request_file(ctx);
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
            AppEvent::AdvancePomodoroAnimation => self.advance_pomodoro_animation(ctx),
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
            AppEvent::ShowToast(message, color) => {
                self.push_global_layer(AppLayer::Toast(Toast {
                    message,
                    color,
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
            AppEvent::LivePanelCommand(id, command) => {
                let top = if self.router.current().tui_page.is_some() {
                    self.tui_input_layer()
                } else {
                    self.top_input_layer()
                };
                if top == Some((id, LayerKind::LivePanel)) {
                    self.handle_panel_event(crate::gui::panel::host::PanelAppEvent::Ui(command));
                }
            }
            AppEvent::Panel(event) => self.handle_panel_event(event),
            AppEvent::LivePanelView(event) => self.apply_live_panel_view_event(event),
        }
    }

    /// 将单个原始文件系统 watcher 事件转成粗粒度 dirty 状态。
    pub(super) fn apply_fs_watch_event(&mut self, event: notify::Result<notify::Event>) {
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
        for event in events {
            match event {
                FsWatchAppEvent::WorkspaceChanged {
                    index,
                    outline,
                    workflow,
                } => {
                    if outline {
                        self.fs_watch_dirty.mark_outline_dirty(index);
                    }
                    if workflow {
                        self.fs_watch_dirty.mark_workflow_dirty(index);
                    }
                    self.fs_watch_dirty.mark_reviewer_dirty(index);
                }
                FsWatchAppEvent::ReviewerScriptsChanged => {
                    self.fs_watch_dirty.mark_reviewer_scripts_dirty();
                }
                FsWatchAppEvent::WatcherError(error) => {
                    self.reviewer_scripts.last_error = Some(error);
                }
            }
        }
    }

    /// Applies branch choice data returned by the reviewer background task.
    pub(super) fn apply_reviewer_branch_choices_result(
        &mut self,
        repo: ReviewerBranchTarget,
        result: Result<(String, Vec<BranchInfo>), String>,
    ) {
        match result {
            Ok((current, branches)) => {
                self.set_active_reviewer_dialog(Some(ReviewerDialog::BranchList {
                    repo,
                    current,
                    visible: (0..branches.len()).collect(),
                    branches,
                    selected: 0,
                    filter: String::new(),
                }));
            }
            Err(error) => {
                self.set_active_reviewer_dialog(Some(ReviewerDialog::Message {
                    title: "Branch".to_string(),
                    message: error,
                }));
            }
        }
    }

    /// Applies a finished reviewer branch switch and refreshed adapter.
    pub(super) fn apply_reviewer_branch_switch_result(
        &mut self,
        repo: ReviewerBranchTarget,
        target: String,
        result: Result<ReviewerAdapter, String>,
    ) {
        match result {
            Ok(adapter) => {
                if let Some(snapshot_slot) = self
                    .reviewer_snapshots
                    .get_mut(self.router.current().workspace_index)
                {
                    *snapshot_slot = Some(adapter.snapshot().clone());
                }
                if let Some(slot) = self
                    .reviewer_adapters
                    .get_mut(self.router.current().workspace_index)
                {
                    *slot = Some(adapter);
                }
                let message = i18n::text(self.app_language, "Switched {repo} to {target}")
                    .replace("{repo}", &repo.label)
                    .replace("{target}", &target);
                self.push_toast(message.clone(), theme::success());
                self.set_active_reviewer_dialog(Some(ReviewerDialog::Message {
                    title: "Branch".to_string(),
                    message,
                }));
            }
            Err(error) => self.set_active_reviewer_dialog(Some(ReviewerDialog::Message {
                title: i18n::text(self.app_language, "Branch switch failed").to_string(),
                message: error,
            })),
        }
    }

    /// 应用文件系统修改结果里轻量的 UI 状态部分。
    pub(super) fn apply_file_mutation_result(
        &mut self,
        ctx: &egui::Context,
        result: FileMutationResult,
    ) {
        match result {
            FileMutationResult::CreateMarkdown {
                index,
                target,
                result,
            } => match result {
                Ok(()) => {
                    self.activate_workspace_route(
                        index.min(self.workspaces.len().saturating_sub(1)),
                    );
                    self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
                    self.spawn_outline_refresh_tasks(ctx, BTreeSet::from([index]));
                    self.open_file_now(target);
                    self.push_toast(
                        i18n::text(self.app_language, "Created markdown file"),
                        theme::success(),
                    );
                }
                Err(error) => self.set_active_app_dialog(Some(AppDialog::Message {
                    title: i18n::text(self.app_language, "Create Markdown Failed").to_string(),
                    message: error,
                })),
            },
            FileMutationResult::CreateFolder { index, result } => match result {
                Ok(()) => {
                    self.spawn_outline_refresh_tasks(ctx, BTreeSet::from([index]));
                    self.push_toast(
                        i18n::text(self.app_language, "Created folder"),
                        theme::success(),
                    );
                }
                Err(error) => self.set_active_app_dialog(Some(AppDialog::Message {
                    title: i18n::text(self.app_language, "Create Folder Failed").to_string(),
                    message: error,
                })),
            },
            FileMutationResult::Rename {
                index,
                old_relative,
                new_relative,
                result,
            } => match result {
                Ok(()) => {
                    if let Some(document) = self.documents.get_mut(index)
                        && document.path.as_ref() == Some(&old_relative)
                    {
                        document.path = Some(new_relative.clone());
                    }
                    if let Some(workspace) = self.workspaces.get_mut(index)
                        && workspace.selected_file.as_ref() == Some(&old_relative)
                    {
                        workspace.selected_file = Some(new_relative.clone());
                    }
                    self.rename_recent_markdown_path(index, &old_relative, &new_relative);
                    self.spawn_outline_refresh_tasks(ctx, BTreeSet::from([index]));
                    self.push_toast(
                        i18n::text(self.app_language, "Renamed item"),
                        theme::success(),
                    );
                }
                Err(error) => self.set_active_app_dialog(Some(AppDialog::Message {
                    title: i18n::text(self.app_language, "Rename Failed").to_string(),
                    message: error,
                })),
            },
            FileMutationResult::DeletePath {
                index,
                path,
                is_dir,
                result,
            } => match result {
                Ok(()) => {
                    let mut removed_recent_markdowns = false;
                    let deleted_selected_file = self
                        .documents
                        .get(index)
                        .and_then(|document| document.path.as_ref())
                        .is_some_and(|selected| {
                            selected == &path || (is_dir && selected.starts_with(&path))
                        });
                    if deleted_selected_file && let Some(document) = self.documents.get_mut(index) {
                        *document = DocumentState::default();
                    }
                    if let Some(workspace) = self.workspaces.get_mut(index) {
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
                        theme::success(),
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
    pub(super) fn apply_input_terminal_bytes(
        &mut self,
        ctx: &egui::Context,
        workspace_index: usize,
        target: TerminalSurfaceKind,
        agent_slot: AgentSlotId,
        bytes: Vec<u8>,
    ) {
        if bytes.is_empty() || workspace_index >= self.terminal_hosts.len() {
            return;
        }
        if target == TerminalSurfaceKind::Agent && terminal_agent_input_submit_bytes(&bytes) {
            crate::gui::perf_log::count("app.input_terminal_submitted");
            self.clear_agent_input_translation_state();
        }
        if target != TerminalSurfaceKind::Helix {
            self.spawn_terminal_host_for_workspace(ctx, workspace_index, target);
        }
        let Some(hosts) = self.terminal_hosts.get_mut(workspace_index) else {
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
}

/// 返回 AppEvent 层 terminal runtime 事件的性能日志标签。
fn terminal_runtime_app_event_label(kind: TerminalRuntimeEventKind) -> &'static str {
    match kind {
        TerminalRuntimeEventKind::Output => "app.terminal_runtime.output",
        TerminalRuntimeEventKind::StateChanged => "app.terminal_runtime.state_changed",
        TerminalRuntimeEventKind::Repaint => "app.terminal_runtime.repaint",
    }
}
