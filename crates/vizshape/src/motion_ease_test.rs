use super::*;
use crate::motion::{Ease, EaseMode, Penner};

/// 参考实现：CSS cubic-bezier 按 x 二分求参数（与 G 的闭式解独立）。
fn bezier_ref(p: [f32; 4], x: f64) -> f64 {
    let [x1, y1, x2, y2] = p.map(f64::from);
    let b = |p1: f64, p2: f64, s: f64| {
        3.0 * (1.0 - s) * (1.0 - s) * s * p1 + 3.0 * (1.0 - s) * s * s * p2 + s * s * s
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..80 {
        let mid = (lo + hi) / 2.0;
        if b(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    b(y1, y2, (lo + hi) / 2.0)
}

#[test]
fn parse_accepts_g_names_and_aliases() {
    let p = |family, mode| Some(Ease::Penner { family, mode });
    assert_eq!(parse("linear"), Some(Ease::Linear));
    assert_eq!(parse("ease"), Some(Ease::Bezier([0.25, 0.1, 0.25, 1.0])));
    assert_eq!(parse("ease-in"), Some(Ease::Bezier([0.42, 0.0, 1.0, 1.0])));
    assert_eq!(parse("ease-out"), Some(Ease::Bezier([0.0, 0.0, 0.58, 1.0])));
    assert_eq!(
        parse("ease-in-out"),
        Some(Ease::Bezier([0.42, 0.0, 0.58, 1.0]))
    );
    assert_eq!(parse("ease-in-sine"), p(Penner::Sine, EaseMode::In));
    assert_eq!(parse("easeInOutSine"), p(Penner::Sine, EaseMode::InOut));
    assert_eq!(parse("in-out-quad"), p(Penner::Quad, EaseMode::InOut));
    assert_eq!(parse("ease-out-elastic"), p(Penner::Elastic, EaseMode::Out));
    assert_eq!(
        parse(" ease-in-out-back "),
        p(Penner::Back, EaseMode::InOut)
    );
    assert_eq!(parse("ease-cubic"), p(Penner::Cubic, EaseMode::InOut));
    assert_eq!(parse("ease-bounce"), p(Penner::Bounce, EaseMode::Out));
    for family in [
        "sine", "quad", "cubic", "quart", "quint", "expo", "circ", "back", "elastic", "bounce",
    ] {
        for mode in ["in", "out", "in-out"] {
            assert!(
                parse(&format!("ease-{mode}-{family}")).is_some(),
                "{mode}-{family}"
            );
        }
    }
    // G6 元素默认缓动的原文。
    assert_eq!(
        parse("cubic-bezier(0.250, 0.460, 0.450, 0.940)"),
        Some(Ease::G6_DEFAULT)
    );
    for bad in [
        "",
        "spring",
        "out-in-quad",
        "steps(4)",
        "cubic-bezier(2, 0, 1, 1)",
        "cubic-bezier(0.1, 0.2)",
        "ease-wobble",
    ] {
        assert_eq!(parse(bad), None, "{bad}");
    }
}

#[test]
fn every_ease_is_exact_at_the_endpoints() {
    let mut all = vec![
        Ease::Linear,
        Ease::G6_DEFAULT,
        Ease::Bezier([0.42, 0.0, 0.58, 1.0]),
        Ease::Bezier([0.68, -0.55, 0.27, 1.55]),
    ];
    for family in [
        Penner::Sine,
        Penner::Quad,
        Penner::Cubic,
        Penner::Quart,
        Penner::Quint,
        Penner::Expo,
        Penner::Circ,
        Penner::Back,
        Penner::Elastic,
        Penner::Bounce,
    ] {
        for mode in [EaseMode::In, EaseMode::Out, EaseMode::InOut] {
            all.push(Ease::Penner { family, mode });
        }
    }
    for e in all {
        assert_eq!(at(e, 0.0), 0.0, "{e:?}");
        assert_eq!(at(e, 1.0), 1.0, "{e:?}");
        assert_eq!(at(e, -3.0), 0.0, "{e:?}");
        assert_eq!(at(e, 7.0), 1.0, "{e:?}");
        for k in 1..100 {
            assert!(at(e, k as f32 / 100.0).is_finite(), "{e:?}");
        }
    }
}

#[test]
fn penner_values_follow_g_formulas() {
    let p = |family, mode, x| at(Ease::Penner { family, mode }, x);
    let close = |a: f32, b: f32| (a - b).abs() < 1e-6;
    assert!(close(p(Penner::Quad, EaseMode::In, 0.5), 0.25));
    // G 的 expo 是 t⁶、back 是 t²(3t − 2)。
    assert!(close(p(Penner::Expo, EaseMode::In, 0.5), 0.015625));
    assert!(close(p(Penner::Back, EaseMode::In, 0.5), -0.125));
    assert!(close(p(Penner::Cubic, EaseMode::InOut, 0.25), 0.0625));
    assert!(close(p(Penner::Cubic, EaseMode::Out, 0.5), 0.875));
    assert!(close(p(Penner::Bounce, EaseMode::Out, 0.5), 0.765625));
    assert!(close(p(Penner::Elastic, EaseMode::In, 0.5), 0.03125));
    assert!(close(
        p(Penner::Sine, EaseMode::In, 0.5),
        1.0 - 0.5f32.sqrt()
    ));
}

#[test]
fn bezier_matches_a_bisection_reference() {
    for curve in [
        [0.25, 0.46, 0.45, 0.94],
        [0.25, 0.1, 0.25, 1.0],
        [0.42, 0.0, 1.0, 1.0],
        [0.0, 0.0, 0.58, 1.0],
        [0.68, -0.55, 0.27, 1.55],
        [0.0, 1.0, 1.0, 0.0],
        [1.0, 0.0, 0.0, 1.0],
    ] {
        for k in 1..200 {
            let x = k as f64 / 200.0;
            let got = f64::from(at(Ease::Bezier(curve), x as f32));
            let want = bezier_ref(curve, f64::from(x as f32));
            assert!(
                (got - want).abs() < 1e-5,
                "{curve:?} @ {x}: {got} vs {want}"
            );
        }
    }
}

#[test]
fn penner_in_out_is_symmetric() {
    for family in [Penner::Quad, Penner::Sine, Penner::Expo, Penner::Bounce] {
        let e = Ease::Penner {
            family,
            mode: EaseMode::InOut,
        };
        for k in 1..50 {
            let x = k as f32 / 100.0;
            assert!((at(e, x) + at(e, 1.0 - x) - 1.0).abs() < 1e-5, "{family:?}");
        }
    }
}
