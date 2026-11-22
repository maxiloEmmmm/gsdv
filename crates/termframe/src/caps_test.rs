use super::*;

/// 验证解析 DECRPM、kitty 键盘和 DA1（含 Sixel）回复。
#[test]
fn parse_replies_reads_sync_kitty_and_da1() {
    let replies = parse_replies(b"\x1b[?2026;2$y\x1b[?0u\x1b[?62;4;22c");
    assert_eq!(
        replies,
        QueryReplies {
            da1: true,
            synchronized_output: true,
            kitty_keyboard: true,
            sixel: true,
            text_sizing: false,
            background: None,
        }
    );
}

/// 文字尺寸协议：`OSC 66 ; w=2` 让光标前进两格才算支持；不认识的终端光标不动。
#[test]
fn parse_replies_detects_kitty_text_sizing_from_cursor_reports() {
    let yes = parse_replies(b"\x1b[?0u\x1b[5;1R\x1b[5;3R\x1b[?62;22c");
    assert!(yes.text_sizing && yes.da1 && yes.kitty_keyboard);
    let no = parse_replies(b"\x1b[5;1R\x1b[5;1R\x1b[?62c");
    assert!(!no.text_sizing && no.da1);
    let mut caps = Capabilities::default();
    caps.apply_replies(b"\x1b[1;1R\x1b[1;3R\x1b[?62c");
    assert!(caps.text_sizing);
}

/// DEC 双宽双高行按环境变量推断，tmux 里关闭。
#[test]
fn double_size_lines_follow_terminal_environment() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |k: &str| {
            pairs
                .iter()
                .find(|(key, _)| *key == k)
                .map(|(_, v)| v.to_string())
        }
    };
    assert!(double_size_lines_from_env(env(&[("VTE_VERSION", "7600")])));
    assert!(double_size_lines_from_env(env(&[(
        "TERM_PROGRAM",
        "Apple_Terminal"
    )])));
    assert!(!double_size_lines_from_env(env(&[(
        "TERM_PROGRAM",
        "kitty"
    )])));
    assert!(!double_size_lines_from_env(env(&[
        ("XTERM_VERSION", "390"),
        ("TMUX", "/tmp/tmux")
    ])));
}

/// 验证不识别 2026（状态 0）和只有 DA1 的终端。
#[test]
fn parse_replies_handles_unsupported_terminal() {
    let replies = parse_replies(b"\x1b[?2026;0$y\x1b[?1;2c");
    assert!(replies.da1 && !replies.synchronized_output && !replies.kitty_keyboard);
    assert!(!replies.sixel);
    let mut caps = Capabilities::default();
    caps.apply_replies(b"");
    assert!(!caps.queried && !caps.synchronized_output);
}

/// 背景色：OSC 11 回复（BEL / ST 结尾、1–4 位分量），不回复时为 None。
#[test]
fn parse_replies_reads_terminal_background_from_osc11() {
    let r = parse_replies(b"\x1b]11;rgb:1e1e/1e1e/2020\x07\x1b[?62c");
    assert_eq!(r.background, Some((30, 30, 32)));
    assert!(r.da1);
    assert_eq!(
        parse_osc11(b"\x1b]11;rgb:ff/80/0\x1b\\"),
        Some((255, 128, 0))
    );
    assert_eq!(parse_osc11(b"\x1b[?62c"), None);
    let mut caps = Capabilities::default();
    caps.apply_replies(b"\x1b]11;rgb:ffff/ffff/ffff\x1b\\\x1b[?62c");
    assert_eq!(caps.background, Some((255, 255, 255)));
    assert!(QUERY.windows(7).any(|w| w == b"\x1b]11;?\x07"));
}
