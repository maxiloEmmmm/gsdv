use super::*;
use egui::{Color32, pos2};

/// 取出线段两端。
fn ends(shapes: &[Shape]) -> Vec<[Pos2; 2]> {
    shapes
        .iter()
        .filter_map(|s| match s {
            Shape::LineSegment { points, .. } => Some(*points),
            _ => None,
        })
        .collect()
}

#[test]
fn zero_phase_matches_egui_dashed_line() {
    let path = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 7.0)];
    let stroke = Stroke::new(1.0, Color32::BLACK);
    let mut ours = Vec::new();
    cut(&path, Dash::fixed(3.0, 2.0), 0.0, stroke, &mut ours);
    let theirs = Shape::dashed_line(&path, stroke, 3.0, 2.0);
    let (a, b) = (ends(&ours), ends(&theirs));
    assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
    for (x, y) in a.iter().zip(&b) {
        for k in 0..2 {
            assert!((x[k] - y[k]).length() < 1e-4, "{a:?} vs {b:?}");
        }
    }
}

#[test]
fn phase_shifts_dashes_along_the_path() {
    let path = [pos2(0.0, 0.0), pos2(10.0, 0.0)];
    let stroke = Stroke::new(1.0, Color32::BLACK);
    let mut out = Vec::new();
    cut(&path, Dash::fixed(3.0, 2.0), 1.0, stroke, &mut out);
    let e = ends(&out);
    // 实段起点在 1、6（以及 -4 的尾巴 [0, -1] 不存在）。
    assert_eq!(e.len(), 2, "{e:?}");
    assert!((e[0][0].x - 1.0).abs() < 1e-4 && (e[0][1].x - 4.0).abs() < 1e-4);
    assert!((e[1][0].x - 6.0).abs() < 1e-4 && (e[1][1].x - 9.0).abs() < 1e-4);
    // 相位 -1：第一段从路径起点开始被截断。
    let mut out = Vec::new();
    cut(&path, Dash::fixed(3.0, 2.0), -1.0, stroke, &mut out);
    let e = ends(&out);
    assert!(
        (e[0][0].x).abs() < 1e-4 && (e[0][1].x - 2.0).abs() < 1e-4,
        "{e:?}"
    );
}

#[test]
fn no_gap_draws_one_solid_line() {
    let path = [pos2(0.0, 0.0), pos2(10.0, 0.0)];
    let mut out = Vec::new();
    cut(
        &path,
        Dash::fixed(3.0, 0.0),
        0.0,
        Stroke::new(1.0, Color32::BLACK),
        &mut out,
    );
    assert_eq!(out.len(), 1);
    assert!(matches!(out[0], Shape::Path(_)));
}
