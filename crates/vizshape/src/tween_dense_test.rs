use super::*;

/// 元组 → 点。
fn pts(v: &[(f64, f64)]) -> Vec<Point> {
    v.iter().map(|&(x, y)| Point::new(x, y)).collect()
}

#[test]
fn densify_splits_the_longest_segment_first() {
    let mut p = pts(&[(0.0, 0.0), (10.0, 0.0), (10.0, 2.0)]);
    densify(&mut p, 4, false);
    assert_eq!(p, pts(&[(0.0, 0.0), (5.0, 0.0), (10.0, 0.0), (10.0, 2.0)]));
}

#[test]
fn densify_divides_a_segment_evenly() {
    let mut p = pts(&[(0.0, 0.0), (9.0, 0.0)]);
    densify(&mut p, 4, false);
    assert_eq!(p, pts(&[(0.0, 0.0), (3.0, 0.0), (6.0, 0.0), (9.0, 0.0)]));
}

#[test]
fn densify_closed_uses_the_closing_segment() {
    // 三角形最长的边是首尾相连的那条（(1,10) → (0,0)）。
    let mut p = pts(&[(0.0, 0.0), (1.0, 0.0), (1.0, 10.0)]);
    densify(&mut p, 4, true);
    assert_eq!(p.len(), 4);
    assert_eq!(p[3], Point::new(0.5, 5.0));
}

#[test]
fn match_counts_pads_the_shorter_side_only() {
    let mut a = pts(&[(0.0, 0.0), (4.0, 0.0)]);
    let mut b = pts(&[(0.0, 0.0), (0.0, 4.0), (4.0, 4.0), (4.0, 0.0)]);
    let b0 = b.clone();
    match_counts(&mut a, &mut b, false);
    assert_eq!(a.len(), 4);
    assert_eq!(b, b0);
    // 一个点：复制。
    let mut one = pts(&[(1.0, 1.0)]);
    densify(&mut one, 3, false);
    assert_eq!(one, pts(&[(1.0, 1.0), (1.0, 1.0), (1.0, 1.0)]));
}
