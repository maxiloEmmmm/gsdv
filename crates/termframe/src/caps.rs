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
        }
    }
}

/// 查询序列：同步输出模式、kitty 键盘、最后 DA1 作为哨兵。
pub const QUERY: &[u8] = b"\x1b[?2026$p\x1b[?u\x1b[c";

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
}

/// 解析终端回复字节流中的 DECRPM / kitty / DA1。
///
/// 示例：`ESC[?2026;2$y ESC[?0u ESC[?62;4c` -> 同步输出、kitty、Sixel 都为 true。
pub fn parse_replies(bytes: &[u8]) -> QueryReplies {
    let mut result = QueryReplies::default();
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
    result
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
