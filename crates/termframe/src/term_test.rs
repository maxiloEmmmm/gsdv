use super::*;
use alacritty_terminal::event::VoidListener;
use alacritty_terminal::term::Config;
use alacritty_terminal::vte::ansi::{NamedColor, Processor, StdSyncHandler};

struct Size(usize, usize);
impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.1
    }
    fn screen_lines(&self) -> usize {
        self.1
    }
    fn columns(&self) -> usize {
        self.0
    }
}

/// 测试调色板：直接映射，处理反显和弱化。
struct TestPalette(u64);
impl Palette for TestPalette {
    fn cell_colors(&self, cell: &Cell, _colors: &Colors) -> (Rgb, Rgb) {
        let resolve = |color: Color, default: Rgb| match color {
            Color::Spec(rgb) => Rgb(rgb.r, rgb.g, rgb.b),
            Color::Indexed(index) => Rgb(index, index.wrapping_mul(3), 255 - index),
            Color::Named(NamedColor::Foreground) | Color::Named(NamedColor::Background) => default,
            Color::Named(named) => Rgb(named as u8 * 13, 100, 50 + self.0 as u8),
        };
        let mut fg = resolve(cell.fg, Rgb(200, 200, 200));
        let mut bg = resolve(cell.bg, Rgb(10, 12, 14));
        if cell.flags.intersects(Flags::DIM | Flags::DIM_BOLD) {
            fg = Rgb(fg.0 / 2, fg.1 / 2, fg.2 / 2);
        }
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        (fg, bg)
    }

    fn key(&self) -> u64 {
        self.0
    }
}

fn term(cols: usize, rows: usize) -> (Term<VoidListener>, Processor<StdSyncHandler>) {
    (
        Term::new(Config::default(), &Size(cols, rows), VoidListener),
        Processor::new(),
    )
}

/// 宿主终端看到的一个格子。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Decoded {
    text: String,
    fg: Rgb,
    bg: Rgb,
    underline: bool,
    strikeout: bool,
}

/// 按宿主终端语义解释编码行（SGR 子集 + ECH 的 BCE 语义）。
fn decode(ansi: &str) -> Vec<Decoded> {
    let mut cells: Vec<Decoded> = Vec::new();
    let (mut fg, mut bg, mut underline, mut strikeout) =
        (Rgb::default(), Rgb::default(), false, false);
    let mut chars = ansi.chars();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            assert_eq!(chars.next(), Some('['));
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
                for _ in 0..params.parse::<usize>().unwrap_or(1) {
                    cells.push(Decoded {
                        text: " ".into(),
                        fg,
                        bg,
                        underline: false,
                        strikeout: false,
                    });
                }
                continue;
            }
            let codes = params
                .split(';')
                .map(|code| code.parse::<u16>().unwrap_or(0))
                .collect::<Vec<_>>();
            let mut index = 0;
            while index < codes.len() {
                match codes[index] {
                    0 => {
                        (fg, bg, underline, strikeout) =
                            (Rgb::default(), Rgb::default(), false, false)
                    }
                    4 => underline = true,
                    9 => strikeout = true,
                    24 => underline = false,
                    29 => strikeout = false,
                    38 | 48 => {
                        let rgb = Rgb(
                            codes[index + 2] as u8,
                            codes[index + 3] as u8,
                            codes[index + 4] as u8,
                        );
                        if codes[index] == 38 {
                            fg = rgb
                        } else {
                            bg = rgb
                        }
                        index += 4;
                    }
                    other => panic!("unexpected SGR {other}"),
                }
                index += 1;
            }
            continue;
        }
        if UnicodeWidthChar::width(ch) == Some(0) {
            if let Some(last) = cells.last_mut() {
                last.text.push(ch);
            }
            continue;
        }
        cells.push(Decoded {
            text: ch.to_string(),
            fg,
            bg,
            underline,
            strikeout,
        });
    }
    cells
}

/// 直接从 cell 计算期望格子。
fn expected(row: &Row<Cell>, colors: &Colors, palette: &dyn Palette, cols: usize) -> Vec<Decoded> {
    let mut cells = Vec::new();
    let mut used = 0;
    for cell in row {
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let (fg, bg) = palette.cell_colors(cell, colors);
        let mut text = if cell.flags.contains(Flags::HIDDEN) || cell.c.is_control() {
            " ".to_string()
        } else {
            cell.c.to_string()
        };
        for mark in cell.zerowidth().unwrap_or_default() {
            text.push(*mark);
        }
        cells.push(Decoded {
            text,
            fg,
            bg,
            underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
            strikeout: cell.flags.contains(Flags::STRIKEOUT),
        });
        used += UnicodeWidthChar::width(cell.c).unwrap_or(1).max(1);
    }
    for _ in used..cols {
        cells.push(Decoded {
            text: " ".into(),
            fg: Rgb::default(),
            bg: Rgb::default(),
            underline: false,
            strikeout: false,
        });
    }
    cells
}

/// 验证编码行在宿主终端还原后与 cell 样式逐格一致（含宽字符、组合字符、隐藏、反显、ECH）。
#[test]
fn encoded_rows_decode_to_cell_styles() {
    let (cols, rows) = (60, 6);
    let (mut term, mut parser) = term(cols, rows);
    parser.advance(
        &mut term,
        "\x1b[1;32m+\x1b[0m \x1b[38;5;99mfn\x1b[0m \x1b[4;36mund\x1b[24m \x1b[9mgone\x1b[29m \
         \x1b[7minv\x1b[27m \x1b[48;2;80;20;20m bg \x1b[0m 中文 e\u{301} \x1b[8mhid\x1b[28m\r\n\
         short\r\n\x1b[2mdim\x1b[0m\x1b[48;5;20m      tail-bg      \x1b[0m"
            .as_bytes(),
    );
    let palette = TestPalette(1);
    let content = term.renderable_content();
    let grid = term.grid();
    for line in 0..rows {
        let row = &grid[Line(line as i32)];
        let mut out = String::new();
        encode_row(
            row,
            content.colors,
            &palette,
            cols,
            EncodeOptions::default(),
            &mut out,
        );
        assert_eq!(
            decode(&out),
            expected(row, content.colors, &palette, cols),
            "line {line}: {out:?}"
        );
        assert_eq!(crate::text::ansi_display_width(&out), cols, "{out:?}");
    }
}

/// 验证行尾空白在开启时用 ECH，关闭时逐个发空格。
#[test]
fn trailing_blanks_use_ech_only_when_enabled() {
    let (mut term, mut parser) = term(40, 1);
    parser.advance(&mut term, b"short");
    let content = term.renderable_content();
    let row = &term.grid()[Line(0)];
    let mut erased = String::new();
    encode_row(
        row,
        content.colors,
        &TestPalette(0),
        40,
        EncodeOptions { erase_chars: true },
        &mut erased,
    );
    assert!(erased.ends_with("short\x1b[35X\x1b[0m"), "{erased:?}");
    let mut spaced = String::new();
    encode_row(
        row,
        content.colors,
        &TestPalette(0),
        40,
        EncodeOptions { erase_chars: false },
        &mut spaced,
    );
    assert!(
        spaced.ends_with(&format!("short{}\x1b[0m", " ".repeat(35))),
        "{spaced:?}"
    );
}

/// 线性同余随机数。
struct Lcg(u64);
impl Lcg {
    fn next(&mut self, bound: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % bound.max(1)
    }
}

/// 生成一段随机子程序输出。
fn chunk(rng: &mut Lcg, counter: &mut usize) -> String {
    let mut out = String::new();
    match rng.next(10) {
        0 => out.push_str("\x1b[2J\x1b[H"),
        1 => out.push_str(&format!("\x1b[{};{}H", 1 + rng.next(10), 1 + rng.next(30))),
        2 => out.push_str(if rng.next(2) == 0 {
            "\x1b[?1049h"
        } else {
            "\x1b[?1049l"
        }),
        3 => out.push_str(if rng.next(2) == 0 {
            "\x1b[?25l"
        } else {
            "\x1b[?25h"
        }),
        _ => {
            for _ in 0..1 + rng.next(5) {
                *counter += 1;
                let color = rng.next(256);
                out.push_str(&format!(
                    "\x1b[38;5;{color}mline {counter}\x1b[0m {} \x1b[1;4mx\x1b[0m\r\n",
                    ["中文", "abc", "  ", "é"][rng.next(4) as usize]
                ));
            }
        }
    }
    out
}

/// 验证随机输出下增量更新结果始终等于从头生成的快照，且滚动时复用已编码的行。
#[test]
fn incremental_update_matches_snapshot() {
    let (cols, rows) = (40, 12);
    let (mut term, mut parser) = term(cols, rows);
    let palette = TestPalette(7);
    let mut view = TermView::new(EncodeOptions::default());
    let mut frame = TermFrame::default();
    let mut rng = Lcg(9);
    let mut counter = 0;
    for step in 0..600 {
        let output = chunk(&mut rng, &mut counter);
        parser.advance(&mut term, output.as_bytes());
        view.update(&mut term, step + 1, 0, &palette, &mut frame);
        let expected = snapshot(&term, 0, &palette, EncodeOptions::default());
        assert_eq!(frame.rows, expected.rows, "step {step} after {output:?}");
        assert_eq!(frame.terminal_scroll, expected.terminal_scroll);
        assert_eq!(frame.max_scroll_offset, expected.max_scroll_offset);
        assert_eq!(
            frame.cursor.map(|cursor| cursor.visible),
            expected.cursor.map(|cursor| cursor.visible)
        );
    }
    let (reused, encoded) = view.take_stats();
    assert!(
        reused > encoded,
        "scrolling output should mostly reuse rows: {reused} vs {encoded}"
    );
}

/// 验证猛刷触发"跳过哈希"后，局部更新与恢复哈希的路径仍与快照一致。
#[test]
fn adaptive_hash_skipping_stays_correct() {
    let (cols, rows) = (40, 10);
    let (mut term, mut parser) = term(cols, rows);
    let palette = TestPalette(5);
    let mut view = TermView::new(EncodeOptions::default());
    let mut frame = TermFrame::default();
    let mut rng = Lcg(77);
    let mut counter = 0;
    for step in 0..400_u64 {
        let mut output = String::new();
        if (step / 25) % 2 == 0 {
            // 猛刷：一次输出超过一屏。
            for _ in 0..rows + 3 {
                counter += 1;
                output.push_str(&format!("\x1b[3{}mflood {counter}\x1b[0m\r\n", counter % 7));
            }
        } else {
            output = chunk(&mut rng, &mut counter);
        }
        parser.advance(&mut term, output.as_bytes());
        view.update(&mut term, step + 1, 0, &palette, &mut frame);
        let expected = snapshot(&term, 0, &palette, EncodeOptions::default());
        assert_eq!(frame.rows, expected.rows, "step {step}");
    }
}

/// 验证调用方用别的快照替换整帧后，增量更新仍然正确。
#[test]
fn replacing_frame_keeps_updates_correct() {
    let (mut term, mut parser) = term(30, 8);
    let palette = TestPalette(3);
    let mut view = TermView::new(EncodeOptions::default());
    let mut frame = TermFrame::default();
    for index in 0..40 {
        parser.advance(&mut term, format!("row {index}\r\n").as_bytes());
    }
    view.update(&mut term, 1, 0, &palette, &mut frame);
    // 查看历史：调用方直接替换帧。
    frame = snapshot(&term, 5, &palette, EncodeOptions::default());
    parser.advance(&mut term, b"after replace\r\n");
    view.update(&mut term, 2, 0, &palette, &mut frame);
    assert_eq!(
        frame.rows,
        snapshot(&term, 0, &palette, EncodeOptions::default()).rows
    );
}

/// 验证光标隐藏期间保留最后一个可见位置。
#[test]
fn hidden_cursor_keeps_last_visible_position() {
    let (mut term, mut parser) = term(20, 5);
    let palette = TestPalette(0);
    let mut view = TermView::new(EncodeOptions::default());
    let mut frame = TermFrame::default();
    parser.advance(&mut term, b"abc");
    view.update(&mut term, 1, 0, &palette, &mut frame);
    assert_eq!(frame.cursor.unwrap().position, (3, 0));
    parser.advance(&mut term, b"\x1b[?25l\x1b[4;10H");
    view.update(&mut term, 2, 0, &palette, &mut frame);
    let cursor = frame.cursor.unwrap();
    assert_eq!((cursor.position, cursor.visible), ((3, 0), false));
}

/// 验证查看历史时没有光标，且不需要更新时不加锁。
#[test]
fn history_view_has_no_cursor_and_sequence_gates_updates() {
    let (mut term, mut parser) = term(20, 4);
    for index in 0..10 {
        parser.advance(&mut term, format!("{index}\r\n").as_bytes());
    }
    let palette = TestPalette(0);
    let frame = snapshot(&term, 2, &palette, EncodeOptions::default());
    assert!(frame.cursor.is_none());
    let mut view = TermView::new(EncodeOptions::default());
    assert!(view.needs_update(0));
    let mut live = TermFrame::default();
    view.update(&mut term, 5, 0, &palette, &mut live);
    assert!(!view.needs_update(5));
    assert!(view.needs_update(6));
}

/// 基准：猛刷（每帧整屏新内容）与流式（每帧少量新行）下的增量更新耗时，
/// 对照旧做法（每帧把所有行编码成新的 String）。
///
/// 运行：`cargo test -p termframe --release --features term bench_term_update -- --ignored --nocapture`。
#[test]
#[ignore]
fn bench_term_update() {
    let (cols, rows) = (200, 50);
    for (name, lines_per_frame) in [("flood", 67), ("stream", 2)] {
        let (mut term, mut parser) = term(cols, rows);
        let palette = TestPalette(1);
        let mut view = TermView::new(EncodeOptions::default());
        let mut frame = TermFrame::default();
        let mut counter = 0;
        let frames = 300;
        let mut outputs = Vec::new();
        for _ in 0..frames {
            let mut out = String::new();
            for _ in 0..lines_per_frame {
                counter += 1;
                out.push_str(&format!(
                    "\x1b[1;32m+\x1b[0m \x1b[38;5;{}mfn\x1b[0m item_{counter}(\x1b[4;36marg\x1b[24;39m) \x1b[48;5;236m// 注释 {counter}\x1b[0m {}\r\n",
                    counter % 200,
                    "x".repeat(counter % 80)
                ));
            }
            outputs.push(out);
        }
        let (mut new_time, mut old_time) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        for (step, out) in outputs.iter().enumerate() {
            parser.advance(&mut term, out.as_bytes());
            // 旧做法：整屏重新编码成新 String（滚动总是整屏 damage）。
            let started = std::time::Instant::now();
            {
                let content = term.renderable_content();
                let grid = term.grid();
                let mut old_rows = Vec::with_capacity(rows);
                for line in 0..rows {
                    let mut row = String::new();
                    encode_row(
                        &grid[Line(line as i32)],
                        content.colors,
                        &palette,
                        cols,
                        EncodeOptions::default(),
                        &mut row,
                    );
                    old_rows.push(row);
                }
                // 旧绘制路径每帧还会 clone 每一行。
                let cloned = old_rows.iter().map(|row| row.clone()).collect::<Vec<_>>();
                std::hint::black_box(cloned);
            }
            old_time += started.elapsed();
            let started = std::time::Instant::now();
            view.update(&mut term, step as u64 + 1, 0, &palette, &mut frame);
            // 新绘制路径：Arc clone。
            let cloned = frame.rows.iter().cloned().collect::<Vec<_>>();
            std::hint::black_box(cloned);
            new_time += started.elapsed();
        }
        let (reused, encoded) = view.take_stats();
        println!(
            "term {name:6} {cols}x{rows}: new {:6.1} us/frame, old {:6.1} us/frame, reused {reused} encoded {encoded}",
            new_time.as_secs_f64() * 1e6 / frames as f64,
            old_time.as_secs_f64() * 1e6 / frames as f64
        );
    }
}
