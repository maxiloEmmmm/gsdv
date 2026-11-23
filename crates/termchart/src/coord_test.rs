use super::*;
use crate::opt;

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
}

#[test]
fn cartesian_maps_to_plot_rect() {
    let (c, kind) = Coordinate::new(&Opt::Null, 10.0, 2.0, 40.0, 20.0, 0.5);
    assert!(!kind.polar);
    assert_eq!(c.map((0.0, 0.0)), (10.0, 2.0));
    assert_eq!(c.map((1.0, 1.0)), (50.0, 22.0));
    assert!(close(c.invert((30.0, 12.0)), (0.5, 0.5)));
}

#[test]
fn transpose_swaps_axes_like_g2() {
    let (c, kind) = Coordinate::new(
        &opt! {"transform" => vec![opt! {"type" => "transpose"}]},
        0.0,
        0.0,
        10.0,
        10.0,
        0.5,
    );
    assert!(kind.transposed);
    // G2 条形图：x（类别）从上到下，y（数值，值域 [1,0]）从左到右。
    assert!(close(c.map((0.0, 1.0)), (0.0, 0.0)));
    assert!(close(c.map((1.0, 1.0)), (0.0, 10.0)));
    assert!(close(c.map((0.0, 0.0)), (10.0, 0.0)));
    for p in [(0.2, 0.7), (0.9, 0.1)] {
        assert!(close(c.invert(c.map(p)), p));
    }
}

#[test]
fn polar_is_round_in_visual_space() {
    // 40 格宽、10 行高：视觉高 20，正方形边长 20 格宽 × 10 行。
    let (c, kind) = Coordinate::new(&opt! {"type" => "polar"}, 0.0, 0.0, 40.0, 10.0, 0.5);
    assert!(kind.polar);
    let ((cx, cy), r) = c.center();
    assert_eq!((cx, cy, r), (20.0, 5.0, 10.0));
    // y 值域 [1,0] 时最大值为 0 → 外圈；x=0 在正上方。
    let top = c.map((0.0, 0.0));
    assert!(close(top, (20.0, 0.0)), "{top:?}");
    let right = c.map((0.25, 0.0));
    assert!(close(right, (30.0, 5.0)), "{right:?}");
    for p in [(0.1, 0.3), (0.6, 0.8)] {
        let back = c.invert(c.map(p));
        assert!(close(back, p), "{p:?} → {back:?}");
    }
}

#[test]
fn theta_uses_y_as_angle() {
    let (c, kind) = Coordinate::new(
        &opt! {"type" => "theta", "innerRadius" => 0.5},
        0.0,
        0.0,
        20.0,
        10.0,
        0.5,
    );
    assert!(kind.theta && kind.transposed);
    // 饼图：y（值域 [1,0]）决定角度，x 决定半径（x=0 在外圈）。值为 0 的起点在正上方。
    let start = c.map((0.0, 1.0));
    assert!(close(start, (10.0, 0.0)), "{start:?}");
}

#[test]
fn polar_segments_are_subdivided() {
    let (c, _) = Coordinate::new(&opt! {"type" => "polar"}, 0.0, 0.0, 40.0, 20.0, 0.5);
    let mut out = Vec::new();
    c.map_segment((0.0, 0.0), (0.5, 0.0), &mut out);
    assert!(out.len() > 10, "半圆应细分成多段，实际 {}", out.len());
}

#[test]
fn polar_center_radius_honours_outer_radius() {
    let (c, _) = Coordinate::new(
        &opt! {"type" => "theta", "outerRadius" => 0.8},
        0.0,
        0.0,
        40.0,
        10.0,
        0.5,
    );
    let ((cx, cy), r) = c.center();
    assert_eq!((cx, cy), (20.0, 5.0));
    assert!((r - 8.0).abs() < 1e-9, "外半径 0.8 × 10 格：{r}");
    // 与扇形实际映射到的外圈一致。
    let d = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
        .iter()
        .map(|&p| {
            let e = c.map(p);
            (e.0 - cx).hypot((e.1 - cy) / 0.5)
        })
        .fold(0.0, f64::max);
    assert!((d - r).abs() < 1e-6, "{d} vs {r}");
}

#[test]
fn partial_arc_fits_its_bounding_box_instead_of_a_full_circle() {
    // 上半圆（-180°..0°）：只需要圆的上半部分，40 × 10 的绘图区里半径取满宽度的一半
    // （整圆时只有 10 行高可用、半径 10 格）。
    let spec = opt! {"type" => "polar", "startAngle" => -std::f64::consts::PI, "endAngle" => 0.0};
    let (c, _) = Coordinate::new(&spec, 0.0, 0.0, 40.0, 10.0, 0.5);
    let ((cx, cy), r) = c.center();
    assert!(
        (r - 20.0).abs() < 1e-9 && (cx - 20.0).abs() < 1e-9,
        "{cx} {cy} {r}"
    );
    assert!((cy - 10.0).abs() < 1e-9, "圆心在绘图区底边: {cy}");
    let left = c.map((0.0, 0.0));
    assert!(close(left, (0.0, 10.0)), "{left:?}");
    for p in [(0.1, 0.3), (0.6, 0.8)] {
        assert!(close(c.invert(c.map(p)), p));
    }
}

#[test]
fn helix_matches_antv_coord() {
    // @antv/coord 0.4.7：translate / reflect.y / helix(0.2π, 6.5π, 0.1, 1)，608×496。
    let spec = opt! {"type" => "helix", "startAngle" => 0.2 * PI, "endAngle" => 6.5 * PI, "innerRadius" => 0.1};
    let (c, _) = Coordinate::new(&spec, 0.0, 0.0, 608.0, 496.0, 1.0);
    let ((cx, cy), _) = c.center();
    let r = |p: (f64, f64)| {
        let (x, y) = c.map(p);
        ((x - cx).hypot(y - cy) / 248.0 * 1e3).round() / 1e3
    };
    // r = b·θ + 0.1 + 0.99·d·(1 - y)，d = 0.9 / 4.25，b = d / 2π。
    assert_eq!(r((0.0, 1.0)), 0.121);
    assert_eq!(r((0.0, 0.0)), 0.331);
    assert_eq!(r((1.0, 1.0)), 0.788);
    for p in [(0.1, 0.3), (0.6, 0.8)] {
        assert!(close(c.invert(c.map(p)), p), "{p:?}");
    }
}
