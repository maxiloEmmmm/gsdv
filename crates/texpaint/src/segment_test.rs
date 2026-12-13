use super::*;

/// A quarter of the unit circle as one cubic (k = 0.5523).
fn quarter() -> Seg {
    let k = 0.552_284_749_830_793_4;
    Seg::Cubic(
        V2::new(1.0, 0.0),
        V2::new(1.0, k),
        V2::new(k, 1.0),
        V2::new(0.0, 1.0),
    )
}

/// Arc length over `[0, t]` by 4096 Gauss–Legendre pieces (reference).
fn fine_length(s: &Seg, t: f64) -> f64 {
    let n = 4096;
    (0..n)
        .map(|i| s.length_between(t * i as f64 / n as f64, t * (i + 1) as f64 / n as f64))
        .sum()
}

#[test]
fn length_table_matches_a_fine_quadrature() {
    let mut table = Vec::new();
    quarter().length_table(1e-3, &mut table);
    let total = *table.last().unwrap();
    assert!(
        (total - fine_length(&quarter(), 1.0)).abs() < 1e-12,
        "{total}"
    );
    // The cubic's radius is within 2.7e-4 of 1: its length near π/2.
    assert!(
        (total - std::f64::consts::FRAC_PI_2).abs() < 5e-4,
        "{total}"
    );
}

#[test]
fn param_at_inverts_arc_length() {
    let s = quarter();
    let mut table = Vec::new();
    s.length_table(1e-3, &mut table);
    for target in [0.1, 0.5, 0.785, 1.2, 1.5] {
        let t = s.param_at(&table, target);
        let got = fine_length(&s, t);
        assert!((got - target).abs() < 1e-9, "{target}: {got}");
    }
    assert_eq!(s.param_at(&table, -1.0), 0.0);
    assert_eq!(s.param_at(&table, 10.0), 1.0);
}

#[test]
fn sub_cubic_traces_the_same_curve() {
    let s = quarter();
    let piece = s.sub(0.25, 0.75);
    for i in 0..=8 {
        let u = i as f64 / 8.0;
        let a = piece.point(u);
        let b = s.point(0.25 + 0.5 * u);
        assert!((a - b).len() < 1e-12, "{u}");
    }
    assert_eq!(s.sub(0.0, 1.0).start(), s.start());
    assert_eq!(s.sub(0.0, 1.0).end(), s.end());
}

#[test]
fn end_directions_skip_coincident_control_points() {
    let s = Seg::Cubic(
        V2::new(0.0, 0.0),
        V2::new(0.0, 0.0),
        V2::new(1.0, 1.0),
        V2::new(1.0, 1.0),
    );
    let d = s.start_dir().unwrap();
    assert!((d.x - d.y).abs() < 1e-12 && d.x > 0.0);
    let e = s.end_dir().unwrap();
    assert!((e.x - e.y).abs() < 1e-12 && e.x > 0.0);
    assert!(Seg::Line(V2::new(1.0, 1.0), V2::new(1.0, 1.0)).is_point());
    assert_eq!(
        Seg::Line(V2::new(1.0, 1.0), V2::new(1.0, 1.0)).start_dir(),
        None
    );
}

#[test]
fn cusp_is_found_only_where_the_derivative_vanishes() {
    let v = V2::new;
    let cusp = Seg::Cubic(v(0.0, 0.0), v(4.0, 2.0), v(0.0, 2.0), v(4.0, 0.0));
    assert_eq!(cusp.cusp(), Some(0.5));
    assert_eq!(quarter().cusp(), None);
    let looped = Seg::Cubic(v(0.0, 0.0), v(6.0, 4.0), v(-2.0, 4.0), v(4.0, 0.0));
    assert_eq!(looped.cusp(), None);
}
