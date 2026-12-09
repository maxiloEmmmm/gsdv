use diagram::Diagram;
use diagram::diag::Diagnostic;
use diagram::network::Network;
use serde_json::{Value, json};
use vizshape::geom::Symbol;
use vizshape::motion::Pulse;
use vizshape::style::Rgb;

/// 解析 options，返回模型与警告。
fn net(options: Value) -> (Network, Vec<Diagnostic>) {
    let p = crate::parse(&options.to_string()).expect("parses");
    let Diagram::Network(n) = p.diagram else {
        panic!("不是节点-边图")
    };
    (n, p.warnings)
}

/// 一个带坐标的节点。
fn node(extra: Value) -> Value {
    let mut n = json!({"id": "a", "style": {"x": 0, "y": 0}});
    if let (Value::Object(n), Value::Object(e)) = (&mut n, extra) {
        n.extend(e);
    }
    json!({"nodes": [n]})
}

#[test]
fn breathing_circle_breathes_and_replaces_the_static_halo() {
    let (n, w) = net(json!({
        "data": node(json!({})),
        "node": {"type": "breathing-circle", "style": {"size": 50, "halo": true}}
    }));
    assert!(w.is_empty(), "{w:?}");
    let a = &n.nodes[0];
    assert_eq!(a.shape, Symbol::Circle);
    assert_eq!(
        a.pulses,
        vec![Pulse::Breathe {
            period: 1000.0,
            width: 20.0,
            color: None
        }]
    );
    assert_eq!(a.halo, None, "呼吸取代静态光晕");
}

#[test]
fn ripple_circle_has_five_staggered_rings() {
    let (n, w) = net(json!({"data": node(json!({"type": "ripple-circle"}))}));
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(
        n.nodes[0].pulses,
        vec![Pulse::Ripple {
            period: 5000.0,
            rings: 5,
            spread: 25.0,
            color: None
        }]
    );
}

#[test]
fn breathe_and_ripple_style_keys_override_and_combine() {
    let (n, w) = net(json!({
        "data": node(json!({"type": "rect", "style": {"x": 0, "y": 0,
            "breathe": {"period": 600, "width": 8, "color": "#f00"},
            "ripple": {"rings": 3, "spread": 40}
        }})),
    }));
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(
        n.nodes[0].pulses,
        vec![
            Pulse::Breathe {
                period: 600.0,
                width: 8.0,
                color: Some(Rgb(255, 0, 0))
            },
            Pulse::Ripple {
                period: 5000.0,
                rings: 3,
                spread: 40.0,
                color: None
            }
        ]
    );
    let (n, _) = net(json!({
        "data": node(json!({"type": "ripple-circle", "style": {"ripple": false, "breathe": true}})),
    }));
    assert!(matches!(n.nodes[0].pulses[..], [Pulse::Breathe { .. }]));
}

#[test]
fn bad_pulse_values_warn_and_clamp() {
    let (n, w) = net(json!({
        "data": node(json!({"style": {"breathe": 3, "ripple": {"rings": 999, "period": 1, "speed": 2}}})),
    }));
    assert!(
        w.iter().any(|d| d.message.contains("`breathe` 3 must be")),
        "{w:?}"
    );
    assert!(
        w.iter()
            .any(|d| d.message.contains("`ripple.speed` is unknown")),
        "{w:?}"
    );
    assert_eq!(
        n.nodes[0].pulses,
        vec![Pulse::Ripple {
            period: 50.0,
            rings: 16,
            spread: 25.0,
            color: None
        }]
    );
}
