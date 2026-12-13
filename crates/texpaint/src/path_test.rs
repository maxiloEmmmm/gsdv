use super::*;

#[test]
fn bbox_uses_cubic_extrema_not_control_points() {
    let mut p = Path::new();
    p.move_to(0.0, 0.0);
    p.cubic_to(0.0, 4.0, 4.0, 4.0, 4.0, 0.0);
    let bb = p.bbox().unwrap();
    assert_eq!(bb.min, Point::new(0.0, 0.0));
    assert!((bb.max.x - 4.0).abs() < 1e-6);
    assert!((bb.max.y - 3.0).abs() < 1e-6, "{bb:?}");
}

#[test]
fn bbox_matches_dense_sampling_on_skewed_cubics() {
    let mut seed = 7u64;
    let mut rnd = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as f32 / (1u64 << 31) as f32) * 1000.0 - 500.0
    };
    for _ in 0..500 {
        let pts: Vec<Point> = (0..4).map(|_| Point::new(rnd(), rnd())).collect();
        let mut p = Path::new();
        p.move_to(pts[0].x, pts[0].y);
        p.cubic_to(pts[1].x, pts[1].y, pts[2].x, pts[2].y, pts[3].x, pts[3].y);
        let bb = p.bbox().unwrap();
        let (mut lo, mut hi) = (pts[0], pts[0]);
        for i in 0..=4000 {
            let q = cubic_point(pts[0], pts[1], pts[2], pts[3], i as f32 / 4000.0);
            lo = Point::new(lo.x.min(q.x), lo.y.min(q.y));
            hi = Point::new(hi.x.max(q.x), hi.y.max(q.y));
        }
        // Sampling can only find less than the true extremum.
        let tol = 0.05;
        assert!(
            bb.min.x <= lo.x + 1e-3 && bb.min.x >= lo.x - tol,
            "{bb:?} {lo:?}"
        );
        assert!(
            bb.min.y <= lo.y + 1e-3 && bb.min.y >= lo.y - tol,
            "{bb:?} {lo:?}"
        );
        assert!(
            bb.max.x >= hi.x - 1e-3 && bb.max.x <= hi.x + tol,
            "{bb:?} {hi:?}"
        );
        assert!(
            bb.max.y >= hi.y - 1e-3 && bb.max.y <= hi.y + tol,
            "{bb:?} {hi:?}"
        );
    }
}

#[test]
fn bbox_ignores_trailing_move_and_empty_path() {
    let mut p = Path::new();
    assert_eq!(p.bbox(), None);
    p.rect(1.0, 2.0, 3.0, 5.0);
    p.move_to(100.0, 100.0);
    let bb = p.bbox().unwrap();
    assert_eq!(bb.min, Point::new(1.0, 2.0));
    assert_eq!(bb.max, Point::new(3.0, 5.0));
}

#[test]
fn glyph_transform_flips_y() {
    let t = Transform::glyph(0.01, 5.0, 20.0);
    assert_eq!(t.apply(Point::new(100.0, 700.0)), Point::new(6.0, 13.0));
    let r = t.rect(Rect {
        min: Point::new(0.0, 0.0),
        max: Point::new(100.0, 700.0),
    });
    assert_eq!(r.min, Point::new(5.0, 13.0));
    assert_eq!(r.max, Point::new(6.0, 20.0));
}
