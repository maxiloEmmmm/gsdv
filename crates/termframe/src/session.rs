//! 终端会话：进入/恢复 raw mode、alternate screen、鼠标与键盘增强，并把帧输出到终端。

use crate::caps::{Capabilities, query_terminal};
use crate::diff::{DiffOptions, FrameStats, Renderer};
use crate::frame::Frame;
use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use crossterm::{cursor, execute};
use std::io::{self, Stdout, Write, stdout};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, Once};
use std::thread::ThreadId;
use std::time::Duration;

/// 会话已修改的终端状态位，供 panic 钩子恢复。
static ACTIVE_STATE: AtomicU8 = AtomicU8::new(0);
const STATE_ACTIVE: u8 = 1;
const STATE_MOUSE: u8 = 2;
const STATE_KEYBOARD: u8 = 4;
const STATE_PASTE: u8 = 8;
const STATE_FOCUS: u8 = 16;
static PANIC_HOOK: Once = Once::new();
/// 进入会话的线程：只有它 panic 才结束会话。
static SESSION_THREAD: Mutex<Option<ThreadId>> = Mutex::new(None);

/// 会话构建器。
#[derive(Debug, Clone)]
pub struct SessionBuilder {
    mouse: bool,
    keyboard_enhancement: bool,
    bracketed_paste: bool,
    /// Report focus in/out as `Event::FocusGained` / `FocusLost`.
    focus_change: bool,
    detect: Option<Duration>,
    capabilities: Option<Capabilities>,
}

impl Default for SessionBuilder {
    fn default() -> Self {
        Self {
            mouse: true,
            keyboard_enhancement: true,
            bracketed_paste: false,
            focus_change: false,
            detect: Some(Duration::from_millis(100)),
            capabilities: None,
        }
    }
}

impl SessionBuilder {
    /// 是否捕获鼠标（默认开）。
    pub fn mouse(mut self, on: bool) -> Self {
        self.mouse = on;
        self
    }

    /// 终端支持时启用 kitty 键盘增强（默认开）。
    pub fn keyboard_enhancement(mut self, on: bool) -> Self {
        self.keyboard_enhancement = on;
        self
    }

    /// 启用 bracketed paste（默认关）。
    pub fn bracketed_paste(mut self, on: bool) -> Self {
        self.bracketed_paste = on;
        self
    }

    /// 上报终端焦点变化（默认关），例如切回终端窗口 -> `Event::FocusGained`。
    pub fn focus_change(mut self, on: bool) -> Self {
        self.focus_change = on;
        self
    }

    /// 能力检测超时；`None` 关闭检测，只用环境变量推断（默认 100ms）。
    pub fn detect_capabilities(mut self, timeout: Option<Duration>) -> Self {
        self.detect = timeout;
        self
    }

    /// 直接指定能力，跳过检测。
    pub fn capabilities(mut self, capabilities: Capabilities) -> Self {
        self.capabilities = Some(capabilities);
        self
    }

    /// 进入 TUI 终端模式。
    pub fn enter(self) -> io::Result<Session> {
        install_panic_hook();
        if let Ok(mut thread) = SESSION_THREAD.lock() {
            *thread = Some(std::thread::current().id());
        }
        enable_raw_mode()?;
        ACTIVE_STATE.store(STATE_ACTIVE, Ordering::SeqCst);
        let capabilities = match self.capabilities {
            Some(capabilities) => capabilities,
            None => {
                let mut capabilities = Capabilities::from_env();
                if let Some(timeout) = self.detect
                    && let Ok(replies) = query_terminal(timeout)
                {
                    capabilities.apply_replies(&replies);
                }
                capabilities
            }
        };
        let mut out = stdout();
        let mut state = STATE_ACTIVE;
        let result = (|| -> io::Result<()> {
            execute!(out, EnterAlternateScreen, cursor::Hide)?;
            if self.mouse {
                execute!(out, EnableMouseCapture)?;
                state |= STATE_MOUSE;
            }
            if self.bracketed_paste {
                execute!(out, EnableBracketedPaste)?;
                state |= STATE_PASTE;
            }
            if self.focus_change {
                execute!(out, EnableFocusChange)?;
                state |= STATE_FOCUS;
            }
            if self.keyboard_enhancement && capabilities.kitty_keyboard {
                execute!(
                    out,
                    PushKeyboardEnhancementFlags(
                        KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                            | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES
                            | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
                            | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
                    )
                )?;
                state |= STATE_KEYBOARD;
            }
            Ok(())
        })();
        ACTIVE_STATE.store(state, Ordering::SeqCst);
        if let Err(error) = result {
            restore_terminal(state);
            return Err(error);
        }
        let renderer = Renderer::new(DiffOptions {
            scroll_regions: capabilities.scroll_regions,
            synchronized: capabilities.synchronized_output,
        });
        let size = crossterm::terminal::size()?;
        Ok(Session {
            out,
            capabilities,
            renderer,
            size,
            state,
        })
    }
}

/// 一个活动的 TUI 终端会话；Drop 时恢复终端。
#[derive(Debug)]
pub struct Session {
    out: Stdout,
    capabilities: Capabilities,
    renderer: Renderer,
    size: (u16, u16),
    state: u8,
}

impl Session {
    /// 构建器。
    pub fn builder() -> SessionBuilder {
        SessionBuilder::default()
    }

    /// 使用默认选项进入会话。
    pub fn enter() -> io::Result<Session> {
        SessionBuilder::default().enter()
    }

    /// 检测到的能力。
    pub fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    /// 当前终端尺寸。
    pub fn size(&self) -> (u16, u16) {
        self.size
    }

    /// 处理 resize：更新尺寸并让下一帧整屏重画。
    pub fn resize(&mut self, size: (u16, u16)) {
        self.size = size;
        self.renderer.invalidate();
    }

    /// 差量渲染器（可读取上一帧、修改选项）。
    pub fn renderer(&mut self) -> &mut Renderer {
        &mut self.renderer
    }

    /// 直接写入终端的原始输出（例如 OSC 52），在下一帧之前送达。
    pub fn writer(&mut self) -> &mut Stdout {
        &mut self.out
    }

    /// 差量输出一帧；之后 `frame` 持有可复用的旧内存，下次绘制前先 `reset`。
    pub fn present(
        &mut self,
        frame: &mut Frame,
        cursor: Option<(u16, u16)>,
    ) -> io::Result<FrameStats> {
        self.renderer.present(&mut self.out, frame, cursor)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        restore_terminal(self.state);
        ACTIVE_STATE.store(0, Ordering::SeqCst);
    }
}

/// 按状态位恢复终端。panic 钩子和 Drop 共用。
fn restore_terminal(state: u8) {
    if state & STATE_ACTIVE == 0 {
        return;
    }
    let mut out = stdout();
    // 确保同步输出关闭，避免终端停在"冻结"状态。
    let _ = out.write_all(b"\x1b[?2026l\x1b[0m\x1b[r");
    if state & STATE_KEYBOARD != 0 {
        let _ = execute!(out, PopKeyboardEnhancementFlags);
    }
    if state & STATE_PASTE != 0 {
        let _ = execute!(out, DisableBracketedPaste);
    }
    if state & STATE_FOCUS != 0 {
        let _ = execute!(out, DisableFocusChange);
    }
    if state & STATE_MOUSE != 0 {
        let _ = execute!(out, DisableMouseCapture);
    }
    let _ = execute!(out, cursor::Show, LeaveAlternateScreen);
    let _ = disable_raw_mode();
}

/// 会话线程 panic 时先恢复终端再打印 panic 信息。
///
/// 别的线程 panic 时会话还在用终端：这时恢复成行输入模式，按键和鼠标就再也到不了应用，画面像是卡死。
/// 示例：后台任务 panic -> 只打印；会话线程 panic -> 恢复后打印。
fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let session = SESSION_THREAD.lock().is_ok_and(|thread| {
                thread.is_none_or(|thread| thread == std::thread::current().id())
            });
            if session {
                let state = ACTIVE_STATE.swap(0, Ordering::SeqCst);
                restore_terminal(state);
            }
            previous(info);
        }));
    });
}
