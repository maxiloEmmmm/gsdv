use super::*;
use crate::path::Point;
use std::f64::consts::PI;

/// Fine tolerance for area checks.
const TOL: f32 = 1e-3;

/// The contours of an outline (implicitly closed), f64.
fn contours(p: &Path) -> Vec<Vec<V2>> {
    let mut out: Vec<Vec<V2>> = Vec::new();
    for op in &p.ops {
        match *op {
            PathOp::MoveTo(q) => out.push(vec![V2::of(q)]),
            PathOp::LineTo(q) => out.last_mut().unwrap().push(V2::of(q)),
            _ => panic!("outlines are polygons"),
        }
    }
    out
}

/// Non-zero winding test of `q` against the outline's contours.
fn inside(cs: &[Vec<V2>], q: V2) -> bool {
    let mut w = 0;
    for c in cs {
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            if (a.y <= q.y) != (b.y <= q.y) {
                let x = a.x + (q.y - a.y) / (b.y - a.y) * (b.x - a.x);
                if x > q.x {
                    w += if b.y > a.y { 1 } else { -1 };
                }
            }
        }
    }
    w != 0
}

/// Area of the outline's union by sampling cell centres of a grid of
/// step `h` over its bounding box (exact for shapes on the grid).
fn area(p: &Path, h: f64) -> f64 {
    let Some(bb) = p.bbox() else {
        return 0.0;
    };
    let cs = contours(p);
    let (x0, y0) = (bb.min.x as f64, bb.min.y as f64);
    let nx = ((bb.max.x as f64 - x0) / h).ceil() as usize + 1;
    let ny = ((bb.max.y as f64 - y0) / h).ceil() as usize + 1;
    let mut n = 0usize;
    for j in 0..ny {
        for i in 0..nx {
            let q = V2::new(x0 + (i as f64 + 0.5) * h, y0 + (j as f64 + 0.5) * h);
            n += inside(&cs, q) as usize;
        }
    }
    n as f64 * h * h
}

fn style(width: f32, cap: LineCap, join: LineJoin) -> StrokeStyle {
    StrokeStyle {
        width,
        cap,
        join,
        ..StrokeStyle::default()
    }
}

fn polyline(pts: &[(f32, f32)], closed: bool) -> Path {
    let mut p = Path::new();
    p.move_to(pts[0].0, pts[0].1);
    for &(x, y) in &pts[1..] {
        p.line_to(x, y);
    }
    if closed {
        p.close();
    }
    p
}

fn near(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn butt_line_is_its_rectangle() {
    let s = stroke(
        &polyline(&[(0.0, 0.0), (10.0, 0.0)], false),
        &style(2.0, LineCap::Butt, LineJoin::Miter),
        TOL,
    );
    let bb = s.bbox().unwrap();
    assert_eq!(
        (bb.min, bb.max),
        (Point::new(0.0, -1.0), Point::new(10.0, 1.0))
    );
    assert_eq!(area(&s, 0.125), 20.0);
}

#[test]
fn caps_extend_the_ends() {
    let line = polyline(&[(0.0, 0.0), (10.0, 0.0)], false);
    let sq = stroke(&line, &style(2.0, LineCap::Square, LineJoin::Miter), TOL);
    let bb = sq.bbox().unwrap();
    assert_eq!(
        (bb.min, bb.max),
        (Point::new(-1.0, -1.0), Point::new(11.0, 1.0))
    );
    assert_eq!(area(&sq, 0.125), 24.0);
    let round = stroke(&line, &style(2.0, LineCap::Round, LineJoin::Miter), TOL);
    assert!(near(area(&round, 1.0 / 128.0), 20.0 + PI, 0.01));
}

#[test]
fn right_angle_joins_have_exact_areas() {
    // Two 10-long legs, width 2: 20 + 20 - 1 (inner overlap) + corner.
    let corner = polyline(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], false);
    let a = |j| {
        area(
            &stroke(&corner, &style(2.0, LineCap::Butt, j), TOL),
            1.0 / 128.0,
        )
    };
    assert_eq!(a(LineJoin::Miter), 40.0);
    assert!(near(a(LineJoin::Bevel), 39.5, 0.01));
    assert!(near(a(LineJoin::Round), 39.0 + PI / 4.0, 0.01));
}

#[test]
fn closed_subpath_joins_at_its_start() {
    let sq = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
    let st = style(2.0, LineCap::Butt, LineJoin::Miter);
    // Closed: a 12×12 square minus 8×8.
    assert_eq!(area(&stroke(&polyline(&sq, true), &st, TOL), 0.125), 80.0);
    // Back to the start without `h`: butt caps leave the start corner out.
    let mut open = sq.to_vec();
    open.push((0.0, 0.0));
    assert_eq!(
        area(&stroke(&polyline(&open, false), &st, TOL), 0.125),
        79.0
    );
    // Closing from elsewhere adds the closing segment.
    assert!(area(&stroke(&polyline(&sq[..3], true), &st, TOL), 0.125) > 40.0);
}

#[test]
fn segment_after_close_starts_at_the_closed_start() {
    let mut p = polyline(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], true);
    p.line_to(0.0, 20.0);
    let s = stroke(&p, &style(2.0, LineCap::Square, LineJoin::Miter), TOL);
    let cs = contours(&s);
    assert!(inside(&cs, V2::new(-0.5, 15.0))); // On (0,0)-(0,20).
    assert!(inside(&cs, V2::new(0.0, 20.5))); // Its square cap.
}

#[test]
fn miter_limit_switches_at_the_spec_ratio() {
    // Right angle: miter length / width = √2.
    let corner = polyline(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], false);
    let mut st = style(2.0, LineCap::Butt, LineJoin::Miter);
    st.miter_limit = std::f32::consts::SQRT_2 - 1e-4;
    assert!(near(
        area(&stroke(&corner, &st, TOL), 1.0 / 128.0),
        39.5,
        0.01
    ));
    st.miter_limit = std::f32::consts::SQRT_2 + 1e-4;
    assert_eq!(area(&stroke(&corner, &st, TOL), 1.0 / 128.0), 40.0);

    // Limit 10 switches at φ = 2·asin(1/10) = 11.48°: the tip reaches
    // d / sin(φ/2) from the vertex.
    let tip_y = |phi_deg: f64| {
        let phi = phi_deg.to_radians();
        // From (-20, 0) to the origin, then back out at angle φ.
        let p = polyline(
            &[
                (-20.0, 0.0),
                (0.0, 0.0),
                (-20.0 * phi.cos() as f32, 20.0 * phi.sin() as f32),
            ],
            false,
        );
        let mut st = style(2.0, LineCap::Butt, LineJoin::Miter);
        st.miter_limit = 10.0;
        stroke(&p, &st, TOL).bbox().unwrap().max.x as f64
    };
    // The tip is 1/sin(φ/2) along the bisector, which leans φ/2 off +x.
    let reach = |phi_deg: f64| 1.0 / (phi_deg.to_radians() / 2.0).tan();
    assert!(
        near(tip_y(12.0), reach(12.0), 1e-3),
        "{} vs {}",
        tip_y(12.0),
        reach(12.0)
    );
    assert!(tip_y(11.0) < 1.01, "{}", tip_y(11.0));
}

#[test]
fn reversal_bevels_and_rounds() {
    let back = polyline(&[(0.0, 0.0), (10.0, 0.0), (0.0, 0.0)], false);
    let miter = stroke(&back, &style(2.0, LineCap::Butt, LineJoin::Miter), TOL);
    assert_eq!(area(&miter, 0.125), 20.0);
    let round = stroke(&back, &style(2.0, LineCap::Butt, LineJoin::Round), TOL);
    assert!(near(area(&round, 1.0 / 128.0), 20.0 + PI / 2.0, 0.01));
}

#[test]
fn degenerate_subpaths_draw_dots_for_round_and_square_caps() {
    let mut ml = Path::new();
    ml.move_to(5.0, 5.0);
    ml.line_to(5.0, 5.0);
    let mut mh = Path::new();
    mh.move_to(5.0, 5.0);
    mh.close();
    let mut m = Path::new();
    m.move_to(5.0, 5.0);
    for p in [&ml, &mh] {
        let r = stroke(p, &style(4.0, LineCap::Round, LineJoin::Miter), TOL);
        assert!(near(area(&r, 1.0 / 128.0), 4.0 * PI, 0.01));
        let s = stroke(p, &style(4.0, LineCap::Square, LineJoin::Miter), TOL);
        let bb = s.bbox().unwrap();
        assert_eq!(
            (bb.min, bb.max),
            (Point::new(3.0, 3.0), Point::new(7.0, 7.0))
        );
        assert!(
            stroke(p, &style(4.0, LineCap::Butt, LineJoin::Miter), TOL)
                .ops
                .is_empty()
        );
    }
    assert!(
        stroke(&m, &style(4.0, LineCap::Round, LineJoin::Miter), TOL)
            .ops
            .is_empty()
    );
}

#[test]
fn zero_width_is_a_hairline_left_to_the_caller() {
    let st = style(0.0, LineCap::Round, LineJoin::Round);
    assert!(st.is_hairline());
    assert!(
        stroke(&polyline(&[(0.0, 0.0), (1.0, 0.0)], false), &st, TOL)
            .ops
            .is_empty()
    );
    assert!(!style(0.01, LineCap::Butt, LineJoin::Miter).is_hairline());
}

#[test]
fn dashed_line_paints_its_on_lengths() {
    let mut st = style(2.0, LineCap::Butt, LineJoin::Miter);
    st.dash = Some(Dash {
        array: vec![7.0, 3.0],
        phase: 2.0,
    });
    // On 0-5, 8-15, 18-25, 28-30 of 30: 21 long.
    let s = stroke(&polyline(&[(0.0, 0.0), (30.0, 0.0)], false), &st, TOL);
    assert_eq!(area(&s, 0.125), 42.0);
    // Zero-length dashes with round caps: discs every 10, none at the end.
    st.cap = LineCap::Round;
    st.dash = Some(Dash {
        array: vec![0.0, 10.0],
        phase: 0.0,
    });
    let dots = stroke(&polyline(&[(0.0, 0.0), (30.0, 0.0)], false), &st, TOL);
    let got = area(&dots, 1.0 / 64.0);
    assert!(near(got, 3.0 * PI, 0.05), "{got}"); // 0, 10, 20.
    // Square caps turn with the path.
    st.cap = LineCap::Square;
    let diag = stroke(&polyline(&[(0.0, 0.0), (30.0, 30.0)], false), &st, TOL);
    let r = 2f32.sqrt();
    let bb = diag.bbox().unwrap();
    assert!(
        (bb.min.x + r).abs() < 1e-5 && (bb.min.y + r).abs() < 1e-5,
        "{bb:?}"
    );
}

#[test]
fn dash_through_a_closed_start_is_not_joined() {
    let sq = polyline(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], true);
    let mut st = style(2.0, LineCap::Butt, LineJoin::Miter);
    st.dash = Some(Dash {
        array: vec![45.0, 5.0],
        phase: 0.0,
    });
    assert_eq!(area(&stroke(&sq, &st, TOL), 0.125), 79.0);
}

/// Distance from `q` to a dense sampling of `seg` and the parameter there.
fn nearest(seg: &Seg, q: V2) -> (f64, f64) {
    let n = 2000;
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            ((seg.point(t) - q).len(), t)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap()
}

#[test]
fn wide_curve_stroke_is_within_tolerance() {
    // An S curve with curvature radius well below the half width.
    let (p0, c1, c2, p3) = ((0.0, 0.0), (30.0, 40.0), (-10.0, 40.0), (20.0, 0.0));
    let mut p = Path::new();
    p.move_to(p0.0, p0.1);
    p.cubic_to(c1.0, c1.1, c2.0, c2.1, p3.0, p3.1);
    let seg = Seg::Cubic(
        V2::new(p0.0 as f64, p0.1 as f64),
        V2::new(c1.0 as f64, c1.1 as f64),
        V2::new(c2.0 as f64, c2.1 as f64),
        V2::new(p3.0 as f64, p3.1 as f64),
    );
    let (d, tol) = (6.0, 0.05);
    let s = stroke(
        &p,
        &style(2.0 * d as f32, LineCap::Round, LineJoin::Miter),
        tol as f32,
    );
    let cs = contours(&s);
    // Round caps: the exact stroke is everything within d of the curve.
    let mut checked = 0;
    for j in 0..90 {
        for i in 0..90 {
            let q = V2::new(-10.0 + 0.45 * i as f64, -10.0 + 0.45 * j as f64);
            let (dist, _) = nearest(&seg, q);
            if dist < d - tol - 2e-3 {
                assert!(inside(&cs, q), "{q:?} at {dist} should be painted");
                checked += 1;
            } else if dist > d + tol + 2e-3 {
                assert!(!inside(&cs, q), "{q:?} at {dist} should be clear");
                checked += 1;
            }
        }
    }
    assert!(checked > 5_000, "{checked}");
}

#[test]
fn butt_curve_ends_on_the_true_normal() {
    // A tight arc stroked wide: its end must be perpendicular to the
    // tangent, not to the first chord.
    let mut p = Path::new();
    p.move_to(0.0, 0.0);
    p.cubic_to(0.0, 10.0, 10.0, 10.0, 10.0, 0.0);
    let s = stroke(&p, &style(20.0, LineCap::Butt, LineJoin::Miter), 0.01);
    let cs = contours(&s);
    // Start tangent is +y: the start's butt end lies on y = 0, its outer
    // corner at (-10, 0); the first chord's normal would tilt it.
    assert!(inside(&cs, V2::new(-9.9, 0.02)));
    assert!(!inside(&cs, V2::new(-9.9, -0.02)));
    assert!(inside(&cs, V2::new(19.9, 0.02)));
    assert!(!inside(&cs, V2::new(19.9, -0.02)));
    assert!((s.bbox().unwrap().min.x + 10.0).abs() <= 0.01);
}

#[test]
fn closed_circle_area_is_the_annulus() {
    let (r, d) = (10.0f32, 1.5f64);
    let k = 0.552_284_8 * r;
    let mut p = Path::new();
    p.move_to(r, 0.0);
    p.cubic_to(r, k, k, r, 0.0, r);
    p.cubic_to(-k, r, -r, k, -r, 0.0);
    p.cubic_to(-r, -k, -k, -r, 0.0, -r);
    p.cubic_to(k, -r, r, -k, r, 0.0);
    p.close();
    let s = stroke(
        &p,
        &style(2.0 * d as f32, LineCap::Butt, LineJoin::Miter),
        0.01,
    );
    let want = 4.0 * PI * r as f64 * d;
    let got = area(&s, 1.0 / 32.0);
    assert!(near(got, want, 0.003 * want), "{got} vs {want}");
}

/// Twice the signed area of a contour (positive counterclockwise).
fn twice_area(c: &[V2]) -> f64 {
    (0..c.len()).map(|i| c[i].cross(c[(i + 1) % c.len()])).sum()
}

#[test]
fn runs_and_dots_wind_counterclockwise_and_never_cancel() {
    // A wide zigzag with sharp turns (overlapping pieces), then a dot on
    // top of it: every contour counterclockwise, the dot's centre painted.
    let mut p = polyline(&[(0.0, 0.0), (10.0, 1.0), (0.0, 2.0), (10.0, 3.0)], false);
    p.move_to(5.0, 1.5);
    p.line_to(5.0, 1.5);
    for join in [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel] {
        let s = stroke(&p, &style(3.0, LineCap::Round, join), TOL);
        let cs = contours(&s);
        assert_eq!(cs.len(), 2);
        for c in &cs {
            assert!(twice_area(c) > 0.0, "{join:?}");
        }
        assert!(inside(&cs, V2::new(5.0, 1.5)));
    }
}

#[test]
fn cusp_gets_no_rounding() {
    // Symmetric cubic with a cusp at t = 1/2, (30, 28), tangent vertical.
    let mut p = Path::new();
    p.move_to(8.0, 10.0);
    p.cubic_to(52.0, 34.0, 8.0, 34.0, 52.0, 10.0);
    let s = stroke(&p, &style(8.0, LineCap::Butt, LineJoin::Round), 0.01);
    let cs = contours(&s);
    // On the cusp's (horizontal) normal: painted; above it no normal
    // reaches: nothing (a round join there would paint it).
    assert!(inside(&cs, V2::new(33.0, 28.0)));
    assert!(inside(&cs, V2::new(27.0, 28.0)));
    assert!(!inside(&cs, V2::new(30.0, 31.0)));
}
