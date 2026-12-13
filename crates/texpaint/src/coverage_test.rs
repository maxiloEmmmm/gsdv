use super::*;
use crate::flatten::DEFAULT_TOLERANCE;
use crate::path::PathOp;

/// Sum of all pixel coverages (f64).
fn total(r: &Rasterizer) -> f64 {
    r.coverage().iter().map(|&v| v as f64).sum()
}

/// A rectangle contour in pixel space, going down its left edge when
/// `reverse` is false, the other way round when true.
fn rect_path(x0: f32, y0: f32, x1: f32, y1: f32, reverse: bool) -> Path {
    let mut p = Path::new();
    if reverse {
        p.move_to(x0, y0);
        p.line_to(x1, y0);
        p.line_to(x1, y1);
        p.line_to(x0, y1);
    } else {
        p.move_to(x0, y0);
        p.line_to(x0, y1);
        p.line_to(x1, y1);
        p.line_to(x1, y0);
    }
    p
}

/// Exact area of a closed path of lines and cubics: Green's theorem,
/// `∮ x dy`, with 3-point Gauss–Legendre (exact for the degree-5
/// integrand of a cubic).
fn exact_area(path: &Path) -> f64 {
    let gl = [
        (0.5 - 0.5 * (0.6f64).sqrt(), 5.0 / 18.0),
        (0.5, 8.0 / 18.0),
        (0.5 + 0.5 * (0.6f64).sqrt(), 5.0 / 18.0),
    ];
    let mut a = 0.0;
    let mut start = Point::default();
    let mut cur = Point::default();
    let line = |p: Point, q: Point| 0.5 * (p.x + q.x) as f64 * (q.y - p.y) as f64;
    for op in &path.ops {
        match *op {
            PathOp::MoveTo(p) => {
                a += line(cur, start);
                start = p;
                cur = p;
            }
            PathOp::LineTo(p) => {
                a += line(cur, p);
                cur = p;
            }
            PathOp::Close => {
                a += line(cur, start);
                cur = start;
            }
            PathOp::CubicTo(c1, c2, p) => {
                let (p0, p1, p2, p3) = (cur, c1, c2, p);
                for (t, w) in gl {
                    let u = 1.0 - t;
                    let x = u * u * u * p0.x as f64
                        + 3.0 * u * u * t * p1.x as f64
                        + 3.0 * u * t * t * p2.x as f64
                        + t * t * t * p3.x as f64;
                    let dy = 3.0 * u * u * (p1.y - p0.y) as f64
                        + 6.0 * u * t * (p2.y - p1.y) as f64
                        + 3.0 * t * t * (p3.y - p2.y) as f64;
                    a += w * x * dy;
                }
                cur = p;
            }
        }
    }
    a += line(cur, start);
    a.abs()
}

/// A circle of radius `r` around `(cx, cy)` as four cubics (kappa 0.5523).
fn circle(cx: f32, cy: f32, r: f32) -> Path {
    let k = 0.552_284_8 * r;
    let mut p = Path::new();
    p.move_to(cx + r, cy);
    p.cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
    p.cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
    p.cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
    p.cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
    p
}

#[test]
fn rectangles_at_fractional_offsets_have_exact_area() {
    for (i, &(x0, y0, w, h)) in [
        (0.0, 0.0, 5.0, 3.0),
        (0.25, 0.75, 4.5, 2.1),
        (1.37, 2.91, 7.33, 0.6),
        (3.9, 0.05, 0.2, 9.8),
        (0.5, 0.5, 10.0, 10.0),
    ]
    .iter()
    .enumerate()
    {
        let mut r = Rasterizer::new(14, 14);
        r.fill_path(
            &rect_path(x0, y0, x0 + w, y0 + h, i % 2 == 0),
            &Transform::IDENTITY,
            DEFAULT_TOLERANCE,
        );
        let area = (w * h) as f64;
        assert!(
            (total(&r) - area).abs() < 1e-3,
            "rect {i}: {} vs {area}",
            total(&r)
        );
        let mut q = Rasterizer::new(14, 14);
        q.fill_rect(x0, y0, x0 + w, y0 + h);
        assert!((total(&q) - area).abs() < 1e-3, "fill_rect {i}");
        // Same pixels both ways.
        for (a, b) in r.coverage().iter().zip(q.coverage()) {
            assert!((a - b).abs() < 1e-5);
        }
    }
}

#[test]
fn rect_pixels_get_their_overlap_area() {
    let mut r = Rasterizer::new(4, 3);
    r.fill_rect(0.25, 1.0, 2.25, 1.3);
    let c = r.coverage();
    let expect = [
        0.0, 0.0, 0.0, 0.0, 0.225, 0.3, 0.075, 0.0, 0.0, 0.0, 0.0, 0.0,
    ];
    for (i, (a, b)) in c.iter().zip(expect).enumerate() {
        assert!((a - b).abs() < 1e-6, "pixel {i}: {a} vs {b}");
    }
    // round(0.3 · 255) = 76.5 -> 76 or 77 depending on the f32 sum.
    assert!((76..=77).contains(&r.alpha()[5]), "{}", r.alpha()[5]);
}

#[test]
fn triangle_has_exact_area_and_pixels() {
    let mut p = Path::new();
    p.move_to(0.5, 0.5);
    p.line_to(9.7, 1.3);
    p.line_to(3.1, 8.9);
    let mut r = Rasterizer::new(10, 10);
    r.fill_path(&p, &Transform::IDENTITY, DEFAULT_TOLERANCE);
    let area = exact_area(&p);
    assert!((total(&r) - area).abs() < 1e-3, "{} vs {area}", total(&r));
    // A right triangle splitting one pixel along its diagonal.
    let mut t = Path::new();
    t.move_to(0.0, 0.0);
    t.line_to(1.0, 0.0);
    t.line_to(0.0, 1.0);
    let mut r = Rasterizer::new(2, 2);
    r.fill_path(&t, &Transform::IDENTITY, DEFAULT_TOLERANCE);
    assert!((r.coverage()[0] - 0.5).abs() < 1e-6);
    assert_eq!(r.coverage()[1], 0.0);
}

/// Exact area of a polygon's contours (shoelace), absolute.
fn polygon_area(poly: &Polygon) -> f64 {
    let mut a = 0.0;
    for c in poly.contours() {
        for (i, p) in c.iter().enumerate() {
            let q = c[(i + 1) % c.len()];
            a += (p.x as f64) * (q.y as f64) - (q.x as f64) * (p.y as f64);
        }
    }
    (a * 0.5).abs()
}

#[test]
fn circle_of_four_cubics_has_its_area() {
    for &radius in &[5.0f32, 15.0, 40.0] {
        let c = circle(radius + 1.3, radius + 1.7, radius);
        let size = (2.0 * radius + 4.0) as usize;
        let exact = exact_area(&c);
        let pi_r2 = std::f64::consts::PI * (radius as f64).powi(2);
        // The four-cubic circle itself is within 0.03% of πr².
        assert!((exact / pi_r2 - 1.0).abs() < 3e-4);
        for &tol in &[DEFAULT_TOLERANCE, 0.05, 0.005] {
            let mut r = Rasterizer::new(size, size);
            r.fill_path(&c, &Transform::IDENTITY, tol);
            let got = total(&r);
            // The rasterizer is exact: coverage = area of the flattened polygon.
            let mut poly = Polygon::new();
            crate::flatten::flatten(&c, &Transform::IDENTITY, tol, &mut poly);
            let flat = polygon_area(&poly);
            assert!(
                (got / flat - 1.0).abs() < 1e-4,
                "r={radius} tol={tol}: {got} vs {flat}"
            );
            // Chords cut inside the curve: the loss is at most the
            // perimeter times the tolerance.
            let loss_bound = 2.0 * std::f64::consts::PI * radius as f64 * tol as f64;
            assert!(
                got <= exact + 1e-3 && exact - got <= loss_bound,
                "r={radius} tol={tol}"
            );
            eprintln!(
                "circle r={radius} tol={tol}: area error {:+.4}% of πr²",
                (got / pi_r2 - 1.0) * 100.0
            );
        }
        // Fine flattening: the raster area is the circle's within 0.1%.
        let mut r = Rasterizer::new(size, size);
        r.fill_path(&c, &Transform::IDENTITY, 0.005);
        assert!((total(&r) / pi_r2 - 1.0).abs() < 1e-3, "r={radius}");
    }
}

#[test]
fn overlapping_contours_follow_non_zero_winding() {
    // Same direction: the overlap has winding 2 and counts once.
    let mut p = rect_path(1.0, 1.0, 7.0, 5.0, false);
    p.ops.extend(rect_path(4.0, 3.0, 9.0, 9.0, false).ops);
    let mut r = Rasterizer::new(10, 10);
    r.fill_path(&p, &Transform::IDENTITY, DEFAULT_TOLERANCE);
    let union = 24.0 + 30.0 - 6.0;
    assert!((total(&r) - union).abs() < 1e-4, "{}", total(&r));
    assert!((r.coverage()[4 * 10 + 5] - 1.0).abs() < 1e-6);
    // Opposite directions: the overlap has winding 0 and stays empty.
    let mut p = rect_path(1.0, 1.0, 7.0, 5.0, false);
    p.ops.extend(rect_path(4.0, 3.0, 9.0, 9.0, true).ops);
    let mut r = Rasterizer::new(10, 10);
    r.fill_path(&p, &Transform::IDENTITY, DEFAULT_TOLERANCE);
    assert!((total(&r) - (union - 6.0)).abs() < 1e-4, "{}", total(&r));
    assert_eq!(r.coverage()[4 * 10 + 5], 0.0);
}

#[test]
fn counter_wound_contour_cuts_a_hole() {
    for reverse in [false, true] {
        let mut p = rect_path(0.5, 0.5, 20.5, 20.5, reverse);
        p.ops
            .extend(rect_path(5.25, 5.25, 15.25, 15.25, !reverse).ops);
        let mut r = Rasterizer::new(22, 22);
        r.fill_path(&p, &Transform::IDENTITY, DEFAULT_TOLERANCE);
        assert!((total(&r) - 300.0).abs() < 1e-3, "{}", total(&r));
        assert_eq!(r.coverage()[10 * 22 + 10], 0.0);
        assert!((r.coverage()[2 * 22 + 2] - 1.0).abs() < 1e-6);
    }
    // A ring of cubics: outer circle minus a counter-wound inner one.
    let mut ring = circle(16.0, 16.0, 14.0);
    let inner = circle(16.0, 16.0, 8.0);
    let mut rev = Path::new();
    // Reverse the inner circle: walk its cubics backwards.
    let pts: Vec<(Point, Point, Point)> = inner
        .ops
        .iter()
        .filter_map(|o| match *o {
            PathOp::CubicTo(a, b, c) => Some((a, b, c)),
            _ => None,
        })
        .collect();
    let start = match inner.ops[0] {
        PathOp::MoveTo(p) => p,
        _ => unreachable!(),
    };
    rev.move_to(start.x, start.y);
    for i in (0..pts.len()).rev() {
        let end = if i == 0 { start } else { pts[i - 1].2 };
        rev.cubic_to(pts[i].1.x, pts[i].1.y, pts[i].0.x, pts[i].0.y, end.x, end.y);
    }
    ring.ops.extend(rev.ops);
    let mut r = Rasterizer::new(32, 32);
    r.fill_path(&ring, &Transform::IDENTITY, 0.02);
    let expect = std::f64::consts::PI * (14.0f64 * 14.0 - 8.0 * 8.0);
    assert!(
        (total(&r) / expect - 1.0).abs() < 1e-3,
        "{} vs {expect}",
        total(&r)
    );
    assert_eq!(r.coverage()[16 * 32 + 16], 0.0);
}

#[test]
fn very_thin_rules_keep_their_area() {
    for &(x0, y0, w, h) in &[
        (1.0, 4.85, 20.0, 0.3),
        (0.6, 2.0, 15.3, 0.3),
        (2.3, 7.9, 11.1, 0.12),
        (5.05, 0.5, 0.3, 9.0),
    ] {
        let mut r = Rasterizer::new(24, 12);
        r.fill_rect(x0, y0, x0 + w, y0 + h);
        let area = (w * h) as f64;
        assert!(
            (total(&r) - area).abs() < 1e-3,
            "{x0},{y0}: {} vs {area}",
            total(&r)
        );
        let alpha_sum: f64 = r.alpha().iter().map(|&a| a as f64 / 255.0).sum();
        // 8-bit rounding costs at most half a step per touched pixel.
        let touched = r.coverage().iter().filter(|&&c| c > 0.0).count() as f64;
        assert!((alpha_sum - area).abs() <= touched * 0.5 / 255.0 + 1e-9);
    }
}

#[test]
fn overlapping_glyph_and_rule_union_instead_of_cancelling() {
    // A shape wound "the other way" overlapping a rule still fills.
    let mut r = Rasterizer::new(10, 6);
    r.fill_path(
        &rect_path(1.0, 1.0, 5.0, 5.0, true),
        &Transform::IDENTITY,
        DEFAULT_TOLERANCE,
    );
    r.fill_rect(4.0, 2.0, 9.0, 3.0);
    assert!((total(&r) - (16.0 + 4.0)).abs() < 1e-4, "{}", total(&r));
    assert!((r.coverage()[2 * 10 + 4] - 1.0).abs() < 1e-6);
}

#[test]
fn shapes_outside_the_image_are_clipped_without_panic() {
    let mut r = Rasterizer::new(4, 4);
    r.fill_rect(-3.0, -2.0, 2.0, 2.0);
    r.fill_path(
        &rect_path(3.0, 3.0, 9.0, 9.0, false),
        &Transform::IDENTITY,
        DEFAULT_TOLERANCE,
    );
    let c = r.coverage();
    assert_eq!(c[0], 1.0);
    assert_eq!(c[3 * 4 + 3], 1.0);
    let mut empty = Rasterizer::new(0, 0);
    empty.fill_rect(0.0, 0.0, 1.0, 1.0);
    assert!(empty.alpha().is_empty());
}
