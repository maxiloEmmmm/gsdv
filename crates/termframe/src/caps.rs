//! 终端能力：环境变量推断 + 终端查询（DA1 作为哨兵，带超时）。

use std::time::Duration;

/// 渲染相关的终端能力。所有字段都可由应用覆盖。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// 支持 DEC mode 2026 同步输出。
    pub synchronized_output: bool,
    /// 支持 kitty 键盘协议。
    pub kitty_keyboard: bool,
    /// DA1 报告支持 Sixel。
    pub sixel: bool,
    /// 支持 24 位颜色。
    pub truecolor: bool,
    /// 支持 DECSTBM 滚动区域（几乎所有终端都支持）。
    pub scroll_regions: bool,
    /// 支持 BCE（背景色擦除），允许用 ECH 擦除带背景色的行尾。
    pub background_color_erase: bool,
    /// 运行在 tmux 内。
    pub in_tmux: bool,
    /// 支持 kitty 文字尺寸协议（OSC 66：`ESC ] 66 ; s=2 ; 文字 ST` 画放大的字，可以只占一行里的一段）。
    /// 由查询检测：`OSC 66 ; w=2 ; 空格` 前后各发一次光标位置查询，光标前进两格即支持。
    pub text_sizing: bool,
    /// 支持 DEC 双宽双高行（`ESC # 3` / `ESC # 4` / `ESC # 6`）。没有查询方法，按环境变量推断
    /// （xterm、VTE、Konsole、Windows Terminal、Terminal.app、WezTerm、mintty）；作用于整行。
    pub double_size_lines: bool,
    /// 终端背景色（OSC 11 查询的回复，RGB）；终端不回复时为 `None`。图表等需要按背景混合半透明颜色、
    /// 调整对比度的组件用它代替"假定深色底"。
    pub background: Option<(u8, u8, u8)>,
    /// 终端是否回复了查询（false 表示超时或未查询，以上查询类字段为保守值）。
    pub queried: bool,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self {
            synchronized_output: false,
            kitty_keyboard: false,
            sixel: false,
            truecolor: true,
            scroll_regions: true,
            background_color_erase: true,
            in_tmux: false,
            text_sizing: false,
            double_size_lines: false,
            background: None,
            queried: false,
        }
    }
}

impl Capabilities {
    /// 只根据环境变量推断（不与终端交互）。
    pub fn from_env() -> Self {
        let env = |key: &str| std::env::var(key).unwrap_or_default();
        let term = env("TERM");
        let colorterm = env("COLORTERM");
        Self {
            truecolor: colorterm.contains("truecolor")
                || colorterm.contains("24bit")
                || !term.is_empty(),
            in_tmux: !env("TMUX").is_empty(),
            double_size_lines: double_size_lines_from_env(|k| std::env::var(k).ok()),
            // 极少数终端没有 BCE；`TERM=dumb` 等情况保守处理。
            background_color_erase: term != "dumb",
            scroll_regions: term != "dumb",
            ..Self::default()
        }
    }

    /// 根据终端对查询的回复更新能力。
    pub fn apply_replies(&mut self, replies: &[u8]) {
        let parsed = parse_replies(replies);
        self.queried = parsed.da1;
        if parsed.da1 {
            self.synchronized_output = parsed.synchronized_output;
            self.kitty_keyboard = parsed.kitty_keyboard;
            self.sixel = parsed.sixel;
            self.text_sizing = parsed.text_sizing;
        }
        if parsed.background.is_some() {
            self.background = parsed.background;
        }
    }
}

/// 按环境变量推断终端是否支持 DEC 双宽双高行（tmux 里不用：tmux 不转发行属性）。
pub fn double_size_lines_from_env(env: impl Fn(&str) -> Option<String>) -> bool {
    let has = |k: &str| env(k).is_some_and(|v| !v.is_empty());
    if has("TMUX") {
        return false;
    }
    let program = env("TERM_PROGRAM").unwrap_or_default();
    has("XTERM_VERSION")
        || has("VTE_VERSION")
        || has("KONSOLE_VERSION")
        || has("WT_SESSION")
        || matches!(program.as_str(), "Apple_Terminal" | "WezTerm" | "mintty")
}

/// 查询序列：同步输出模式、kitty 键盘、kitty 文字尺寸（回车后光标位置 → `OSC 66 w=2` 的空格 →
/// 光标位置，再回车擦掉这一行）、背景色（`OSC 11 ; ?`），最后 DA1 作为哨兵。
pub const QUERY: &[u8] =
    b"\x1b[?2026$p\x1b[?u\r\x1b[6n\x1b]66;w=2; \x07\x1b[6n\r\x1b[2K\x1b]11;?\x07\x1b[c";

/// 解析出的查询结果。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QueryReplies {
    /// 收到 DA1 回复（即所有回复都已到达）。
    pub da1: bool,
    /// DECRPM 报告 2026 已识别（状态 1-4）。
    pub synchronized_output: bool,
    /// 收到 kitty 键盘 flags 回复。
    pub kitty_keyboard: bool,
    /// DA1 参数包含 4（Sixel）。
    pub sixel: bool,
    /// 两次光标位置回复之间前进了两格（kitty 文字尺寸协议，`OSC 66 ; w=2`）。
    pub text_sizing: bool,
    /// 背景色（`OSC 11 ; rgb:RRRR/GGGG/BBBB` 回复）。
    pub background: Option<(u8, u8, u8)>,
}

/// 解析终端回复字节流中的 DECRPM / kitty / DA1。
///
/// 示例：`ESC[?2026;2$y ESC[?0u ESC[?62;4c` -> 同步输出、kitty、Sixel 都为 true。
pub fn parse_replies(bytes: &[u8]) -> QueryReplies {
    let mut result = QueryReplies::default();
    let mut cpr_cols: Vec<u32> = Vec::new();
    let mut index = 0;
    while index + 2 < bytes.len() {
        if bytes[index] != 0x1b || bytes[index + 1] != b'[' {
            index += 1;
            continue;
        }
        let start = index + 2;
        let Some(len) = bytes[start..]
            .iter()
            .position(|byte| (0x40..=0x7e).contains(byte))
        else {
            break;
        };
        let end = start + len;
        let params = &bytes[start..end];
        let final_byte = bytes[end];
        match final_byte {
            b'y' if params.starts_with(b"?2026;") => {
                // DECRPM：`?2026;Ps$`，Ps 0 = 不识别。
                let state = params[6..]
                    .iter()
                    .take_while(|byte| byte.is_ascii_digit())
                    .fold(0_u32, |acc, byte| acc * 10 + u32::from(byte - b'0'));
                result.synchronized_output = (1..=4).contains(&state);
            }
            b'u' if params.first() == Some(&b'?') => result.kitty_keyboard = true,
            b'R' if !params.starts_with(b"?") => {
                // CPR：`行;列R`。
                let col = params.split(|byte| *byte == b';').nth(1).map(|part| {
                    part.iter()
                        .take_while(|byte| byte.is_ascii_digit())
                        .fold(0_u32, |acc, byte| acc * 10 + u32::from(byte - b'0'))
                });
                if let Some(col) = col {
                    cpr_cols.push(col);
                }
            }
            b'c' if params.first() == Some(&b'?') => {
                result.da1 = true;
                result.sixel = params[1..]
                    .split(|byte| *byte == b';')
                    .any(|part| part == b"4");
            }
            _ => {}
        }
        index = end + 1;
    }
    result.text_sizing = matches!(cpr_cols.as_slice(), [a, b, ..] if *b == a + 2);
    result.background = parse_osc11(bytes);
    result
}

/// 解析 `OSC 11 ; rgb:R/G/B`（BEL 或 ST 结尾；每个分量 1–4 位十六进制，按位数缩放到 0..=255）。
///
/// 示例：`ESC ] 11 ; rgb:1e1e/1e1e/2020 BEL` -> `Some((30, 30, 32))`。
pub fn parse_osc11(bytes: &[u8]) -> Option<(u8, u8, u8)> {
    let start = bytes.windows(5).position(|w| w == b"\x1b]11;")? + 5;
    let rest = &bytes[start..];
    let end = rest
        .iter()
        .position(|&b| b == 0x07 || b == 0x1b)
        .unwrap_or(rest.len());
    let body = std::str::from_utf8(&rest[..end]).ok()?;
    let body = body
        .strip_prefix("rgb:")
        .or_else(|| body.strip_prefix("rgba:"))?;
    let mut parts = body.split('/').map(|part| {
        let digits = part.len();
        if digits == 0 || digits > 4 {
            return None;
        }
        let value = u32::from_str_radix(part, 16).ok()?;
        let max = (1_u32 << (4 * digits)) - 1;
        Some(((value * 255 + max / 2) / max) as u8)
    });
    Some((parts.next()??, parts.next()??, parts.next()??))
}

/// 在 raw mode 下向终端发送查询并在超时内收集回复（仅 Unix）。
///
/// 必须在启动 crossterm 事件读取之前调用，否则回复会被当成按键事件。
#[cfg(unix)]
pub fn query_terminal(timeout: Duration) -> std::io::Result<Vec<u8>> {
    use std::io::{Read, Write};
    use std::os::fd::AsRawFd;
    use std::time::Instant;

    let tty = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")?;
    (&tty).write_all(QUERY)?;
    (&tty).flush()?;
    let deadline = Instant::now() + timeout;
    let mut replies = Vec::new();
    let mut buffer = [0_u8; 256];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        let mut poll_fd = libc::pollfd {
            fd: tty.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let millis = remaining.as_millis().clamp(1, i32::MAX as u128) as i32;
        // SAFETY: poll_fd 指向栈上有效的 pollfd，数量为 1。
        let ready = unsafe { libc::poll(&mut poll_fd, 1, millis) };
        if ready <= 0 {
            break;
        }
        let read = (&tty).read(&mut buffer)?;
        if read == 0 {
            break;
        }
        replies.extend_from_slice(&buffer[..read]);
        if parse_replies(&replies).da1 {
            break;
        }
    }
    Ok(replies)
}

/// 非 Unix 平台不查询。
#[cfg(not(unix))]
pub fn query_terminal(_timeout: Duration) -> std::io::Result<Vec<u8>> {
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "caps_test.rs"]
mod tests;
