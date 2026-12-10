use super::*;
/// Shared extra tools operations for a workspace event loop.
pub trait ExtraToolsActions: WorkspaceHost {
    /// 关闭外置工具 modal。
    fn close_extra_tools(&mut self) {
        self.set_layer(LayerKind::ExtraTools, None);
    }
    /// 标记下一帧需要重新扫描外置工具。
    fn mark_extra_tools_scan_due(&mut self) {
        self.extra_tools.next_scan_at = Instant::now();
    }
    /// 返回外置工具是否有到期事件需要进入 AppEvent。
    fn extra_tools_event_due(&self) -> bool {
        if self.layer(LayerKind::ExtraTools).is_none() {
            return false;
        }
        self.extra_tools_scan_due() || self.extra_tools_value_refresh_due()
    }
    /// 返回下一次外置工具后台工作需要唤醒 UI 的延迟。
    fn next_extra_tools_delay(&self) -> Option<Duration> {
        if self.layer(LayerKind::ExtraTools).is_none() {
            return None;
        }
        let mut next = Some(
            self.extra_tools
                .next_scan_at
                .saturating_duration_since(Instant::now()),
        );
        for card in self.extra_tool_cards() {
            if card.processing || card.value_in_flight {
                continue;
            }
            if let Some(due_at) = card.next_value_refresh_at {
                next = min_optional_duration(
                    next,
                    Some(due_at.saturating_duration_since(Instant::now())),
                );
            }
        }
        next
    }
    /// 派发外置工具扫描和 value 刷新任务。
    fn process_extra_tools(&mut self, ctx: &Self::Context) {
        if self.extra_tools_scan_due() {
            self.spawn_extra_tools_scan_task(ctx);
        }
        self.spawn_due_extra_tool_value_tasks(ctx);
    }
    /// 合并外置工具扫描结果。
    fn apply_extra_tools_scan_result(
        &mut self,
        _ctx: &Self::Context,
        workspace_path: Option<PathBuf>,
        result: Result<ExtraToolsScanResult, String>,
    ) {
        self.extra_tools.scan_in_flight = false;
        let now = Instant::now();
        self.extra_tools.next_scan_at = now + EXTRA_TOOLS_SCAN_INTERVAL;
        self.extra_tools.scanned_workspace_path = workspace_path;
        match result {
            Ok(result) => {
                let notifications = extra_tool_scan_error_lines(&result);
                Self::merge_extra_tool_cards(&mut self.extra_tools.global, result.global);
                Self::merge_extra_tool_cards(&mut self.extra_tools.workspace, result.workspace);
                for notification in notifications {
                    self.push_notification_line(notification);
                }
            }
            Err(error) => {
                self.push_notification_line(format!("[extra-tools] scan failed: {error}"));
                self.push_toast(
                    i18n::text(self.app_language, "Extra tools scan failed"),
                    ToastLevel::Error,
                );
            }
        }
        self.request_app_repaint();
    }
    /// 合并单个 value 刷新结果。
    fn apply_extra_tool_value_result(
        &mut self,
        _ctx: &Self::Context,
        key: ExtraToolKey,
        result: Result<String, String>,
    ) {
        let mut notification = None;
        if let Some(card) = self.extra_tool_card_mut(&key) {
            card.value_in_flight = false;
            match result {
                Ok(value) => {
                    card.value = value;
                    card.error = None;
                    card.next_value_refresh_at = card
                        .metadata
                        .as_ref()
                        .and_then(|metadata| extra_tool_next_refresh(metadata, Instant::now()));
                }
                Err(error) => {
                    card.error = Some(error.clone());
                    notification = Some(format!(
                        "[extra-tools] value failed for {}: {error}",
                        card.label
                    ));
                    card.next_value_refresh_at = card
                        .metadata
                        .as_ref()
                        .and_then(|metadata| extra_tool_next_refresh(metadata, Instant::now()));
                }
            }
        }
        if let Some(notification) = notification {
            self.push_notification_line(notification);
        }
        self.request_app_repaint();
    }
    /// 合并 action 执行结果并触发一次 value 刷新。
    fn apply_extra_tool_action_result(
        &mut self,
        ctx: &Self::Context,
        key: ExtraToolKey,
        action: String,
        result: ExtraToolActionResult,
    ) {
        let mut refresh_key = None;
        let mut label = None;
        if let Some(card) = self.extra_tool_card_mut(&key) {
            card.processing = false;
            card.running_action = None;
            card.action_control = None;
            card.error = result.error.clone();
            card.next_value_refresh_at = Some(Instant::now());
            refresh_key = Some(card.key.clone());
            label = Some(card.label.clone());
        }
        let label = label.unwrap_or_else(|| key.path.display().to_string());
        self.push_extra_tool_action_notifications(&label, &action, &result);
        if let Some(refresh_key) = refresh_key {
            self.spawn_extra_tool_value_task(ctx, refresh_key);
        }
        self.request_app_repaint();
    }
    /// 判断是否需要发起目录扫描。
    fn extra_tools_scan_due(&self) -> bool {
        if self.extra_tools.scan_in_flight {
            return false;
        }
        let workspace_path = self
            .current_workspace()
            .map(|workspace| workspace.path.clone());
        self.extra_tools.scanned_workspace_path != workspace_path
            || Instant::now() >= self.extra_tools.next_scan_at
    }
    /// 判断是否有 card 的 value 刷新已到期。
    fn extra_tools_value_refresh_due(&self) -> bool {
        let now = Instant::now();
        self.extra_tool_cards().any(|card| {
            !card.processing
                && !card.value_in_flight
                && card
                    .next_value_refresh_at
                    .is_some_and(|due_at| now >= due_at)
        })
    }
    /// 迭代当前所有外置工具 card。
    fn extra_tool_cards(&self) -> impl Iterator<Item = &ExtraToolCard> {
        self.extra_tools
            .global
            .iter()
            .chain(self.extra_tools.workspace.iter())
    }
    /// 查找可修改的外置工具 card。
    fn extra_tool_card_mut(&mut self, key: &ExtraToolKey) -> Option<&mut ExtraToolCard> {
        let state_parts = &mut **self;
        state_parts
            .extra_tools
            .global
            .iter_mut()
            .chain(state_parts.extra_tools.workspace.iter_mut())
            .find(|card| &card.key == key)
    }
    /// 启动目录扫描后台任务。
    fn spawn_extra_tools_scan_task(&mut self, _ctx: &Self::Context) {
        if self.extra_tools.scan_in_flight {
            return;
        }
        self.extra_tools.scan_in_flight = true;
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        let network_settings = self.workspace.network_settings.clone();
        let workspace_path = self
            .current_workspace()
            .map(|workspace| workspace.path.clone());
        let workspace_path_for_event = workspace_path.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = scan_extra_tools(workspace_path, network_settings).await;
            let _ = tx.send(AppEvent::ExtraToolsScanned {
                workspace_path: workspace_path_for_event,
                result,
            });
            repaint_ctx.request_repaint();
        });
        self.request_app_repaint();
    }
    /// 启动所有到期 value 刷新任务。
    fn spawn_due_extra_tool_value_tasks(&mut self, ctx: &Self::Context) {
        let now = Instant::now();
        let keys = self
            .extra_tool_cards()
            .filter(|card| {
                !card.processing
                    && !card.value_in_flight
                    && card
                        .next_value_refresh_at
                        .is_some_and(|due_at| now >= due_at)
            })
            .map(|card| card.key.clone())
            .collect::<Vec<_>>();
        for key in keys {
            self.spawn_extra_tool_value_task(ctx, key);
        }
    }
    /// 启动单个 value 刷新任务。
    fn spawn_extra_tool_value_task(&mut self, _ctx: &Self::Context, key: ExtraToolKey) {
        let Some(card) = self.extra_tool_card_mut(&key) else {
            return;
        };
        if card.value_in_flight {
            return;
        }
        card.value_in_flight = true;
        card.next_value_refresh_at = None;
        let script = ExtraToolScriptRef::from_card(card);
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        let network_settings = self.workspace.network_settings.clone();
        let workspace_path = self
            .current_workspace()
            .map(|workspace| workspace.path.clone());
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result =
                run_extra_tool_value(&script, workspace_path.as_deref(), &network_settings).await;
            let _ = tx.send(AppEvent::ExtraToolValueLoaded {
                key: script.key,
                result,
            });
            repaint_ctx.request_repaint();
        });
        self.request_app_repaint();
    }
    /// 启动单个 action 后台任务。
    fn start_extra_tool_action(&mut self, _ctx: &Self::Context, key: ExtraToolKey, action: String) {
        let workspace_path = self
            .current_workspace()
            .map(|workspace| workspace.path.clone());
        let Some(card) = self.extra_tool_card_mut(&key) else {
            return;
        };
        if card.processing {
            return;
        }
        let (cancel_tx, cancel_rx) = oneshot::channel();
        card.processing = true;
        card.running_action = Some(action.clone());
        card.action_control = Some(ExtraToolActionControl { cancel_tx });
        card.error = None;
        let input = if card
            .metadata
            .as_ref()
            .is_some_and(|metadata| metadata.input_need)
        {
            Some(card.input.clone())
        } else {
            None
        };
        let script = ExtraToolScriptRef::from_card(card);
        let tx = self.events.clone();
        let repaint_ctx = self.port.clone();

        let network_settings = self.workspace.network_settings.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = run_extra_tool_action(
                &script,
                &action,
                input.as_deref(),
                workspace_path.as_deref(),
                &network_settings,
                cancel_rx,
            )
            .await;
            let _ = tx.send(AppEvent::ExtraToolActionFinished {
                key: script.key,
                action,
                result,
            });
            repaint_ctx.request_repaint();
        });
        self.request_app_repaint();
    }
    /// 请求中断当前 action。
    fn interrupt_extra_tool_action(&mut self, _ctx: &Self::Context, key: ExtraToolKey) {
        let mut label = None;
        if let Some(card) = self.extra_tool_card_mut(&key) {
            label = Some(card.label.clone());
            if let Some(control) = card.action_control.take() {
                control.interrupt();
            }
        }
        if let Some(label) = label {
            self.push_notification_line(format!("[extra-tools] interrupt requested for {label}"));
        }
        self.request_app_repaint();
    }
    /// 保留用户输入和运行状态后合并扫描结果。
    fn merge_extra_tool_cards(current: &mut Vec<ExtraToolCard>, scanned: Vec<ExtraToolCard>) {
        let mut previous = current
            .drain(..)
            .map(|card| (card.key.clone(), card))
            .collect::<BTreeMap<_, _>>();
        *current = scanned
            .into_iter()
            .map(|mut card| {
                if let Some(mut old) = previous.remove(&card.key) {
                    card.input = old.input;
                    card.processing = old.processing;
                    card.running_action = old.running_action.take();
                    card.action_control = old.action_control.take();
                    if old.processing {
                        card.value = old.value;
                    }
                }
                card
            })
            .collect();
    }
    /// 将 action stdout/stderr/退出状态写入通知栏。
    fn push_extra_tool_action_notifications(
        &mut self,
        label: &str,
        action: &str,
        result: &ExtraToolActionResult,
    ) {
        if !result.stdout.trim().is_empty() {
            self.push_notification_block("[extra-tools stdout]", label, action, &result.stdout);
        }
        if !result.stderr.trim().is_empty() {
            self.push_notification_block("[extra-tools stderr]", label, action, &result.stderr);
        }
        let status = if result.succeeded() {
            "success"
        } else if result.interrupted {
            "interrupted"
        } else {
            "failed"
        };
        let detail = result
            .error
            .as_deref()
            .unwrap_or(result.status_text.as_str());
        self.push_notification_line(format!(
            "[extra-tools] {label} action {action}: {status} ({detail})"
        ));
        if result.succeeded() {
            self.push_toast(format!("{label}: {action} done"), ToastLevel::Success);
        } else {
            self.push_toast(format!("{label}: {action} failed"), ToastLevel::Error);
        }
    }
    /// 按行写入多行通知，避免超长文本挤在一行。
    fn push_notification_block(&mut self, prefix: &str, label: &str, action: &str, text: &str) {
        for line in text.lines() {
            self.push_notification_line(format!("{prefix} {label} {action}: {line}"));
        }
    }
}
impl<H: WorkspaceHost> ExtraToolsActions for H {}
