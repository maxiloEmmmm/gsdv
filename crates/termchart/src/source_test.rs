use super::*;
use serde_json::json;

fn tmpdir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("termchart-source-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn origin(dir: &Path) -> Origin {
    Origin {
        file: dir.join("doc.md"),
        workspace: None,
    }
}

fn resolve_ok(source: &str, info: &str, origin: &Origin) -> Value {
    let r = resolve(source, &fence_attrs(info), Some(origin));
    serde_json::from_str(&r.result.unwrap()).unwrap()
}

fn resolve_err(source: &str, info: &str, origin: &Origin) -> String {
    resolve(source, &fence_attrs(info), Some(origin))
        .result
        .unwrap_err()
}

#[test]
fn fence_attrs_read_plain_and_quoted_file() {
    assert_eq!(fence_attrs("chart").file, None);
    assert_eq!(fence_attrs("chart json").file, None);
    assert_eq!(
        fence_attrs("chart file=a/b.json").file.as_deref(),
        Some("a/b.json")
    );
    assert_eq!(
        fence_attrs("chart  file=\"my charts/a.json\" x=1")
            .file
            .as_deref(),
        Some("my charts/a.json")
    );
    assert_eq!(
        fence_attrs("chart file='c.js'").file.as_deref(),
        Some("c.js")
    );
    assert_eq!(fence_attrs("chart file=").file, None);
}

#[test]
fn inline_spec_without_references_is_returned_unchanged() {
    let source = "{\"type\": \"line\", \"title\": \"fetch\"}\n";
    let r = resolve(source, &FenceAttrs::default(), None);
    assert_eq!(r.result.unwrap(), source);
    assert!(r.deps.is_empty());
    // 内容里有 "fetch" 字样但不是 fetch 节点：也原样返回（不需要 Markdown 文件）。
    let source = "{\"type\": \"line\", \"note\": \"\\\"fetch\\\"\"}";
    assert_eq!(
        resolve(source, &FenceAttrs::default(), None)
            .result
            .unwrap(),
        source
    );
}

#[test]
fn object_literal_accepts_json5_and_module_wrappers() {
    let text = r#"
        // latency chart
        export default {
          type: 'line', /* block */ height: 0x10,
          data: [{x: 1, y: .5,}, {x: +2, y: 3.,},],
          'quoted-key': `multi
line`,
          encode: {x: "x", y: "y"},
        };
    "#;
    let value = parse_object_literal(text).unwrap();
    assert_eq!(value["type"], "line");
    assert_eq!(value["height"], 16);
    assert_eq!(value["data"][0]["y"], 0.5);
    assert_eq!(value["data"][1]["x"], 2);
    assert_eq!(value["quoted-key"], "multi\nline");
    let cjs = parse_object_literal("module.exports = {a: [1, 2]};").unwrap();
    assert_eq!(cjs, json!({"a": [1, 2]}));
    assert_eq!(
        parse_object_literal("{a: null, b: undefined}").unwrap(),
        json!({"a": null, "b": null})
    );
}

#[test]
fn object_literal_rejects_functions_and_code() {
    for (text, needle) in [
        (
            "export default {callback: (d) => d.y > 0}",
            "functions are not supported",
        ),
        (
            "export default {callback: d => d.y}",
            "functions are not supported",
        ),
        (
            "export default {f: function (d) { return d }}",
            "functions are not supported",
        ),
        (
            "export default {formatter(v) { return v }}",
            "functions are not supported",
        ),
        ("export default {data: rows}", "`rows` is code"),
        ("export default {t: new Date()}", "`new` is code"),
        (
            "const a = 1; export default {}",
            "expected an object literal",
        ),
        (
            "export default {a: 1}; console.log(1)",
            "unexpected code after",
        ),
        ("export default {...base}", "spread"),
        ("export default {a: `x${y}`}", "template interpolation"),
        ("{a: 1", "expected"),
    ] {
        let error = parse_object_literal(text).unwrap_err();
        assert!(error.contains(needle), "{text}: {error}");
    }
    assert!(
        parse_object_literal("{\n  a: d => 1}")
            .unwrap_err()
            .starts_with("line 2")
    );
}

#[test]
fn merge_overrides_objects_deeply_and_replaces_arrays() {
    let mut base = json!({"type": "line", "scale": {"y": {"nice": true, "domain": [0, 1]}}, "children": [1, 2]});
    merge(
        &mut base,
        json!({"title": "T", "scale": {"y": {"domain": [0, 5]}}, "children": [3]}),
    );
    assert_eq!(
        base,
        json!({"type": "line", "title": "T", "scale": {"y": {"nice": true, "domain": [0, 5]}}, "children": [3]})
    );
}

#[test]
fn file_reference_merges_body_and_fetches_data_relative_to_spec() {
    let dir = tmpdir("merge");
    std::fs::create_dir_all(dir.join("charts/data")).unwrap();
    std::fs::write(
        dir.join("charts/lat.json5"),
        "export default {type: 'line', height: 200, title: 'base', data: {type: 'fetch', value: 'data/lat.csv', transform: [{type: 'filter', callback: 'd.ms > 1'}]}, encode: {x: 'day', y: 'ms'}}",
    )
    .unwrap();
    std::fs::write(
        dir.join("charts/data/lat.csv"),
        "day,ms,ok,note\n2024-01-01,1.5,true,\"a, b\"\n2024-01-02,,false,x\r\n",
    )
    .unwrap();
    let o = origin(&dir);
    let spec = resolve_ok(
        "{\"title\": \"override\"}",
        "chart file=charts/lat.json5",
        &o,
    );
    assert_eq!(spec["title"], "override");
    assert_eq!(spec["height"], 200);
    assert_eq!(spec["data"]["type"], "inline");
    assert_eq!(spec["data"]["transform"][0]["type"], "filter");
    assert_eq!(
        spec["data"]["value"],
        json!([
            {"day": "2024-01-01", "ms": 1.5, "ok": true, "note": "a, b"},
            {"day": "2024-01-02", "ms": null, "ok": false, "note": "x"}
        ])
    );
    let r = resolve("", &fence_attrs("chart file=charts/lat.json5"), Some(&o));
    assert_eq!(r.deps.len(), 2);
    assert!(r.deps.iter().all(|d| d.stamp.is_some()));
}

#[test]
fn body_data_override_is_relative_to_markdown() {
    let dir = tmpdir("override-data");
    std::fs::create_dir_all(dir.join("charts")).unwrap();
    std::fs::write(
        dir.join("charts/c.json"),
        r#"{"type": "line", "data": {"type": "fetch", "value": "a.csv"}}"#,
    )
    .unwrap();
    std::fs::write(dir.join("charts/a.csv"), "x\n1\n").unwrap();
    std::fs::write(dir.join("b.csv"), "x\n2\n").unwrap();
    let o = origin(&dir);
    let spec = resolve_ok("", "chart file=charts/c.json", &o);
    assert_eq!(spec["data"]["value"], json!([{"x": 1}]));
    let spec = resolve_ok(
        r#"{"data": {"value": "b.csv"}}"#,
        "chart file=charts/c.json",
        &o,
    );
    assert_eq!(spec["data"]["value"], json!([{"x": 2}]));
}

#[test]
fn inline_fetch_is_relative_to_markdown_and_supports_options() {
    let dir = tmpdir("inline");
    std::fs::write(dir.join("a.txt"), "x;y\n1;2\n3;4\n").unwrap();
    std::fs::write(dir.join("b.json"), "[{\"x\": 1}]").unwrap();
    let o = origin(&dir);
    let spec = resolve_ok(
        r#"{"type": "line", "data": {"type": "fetch", "value": "a.txt", "format": "csv", "delimiter": ";", "autoType": false}}"#,
        "chart",
        &o,
    );
    assert_eq!(
        spec["data"]["value"],
        json!([{"x": "1", "y": "2"}, {"x": "3", "y": "4"}])
    );
    let spec = resolve_ok(
        r#"{"type": "view", "children": [{"type": "line", "data": {"type": "fetch", "value": "b.json"}}]}"#,
        "chart",
        &o,
    );
    assert_eq!(spec["children"][0]["data"]["value"], json!([{"x": 1}]));
    let error = resolve_err(
        r#"{"data": {"type": "fetch", "value": "a.txt"}}"#,
        "chart",
        &o,
    );
    assert!(error.contains("cannot infer the data format"), "{error}");
}

#[test]
fn errors_name_the_file_and_reason() {
    let dir = tmpdir("errors");
    std::fs::write(dir.join("bad.json"), "{\"type\": ").unwrap();
    let o = origin(&dir);
    let e = resolve_err("", "chart file=missing.json", &o);
    assert_eq!(e, "missing.json: file not found");
    // 缺失的文件也观察：创建后能自动刷新。
    let r = resolve("", &fence_attrs("chart file=missing.json"), Some(&o));
    assert_eq!(
        r.deps,
        vec![Dep {
            path: dir.join("missing.json"),
            stamp: None
        }]
    );
    let e = resolve_err("", "chart file=bad.json", &o);
    assert!(e.starts_with("bad.json: invalid JSON"), "{e}");
    let e = resolve_err("", "chart file=https://example.com/a.json", &o);
    assert!(e.contains("remote data is not supported"), "{e}");
    let e = resolve_err(
        r#"{"data": {"type": "fetch", "value": "http://x/a.csv"}}"#,
        "chart",
        &o,
    );
    assert!(e.contains("remote data is not supported"), "{e}");
    let e = resolve_err("{", "chart file=bad.json", &o);
    assert!(e.contains("block body"), "{e}");
    let e = resolve("", &fence_attrs("chart file=a.json"), None)
        .result
        .unwrap_err();
    assert!(e.contains("Live Panel"), "{e}");
}

#[test]
fn paths_outside_the_root_are_rejected() {
    let dir = tmpdir("escape");
    let inner = dir.join("ws/docs");
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::write(dir.join("secret.json"), "{}").unwrap();
    std::fs::write(dir.join("ws/shared.json"), "{\"type\": \"line\"}").unwrap();
    let doc = Origin {
        file: inner.join("doc.md"),
        workspace: None,
    };
    for info in [
        "chart file=../../secret.json".to_string(),
        format!("chart file={}", dir.join("secret.json").display()),
        "chart file=../shared.json".to_string(),
        // 根目录外不存在的文件：同样报越界，不泄露存在与否。
        "chart file=../../nope.json".to_string(),
    ] {
        let e = resolve_err("", &info, &doc);
        assert!(e.contains("outside the allowed directory"), "{info}: {e}");
    }
    // 工作区根内的上级目录可以。
    let ws = Origin {
        file: inner.join("doc.md"),
        workspace: Some(dir.join("ws")),
    };
    assert_eq!(
        resolve_ok("", "chart file=../shared.json", &ws)["type"],
        "line"
    );
    assert!(resolve_err("", "chart file=../../secret.json", &ws).contains("outside"));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("secret.json"), inner.join("link.json")).unwrap();
        let e = resolve_err("", "chart file=link.json", &ws);
        assert!(e.contains("outside the allowed directory"), "{e}");
        let e = resolve_err(
            r#"{"data": {"type": "fetch", "value": "link.json"}}"#,
            "chart",
            &ws,
        );
        assert!(e.contains("outside the allowed directory"), "{e}");
    }
}

#[test]
fn size_caps_apply_to_spec_files() {
    let dir = tmpdir("size");
    let big = format!("{{\"title\": \"{}\"}}", "x".repeat(MAX_SPEC_BYTES as usize));
    std::fs::write(dir.join("big.json"), big).unwrap();
    let e = resolve_err("", "chart file=big.json", &origin(&dir));
    assert!(e.contains("larger than the 2 MiB limit"), "{e}");
    let e = read_bounded(&dir.join("big.json"), 10, "big.json", "data file").unwrap_err();
    assert!(e.contains("larger than"), "{e}");
}

#[cfg(unix)]
#[test]
fn device_files_and_fifos_are_not_read() {
    let e = read_bounded(Path::new("/dev/zero"), 1024, "/dev/zero", "data file").unwrap_err();
    assert!(e.contains("not a regular file"), "{e}");
    let dir = tmpdir("fifo");
    let fifo = dir.join("pipe.csv");
    let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o644) }, 0);
    let e = resolve_err(
        r#"{"data": {"type": "fetch", "value": "pipe.csv"}}"#,
        "chart",
        &origin(&dir),
    );
    assert!(e.contains("not a regular file"), "{e}");
}

#[test]
fn deps_changed_detects_edits_and_creation() {
    let dir = tmpdir("deps");
    std::fs::write(dir.join("a.json"), "{}").unwrap();
    let r = resolve("", &fence_attrs("chart file=a.json"), Some(&origin(&dir)));
    assert!(!deps_changed(&r.deps));
    std::fs::write(dir.join("a.json"), "{\"type\": \"line\"}").unwrap();
    assert!(deps_changed(&r.deps));
    let r = resolve("", &fence_attrs("chart file=new.json"), Some(&origin(&dir)));
    assert!(!deps_changed(&r.deps));
    std::fs::write(dir.join("new.json"), "{}").unwrap();
    assert!(deps_changed(&r.deps));
}

#[test]
fn csv_auto_type_follows_d3_rules() {
    assert_eq!(
        csv_to_json("a,b,c,d\n1,-2.5e1,0x1F, x \n", ',', true),
        r#"[{"a":1,"b":-25,"c":31,"d":" x "}]"#
    );
    assert_eq!(csv_to_json("", ',', true), "[]");
    assert_eq!(
        csv_to_json("a\n\"q\"\"x\"\n", ',', true),
        r#"[{"a":"q\"x"}]"#
    );
}
