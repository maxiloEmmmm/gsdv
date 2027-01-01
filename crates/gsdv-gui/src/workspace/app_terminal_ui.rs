//! Terminal 和 Helix 抽屉 surface。
//!
//! 该模块负责 terminal host 的绘制、点击输出处理和 Helix 抽屉启动 glue。

use super::app_agent_menu::grid_entries;
use super::app_quick::Under;
use super::*;
use egui_antd as ant;

/// 返回终端启动中提示，适用于 host 异步创建但还没返回结果的窗口。
pub(super) fn terminal_pending_message_for_kind(kind: TerminalSurfaceKind) -> &'static str {
    match kind {
        TerminalSurfaceKind::Agent => "Starting Agent terminal...",
        TerminalSurfaceKind::Workspace => "Starting workspace terminal...",
        TerminalSurfaceKind::Helix => "Starting Helix...",
    }
}

/// 返回终端失败提示，避免 Helix 复用 Agent/Codex 的排查文案。
pub(super) fn terminal_error_hint_for_kind(kind: TerminalSurfaceKind) -> &'static str {
    match kind {
        TerminalSurfaceKind::Agent => {
            "Check that the configured shell or Codex command is available."
        }
        TerminalSurfaceKind::Workspace => "Check that the configured shell is available.",
        TerminalSurfaceKind::Helix => "Check that the Helix executable `hx` is available.",
    }
}

/// 绘制终端启动中的占位视图，适用于后台 spawn 还未完成的短暂状态。
fn terminal_pending_panel(ui: &mut Ui, message: &str) {
    ui.centered_and_justified(|ui| {
        ant::typography(ui, ant::TextKind::Secondary, message);
    });
}

/// 绘制手动停止后的 Agent 占位区，并返回用户是否请求重新开启。
///
/// 适用场景：tab 保留但 PTY 已停止，或用户停掉的 NMK 节点被打开（O-52）。示例：点击“开启 Agent” -> true。
pub(super) fn agent_stopped_panel(ui: &mut Ui, language: AppLanguage) -> bool {
    let mut start_requested = false;
    ui.centered_and_justified(|ui| {
        ui.vertical_centered(|ui| {
            ant::typography(
                ui,
                ant::TextKind::Secondary,
                i18n::text(language, "Agent is stopped."),
            );
            ui.add_space(10.0);
            start_requested = ui
                .add(ant::Button::primary(i18n::text(language, "Start agent")))
                .clicked();
        });
    });
    start_requested
}

/// 在终端右键菜单绘制 `runtime_settings.agent_quick_replies`；列表为空时什么也不画。
///
/// 示例：`["ok", "next"]`，点击 next -> `Some("next")`；`[]` -> None。
pub(super) fn agent_quick_reply_menu<'a>(ui: &mut Ui, replies: &'a [String]) -> Option<&'a str> {
    if replies.is_empty() {
        return None;
    }
    let mut selected = None;
    ui.horizontal_wrapped(|ui| {
        for reply in replies {
            if ui
                .add(ant::Button::new(reply.as_str()).size(ant::Size::Small))
                .clicked()
            {
                selected = Some(reply.as_str());
                ui.close();
            }
        }
    });
    selected
}

/// 快捷回复行里按钮与上面分隔线之间的空（pt）；下面的空由中间区域的边框留出，同样大小。
const QUICK_REPLY_PAD: f32 = 3.0;

/// 把 `ui` 剩余区域分成上方的 Agent 区与底部唯一的一行快捷回复按钮。
/// 列表为空时不画这一行，Agent 区占满；`enabled` 为 false（没有活动 Agent 终端）时按钮变暗、不可点。
/// Agent 区总在同一个子 Ui 里绘制，列表空 / 非空切换时终端控件 id 不变。
///
/// 示例：`["ok", "next"]`，点 next -> `(content 结果, Some("next"))`；`[]` -> `(content 结果, None)`。
pub(super) fn with_agent_quick_reply_row<R>(
    ui: &mut Ui,
    replies: &[String],
    enabled: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> (R, Option<String>) {
    let area = ui.available_rect_before_wrap();
    let row_height = if replies.is_empty() {
        0.0
    } else {
        let button = ant::ThemeMetrics::current(ui).height(ant::Size::Small);
        (button + QUICK_REPLY_PAD).min(area.height())
    };
    let split_y = area.bottom() - row_height;
    let content_rect = Rect::from_min_max(area.min, egui::pos2(area.right(), split_y));
    let row_rect = Rect::from_min_max(egui::pos2(area.left(), split_y), area.max);
    let mut content_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("agent-quick-reply-content")
            .max_rect(content_rect)
            .layout(*ui.layout()),
    );
    content_ui.set_clip_rect(content_rect.intersect(ui.clip_rect()));
    let output = content(&mut content_ui);
    let mut selected = None;
    if row_height > 0.0 {
        let mut row_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("agent-quick-reply-row")
                .max_rect(row_rect.shrink2(Vec2::new(8.0, 0.0)))
                .layout(Layout::left_to_right(Align::Max)),
        );
        row_ui.set_clip_rect(row_rect.intersect(ui.clip_rect()));
        ui.painter().hline(
            row_rect.x_range(),
            row_rect.top(),
            Stroke::new(1.0, theme::border()),
        );
        for reply in replies {
            if row_ui
                .add_enabled(
                    enabled,
                    ant::Button::new(reply.as_str()).size(ant::Size::Small),
                )
                .clicked()
            {
                selected = Some(reply.clone());
            }
        }
    }
    // 整块区域由本函数占用，父 Ui 的光标越过它（不注册控件，不挡点击）。
    ui.advance_cursor_after_rect(area);
    (output, selected)
}

impl GsdvGuiApp {
    pub(super) fn terminal_host_surface(&mut self, ui: &mut Ui, kind: TerminalSurfaceKind) {
        if kind == TerminalSurfaceKind::Agent {
            let slot = self.ctl.active_agent_slot();
            self.agent_terminal_host_surface(ui, slot, None, false);
            return;
        }
        self.ensure_terminal_host(kind);
        // The drawer owns keys only when it was on top at the input snapshot.
        let accept_input = kind == TerminalSurfaceKind::Workspace
            && matches!(self.frame_input_layer, Some((_, LayerKind::Terminal)))
            && !self.suppress_default_agent_input;
        let agent_shortcut_scope = self.agent_terminal_shortcut_scope();
        let request_focus = accept_input;
        self.respawn_exited_terminal_host(kind);
        let agent_slot = self
            .ctl
            .workspace
            .slots
            .get(self.ctl.active_workspace())
            .map(|slot| &slot.agent_slot)
            .cloned()
            .unwrap_or(AgentSlotId::Main);
        let spawn_key = TerminalSpawnKey {
            ws: self.ctl.active_workspace_id(),
            workspace_path: self
                .ctl
                .workspace
                .slots
                .get(self.ctl.active_workspace())
                .map(|slot| &slot.data)
                .map(|workspace| workspace.path.clone())
                .unwrap_or_default(),
            kind,
            agent_slot: agent_slot.clone(),
        };
        let spawn_pending = self
            .ctl
            .workspace
            .slots
            .iter()
            .any(|slot| slot.terminal_spawns.contains(&spawn_key));
        let active_index = self.ctl.active_workspace();
        let Some(hosts) = self
            .ctl
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.terminals)
        else {
            return;
        };
        let (host, error) = match kind {
            TerminalSurfaceKind::Agent => {
                let slot = hosts.agents.entry(agent_slot.clone()).or_default();
                (slot.host.as_mut(), slot.error.clone())
            }
            TerminalSurfaceKind::Workspace => {
                (hosts.workspace.as_mut(), hosts.workspace_error.clone())
            }
            TerminalSurfaceKind::Helix => (hosts.helix.as_mut(), hosts.helix_error.clone()),
        };
        let Some(host) = host else {
            if spawn_pending {
                terminal_pending_panel(
                    ui,
                    i18n::text(
                        self.ctl.app_language,
                        terminal_pending_message_for_kind(kind),
                    ),
                );
                return;
            }
            let retry = terminal_error_panel(
                ui,
                match kind {
                    TerminalSurfaceKind::Agent => "Agent terminal failed to start",
                    TerminalSurfaceKind::Workspace => "Workspace terminal failed to start",
                    TerminalSurfaceKind::Helix => "Helix failed to start",
                },
                error.as_deref().unwrap_or("No backend error was reported."),
                terminal_error_hint_for_kind(kind),
                self.ctl.app_language,
            );
            let active_index = self.ctl.active_workspace();
            if retry
                && let Some(hosts) = self
                    .ctl
                    .workspace
                    .slots
                    .get_mut(active_index)
                    .map(|slot| &mut slot.terminals)
            {
                match kind {
                    TerminalSurfaceKind::Agent => {
                        hosts.agents.entry(agent_slot).or_default().error = None;
                    }
                    TerminalSurfaceKind::Workspace => hosts.workspace_error = None,
                    TerminalSurfaceKind::Helix => hosts.helix_error = None,
                }
            }
            return;
        };
        let terminal_size = Vec2::new(ui.available_width(), ui.available_height().max(1.0));
        let theme_mode = self.ctl.workspace.theme_mode;
        let terminal_font_size = terminal_font_size_for_kind(&self.font_settings, kind);
        let terminal_output = ui.allocate_ui(terminal_size, |ui| {
            let shortcut_scope = match kind {
                TerminalSurfaceKind::Agent => agent_shortcut_scope,
                TerminalSurfaceKind::Workspace => {
                    TerminalInputShortcutScope::WorkspaceDrawerSurface
                }
                TerminalSurfaceKind::Helix => TerminalInputShortcutScope::HelixDrawerSurface,
            };
            let host_output = host.ui(
                ui,
                theme_mode,
                terminal_font_size,
                request_focus,
                accept_input,
                shortcut_scope,
                InputRoute::Pty,
            );
            let agent_exit = if kind == TerminalSurfaceKind::Agent && host.launched_with_resume() {
                host.take_abnormal_agent_exit()
            } else {
                None
            };
            (agent_exit, host_output)
        });
        let (agent_exit, host_output) = terminal_output.inner;
        if let Some(host_output) = host_output.as_ref() {
            self.quick_note_terminal(ui, host_output, None, None);
        }
        if let Some(output) = host_output
            && let Some(click) = output.output_click
        {
            self.handle_terminal_output_click(
                ui.ctx(),
                click,
                output.output_click_copy_only,
                self.ctl
                    .agent_slot_helix_work_dir(self.ctl.active_workspace(), &agent_slot),
            );
        }
        if let Some(exit) = agent_exit
            && self.active_app_dialog().is_none()
        {
            self.ctl
                .set_active_app_dialog(Some(AppDialog::AgentExitedAbnormally { exit }));
        }
    }

    /// Note what a right click on a terminal was on: an Agent's own entries, or a program that takes
    /// the mouse. Example: Codex in the only pane -> [Stop agent, …, Layout ▸]; Helix -> the click
    /// is its own.
    fn quick_note_terminal(
        &mut self,
        ui: &Ui,
        output: &super::super::terminal_host::TerminalHostUiOutput,
        slot: Option<&AgentSlotId>,
        pane: Option<(usize, usize, &AgentSurfaceSnapshot)>,
    ) {
        if output.response.contains_pointer() && ui.input(|input| input.pointer.secondary_clicked())
        {
            self.quick_under = match slot {
                _ if output.takes_mouse => Under::Program,
                Some(slot) => Under::Tiles(self.agent_tiles(slot, pane)),
                None => Under::Nothing,
            };
        }
    }

    /// Draws one Agent terminal slot, allowing multiple visible columns.
    pub(super) fn agent_terminal_host_surface(
        &mut self,
        ui: &mut Ui,
        agent_slot: AgentSlotId,
        grid_menu: Option<AgentGridMenuContext<'_>>,
        force_input: bool,
    ) {
        if self
            .ctl
            .agent_slot_manually_stopped(self.ctl.active_workspace(), &agent_slot)
        {
            if agent_stopped_panel(ui, self.ctl.app_language) {
                self.queue_frontend_event(AppEvent::Workspace(
                    WorkspaceEvent::AgentStartRequested {
                        ws: self.ctl.active_workspace_id(),
                        agent_slot,
                    },
                ));
            }
            return;
        }
        self.ctl
            .ensure_agent_terminal_host(self.ctl.active_workspace(), &agent_slot);
        let focused_slot = self.ctl.focused_agent_slot(self.ctl.active_workspace());
        let slot_accepts_input = force_input || focused_slot.as_ref() == Some(&agent_slot);
        let accept_input = slot_accepts_input && self.center_surface_accepts_keyboard_input();
        let agent_shortcut_scope = self.agent_terminal_shortcut_scope();
        // 面板里的 mermaid 图拿着键盘时不抢回焦点；终端没焦点也就不读按键（见 `DesktopTerminal::ui`）。
        let request_focus = accept_input && !self.agent_terminal_yields_to_panel_diagram(ui.ctx());
        self.respawn_exited_agent_terminal_host(&agent_slot);
        let spawn_key = TerminalSpawnKey {
            ws: self.ctl.active_workspace_id(),
            workspace_path: self
                .ctl
                .workspace
                .slots
                .get(self.ctl.active_workspace())
                .map(|slot| &slot.data)
                .map(|workspace| workspace.path.clone())
                .unwrap_or_default(),
            kind: TerminalSurfaceKind::Agent,
            agent_slot: agent_slot.clone(),
        };
        let spawn_pending = self
            .ctl
            .workspace
            .slots
            .iter()
            .any(|slot| slot.terminal_spawns.contains(&spawn_key));
        let active_index = self.ctl.active_workspace();
        let Some(hosts) = self
            .ctl
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.terminals)
        else {
            return;
        };
        let slot = hosts.agents.entry(agent_slot.clone()).or_default();
        let error = slot.error.clone();
        let Some(host) = slot.host.as_mut() else {
            if spawn_pending {
                terminal_pending_panel(
                    ui,
                    i18n::text(
                        self.ctl.app_language,
                        terminal_pending_message_for_kind(TerminalSurfaceKind::Agent),
                    ),
                );
                return;
            }
            let retry = terminal_error_panel(
                ui,
                "Agent terminal failed to start",
                error.as_deref().unwrap_or("No backend error was reported."),
                terminal_error_hint_for_kind(TerminalSurfaceKind::Agent),
                self.ctl.app_language,
            );
            let active_index = self.ctl.active_workspace();
            if retry
                && let Some(hosts) = self
                    .ctl
                    .workspace
                    .slots
                    .get_mut(active_index)
                    .map(|slot| &mut slot.terminals)
            {
                hosts.agents.entry(agent_slot).or_default().error = None;
            }
            return;
        };
        let terminal_size = Vec2::new(ui.available_width(), ui.available_height().max(1.0));
        let theme_mode = self.ctl.workspace.theme_mode;
        let terminal_font_size =
            terminal_font_size_for_kind(&self.font_settings, TerminalSurfaceKind::Agent);
        let quick_replies = self.ctl.runtime_settings.agent_quick_replies.clone();
        let terminal_output = ui.allocate_ui(terminal_size, |ui| {
            let host_output = host.ui(
                ui,
                theme_mode,
                terminal_font_size,
                request_focus,
                accept_input,
                agent_shortcut_scope,
                InputRoute::Pty,
            );
            let agent_exit = if host.launched_with_resume() {
                host.take_abnormal_agent_exit()
            } else {
                None
            };
            (agent_exit, host_output)
        });
        let (agent_exit, host_output) = terminal_output.inner;
        let mut quick_reply = None;
        let mut agent_tab_action = None;
        if let Some(host_output) = host_output.as_ref() {
            let pane = grid_menu
                .as_ref()
                .map(|grid| (grid.row_index, grid.column_index, grid.workspace));
            self.quick_note_terminal(ui, host_output, Some(&agent_slot), pane);
            // A program that takes the mouse keeps this menu beside its own click.
            if slot_accepts_input && host_output.takes_mouse {
                ant::context_menu(ui, &host_output.response, |ui| {
                    quick_reply = agent_quick_reply_menu(ui, &quick_replies);
                    if let Some((row, column, workspace)) = pane {
                        // 回复列表为空时上面没有内容，不画分隔线。
                        if !quick_replies.is_empty() {
                            ant::divider(ui, None);
                        }
                        let entries = grid_entries(row, column, workspace, self.ctl.app_language);
                        menu_rows(ui, &entries, &mut agent_tab_action);
                    }
                });
            }
        }
        if let Some(reply) = quick_reply {
            self.submit_active_agent_quick_reply(reply);
        }
        if let Some(action) = agent_tab_action {
            self.ctl.handle_agent_tab_action(action);
        }
        if let Some(output) = host_output
            && let Some(click) = output.output_click
        {
            self.handle_terminal_output_click(
                ui.ctx(),
                click,
                output.output_click_copy_only,
                self.ctl
                    .agent_slot_helix_work_dir(self.ctl.active_workspace(), &agent_slot),
            );
        }
        if let Some(exit) = agent_exit
            && self.active_app_dialog().is_none()
        {
            self.ctl
                .set_active_app_dialog(Some(AppDialog::AgentExitedAbnormally { exit }));
        }
    }

    /// Handles a clicked Agent terminal output token.
    pub(super) fn handle_terminal_output_click(
        &mut self,
        ctx: &egui::Context,
        click: TerminalOutputClick,
        copy_only: bool,
        helix_work_dir: Option<PathBuf>,
    ) {
        if copy_only {
            self.copy_terminal_output_click(ctx, &click);
            return;
        }
        match click {
            TerminalOutputClick::PathCandidate(click) => {
                self.ctl.spawn_terminal_output_path_classify_task(
                    self.ctl.active_workspace(),
                    click,
                    helix_work_dir,
                );
            }
            TerminalOutputClick::FileLine(click) => {
                self.ctl.open_terminal_file_line(click, helix_work_dir);
            }
            TerminalOutputClick::RevealPath(path) => {
                self.ctl.spawn_reveal_path_task(path);
            }
            TerminalOutputClick::Url(url) => self.ctl.open_terminal_url_in_browser(&url),
        }
    }

    /// Copies the resolved Agent terminal output target without opening it.
    pub(super) fn copy_terminal_output_click(
        &mut self,
        ctx: &egui::Context,
        click: &TerminalOutputClick,
    ) {
        let Some(text) = (match click {
            TerminalOutputClick::FileLine(click) => self
                .ctl
                .terminal_file_line_click_target(click)
                .map(|(_, target)| target),
            TerminalOutputClick::PathCandidate(click) => self
                .ctl
                .terminal_file_line_click_target(click)
                .map(|(_, target)| target),
            TerminalOutputClick::RevealPath(path) => Some(path.display().to_string()),
            TerminalOutputClick::Url(url) => Some(url.clone()),
        }) else {
            return;
        };
        ctx.copy_text(text);
    }

    pub(super) fn ensure_terminal_host(&mut self, kind: TerminalSurfaceKind) {
        self.ctl
            .spawn_terminal_host_for_workspace(self.ctl.active_workspace(), kind);
    }

    /// Recreates a terminal host after its child process exits.
    pub(super) fn respawn_exited_terminal_host(&mut self, kind: TerminalSurfaceKind) {
        let agent_slot = self
            .ctl
            .workspace
            .slots
            .get(self.ctl.active_workspace())
            .map(|slot| &slot.agent_slot)
            .cloned()
            .unwrap_or(AgentSlotId::Main);
        let Some(hosts) = self
            .ctl
            .workspace
            .slots
            .get(self.ctl.active_workspace())
            .map(|slot| &slot.terminals)
        else {
            return;
        };
        let exited = match kind {
            TerminalSurfaceKind::Agent => hosts
                .agents
                .get(&agent_slot)
                .and_then(|slot| slot.host.as_ref())
                .is_some_and(|host| host.has_exited()),
            TerminalSurfaceKind::Workspace => hosts
                .workspace
                .as_ref()
                .is_some_and(|host| host.has_exited()),
            TerminalSurfaceKind::Helix => false,
        };
        if exited {
            if kind == TerminalSurfaceKind::Agent {
                self.ctl.set_agent_slot_activity(
                    self.ctl.active_workspace(),
                    &agent_slot,
                    WorkspaceActivity::Unknown,
                );
            }
            let active_index = self.ctl.active_workspace();
            let Some(hosts) = self
                .ctl
                .workspace
                .slots
                .get_mut(active_index)
                .map(|slot| &mut slot.terminals)
            else {
                return;
            };
            match kind {
                TerminalSurfaceKind::Agent => {
                    hosts.agents.entry(agent_slot).or_default().host = None;
                }
                TerminalSurfaceKind::Workspace => hosts.workspace = None,
                TerminalSurfaceKind::Helix => {}
            }
            self.ctl
                .spawn_terminal_host_for_workspace(self.ctl.active_workspace(), kind);
        }
    }

    /// Recreates one Agent terminal host after its child process exits.
    pub(super) fn respawn_exited_agent_terminal_host(&mut self, agent_slot: &AgentSlotId) {
        let Some(hosts) = self
            .ctl
            .workspace
            .slots
            .get(self.ctl.active_workspace())
            .map(|slot| &slot.terminals)
        else {
            return;
        };
        let exited = hosts
            .agents
            .get(agent_slot)
            .and_then(|slot| slot.host.as_ref())
            .is_some_and(|host| host.has_exited());
        if !exited {
            return;
        }
        self.ctl.set_agent_slot_activity(
            self.ctl.active_workspace(),
            agent_slot,
            WorkspaceActivity::Unknown,
        );
        let active_index = self.ctl.active_workspace();
        let Some(hosts) = self
            .ctl
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.terminals)
        else {
            return;
        };
        hosts.agents.entry(agent_slot.clone()).or_default().host = None;
        self.ctl
            .ensure_agent_terminal_host(self.ctl.active_workspace(), agent_slot);
    }

    pub(super) fn helix_host_surface(&mut self, ui: &mut Ui) {
        let active_index = self.ctl.active_workspace();
        let Some(hosts) = self
            .ctl
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.terminals)
        else {
            return;
        };
        let restart_spec = hosts
            .helix
            .as_ref()
            .filter(|host| host.has_exited())
            .and_then(|host| host.helix_spec().cloned());
        if let Some(spec) = restart_spec {
            hosts.helix = None;
            self.ctl
                .ensure_helix_host(spec, HelixReusePolicy::ExactTarget);
        }
        let spawn_key = TerminalSpawnKey {
            ws: self.ctl.active_workspace_id(),
            workspace_path: self
                .ctl
                .workspace
                .slots
                .get(self.ctl.active_workspace())
                .map(|slot| &slot.data)
                .map(|workspace| workspace.path.clone())
                .unwrap_or_default(),
            kind: TerminalSurfaceKind::Helix,
            agent_slot: AgentSlotId::Main,
        };
        let spawn_pending = self
            .ctl
            .workspace
            .slots
            .iter()
            .any(|slot| slot.terminal_spawns.contains(&spawn_key));
        // Helix owns keys only when it was on top at the input snapshot.
        let accept_input = matches!(self.frame_input_layer, Some((_, LayerKind::Helix)))
            && !self.suppress_default_agent_input;
        let active_index = self.ctl.active_workspace();
        let Some(hosts) = self
            .ctl
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.terminals)
        else {
            return;
        };
        let Some(host) = hosts.helix.as_mut() else {
            if spawn_pending {
                terminal_pending_panel(
                    ui,
                    i18n::text(
                        self.ctl.app_language,
                        terminal_pending_message_for_kind(TerminalSurfaceKind::Helix),
                    ),
                );
                return;
            }
            let retry = terminal_error_panel(
                ui,
                "Helix failed to start",
                hosts
                    .helix_error
                    .as_deref()
                    .unwrap_or("No backend error was reported."),
                terminal_error_hint_for_kind(TerminalSurfaceKind::Helix),
                self.ctl.app_language,
            );
            if retry {
                hosts.helix_error = None;
            }
            return;
        };
        let terminal_size = Vec2::new(ui.available_width(), ui.available_height().max(1.0));
        let theme_mode = self.ctl.workspace.theme_mode;
        let terminal_font_size =
            effective_surface_font_size(&self.font_settings, &self.font_settings.terminal);
        ui.allocate_ui(terminal_size, |ui| {
            let _ = host.ui(
                ui,
                theme_mode,
                terminal_font_size,
                accept_input,
                accept_input,
                TerminalInputShortcutScope::HelixDrawerSurface,
                InputRoute::Pty,
            );
        });
    }

    /// 向当前 Agent slot 直接提交一条快捷回复。
    pub(super) fn submit_active_agent_quick_reply(&mut self, text: &str) -> bool {
        let Some(slot_id) = self.ctl.focused_agent_slot(self.ctl.active_workspace()) else {
            return false;
        };
        self.submit_agent_quick_reply(&slot_id, text)
    }

    /// 向指定 Agent slot 直接提交一条快捷回复。
    ///
    /// 适用场景：Workflow Agent 不属于普通网格焦点。例：右键“继续” -> 当前 Workflow slot。
    pub(super) fn submit_agent_quick_reply(&mut self, slot_id: &AgentSlotId, text: &str) -> bool {
        self.ctl
            .ensure_agent_terminal_host(self.ctl.active_workspace(), slot_id);
        let active_index = self.ctl.active_workspace();
        let Some(host) = self
            .ctl
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.terminals)
            .and_then(|hosts| hosts.agents.get_mut(slot_id))
            .and_then(|slot| slot.host.as_mut())
        else {
            return false;
        };
        // 触发条件：右键菜单需要把预设短语作为完整请求提交给 Agent。
        // 不能走普通字节输入：Codex 新 keymap 下裸 \r 可能是 Ctrl+M 换行。
        // 防止菜单项只把文本写进输入框，却没有真正发起请求。
        host.paste_text(text);
        host.submit_current_input();
        true
    }
}
