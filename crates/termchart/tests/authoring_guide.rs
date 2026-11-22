//! `docs/chart-authoring.md`（写给 LLM agent 的作图指南）里的每个 ```` ```chart ```` 例子都能用：
//! 通过 JSON Schema、prepare 无错，并且按 gsdv 预览的尺寸渲染出图元。

#[path = "../examples/support/specs.rs"]
mod specs;

use std::path::Path;

fn guide() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/chart-authoring.md");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读取 {}：{e}", path.display()))
}

#[test]
fn guide_has_at_least_twenty_chart_examples() {
    let blocks = specs::chart_blocks(&guide());
    assert!(blocks.len() >= 20, "只有 {} 个例子", blocks.len());
}

#[test]
fn every_guide_example_validates_and_renders_marks() {
    let validator = specs::validator();
    let mut failures = Vec::new();
    for block in specs::chart_blocks(&guide()) {
        let at = format!("docs/chart-authoring.md:{}", block.line);
        let value: serde_json::Value = match serde_json::from_str(&block.source) {
            Ok(v) => v,
            Err(e) => {
                failures.push(format!("{at}: JSON：{e}"));
                continue;
            }
        };
        let errors = specs::schema_errors(&validator, &value);
        if !errors.is_empty() {
            failures.push(format!("{at}: schema：{}", errors.join(" | ")));
        }
        // 窄的预览（分屏）和宽的预览都要画得出来。
        for columns in [60, 100] {
            let (w, h) = specs::gsdv_size(&value, columns);
            match specs::render(&block.source, w, h) {
                Ok(r) if r.elements == 0 => {
                    failures.push(format!("{at}: {w}×{h} 没有图元\n{}", r.plain));
                }
                Ok(_) => {}
                Err(e) => failures.push(format!("{at}: {e}")),
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn guide_examples_declare_a_height() {
    // 指南要求写 height：没写时 gsdv 用默认 16 行，大多数例子不需要那么高或需要更高。
    for block in specs::chart_blocks(&guide()) {
        let value: serde_json::Value = serde_json::from_str(&block.source).expect("JSON");
        assert!(
            value
                .get("height")
                .and_then(serde_json::Value::as_f64)
                .is_some(),
            "docs/chart-authoring.md:{} 没有 height",
            block.line
        );
    }
}

#[test]
fn guide_field_typo_is_a_warning_not_an_error() {
    // G2 把不是字段名的字符串当常量，所以 spec 合法；但多半是拼错了，validate / chart-check 报警告。
    let bad = r#"{"type": "interval", "data": [{"genre": "Sports", "sold": 275}], "encode": {"x": "genre", "y": "Sold"}}"#;
    let chart = termchart::Chart::from_json(bad).expect("合法 spec");
    let warnings = chart.warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].path, "$.encode.y");
    assert!(
        warnings[0].message.contains("是不是 \"sold\""),
        "{warnings:?}"
    );
}

#[test]
fn guide_mistake_table_examples_are_rejected() {
    // 指南"常见错误"里的写法确实会报错（防止文档与实现脱节）。
    let data = r#""data": [{"genre": "Sports", "sold": 275}]"#;
    for bad in [
        format!(r#"{{"type": "bar", {data}, "encode": {{"x": "genre", "y": "sold"}}}}"#),
        format!(
            r#"{{"type": "interval", {data}, "encode": {{"x": "genre", "y": "sold"}}, "transform": {{"type": "stackY"}}}}"#
        ),
        format!(
            r#"{{"type": "interval", {data}, "encode": {{"y": "sold", "color": "genre"}}, "coordinate": "theta"}}"#
        ),
        format!(r#"{{"type": "interval", {data}, "encoding": {{"x": "genre", "y": "sold"}}}}"#),
        format!(
            r#"{{"type": "interval", {data}, "encode": {{"x": "genre", "y": "sold"}}, "height": "200px"}}"#
        ),
        r#"{"type": "line", "data": "file.csv", "encode": {"x": "a", "y": "b"}}"#.to_string(),
    ] {
        let e = specs::render(&bad, 60, 12).err();
        let e = e.unwrap_or_else(|| panic!("应该报错：{bad}"));
        assert!(e.starts_with("$."), "错误要以 JSON 路径开头：{e}");
    }
}
