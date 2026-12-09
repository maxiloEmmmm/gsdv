use super::*;
use crate::motion::{Ease, Effect, Fields, Motion, Part, Stage, Timing};

/// 某类元素某阶段的 `(属性, 部分)` 列表。
fn fp(s: &StageEffects, stage: Stage) -> Option<Vec<(Fields, Part)>> {
    s.get(stage)
        .map(|v| v.iter().map(|e| (e.fields, e.part)).collect())
}

#[test]
fn g6_default_follows_the_base_theme_table() {
    let m = Motion::g6_default();
    assert!(m.initial_enter);
    let all = |f| Some(vec![(f, Part::All)]);
    for s in [&m.node, &m.edge, &m.combo] {
        for stage in [Stage::Enter, Stage::Exit, Stage::Show, Stage::Hide] {
            assert_eq!(fp(s, stage), all(Fields::OPACITY), "{stage:?}");
        }
    }
    assert_eq!(
        fp(&m.node, Stage::Update),
        all(Fields::POSITION | Fields::FILL | Fields::STROKE)
    );
    assert_eq!(fp(&m.node, Stage::Collapse), all(Fields::POSITION));
    assert_eq!(fp(&m.node, Stage::Expand), all(Fields::POSITION));
    assert_eq!(fp(&m.node, Stage::Translate), all(Fields::POSITION));
    assert_eq!(
        fp(&m.edge, Stage::Update),
        Some(vec![(Fields::PATH, Part::All), (Fields::STROKE, Part::Key)])
    );
    assert_eq!(fp(&m.edge, Stage::Collapse), all(Fields::PATH));
    assert_eq!(fp(&m.edge, Stage::Translate), all(Fields::PATH));
    assert_eq!(
        fp(&m.combo, Stage::Collapse),
        all(Fields::POSITION | Fields::PATH)
    );
    assert_eq!(
        fp(&m.combo, Stage::Update),
        Some(vec![
            (Fields::POSITION, Part::All),
            (
                Fields::FILL | Fields::STROKE | Fields::LINE_WIDTH,
                Part::Key
            )
        ])
    );
    // 时序：元素默认 1000 ms、默认缓动。
    for e in m.node.get(Stage::Update).unwrap_or_default() {
        assert_eq!(e.timing, Timing::G6_DEFAULT);
    }
}

#[test]
fn mermaid_default_is_short_and_skips_the_first_enter() {
    let m = Motion::mermaid_default();
    assert!(!m.initial_enter);
    let one = |s: &StageEffects, stage| s.get(stage).map(|v| v[0]);
    let enter = one(&m.node, Stage::Enter).expect("enter");
    assert_eq!(enter.fields, Fields::OPACITY);
    assert_eq!(enter.timing.duration, 300.0);
    assert_eq!(enter.timing.ease, Ease::G6_DEFAULT);
    let update = one(&m.edge, Stage::Update).expect("update");
    assert!(update.fields.contains(Fields::PATH | Fields::STROKE));
    assert_eq!(update.timing.duration, 400.0);
    assert_eq!(
        one(&m.combo, Stage::Collapse).map(|e| e.fields),
        Some(Fields::POSITION | Fields::PATH)
    );
    assert_eq!(
        one(&m.node, Stage::Expand).map(|e| e.fields),
        Some(Fields::POSITION)
    );
}

#[test]
fn named_animations_map_to_fields() {
    let t = Timing::G6_DEFAULT;
    let f = |n| Effect::named(n, t).map(|v| v[0].fields);
    assert_eq!(f("fade"), Some(Fields::OPACITY));
    assert_eq!(f("translate"), Some(Fields::POSITION));
    assert_eq!(f("node-collapse"), Some(Fields::POSITION));
    assert_eq!(f("node-expand"), Some(Fields::POSITION));
    assert_eq!(f("path-in"), Some(Fields::PATH));
    assert_eq!(f("path-out"), Some(Fields::PATH));
    assert_eq!(f("combo-expand"), Some(Fields::POSITION | Fields::PATH));
    assert_eq!(f("zoom-in"), Some(Fields::SIZE | Fields::OPACITY));
    assert_eq!(f("zoom-out"), Some(Fields::SIZE | Fields::OPACITY));
    assert_eq!(f("wave"), None);
    assert_eq!(Effect::named("fade", t).map(|v| v[0].timing), Some(t));
}

#[test]
fn g6_field_names_map_to_fields() {
    let f = Fields::from_g6;
    assert_eq!(f("opacity"), Some(Fields::OPACITY));
    assert_eq!(f("x"), Some(Fields::POSITION));
    assert_eq!(f("y"), Some(Fields::POSITION));
    assert_eq!(f("size"), Some(Fields::SIZE));
    assert_eq!(f("fill"), Some(Fields::FILL));
    assert_eq!(f("stroke"), Some(Fields::STROKE));
    assert_eq!(f("lineWidth"), Some(Fields::LINE_WIDTH));
    assert_eq!(f("sourceNode"), Some(Fields::PATH));
    assert_eq!(f("targetNode"), Some(Fields::PATH));
    assert_eq!(f("childrenNode"), Some(Fields::PATH));
    assert_eq!(f("labelFill"), Some(Fields::TEXT));
    assert_eq!(f("badgeFill"), None);
    assert_eq!(Part::from_g6("key"), Some(Part::Key));
    assert_eq!(Part::from_g6("label"), Some(Part::Label));
    assert_eq!(Part::from_g6("halo"), None);
}
