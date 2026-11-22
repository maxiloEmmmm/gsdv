use super::*;
use crate::style::{Rgb, Style};

/// 构造一行：底图 + `(x, ANSI)` overlay。
fn line(base: &str, overlays: &[(u16, &str)]) -> Line {
    let mut line = Line::default();
    line.set_base_text(0, base, crate::text::display_width(base) as u16);
    for (x, text) in overlays {
        line.push_raw(*x, *text);
    }
    line
}

/// 用若干行组成一帧。
fn frame_of(width: u16, lines: Vec<Line>) -> Frame {
    let mut frame = Frame::new((width, lines.len() as u16));
    for (target, line) in frame.iter_mut().zip(lines) {
        *target = line;
    }
    frame
}

/// 在 `previous` 已提交的前提下编码 `next`，返回 UTF-8 文本。
fn diff_text(previous: Vec<Line>, next: Vec<Line>) -> String {
    let mut renderer = Renderer::new(DiffOptions::default());
    let mut first = frame_of(40, previous);
    renderer.encode(&first, None);
    renderer.commit(&mut first);
    let second = frame_of(40, next);
    renderer.encode(&second, None);
    String::from_utf8(renderer.output().to_vec()).unwrap()
}

/// 验证并排 pane 只有一侧变化时，不会重发另一侧内容。
#[test]
fn diff_skips_unchanged_side_by_side_pane() {
    let base = " ".repeat(40);
    let output = diff_text(
        vec![line(
            &base,
            &[(0, "\x1b[31mleft-old\x1b[0m"), (20, "right-pane")],
        )],
        vec![line(
            &base,
            &[(0, "\x1b[32mleft-new\x1b[0m"), (20, "right-pane")],
        )],
    );
    assert!(output.contains("left-new"));
    assert!(!output.contains("right-pane"), "{output:?}");
    assert!(
        !output.contains("\x1b[2K"),
        "same-width overlay must not clear line"
    );
}

/// 验证底层 pane 变化时，与其列重叠的上层 Modal 会被重新绘制。
#[test]
fn diff_repaints_modal_overlapping_changed_pane() {
    let base = " ".repeat(40);
    let output = diff_text(
        vec![line(
            &base,
            &[(0, "pane-old-content"), (20, "right-pane"), (4, "[modal]")],
        )],
        vec![line(
            &base,
            &[(0, "pane-new-content"), (20, "right-pane"), (4, "[modal]")],
        )],
    );
    let pane = output.find("pane-new-content").unwrap();
    let modal = output
        .find("[modal]")
        .expect("modal must be repainted on top");
    assert!(pane < modal);
    assert!(!output.contains("right-pane"), "{output:?}");
}

/// 验证上层 Modal 本身变化时只重画 Modal。
#[test]
fn diff_repaints_only_changed_top_layer() {
    let base = " ".repeat(40);
    let output = diff_text(
        vec![line(&base, &[(0, "pane-content-xx"), (4, "[a]")])],
        vec![line(&base, &[(0, "pane-content-xx"), (4, "[b]")])],
    );
    assert!(output.contains("[b]"));
    assert!(!output.contains("pane-content-xx"), "{output:?}");
}

/// 验证 ECH 擦除的行尾区域计入宽度，覆盖其上的 Modal 会被重画。
#[test]
fn diff_repaints_modal_over_erased_tail() {
    let base = " ".repeat(40);
    let output = diff_text(
        vec![line(&base, &[(0, "old!\x1b[26X\x1b[0m"), (20, "[modal]")])],
        vec![line(&base, &[(0, "new!\x1b[26X\x1b[0m"), (20, "[modal]")])],
    );
    assert!(output.find("new!").unwrap() < output.find("[modal]").unwrap());
}

/// 全宽日志视图：每行一个 overlay，最后一行固定状态栏。
fn log_frame(first: usize, rows: usize) -> Vec<Line> {
    let mut lines = (first..first + rows)
        .map(|index| line("", &[(0, &format!("\x1b[32mlog line {index:03}\x1b[0m"))]))
        .collect::<Vec<_>>();
    lines.push(line("[status bar]", &[]));
    lines
}

/// 验证全宽输出上滚时使用滚动区域，只补画新行且不动状态栏。
#[test]
fn diff_scrolls_full_width_region_instead_of_redrawing() {
    let output = diff_text(log_frame(0, 10), log_frame(2, 10));
    assert!(output.contains("\x1b[1;10r\x1b[2S\x1b[r"), "{output:?}");
    assert!(output.contains("log line 010") && output.contains("log line 011"));
    assert!(
        !output.contains("log line 009"),
        "reused rows must not be resent"
    );
    assert!(!output.contains("status bar"));
}

/// 验证内容下移（查看历史）使用 SD，只补画顶部新行。
#[test]
fn diff_scrolls_region_down_for_history() {
    let output = diff_text(log_frame(10, 10), log_frame(7, 10));
    assert!(output.contains("\x1b[1;10r\x1b[3T\x1b[r"), "{output:?}");
    for reused in 10..17 {
        assert!(!output.contains(&format!("log line {reused:03}")));
    }
}

/// 验证关闭滚动区域选项后整行重画。
#[test]
fn diff_respects_disabled_scroll_regions() {
    let mut renderer = Renderer::new(DiffOptions {
        scroll_regions: false,
        synchronized: false,
    });
    let mut first = frame_of(40, log_frame(0, 10));
    renderer.encode(&first, None);
    renderer.commit(&mut first);
    renderer.encode(&frame_of(40, log_frame(2, 10)), None);
    let output = String::from_utf8(renderer.output().to_vec()).unwrap();
    assert!(!output.contains("r\x1b["), "{output:?}");
    assert!(output.contains("log line 009"));
}

/// 验证同步输出只在选项开启时包裹整帧。
#[test]
fn diff_wraps_synchronized_output_only_when_enabled() {
    let frame = frame_of(10, vec![line("abc", &[])]);
    let mut plain = Renderer::new(DiffOptions::default());
    plain.encode(&frame, None);
    assert!(!plain.output().starts_with(b"\x1b[?2026h"));
    let mut synced = Renderer::new(DiffOptions {
        scroll_regions: true,
        synchronized: true,
    });
    synced.encode(&frame, None);
    assert!(synced.output().starts_with(b"\x1b[?2026h"));
    assert!(synced.output().ends_with(b"\x1b[?2026l"));
}

/// 验证底图里的宽字符不会额外输出占位空格导致后续内容右移。
#[test]
fn base_wide_chars_do_not_emit_filler() {
    let mut line = Line::default();
    line.set_base_text(0, "中a", 3);
    assert_eq!(line.base_text(), "中a");
    // 覆盖宽字符的第二格时，被切开的宽字符变成空格。
    line.set_base_text(1, "x", 1);
    assert_eq!(line.base_text(), " xa");
}

/// 验证提交后 frame 拿到可复用的旧内存。
#[test]
fn commit_recycles_previous_frame_memory() {
    let mut renderer = Renderer::new(DiffOptions::default());
    let mut frame = Frame::new((20, 2));
    frame.text(0, 0, "hello", Style::new().fg(Rgb(1, 2, 3)));
    renderer.encode(&frame, None);
    renderer.commit(&mut frame);
    // 第一帧提交后 frame 持有空的初始内存；第二帧提交后持有第一帧的内存。
    frame.reset((20, 2));
    frame.text(0, 0, "world", Style::new());
    renderer.encode(&frame, None);
    renderer.commit(&mut frame);
    assert!(frame.lines()[0].overlays.capacity() >= 1);
    assert_eq!(renderer.previous()[0].overlays.len(), 1);
}

mod oracle {
    //! 以终端模拟器为裁判：差量输出的累积结果必须与每帧全量重画逐格一致。
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line as GridLine};
    use alacritty_terminal::term::{Config, Term};
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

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

    struct Screen {
        term: Term<VoidListener>,
        parser: Processor<StdSyncHandler>,
    }

    impl Screen {
        fn new(width: u16, height: u16) -> Self {
            Self {
                term: Term::new(
                    Config::default(),
                    &Size(usize::from(width), usize::from(height)),
                    VoidListener,
                ),
                parser: Processor::new(),
            }
        }

        fn feed(&mut self, bytes: &[u8]) {
            self.parser.advance(&mut self.term, bytes);
        }

        /// 每格 (字符, 前景, 背景, 属性位)。
        fn cells(&self) -> Vec<Vec<String>> {
            let grid = self.term.grid();
            (0..grid.screen_lines())
                .map(|row| {
                    (0..grid.columns())
                        .map(|column| {
                            let cell = &grid[GridLine(row as i32)][Column(column)];
                            format!("{:?}|{:?}|{:?}|{:?}", cell.c, cell.fg, cell.bg, cell.flags)
                        })
                        .collect()
                })
                .collect()
        }
    }

    /// 线性同余随机数，测试可复现。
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

    const WORDS: [&str; 6] = ["alpha", "中文", "βeta", "x", "日本語テキスト", "  spaced  "];

    /// 生成一帧：日志区 + 侧栏 + 可选并排 pane + 可选 Modal。
    fn scene(rng: &mut Lcg, scroll: usize, width: u16, height: u16, variant: u64) -> Frame {
        let mut frame = Frame::new((width, height));
        let sidebar = 12_u16;
        for row in 0..height - 1 {
            // 侧栏底图：大部分行相同，少数行有内容。
            if row < 3 {
                frame.base_text(0, row, &format!("ws-{row}"), sidebar);
            }
            frame.base_text(sidebar, row, "│", 1);
            let index = scroll + usize::from(row);
            let word = WORDS[index % WORDS.len()];
            let color = (index * 37 % 200) as u8;
            let text = format!("{index:04} {word}");
            let style = Style::new().fg(Rgb(color, 200, 100)).bg(Rgb(10, 12, 14));
            let pane_width = if variant.is_multiple_of(3) {
                (width - sidebar - 1) / 2
            } else {
                width - sidebar - 1
            };
            let padded = crate::text::pad_to_width(&text, pane_width);
            frame.text(sidebar + 1, row, &padded, style);
            if variant.is_multiple_of(3) {
                let right = crate::text::pad_to_width(
                    &format!("R{} {}", row, WORDS[(row as usize + variant as usize) % 6]),
                    pane_width,
                );
                frame.text(
                    sidebar + 1 + pane_width,
                    row,
                    &right,
                    Style::new().reverse(),
                );
            }
        }
        frame.text(
            0,
            height - 1,
            &format!("status {variant}"),
            Style::new().bold(),
        );
        if variant % 4 == 1 {
            let x = 5 + rng.next(10) as u16;
            frame.draw_box(
                Rect::new(x, 3, 24, 5),
                "Modal 弹窗",
                Style::new().fg(Rgb(230, 237, 243)).bg(Rgb(24, 33, 43)),
            );
            frame.text(
                x + 2,
                5,
                WORDS[rng.next(6) as usize],
                Style::new().underline(),
            );
        }
        frame
    }

    use crate::geom::Rect;

    /// 验证随机场景序列下，差量输出与全量重画在模拟器里逐格一致。
    #[test]
    fn incremental_output_matches_full_redraw() {
        let (width, height) = (60_u16, 18_u16);
        for options in [
            DiffOptions {
                scroll_regions: true,
                synchronized: false,
            },
            DiffOptions {
                scroll_regions: false,
                synchronized: true,
            },
        ] {
            let mut rng = Lcg(42);
            let mut renderer = Renderer::new(options);
            let mut incremental = Screen::new(width, height);
            let mut scroll = 0_usize;
            let mut variant = 0_u64;
            let (mut scrolled, mut patched, mut redrawn) = (0, 0, 0);
            for step in 0..400 {
                match rng.next(6) {
                    0 | 1 => scroll += 1 + rng.next(3) as usize,
                    2 => scroll = scroll.saturating_sub(rng.next(4) as usize),
                    3 => variant = rng.next(12),
                    _ => {}
                }
                let mut frame = scene(&mut rng, scroll, width, height, variant);
                let mut full_frame = scene(&mut Lcg(rng.0), scroll, width, height, variant);
                // 两个 scene 调用消耗随机数不同，用同一快照保证内容一致。
                full_frame.clone_from(&frame);

                let stats = renderer.encode(&frame, None);
                scrolled += usize::from(stats.scrolled);
                patched += stats.patched_lines;
                redrawn += stats.redrawn_lines;
                incremental.feed(renderer.output());
                renderer.commit(&mut frame);

                let mut fresh = Renderer::new(options);
                let mut full = Screen::new(width, height);
                fresh.encode(&full_frame, None);
                full.feed(fresh.output());

                assert_eq!(
                    incremental.cells(),
                    full.cells(),
                    "step {step} scroll {scroll} variant {variant} options {options:?}"
                );
            }
            // 确认三条输出路径都被覆盖到。
            assert!(patched > 0 && redrawn > 0, "{patched} {redrawn}");
            assert_eq!(scrolled > 0, options.scroll_regions, "scrolled={scrolled}");
        }
    }
}
