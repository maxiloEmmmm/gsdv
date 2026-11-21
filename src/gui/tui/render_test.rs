use super::*;

/// 构造一行：底图加若干 `(x, ANSI 文本)` overlay。
fn line(base: &str, overlays: &[(u16, &str)]) -> RenderLine {
    RenderLine {
        base: base.to_string(),
        overlays: overlays
            .iter()
            .map(|(x, text)| (*x, text.to_string()))
            .collect(),
    }
}

/// 编码一帧差量并按 UTF-8 返回，便于断言具体输出。
fn diff_text(previous: &[RenderLine], next: &[RenderLine]) -> String {
    String::from_utf8(encode_frame_diff(previous, next, (40, 4), None).unwrap()).unwrap()
}

/// 验证并排 pane 只有一侧变化时，不会重发另一侧内容。
#[test]
fn frame_diff_skips_unchanged_side_by_side_pane() {
    let base = " ".repeat(40);
    let previous = vec![line(
        &base,
        &[(0, "\x1b[31mleft-old\x1b[0m"), (20, "right-pane")],
    )];
    let next = vec![line(
        &base,
        &[(0, "\x1b[32mleft-new\x1b[0m"), (20, "right-pane")],
    )];
    let output = diff_text(&previous, &next);
    assert!(output.contains("left-new"));
    assert!(!output.contains("right-pane"), "{output:?}");
    assert!(
        !output.contains("\x1b[2K"),
        "same-width overlay must not clear line"
    );
}

/// 验证底层 pane 变化时，与其列重叠的上层 Modal 会被重新绘制。
#[test]
fn frame_diff_repaints_modal_overlapping_changed_pane() {
    let base = " ".repeat(40);
    let previous = vec![line(
        &base,
        &[(0, "pane-old-content"), (20, "right-pane"), (4, "[modal]")],
    )];
    let next = vec![line(
        &base,
        &[(0, "pane-new-content"), (20, "right-pane"), (4, "[modal]")],
    )];
    let output = diff_text(&previous, &next);
    let pane = output.find("pane-new-content").unwrap();
    let modal = output
        .find("[modal]")
        .expect("modal must be repainted on top");
    assert!(pane < modal);
    assert!(!output.contains("right-pane"), "{output:?}");
}

/// 验证上层 Modal 本身变化时只重画 Modal，不重画下方 pane。
#[test]
fn frame_diff_repaints_only_changed_top_layer() {
    let base = " ".repeat(40);
    let previous = vec![line(&base, &[(0, "pane-content-xx"), (4, "[a]")])];
    let next = vec![line(&base, &[(0, "pane-content-xx"), (4, "[b]")])];
    let output = diff_text(&previous, &next);
    assert!(output.contains("[b]"));
    assert!(!output.contains("pane-content-xx"), "{output:?}");
}

/// 验证 ECH 擦除的行尾区域计入宽度，覆盖在其上的 Modal 会被重画。
#[test]
fn frame_diff_repaints_modal_over_erased_tail() {
    let base = " ".repeat(40);
    // pane 文本只有 4 列，后 26 列由 ECH 擦除；Modal 位于第 20 列。
    let previous = vec![line(&base, &[(0, "old!\x1b[26X\x1b[0m"), (20, "[modal]")])];
    let next = vec![line(&base, &[(0, "new!\x1b[26X\x1b[0m"), (20, "[modal]")])];
    assert_eq!(ansi_display_width("new!\x1b[26X\x1b[0m"), 30);
    let output = diff_text(&previous, &next);
    let pane = output.find("new!").unwrap();
    let modal = output
        .find("[modal]")
        .expect("modal must be repainted over ECH");
    assert!(pane < modal);
}

/// 构造全宽 terminal 视图：每行一个 overlay，最后一行是固定状态栏。
fn full_width_frame(first: usize, rows: usize) -> Vec<RenderLine> {
    let mut frame = (first..first + rows)
        .map(|index| line("", &[(0, &format!("\x1b[32mlog line {index:03}\x1b[0m"))]))
        .collect::<Vec<_>>();
    frame.push(line("[status bar]", &[]));
    frame
}

/// 验证全宽输出上滚时使用终端滚动区域，只补画新行且不动状态栏。
#[test]
fn frame_diff_scrolls_full_width_region_instead_of_redrawing() {
    let previous = full_width_frame(0, 10);
    let next = full_width_frame(2, 10);
    assert_eq!(
        detect_vertical_scroll(&previous, &next),
        Some(VerticalScroll {
            top: 0,
            bottom: 10,
            shift: 2
        })
    );
    let output = diff_text(&previous, &next);
    assert!(output.contains("\x1b[1;10r\x1b[2S\x1b[r"), "{output:?}");
    assert!(output.contains("log line 010") && output.contains("log line 011"));
    assert!(
        !output.contains("log line 009"),
        "reused rows must not be resent"
    );
    assert!(!output.contains("status bar"));
}

/// 验证查看历史时内容下移，使用 SD 并只补画顶部新行。
#[test]
fn frame_diff_scrolls_region_down_for_history() {
    let previous = full_width_frame(10, 10);
    let next = full_width_frame(7, 10);
    let output = diff_text(&previous, &next);
    assert!(output.contains("\x1b[1;10r\x1b[3T\x1b[r"), "{output:?}");
    for reused in 10..17 {
        assert!(!output.contains(&format!("log line {reused:03}")));
    }
    assert!(output.contains("log line 007") && output.contains("log line 009"));
}

/// 验证并排 pane 只有一侧滚动时不使用整行滚动区域。
#[test]
fn frame_diff_does_not_scroll_when_only_one_side_by_side_pane_moves() {
    let frame = |shift: usize| {
        (0..8)
            .map(|index| {
                line(
                    "",
                    &[
                        (0, &format!("left {:03}", index + shift)),
                        (20, &format!("right {index:03}")),
                    ],
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(detect_vertical_scroll(&frame(0), &frame(1)), None);
}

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

/// 验证滚动检测在多个相同空行干扰下仍选择真实的输出平移。
#[test]
fn vertical_scroll_prefers_dominant_shift_with_repeated_blank_lines() {
    let frame = |first: usize| {
        let mut frame = (first..first + 12)
            .map(|index| {
                if index % 3 == 0 {
                    line("", &[(0, "")])
                } else {
                    line("", &[(0, &format!("row {index:03}"))])
                }
            })
            .collect::<Vec<_>>();
        frame.push(line("[status]", &[]));
        frame
    };
    let scroll = detect_vertical_scroll(&frame(0), &frame(1)).expect("scroll detected");
    assert_eq!(scroll.shift, 1);
    assert_eq!((scroll.top, scroll.bottom), (0, 12));
}

/// 验证主循环轮询：未到帧时准时醒来拉取 PTY，帧已到期且无待绘制内容时不忙等。
#[test]
fn frame_poll_timeout_wakes_for_next_frame_without_busy_loop() {
    let ms = Duration::from_millis;
    assert_eq!(frame_poll_timeout(false, ms(5)), ms(5));
    assert_eq!(frame_poll_timeout(false, Duration::ZERO), TUI_POLL_INTERVAL);
    assert_eq!(frame_poll_timeout(false, ms(200)), TUI_POLL_INTERVAL);
    assert_eq!(frame_poll_timeout(true, Duration::ZERO), Duration::ZERO);
    assert_eq!(frame_poll_timeout(true, ms(7)), ms(7));
}

/// 验证 hover 下划线结束后保留原文自身的下划线样式。
#[test]
fn hover_underline_preserves_source_underline() {
    // 原文：`ab` 无下划线，`cdef` 自带下划线；hover 覆盖 b..d。
    let source = "a\x1b[38;2;4;4;4mb\x1b[4mcdef\x1b[0m";
    let output = underline_ansi_columns(source, 1, 4);
    assert_eq!(output, "a\x1b[38;2;4;4;4m\x1b[4mb\x1b[4mcdef\x1b[0m");
    // 原文没有下划线时，hover 结束必须关闭注入的下划线。
    let plain = underline_ansi_columns("abcdef", 1, 3);
    assert_eq!(plain, "a\x1b[4mbc\x1b[24mdef");
}

/// 验证 RGB 参数中的 0/4 不会被误判为 reset 或下划线。
#[test]
fn sgr_underline_ignores_extended_color_components() {
    assert!(!sgr_underline_after("38;2;4;4;4", false));
    assert!(sgr_underline_after("48;2;0;0;0", true));
    assert!(sgr_underline_after("0;38;2;1;2;3;4", false));
    assert!(!sgr_underline_after("24", true));
}

/// 统计左侧 pane 全屏滚动、右侧 pane 静止时的差量输出字节。
///
/// 运行：`cargo test --release frame_diff_benchmark -- --ignored --nocapture`。
#[test]
#[ignore]
fn frame_diff_benchmark() {
    let (width, height, pane) = (200_u16, 60_usize, 100_usize);
    let base = " ".repeat(usize::from(width));
    let row = |tag: &str, index: usize| {
        let mut text = format!("\x1b[0;38;2;200;200;200;48;2;20;20;20m{tag} line {index:04} ");
        while text.len() < pane + 40 {
            text.push_str("\x1b[38;2;120;180;250mtoken\x1b[38;2;200;200;200m ");
        }
        let visible = ansi_display_width(&text);
        text.push_str(&" ".repeat(pane.saturating_sub(visible)));
        text
    };
    let frame = |shift: usize| {
        (0..height)
            .map(|index| {
                let left = row("left", index + shift);
                let right = row("right", index);
                RenderLine {
                    base: base.clone(),
                    overlays: vec![(0, left), (pane as u16, right)],
                }
            })
            .collect::<Vec<_>>()
    };
    let (previous, next) = (frame(0), frame(1));
    let output = encode_frame_diff(&previous, &next, (width, height as u16), None).unwrap();
    let right_bytes: usize = next.iter().map(|line| line.overlays[1].1.len()).sum();
    println!(
        "frame_diff {width}x{height} scrolling left pane: {} bytes/frame (previous rule also resent right pane: +{right_bytes})",
        output.len()
    );
}
