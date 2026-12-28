//! AppEvent 唯一队列和事件处理。
//!
//! 本模块是 UI 状态变更的核心通道：只能 drain `AppEvent`、修改内存
//! 中的渲染状态，或者派发后台任务；不能在这里做阻塞 IO 或长计算。

use super::*;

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
        crate::workspace::perf_log::count("app.drain_event");
        self.app.handle_app_event(self.ctx, event);
        // Core tails run before the next event or frame sees the new state.
        self.app.apply_effects(self.ctx);
        // The animation clock follows each pomodoro phase change as it happens.
        self.app.pomodoro_anim.sync(&self.app.ctl.pomodoro);
    }

    /// 例：`AppEvent::Workspace(CheckFiles{..})` -> "CheckFiles"；`InputUiCommand(..)` -> "InputUiCommand"。
    fn event_name(&self, event: &AppEvent) -> &'static &'static str {
        match event {
            AppEvent::Workspace(event) => event.name(),
            event => {
                &<AppEventKind as strum::VariantNames>::VARIANTS[AppEventKind::from(event) as usize]
            }
        }
    }

    fn batch_start(&mut self, _loop_ctx: &mut uiloop::Ctx<'_, AppEvent>) {
        self.app.enqueue_workspace_action_visibility(self.ctx);
        self.app.enqueue_update_events();
        if self.app.ctl.layer_id(LayerKind::Pomodoro).is_some()
            && self.app.pomodoro_anim.last_animation_at.elapsed() >= POMODORO_ANIMATION_FRAME
        {
            self.app
                .queue_frontend_event(AppEvent::AdvancePomodoroAnimation);
        }
    }

    /// 登记下一个业务截止时间：窗口隐藏（只跑 logic）时也能按时醒来。
    fn batch_end(&mut self, loop_ctx: &mut uiloop::Ctx<'_, AppEvent>) {
        // The route may have changed while Alt stayed held during this batch.
        self.app.enqueue_workspace_action_visibility(self.ctx);
        // 切换标签页 / 视图是检查时机：路由变了就检查新路由的可见文件。
        // The NMK canvas keeps its view in core (the key there covers it): no frontend key.
        self.app.ctl.queue_route_file_check(0);
        if let Some(delay) = self.app.ctl.next_update_delay() {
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
        crate::workspace::perf_log::count("app.process_update_events");
        let started_at = Instant::now();

        // 到期检查（enqueue_update_events）在事件循环的 batch_start 里执行。
        self.send_input_runtime_request(ctx);
        let Some(mut event_loop) = self.event_loop.take() else {
            return;
        };
        event_loop.set_config(self.event_loop_config());
        let frames = self.event_frames.clone();
        // 本帧马上就要完整绘制：handler 的渲染请求由这一帧满足，不再额外请求下一帧。
        self.ctl.rendering_frame = true;
        let frame = frames.begin_ui(
            &mut event_loop,
            ctx,
            &mut AppEventHandler { app: self, ctx },
        );
        self.ctl.rendering_frame = false;
        self.event_loop = Some(event_loop);
        if let Some(frame) = &frame {
            self.last_paint_gate_wait = frame.waited;
        }
        if let Some(frame) = frame
            && !frame.waited.is_zero()
        {
            crate::workspace::perf_log::count("app.paint_gate_wait");
            crate::workspace::perf_log::duration_us("app.paint_gate_wait_us", frame.waited);
        }
        crate::workspace::perf_log::duration_us(
            "app.process_update_events_us",
            started_at.elapsed(),
        );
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
        self.ctl.rendering_frame = true;
        frames.logic(&mut event_loop, &mut AppEventHandler { app: self, ctx });
        self.ctl.rendering_frame = false;
        self.event_loop = Some(event_loop);
    }

    /// 事件循环参数：帧率上限取运行时设置，事件预算固定。
    pub(super) fn event_loop_config(&self) -> uiloop::Config {
        let max_frame_rate = self
            .ctl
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
    pub(super) fn enqueue_update_events(&self) {
        if self.ctl.has_pending_settings_side_effects() || self.pending_font_settings_save {
            self.queue_frontend_event(AppEvent::Workspace(
                WorkspaceEvent::ProcessPendingSettingsSideEffects,
            ));
        }
        if !self.pending_markdown_reparse.is_empty() {
            self.queue_frontend_event(AppEvent::ProcessPendingMarkdownReparse);
        }
        if !self.pending_markdown_outline_collapse.is_empty() {
            self.queue_frontend_event(AppEvent::ProcessPendingMarkdownOutlineCollapse);
        }
        if self
            .ctl
            .workspace
            .slots
            .iter()
            .any(|slot| slot.memo_save_pending)
        {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::ProcessPendingMemoSaves));
        }
        if self.pending_input_repaint {
            self.queue_frontend_event(AppEvent::ProcessPendingInputRepaint);
        }
        if self
            .ctl
            .next_pending_agent_theme_restart_delay()
            .is_some_and(|delay| delay.is_zero())
        {
            self.queue_frontend_event(AppEvent::Workspace(
                WorkspaceEvent::FinishPendingAgentThemeRestarts,
            ));
        }
        if self
            .ctl
            .next_agent_busy_watchdog_delay()
            .is_some_and(|delay| delay.is_zero())
        {
            self.queue_frontend_event(AppEvent::Workspace(
                WorkspaceEvent::ProcessAgentBusyWatchdogs,
            ));
        }
        if self.ctl.pomodoro_state_event_due() {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::ProcessPomodoroState));
        }
        if self.ctl.extra_tools_event_due() {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::ProcessExtraTools));
        }
        let now = Instant::now();
        for (id, _) in self.ctl.toasts().filter(|(_, toast)| toast.expired(now)) {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::ExpireToast(id)));
        }
    }

    /// 将本帧 egui 原生输入快照交给 input runtime 解析，并定下本帧输入的归属层。
    pub(super) fn send_input_runtime_request(&mut self, ctx: &egui::Context) {
        self.capture_frame_input_layer();
        let input = ctx.input(Clone::clone);
        if input.events.is_empty() {
            return;
        }
        let Some(request) = self.input_runtime_request(ctx, input) else {
            return;
        };
        let _ = self.input_runtime_tx.send(request);
    }

    /// 记下本帧键盘输入的归属层，即输入快照那一刻的顶层浮层。
    ///
    /// 适用场景：每帧第一遍发 input runtime 请求前调用；之后 drain 关掉的浮层
    /// 不会把同一次按键转交给下面的终端。示例：Help 打开时按 Esc -> Some((id, App))。
    pub(super) fn capture_frame_input_layer(&mut self) {
        self.frame_input_layer = self.ctl.top_input_layer();
    }

    /// 构建 input runtime 所需的只读 UI 状态快照。
    pub(super) fn input_runtime_request(
        &self,
        ctx: &egui::Context,
        mut input: egui::InputState,
    ) -> Option<InputRuntimeRequest> {
        let workspace = self.ctl.current_workspace();
        let nmk_mode = workspace.is_some_and(|workspace| workspace.nmk_settings.mode.is_nmk())
            && !self.ctl.router.current().spotlight;
        let input_layer = self.ctl.top_input_layer();
        if workspace.is_none() && input_layer.is_none() {
            return None;
        }
        let layer_kind = input_layer.map(|(_, kind)| kind);
        if matches!(layer_kind, Some(LayerKind::App | LayerKind::Quick))
            && input.key_pressed(egui::Key::Escape)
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
        let app_dialog = match layer_kind.and_then(|kind| self.ctl.layer(kind)) {
            Some(AppLayer::App(dialog)) => Some(dialog),
            _ => None,
        };
        let active_workspace = self.ctl.active_workspace();
        let wants_keyboard_input = ctx.egui_wants_keyboard_input();
        let workflow_quick_dialog_open = matches!(app_dialog, Some(AppDialog::WorkflowQuickModal));
        let outline_visible = workspace.is_some() && !nmk_mode && !self.app_fullscreen;
        let recent_markdown_dialog_open =
            matches!(app_dialog, Some(AppDialog::RecentMarkdownOutline { .. }));
        let recent_agent_helix_targets_dialog_open =
            matches!(app_dialog, Some(AppDialog::RecentAgentHelixTargets));
        let center_mode = self.ctl.router.current().center_mode();
        let keyboard_layer_can_close_with_escape = self.keyboard_layer_can_close_with_escape();
        let mut terminal_input_target = match layer_kind {
            Some(LayerKind::Terminal) => Some(TerminalSurfaceKind::Workspace),
            None if !nmk_mode => {
                workspace.and_then(|ws| default_terminal_input_target(ws, false, false))
            }
            _ => None,
        };
        let focused_agent_slot = self.ctl.focused_agent_slot(active_workspace);
        if terminal_input_target == Some(TerminalSurfaceKind::Agent) {
            let agent_can_receive_input = focused_agent_slot
                .as_ref()
                .is_some_and(|slot| !self.ctl.agent_slot_manually_stopped(active_workspace, slot));
            if !agent_can_receive_input {
                terminal_input_target = None;
            }
        }
        let terminal_surface_owns_input = terminal_input_target.is_some();
        let active_agent_slot = focused_agent_slot.unwrap_or_else(|| self.ctl.active_agent_slot());
        let terminal_kitty_keyboard_protocol = terminal_input_target.is_some_and(|target| {
            self.terminal_input_kitty_keyboard_protocol(
                active_workspace,
                target,
                &active_agent_slot,
            )
        });
        Some(InputRuntimeRequest {
            nmk_mode,
            nmk_doc_editing: self.nmk_doc_editing(),
            input,
            wants_keyboard_input,
            active_workspace: self.ctl.active_workspace_id(),
            active_agent_slot,
            center_mode,
            app_fullscreen: self.app_fullscreen,
            input_layer,
            workflow_quick_dialog_open,
            outline_visible,
            recent_markdown_dialog_open,
            recent_agent_helix_targets_dialog_open,
            keyboard_layer_can_close_with_escape,
            outline_tree_rect: self
                .outline_tree_rects
                .get(&self.ctl.active_workspace_id())
                .copied(),
            live_panel: (!nmk_mode || layer_kind == Some(LayerKind::LivePanel))
                .then(|| self.live_panel_key_context(wants_keyboard_input))
                .flatten(),
            terminal_input_target,
            terminal_surface_owns_input,
            terminal_kitty_keyboard_protocol,
            pomodoro_enabled: self.ctl.runtime_settings.pomodoro_enabled,
            pomodoro_phase: self.ctl.pomodoro.phase,
        })
    }

    /// 查询 input runtime 默认 terminal 目标的 kitty 协议状态。
    fn terminal_input_kitty_keyboard_protocol(
        &self,
        workspace_index: usize,
        target: TerminalSurfaceKind,
        agent_slot: &AgentSlotId,
    ) -> bool {
        let Some(hosts) = self
            .ctl
            .workspace
            .slots
            .get(workspace_index)
            .map(|slot| &slot.terminals)
        else {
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

    /// 测试辅助：在预算内排空 AppEvent 队列（生产路径走 uiloop `EguiFrames::logic` / `begin_ui`）。
    ///
    /// 适用场景：单元测试投递事件后同步消费。示例：DocumentLoaded -> 文档内容就绪。
    #[cfg(test)]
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
            self.ctl.request_app_repaint();
        }
    }

    /// 消费单个 AppEvent，只允许轻量改状态或派发后台任务。
    ///
    /// 禁止在这里做阻塞 IO、重 CPU、递归扫描或等待后台结果。
    /// 需要慢操作时只能 spawn，完成后再投递新的 AppEvent。
    /// 这里的 match 是业务路由边界，不是第二套事件循环。
    pub(super) fn handle_app_event(&mut self, ctx: &egui::Context, event: AppEvent) {
        match event {
            AppEvent::Workspace(WorkspaceEvent::ProcessPendingSettingsSideEffects) => {
                self.ctl
                    .handle_workspace_event(WorkspaceEvent::ProcessPendingSettingsSideEffects);
                // The font branch is desktop state: it runs in the same event, after the shared pass.
                self.process_pending_font_settings();
            }
            // 「编辑」 of another document's panel: an unsaved one in the center asks first.
            AppEvent::Workspace(WorkspaceEvent::Nmk(RuntimeEvent::Action(path, action)))
                if self.nmk_leaves_draft(&action) =>
            {
                self.nmk_act(&path, action)
            }
            AppEvent::Workspace(event) => {
                let saved = self.save_ended(&event);
                self.ctl.handle_workspace_event(event);
                self.nmk_settle_docs();
                self.settle_closing(saved);
            }
            AppEvent::QuickOpen(tiles) => self.quick_open(tiles),
            AppEvent::QuickPick(id, at) => self.quick_pick(ctx, id, at),
            AppEvent::QuickClose(id) => self.ctl.close_overlay(id),
            AppEvent::QuitAsked => self.ctl.set_active_app_dialog(Some(AppDialog::UnsavedQuit)),
            AppEvent::NmkDocParsed(parsed) => {
                // Only the parse the center still waits for is kept.
                if self.nmk.doc_requested == parsed.key {
                    self.nmk.doc = Some(parsed);
                    self.ctl.mark_render_dirty();
                }
            }
            // TUI 循环在这里之前已经消费；GUI 不产生，直接忽略。
            AppEvent::MarkdownParsed {
                ws,
                source_hash,
                outline_entries,
                preview_blocks,
            } => {
                let Some(index) = self.ctl.workspace.slot_index(ws) else {
                    return;
                };
                let document = &mut self.ctl.workspace.slots[index].document;
                if markdown_text_hash(&document.text) == source_hash {
                    document.markdown_outline_entries = outline_entries;
                    let view = self.docs.entry(ws).or_default();
                    view.markdown_preview_blocks = preview_blocks;
                    view.markdown_preview_metrics = None;
                    view.markdown_preview_metrics_page = egui::Vec2::ZERO;
                    view.markdown_preview_heading_offsets.clear();
                    view.markdown_preview_max_scroll_y = 0.0;
                }
                self.sync_document_charts(index);
                self.sync_document_math(index);
                self.sync_document_tikz(index);
                self.sync_document_typst(index);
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
                    self.chart_deps.track(
                        chart_deps::ChartDepOwner::Markdown { workspace },
                        id,
                        deps,
                    );
                }
            }
            AppEvent::ChartFilesChanged {
                owner: chart_deps::ChartDepOwner::Markdown { workspace },
                ids,
            } => self.apply_markdown_chart_files_changed(workspace, ids),
            // TUI 工作台的块由 TUI 循环消费（GUI 不登记）。
            AppEvent::MarkdownChartImageLoaded {
                workspace,
                src,
                result,
            } => {
                if let Some(index) = self.workspace_document_index(&workspace) {
                    self.apply_markdown_chart_image(index, &src, result);
                }
            }
            AppEvent::MarkdownChartCommand { ws, id, command } => {
                if let Some(index) = self.ctl.workspace.slot_index(ws) {
                    self.apply_markdown_chart_command(index, id, command);
                }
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
            AppEvent::MathTypeset {
                target,
                generation,
                results,
            } => self.apply_math_typeset(target, generation, results),
            AppEvent::MathUnavailable {
                target,
                generation,
                reason,
            } => self.apply_math_unavailable(target, generation, reason),
            AppEvent::Tikz(output) => self.apply_tikz_output(output),
            AppEvent::Typst(output) => self.apply_typst_output(output),
            AppEvent::TypstComponent(status) => self.apply_typst_component(status),
            AppEvent::MathRaster(requests) => self.apply_math_raster(requests),
            AppEvent::MathRastered { key, raster } => self.apply_math_rastered(key, raster),

            AppEvent::DocumentLoaded {
                ws,
                path,
                absolute,
                markdown_outline_collapsed,
                result,
            } => {
                let Some(index) = self.ctl.workspace.slot_index(ws) else {
                    return;
                };
                let (result, preview_blocks) = match result {
                    Ok(loaded) => (Ok(loaded.text), loaded.preview_blocks),
                    Err(error) => (Err(error), Vec::new()),
                };
                // 文本归 core，编辑器与预览归 GUI；两者是 App 上不相交的字段。
                let document = &mut self.ctl.workspace.slots[index].document;
                let view = self.docs.entry(ws).or_default();
                let left = document.absolute_path.clone();
                let applied = match document.finish_load(
                    path,
                    absolute,
                    markdown_outline_collapsed,
                    result,
                ) {
                    shared::DocumentLoad::Stale => false,
                    shared::DocumentLoad::Loaded {
                        text,
                        same_document: true,
                    } => {
                        view.editor.replace_document(&mut document.text, text);
                        true
                    }
                    shared::DocumentLoad::Loaded {
                        text,
                        same_document: false,
                    } => {
                        // 不同文件的选区与撤销基线各自独立。
                        view.editor = Default::default();
                        // 滚动位置也是：回到离开时的位置，第一次打开从头看起。
                        if let Some(left) = left {
                            let at = view.markdown_scroll_y;
                            view.markdown_scroll_of.insert(left, at);
                        }
                        let opened = document.absolute_path.as_ref();
                        let at = opened.and_then(|path| view.markdown_scroll_of.get(path));
                        view.markdown_scroll_y = at.copied().unwrap_or(0.0);
                        // 新文档的图不从上一篇的同序号图过渡。
                        view.markdown_charts.forget_diagrams();
                        // 也不沿用上一篇同序号公式、图、Typst 块的旧结果。
                        view.markdown_math = Default::default();
                        view.markdown_tikz = Default::default();
                        view.markdown_typst = Default::default();
                        document.text = text;
                        true
                    }
                    shared::DocumentLoad::Failed => {
                        view.editor = Default::default();
                        true
                    }
                };
                if applied {
                    view.markdown_preview_blocks = preview_blocks;
                    view.markdown_preview_metrics = None;
                    view.markdown_preview_metrics_page = egui::Vec2::ZERO;
                    view.markdown_preview_heading_offsets.clear();
                    view.markdown_preview_max_scroll_y = 0.0;
                    view.markdown_editor_max_scroll_y = 0.0;
                }
                self.sync_document_charts(index);
                self.sync_document_math(index);
                self.sync_document_tikz(index);
                self.sync_document_typst(index);
                self.request_document_local_images(index);
            }

            AppEvent::RuntimeFontsPrepared { settings, fonts } => {
                if self.font_settings == settings {
                    theme::apply_runtime_font_definitions(ctx, fonts);
                }
            }

            AppEvent::ScreenshotSaved { path, result } => match result {
                Ok(()) => {
                    self.last_screenshot_path = Some(path);
                }
                Err(error) => {
                    self.ctl.push_toast(
                        i18n::text_with_arg(
                            self.ctl.app_language,
                            "Screenshot failed: {error}",
                            "{error}",
                            error,
                        ),
                        ToastLevel::Error,
                    );
                }
            },
            AppEvent::ScreenshotCaptured { path, image } => {
                self.handle_screenshot_captured(ctx, path, image);
            }
            AppEvent::SetWorkspaceActionsVisible(visible) => {
                if visible != self.ctl.layer_id(LayerKind::WorkspaceActions).is_some() {
                    self.ctl.set_layer(
                        LayerKind::WorkspaceActions,
                        visible.then_some(AppLayer::WorkspaceActions),
                    );
                    self.ctl.request_app_repaint();
                }
            }

            AppEvent::ResizeImageGallery(id, size) => {
                if self.ctl.top_input_layer() == Some((id, LayerKind::ImageGallery))
                    && let Some(ScopedLayer {
                        layer: AppLayer::ImageGallery(gallery),
                        ..
                    }) = self.ctl.overlays.get_mut(id)
                {
                    gallery.window_size = Some(size.into());
                }
            }

            AppEvent::DialogAction(id, action) => self.apply_dialog_action(ctx, id, action),
            AppEvent::InputUiCommand(command) => {
                self.dispatch_ui_command(ctx, command);
            }

            AppEvent::WorkspaceAction(path, action) => {
                self.handle_workspace_action(&path, action);
            }

            AppEvent::ProcessPendingMarkdownReparse => {
                self.process_pending_markdown_reparse(ctx);
            }
            AppEvent::ProcessPendingMarkdownOutlineCollapse => {
                self.process_pending_markdown_outline_collapse();
            }

            AppEvent::ProcessPendingInputRepaint => {
                self.process_pending_input_repaint(ctx);
            }

            AppEvent::AdvancePomodoroAnimation => self.advance_pomodoro_animation(ctx),

            AppEvent::LivePanelView(event) => self.apply_live_panel_view_event(event),
            _ => unreachable!("workspace event already consumed"),
        }
    }
}

pub(super) use shared::dispatch::*;
