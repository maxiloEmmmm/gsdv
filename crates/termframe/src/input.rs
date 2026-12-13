//! 输入转发：按键、鼠标、粘贴编码成子终端 PTY 字节；OSC 52 剪贴板。
//!
//! 按子程序请求的模式编码：应用光标模式（DECCKM）、kitty 键盘协议标志、鼠标上报模式、bracketed paste。

use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};

/// 子程序请求的键盘模式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyModes {
    /// DECCKM：方向键、Home/End 用 SS3 形式。
    pub app_cursor: bool,
    /// kitty 键盘协议标志位（见 [`kitty`] 常量）。
    pub kitty_flags: u8,
}

/// kitty 键盘协议标志位。
pub mod kitty {
    /// 消歧义转义码。
    pub const DISAMBIGUATE: u8 = 1;
    /// 报告事件类型（按下/重复/松开）。
    pub const EVENT_TYPES: u8 = 2;
    /// 报告备用按键。
    pub const ALTERNATE_KEYS: u8 = 4;
    /// 所有按键都报告为转义码。
    pub const ALL_KEYS_AS_ESCAPES: u8 = 8;
    /// 报告关联文本。
    pub const ASSOCIATED_TEXT: u8 = 16;
}

#[cfg(feature = "term")]
impl KeyModes {
    /// 从 alacritty 终端模式读取。
    pub fn from_term_mode(mode: alacritty_terminal::term::TermMode) -> Self {
        use alacritty_terminal::term::TermMode;
        let mut flags = 0;
        for (bit, flag) in [
            (TermMode::DISAMBIGUATE_ESC_CODES, kitty::DISAMBIGUATE),
            (TermMode::REPORT_EVENT_TYPES, kitty::EVENT_TYPES),
            (TermMode::REPORT_ALTERNATE_KEYS, kitty::ALTERNATE_KEYS),
            (TermMode::REPORT_ALL_KEYS_AS_ESC, kitty::ALL_KEYS_AS_ESCAPES),
            (TermMode::REPORT_ASSOCIATED_TEXT, kitty::ASSOCIATED_TEXT),
        ] {
            if mode.contains(bit) {
                flags |= flag;
            }
        }
        Self {
            app_cursor: mode.contains(TermMode::APP_CURSOR),
            kitty_flags: flags,
        }
    }
}

/// xterm 修饰参数：1 + (Shift 1 | Alt 2 | Ctrl 4 | Super 8 | Hyper 16 | Meta 32)。
fn modifier_param(modifiers: KeyModifiers) -> u8 {
    let mut value = 0;
    for (modifier, bit) in [
        (KeyModifiers::SHIFT, 1),
        (KeyModifiers::ALT, 2),
        (KeyModifiers::CONTROL, 4),
        (KeyModifiers::SUPER, 8),
        (KeyModifiers::HYPER, 16),
        (KeyModifiers::META, 32),
    ] {
        if modifiers.contains(modifier) {
            value |= bit;
        }
    }
    value + 1
}

/// 把按键编码成发给子终端的字节；无法表示的按键返回 `None`。松开事件只在子程序请求事件类型时发送。
///
/// 示例：`Ctrl+Left` -> `CSI 1;5D`；DECCKM 下 `Up` -> `SS3 A`；kitty 消歧义下 `Esc` -> `CSI 27u`。
pub fn encode_key(key: &KeyEvent, modes: KeyModes) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(8);
    if encode_key_into(key, modes, &mut out) {
        Some(out)
    } else {
        None
    }
}

/// [`encode_key`] 的缓冲区版本，返回是否产生了字节。
pub fn encode_key_into(key: &KeyEvent, modes: KeyModes, out: &mut Vec<u8>) -> bool {
    let kitty_flags = modes.kitty_flags;
    if key.kind == KeyEventKind::Release && kitty_flags & kitty::EVENT_TYPES == 0 {
        return false;
    }
    if kitty_flags & (kitty::DISAMBIGUATE | kitty::ALL_KEYS_AS_ESCAPES) != 0
        && let Some(done) = encode_kitty(key, modes, out)
    {
        return done;
    }
    if key.kind == KeyEventKind::Release {
        return false;
    }
    encode_legacy(key, modes, out)
}

/// 方向键等使用的末字节。
fn cursor_final(code: KeyCode) -> Option<u8> {
    Some(match code {
        KeyCode::Up => b'A',
        KeyCode::Down => b'B',
        KeyCode::Right => b'C',
        KeyCode::Left => b'D',
        KeyCode::Home => b'H',
        KeyCode::End => b'F',
        _ => return None,
    })
}

/// `CSI n ~` 形式按键的编号。
fn tilde_number(code: KeyCode) -> Option<u8> {
    Some(match code {
        KeyCode::Insert => 2,
        KeyCode::Delete => 3,
        KeyCode::PageUp => 5,
        KeyCode::PageDown => 6,
        KeyCode::F(5) => 15,
        KeyCode::F(6) => 17,
        KeyCode::F(7) => 18,
        KeyCode::F(8) => 19,
        KeyCode::F(9) => 20,
        KeyCode::F(10) => 21,
        KeyCode::F(11) => 23,
        KeyCode::F(12) => 24,
        _ => return None,
    })
}

fn push_number(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(value.to_string().as_bytes());
}

/// xterm 传统编码。
fn encode_legacy(key: &KeyEvent, modes: KeyModes, out: &mut Vec<u8>) -> bool {
    let modifiers = key.modifiers;
    let alt = modifiers.contains(KeyModifiers::ALT);
    let ctrl = modifiers.contains(KeyModifiers::CONTROL);
    let param = modifier_param(modifiers);
    if let Some(final_byte) = cursor_final(key.code) {
        if param > 1 {
            out.extend_from_slice(b"\x1b[1;");
            push_number(out, u32::from(param));
            out.push(final_byte);
        } else if modes.app_cursor {
            out.extend_from_slice(&[0x1b, b'O', final_byte]);
        } else {
            out.extend_from_slice(&[0x1b, b'[', final_byte]);
        }
        return true;
    }
    if let Some(number) = tilde_number(key.code) {
        out.extend_from_slice(b"\x1b[");
        push_number(out, u32::from(number));
        if param > 1 {
            out.push(b';');
            push_number(out, u32::from(param));
        }
        out.push(b'~');
        return true;
    }
    if let KeyCode::F(number @ 1..=4) = key.code {
        let final_byte = b"PQRS"[usize::from(number - 1)];
        if param > 1 {
            out.extend_from_slice(b"\x1b[1;");
            push_number(out, u32::from(param));
            out.push(final_byte);
        } else {
            out.extend_from_slice(&[0x1b, b'O', final_byte]);
        }
        return true;
    }
    if alt {
        out.push(0x1b);
    }
    match key.code {
        KeyCode::Char(ch) if ctrl => match ctrl_byte(ch) {
            Some(byte) => out.push(byte),
            None => return false,
        },
        KeyCode::Char(ch) => {
            let mut buffer = [0_u8; 4];
            out.extend_from_slice(ch.encode_utf8(&mut buffer).as_bytes());
        }
        KeyCode::Enter => out.push(b'\r'),
        KeyCode::Tab if modifiers.contains(KeyModifiers::SHIFT) => out.extend_from_slice(b"\x1b[Z"),
        KeyCode::Tab => out.push(b'\t'),
        KeyCode::BackTab => out.extend_from_slice(b"\x1b[Z"),
        KeyCode::Backspace if ctrl => out.push(0x08),
        KeyCode::Backspace => out.push(0x7f),
        KeyCode::Esc => out.push(0x1b),
        _ => {
            out.clear();
            return false;
        }
    }
    true
}

/// Ctrl + 字符对应的控制字节（xterm 约定）。
fn ctrl_byte(ch: char) -> Option<u8> {
    let lower = ch.to_ascii_lowercase();
    Some(match lower {
        'a'..='z' => lower as u8 - b'a' + 1,
        '@' | ' ' | '2' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '-' | '7' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    })
}

/// kitty 键盘协议编码；`None` 表示该键沿用传统编码。
fn encode_kitty(key: &KeyEvent, modes: KeyModes, out: &mut Vec<u8>) -> Option<bool> {
    let flags = modes.kitty_flags;
    let all_keys = flags & kitty::ALL_KEYS_AS_ESCAPES != 0;
    // 协议里 Shift 不算"有修饰"的文本键（直接产生大写文本）。
    let text_modifiers = key.modifiers - KeyModifiers::SHIFT;
    let param = modifier_param(key.modifiers);
    let event_type = match key.kind {
        KeyEventKind::Press => 1,
        KeyEventKind::Repeat => 2,
        KeyEventKind::Release => 3,
    };
    let code: u32 = match key.code {
        KeyCode::Esc => 27,
        KeyCode::Enter if all_keys || param > 1 => 13,
        KeyCode::Tab if all_keys || param > 1 => 9,
        KeyCode::Backspace if all_keys || param > 1 => 127,
        KeyCode::Char(ch) if all_keys || !text_modifiers.is_empty() => {
            // 键码是不带 Shift 的基础字符。
            u32::from(ch.to_ascii_lowercase())
        }
        // F3 在 kitty 模式下用 CSI 13 ~，避免与光标位置报告冲突。
        KeyCode::F(3) => {
            out.extend_from_slice(b"\x1b[13");
            push_kitty_modifiers(out, param, event_type, flags);
            out.push(b'~');
            return Some(true);
        }
        _ => {
            // 功能键沿用传统形式；需要事件类型时附加。
            if flags & kitty::EVENT_TYPES != 0 && event_type != 1 {
                if let Some(final_byte) = cursor_final(key.code) {
                    out.extend_from_slice(b"\x1b[1");
                    push_kitty_modifiers(out, param, event_type, flags);
                    out.push(final_byte);
                    return Some(true);
                }
                if let Some(number) = tilde_number(key.code) {
                    out.extend_from_slice(b"\x1b[");
                    push_number(out, u32::from(number));
                    push_kitty_modifiers(out, param, event_type, flags);
                    out.push(b'~');
                    return Some(true);
                }
            }
            return None;
        }
    };
    if key.kind == KeyEventKind::Release && flags & kitty::EVENT_TYPES == 0 {
        return Some(false);
    }
    out.extend_from_slice(b"\x1b[");
    push_number(out, code);
    push_kitty_modifiers(out, param, event_type, flags);
    out.push(b'u');
    Some(true)
}

/// 写 `;mods[:event]`，无修饰且无需事件类型时省略。
fn push_kitty_modifiers(out: &mut Vec<u8>, param: u8, event_type: u8, flags: u8) {
    let with_event = flags & kitty::EVENT_TYPES != 0 && event_type != 1;
    if param > 1 || with_event {
        out.push(b';');
        push_number(out, u32::from(param));
        if with_event {
            out.push(b':');
            push_number(out, u32::from(event_type));
        }
    }
}

/// 粘贴文本：子程序开启 bracketed paste 时包裹，并去掉文本中伪造的结束标记。
pub fn encode_paste(text: &str, bracketed: bool) -> Vec<u8> {
    if !bracketed {
        return text.replace("\r\n", "\r").replace('\n', "\r").into_bytes();
    }
    let mut out = Vec::with_capacity(text.len() + 12);
    out.extend_from_slice(b"\x1b[200~");
    out.extend_from_slice(text.replace("\x1b[201~", "").as_bytes());
    out.extend_from_slice(b"\x1b[201~");
    out
}

/// 子程序请求的鼠标上报模式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MouseModes {
    /// 上报点击。
    pub click: bool,
    /// 按住拖动时上报移动。
    pub drag: bool,
    /// 任意移动都上报。
    pub motion: bool,
    /// SGR 1006 格式。
    pub sgr: bool,
    /// UTF-8 1005 格式。
    pub utf8: bool,
}

impl MouseModes {
    /// 是否有任何鼠标上报。
    pub fn enabled(&self) -> bool {
        self.click || self.drag || self.motion
    }
}

#[cfg(feature = "term")]
impl MouseModes {
    /// 从 alacritty 终端模式读取。
    pub fn from_term_mode(mode: alacritty_terminal::term::TermMode) -> Self {
        use alacritty_terminal::term::TermMode;
        Self {
            click: mode.contains(TermMode::MOUSE_REPORT_CLICK),
            drag: mode.contains(TermMode::MOUSE_DRAG),
            motion: mode.contains(TermMode::MOUSE_MOTION),
            sgr: mode.contains(TermMode::SGR_MOUSE),
            utf8: mode.contains(TermMode::UTF8_MOUSE),
        }
    }
}

/// 把鼠标事件编码成上报序列；`column`/`row` 为子终端内 0 基坐标。不需要上报（模式未开、拖动 / 移动
/// 未请求、传统格式坐标超出 223 / UTF-8 格式超出 2015）时返回 `None`。
///
/// 适用场景：所有发往子终端 PTY 的鼠标字节（唯一编码器）。示例：SGR 左键在 (0,0) 按下 -> `ESC[<0;1;1M`、
/// 松开 -> `ESC[<0;1;1m`；传统格式 Shift+松开 -> `ESC[M` + (32+3+4) + `!!`；SGR 无键移动（1003）->
/// `ESC[<35;1;1M`；传统格式第 300 列 -> `None`。
pub fn encode_mouse(
    kind: MouseEventKind,
    modifiers: KeyModifiers,
    column: u16,
    row: u16,
    modes: MouseModes,
) -> Option<Vec<u8>> {
    if !modes.enabled() {
        return None;
    }
    let button_code = |button: MouseButton| match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    let (button, release) = match kind {
        MouseEventKind::Down(button) => (button_code(button), false),
        MouseEventKind::Up(button) => (button_code(button), true),
        MouseEventKind::Drag(button) if modes.drag || modes.motion => {
            (button_code(button) + 32, false)
        }
        MouseEventKind::Moved if modes.motion => (35, false),
        MouseEventKind::ScrollUp => (64, false),
        MouseEventKind::ScrollDown => (65, false),
        MouseEventKind::ScrollLeft => (66, false),
        MouseEventKind::ScrollRight => (67, false),
        _ => return None,
    };
    let mut mods = 0;
    if modifiers.contains(KeyModifiers::SHIFT) {
        mods += 4;
    }
    if modifiers.contains(KeyModifiers::ALT) {
        mods += 8;
    }
    if modifiers.contains(KeyModifiers::CONTROL) {
        mods += 16;
    }
    let (x, y) = (u32::from(column) + 1, u32::from(row) + 1);
    let mut out = Vec::with_capacity(16);
    if modes.sgr {
        // SGR：松开用末字节 `m` 并带松开的那个键号（xterm ctlseqs、Alacritty 相同）。
        out.extend_from_slice(b"\x1b[<");
        push_number(&mut out, button + mods);
        out.push(b';');
        push_number(&mut out, x);
        out.push(b';');
        push_number(&mut out, y);
        out.push(if release { b'm' } else { b'M' });
        return Some(out);
    }
    // 传统格式：坐标加 32 后须放进一个字节（UTF-8 1005 模式最多两字节 UTF-8，即 2047）。
    // 放不下就不报，与 Alacritty 相同；夹到边上会把点击报到错误的格子。
    let limit = if modes.utf8 { 2047 - 32 } else { 255 - 32 };
    if x > limit || y > limit {
        return None;
    }
    // 传统格式无法区分松开的是哪个键：松开报 3，修饰位照加（xterm ctlseqs、Alacritty 相同）。
    let code = if release { 3 } else { button } + mods;
    out.extend_from_slice(b"\x1b[M");
    out.push((32 + code) as u8);
    for value in [x, y] {
        let value = value + 32;
        if modes.utf8 {
            let ch = char::from_u32(value)?;
            let mut buffer = [0_u8; 4];
            out.extend_from_slice(ch.encode_utf8(&mut buffer).as_bytes());
        } else {
            out.push(value as u8);
        }
    }
    Some(out)
}

/// 生成把文本写入系统剪贴板的 OSC 52 序列。
pub fn osc52_copy(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 4 / 3 + 12);
    out.push_str("\x1b]52;c;");
    base64_into(text.as_bytes(), &mut out);
    out.push('\x07');
    out
}

/// 标准 base64 编码（带填充）。
fn base64_into(bytes: &[u8], out: &mut String) {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for index in 0..4 {
            if index <= chunk.len() {
                out.push(char::from(TABLE[((n >> (18 - 6 * index)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
}

#[cfg(test)]
#[path = "input_test.rs"]
mod tests;
