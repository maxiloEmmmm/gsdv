//! `schema/options.schema.json` 与解析器同步：schema 里列出的每个类型名（布局、节点、边、combo、行为、插件）
//! 解析时都不报"不支持 / 不认识"。改了支持的范围就要同时改 schema（与 skill 的 `graphs.md`）。

use serde_json::{Value, json};

/// schema 里 `$defs.<name>` 的枚举。示例：`enum_of("nodeType")` -> `["circle", "rect", …]`。
fn enum_of(schema: &Value, name: &str) -> Vec<String> {
    schema["$defs"][name]["enum"]
        .as_array()
        .unwrap_or_else(|| panic!("$defs.{name}.enum"))
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

/// 解析一份 options，返回警告文字。
fn warnings(options: Value) -> Vec<String> {
    let parsed = g6::parse(&options.to_string()).expect("parses");
    parsed.warnings.iter().map(|w| w.message.clone()).collect()
}

/// 两个节点一条边的数据。
fn data() -> Value {
    json!({"nodes": [{"id": "a"}, {"id": "b"}], "edges": [{"source": "a", "target": "b"}]})
}

#[test]
fn every_schema_type_name_is_supported_by_the_parser() {
    let schema: Value = serde_json::from_str(g6::validate::SCHEMA).unwrap();
    let unsupported = |w: &[String]| {
        w.iter()
            .filter(|m| m.contains("not supported") || m.contains("unknown"))
            .cloned()
            .collect::<Vec<_>>()
    };
    let layouts = schema["$defs"]["layout"]["properties"]["type"]["enum"]
        .as_array()
        .unwrap()
        .clone();
    for ty in layouts {
        let w = warnings(json!({"data": data(), "layout": {"type": ty}}));
        assert!(unsupported(&w).is_empty(), "layout {ty}: {w:?}");
    }
    for ty in enum_of(&schema, "nodeType") {
        let w = warnings(json!({"data": data(), "node": {"type": ty}}));
        assert!(w.iter().all(|m| !m.contains("unknown")), "node {ty}: {w:?}");
    }
    for ty in enum_of(&schema, "edgeType") {
        let w = warnings(json!({"data": data(), "edge": {"type": ty}}));
        assert!(w.iter().all(|m| !m.contains("unknown")), "edge {ty}: {w:?}");
    }
    for ty in enum_of(&schema, "behaviorType") {
        let w = warnings(json!({"data": data(), "behaviors": [ty]}));
        assert!(unsupported(&w).is_empty(), "behavior {ty}: {w:?}");
    }
    for ty in enum_of(&schema, "pluginType") {
        let w = warnings(
            json!({"data": data(), "plugins": [{"type": ty, "members": ["a"], "title": "t"}]}),
        );
        assert!(unsupported(&w).is_empty(), "plugin {ty}: {w:?}");
    }
    // 反过来：不在 schema 里的插件会被报出来，并指向它在源码里的位置。
    let src = "{\n  \"data\": {\"nodes\": [{\"id\": \"a\"}]},\n  \"plugins\": [\"fisheye\"]\n}";
    let parsed = g6::parse(src).unwrap();
    let w = parsed
        .warnings
        .iter()
        .find(|w| w.message.contains("plugin `fisheye`"))
        .expect("fisheye warned");
    assert_eq!((w.line, w.col), (3, 15));
}

#[test]
fn every_schema_animation_stage_name_and_field_is_supported_by_the_parser() {
    let schema: Value = serde_json::from_str(g6::validate::SCHEMA).unwrap();
    let quiet = |options: Value, what: &str| {
        let w = warnings(options);
        let bad = |m: &String| {
            m.contains("unknown") || m.contains("not supported") || m.contains("not animated")
        };
        assert!(!w.iter().any(bad), "{what}: {w:?}");
    };
    let stages: Vec<String> = schema["$defs"]["elementAnimation"]["anyOf"][1]["properties"]
        .as_object()
        .expect("elementAnimation 的阶段表")
        .keys()
        .cloned()
        .collect();
    assert_eq!(stages.len(), 8);
    for stage in &stages {
        for name in enum_of(&schema, "animationName") {
            quiet(
                json!({"data": data(), "node": {"animation": {stage: name}}}),
                &format!("{stage}: {name}"),
            );
        }
    }
    for field in enum_of(&schema, "animationField") {
        quiet(
            json!({"data": data(), "edge": {"animation": {"update": [{"fields": [field], "shape": "key"}]}}}),
            &field,
        );
    }
    quiet(
        json!({
            "data": data(),
            "animation": {"duration": 300, "easing": "ease-out-cubic", "iterations": "Infinity", "direction": "alternate"},
            "edge": {"type": "ant-line", "style": {"flow": {"speed": -20, "dash": [4, 2]}}},
            "node": {"style": {"breathe": {"period": 800}, "ripple": {"rings": 3}}}
        }),
        "flow / breathe / ripple",
    );
}
