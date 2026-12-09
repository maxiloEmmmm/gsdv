use diagram::Diagram;
use diagram::diag::Diagnostic;
use diagram::network::Network;
use serde_json::{Value, json};
use vizshape::geom::LineKind;
use vizshape::motion::Flow;

/// 解析 options，返回模型与警告。
fn net(options: Value) -> (Network, Vec<Diagnostic>) {
    let p = crate::parse(&options.to_string()).expect("parses");
    let Diagram::Network(n) = p.diagram else {
        panic!("不是节点-边图")
    };
    (n, p.warnings)
}

/// 三个节点（带坐标）与给定的边。
fn data(edges: Value) -> Value {
    json!({
        "nodes": [
            {"id": "a", "style": {"x": 0, "y": 0}},
            {"id": "b", "style": {"x": 100, "y": 0}},
            {"id": "c", "style": {"x": 50, "y": 80}}
        ],
        "edges": edges
    })
}

/// 每条边的流动。
fn flows(options: Value) -> Vec<Option<Flow>> {
    let (n, w) = net(options);
    assert!(w.is_empty(), "{w:?}");
    n.edges.iter().map(|e| e.flow).collect()
}

#[test]
fn ant_line_is_a_dashed_line_flowing_from_source_to_target() {
    let (n, w) = net(json!({
        "data": data(json!([{"source": "a", "target": "b"}])),
        "edge": {"type": "ant-line"}
    }));
    assert!(w.is_empty(), "{w:?}");
    let e = &n.edges[0];
    assert_eq!(
        e.flow,
        Some(Flow {
            dash: [10.0, 10.0],
            speed: 40.0
        })
    );
    assert_eq!(e.stroke.kind, LineKind::Dotted);
    // 官方示例的写法：`lineDash` 给虚线。
    let f = flows(json!({
        "data": data(json!([{"source": "a", "target": "b"}])),
        "edge": {"type": "ant-line", "style": {"lineDash": [6, 4]}}
    }));
    assert_eq!(f[0].unwrap().dash, [6.0, 4.0]);
}

#[test]
fn flow_style_key_works_in_data_options_and_state_styles() {
    let f = flows(json!({
        "data": data(json!([
            {"source": "a", "target": "b", "style": {"flow": true}},
            {"source": "b", "target": "c", "style": {"flow": -25, "lineDash": 4}},
            {"source": "c", "target": "a", "states": ["busy"]},
            {"source": "a", "target": "c"}
        ])),
        "edge": {"state": {"busy": {"flow": {"speed": 80, "dash": [3, 1]}}}}
    }));
    assert_eq!(
        f[0],
        Some(Flow {
            dash: [10.0, 10.0],
            speed: 40.0
        })
    );
    assert_eq!(
        f[1],
        Some(Flow {
            dash: [4.0, 4.0],
            speed: -25.0
        })
    );
    assert_eq!(
        f[2],
        Some(Flow {
            dash: [3.0, 1.0],
            speed: 80.0
        })
    );
    assert_eq!(f[3], None);
    // 选项里的 `edge.style.flow` 作用于全部边，`false` 关掉 ant-line。
    let f = flows(json!({
        "data": data(json!([
            {"source": "a", "target": "b"},
            {"source": "b", "target": "c", "type": "ant-line", "style": {"flow": false}}
        ])),
        "edge": {"style": {"flow": {"expr": "d.source === 'a' ? 12 : false"}}}
    }));
    assert_eq!(f[0].map(|f| f.speed), Some(12.0));
    assert_eq!(f[1], None, "选项样式覆盖数据样式，b → c 也是 false");
}

#[test]
fn bad_flow_values_warn_at_the_style_key() {
    let src = r#"{
  "data": {"nodes": [{"id": "a", "style": {"x": 0, "y": 0}}, {"id": "b", "style": {"x": 9, "y": 0}}],
           "edges": [{"source": "a", "target": "b", "style": {"flow": "fast"}}]},
  "edge": {"style": {"flow": {"speed": 5, "rate": 1}}}
}"#;
    let p = crate::parse(src).unwrap();
    let rate = p
        .warnings
        .iter()
        .find(|w| w.message.contains("`flow.rate` is unknown"))
        .expect("rate 警告");
    assert_eq!((rate.line, rate.col), (4, 22));
    // 选项样式覆盖了数据里的 `"fast"`，所以只剩 `rate` 一条。
    assert_eq!(p.warnings.len(), 1, "{:?}", p.warnings);
    let (_, w) = net(json!({
        "data": data(json!([{"source": "a", "target": "b", "style": {"flow": "fast"}}]))
    }));
    assert!(
        w[0].message.contains("must be true, false, a speed"),
        "{w:?}"
    );
}
