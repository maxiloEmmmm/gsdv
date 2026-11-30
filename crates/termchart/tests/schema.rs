//! JSON Schema（`schema/spec.schema.json`）与实现不漂移：
//! - schema 里的名字表（mark、变换、聚合、比例尺、坐标系、主题、terminal 选项）与 mark 注册表、
//!   `termchart::check` 的名字表一致，且这些名字实现都认；
//! - 语料（文档里的 ```` ```chart ```` 块、recipes 的 spec、G2 官方示例的转换结果）都通过校验；
//! - 常见错误写法被 schema 拒绝。

#[path = "../examples/support/specs.rs"]
mod specs;

use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use termchart::check;

fn schema() -> Value {
    serde_json::from_str(specs::SCHEMA).expect("schema JSON")
}

fn def<'a>(schema: &'a Value, name: &str) -> &'a Value {
    &schema["$defs"][name]
}

fn strings(v: &Value) -> BTreeSet<String> {
    v.as_array()
        .unwrap_or_else(|| panic!("期望数组：{v}"))
        .iter()
        .map(|s| s.as_str().expect("字符串").to_string())
        .collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| s.to_string()).collect()
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn schema_is_a_valid_draft_2020_12_schema() {
    let schema = schema();
    assert!(jsonschema::meta::is_valid(&schema));
    specs::validator();
}

#[test]
fn schema_mark_types_match_registry_and_compositions() {
    let schema = schema();
    let listed = strings(&def(&schema, "nodeType")["enum"]);
    let mut expected: BTreeSet<String> = termchart::mark::Registry::default()
        .names()
        .iter()
        // geoView 内部用的投影 mark，不是用户写的类型。
        .filter(|n| !n.ends_with("Mark"))
        .map(|n| n.to_string())
        .collect();
    expected.extend(set(check::COMPOSITIONS));
    assert_eq!(listed, expected);
}

#[test]
fn schema_name_tables_match_check_module() {
    let schema = schema();
    let mut transforms = set(check::MARK_TRANSFORMS);
    transforms.extend(set(check::INFERENCE_TRANSFORMS));
    assert_eq!(
        strings(&def(&schema, "markTransformName")["enum"]),
        transforms
    );
    assert_eq!(
        strings(&def(&schema, "dataTransform")["properties"]["type"]["enum"]),
        set(check::DATA_TRANSFORMS)
    );
    assert_eq!(
        strings(&def(&schema, "reducer")["enum"]),
        set(check::REDUCERS)
    );
    assert_eq!(
        strings(&def(&schema, "scale")["properties"]["type"]["enum"]),
        set(check::SCALE_TYPES)
    );
    assert_eq!(
        strings(&def(&schema, "themeName")["enum"]),
        set(check::THEMES)
    );
    assert_eq!(
        strings(&def(&schema, "scale")["properties"]["interpolate"]["anyOf"][0]["enum"]),
        set(check::COLOR_INTERPOLATORS)
    );
    let terminal = &def(&schema, "terminal")["properties"];
    assert_eq!(
        terminal
            .as_object()
            .expect("terminal.properties")
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>(),
        set(check::TERMINAL_KEYS)
    );
    assert_eq!(
        strings(&terminal["resolution"]["enum"]),
        set(check::RESOLUTIONS)
    );
    let interactions: BTreeSet<String> = def(&schema, "interaction")["anyOf"][2]["properties"]
        .as_object()
        .expect("interaction.properties")
        .keys()
        .cloned()
        .collect();
    assert_eq!(interactions, set(check::INTERACTIONS));
    assert_eq!(
        strings(&def(&schema, "animation")["anyOf"][2]["properties"]["type"]["examples"]),
        set(check::ENTER_ANIMATIONS)
    );
    // 坐标系：check 的名字 + geo 投影名（实现都认）。
    let coords = strings(&def(&schema, "coordinate")["properties"]["type"]["anyOf"][0]["enum"]);
    for c in &coords {
        assert!(
            check::COORDINATES.contains(&c.as_str())
                || termchart::geo::projection::named(c).is_some(),
            "{c} 既不是坐标系也不是投影"
        );
    }
    assert!(set(check::COORDINATES).is_subset(&coords));
}

#[test]
fn every_listed_name_is_understood_by_the_implementation() {
    use termchart::Chart;
    let data = r#"[{"a": "x", "b": 1, "c": 2}, {"a": "y", "b": 3, "c": 4}]"#;
    for t in check::MARK_TRANSFORMS {
        let spec = format!(
            r#"{{"type": "interval", "data": {data}, "encode": {{"x": "a", "y": "b"}}, "transform": [{{"type": "{t}"}}]}}"#
        );
        if let Err(e) = Chart::from_json(&spec) {
            assert!(!e.message.contains("未知的变换"), "{t}: {e}");
        }
    }
    for t in check::DATA_TRANSFORMS {
        let spec = format!(
            r#"{{"type": "interval", "data": {{"value": {data}, "transform": [{{"type": "{t}"}}]}}, "encode": {{"x": "a", "y": "b"}}}}"#
        );
        if let Err(e) = Chart::from_json(&spec) {
            // feature / mesh 只在 geoView 里有意义，在普通 mark 里由 geo 模块报错。
            assert!(
                !e.message.contains("未知的数据变换") || matches!(*t, "feature" | "mesh"),
                "{t}: {e}"
            );
        }
    }
    for s in check::SCALE_TYPES {
        assert!(termchart::scale::Kind::parse(s).is_some(), "scale {s}");
    }
    for r in check::RESOLUTIONS {
        assert!(
            termchart::canvas::Resolution::parse(r).is_some(),
            "resolution {r}"
        );
    }
    for name in check::COLOR_INTERPOLATORS {
        assert!(
            termchart::color::Interp::parse(name).is_some(),
            "插值 {name} 不认识"
        );
    }
    for name in check::GROUP_TRANSFORMS {
        assert!(
            termchart::scale::group_transform(&termchart::Opt::from(*name)).is_some(),
            "组变换 {name} 不认识"
        );
    }
    for name in check::TICK_METHODS {
        assert!(
            termchart::scale::tick_method(&termchart::Opt::from(*name)).is_some(),
            "刻度方法 {name} 不认识"
        );
    }
    for t in check::THEMES {
        assert!(termchart::Theme::by_name(t).is_some(), "theme {t}");
    }
    for r in check::REDUCERS {
        let v = termchart::transform::reduce(r, &[1.0, 2.0, 4.0]);
        assert!(v.is_finite(), "reducer {r}");
    }
}

/// 仓库里的语料：文档的 ```` ```chart ```` 块（能解析成 JSON 的）与 recipes 的 json 块。
fn repo_corpus() -> Vec<(String, Value)> {
    let root = repo_root();
    let mut out = Vec::new();
    for (file, lang) in [
        ("docs/charts.md", "chart"),
        ("docs/chart-authoring.md", "chart"),
        ("docs/chart-authoring.md", "json"),
        ("crates/termchart/docs/recipes.md", "json"),
    ] {
        let path = root.join(file);
        let Ok(text) = std::fs::read_to_string(&path) else {
            panic!("读取 {}", path.display());
        };
        for b in specs::fenced_blocks(&text, lang) {
            // docs/charts.md 故意放了一个不合法的 JSON 演示错误显示。
            if let Ok(v) = serde_json::from_str::<Value>(&b.source) {
                out.push((format!("{file}:{}", b.line), v));
            }
        }
    }
    out
}

#[test]
fn schema_accepts_every_spec_in_repo_docs() {
    let validator = specs::validator();
    let corpus = repo_corpus();
    assert!(corpus.len() >= 25, "语料太少：{}", corpus.len());
    let failures: Vec<String> = corpus
        .iter()
        .filter_map(|(name, v)| {
            let errors = specs::schema_errors(&validator, v);
            (!errors.is_empty()).then(|| format!("{name}: {}", errors.join(" | ")))
        })
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// G2 官方示例里 schema 有意拒绝的（termchart 也不支持或不是图表 spec）。
const G2_EXPECTED_FAILURES: &[(&str, &str)] = &[
    (
        "geo__geo__hexjson-usa",
        "hexgird / hexbin 数据变换（d3-hexjson）未实现",
    ),
    (
        "intelligent__auto__auto-interval",
        "AVA auto 扩展：没有 type",
    ),
    ("intelligent__auto__auto-line", "AVA auto 扩展：没有 type"),
    ("intelligent__auto__auto-pie", "AVA auto 扩展：没有 type"),
    (
        "intelligent__auto__auto-scatter",
        "AVA auto 扩展：没有 type",
    ),
    (
        "intelligent__insight__category-outlier",
        "AVA insight 扩展 mark",
    ),
    (
        "intelligent__insight__change-point",
        "AVA insight 扩展 mark",
    ),
    ("intelligent__insight__insight", "AVA insight 扩展 mark"),
    (
        "intelligent__insight__low-variance",
        "AVA insight 扩展 mark",
    ),
    (
        "intelligent__insight__time-series-outlier",
        "AVA insight 扩展 mark",
    ),
    ("intelligent__insight__trend", "AVA insight 扩展 mark"),
];

#[test]
fn schema_accepts_converted_g2_examples() {
    // 语料不进 git，由 tools/g2-examples/regen.sh 生成到 $GSDV_G2_WORK（默认 ~/.cache/gsdv-work/g2）；
    // TERMCHART_G2_RESOLVED 可直接指定目录。没有时跳过（CI 不带这个约 40MB 的目录）。
    let dir = std::env::var("TERMCHART_G2_RESOLVED")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let work = std::env::var("GSDV_G2_WORK")
                .map(PathBuf::from)
                .unwrap_or_else(|_| {
                    PathBuf::from(std::env::var("HOME").unwrap_or_default())
                        .join(".cache/gsdv-work/g2")
                });
            work.join("harness/resolved")
        });
    let Ok(entries) = std::fs::read_dir(&dir) else {
        eprintln!(
            "跳过：没有 {}（运行 crates/termchart/tools/g2-examples/regen.sh 生成）",
            dir.display()
        );
        return;
    };
    let validator = specs::validator();
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    let mut unexpected = Vec::new();
    let mut failed = 0;
    for path in &files {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let errors = specs::schema_errors(&validator, &v);
        let expected = G2_EXPECTED_FAILURES.iter().any(|(n, _)| *n == name);
        if !errors.is_empty() {
            failed += 1;
        }
        match (errors.is_empty(), expected) {
            (false, false) => unexpected.push(format!("{name}: {}", errors.join(" | "))),
            // 转换工具现在会展开 AVA 复合 mark、执行注册的数据变换：新转换出来的这些示例能通过，
            // 旧的转换结果仍然失败。两种都接受。
            (true, true) => {}
            _ => {}
        }
    }
    eprintln!(
        "G2 示例：{} 个，通过 {}，预期失败 {failed}",
        files.len(),
        files.len() - failed
    );
    assert!(unexpected.is_empty(), "{unexpected:#?}");
}

#[test]
fn schema_rejects_common_authoring_mistakes() {
    let validator = specs::validator();
    let base = r#""data": [{"a": "x", "b": 1}]"#;
    for bad in [
        format!(r#"{{"type": "bars", {base}, "encode": {{"x": "a", "y": "b"}}}}"#),
        format!(r#"{{"type": "interval", {base}, "encoding": {{"x": "a", "y": "b"}}}}"#),
        format!(
            r#"{{"type": "interval", {base}, "encode": {{"x": "a", "y": "b"}}, "transform": {{"type": "stackY"}}}}"#
        ),
        format!(
            r#"{{"type": "interval", {base}, "encode": {{"x": "a", "y": "b"}}, "transform": [{{"type": "stack"}}]}}"#
        ),
        format!(
            r#"{{"type": "interval", {base}, "encode": {{"x": "a", "y": "b"}}, "coordinate": "theta"}}"#
        ),
        format!(
            r#"{{"type": "interval", {base}, "encode": {{"x": "a", "y": "b"}}, "terminal": {{"resolutoin": "braille"}}}}"#
        ),
        format!(
            r#"{{"type": "interval", {base}, "encode": {{"x": "a", "y": {{"field": "b", "type": "quantitative"}}}}}}"#
        ),
        format!(
            r#"{{"type": "interval", {base}, "encode": {{"x": "a", "y": "b"}}, "transform": [{{"type": "groupX", "y": "total"}}]}}"#
        ),
        r#"{"type": "line", "data": {"values": [{"a": 1}]}, "encode": {"x": "a", "y": "a"}}"#
            .to_string(),
    ] {
        let v: Value = serde_json::from_str(&bad).expect(&bad);
        assert!(
            !specs::schema_errors(&validator, &v).is_empty(),
            "schema 应该拒绝：{bad}"
        );
        // 同样的错误 termchart 的 prepare 也会报（带路径与建议）。
        assert!(
            termchart::Chart::from_json(&bad).is_err(),
            "prepare 应该拒绝：{bad}"
        );
    }
}
