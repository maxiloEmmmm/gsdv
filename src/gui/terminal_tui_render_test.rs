use super::*;
/// 构造一个已写入彩色输出的 emulator，用于 TUI 行编码测试。
fn colorful_tui_term(cols: usize, lines: usize) -> Term<alacritty_terminal::event::VoidListener> {
    let mut term = Term::new(
        terminal_config(),
        &AlacrittyTermSize::new(cols, lines),
        alacritty_terminal::event::VoidListener,
    );
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    let mut input = String::new();
    for index in 0..lines {
        // 模拟 diff/语法高亮：前景、背景、粗体和下划线频繁切换。
        let _ = write!(
            input,
            "\x1b[1;32m+\x1b[0m \x1b[38;5;{}mfn\x1b[0m \x1b[1mitem_{index}\x1b[22m(\x1b[4;36marg\x1b[24;39m: \
             \x1b[33mString\x1b[39m) \x1b[48;5;236m\x1b[2m// 中文注释 {index}\x1b[0m \x1b[38;2;200;80;80mred\x1b[0m",
            index % 200
        );
        if index + 1 < lines {
            input.push_str("\r\n");
        }
    }
    parser.advance(&mut term, input.as_bytes());
    term
}

/// 宿主终端看到的一个字符格。
#[derive(Debug, Clone, PartialEq, Eq)]
struct DecodedTuiCell {
    text: String,
    fg: (u8, u8, u8),
    bg: (u8, u8, u8),
    underline: bool,
    strikeout: bool,
}

/// 按宿主终端语义解释 TUI 行里的 SGR，得到逐字符的最终样式。
///
/// 只覆盖 TUI 编码会输出的子集：0、4、9、24、29、38;2、48;2。
fn decode_tui_row(ansi: &str) -> Vec<DecodedTuiCell> {
    let mut cells: Vec<DecodedTuiCell> = Vec::new();
    let (mut fg, mut bg, mut underline, mut strikeout) = ((0, 0, 0), (0, 0, 0), false, false);
    let mut chars = ansi.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            assert_eq!(chars.next(), Some('['), "unexpected escape in {ansi:?}");
            let mut params = String::new();
            let mut final_byte = 'm';
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    final_byte = next;
                    break;
                }
                params.push(next);
            }
            if final_byte == 'X' {
                // ECH：按当前背景擦除 n 格（宿主终端 BCE 语义），不带下划线/删除线。
                let count = params.parse::<usize>().unwrap_or(1).max(1);
                for _ in 0..count {
                    cells.push(DecodedTuiCell {
                        text: " ".to_string(),
                        fg,
                        bg,
                        underline: false,
                        strikeout: false,
                    });
                }
                continue;
            }
            assert_eq!(final_byte, 'm', "unexpected CSI in {ansi:?}");
            let codes = params
                .split(';')
                .map(|code| code.parse::<u16>().unwrap_or(0))
                .collect::<Vec<_>>();
            let mut index = 0;
            while index < codes.len() {
                match codes[index] {
                    0 => (fg, bg, underline, strikeout) = ((0, 0, 0), (0, 0, 0), false, false),
                    4 => underline = true,
                    9 => strikeout = true,
                    24 => underline = false,
                    29 => strikeout = false,
                    38 | 48 => {
                        assert_eq!(codes[index + 1], 2, "only truecolor is emitted");
                        let rgb = (
                            codes[index + 2] as u8,
                            codes[index + 3] as u8,
                            codes[index + 4] as u8,
                        );
                        if codes[index] == 38 {
                            fg = rgb;
                        } else {
                            bg = rgb;
                        }
                        index += 4;
                    }
                    other => panic!("unexpected SGR {other} in {ansi:?}"),
                }
                index += 1;
            }
            continue;
        }
        if ch.width() == Some(0) {
            if let Some(last) = cells.last_mut() {
                last.text.push(ch);
            }
            continue;
        }
        cells.push(DecodedTuiCell {
            text: ch.to_string(),
            fg,
            bg,
            underline,
            strikeout,
        });
    }
    cells
}

/// 直接从 grid cell 计算期望的可见格子，作为编码正确性的基准。
fn expected_tui_cells(
    row: &Row<Cell>,
    colors: &alacritty_terminal::term::color::Colors,
    cols: usize,
) -> Vec<DecodedTuiCell> {
    let mut cells = Vec::new();
    let mut used = 0;
    for cell in row {
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let style = terminal_remote_run_style(cell, colors, gui_theme::ThemeMode::Dark);
        let mut text = if cell.flags.contains(Flags::HIDDEN) || cell.c.is_control() {
            " ".to_string()
        } else {
            cell.c.to_string()
        };
        for mark in cell.zerowidth().unwrap_or_default() {
            text.push(*mark);
        }
        cells.push(DecodedTuiCell {
            text,
            fg: (style.fg.r(), style.fg.g(), style.fg.b()),
            bg: (style.bg.r(), style.bg.g(), style.bg.b()),
            underline: style.underline != "none",
            strikeout: style.strikeout,
        });
        used += UnicodeWidthChar::width(cell.c).unwrap_or(1).max(1);
    }
    let blank = DecodedTuiCell {
        text: " ".to_string(),
        fg: (0, 0, 0),
        bg: (0, 0, 0),
        underline: false,
        strikeout: false,
    };
    cells.extend(std::iter::repeat_n(blank, cols.saturating_sub(used)));
    cells
}

/// 验证 TUI 行编码在宿主终端还原后的字符和样式与 emulator cell 完全一致。
#[test]
fn tui_render_row_matches_cell_styles_when_decoded() {
    let (cols, lines) = (80, 6);
    let mut term = colorful_tui_term(cols, lines);
    // 删除线与粗体关闭、同色重复设置，覆盖仅部分属性变化的 run。
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    parser.advance(
        &mut term,
        "\r\n\x1b[9mgone\x1b[29m \x1b[1;31mbold\x1b[22m\x1b[31mred\x1b[7minv\x1b[0m e\u{301}"
            .as_bytes(),
    );
    let content = term.renderable_content();
    let grid = term.grid();
    for line in 0..lines {
        let row = &grid[Line(line as i32)];
        let encoded =
            terminal_tui_render_row(row, content.colors, gui_theme::ThemeMode::Dark, cols);
        assert_eq!(
            decode_tui_row(&encoded),
            expected_tui_cells(row, content.colors, cols),
            "line {line}: {encoded:?}"
        );
        assert!(encoded.ends_with("\x1b[0m") || encoded.ends_with(' '));
    }
}

/// 验证短行的行尾空白改用 ECH 擦除，而不是逐个发送空格。
#[test]
fn tui_render_row_erases_trailing_blank_cells() {
    let cols = 80;
    let mut term = Term::new(
        terminal_config(),
        &AlacrittyTermSize::new(cols, 2),
        alacritty_terminal::event::VoidListener,
    );
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    parser.advance(&mut term, "short \x1b[4mul\x1b[24m".as_bytes());
    let content = term.renderable_content();
    let grid = term.grid();
    let encoded = terminal_tui_render_row(
        &grid[Line(0)],
        content.colors,
        gui_theme::ThemeMode::Dark,
        cols,
    );
    assert!(
        encoded.ends_with("ul\x1b[24m\x1b[72X\x1b[0m"),
        "{encoded:?}"
    );
    assert!(!encoded.contains("  "), "{encoded:?}");
    let blank = terminal_tui_render_row(
        &grid[Line(1)],
        content.colors,
        gui_theme::ThemeMode::Dark,
        cols,
    );
    assert!(blank.ends_with("m\x1b[80X\x1b[0m"), "{blank:?}");
}

/// 统计 TUI 行编码耗时和字节数。
///
/// 运行：`cargo test --release tui_render_row_benchmark -- --ignored --nocapture`。
#[test]
#[ignore]
fn tui_render_row_benchmark() {
    let (cols, lines) = (200, 60);
    let term = colorful_tui_term(cols, lines);
    let content = term.renderable_content();
    let grid = term.grid();
    let iterations = 2_000;
    let mut bytes = 0;
    let started = Instant::now();
    for _ in 0..iterations {
        bytes = 0;
        for line in 0..lines {
            let row = terminal_tui_render_row(
                &grid[Line(line as i32)],
                content.colors,
                gui_theme::ThemeMode::Dark,
                cols,
            );
            bytes += row.len();
            std::hint::black_box(row);
        }
    }
    let elapsed = started.elapsed();
    println!(
        "tui_render_row {cols}x{lines}: {:.1} us/frame, {bytes} bytes/frame",
        elapsed.as_secs_f64() * 1e6 / f64::from(iterations)
    );
}
