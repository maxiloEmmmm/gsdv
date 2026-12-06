use super::*;

/// 验证只有全部可打印 ASCII 与空格同宽时才视为等宽字体。
#[test]
fn terminal_ascii_monospace_requires_every_glyph_to_match_space() {
    assert!(terminal_ascii_is_monospace(8.534, |_| 8.534));
    assert!(!terminal_ascii_is_monospace(8.534, |ch| if ch == 'W' {
        9.1
    } else {
        8.534
    }));
    assert!(!terminal_ascii_is_monospace(0.0, |_| 0.0));
}

/// 验证等宽字体的 cell 宽度使用真实字宽，并开启 ASCII 合并绘制。
#[test]
fn terminal_cell_measure_uses_glyph_width_for_monospace_fonts() {
    let measure = terminal_cell_measure_from_metrics(
        TerminalFontMetrics {
            // galley 外框像素取整后平均值略大于真实字宽。
            ascii_sample_width: 308.0,
            ascii_sample_chars: 36,
            space_width: 8.534,
            row_height: 14.0,
            ascii_monospace: true,
        },
        CjkTerminalFontMetrics {
            sample_width: 64.0,
            sample_chars: 4,
            sample_height: 17.0,
        },
    );
    assert_eq!(measure.cell_size.x, 8.534);
    assert!(measure.ascii_text_runs);
}

/// 验证文本段同色字符合并进同一个 section，换色时新开 section。
#[test]
fn terminal_text_run_merges_same_color_sections() {
    let font_id = FontId::monospace(14.0);
    let mut run = TerminalTextRun {
        line: 0,
        start_column: 0,
        next_column: 0,
        job: egui::text::LayoutJob::default(),
        font_id,
    };
    let red = Color32::from_rgb(200, 0, 0);
    let blue = Color32::from_rgb(0, 0, 200);
    for ch in "ab".chars() {
        run.push(ch, red);
    }
    run.push(' ', red);
    for ch in "cd".chars() {
        run.push(ch, blue);
    }
    assert_eq!(run.job.text, "ab cd");
    let sections = run
        .job
        .sections
        .iter()
        .map(|section| {
            let range = section.byte_range.start.0..section.byte_range.end.0;
            (range, section.format.color)
        })
        .collect::<Vec<_>>();
    assert_eq!(sections, vec![(0..3, red), (3..5, blue)]);
}
