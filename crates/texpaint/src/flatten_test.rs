use super::*;

/// Distance from `p` to the segment `a b`.
fn seg_dist(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (qx, qy) = (a.x + t * dx - p.x, a.y + t * dy - p.y);
    (qx * qx + qy * qy).sqrt()
}

#[test]
fn wang_segment_count_example() {
    let n = cubic_segments(
        Point::new(0.0, 0.0),
        Point::new(0.0, 30.0),
        Point::new(30.0, 30.0),
        Point::new(30.0, 0.0),
        0.2,
    );
    assert_eq!(n, 13);
    let line = cubic_segments(
        Point::new(0.0, 0.0),
        Point::new(1.0, 1.0),
        Point::new(2.0, 2.0),
        Point::new(3.0, 3.0),
        0.2,
    );
    assert_eq!(line, 1);
}

#[test]
fn error_bound_holds_on_random_cubics() {
    let mut seed = 11u64;
    let mut rnd = |span: f32| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as f32 / (1u64 << 31) as f32) * span
    };
    let mut worst_ratio = 0.0f32;
    for i in 0..2000 {
        // Glyph-sized to formula-sized curves, tolerances around the default.
        let span = [5.0, 30.0, 200.0][i % 3];
        let tol = [0.05, 0.2, 0.5][(i / 3) % 3];
        let p: Vec<Point> = (0..4).map(|_| Point::new(rnd(span), rnd(span))).collect();
        let mut path = Path::new();
        path.move_to(p[0].x, p[0].y);
        path.cubic_to(p[1].x, p[1].y, p[2].x, p[2].y, p[3].x, p[3].y);
        let mut poly = Polygon::new();
        flatten(&path, &Transform::IDENTITY, tol, &mut poly);
        let pts = &poly.points;
        let n = pts.len() - 1;
        // Every curve point lies within `tol` of the chord of its piece.
        for k in 0..=2000 {
            let t = k as f32 / 2000.0;
            let q = cubic_point(p[0], p[1], p[2], p[3], t);
            let piece = ((t * n as f32) as usize).min(n - 1);
            let d = seg_dist(q, pts[piece], pts[piece + 1]);
            worst_ratio = worst_ratio.max(d / tol);
            assert!(d <= tol * 1.001 + 1e-4, "cubic {i}: {d} > {tol}");
        }
    }
    // The bound is tight enough to matter (not vacuous).
    assert!(worst_ratio > 0.3, "worst error / tolerance = {worst_ratio}");
}

#[test]
fn contours_split_at_move_to() {
    let mut path = Path::new();
    path.rect(0.0, 0.0, 1.0, 1.0);
    path.rect(2.0, 2.0, 3.0, 3.0);
    let mut poly = Polygon::new();
    flatten(&path, &Transform::IDENTITY, 0.2, &mut poly);
    let c: Vec<&[Point]> = poly.contours().collect();
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].len(), 4);
    assert_eq!(c[1][0], Point::new(2.0, 2.0));
}
