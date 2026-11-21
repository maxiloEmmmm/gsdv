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
        }
    );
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
