use super::*;
use markdoc::fence::fenced_sources;

fn texts(lines: &[MarkdownLine]) -> Vec<(&str, LineKind)> {
    lines
        .iter()
        .map(|line| (line.text.as_str(), line.kind))
        .collect()
}

/// 表格按列对齐，表头加粗、下方有分隔线；放不下时单元格折行、行间加分隔线，再窄就逐行列出 `表头: 值`。
#[test]
fn tables_render_as_aligned_columns() {
    let markdown = "| layer | hit rate | p95 |\n|---|---|---|\n| L1 memory | 82% | 0.2 ms |\n| origin | 3% | 140 ms |\n";
    let lines = markdown_lines(markdown, 40);
    assert_eq!(
        texts(&lines),
        vec![
            ("layer     │ hit rate │ p95", LineKind::TableHeader),
            ("──────────┼──────────┼───────", LineKind::Rule),
            ("L1 memory │ 82%      │ 0.2 ms", LineKind::Body),
            ("origin    │ 3%       │ 140 ms", LineKind::Body),
        ]
    );
    assert_eq!(
        texts(&markdown_lines(markdown, 24)),
        vec![
            ("layer  │ hit    │ p95", LineKind::TableHeader),
            ("       │ rate   │", LineKind::TableHeader),
            ("───────┼────────┼───────", LineKind::Rule),
            ("L1     │ 82%    │ 0.2 ms", LineKind::Body),
            ("memory │        │", LineKind::Body),
            ("───────┼────────┼───────", LineKind::Rule),
            ("origin │ 3%     │ 140 ms", LineKind::Body),
        ]
    );
    let records = markdown_lines(markdown, 14);
    let plain: Vec<String> = records
        .iter()
        .map(|line| line.text.replace([BOLD_START, BOLD_END], ""))
        .collect();
    assert_eq!(
        plain,
        [
            "layer: L1",
            "  memory",
            "hit rate: 82%",
            "p95: 0.2 ms",
            "──────────────",
            "layer: origin",
            "hit rate: 3%",
            "p95: 140 ms",
        ]
    );
}

/// 验证常见块元素的渲染结果与行类型。
#[test]
fn renders_blocks_lists_links_and_code() {
    let markdown = "# Title\n\npara [link](http://x) `code`\n\n> quote\n\n1. one\n2. two\n\n- [x] done\n  - nested\n\n```\nfn a()\n```\n\n---\n";
    let lines = markdown_lines(markdown, 40);
    assert_eq!(
        texts(&lines),
        vec![
            ("Title", LineKind::Heading(1)),
            ("para link (http://x) `code`", LineKind::Body),
            ("│ quote", LineKind::Quote),
            ("1. one", LineKind::Body),
            ("2. two", LineKind::Body),
            ("• ☑ done", LineKind::Body),
            ("  • nested", LineKind::Body),
            ("fn a()", LineKind::Code),
            (&*"─".repeat(40), LineKind::Rule),
        ]
    );
}

/// 验证按显示宽度折行，宽字符不切半。
#[test]
fn wraps_by_display_width() {
    assert_eq!(wrap_display_text("中文中文a", 4), vec!["中文", "中文", "a"]);
    assert_eq!(wrap_display_text("abc", 1), vec!["a", "b", "c"]);
    let lines = markdown_lines("第一段很长很长", 6);
    assert_eq!(
        texts(&lines),
        vec![
            ("第一段", LineKind::Body),
            ("很长很", LineKind::Body),
            ("长", LineKind::Body)
        ]
    );
}

/// 验证缓存命中不重新解析，内容或宽度变化时重新解析。
#[test]
fn cache_reuses_parsed_lines() {
    let mut cache = MarkdownCache::default();
    let first = cache.lines("# A", 10).as_ptr();
    let again = cache.lines("# A", 10).as_ptr();
    assert_eq!(first, again, "cache hit returns the same allocation");
    assert_eq!(cache.lines("# B", 10)[0].text, "B");
    assert_eq!(
        cache.lines("# A", 10).as_ptr(),
        first,
        "older entry still cached"
    );
    for index in 0..20 {
        cache.lines(&format!("# {index}"), 10);
    }
    assert!(cache.entries.len() <= CACHE_ENTRIES);
}

/// 验证绘制夹住滚动并显示空状态。
#[test]
fn draw_clamps_scroll_and_shows_empty() {
    let palette = MarkdownPalette {
        background: Rgb(0, 0, 0),
        body: Rgb(1, 1, 1),
        heading: Rgb(2, 2, 2),
        subheading: Rgb(3, 3, 3),
        muted: Rgb(4, 4, 4),
        code: Rgb(5, 5, 5),
        rule: Rgb(6, 6, 6),
        inserted: Rgb(7, 7, 7),
        deleted: Rgb(8, 8, 8),
    };
    let mut cache = MarkdownCache::default();
    let mut lines = vec![Line::default(); 4];
    let mut scroll = 99;
    draw(
        &mut lines,
        &mut cache,
        "a\n\nb\n\nc",
        Rect::new(0, 0, 10, 2),
        &mut scroll,
        &palette,
    );
    assert_eq!(scroll, 1);
    assert!(lines[0].overlays[0].text.contains('b'));
    let mut empty = vec![Line::default(); 1];
    draw(
        &mut empty,
        &mut cache,
        "",
        Rect::new(0, 0, 10, 1),
        &mut 0,
        &palette,
    );
    assert!(empty[0].overlays[0].text.contains("(empty)"));
}

fn test_palette() -> MarkdownPalette {
    MarkdownPalette {
        background: Rgb(0, 0, 0),
        body: Rgb(1, 1, 1),
        heading: Rgb(2, 2, 2),
        subheading: Rgb(3, 3, 3),
        muted: Rgb(4, 4, 4),
        code: Rgb(5, 5, 5),
        rule: Rgb(6, 6, 6),
        inserted: Rgb(7, 7, 7),
        deleted: Rgb(8, 8, 8),
    }
}

/// 测试渲染器：接管 `box` 块，高度取原文里的数字；绘制时记录可见区与裁剪偏移。
#[derive(Default)]
struct BoxBlocks {
    key: u64,
    drawn: Vec<(String, Rect, u16)>,
}

impl FencedBlockRenderer for BoxBlocks {
    fn measure(&self, info: &str, source: &str, _id: u64, _width: u16) -> Option<u16> {
        (info == "box").then(|| source.trim().parse().unwrap_or(1))
    }

    fn layout_key(&self) -> u64 {
        self.key
    }

    fn draw(&mut self, lines: &mut [Line], block: &FencedBlock, area: Rect, skip: u16) {
        self.drawn
            .push((block.source.trim().to_string(), area, skip));
        for row in 0..area.height {
            styled_text(
                lines,
                area.y + row,
                area.x,
                &format!("box{}", skip + row),
                Style::new(),
            );
        }
    }
}

/// 验证接管的围栏块预留占位行，未接管的语言仍按代码行输出。
#[test]
fn custom_fenced_block_reserves_rows_and_other_languages_stay_code() {
    let markdown = "intro\n\n```box\n3\n```\n\n```rust\nfn a()\n\nfn b()\n```\n";
    let document = markdown_document(markdown, 20, &BoxBlocks::default());
    let kinds: Vec<LineKind> = document.lines.iter().map(|line| line.kind).collect();
    assert_eq!(
        kinds,
        vec![
            LineKind::Body,
            LineKind::Block { block: 0, row: 0 },
            LineKind::Block { block: 0, row: 1 },
            LineKind::Block { block: 0, row: 2 },
            LineKind::Code,
            LineKind::Code,
        ]
    );
    assert_eq!(document.blocks.len(), 1);
    assert_eq!(document.blocks[0].info, "box");
    assert_eq!(document.blocks[0].source, "3\n");
    assert_eq!(document.blocks[0].first_line, 1);
    assert_eq!(document.lines[4].text, "fn a()");
    // 不接管时与旧行为一致。
    let plain = markdown_lines(markdown, 20);
    assert_eq!(plain.len(), 4);
    assert_eq!(plain[1].text, "3");
    assert_eq!(plain[1].kind, LineKind::Code);
}

/// 验证围栏块标识与 `fenced_sources` 一致：相同块按出现次序区分，改动其他段落不变。
#[test]
fn fenced_block_ids_are_stable_and_match_sources() {
    let markdown = "```box\n2\n```\n\ntext\n\n```box\n2\n```\n";
    let document = markdown_document(markdown, 20, &BoxBlocks::default());
    let sources = fenced_sources(markdown);
    assert_eq!(sources.len(), 2);
    assert_eq!(document.blocks[0].id, sources[0].id);
    assert_eq!(document.blocks[1].id, sources[1].id);
    assert_ne!(
        sources[0].id, sources[1].id,
        "duplicates differ by occurrence"
    );
    let edited = fenced_sources("# new heading\n\n```box\n2\n```\n\nother\n\n```box\n2\n```\n");
    assert_eq!(edited[0].id, sources[0].id);
    assert_eq!(edited[1].id, sources[1].id);
}

/// 验证滚动使块部分可见时，只把可见行交给渲染器并给出裁剪偏移。
#[test]
fn draw_with_clips_partially_scrolled_block() {
    let palette = test_palette();
    let markdown = "a\n\n```box\n5\n```\n\nb";
    let mut cache = MarkdownCache::default();
    let mut renderer = BoxBlocks::default();
    // 滚过 a 与块前两行：块第 2 行出现在顶部。
    let mut lines = vec![Line::default(); 4];
    let mut scroll = 3;
    draw_with(
        &mut lines,
        &mut cache,
        markdown,
        Rect::new(2, 1, 10, 3),
        &mut scroll,
        &palette,
        &mut renderer,
    );
    assert_eq!(
        renderer.drawn,
        vec![("5".into(), Rect::new(2, 1, 10, 3), 2)]
    );
    assert!(lines[1].overlays[0].text.contains("box2"));
    assert!(lines[3].overlays[0].text.contains("box4"));
    // 块底部被视口截掉：只画前两行。
    renderer.drawn.clear();
    let mut lines = vec![Line::default(); 3];
    let mut scroll = 0;
    draw_with(
        &mut lines,
        &mut cache,
        markdown,
        Rect::new(0, 0, 10, 3),
        &mut scroll,
        &palette,
        &mut renderer,
    );
    assert_eq!(
        renderer.drawn,
        vec![("5".into(), Rect::new(0, 1, 10, 2), 0)]
    );
    assert!(lines[0].overlays[0].text.contains('a'));
}

/// 验证渲染器布局键参与缓存键：键变化时重新测量。
#[test]
fn cache_remeasures_when_renderer_layout_key_changes() {
    let mut cache = MarkdownCache::default();
    let mut renderer = BoxBlocks::default();
    let first = cache
        .document("```box\n2\n```", 10, &renderer)
        .lines
        .as_ptr();
    assert_eq!(
        cache
            .document("```box\n2\n```", 10, &renderer)
            .lines
            .as_ptr(),
        first
    );
    renderer.key = 1;
    assert_ne!(
        cache
            .document("```box\n2\n```", 10, &renderer)
            .lines
            .as_ptr(),
        first
    );
}

/// 基准：解析与缓存命中耗时对比。
///
/// 运行：`cargo test -p termframe --release --features markdown bench_markdown_cache -- --ignored --nocapture`。
#[test]
#[ignore]
fn bench_markdown_cache() {
    let markdown = "# 标题\n\n".to_string()
        + &"段落 paragraph with `code` and [link](x).\n\n- item\n- item 中文\n\n".repeat(50);
    let iterations = 500;
    let started = std::time::Instant::now();
    for _ in 0..iterations {
        std::hint::black_box(markdown_lines(&markdown, 80));
    }
    let parse = started.elapsed();
    let mut cache = MarkdownCache::default();
    let started = std::time::Instant::now();
    for _ in 0..iterations {
        std::hint::black_box(cache.lines(&markdown, 80).len());
    }
    let cached = started.elapsed();
    println!(
        "markdown {} bytes: parse {:.1} us, cached {:.1} us",
        markdown.len(),
        parse.as_secs_f64() * 1e6 / f64::from(iterations),
        cached.as_secs_f64() * 1e6 / f64::from(iterations)
    );
}

fn plain(lines: &[MarkdownLine]) -> Vec<&str> {
    lines.iter().map(|line| line.text.as_str()).collect()
}

/// 软换行是空格：段落按宽度重新按词折行，不在源码换行处断开；硬换行仍然换行。
#[test]
fn soft_breaks_join_paragraph_and_wrap_by_words() {
    let lines = markdown_lines("Tail latency dropped in every\nregion today.\n", 80);
    assert_eq!(
        plain(&lines),
        vec!["Tail latency dropped in every region today."]
    );
    let lines = markdown_lines("Tail latency dropped in every\nregion today.\n", 16);
    assert_eq!(
        plain(&lines),
        vec!["Tail latency", "dropped in every", "region today."]
    );
    let lines = markdown_lines("first  \nsecond\n", 80);
    assert_eq!(plain(&lines), vec!["first", "second"]);
}

/// 列表项折行时续行与标记后的文字对齐；超长单词按宽度硬断。
#[test]
fn list_items_wrap_with_hanging_indent() {
    let lines = markdown_lines("- alpha beta gamma delta\n", 14);
    assert_eq!(plain(&lines), vec!["• alpha beta", "  gamma delta"]);
    assert_eq!(wrap_words("abcdefghij", 4, 0), vec!["abcd", "efgh", "ij"]);
    assert_eq!(wrap_words("中文中文", 4, 0), vec!["中文", "中文"]);
}

/// GFM 任务列表：单格宽的 ☑ / ☐ 代替 `[x]` / `[ ]`。
#[test]
fn task_list_items_use_single_cell_check_glyphs() {
    use unicode_width::UnicodeWidthStr;
    let lines = markdown_lines("- [x] done\n- [ ] todo\n", 40);
    assert_eq!(plain(&lines), vec!["• ☑ done", "• ☐ todo"]);
    assert!(
        lines
            .iter()
            .all(|line| UnicodeWidthStr::width(line.text.as_str()) == 8)
    );
}

/// `- [x] 1. step` 是外层任务项、文字 `1. step`（GFM），不是空的 `•` 加嵌套的 `1. [x] step`。
#[test]
fn task_item_with_numbered_text_renders_on_one_line() {
    let lines = markdown_lines("- [x] 1. step\n- [ ] 2. two\n\n1. [x] done\n", 40);
    assert_eq!(
        plain(&lines),
        vec!["• ☑ 1. step", "• ☐ 2. two", "1. ☑ done"]
    );
}

/// 连续的「键: 值」短行（状态文件常见）保持分行；普通段落的软换行仍合并成空格。
#[test]
fn consecutive_field_lines_keep_their_breaks() {
    let state = "Phase: 3 of 5 (rendering)\nPlan: 1 of 2\nStatus: in progress\n";
    let lines = markdown_lines(state, 60);
    let body: Vec<&str> = lines.iter().map(|line| line.text.trim_end()).collect();
    assert_eq!(
        body,
        vec![
            "Phase: 3 of 5 (rendering)",
            "Plan: 1 of 2",
            "Status: in progress"
        ]
    );

    let prose = "Tail latency dropped in\nevery region: Asia-Pacific most.\n";
    let lines = markdown_lines(prose, 80);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0]
            .text
            .starts_with("Tail latency dropped in every region")
    );
}
