use super::*;

const BAR: &str = r#"{"type": "interval", "height": 160,
  "data": [{"genre": "Sports", "sold": 275}, {"genre": "Strategy", "sold": 115}],
  "encode": {"x": "genre", "y": "sold"}}"#;

#[test]
fn chart_sources_report_first_content_line_and_skip_other_fences() {
    let markdown = format!(
        "# Plan\n\n```json\n{{\"type\": \"interval\"}}\n```\n\n```chart\n{BAR}\n```\n\n~~~Chart json\n{{}}\n~~~\n"
    );
    let blocks = chart_sources(&markdown);
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].line, 8);
    assert!(blocks[0].source.starts_with("{\"type\": \"interval\""));
    assert_eq!(blocks[1].line, 14, "BAR spans three lines");
    assert_eq!(blocks[1].source, "{}\n");
}

#[test]
fn check_source_renders_valid_spec_at_preview_size() {
    match check_source(BAR, 1, 60) {
        Verdict::Ok {
            kind,
            elements,
            width,
            height,
            preview,
            warnings,
        } => {
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(kind, "interval");
            assert_eq!(elements, 2);
            assert_eq!((width, height), (60, 10), "height 160px = 10 rows");
            assert!(preview.contains("Sports"), "{preview}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn check_source_maps_json_syntax_errors_to_file_lines() {
    let source = "{\"type\": \"line\",\n \"data\": [1, 2],\n}";
    match check_source(source, 20, 60) {
        Verdict::Error(message) => {
            assert!(message.contains("文件第 22 行"), "{message}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn check_source_reports_spec_errors_with_json_path_and_suggestion() {
    let source =
        r#"{"type": "bars", "data": [{"a": "x", "b": 1}], "encode": {"x": "a", "y": "b"}}"#;
    match check_source(source, 1, 60) {
        Verdict::Error(message) => {
            assert!(message.starts_with("$.type"), "{message}");
            assert!(message.contains("\"interval\""), "{message}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn check_source_warns_when_nothing_is_drawn() {
    let source = r#"{"type": "interval", "data": [{"a": "x", "b": 1}],
        "encode": {"x": "a", "y": "b"}, "transform": [{"type": "filter", "expr": "d.b > 5"}]}"#;
    assert!(matches!(check_source(source, 1, 60), Verdict::Empty { .. }));
}

#[test]
fn report_exits_with_error_code_when_any_block_fails() {
    let dir = std::env::temp_dir().join(format!(
        "gsdv-chart-check-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("good.md");
    let bad = dir.join("bad.md");
    std::fs::write(&good, format!("```chart\n{BAR}\n```\n")).unwrap();
    std::fs::write(
        &bad,
        "text\n\n```chart\n{\"type\": \"interval\", \"data\": [{\"a\": 1}], \"encode\": {\"x\": \"a\", \"y\": \"A\"}}\n```\n",
    )
    .unwrap();
    let mut out = String::new();
    let good_path = good.display().to_string();
    assert_eq!(
        report(
            std::slice::from_ref(&good_path),
            false,
            false,
            false,
            60,
            &mut out
        ),
        0
    );
    assert!(
        out.contains(&format!("✓ {good_path}:2 (chart #1)")),
        "{out}"
    );
    // 字段名大小写写错：G2 当常量，spec 合法——默认只警告（退出码 0），`--strict` 时算失败。
    let mut out = String::new();
    let bad_path = bad.display().to_string();
    assert_eq!(
        report(
            std::slice::from_ref(&bad_path),
            false,
            false,
            false,
            60,
            &mut out
        ),
        0
    );
    assert!(out.contains(&format!("! {bad_path}:4 (chart #1)")), "{out}");
    assert!(out.contains("$.encode.y"), "{out}");
    let mut out = String::new();
    assert_eq!(
        report(
            std::slice::from_ref(&bad_path),
            false,
            false,
            true,
            60,
            &mut out
        ),
        1
    );
    let invalid = dir.join("invalid.md");
    std::fs::write(&invalid, "```chart\n{\"type\": \"bars\"}\n```\n").unwrap();
    let invalid_path = invalid.display().to_string();
    let mut out = String::new();
    assert_eq!(
        report(
            std::slice::from_ref(&invalid_path),
            false,
            false,
            false,
            60,
            &mut out
        ),
        1
    );
    assert!(
        out.contains(&format!("✗ {invalid_path}:2 (chart #1)")),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn check_block_resolves_file_references_relative_to_the_markdown() {
    let dir = std::env::temp_dir().join(format!("gsdv-chart-check-ref-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bar.json"), BAR).unwrap();
    let origin = termchart::source::Origin::for_cli(&dir.join("doc.md"));
    let block = |info: &str, source: &str| ChartSource {
        line: 3,
        info: info.to_string(),
        source: source.to_string(),
    };
    assert!(matches!(
        check_block(&block("chart file=bar.json", ""), Some(&origin), 60),
        Verdict::Ok { elements: 2, .. }
    ));
    match check_block(&block("chart file=nope.json", ""), Some(&origin), 60) {
        Verdict::Error(message) => assert_eq!(message, "nope.json: file not found"),
        other => panic!("{other:?}"),
    }
    // 块内容的语法错误仍按文件行号报告。
    match check_block(
        &block("chart file=bar.json", "{\n  \"title\": }"),
        Some(&origin),
        60,
    ) {
        Verdict::Error(message) => assert!(message.contains("第 4 行"), "{message}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn report_checks_mermaid_blocks_errors_and_warnings() {
    let dir = std::env::temp_dir().join(format!(
        "gsdv-chart-check-mermaid-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = dir.join("doc.md");
    std::fs::write(
        &doc,
        "# t\n\n```mermaid\nflowchart LR\n  A --> B\n```\n\n```mermaid\nflowchart LR\n  A --> B\n  click A callback\n```\n",
    )
    .unwrap();
    let path = doc.display().to_string();
    let mut out = String::new();
    assert_eq!(
        report(
            std::slice::from_ref(&path),
            false,
            false,
            false,
            60,
            &mut out
        ),
        0
    );
    assert!(
        out.contains(&format!("✓ {path}:3 (mermaid flowchart)")),
        "{out}"
    );
    assert!(
        out.contains(&format!("! {path}:8 (mermaid flowchart)")),
        "{out}"
    );
    // `--strict`：警告（不支持的写法）也算失败。
    let mut out = String::new();
    assert_eq!(
        report(
            std::slice::from_ref(&path),
            false,
            false,
            true,
            60,
            &mut out
        ),
        1
    );
    let bad = dir.join("bad.md");
    std::fs::write(&bad, "```mermaid\nflowchart LR\n  A[x --> B\n```\n").unwrap();
    let path = bad.display().to_string();
    let mut out = String::new();
    assert_eq!(
        report(
            std::slice::from_ref(&path),
            false,
            false,
            false,
            60,
            &mut out
        ),
        1
    );
    // 行号是文件里的行（围栏下一行起算）。
    assert!(out.contains("line 3, column 4"), "{out}");
    assert!(out.contains(&format!("{path}:1 (mermaid)")), "{out}");
    let _ = std::fs::remove_dir_all(dir);
}

/// 画板：好的打勾，画不出的部分是警告（`--strict` 算失败），坏的指出文件里的行号；`.svg` 文件同样检查。
#[test]
fn report_checks_drawing_boards_in_documents_and_files() {
    let dir = std::env::temp_dir().join(format!("gsdv-chart-check-svg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (doc, file) = (dir.join("doc.md"), dir.join("plan.svg"));
    let good = "<svg viewBox=\"0 0 9 9\"><rect width=\"9\" height=\"9\"/></svg>";
    std::fs::write(&file, good).unwrap();
    std::fs::write(
        &doc,
        format!(
            "# t\n\n```svg\n{good}\n```\n\n```svg\n<svg viewBox=\"0 0 9 9\"><foreignObject/></svg>\n```\n\n```svg\n<svg viewBox=\"0 0 9 9\">\n<g></svg>\n```\n"
        ),
    )
    .unwrap();
    let (doc, file) = (doc.display().to_string(), file.display().to_string());
    let check = |path: &String, strict| {
        let mut out = String::new();
        let paths = std::slice::from_ref(path);
        (report(paths, false, strict, false, 60, &mut out), out)
    };
    let (code, out) = check(&doc, false);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains(&format!("✓ {doc}:3")), "{out}");
    assert!(out.contains(&format!("! {doc}:7")), "{out}");
    assert!(out.contains(&format!("✗ {doc}:11")), "{out}");
    assert!(out.contains("13"), "the line in the file: {out}");
    assert_eq!(check(&file, true).0, 0);
    let _ = std::fs::remove_dir_all(dir);
}
