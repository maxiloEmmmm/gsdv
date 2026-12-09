use diagram::Diagram;
use diagram::diag::Diagnostic;
use diagram::network::Network;
use serde_json::{Value, json};
use vizshape::motion::{Ease, EaseMode, Fields, Motion, Part, Penner, Stage, Timing};

/// 解析 options，返回模型与警告。
fn net(options: Value) -> (Network, Vec<Diagnostic>) {
    net_src(&options.to_string())
}

/// 解析源码，返回模型与警告。
fn net_src(src: &str) -> (Network, Vec<Diagnostic>) {
    let p = crate::parse(src).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let Diagram::Network(n) = p.diagram else {
        panic!("不是节点-边图")
    };
    (n, p.warnings)
}

/// 两个节点一条边（带坐标，没有布局警告）。
fn data() -> Value {
    json!({
        "nodes": [{"id": "a", "style": {"x": 0, "y": 0}}, {"id": "b", "style": {"x": 100, "y": 0}}],
        "edges": [{"source": "a", "target": "b"}]
    })
}

/// 解析出的过渡配置（必须开着）。
fn motion(options: Value) -> Motion {
    let (n, w) = net(options);
    assert!(w.is_empty(), "{w:?}");
    n.motion.as_deref().expect("过渡开着").clone()
}

#[test]
fn no_animation_option_uses_the_g6_theme_defaults() {
    let m = motion(json!({"data": data()}));
    assert_eq!(m, Motion::g6_default());
    assert!(m.initial_enter, "G6 render 首次显示播 enter");
    let (n, _) = net(json!({"data": data(), "animation": true}));
    assert_eq!(n.motion.as_deref(), Some(&Motion::g6_default()));
}

#[test]
fn graph_animation_false_turns_every_transition_off() {
    let (n, w) = net(json!({"data": data(), "animation": false}));
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(n.motion, None);
}

#[test]
fn graph_timing_object_is_the_base_of_every_effect() {
    let m = motion(json!({
        "data": data(),
        "animation": {"duration": 300, "easing": "linear"},
        "node": {"animation": {"update": [{"fields": ["x", "y"], "delay": 50}]}}
    }));
    let enter = m.edge.get(Stage::Enter).unwrap();
    assert_eq!(enter[0].timing.duration, 300.0);
    assert_eq!(enter[0].timing.ease, Ease::Linear);
    assert_eq!(enter[0].timing.iterations, 1.0);
    // 元素自己的动效：元素默认 ← 图级 ← 动效自己写的。
    let update = m.node.get(Stage::Update).unwrap();
    assert_eq!(update.len(), 1);
    assert_eq!(update[0].fields, Fields::POSITION);
    assert_eq!(
        update[0].timing,
        Timing {
            duration: 300.0,
            delay: 50.0,
            ease: Ease::Linear,
            ..Timing::G6_DEFAULT
        }
    );
}

#[test]
fn element_animation_overrides_only_the_stages_it_names() {
    let m = motion(json!({
        "data": data(),
        "node": {"animation": {"enter": false, "exit": "zoom-out", "update": true}}
    }));
    let d = Motion::g6_default();
    assert_eq!(m.node.get(Stage::Enter), None);
    let exit = m.node.get(Stage::Exit).unwrap();
    assert_eq!(exit[0].fields, Fields::SIZE | Fields::OPACITY);
    assert_eq!(exit[0].timing, Timing::G6_DEFAULT);
    // 没写的阶段、`true` 的阶段、别的元素类别仍是主题默认。
    assert_eq!(m.node.get(Stage::Update), d.node.get(Stage::Update));
    assert_eq!(m.node.get(Stage::Hide), d.node.get(Stage::Hide));
    assert_eq!(m.edge, d.edge);
    assert_eq!(m.combo, d.combo);
}

#[test]
fn element_animation_false_turns_that_element_kind_off() {
    let m = motion(json!({"data": data(), "edge": {"animation": false}}));
    for stage in [Stage::Enter, Stage::Exit, Stage::Update, Stage::Translate] {
        assert_eq!(m.edge.get(stage), None, "{stage:?}");
    }
    assert_eq!(m.node, Motion::g6_default().node);
}

#[test]
fn effect_objects_map_fields_shape_and_timing() {
    let m = motion(json!({
        "data": data(),
        "edge": {"animation": {"update": [
            {"fields": ["sourceNode", "targetNode"]},
            {"fields": ["stroke", "lineWidth"], "shape": "key", "duration": 400, "delay": 100,
             "easing": "ease-in-sine", "iterations": 2, "direction": "alternate", "fill": "both"}
        ]}}
    }));
    let u = m.edge.get(Stage::Update).unwrap();
    assert_eq!(u.len(), 2);
    assert_eq!((u[0].fields, u[0].part), (Fields::PATH, Part::All));
    assert_eq!(u[1].fields, Fields::STROKE | Fields::LINE_WIDTH);
    assert_eq!(u[1].part, Part::Key);
    assert_eq!(
        u[1].timing,
        Timing {
            duration: 400.0,
            delay: 100.0,
            ease: Ease::Penner {
                family: Penner::Sine,
                mode: EaseMode::In
            },
            iterations: 2.0,
            alternate: true,
        }
    );
    let m = motion(json!({
        "data": data(),
        "node": {"animation": {"enter": [{"fields": ["opacity"], "iterations": "Infinity"}]}}
    }));
    let e = m.node.get(Stage::Enter).unwrap();
    assert!(e[0].timing.iterations.is_infinite());
}

#[test]
fn every_named_animation_resolves() {
    for name in [
        "fade",
        "translate",
        "path-in",
        "path-out",
        "node-collapse",
        "node-expand",
        "combo-collapse",
        "combo-expand",
        "zoom-in",
        "zoom-out",
    ] {
        let m = motion(json!({"data": data(), "combo": {"animation": {"collapse": name}}}));
        assert!(m.combo.get(Stage::Collapse).is_some(), "{name}");
    }
}

#[test]
fn unknown_names_warn_at_their_position_and_unknown_animation_disables_the_stage() {
    let src = r#"{
  "data": {"nodes": [{"id": "a", "style": {"x": 0, "y": 0}}]},
  "node": {"animation": {
    "enterr": "fade",
    "exit": "wave",
    "update": [{"fields": ["x", "badgeFill"], "easing": "wobble"}, {"fields": ["fill"], "shape": "halo"}]
  }}
}"#;
    let (n, w) = net_src(src);
    let at = |needle: &str| {
        let d = w
            .iter()
            .find(|d| d.message.contains(needle))
            .unwrap_or_else(|| panic!("没有 `{needle}`：{w:?}"));
        (d.line, d.col)
    };
    assert_eq!(at("unknown animation stage `enterr`"), (4, 5));
    assert_eq!(at("unknown animation `wave`"), (5, 5));
    assert_eq!(at("\"badgeFill\" is not animated"), (6, 33));
    assert_eq!(at("is not a known easing"), (6, 47));
    assert_eq!(at("`halo` sub-shape"), (6, 89));
    let m = n.motion.unwrap();
    // G6：没注册的命名动画让这个阶段不动画；只丢掉不认识的字段；子图形不支持的动效整条丢掉。
    assert_eq!(m.node.get(Stage::Exit), None);
    let u = m.node.get(Stage::Update).unwrap();
    assert_eq!(u.len(), 1);
    assert_eq!(u[0].fields, Fields::POSITION);
    assert_eq!(u[0].timing.ease, Ease::G6_DEFAULT);
    assert_eq!(
        m.node.get(Stage::Enter),
        Motion::g6_default().node.get(Stage::Enter)
    );
}

#[test]
fn malformed_animation_values_warn_and_keep_the_defaults() {
    let (n, w) = net(json!({
        "data": data(),
        "animation": "fast",
        "edge": {"animation": {"enter": 3, "exit": [{"fields": "opacity"}, 5]}}
    }));
    assert!(
        w.iter()
            .any(|d| d.message.contains("`animation` must be true, false")),
        "{w:?}"
    );
    assert!(
        w.iter()
            .any(|d| d.message.contains("stage `enter` must be")),
        "{w:?}"
    );
    assert!(
        w.iter()
            .any(|d| d.message.contains("`fields` must be an array")),
        "{w:?}"
    );
    assert!(
        w.iter()
            .any(|d| d.message.contains("must be an object like")),
        "{w:?}"
    );
    let m = n.motion.unwrap();
    assert_eq!(
        m.edge.get(Stage::Enter),
        Motion::g6_default().edge.get(Stage::Enter)
    );
    assert_eq!(m.edge.get(Stage::Exit), None);
}
