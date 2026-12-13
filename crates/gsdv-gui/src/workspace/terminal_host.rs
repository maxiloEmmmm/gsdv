use crate::workspace::theme as gui_theme;
use alacritty_terminal::event::{Event as PtyEvent, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color as terminal_color_table;
use alacritty_terminal::term::{self, TermMode};
use alacritty_terminal::vte::ansi::{
    Color, CursorShape, NamedColor, Processor, Rgb, StdSyncHandler,
};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, Event, FontFamily, FontId, Key, Modifiers, PointerButton,
    Pos2, Rect, Sense, Stroke, Ui, Vec2,
};
#[cfg(test)]
use gsdv_core::terminal_launch::workspace_terminal_command_from_env;
pub use gsdv_core::terminal_launch::{
    HelixLaunchSpec, TerminalSurfaceKind, TerminalWorkspaceMetadata,
};
pub use gsdv_core::workspace::terminal_host::*;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

// alacritty_terminal emits ColorRequest with its internal dynamic color indexes:
// 256 = default foreground, 257 = default background, 258 = cursor.
// The reply uses the xterm OSC dynamic color protocol: OSC 10/11/12 ; rgb:... ST.

/// 返回 terminal host UI 计数标签，适用于区分当前可见 surface 类型。
fn terminal_host_ui_label(kind: TerminalSurfaceKind) -> &'static str {
    match kind {
        TerminalSurfaceKind::Agent => "terminal.host_ui.agent",
        TerminalSurfaceKind::Workspace => "terminal.host_ui.workspace",
        TerminalSurfaceKind::Helix => "terminal.host_ui.helix",
    }
}

/// 输出 Helix/terminal 输入诊断，定位快捷键是否进入 PTY。
fn terminal_input_info_events(
    kind: TerminalSurfaceKind,
    events: &[Event],
    modifiers: Modifiers,
    kitty_keyboard_protocol: bool,
    shortcut_scope: TerminalInputShortcutScope,
) {
    if !terminal_input_info_enabled() {
        return;
    }
    let key_events = events
        .iter()
        .filter_map(|event| match event {
            Event::Key {
                key,
                physical_key,
                pressed,
                repeat,
                modifiers,
                ..
            } => Some(format!(
                "key={key:?} physical={physical_key:?} pressed={pressed} repeat={repeat} modifiers={modifiers:?}"
            )),
            Event::Text(text) => Some(format!("text={text:?}")),
            Event::Paste(text) => Some(format!("paste-len={}", text.len())),
            Event::Copy => Some("copy".to_string()),
            _ => None,
        })
        .collect::<Vec<_>>();
    if key_events.is_empty() {
        return;
    }
    eprintln!(
        "[gsdv][terminal-input] kind={kind:?} kitty={kitty_keyboard_protocol} scope={shortcut_scope:?} active_modifiers={modifiers:?} events={}",
        key_events.join(" | ")
    );
}

/// 输出写给 PTY 的字节诊断。
fn terminal_input_info_bytes(kind: TerminalSurfaceKind, bytes: &[u8]) {
    if !terminal_input_info_enabled() || bytes.is_empty() {
        return;
    }
    eprintln!("[gsdv][terminal-input] kind={kind:?} bytes={bytes:?}");
}

/// 判断 terminal 输入诊断是否开启。
fn terminal_input_info_enabled() -> bool {
    std::env::var_os("GSDV_TERMINAL_INPUT_INFO").is_some()
        || std::env::var_os("GSDV_HOOK_DEBUG").is_some()
}

/// Terminal surface 一帧 UI 输出。
pub struct TerminalHostUiOutput {
    /// 实际 terminal widget 的交互响应。
    pub response: egui::Response,
    /// Agent terminal 输出里的可点击目标。
    pub output_click: Option<TerminalOutputClick>,
    /// Ctrl+点击只复制已解析目标，不执行打开动作。
    pub output_click_copy_only: bool,
    /// 本帧键盘与 IME 输入；仅 `InputRoute::Output` 时非空，由调用方投递 AppEvent。
    pub input: Vec<u8>,
}

/// 聚焦 terminal 的键盘输入去向。
///
/// 示例：普通 Agent -> `Pty`；NMK 节点 -> `Output`（经 AppEvent 观察后再写 PTY）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InputRoute {
    /// 直接写入 PTY。
    Pty,
    /// 放进 `TerminalHostUiOutput::input` 交给调用方。
    Output,
}

// The shared `Surface` suffix names which terminal surface owns the input.

pub use gsdv_core::session_stream::{TerminalSessionMetadata, TerminalSessionSource};

pub use gsdv_core::workspace::terminal_host::WorkspaceTerminalHost as GuiTerminalHost;

/// 当前 egui frame 中 IME 事件推导出的状态。
#[derive(Debug, Clone, Copy, Default)]
struct TerminalImeFrameState {
    /// 本帧按键是否应该优先交给输入法处理。
    composing_for_keys: bool,
    /// 本帧结束后保存到 terminal host 的组合态。
    composing_after: bool,
    /// 候选栏锚点需要向右临时推进的 terminal cell 数。
    anchor_extra_cells: usize,
}

/// Mouse selection and resize operations in desktop logical pixels.
trait DesktopTerminalInput {
    fn resize(&mut self, layout_size: Vec2, font_measure: TerminalFontMeasure);
    fn selection_point(&self, rect: Rect, pos: Pos2) -> Point;
    fn start_selection(&mut self, rect: Rect, pos: Pos2);
    fn start_selection_with_type(&mut self, rect: Rect, pos: Pos2, ty: SelectionType);
    fn update_selection(&mut self, rect: Rect, pos: Pos2);
}
impl DesktopTerminalInput for TerminalBackend {
    /// 同步 resize terminal emulator grid 和底层 PTY。
    fn resize(&mut self, layout_size: Vec2, font_measure: TerminalFontMeasure) {
        let cell_width = font_measure.cell_size.x.max(1.0);
        let cell_height = font_measure.cell_size.y.max(1.0);
        let cols = (layout_size.x / cell_width).floor().max(1.0) as u16;
        let lines = (layout_size.y / cell_height).floor().max(1.0) as u16;
        let next = TerminalSize {
            cell_width,
            cell_height,
            ascii_text_runs: font_measure.ascii_text_runs,
            cols,
            lines,
        };
        self.apply_resize(next);
    }

    /// Converts egui drag coordinates into an alacritty grid point.
    fn selection_point(&self, rect: Rect, pos: Pos2) -> Point {
        let x = (pos.x - rect.left()).max(0.0);
        let y = (pos.y - rect.top()).max(0.0);
        let col = ((x / self.size.cell_width).floor() as usize)
            .min(self.size.cols.saturating_sub(1) as usize);
        let line = ((y / self.size.cell_height).floor() as usize)
            .min(self.size.lines.saturating_sub(1) as usize);
        let display_offset = self.term.lock().grid().display_offset();
        Point::new(Line(line as i32 - display_offset as i32), Column(col))
    }

    /// Starts a simple selection used by copy normalization.
    fn start_selection(&mut self, rect: Rect, pos: Pos2) {
        self.start_selection_with_type(rect, pos, SelectionType::Simple);
    }

    /// Starts a terminal selection with the requested alacritty expansion mode.
    fn start_selection_with_type(&mut self, rect: Rect, pos: Pos2, ty: SelectionType) {
        let point = self.selection_point(rect, pos);
        self.term.lock().selection = Some(Selection::new(ty, point, Side::Left));
    }

    /// Updates the active selection while the pointer is dragged.
    fn update_selection(&mut self, rect: Rect, pos: Pos2) {
        let point = self.selection_point(rect, pos);
        let mut term = self.term.lock();
        if let Some(selection) = &mut term.selection {
            selection.update(point, Side::Right);
        }
    }
}

/// Desktop rendering and native input for a shared terminal session.
pub(crate) trait DesktopTerminal {
    fn ui(
        &mut self,
        ui: &mut Ui,
        theme_mode: gui_theme::ThemeMode,
        font_size: f32,
        request_focus: bool,
        accept_input: bool,
        shortcut_scope: TerminalInputShortcutScope,
        route: InputRoute,
    ) -> Option<TerminalHostUiOutput>;
    fn paint_bell_flash(&mut self, ui: &Ui, rect: Rect);
    fn override_selected_copy_text(&mut self, ui: &Ui, response: &egui::Response) -> bool;
    fn kitty_keyboard_protocol_enabled(&self) -> bool;
    fn flush_pending_clipboard_text(&mut self, ctx: &egui::Context);
    fn ime_commits(&self, ui: &Ui) -> Vec<u8>;
}
impl DesktopTerminal for GuiTerminalHost {
    fn ui(
        &mut self,
        ui: &mut Ui,
        theme_mode: gui_theme::ThemeMode,
        font_size: f32,
        request_focus: bool,
        accept_input: bool,
        shortcut_scope: TerminalInputShortcutScope,
        route: InputRoute,
    ) -> Option<TerminalHostUiOutput> {
        let ui_started_at = Instant::now();
        crate::workspace::perf_log::count(terminal_host_ui_label(self.kind));
        self.set_runtime_theme_mode(theme_mode);
        // 触发条件：隐藏终端收到 OSC52 后重新进入可见绘制。
        // 不能在这里 drain PTY：绘制路径只能补交 UI clipboard 副作用。
        // 防止回归：PTY 输出风暴借 render 路径卡住 UI。
        self.flush_pending_clipboard_text(ui.ctx());
        if self.has_exited() {
            return None;
        }
        let font = terminal_font(font_size, self.kind);
        let size = Vec2::new(ui.available_width(), ui.available_height().max(1.0));
        let response = terminal_view(
            ui,
            &mut self.backend,
            size,
            theme_mode,
            font,
            request_focus,
            accept_input,
            &self.workspace_root,
        );
        let clicked_output = if self.kind == TerminalSurfaceKind::Agent && accept_input {
            terminal_output_click(
                &self.backend,
                response.rect,
                &response,
                &self.workspace_root,
                &self.terminal_output_roots,
            )
        } else {
            None
        };
        let output_click_copy_only =
            clicked_output.is_some() && ui.input(|input| input.modifiers.ctrl);
        self.paint_bell_flash(ui, response.rect);
        if request_focus {
            uiloop::egui::keep_focus(&response);
        }
        let copy_has_terminal_selection = self.override_selected_copy_text(ui, &response);
        if self.kind == TerminalSurfaceKind::Agent
            && std::env::var_os("GSDV_AGENT_ESC_DEBUG").is_some()
            && ui.ctx().input(|input| input.key_pressed(egui::Key::Escape))
        {
            eprintln!(
                "[gsdv][agent-esc][render-surface] host={} request_focus={} has_focus={} accept_input={}",
                self.id(),
                request_focus,
                response.has_focus(),
                accept_input
            );
        }
        // 触发条件：terminal surface 已获得键盘焦点。
        // 不能交给 input runtime 写普通键：terminal focus 会让
        // wants_keyboard_input 为 true，导致英文和控制键被跳过。
        // 防止回归：普通按键不可输入，或 IME 能输入但英文不能输入。
        let mut input = Vec::new();
        if accept_input && (request_focus || response.has_focus()) {
            let kitty_keyboard_protocol = self
                .terminal_mode()
                .intersects(TermMode::KITTY_KEYBOARD_PROTOCOL);
            let ime_id = egui::Id::unique(("terminal-ime", self.id()));
            let previous_ime_composing = ui
                .data(|data| data.get_temp::<bool>(ime_id))
                .unwrap_or(false);
            let (ime_frame_state, bytes) = ui.ctx().input(|input| {
                let ime_frame_state =
                    terminal_ime_frame_state(&input.events, previous_ime_composing);
                terminal_input_info_events(
                    self.kind,
                    &input.events,
                    input.modifiers,
                    kitty_keyboard_protocol,
                    shortcut_scope,
                );
                (
                    ime_frame_state,
                    agent_input_bytes_from_events_with_kitty_protocol(
                        &input.events,
                        input.modifiers,
                        !copy_has_terminal_selection,
                        kitty_keyboard_protocol,
                        Some(shortcut_scope),
                        cfg!(windows) && ime_frame_state.composing_for_keys,
                    ),
                )
            });
            ui.data_mut(|data| data.insert_temp(ime_id, ime_frame_state.composing_after));
            if self.kind == TerminalSurfaceKind::Agent
                && bytes.contains(&0x1b)
                && std::env::var_os("GSDV_AGENT_ESC_DEBUG").is_some()
            {
                eprintln!(
                    "[gsdv][agent-esc][render-write] host={} kind={:?} kitty={} request_focus={} has_focus={} accept_input={} bytes={:?}",
                    self.id(),
                    self.kind,
                    kitty_keyboard_protocol,
                    request_focus,
                    response.has_focus(),
                    accept_input,
                    bytes
                );
            }
            terminal_input_info_bytes(self.kind, &bytes);
            let input_submitted = self.kind == TerminalSurfaceKind::Agent
                && terminal_agent_input_submit_bytes(&bytes);
            if input_submitted {
                crate::workspace::perf_log::count("terminal.input_submitted");
            }
            enable_terminal_ime(
                ui,
                &self.backend,
                response.rect,
                ime_frame_state.anchor_extra_cells,
            );
            let ime = self.ime_commits(ui);
            input = route_input(route, bytes, ime, &mut |chunk| self.write_bytes(chunk));
        } else {
            ui.data_mut(|data| data.remove::<bool>(egui::Id::unique(("terminal-ime", self.id()))));
        }
        crate::workspace::perf_log::duration_us("terminal.host_ui_us", ui_started_at.elapsed());
        Some(TerminalHostUiOutput {
            response,
            output_click: clicked_output,
            output_click_copy_only,
            input,
        })
    }

    /// Paints a short visual flash for terminal bell events.
    fn paint_bell_flash(&mut self, ui: &Ui, rect: Rect) {
        let Some(until) = self
            .runtime_state
            .lock()
            .ok()
            .and_then(|state| state.bell_flash_until)
        else {
            return;
        };
        let now = Instant::now();
        if now >= until {
            if let Ok(mut state) = self.runtime_state.lock() {
                state.bell_flash_until = None;
            }
            return;
        }
        let remaining = until.saturating_duration_since(now);
        let alpha = terminal_bell_flash_alpha(remaining);
        ui.painter()
            .rect_filled(rect, 0.0, Color32::from_white_alpha(alpha));
        self.backend.request_repaint();
    }

    /// Copies selected text while skipping alacritty wide-cell spacers.
    fn override_selected_copy_text(&mut self, ui: &Ui, response: &egui::Response) -> bool {
        if !response.has_focus() || !terminal_selection_copy_requested(ui) {
            return false;
        }
        let term = self.backend.term.lock();
        let Some(range) = term
            .selection
            .as_ref()
            .and_then(|selection| selection.to_range(&term))
        else {
            return false;
        };

        let mut text = String::new();
        let mut current_line = None;
        for indexed in term.grid().display_iter() {
            if !range.contains(indexed.point) {
                continue;
            }
            if indexed
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            if current_line.is_some_and(|line| line != indexed.point.line) {
                trim_trailing_spaces(&mut text);
                text.push('\n');
            }
            current_line = Some(indexed.point.line);
            text.push(indexed.c);
        }

        trim_trailing_spaces(&mut text);
        if !text.is_empty() {
            ui.ctx().copy_text(text);
            return true;
        }
        false
    }

    /// 返回子进程是否已开启 kitty keyboard protocol。
    fn kitty_keyboard_protocol_enabled(&self) -> bool {
        self.terminal_mode()
            .intersects(TermMode::KITTY_KEYBOARD_PROTOCOL)
    }

    /// 终端重新可见时写入延迟的 OSC52 剪贴板文本。
    fn flush_pending_clipboard_text(&mut self, ctx: &egui::Context) {
        let pending = self
            .runtime_state
            .lock()
            .ok()
            .and_then(|mut state| state.pending_clipboard_text.take());
        if let Some((clipboard_type, text)) = pending
            && set_terminal_clipboard_text(clipboard_type, &text).is_err()
            && clipboard_type == term::ClipboardType::Clipboard
        {
            ctx.copy_text(text);
        }
    }

    fn ime_commits(&self, ui: &Ui) -> Vec<u8> {
        ui.ctx()
            .input(|input| ime_commit_texts_without_text_duplicates(&input.events))
            .concat()
            .into_bytes()
    }
}

/// 按去向交付一帧的按键与 IME 文本：写 PTY，或原样交还调用方投递 AppEvent。
///
/// 示例：(Output, b"d", "中") -> 返回 b"d中"，不写 PTY；(Pty, ..) -> 写入并返回空。
pub(crate) fn route_input(
    route: InputRoute,
    keys: Vec<u8>,
    ime: Vec<u8>,
    write: &mut dyn FnMut(&[u8]),
) -> Vec<u8> {
    match route {
        InputRoute::Pty => {
            write(&keys);
            write(&ime);
            Vec::new()
        }
        InputRoute::Output => {
            let mut input = keys;
            input.extend_from_slice(&ime);
            input
        }
    }
}

#[cfg(test)]
/// Converts egui keyboard events into bytes expected by terminal apps.
pub fn agent_input_bytes_from_events(
    events: &[Event],
    active_modifiers: Modifiers,
    copy_event_can_interrupt: bool,
) -> Vec<u8> {
    agent_input_bytes_from_events_with_kitty_protocol(
        events,
        active_modifiers,
        copy_event_can_interrupt,
        false,
        None,
        false,
    )
}

/// Converts egui keyboard events using negotiated kitty keyboard support.
pub(super) fn agent_input_bytes_from_events_with_kitty_protocol(
    events: &[Event],
    active_modifiers: Modifiers,
    copy_event_can_interrupt: bool,
    kitty_keyboard_protocol: bool,
    app_shortcut_scope: Option<TerminalInputShortcutScope>,
    suppress_ime_editing_keys: bool,
) -> Vec<u8> {
    let suppress_shortcut_text =
        active_modifiers.mac_cmd || active_modifiers.alt || active_modifiers.ctrl;
    let mut bytes = Vec::new();
    for event in events {
        match event {
            Event::Text(text) if !suppress_shortcut_text => {
                bytes.extend_from_slice(text.as_bytes());
            }
            Event::Paste(text) => {
                bytes.extend_from_slice(text.as_bytes());
            }
            Event::Copy
                if copy_event_should_interrupt(active_modifiers, copy_event_can_interrupt) =>
            {
                bytes.push(0x03);
            }
            Event::Copy => {}
            Event::Key {
                key,
                physical_key,
                pressed: true,
                modifiers,
                ..
            } => {
                if suppress_ime_editing_keys && ime_composition_control_key_event(*key, *modifiers)
                {
                    continue;
                }
                if copy_key_event_should_interrupt(*key, *modifiers, copy_event_can_interrupt) {
                    bytes.push(0x03);
                } else if terminal_copy_key_event(*key, *modifiers)
                    || app_shortcut_scope.is_some_and(|scope| {
                        app_reserved_terminal_key_event(*key, *physical_key, *modifiers, scope)
                    })
                {
                    continue;
                } else if let Some(sequence) =
                    kitty_super_key_event_sequence(*key, *modifiers, kitty_keyboard_protocol)
                {
                    bytes.extend_from_slice(sequence.as_bytes());
                } else if let Some(sequence) =
                    kitty_plain_key_event_sequence(*key, *modifiers, kitty_keyboard_protocol)
                {
                    bytes.extend_from_slice(sequence.as_bytes());
                } else if let Some(sequence) = kitty_modified_printable_key_event_sequence(
                    *key,
                    *modifiers,
                    kitty_keyboard_protocol,
                ) {
                    bytes.extend_from_slice(sequence.as_bytes());
                } else if let Some(sequence) = meta_key_event_sequence(*key, *modifiers) {
                    bytes.extend_from_slice(&sequence);
                } else if let Some(byte) = control_key_byte(*key, *modifiers) {
                    bytes.push(byte);
                } else if suppress_shortcut_text {
                    continue;
                } else if let Some(sequence) = key_event_sequence(*key, *modifiers) {
                    bytes.extend_from_slice(sequence.as_bytes());
                }
            }
            _ => {}
        }
    }
    bytes
}

/// 判断按键是否应在 IME 组合态交给输入法消费。
///
/// 适用场景：Windows 中文输入候选态按 Backspace/Enter/方向键。
/// 示例：`Backspace` -> true，`Ctrl+C` -> false。
fn ime_composition_control_key_event(key: Key, modifiers: Modifiers) -> bool {
    if modifiers.ctrl || modifiers.alt || modifiers.mac_cmd || modifiers.command {
        return false;
    }
    matches!(
        key,
        Key::Backspace
            | Key::Delete
            | Key::ArrowLeft
            | Key::ArrowRight
            | Key::ArrowUp
            | Key::ArrowDown
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
            | Key::Enter
            | Key::Escape
            | Key::Tab
            | Key::Space
    )
}

/// 编码 kitty keyboard protocol 下带 Alt/Ctrl 的可打印键。
fn kitty_modified_printable_key_event_sequence(
    key: Key,
    modifiers: Modifiers,
    kitty_keyboard_protocol: bool,
) -> Option<String> {
    if !kitty_keyboard_protocol || modifiers.mac_cmd || (!modifiers.alt && !modifiers.ctrl) {
        return None;
    }
    let byte = printable_key_byte(key, modifiers.shift)?;
    let modifier = kitty_modifier_parameter(modifiers)?;
    Some(format!("\x1b[{};{}u", byte, modifier))
}

/// 返回 kitty CSI-u 修饰键参数。
fn kitty_modifier_parameter(modifiers: Modifiers) -> Option<u8> {
    let mut parameter = 1;
    if modifiers.shift {
        parameter += 1;
    }
    if modifiers.alt {
        parameter += 2;
    }
    if modifiers.ctrl {
        parameter += 4;
    }
    (parameter > 1).then_some(parameter)
}

/// 编码 kitty 协议下的 Super/Cmd 可打印键。
fn kitty_super_key_event_sequence(
    key: Key,
    modifiers: Modifiers,
    kitty_keyboard_protocol: bool,
) -> Option<String> {
    if !kitty_keyboard_protocol || !modifiers.mac_cmd || modifiers.ctrl || modifiers.alt {
        return None;
    }
    // 触发条件：Helix/Codex 等 TUI 已启用 kitty keyboard protocol。
    // 不能只白名单少量 Cmd 组合：Helix drawer 是完整 TUI surface。
    // 防止回归：Cmd+D 等普通可打印组合被 app suppress 后丢失。
    let byte = printable_key_byte(key, modifiers.shift)?;
    Some(format!("\x1b[{};9u", byte))
}

/// 编码 kitty keyboard protocol 下的基础控制键。
fn kitty_plain_key_event_sequence(
    key: Key,
    modifiers: Modifiers,
    kitty_keyboard_protocol: bool,
) -> Option<&'static str> {
    if !kitty_keyboard_protocol
        || modifiers.command
        || modifiers.mac_cmd
        || modifiers.ctrl
        || modifiers.alt
        || modifiers.shift
    {
        return None;
    }
    // 触发条件：Codex 通过 crossterm 开启 kitty keyboard protocol。
    // 不能继续写裸 \r/\x1b：增强模式下要区分控制字符和按键。
    // 防止回归：Esc 中断后，Enter 只换行或输入看起来卡死。
    match key {
        Key::Enter => Some("\x1b[13u"),
        Key::Escape => Some("\x1b[27u"),
        _ => None,
    }
}

/// Detects terminal copy key chords that must not reach the child process.
fn terminal_copy_key_event(key: Key, modifiers: Modifiers) -> bool {
    key == Key::C && modifiers.ctrl && modifiers.shift && !modifiers.mac_cmd && !modifiers.alt
}

/// Detects Copy events that should reach Codex as Ctrl+C.
fn copy_event_should_interrupt(modifiers: Modifiers, copy_event_can_interrupt: bool) -> bool {
    if !copy_event_can_interrupt {
        return false;
    }
    if modifiers.shift || modifiers.alt {
        return false;
    }
    // 触发条件：平台把 Ctrl/Cmd+C 上报为 Event::Copy。
    // 不能把无修饰键 Copy 当中断：Ctrl+R 搜索中普通 c
    // 可能被折成 Copy，误发 ETX 会直接取消搜索。
    // 防止回归：普通输入 c 被显示成 ^C。
    modifiers.ctrl || modifiers.mac_cmd || modifiers.command
}

/// Detects copy key events that should reach Codex as Ctrl+C.
fn copy_key_event_should_interrupt(
    key: Key,
    modifiers: Modifiers,
    copy_event_can_interrupt: bool,
) -> bool {
    key == Key::C && copy_event_should_interrupt(modifiers, copy_event_can_interrupt)
}

/// Detects app-owned shortcuts that must not be sent to terminal children.
fn app_reserved_terminal_key_event(
    key: Key,
    physical_key: Option<Key>,
    modifiers: Modifiers,
    scope: TerminalInputShortcutScope,
) -> bool {
    let command_or_alt = terminal_command_or_alt_shortcut_modifier(modifiers);
    match scope {
        TerminalInputShortcutScope::WorkspaceDrawerSurface => {
            workspace_terminal_drawer_reserved_key(key, physical_key, modifiers)
        }
        TerminalInputShortcutScope::HelixDrawerSurface => {
            helix_drawer_reserved_key(key, physical_key, modifiers)
        }
        TerminalInputShortcutScope::AgentSurfaceWithPanel => {
            live_panel_reserved_key(key, modifiers)
                || app_reserved_terminal_key_event(
                    key,
                    physical_key,
                    modifiers,
                    TerminalInputShortcutScope::AgentSurface,
                )
        }
        TerminalInputShortcutScope::AgentSurface => {
            workspace_terminal_drawer_reserved_key(key, physical_key, modifiers)
                || (command_or_alt && matches_physical_or_logical_key(key, physical_key, Key::K))
                || agent_slot_reserved_key(key, physical_key, modifiers)
                || workspace_cycle_reserved_key(key, physical_key, modifiers)
        }
    }
}

/// Live Panel 快捷键：无 Cmd / Ctrl / Alt 的 F3、F4、F6（Shift+F6 反向切换）。
fn live_panel_reserved_key(key: Key, modifiers: Modifiers) -> bool {
    !modifiers.command
        && !modifiers.ctrl
        && !modifiers.alt
        && matches!(key, Key::F3 | Key::F4 | Key::F6)
}

/// 检测 workspace terminal 抽屉归 app 处理的快捷键。
fn workspace_terminal_drawer_reserved_key(
    key: Key,
    physical_key: Option<Key>,
    modifiers: Modifiers,
) -> bool {
    let command_or_alt = terminal_command_or_alt_shortcut_modifier(modifiers);
    command_or_alt
        && (matches_physical_or_logical_key(key, physical_key, Key::T)
            || matches_physical_or_logical_key(key, physical_key, Key::W))
}

/// 检测 Helix 抽屉归 app 处理的快捷键。
fn helix_drawer_reserved_key(key: Key, physical_key: Option<Key>, modifiers: Modifiers) -> bool {
    terminal_command_or_alt_shortcut_modifier(modifiers)
        && matches_physical_or_logical_key(key, physical_key, Key::X)
}

/// Detects Cmd/Alt number shortcuts reserved for agent slot selection.
fn agent_slot_reserved_key(key: Key, physical_key: Option<Key>, modifiers: Modifiers) -> bool {
    if modifiers.ctrl || !(modifiers.alt || modifiers.mac_cmd || modifiers.command) {
        return false;
    }
    [Key::Num1, Key::Num2, Key::Num3, Key::Num4]
        .into_iter()
        .any(|reserved| matches_physical_or_logical_key(key, physical_key, reserved))
}

/// Detects workspace cycle shortcuts that should stay in app routing.
fn workspace_cycle_reserved_key(key: Key, physical_key: Option<Key>, modifiers: Modifiers) -> bool {
    let ctrl_workspace = (modifiers.ctrl || modifiers.command)
        && !modifiers.shift
        && !modifiers.alt
        && !modifiers.mac_cmd;
    if ctrl_workspace
        && (matches_physical_or_logical_key(key, physical_key, Key::Backtick)
            || matches_physical_or_logical_key(key, physical_key, Key::Num1))
    {
        return true;
    }
    // 触发条件：不同键盘布局把 Cmd/Alt+数字行报成符号键。
    // 不能只看 logical key：app 快捷键解析会用 physical key 兜底。
    // 防止回归：终端先收到 ESC+符号，app 后续才切 workspace。
    terminal_command_or_alt_shortcut_modifier(modifiers)
        && physical_key == Some(Key::Num1)
        && key != Key::Num1
}

/// Checks app-owned Cmd/Alt terminal shortcuts without accepting Ctrl-as-command.
fn terminal_command_or_alt_shortcut_modifier(modifiers: Modifiers) -> bool {
    !modifiers.ctrl && (modifiers.alt || modifiers.mac_cmd || modifiers.command)
}

/// Checks a key using both egui logical and physical key data.
fn matches_physical_or_logical_key(key: Key, physical_key: Option<Key>, expected: Key) -> bool {
    key == expected || physical_key == Some(expected)
}

#[derive(Debug, Clone)]
struct TerminalPointerInput {
    modifiers: Modifiers,
    pointer_pos: Option<Pos2>,
    primary_down: bool,
    secondary_down: bool,
    middle_down: bool,
}

/// 子程序开着鼠标上报时，把本帧落在终端区域内的点击、拖动与滚轮编码成上报字节。
///
/// 适用场景：Agent / workspace 终端的鼠标模式。示例：SGR 下左键按下第 3 列第 2 行 -> `ESC[<0;3;2M`；
/// 横向滚轮向右 -> `ESC[<67;…M`；区域外的事件 -> 空。
fn terminal_mouse_input_bytes(
    events: &[Event],
    input: &TerminalPointerInput,
    rect: Rect,
    size: TerminalSize,
    mode: TermMode,
) -> Vec<u8> {
    let mut bytes = Vec::new();
    for event in events {
        match event {
            Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            } if rect.contains(*pos) => {
                let Some(button_code) = terminal_mouse_button_code(*button) else {
                    continue;
                };
                let event_code = if *pressed { button_code } else { 3 };
                terminal_mouse_report(&mut bytes, event_code, *pos, *modifiers, rect, size, mode);
            }
            Event::PointerMoved(pos) if rect.contains(*pos) => {
                let Some(button_code) = terminal_mouse_motion_button_code(input, mode) else {
                    continue;
                };
                terminal_mouse_report(
                    &mut bytes,
                    button_code | 32,
                    *pos,
                    input.modifiers,
                    rect,
                    size,
                    mode,
                );
            }
            Event::MouseWheel {
                delta, modifiers, ..
            } if *delta != Vec2::ZERO => {
                let Some(pos) = input.pointer_pos.filter(|pos| rect.contains(*pos)) else {
                    continue;
                };
                terminal_wheel_report(&mut bytes, *delta, pos, *modifiers, rect, size, mode);
            }
            _ => {}
        }
    }
    bytes
}

/// 一次滚轮事件编码成子程序的鼠标上报（编码复用 `termframe::input::encode_mouse`）：
/// 取主轴，竖向上 / 下 = 64 / 65，横向左 / 右 = 66 / 67，再加修饰位（Shift 4、Alt 8、Ctrl 16）。
/// `delta` 是平台原样给的方向（egui 原始事件不做 Shift 转横向）：macOS 的 Shift+滚轮本身就是横向，
/// 其他平台是带 Shift 的竖向，两者都照实上报，与 Alacritty 等终端一致。
///
/// 适用场景：子程序开着鼠标上报时的滚轮。示例：SGR、`delta (-40, 0)` 在第 10 列第 5 行 ->
/// `ESC[<67;10;5M`；Shift+`(0, 40)` -> `ESC[<68;10;5M`；macOS Shift+滚轮 `(40, 0)` -> `ESC[<70;10;5M`。
fn terminal_wheel_report(
    bytes: &mut Vec<u8>,
    delta: Vec2,
    pos: Pos2,
    modifiers: Modifiers,
    rect: Rect,
    size: TerminalSize,
    mode: TermMode,
) {
    use crossterm::event::{KeyModifiers, MouseEventKind};
    // 触控板横扫常带一点竖向抖动：只按占优的轴上报一次，与现有每事件一次的节奏相同。
    // egui 的正方向是内容向下 / 向右移，即向上 / 向左滚。
    let kind = if delta.x.abs() > delta.y.abs() {
        if delta.x > 0.0 {
            MouseEventKind::ScrollLeft
        } else {
            MouseEventKind::ScrollRight
        }
    } else if delta.y > 0.0 {
        MouseEventKind::ScrollUp
    } else {
        MouseEventKind::ScrollDown
    };
    let mut keys = KeyModifiers::empty();
    keys.set(KeyModifiers::SHIFT, modifiers.shift);
    keys.set(KeyModifiers::ALT, modifiers.alt);
    keys.set(KeyModifiers::CONTROL, modifiers.ctrl);
    // `terminal_mouse_position` 是 1 基坐标，编码器要 0 基。
    let (col, line) = terminal_mouse_position(pos, rect, size);
    let column = u16::try_from(col - 1).unwrap_or(u16::MAX);
    let row = u16::try_from(line - 1).unwrap_or(u16::MAX);
    let modes = termframe::input::MouseModes::from_term_mode(mode);
    if let Some(report) = termframe::input::encode_mouse(kind, keys, column, row, modes) {
        bytes.extend_from_slice(&report);
    }
}

fn terminal_mouse_motion_button_code(input: &TerminalPointerInput, mode: TermMode) -> Option<u8> {
    if mode.contains(TermMode::MOUSE_MOTION) {
        if input.primary_down {
            return Some(0);
        }
        if input.middle_down {
            return Some(1);
        }
        if input.secondary_down {
            return Some(2);
        }
        return Some(3);
    }
    if !mode.contains(TermMode::MOUSE_DRAG) {
        return None;
    }
    if input.primary_down {
        Some(0)
    } else if input.middle_down {
        Some(1)
    } else if input.secondary_down {
        Some(2)
    } else {
        None
    }
}

fn terminal_mouse_button_code(button: PointerButton) -> Option<u8> {
    match button {
        PointerButton::Primary => Some(0),
        PointerButton::Middle => Some(1),
        PointerButton::Secondary => Some(2),
        PointerButton::Extra1 | PointerButton::Extra2 => None,
    }
}

fn terminal_mouse_report(
    bytes: &mut Vec<u8>,
    event_code: u8,
    pos: Pos2,
    modifiers: Modifiers,
    rect: Rect,
    size: TerminalSize,
    mode: TermMode,
) {
    let event_code = event_code | terminal_mouse_modifier_bits(modifiers);
    let (col, line) = terminal_mouse_position(pos, rect, size);
    terminal_mouse_report_at_cell(bytes, event_code, col, line, mode);
}

fn terminal_mouse_modifier_bits(modifiers: Modifiers) -> u8 {
    let mut bits = 0;
    if modifiers.shift {
        bits |= 4;
    }
    if modifiers.alt {
        bits |= 8;
    }
    if modifiers.ctrl {
        bits |= 16;
    }
    bits
}

fn terminal_mouse_position(pos: Pos2, rect: Rect, size: TerminalSize) -> (usize, usize) {
    let x = (pos.x - rect.left()).max(0.0);
    let y = (pos.y - rect.top()).max(0.0);
    let col = ((x / size.cell_width).floor() as usize + 1).min(size.cols as usize);
    let line = ((y / size.cell_height).floor() as usize + 1).min(size.lines as usize);
    (col.max(1), line.max(1))
}

/// 编码传统终端控制键，供未被快捷键和 kitty 专用路径处理的按键使用。
///
/// 示例：`Shift+Left` -> `ESC[1;2D`，`Left` -> `ESC[D`。
fn key_event_sequence(key: Key, modifiers: Modifiers) -> Option<&'static str> {
    if modifiers.mac_cmd {
        return None;
    }
    match key {
        Key::Enter => Some("\r"),
        Key::Tab => Some("\t"),
        Key::Backspace => Some("\x7f"),
        Key::Escape => Some("\x1b"),
        // Codex 用 Shift+Left 打开 queued follow-up input；裸 Left 会丢失修饰键。
        // 仅处理纯 Shift，避免改变 App 已保留或尚未定义的组合键行为。
        Key::ArrowLeft
            if modifiers.shift
                && !modifiers.ctrl
                && !modifiers.alt
                && !modifiers.command
                && !modifiers.mac_cmd =>
        {
            Some("\x1b[1;2D")
        }
        Key::ArrowUp => Some("\x1b[A"),
        Key::ArrowDown => Some("\x1b[B"),
        Key::ArrowRight => Some("\x1b[C"),
        Key::ArrowLeft => Some("\x1b[D"),
        Key::Home => Some("\x1b[H"),
        Key::End => Some("\x1b[F"),
        Key::Insert => Some("\x1b[2~"),
        Key::Delete => Some("\x1b[3~"),
        Key::PageUp => Some("\x1b[5~"),
        Key::PageDown => Some("\x1b[6~"),
        _ => None,
    }
}

fn meta_key_event_sequence(key: Key, modifiers: Modifiers) -> Option<Vec<u8>> {
    if !modifiers.alt || modifiers.ctrl || modifiers.mac_cmd {
        return None;
    }
    let byte = printable_key_byte(key, modifiers.shift)?;
    Some(vec![0x1b, byte])
}

fn printable_key_byte(key: Key, shift: bool) -> Option<u8> {
    let byte = match key {
        Key::Space => b' ',
        Key::A => letter_byte(b'a', shift),
        Key::B => letter_byte(b'b', shift),
        Key::C => letter_byte(b'c', shift),
        Key::D => letter_byte(b'd', shift),
        Key::E => letter_byte(b'e', shift),
        Key::F => letter_byte(b'f', shift),
        Key::G => letter_byte(b'g', shift),
        Key::H => letter_byte(b'h', shift),
        Key::I => letter_byte(b'i', shift),
        Key::J => letter_byte(b'j', shift),
        Key::K => letter_byte(b'k', shift),
        Key::L => letter_byte(b'l', shift),
        Key::M => letter_byte(b'm', shift),
        Key::N => letter_byte(b'n', shift),
        Key::O => letter_byte(b'o', shift),
        Key::P => letter_byte(b'p', shift),
        Key::Q => letter_byte(b'q', shift),
        Key::R => letter_byte(b'r', shift),
        Key::S => letter_byte(b's', shift),
        Key::T => letter_byte(b't', shift),
        Key::U => letter_byte(b'u', shift),
        Key::V => letter_byte(b'v', shift),
        Key::W => letter_byte(b'w', shift),
        Key::X => letter_byte(b'x', shift),
        Key::Y => letter_byte(b'y', shift),
        Key::Z => letter_byte(b'z', shift),
        Key::Num0 => b'0',
        Key::Num1 => b'1',
        Key::Num2 => b'2',
        Key::Num3 => b'3',
        Key::Num4 => b'4',
        Key::Num5 => b'5',
        Key::Num6 => b'6',
        Key::Num7 => b'7',
        Key::Num8 => b'8',
        Key::Num9 => b'9',
        Key::Colon => b':',
        Key::Comma => b',',
        Key::Backslash => b'\\',
        Key::Slash => b'/',
        Key::Pipe => b'|',
        Key::Questionmark => b'?',
        Key::Exclamationmark => b'!',
        Key::OpenBracket => b'[',
        Key::CloseBracket => b']',
        Key::OpenCurlyBracket => b'{',
        Key::CloseCurlyBracket => b'}',
        Key::Backtick => b'`',
        Key::Minus => b'-',
        Key::Period => b'.',
        Key::Plus => b'+',
        Key::Equals => b'=',
        Key::Semicolon => b';',
        Key::Quote => b'\'',
        _ => return None,
    };
    Some(byte)
}

fn letter_byte(lowercase: u8, shift: bool) -> u8 {
    if shift {
        lowercase.to_ascii_uppercase()
    } else {
        lowercase
    }
}

fn control_key_byte(key: Key, modifiers: Modifiers) -> Option<u8> {
    if !modifiers.ctrl || modifiers.mac_cmd {
        return None;
    }
    let offset = match key {
        Key::Space => 0,
        Key::A => 1,
        Key::B => 2,
        Key::C => 3,
        Key::D => 4,
        Key::E => 5,
        Key::F => 6,
        Key::G => 7,
        Key::H => 8,
        Key::I => 9,
        Key::J => 10,
        Key::K => 11,
        Key::L => 12,
        Key::M => 13,
        Key::N => 14,
        Key::O => 15,
        Key::P => 16,
        Key::Q => 17,
        Key::R => 18,
        Key::S => 19,
        Key::T => 20,
        Key::U => 21,
        Key::V => 22,
        Key::W => 23,
        Key::X => 24,
        Key::Y => 25,
        Key::Z => 26,
        Key::OpenBracket => 27,
        Key::Backslash | Key::Pipe => 28,
        Key::CloseBracket => 29,
        Key::Num6 => 30,
        Key::Minus => 31,
        _ => return None,
    };
    Some(offset)
}

fn enable_terminal_ime(
    ui: &Ui,
    backend: &TerminalBackend,
    rect: egui::Rect,
    anchor_extra_cells: usize,
) {
    let cursor_rect =
        terminal_ime_cursor_rect(backend, rect, anchor_extra_cells).unwrap_or_else(|| {
            egui::Rect::from_min_size(rect.left_top(), Vec2::new(1.0, backend.size.cell_height))
        });
    ui.ctx().output_mut(|output| {
        output.ime = Some(egui::output::IMEOutput {
            purpose: egui::IMEPurpose::Terminal,
            rect: cursor_rect,
            cursor_rect,
            should_interrupt_composition: false,
        });
    });
}

/// Detects copy requests that should copy terminal selection text.
fn terminal_selection_copy_requested(ui: &Ui) -> bool {
    ui.input(|input| terminal_selection_copy_requested_from_events(&input.events, input.modifiers))
}

/// Detects terminal-selection copy without stealing Ctrl+C interrupts.
fn terminal_selection_copy_requested_from_events(
    events: &[Event],
    active_modifiers: Modifiers,
) -> bool {
    events.iter().any(|event| match event {
        egui::Event::Copy => terminal_selection_copy_modifiers(active_modifiers),
        egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => terminal_selection_copy_key_event(*key, *modifiers),
        _ => false,
    })
}

/// Detects platform copy events that should copy terminal selection.
fn terminal_selection_copy_modifiers(modifiers: Modifiers) -> bool {
    // 触发条件：Linux/Windows 上 Ctrl+C 可同时带 command alias。
    // 不能把它按平台 Copy 处理：终端里 Ctrl+C 的主语义是 ETX。
    // 防止回归：有选区时 Ctrl+C 只复制、不再中断子进程。
    if modifiers.alt {
        return false;
    }
    if modifiers.ctrl {
        return modifiers.shift && !modifiers.mac_cmd;
    }
    modifiers.mac_cmd || modifiers.command
}

/// Detects key copy chords that should copy terminal selection.
fn terminal_selection_copy_key_event(key: Key, modifiers: Modifiers) -> bool {
    terminal_copy_key_event(key, modifiers)
        || (key == Key::C
            && !modifiers.ctrl
            && !modifiers.alt
            && (modifiers.mac_cmd || modifiers.command))
}

/// 返回当前 terminal 光标对应的 IME 候选窗锚点。
fn terminal_ime_cursor_rect(
    backend: &TerminalBackend,
    terminal_rect: egui::Rect,
    anchor_extra_cells: usize,
) -> Option<Rect> {
    let term = backend.term.lock();
    let content = term.renderable_content();
    let display_offset = content.display_offset as i32;
    let line = content.cursor.point.line.0 + display_offset;
    if line < 0 || line >= backend.size.lines as i32 {
        return None;
    }
    let mut line = line;
    let mut column = content
        .cursor
        .point
        .column
        .0
        .min(backend.size.cols as usize);
    if anchor_extra_cells > 0 {
        let cols = backend.size.cols.max(1) as usize;
        let shifted = column.saturating_add(anchor_extra_cells);
        line = (line + (shifted / cols) as i32).min(backend.size.lines as i32 - 1);
        column = shifted % cols;
    }
    let x = terminal_rect.left() + backend.size.cell_width * column as f32;
    let y = terminal_rect.top() + backend.size.cell_height * line as f32;
    Some(Rect::from_min_size(
        Pos2::new(x, y),
        Vec2::new(1.0, backend.size.cell_height.max(1.0)),
    ))
}

/// 根据 egui IME 事件推导 Agent terminal 当前帧组合态。
///
/// egui 0.37 起不再转发 winit 的 Enabled/Disabled：非空 `Preedit` 表示正在组字，
/// 空 `Preedit` 表示输入法收起，`Commit` 是最终结果。
/// 需要跨事件保留“这一帧仍由 IME 接管按键”的语义。例：`Commit("你")` -> 2 cells。
fn terminal_ime_frame_state(
    events: &[egui::Event],
    previous_composing: bool,
) -> TerminalImeFrameState {
    let mut state = TerminalImeFrameState {
        composing_for_keys: previous_composing,
        composing_after: previous_composing,
        anchor_extra_cells: 0,
    };
    for event in events {
        match event {
            egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) if text.is_empty() => {
                // 输入法收起（取消或提交前的清空）：本帧按键归属不变。
                state.composing_after = false;
            }
            egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                state.composing_for_keys = true;
                state.composing_after = true;
                if cfg!(windows) {
                    state.anchor_extra_cells = terminal_text_width(text);
                }
            }
            egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                state.composing_for_keys = true;
                state.composing_after = false;
                if cfg!(windows) && state.anchor_extra_cells == 0 {
                    state.anchor_extra_cells = terminal_text_width(text);
                }
            }
            _ => {}
        }
    }
    state
}

/// 返回文本在终端里的显示 cell 宽度。
///
/// 适用场景：Windows IME 候选锚点需要临时跟随中文宽字符。例：`你好` -> 4。
fn terminal_text_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

fn ime_commit_texts(events: &[egui::Event]) -> impl Iterator<Item = String> + '_ {
    events.iter().filter_map(|event| match event {
        egui::Event::Ime(egui::ImeEvent::Commit(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    })
}

fn ime_commit_texts_without_text_duplicates(events: &[egui::Event]) -> Vec<String> {
    ime_commit_texts(events)
        .filter(|commit| {
            !events
                .iter()
                .any(|event| terminal_text_event_matches(event, commit))
        })
        .collect()
}

fn terminal_text_event_matches(event: &egui::Event, value: &str) -> bool {
    matches!(event, egui::Event::Text(text) if text == value)
}

/// Renders a borrowed alacritty terminal view directly into egui.
fn terminal_view(
    ui: &mut Ui,
    backend: &mut TerminalBackend,
    size: Vec2,
    mode: gui_theme::ThemeMode,
    font_id: FontId,
    request_focus: bool,
    accept_input: bool,
    workspace_root: &Path,
) -> egui::Response {
    let sense = if accept_input {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if request_focus {
        uiloop::egui::keep_focus(&response);
    } else {
        response.surrender_focus();
    }

    let font_measure = terminal_font_measure(ui, &font_id);
    backend.resize(size, font_measure);
    if accept_input {
        handle_terminal_pointer(ui, backend, rect, &response);
        update_terminal_mouse_cursor(ui, backend, &response);
    }
    paint_terminal(ui, backend, rect, mode, &font_id);
    if accept_input {
        paint_terminal_click_hover(ui, backend, rect, &response, workspace_root);
    }
    response
}

/// Updates the platform cursor according to terminal mouse reporting mode.
fn update_terminal_mouse_cursor(ui: &Ui, backend: &TerminalBackend, response: &egui::Response) {
    if !response.hovered() {
        return;
    }
    let mouse_mode = backend.term.lock().mode().intersects(TermMode::MOUSE_MODE);
    if mouse_mode {
        ui.ctx().set_cursor_icon(CursorIcon::Default);
    } else {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }
}

/// Converts remaining bell flash duration to overlay alpha.
fn terminal_bell_flash_alpha(remaining: Duration) -> u8 {
    let total = TERMINAL_BELL_FLASH_DURATION.as_secs_f32();
    let fraction = (remaining.as_secs_f32() / total).clamp(0.0, 1.0);
    (48.0 * fraction).round() as u8
}

/// 终端字体测量结果，适用于 PTY 尺寸和绘制策略共用。
struct TerminalFontMeasure {
    /// 单个终端 cell 的 egui 尺寸。
    cell_size: Vec2,
    /// 当前 ASCII 字体是否可以安全合并成 text run。
    ascii_text_runs: bool,
}

/// 测量终端字体 cell，适用于 PTY resize 和 ASCII 绘制合并判断。
fn terminal_font_measure(ui: &Ui, font_id: &FontId) -> TerminalFontMeasure {
    let ascii_galley = ui.painter().layout_no_wrap(
        "0123456789abcdefghijklmnopqrstuvwxyz".to_string(),
        font_id.clone(),
        egui::Color32::WHITE,
    );
    let primary = ui.fonts_mut(|fonts| {
        let space_width = fonts.glyph_width(font_id, ' ');
        TerminalFontMetrics {
            ascii_sample_width: ascii_galley.rect.width(),
            ascii_sample_chars: 36,
            space_width,
            row_height: fonts.row_height(font_id),
            ascii_monospace: terminal_ascii_is_monospace(space_width, |ch| {
                fonts.glyph_width(font_id, ch)
            }),
        }
    });
    let cjk_galley = ui.painter().layout_no_wrap(
        "中文，了".to_string(),
        font_id.clone(),
        egui::Color32::WHITE,
    );
    terminal_cell_measure_from_metrics(
        primary,
        CjkTerminalFontMetrics {
            sample_width: cjk_galley.rect.width(),
            sample_chars: 4,
            sample_height: cjk_galley.rect.height(),
        },
    )
}

/// 判断字体的可打印 ASCII 是否与空格严格同宽。
///
/// 适用场景：决定终端能否把一行 ASCII 合并成一个 LayoutJob。示例：等宽字体 -> true，比例字体 -> false。
fn terminal_ascii_is_monospace(space_width: f32, mut glyph_width: impl FnMut(char) -> f32) -> bool {
    space_width > 0.0
        && (b'!'..=b'~').all(|byte| (glyph_width(char::from(byte)) - space_width).abs() <= 0.01)
}

/// 组合主字体和 CJK fallback 指标，适用于终端 cell 测量。
fn terminal_cell_measure_from_metrics(
    primary: TerminalFontMetrics,
    cjk: CjkTerminalFontMetrics,
) -> TerminalFontMeasure {
    // 触发条件：Agent 终端同时启用 ASCII 等宽字体和中文 fallback 字体。
    // 不能用 CJK fallback 宽度抬高列宽：PTY 会收到偏小的列数，
    // 子进程的原始输出会按错误宽度重排并插入大量对齐空格。
    // 也不能用 W 这种极宽字母：彩色 token 分段绘制时会产生假空格。
    // 防止回归：中文仍可用较高行高显示，但 ASCII 列宽贴近真实单列。
    let _ = cjk.sample_width;
    let _ = cjk.sample_chars;
    // 等宽字体直接用真实字形宽度：样本 galley 的外框会做像素取整，平均值会略大于字宽，
    // 让整段排版的字形和 cell 网格逐列错开。
    let ascii_cell_width = if primary.ascii_monospace {
        primary.space_width
    } else {
        primary.ascii_sample_width / primary.ascii_sample_chars.max(1) as f32
    };
    let cell_width = ascii_cell_width.max(primary.space_width).max(1.0);
    TerminalFontMeasure {
        cell_size: Vec2::new(
            cell_width,
            primary.row_height.max(cjk.sample_height).ceil().max(1.0),
        ),
        // 触发条件：一行终端输出有上百个可见字符。
        // 合并时每个颜色是 LayoutJob 内独立 section，不会吃掉相邻 cell 的 ANSI 颜色。
        // 只有真正等宽时才合并：比例字体整段排版会让字形偏离 cell 网格。
        ascii_text_runs: primary.ascii_monospace,
    }
}

/// Handles pointer selection and scroll against the borrowed terminal backend.
fn handle_terminal_pointer(
    ui: &Ui,
    backend: &mut TerminalBackend,
    rect: Rect,
    response: &egui::Response,
) {
    let term_mode = *backend.term.lock().mode();
    // Trigger: pointer selection is implemented locally when the child app is
    // not responsible for selection.
    // Why not rely on drag_started: egui double/triple clicks are plain clicks,
    // so drag selection never runs and the terminal appears inert.
    // Prevents: semantic and line selection regressions for copied agent text.
    if response.triple_clicked_by(PointerButton::Primary) {
        if let Some(pos) = response
            .interact_pointer_pos()
            .filter(|pos| rect.contains(*pos))
        {
            backend.start_selection_with_type(rect, pos, SelectionType::Lines);
        }
        return;
    }
    if response.double_clicked_by(PointerButton::Primary) {
        if let Some(pos) = response
            .interact_pointer_pos()
            .filter(|pos| rect.contains(*pos))
        {
            backend.start_selection_with_type(rect, pos, SelectionType::Semantic);
        }
        return;
    }
    if term_mode.intersects(TermMode::MOUSE_MODE) {
        let bytes = ui.input(|state| {
            let input = TerminalPointerInput {
                modifiers: state.modifiers,
                pointer_pos: state.pointer.interact_pos(),
                primary_down: state.pointer.primary_down(),
                secondary_down: state.pointer.secondary_down(),
                middle_down: state.pointer.middle_down(),
            };
            terminal_mouse_input_bytes(&state.events, &input, rect, backend.size, term_mode)
        });
        if !bytes.is_empty() {
            backend.write_bytes(bytes);
        }
        return;
    }

    if response.drag_started()
        && let Some(pos) = response
            .interact_pointer_pos()
            .filter(|pos| rect.contains(*pos))
    {
        backend.start_selection(rect, pos);
    }
    if response.dragged()
        && let Some(pos) = response
            .interact_pointer_pos()
            .filter(|pos| rect.contains(*pos))
    {
        backend.update_selection(rect, pos);
    }
    if response.hovered()
        && ui
            .input(|input| input.pointer.hover_pos())
            .is_some_and(|pos| rect.contains(pos))
    {
        let scroll_y = ui.input(|input| input.smooth_scroll_delta.y);
        let lines = (scroll_y / backend.size.cell_height).round() as i32;
        backend.scroll(lines);
    }
}

/// Resolves a clicked Agent terminal URL or `path:line` token.
fn terminal_output_click(
    backend: &TerminalBackend,
    rect: Rect,
    response: &egui::Response,
    workspace_root: &Path,
    output_roots: &[PathBuf],
) -> Option<TerminalOutputClick> {
    if !response.clicked_by(PointerButton::Primary)
        || response.double_clicked()
        || response.triple_clicked()
    {
        return None;
    }
    let pos = response.interact_pointer_pos()?;
    if let Some(matched) = terminal_url_match_at_pos(backend, rect, pos) {
        return Some(TerminalOutputClick::Url(matched.url));
    }
    let matched = terminal_file_match_at_pos(backend, rect, pos, workspace_root)?;
    let path = resolve_terminal_file_path_from_roots(workspace_root, &matched.path, output_roots);
    terminal_output_click_for_resolved_path(path, matched.line, matched.end_line)
}

/// 将已解析的终端路径转成纯语法点击候选。
fn terminal_output_click_for_resolved_path(
    path: PathBuf,
    line: usize,
    end_line: Option<usize>,
) -> Option<TerminalOutputClick> {
    Some(TerminalOutputClick::PathCandidate(TerminalFileLineClick {
        path,
        line,
        end_line,
    }))
}

/// Paints an underline over hovered clickable Agent output.
fn paint_terminal_click_hover(
    ui: &Ui,
    backend: &TerminalBackend,
    rect: Rect,
    response: &egui::Response,
    workspace_root: &Path,
) {
    if !response.hovered() {
        return;
    }
    let Some(pos) = ui.input(|input| input.pointer.hover_pos()) else {
        return;
    };
    if let Some(matched) = terminal_url_match_at_pos(backend, rect, pos) {
        paint_terminal_match_underline(
            ui,
            backend,
            rect,
            matched.visible_line,
            matched.start_column,
            matched.end_column,
        );
        return;
    }
    let Some(matched) = terminal_file_match_at_pos(backend, rect, pos, workspace_root) else {
        return;
    };
    paint_terminal_match_underline(
        ui,
        backend,
        rect,
        matched.visible_line,
        matched.start_column,
        matched.end_column,
    );
}

/// Paints the underline for one clickable terminal token.
fn paint_terminal_match_underline(
    ui: &Ui,
    backend: &TerminalBackend,
    rect: Rect,
    visible_line: i32,
    start_column: usize,
    end_column: usize,
) {
    let y = rect.top() + backend.size.cell_height * (visible_line as f32 + 1.0) - 2.0;
    let x1 = rect.left() + backend.size.cell_width * start_column as f32;
    let x2 = rect.left() + backend.size.cell_width * end_column as f32;
    ui.painter_at(rect).line_segment(
        [Pos2::new(x1, y), Pos2::new(x2, y)],
        Stroke::new(1.0, gui_theme::primary()),
    );
}

/// Resolves a terminal position to an http/https URL token match.
fn terminal_url_match_at_pos(
    backend: &TerminalBackend,
    rect: Rect,
    pos: Pos2,
) -> Option<TerminalUrlMatch> {
    if !rect.contains(pos) {
        return None;
    }
    let column = ((pos.x - rect.left()) / backend.size.cell_width).floor() as usize;
    let visible_line = ((pos.y - rect.top()) / backend.size.cell_height).floor() as i32;
    if visible_line < 0 {
        return None;
    }
    let line = terminal_visible_line_text(backend, visible_line)?;
    url_match_at_column(&line, column, visible_line)
}

/// Reads one visible terminal line as plain text.
fn terminal_visible_line_text(backend: &TerminalBackend, visible_line: i32) -> Option<String> {
    let term = backend.term.lock();
    let content = term.renderable_content();
    let display_offset = content.display_offset as i32;
    let mut cells = vec![' '; backend.size.cols as usize];
    let mut seen = false;
    for indexed in content.display_iter {
        let line = indexed.point.line.0 + display_offset;
        if line != visible_line {
            continue;
        }
        let cell = indexed.cell;
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        let column = indexed.point.column.0;
        if let Some(slot) = cells.get_mut(column) {
            *slot = cell.c;
            seen = true;
        }
    }
    if !seen {
        return None;
    }
    let mut text = cells.into_iter().collect::<String>();
    trim_trailing_spaces(&mut text);
    Some(text)
}

#[cfg(test)]
/// Finds a `path:line` token that contains or sits near the clicked terminal column.
fn file_line_token_at_column(line: &str, column: usize) -> Option<TerminalFileLineClick> {
    file_line_match_at_column(line, column, 0).map(|matched| TerminalFileLineClick {
        path: matched.path,
        line: matched.line,
        end_line: matched.end_line,
    })
}

/// Resolves a terminal position to either `path:line` or a bare file path.
fn terminal_file_match_at_pos(
    backend: &TerminalBackend,
    rect: Rect,
    pos: Pos2,
    workspace_root: &Path,
) -> Option<TerminalFileLineMatch> {
    if !rect.contains(pos) {
        return None;
    }
    let column = ((pos.x - rect.left()) / backend.size.cell_width).floor() as usize;
    let visible_line = ((pos.y - rect.top()) / backend.size.cell_height).floor() as i32;
    if visible_line < 0 {
        return None;
    }
    let line = terminal_visible_line_text(backend, visible_line)?;
    let _ = workspace_root;
    terminal_output_match_at_column(&line, column, visible_line)
}

/// 绘制可见终端 cell，适用于避免复制 alacritty grid。
fn paint_terminal(
    ui: &Ui,
    backend: &TerminalBackend,
    rect: Rect,
    mode: gui_theme::ThemeMode,
    font_id: &FontId,
) {
    let paint_started_at = Instant::now();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, gui_theme::bg_for(mode));

    let term = backend.term.lock();
    let content = term.renderable_content();
    let display_offset = content.display_offset as i32;
    let selection = content.selection;
    let cursor = content.cursor;
    let colors = content.colors;
    let default_bg = gui_theme::bg_for(mode);
    // 背景必须位于所有文字、光标和装饰之下：先占位，最后统一填入合并后的背景矩形。
    // 不能在背景段结束时直接绘制：那时同一段内较早的文字已经画过，会被背景盖住。
    let bg_slot = painter.add(egui::Shape::Noop);
    let mut bg_shapes: Vec<egui::Shape> = Vec::new();
    // 同一行 ASCII cell 合并成一个多 section LayoutJob；同色相邻背景合并成一个矩形。
    let mut text_run: Option<TerminalTextRun> = None;
    let mut bg_run: Option<TerminalBgRun> = None;
    let mut visible_cells = 0u64;
    let mut text_cells = 0u64;
    let mut bg_cells = 0u64;
    let mut bg_rects = 0u64;
    let mut text_runs = 0u64;
    let mut joined_text_cells = 0u64;
    let mut cell_text_calls = 0u64;
    let cell_size = Vec2::new(backend.size.cell_width, backend.size.cell_height);

    for indexed in content.display_iter {
        let cell = indexed.cell;
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let line = indexed.point.line.0 + display_offset;
        if line < 0 {
            continue;
        }
        let column = indexed.point.column.0;
        let x = rect.left() + backend.size.cell_width * column as f32;
        let y = rect.top() + backend.size.cell_height * line as f32;
        if y > rect.bottom() {
            continue;
        }
        visible_cells += 1;
        let width_cells = if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        let cell_rect = Rect::from_min_size(
            Pos2::new(x, y),
            Vec2::new(cell_width(cell, backend.size.cell_width), cell_size.y),
        );
        let selected = selection.is_some_and(|range| range.contains(indexed.point));
        let (fg, bg) = terminal_cell_colors(cell, selected, colors, mode);
        let (fg, bg) = (gui_theme::egui_color(fg), gui_theme::egui_color(bg));
        if bg != default_bg {
            bg_cells += 1;
            match bg_run.as_mut() {
                Some(run) if run.line == line && run.next_column == column && run.color == bg => {
                    run.next_column = column + width_cells;
                }
                _ => {
                    bg_rects += u64::from(push_terminal_bg_run(
                        &mut bg_shapes,
                        rect,
                        cell_size,
                        bg_run.take(),
                    ));
                    bg_run = Some(TerminalBgRun {
                        line,
                        start_column: column,
                        next_column: column + width_cells,
                        color: bg,
                    });
                }
            }
        }
        let has_zerowidth = cell.zerowidth().is_some_and(|marks| !marks.is_empty());
        if cell.c != ' ' && cell.c != '\t' && !cell.flags.contains(Flags::HIDDEN) {
            text_cells += 1;
            text_cells += cell.zerowidth().map_or(0, |marks| marks.len() as u64);
        }
        if cursor.point == indexed.point && cursor.shape != CursorShape::Hidden {
            paint_terminal_cursor(&painter, cell_rect, cursor.shape, fg);
        }
        let glyph = if cell.flags.contains(Flags::HIDDEN) {
            ' '
        } else {
            cell.c
        };
        let joinable = backend.size.ascii_text_runs
            && width_cells == 1
            && !has_zerowidth
            && (glyph == ' ' || glyph.is_ascii_graphic());
        if joinable {
            let continues = text_run
                .as_ref()
                .is_some_and(|run| run.line == line && run.next_column == column);
            if !continues {
                text_runs += u64::from(paint_terminal_text_run(
                    &painter,
                    rect,
                    cell_size,
                    text_run.take(),
                ));
            }
            // 行首空白只占背景，不必开启文本段。
            if glyph != ' ' || continues {
                let run = text_run.get_or_insert_with(|| TerminalTextRun {
                    line,
                    start_column: column,
                    next_column: column,
                    job: egui::text::LayoutJob::default(),
                    font_id: font_id.clone(),
                });
                run.push(glyph, fg);
                run.next_column = column + 1;
                joined_text_cells += 1;
            }
        } else {
            text_runs += u64::from(paint_terminal_text_run(
                &painter,
                rect,
                cell_size,
                text_run.take(),
            ));
            cell_text_calls += paint_terminal_cell_text(&painter, cell, x, y, font_id, fg);
        }
        paint_terminal_decoration(&painter, cell, cell_rect, fg);
    }
    text_runs += u64::from(paint_terminal_text_run(
        &painter,
        rect,
        cell_size,
        text_run.take(),
    ));
    bg_rects += u64::from(push_terminal_bg_run(
        &mut bg_shapes,
        rect,
        cell_size,
        bg_run.take(),
    ));
    painter.set(bg_slot, egui::Shape::Vec(bg_shapes));
    crate::workspace::perf_log::add("terminal.paint_bg_rects", bg_rects);
    crate::workspace::perf_log::count("terminal.paint");
    crate::workspace::perf_log::add("terminal.paint_cells", visible_cells);
    crate::workspace::perf_log::add("terminal.paint_text_cells", text_cells);
    crate::workspace::perf_log::add("terminal.paint_bg_cells", bg_cells);
    crate::workspace::perf_log::add("terminal.paint_text_runs", text_runs);
    crate::workspace::perf_log::add("terminal.paint_joined_text_cells", joined_text_cells);
    crate::workspace::perf_log::add("terminal.paint_cell_text_calls", cell_text_calls);
    if backend.size.ascii_text_runs {
        crate::workspace::perf_log::count("terminal.paint_ascii_runs_enabled");
    } else {
        crate::workspace::perf_log::count("terminal.paint_ascii_runs_disabled");
    }
    crate::workspace::perf_log::duration_us("terminal.paint_us", paint_started_at.elapsed());
}

/// 一行内连续 ASCII cell 组成的待绘制文本段。
///
/// 适用场景：减少 egui 文本布局次数。示例：一行 120 个彩色 ASCII -> 一个 LayoutJob、多个 section。
struct TerminalTextRun {
    /// viewport 行号。
    line: i32,
    /// 文本段首列。
    start_column: usize,
    /// 下一个可接续的列。
    next_column: usize,
    /// 已累积的多颜色排版任务。
    job: egui::text::LayoutJob,
    /// 终端字体。
    font_id: FontId,
}

struct TerminalFontMetrics {
    /// 当前终端字体中混合 ASCII 样本的总宽度。
    ascii_sample_width: f32,
    /// 混合 ASCII 样本包含的字符数。
    ascii_sample_chars: usize,
    /// 终端空白格使用的空格字形宽度。
    space_width: f32,
    /// 主终端字体族上报的行高。
    row_height: f32,
    /// 所有可打印 ASCII 与空格是否同宽；只有真正等宽才能整段排版而不偏离 cell 网格。
    ascii_monospace: bool,
}

struct CjkTerminalFontMetrics {
    /// CJK 样本布局后的总宽度。
    sample_width: f32,
    /// CJK 样本包含的字符数。
    sample_chars: usize,
    /// CJK 样本布局后的高度。
    sample_height: f32,
}

impl TerminalTextRun {
    /// 追加一个 cell 字符；与上一个 section 同色时只扩展字节范围。
    fn push(&mut self, glyph: char, color: Color32) {
        let start = egui::text::ByteIndex(self.job.text.len());
        self.job.text.push(glyph);
        let end = egui::text::ByteIndex(self.job.text.len());
        if let Some(section) = self.job.sections.last_mut()
            && section.format.color == color
            && section.byte_range.end == start
        {
            section.byte_range.end = end;
            return;
        }
        self.job.sections.push(egui::text::LayoutSection::new(
            start..end,
            egui::TextFormat {
                font_id: self.font_id.clone(),
                color,
                ..Default::default()
            },
        ));
    }
}

/// 一行内连续同色背景 cell。
struct TerminalBgRun {
    /// viewport 行号。
    line: i32,
    /// 首列。
    start_column: usize,
    /// 下一个可接续的列。
    next_column: usize,
    /// 背景色。
    color: Color32,
}

/// 收集一段合并后的背景矩形，返回是否产生矩形。
fn push_terminal_bg_run(
    shapes: &mut Vec<egui::Shape>,
    rect: Rect,
    cell_size: Vec2,
    run: Option<TerminalBgRun>,
) -> bool {
    let Some(run) = run else {
        return false;
    };
    let min = Pos2::new(
        rect.left() + cell_size.x * run.start_column as f32,
        rect.top() + cell_size.y * run.line as f32,
    );
    let size = Vec2::new(
        cell_size.x * (run.next_column - run.start_column) as f32,
        cell_size.y,
    );
    shapes.push(egui::Shape::rect_filled(
        Rect::from_min_size(min, size),
        0.0,
        run.color,
    ));
    true
}

/// 排版并绘制一个文本段，返回是否实际绘制。
///
/// 触发条件：终端单帧有大量可见字符。
/// 不能逐 cell 画 ASCII：egui 每次 text 都会单独布局并生成网格。
/// 防止回归：Agent 输出高频刷新时产生海量 LayoutJob。
fn paint_terminal_text_run(
    painter: &egui::Painter,
    rect: Rect,
    cell_size: Vec2,
    run: Option<TerminalTextRun>,
) -> bool {
    let Some(mut run) = run else {
        return false;
    };
    // 行尾空白不需要排版。
    let trimmed = run.job.text.trim_end_matches(' ').len();
    if trimmed == 0 {
        return false;
    }
    run.job.text.truncate(trimmed);
    run.job.sections.retain_mut(|section| {
        section.byte_range.end = section.byte_range.end.min(egui::text::ByteIndex(trimmed));
        section.byte_range.start < section.byte_range.end
    });
    run.job.wrap.max_width = f32::INFINITY;
    run.job.break_on_newline = false;
    let galley = painter.layout_job(run.job);
    painter.galley(
        Pos2::new(
            rect.left() + cell_size.x * run.start_column as f32,
            rect.top() + cell_size.y * run.line as f32,
        ),
        galley,
        gui_theme::text(),
    );
    true
}

/// 绘制不能安全合并的单个终端 cell。
fn paint_terminal_cell_text(
    painter: &egui::Painter,
    cell: &Cell,
    x: f32,
    y: f32,
    font_id: &FontId,
    color: egui::Color32,
) -> u64 {
    if cell.c == ' ' || cell.c == '\t' || cell.flags.contains(Flags::HIDDEN) {
        return 0;
    }
    let mut calls = 1;
    painter.text(
        Pos2::new(x, y),
        Align2::LEFT_TOP,
        cell.c.to_string(),
        font_id.clone(),
        color,
    );
    for mark in cell.zerowidth().unwrap_or_default() {
        calls += 1;
        painter.text(
            Pos2::new(x, y),
            Align2::LEFT_TOP,
            mark.to_string(),
            font_id.clone(),
            color,
        );
    }
    calls
}

/// Paints the cursor shape requested by alacritty.
fn paint_terminal_cursor(
    painter: &egui::Painter,
    rect: Rect,
    shape: CursorShape,
    color: egui::Color32,
) {
    match shape {
        CursorShape::Block => {
            painter.rect_filled(rect, 0.0, color.linear_multiply(0.55));
        }
        CursorShape::HollowBlock => {
            painter.rect_stroke(rect, 0.0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
        }
        CursorShape::Underline => {
            painter.line_segment(
                [rect.left_bottom(), rect.right_bottom()],
                Stroke::new(2.0, color),
            );
        }
        CursorShape::Beam => {
            painter.line_segment(
                [rect.left_top(), rect.left_bottom()],
                Stroke::new(2.0, color),
            );
        }
        CursorShape::Hidden => {}
    }
}

/// Paints underline, strikeout, and other simple terminal text decorations.
fn paint_terminal_decoration(
    painter: &egui::Painter,
    cell: &Cell,
    rect: Rect,
    color: egui::Color32,
) {
    if cell.flags.intersects(Flags::ALL_UNDERLINES) {
        let y = rect.bottom() - 2.0;
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, color),
        );
    }
    if cell.flags.contains(Flags::STRIKEOUT) {
        let y = rect.center().y;
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, color),
        );
    }
}

fn terminal_font(size: f32, kind: TerminalSurfaceKind) -> FontId {
    FontId::new(clamped_terminal_font_size(size), font_family(kind))
}

fn clamped_terminal_font_size(size: f32) -> f32 {
    size.clamp(9.0, 28.0)
}

fn font_family(kind: TerminalSurfaceKind) -> FontFamily {
    match kind {
        TerminalSurfaceKind::Agent => gui_theme::agent_system_font_family(),
        TerminalSurfaceKind::Workspace | TerminalSurfaceKind::Helix => {
            gui_theme::terminal_system_font_family()
        }
    }
}

#[cfg(test)]
#[path = "terminal_host_test.rs"]
mod terminal_host_test;

#[cfg(test)]
#[path = "terminal_paint_test.rs"]
mod terminal_paint_test;
