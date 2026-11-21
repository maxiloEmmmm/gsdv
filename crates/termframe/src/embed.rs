//! 完整的嵌入子终端：启动 PTY、读取循环、事件回调、输入转发（仅 Unix）。
//!
//! 线程模型：一个读取线程负责 `PTY -> 解析 -> Term`，每批输出递增序号并通过回调通知应用；
//! 应用在自己的主循环里调用 [`EmbeddedTerminal::update`] 拉取增量。
//! 后台线程从不直接修改应用状态。

use crate::input::{KeyModes, MouseModes, encode_key, encode_mouse, encode_paste};
use crate::style::Rgb;
use crate::term::{EncodeOptions, Palette, TermFrame, TermView, snapshot};
use alacritty_terminal::event::{Event as PtyEvent, EventListener, OnResize, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::tty::{self, Options as PtyOptions, Pty, Shell};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor, StdSyncHandler};
use crossterm::event::{KeyEvent, KeyModifiers, MouseEventKind};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// 子终端发给应用的事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TermEvent {
    /// 有新输出（应用应在下一帧调用 `update`）。
    Output,
    /// 标题变化；`None` 表示重置。
    Title(Option<String>),
    /// 响铃。
    Bell,
    /// 子程序请求写入剪贴板（OSC 52）。
    Clipboard(String),
    /// 子进程退出，附带退出码（若可得）。
    Exit(Option<i32>),
}

/// 要启动的命令。
#[derive(Debug, Clone, Default)]
pub struct CommandSpec {
    /// 程序路径；`None` 使用 `$SHELL`。
    pub program: Option<String>,
    /// 参数。
    pub args: Vec<String>,
    /// 工作目录。
    pub cwd: Option<PathBuf>,
    /// 额外环境变量。
    pub env: HashMap<String, String>,
}

impl CommandSpec {
    /// 运行指定程序。
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: Some(program.into()),
            ..Self::default()
        }
    }

    /// 追加参数。
    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    /// 设置工作目录。
    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    /// 设置环境变量。
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }
}

type Notify = Arc<dyn Fn(TermEvent) + Send + Sync>;

/// alacritty 事件监听：查询回复写回 PTY，其余事件转给应用。
#[derive(Clone)]
pub struct Listener {
    writer: Arc<File>,
    notify: Notify,
    size: Arc<Mutex<WindowSize>>,
}

impl EventListener for Listener {
    fn send_event(&self, event: PtyEvent) {
        match event {
            // 子程序的查询（DA、DSR 等）需要原样回写。
            PtyEvent::PtyWrite(text) => {
                let _ = write_all_fd(&self.writer, text.as_bytes());
            }
            PtyEvent::TextAreaSizeRequest(format) => {
                let size = *self.size.lock().unwrap_or_else(|error| error.into_inner());
                let _ = write_all_fd(&self.writer, format(size).as_bytes());
            }
            PtyEvent::Title(title) => (self.notify)(TermEvent::Title(Some(title))),
            PtyEvent::ResetTitle => (self.notify)(TermEvent::Title(None)),
            PtyEvent::Bell => (self.notify)(TermEvent::Bell),
            PtyEvent::ClipboardStore(_, text) => (self.notify)(TermEvent::Clipboard(text)),
            _ => {}
        }
    }
}

/// 一个运行中的嵌入子终端。
pub struct EmbeddedTerminal {
    term: Arc<FairMutex<Term<Listener>>>,
    writer: Arc<File>,
    pty: Arc<Mutex<Pty>>,
    size: Arc<Mutex<WindowSize>>,
    sequence: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    options: EncodeOptions,
}

impl EmbeddedTerminal {
    /// 启动命令；`notify` 在读取线程里被调用，应只做轻量工作（例如把事件投递到应用队列）。
    pub fn spawn(
        command: CommandSpec,
        (cols, rows): (u16, u16),
        notify: impl Fn(TermEvent) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let notify: Notify = Arc::new(notify);
        let window = WindowSize {
            num_lines: rows.max(1),
            num_cols: cols.max(1),
            cell_width: 1,
            cell_height: 1,
        };
        let mut env = command.env.clone();
        env.entry("TERM".into())
            .or_insert_with(|| "xterm-256color".into());
        env.entry("COLORTERM".into())
            .or_insert_with(|| "truecolor".into());
        let options = PtyOptions {
            shell: command
                .program
                .clone()
                .or_else(|| std::env::var("SHELL").ok())
                .map(|program| Shell::new(program, command.args.clone())),
            working_directory: command.cwd.clone(),
            drain_on_exit: true,
            env,
            #[cfg(target_os = "windows")]
            escape_args: false,
        };
        let pty = tty::new(&options, window, 0)?;
        let writer = Arc::new(pty.file().try_clone()?);
        let reader_file = pty.file().try_clone()?;
        let child_pid = pty.child().id() as i32;
        let size = Arc::new(Mutex::new(window));
        let listener = Listener {
            writer: writer.clone(),
            notify: notify.clone(),
            size: size.clone(),
        };
        let term = Arc::new(FairMutex::new(Term::new(
            Config::default(),
            &TermSize(window),
            listener,
        )));
        let sequence = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let reader = {
            let term = term.clone();
            let sequence = sequence.clone();
            let stop = stop.clone();
            std::thread::Builder::new()
                .name("termframe-pty".into())
                .spawn(move || read_loop(reader_file, term, sequence, stop, notify, child_pid))?
        };
        Ok(Self {
            term,
            writer,
            pty: Arc::new(Mutex::new(pty)),
            size,
            sequence,
            stop,
            reader: Some(reader),
            options: EncodeOptions::default(),
        })
    }

    /// 设置编码选项（例如宿主终端不支持 BCE 时关闭 ECH）。
    pub fn set_encode_options(&mut self, options: EncodeOptions) {
        self.options = options;
    }

    /// 底层终端状态（只读场景请尽快释放锁）。
    pub fn term(&self) -> &Arc<FairMutex<Term<Listener>>> {
        &self.term
    }

    /// 当前输出序号。
    pub fn sequence(&self) -> u64 {
        self.sequence.load(Ordering::Acquire)
    }

    /// 调整尺寸（列, 行）。
    pub fn resize(&self, (cols, rows): (u16, u16)) {
        let window = WindowSize {
            num_lines: rows.max(1),
            num_cols: cols.max(1),
            cell_width: 1,
            cell_height: 1,
        };
        {
            let mut size = self.size.lock().unwrap_or_else(|error| error.into_inner());
            if (size.num_cols, size.num_lines) == (window.num_cols, window.num_lines) {
                return;
            }
            *size = window;
        }
        self.term.lock().resize(TermSize(window));
        self.pty
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .on_resize(window);
        self.sequence.fetch_add(1, Ordering::AcqRel);
    }

    /// 写入原始字节。
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        write_all_fd(&self.writer, bytes)
    }

    /// 按子程序请求的键盘模式转发按键，返回是否发送。
    pub fn send_key(&self, key: &KeyEvent) -> io::Result<bool> {
        let modes = KeyModes::from_term_mode(*self.term.lock().mode());
        match encode_key(key, modes) {
            Some(bytes) => self.write(&bytes).map(|()| true),
            None => Ok(false),
        }
    }

    /// 按子程序请求的鼠标模式转发鼠标事件（坐标为子终端内 0 基），返回是否发送。
    pub fn send_mouse(
        &self,
        kind: MouseEventKind,
        modifiers: KeyModifiers,
        column: u16,
        row: u16,
    ) -> io::Result<bool> {
        let modes = MouseModes::from_term_mode(*self.term.lock().mode());
        match encode_mouse(kind, modifiers, column, row, modes) {
            Some(bytes) => self.write(&bytes).map(|()| true),
            None => Ok(false),
        }
    }

    /// 粘贴文本（遵守 bracketed paste）。
    pub fn paste(&self, text: &str) -> io::Result<()> {
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        self.write(&encode_paste(text, bracketed))
    }

    /// 拉取增量；没有新输出时不加锁。返回画面是否变化。
    pub fn update(
        &self,
        view: &mut TermView,
        frame: &mut TermFrame,
        scroll_offset: usize,
        palette: &dyn Palette,
    ) -> bool {
        let sequence = self.sequence();
        if !view.needs_update(sequence) {
            return false;
        }
        let mut term = self.term.lock();
        view.update(&mut term, sequence, scroll_offset, palette, frame)
    }

    /// 一次性生成 viewport（例如查看历史）。
    pub fn snapshot(&self, scroll_offset: usize, palette: &dyn Palette) -> TermFrame {
        snapshot(&self.term.lock(), scroll_offset, palette, self.options)
    }

    /// 子程序是否接管鼠标滚轮。
    pub fn owns_scroll(&self) -> bool {
        crate::term::owns_scroll(&self.term.lock())
    }
}

impl Drop for EmbeddedTerminal {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

/// alacritty 需要的尺寸描述。
struct TermSize(WindowSize);

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        usize::from(self.0.num_lines)
    }
    fn screen_lines(&self) -> usize {
        usize::from(self.0.num_lines)
    }
    fn columns(&self) -> usize {
        usize::from(self.0.num_cols)
    }
}

/// 读取线程：poll -> read -> 加锁解析 -> 递增序号 -> 通知。
fn read_loop(
    mut file: File,
    term: Arc<FairMutex<Term<Listener>>>,
    sequence: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    notify: Notify,
    child_pid: i32,
) {
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    while !stop.load(Ordering::Acquire) {
        let mut poll_fd = libc::pollfd {
            fd: file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: 单个有效 pollfd。
        let ready = unsafe { libc::poll(&mut poll_fd, 1, 50) };
        if ready < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if ready == 0 {
            continue;
        }
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                {
                    let mut term = term.lock();
                    parser.advance(&mut *term, &buffer[..read]);
                }
                sequence.fetch_add(1, Ordering::AcqRel);
                notify(TermEvent::Output);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            // Linux 上子进程退出后读到 EIO。
            Err(_) => break,
        }
    }
    if stop.load(Ordering::Acquire) {
        return;
    }
    let mut status = 0;
    // SAFETY: 回收本线程启动的子进程；失败时返回值为负。
    let reaped = unsafe { libc::waitpid(child_pid, &mut status, 0) };
    let code = (reaped == child_pid && libc::WIFEXITED(status)).then(|| libc::WEXITSTATUS(status));
    notify(TermEvent::Exit(code));
}

/// 向非阻塞 PTY 写入全部字节；缓冲区满时等待可写。
fn write_all_fd(file: &File, mut bytes: &[u8]) -> io::Result<()> {
    let mut writer = file;
    while !bytes.is_empty() {
        match writer.write(bytes) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(written) => bytes = &bytes[written..],
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                let mut poll_fd = libc::pollfd {
                    fd: file.as_raw_fd(),
                    events: libc::POLLOUT,
                    revents: 0,
                };
                // SAFETY: 单个有效 pollfd。
                unsafe { libc::poll(&mut poll_fd, 1, 100) };
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// xterm 默认 256 色调色板；尊重子程序通过 OSC 4/10/11 设置的颜色。
#[derive(Debug, Clone, Copy)]
pub struct DefaultPalette {
    /// 默认前景。
    pub foreground: Rgb,
    /// 默认背景。
    pub background: Rgb,
}

impl Default for DefaultPalette {
    fn default() -> Self {
        Self {
            foreground: Rgb(204, 204, 204),
            background: Rgb(16, 16, 16),
        }
    }
}

const ANSI_16: [Rgb; 16] = [
    Rgb(0, 0, 0),
    Rgb(205, 49, 49),
    Rgb(13, 188, 121),
    Rgb(229, 229, 16),
    Rgb(36, 114, 200),
    Rgb(188, 63, 188),
    Rgb(17, 168, 205),
    Rgb(229, 229, 229),
    Rgb(102, 102, 102),
    Rgb(241, 76, 76),
    Rgb(35, 209, 139),
    Rgb(245, 245, 67),
    Rgb(59, 142, 234),
    Rgb(214, 112, 214),
    Rgb(41, 184, 219),
    Rgb(255, 255, 255),
];

impl DefaultPalette {
    fn indexed(&self, index: u8, colors: &Colors) -> Rgb {
        if let Some(rgb) = colors[usize::from(index)] {
            return Rgb(rgb.r, rgb.g, rgb.b);
        }
        match index {
            0..=15 => ANSI_16[usize::from(index)],
            16..=231 => {
                let index = index - 16;
                let level = |value: u8| if value == 0 { 0 } else { 55 + value * 40 };
                Rgb(level(index / 36), level((index / 6) % 6), level(index % 6))
            }
            _ => {
                let gray = 8 + (index - 232) * 10;
                Rgb(gray, gray, gray)
            }
        }
    }

    fn resolve(&self, color: Color, colors: &Colors, foreground: bool) -> Rgb {
        match color {
            Color::Spec(rgb) => Rgb(rgb.r, rgb.g, rgb.b),
            Color::Indexed(index) => self.indexed(index, colors),
            Color::Named(named) => {
                if let Some(rgb) = colors[named] {
                    return Rgb(rgb.r, rgb.g, rgb.b);
                }
                match named {
                    NamedColor::Foreground
                    | NamedColor::BrightForeground
                    | NamedColor::DimForeground => self.foreground,
                    NamedColor::Background => self.background,
                    NamedColor::Cursor => self.foreground,
                    other => {
                        let index = other as usize;
                        if index < 16 {
                            ANSI_16[index]
                        } else if let Some(normal) =
                            index.checked_sub(NamedColor::DimBlack as usize)
                        {
                            let Rgb(r, g, b) = ANSI_16[normal.min(7)];
                            Rgb(r / 3 * 2, g / 3 * 2, b / 3 * 2)
                        } else if foreground {
                            self.foreground
                        } else {
                            self.background
                        }
                    }
                }
            }
        }
    }
}

impl Palette for DefaultPalette {
    fn cell_colors(&self, cell: &Cell, colors: &Colors) -> (Rgb, Rgb) {
        let mut fg = self.resolve(cell.fg, colors, true);
        let mut bg = self.resolve(cell.bg, colors, false);
        if cell.flags.intersects(Flags::DIM | Flags::DIM_BOLD) {
            fg = Rgb(fg.0 / 3 * 2, fg.1 / 3 * 2, fg.2 / 3 * 2);
        }
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cell.flags.contains(Flags::HIDDEN) {
            fg = bg;
        }
        (fg, bg)
    }

    fn key(&self) -> u64 {
        let Rgb(a, b, c) = self.foreground;
        let Rgb(d, e, f) = self.background;
        u64::from_le_bytes([a, b, c, d, e, f, 0, 0])
    }
}

#[cfg(test)]
#[path = "embed_test.rs"]
mod tests;
