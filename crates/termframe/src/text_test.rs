use super::*;

/// 验证 ANSI 宽度扫描覆盖 CSI、非 CSI 转义、宽字符、组合字符和 ECH。
#[test]
fn ansi_display_width_counts_visible_columns() {
    assert_eq!(ansi_display_width(""), 0);
    assert_eq!(ansi_display_width("abc"), 3);
    assert_eq!(ansi_display_width("\x1b[0;38;2;1;2;3ma\x1b[4mb\x1b[0m"), 2);
    assert_eq!(ansi_display_width("中文é"), 5);
    assert_eq!(ansi_display_width("e\u{301}"), 1);
    assert_eq!(ansi_display_width("\x1b7x\x1b8"), 1);
    assert_eq!(ansi_display_width("ab\x1b[X"), 3);
    assert_eq!(ansi_display_width("ab\x1b[12X\x1b[0m"), 14);
    assert_eq!(ansi_display_width("a\tb"), 2);
}

/// 验证 hover 下划线结束后保留原文自身的下划线样式。
#[test]
fn hover_underline_preserves_source_underline() {
    let source = "a\x1b[38;2;4;4;4mb\x1b[4mcdef\x1b[0m";
    assert_eq!(
        underline_ansi_columns(source, 1, 4),
        "a\x1b[38;2;4;4;4m\x1b[4mb\x1b[4mcdef\x1b[0m"
    );
    assert_eq!(
        underline_ansi_columns("abcdef", 1, 3),
        "a\x1b[4mbc\x1b[24mdef"
    );
}

/// 验证 RGB 参数中的 0/4 不会被误判为 reset 或下划线。
#[test]
fn sgr_underline_ignores_extended_color_components() {
    assert!(!sgr_underline_after("38;2;4;4;4", false));
    assert!(sgr_underline_after("48;2;0;0;0", true));
    assert!(sgr_underline_after("0;38;2;1;2;3;4", false));
    assert!(!sgr_underline_after("24", true));
}

/// 验证裁剪不切开宽字符、补齐到固定宽度、纯文本列对齐。
#[test]
fn clip_pad_and_plain_columns_respect_wide_chars() {
    assert_eq!(clip_text("中文ab", 3), "中");
    assert_eq!(clip_text_to("abc", 10), "abc");
    assert_eq!(pad_to_width("中", 4), "中  ");
    assert_eq!(display_width("中a"), 3);
    assert_eq!(ansi_plain_columns("\x1b[31m中\x1b[0ma  "), "中 a");
}
