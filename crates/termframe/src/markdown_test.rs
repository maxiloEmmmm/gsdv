use super::*;

fn texts(lines: &[MarkdownLine]) -> Vec<(&str, LineKind)> {
    lines
        .iter()
        .map(|line| (line.text.as_str(), line.kind))
        .collect()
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
            ("• [x] done", LineKind::Body),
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
