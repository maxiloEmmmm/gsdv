use super::*;

#[test]
fn look_mixes_toward_background_and_hides_faint_parts() {
    let theme = Theme {
        background: Some(Rgb(0, 0, 0)),
        ..Theme::default()
    };
    let half = Look::new(0.5, &theme);
    assert_eq!(half.color(Rgb(200, 100, 0)), Rgb(100, 50, 0));
    assert!(half.visible() && half.text_visible() && half.text_dim());
    assert_eq!(Look::solid(&theme).color(Rgb(1, 2, 3)), Rgb(1, 2, 3));
    let faint = Look::new(0.1, &theme);
    assert!(!faint.visible() && !faint.text_visible());
    assert!(!Look::new(0.4, &theme).text_visible());
    assert_eq!(Look::new(0.5, &Theme::default()).bg, FALLBACK_BG);
}

#[test]
fn loop_index_looks_up_by_role_index() {
    let f = Flow {
        dash: [1.0, 1.0],
        speed: 5.0,
    };
    let b = Pulse::Breathe {
        period: 1000.0,
        width: 2.0,
        color: None,
    };
    let r = Pulse::Ripple {
        period: 5000.0,
        rings: 5,
        spread: 2.6,
        color: None,
    };
    let geom = Geometry {
        flows: vec![(2, f)],
        pulses: vec![(3, r), (0, b), (3, b)],
        ..Geometry::default()
    };
    let ix = LoopIndex::of(&geom);
    assert_eq!(ix.flow(2), Some(f));
    assert_eq!(ix.flow(0), None);
    assert_eq!(ix.flow(9), None);
    assert_eq!(ix.pulses(0), [b]);
    assert_eq!(ix.pulses(3).len(), 2);
    assert!(ix.pulses(1).is_empty() && ix.pulses(7).is_empty());
    assert_eq!(ix.reach(), 3.0);
    assert!(!ix.is_empty());
    assert!(LoopIndex::of(&Geometry::default()).is_empty());
}

#[test]
fn fx_alpha_defaults_to_opaque() {
    let a = [0.3];
    let fx = Fx {
        alpha: Some(&a),
        loops: None,
    };
    assert_eq!(fx.alpha_of(0), 0.3);
    assert_eq!(fx.alpha_of(5), 1.0);
    assert_eq!(Fx::NONE.alpha_of(0), 1.0);
}
