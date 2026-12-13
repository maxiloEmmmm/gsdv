use super::*;
use crossterm::event::KeyEventState;

fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent {
        code,
        modifiers,
        kind: KeyEventKind::Press,
        state: KeyEventState::NONE,
    }
}

fn legacy(code: KeyCode, modifiers: KeyModifiers) -> Vec<u8> {
    encode_key(&key(code, modifiers), KeyModes::default()).unwrap_or_default()
}

/// 验证与 gsdv 旧编码表一致的基础按键。
#[test]
fn legacy_basic_keys_match_previous_table() {
    let none = KeyModifiers::NONE;
    assert_eq!(legacy(KeyCode::Char('a'), none), b"a");
    assert_eq!(legacy(KeyCode::Char('中'), none), "中".as_bytes());
    assert_eq!(legacy(KeyCode::Char('c'), KeyModifiers::CONTROL), [0x03]);
    assert_eq!(legacy(KeyCode::Char('x'), KeyModifiers::ALT), b"\x1bx");
    assert_eq!(legacy(KeyCode::Enter, none), b"\r");
    assert_eq!(legacy(KeyCode::Tab, none), b"\t");
    assert_eq!(legacy(KeyCode::BackTab, KeyModifiers::SHIFT), b"\x1b[Z");
    assert_eq!(legacy(KeyCode::Backspace, none), [0x7f]);
    assert_eq!(legacy(KeyCode::Esc, none), [0x1b]);
    assert_eq!(legacy(KeyCode::Up, none), b"\x1b[A");
    assert_eq!(legacy(KeyCode::Home, none), b"\x1b[H");
    assert_eq!(legacy(KeyCode::End, none), b"\x1b[F");
    assert_eq!(legacy(KeyCode::PageUp, none), b"\x1b[5~");
    assert_eq!(legacy(KeyCode::Delete, none), b"\x1b[3~");
}

/// 验证补全的 xterm 编码：修饰方向键、功能键、Ctrl 标点、Ctrl+Backspace、应用光标模式。
#[test]
fn legacy_extended_keys_follow_xterm() {
    let ctrl = KeyModifiers::CONTROL;
    assert_eq!(legacy(KeyCode::Left, ctrl), b"\x1b[1;5D");
    assert_eq!(
        legacy(KeyCode::Right, KeyModifiers::SHIFT | KeyModifiers::ALT),
        b"\x1b[1;4C"
    );
    assert_eq!(legacy(KeyCode::F(1), KeyModifiers::NONE), b"\x1bOP");
    assert_eq!(legacy(KeyCode::F(4), KeyModifiers::SHIFT), b"\x1b[1;2S");
    assert_eq!(legacy(KeyCode::F(5), KeyModifiers::NONE), b"\x1b[15~");
    assert_eq!(legacy(KeyCode::F(12), ctrl), b"\x1b[24;5~");
    assert_eq!(legacy(KeyCode::Delete, KeyModifiers::SHIFT), b"\x1b[3;2~");
    assert_eq!(legacy(KeyCode::Char('['), ctrl), [0x1b]);
    assert_eq!(legacy(KeyCode::Char('\\'), ctrl), [0x1c]);
    assert_eq!(legacy(KeyCode::Char(' '), ctrl), [0x00]);
    assert_eq!(legacy(KeyCode::Char('_'), ctrl), [0x1f]);
    assert_eq!(
        legacy(KeyCode::Char('A'), ctrl | KeyModifiers::SHIFT),
        [0x01]
    );
    assert_eq!(legacy(KeyCode::Backspace, ctrl), [0x08]);
    assert_eq!(legacy(KeyCode::Backspace, KeyModifiers::ALT), b"\x1b\x7f");
    let app = KeyModes {
        app_cursor: true,
        kitty_flags: 0,
    };
    assert_eq!(
        encode_key(&key(KeyCode::Up, KeyModifiers::NONE), app).unwrap(),
        b"\x1bOA"
    );
    assert_eq!(
        encode_key(&key(KeyCode::Up, ctrl), app).unwrap(),
        b"\x1b[1;5A"
    );
    assert!(legacy(KeyCode::Null, KeyModifiers::NONE).is_empty());
}

/// 验证 kitty 消歧义模式：Esc、修饰文本键、修饰 Enter；普通文本和方向键保持不变。
#[test]
fn kitty_disambiguate_encodes_ambiguous_keys() {
    let modes = KeyModes {
        app_cursor: false,
        kitty_flags: kitty::DISAMBIGUATE,
    };
    let encode = |code, modifiers| encode_key(&key(code, modifiers), modes).unwrap();
    assert_eq!(encode(KeyCode::Esc, KeyModifiers::NONE), b"\x1b[27u");
    assert_eq!(
        encode(KeyCode::Char('c'), KeyModifiers::CONTROL),
        b"\x1b[99;5u"
    );
    assert_eq!(encode(KeyCode::Char('a'), KeyModifiers::NONE), b"a");
    assert_eq!(encode(KeyCode::Char('A'), KeyModifiers::SHIFT), b"A");
    assert_eq!(encode(KeyCode::Enter, KeyModifiers::SHIFT), b"\x1b[13;2u");
    assert_eq!(encode(KeyCode::Enter, KeyModifiers::NONE), b"\r");
    assert_eq!(encode(KeyCode::Up, KeyModifiers::CONTROL), b"\x1b[1;5A");
    assert_eq!(encode(KeyCode::F(3), KeyModifiers::NONE), b"\x1b[13~");
}

/// 验证 kitty 全部按键转义与事件类型。
#[test]
fn kitty_all_keys_and_event_types() {
    let modes = KeyModes {
        app_cursor: false,
        kitty_flags: kitty::DISAMBIGUATE | kitty::ALL_KEYS_AS_ESCAPES | kitty::EVENT_TYPES,
    };
    assert_eq!(
        encode_key(&key(KeyCode::Char('a'), KeyModifiers::NONE), modes).unwrap(),
        b"\x1b[97u"
    );
    assert_eq!(
        encode_key(&key(KeyCode::Enter, KeyModifiers::NONE), modes).unwrap(),
        b"\x1b[13u"
    );
    let mut release = key(KeyCode::Char('a'), KeyModifiers::NONE);
    release.kind = KeyEventKind::Release;
    assert_eq!(encode_key(&release, modes).unwrap(), b"\x1b[97;1:3u");
    let mut repeat = key(KeyCode::Up, KeyModifiers::NONE);
    repeat.kind = KeyEventKind::Repeat;
    assert_eq!(encode_key(&repeat, modes).unwrap(), b"\x1b[1;1:2A");
    // 未请求事件类型时不发送松开事件。
    assert!(encode_key(&release, KeyModes::default()).is_none());
}

/// 验证 bracketed paste 包裹并剔除伪造的结束标记。
#[test]
fn paste_is_bracketed_and_sanitized() {
    assert_eq!(encode_paste("a\nb", false), b"a\rb");
    assert_eq!(encode_paste("x\x1b[201~y", true), b"\x1b[200~xy\x1b[201~");
}

/// 验证鼠标上报的 SGR、传统和 UTF-8 格式，以及模式未开启时不上报。
#[test]
fn mouse_reports_follow_requested_modes() {
    let sgr = MouseModes {
        click: true,
        drag: true,
        sgr: true,
        ..MouseModes::default()
    };
    assert_eq!(
        encode_mouse(
            MouseEventKind::Down(MouseButton::Left),
            KeyModifiers::NONE,
            4,
            0,
            sgr
        )
        .unwrap(),
        b"\x1b[<0;5;1M"
    );
    assert_eq!(
        encode_mouse(
            MouseEventKind::Up(MouseButton::Right),
            KeyModifiers::CONTROL,
            0,
            9,
            sgr
        )
        .unwrap(),
        b"\x1b[<18;1;10m"
    );
    assert_eq!(
        encode_mouse(
            MouseEventKind::Drag(MouseButton::Left),
            KeyModifiers::NONE,
            1,
            1,
            sgr
        )
        .unwrap(),
        b"\x1b[<32;2;2M"
    );
    let x10 = MouseModes {
        click: true,
        ..MouseModes::default()
    };
    assert_eq!(
        encode_mouse(MouseEventKind::ScrollUp, KeyModifiers::NONE, 0, 0, x10).unwrap(),
        [0x1b, b'[', b'M', 96, 33, 33]
    );
    assert!(encode_mouse(MouseEventKind::Moved, KeyModifiers::NONE, 0, 0, x10).is_none());
    assert!(
        encode_mouse(
            MouseEventKind::Down(MouseButton::Left),
            KeyModifiers::NONE,
            0,
            0,
            MouseModes::default()
        )
        .is_none()
    );
}

/// 验证与 xterm ctlseqs / Alacritty 一致的细节：传统格式松开报 3 并保留修饰位、SGR 无键移动用 `M`、
/// 只开 1000 时不报拖动、传统格式坐标放不下（>223，UTF-8 >2015）时不报而不是夹到边上。
#[test]
fn mouse_reports_match_xterm_details() {
    let normal = MouseModes {
        click: true,
        ..MouseModes::default()
    };
    // Shift+左键松开：32 + 3 + 4 = 39（`'`）。
    assert_eq!(
        encode_mouse(
            MouseEventKind::Up(MouseButton::Left),
            KeyModifiers::SHIFT,
            0,
            0,
            normal
        )
        .unwrap(),
        b"\x1b[M'!!"
    );
    assert!(
        encode_mouse(
            MouseEventKind::Drag(MouseButton::Left),
            KeyModifiers::NONE,
            0,
            0,
            normal
        )
        .is_none()
    );
    // 第 223 列（0 基 222）是最后一个能放进一个字节的位置：32 + 223 = 255。
    assert_eq!(
        encode_mouse(
            MouseEventKind::Down(MouseButton::Left),
            KeyModifiers::NONE,
            222,
            0,
            normal
        )
        .unwrap(),
        [0x1b, b'[', b'M', 32, 255, 33]
    );
    assert!(
        encode_mouse(
            MouseEventKind::Down(MouseButton::Left),
            KeyModifiers::NONE,
            223,
            0,
            normal
        )
        .is_none()
    );
    let utf8 = MouseModes {
        utf8: true,
        ..normal
    };
    // UTF-8 1005：127 以内一个字节，之后两字节，2015 列之后不报。
    assert_eq!(
        encode_mouse(
            MouseEventKind::Down(MouseButton::Left),
            KeyModifiers::NONE,
            300,
            0,
            utf8
        )
        .unwrap(),
        [0x1b, b'[', b'M', 32, 0xC5, 0x8D, 33]
    );
    assert!(
        encode_mouse(
            MouseEventKind::Down(MouseButton::Left),
            KeyModifiers::NONE,
            2015,
            0,
            utf8
        )
        .is_none()
    );
    let any = MouseModes {
        click: true,
        motion: true,
        sgr: true,
        ..MouseModes::default()
    };
    assert_eq!(
        encode_mouse(MouseEventKind::Moved, KeyModifiers::NONE, 2, 3, any).unwrap(),
        b"\x1b[<35;3;4M"
    );
    // SGR 坐标没有上限。
    assert_eq!(
        encode_mouse(
            MouseEventKind::Up(MouseButton::Middle),
            KeyModifiers::ALT,
            499,
            0,
            any
        )
        .unwrap(),
        b"\x1b[<9;500;1m"
    );
}

/// 验证 OSC 52 的 base64 与已知结果一致。
#[test]
fn osc52_uses_standard_base64() {
    assert_eq!(osc52_copy("hello"), "\x1b]52;c;aGVsbG8=\x07");
    assert_eq!(osc52_copy("中"), "\x1b]52;c;5Lit\x07");
    assert_eq!(osc52_copy(""), "\x1b]52;c;\x07");
}
