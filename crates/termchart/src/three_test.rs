use super::*;
use crate::opt;
use crate::{Chart, ChartState, Input};
use std::time::Instant;

fn front(depth: f64) -> Projection {
    Projection::new(
        &opt! {"depth" => depth},
        (0.0, 0.0),
        (0.0, 0.0, 40.0, 20.0),
        0.5,
    )
}

#[test]
fn default_camera_is_g_front_orthographic_view() {
    let p = front(400.0);
    let (l, _, _) = p.project((0.0, 0.5, 0.5));
    let (r, _, _) = p.project((1.0, 0.5, 0.5));
    let (_, top, _) = p.project((0.5, 0.0, 0.5));
    let (_, bottom, _) = p.project((0.5, 1.0, 0.5));
    assert!(l < r, "x 向右");
    assert!(top < bottom, "归一化 y = 0（最大值）在上面");
    // 正交：z 不改变屏幕位置，只改变深度（z 大的离相机近）。
    let (a, b) = (p.project((0.5, 0.5, 0.0)), p.project((0.5, 0.5, 1.0)));
    assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
    assert!(b.2 < a.2);
}

#[test]
fn camera_replays_g_calls_in_order() {
    let c = Camera::from_opt(&opt! {"calls" => vec![
        Opt::Arr(vec!["setPerspective".into(), 0.1.into(), 5000.0.into(), 45.0.into(), 1.0.into()]),
        Opt::Arr(vec!["rotate".into(), (-40.0).into(), 30.0.into(), 0.0.into()]),
        Opt::Arr(vec!["dolly".into(), 70.0.into()]),
    ]});
    assert!(c.perspective);
    assert_eq!((c.yaw, c.pitch), (-40.0, 30.0));
    assert!((c.distance - 850.0).abs() < 1e-9, "dolly 70 = 距离的 70%");
}

#[test]
fn elevation_shows_the_top_and_azimuth_turns_the_scene() {
    let above = Projection::new(
        &opt! {"depth" => 400.0, "camera" => opt!{"rotate" => vec![-40.0, 30.0, 0.0]}},
        (0.0, 0.0),
        (0.0, 0.0, 40.0, 20.0),
        0.5,
    );
    // 仰角 30°：顶面朝向相机，底面背对。
    assert!(above.facing(V3(0.0, 1.0, 0.0), V3::default()));
    assert!(!above.facing(V3(0.0, -1.0, 0.0), V3::default()));
    // 方位角 -40°：从左前方看，左侧面（-x）可见、右侧面不可见，z 轴朝右下方伸出。
    assert!(above.facing(V3(-1.0, 0.0, 0.0), V3::default()));
    assert!(!above.facing(V3(1.0, 0.0, 0.0), V3::default()));
    let (z0, z1) = (
        above.project((0.5, 1.0, 0.0)),
        above.project((0.5, 1.0, 1.0)),
    );
    assert!(z1.0 > z0.0 && z1.1 > z0.1);
    // 投影后的场景放在绘图区里。
    for i in 0..8 {
        let n = (
            f64::from(i & 1),
            f64::from((i >> 1) & 1),
            f64::from((i >> 2) & 1),
        );
        let (x, y, _) = above.project(n);
        assert!(
            (0.0..=40.0).contains(&x) && (0.0..=20.0).contains(&y),
            "{n:?} → ({x}, {y})"
        );
    }
}

#[test]
fn jet_runs_from_blue_to_red() {
    assert_eq!(jet(0.0), Rgb(0, 0, 128));
    assert_eq!(jet(1.0), Rgb(128, 0, 0));
    assert!(jet(0.5).1 > 200);
}

const BARS: &str = r#"{
  "type": "interval3D",
  "data": [{"x": "a", "z": "p", "y": 3}, {"x": "b", "z": "p", "y": 5}, {"x": "a", "z": "q", "y": 2}, {"x": "b", "z": "q", "y": 4}],
  "encode": {"x": "x", "y": "y", "z": "z", "color": "x"},
  "coordinate": {"type": "cartesian3D"},
  "depth": 400,
  "camera": {"rotate": [-40, 30, 0]},
  "legend": false
}"#;

#[test]
fn interval3d_draws_bars_far_to_near_with_axes() {
    let mut c = Chart::from_json(BARS).unwrap();
    let r = c
        .render(60, 24, &ChartState::default(), Instant::now())
        .clone();
    let plan = c.plan().unwrap();
    let view = &plan.views[0];
    let proj = view.coord.three.as_deref().expect("3D 投影");
    // 图元按深度从远到近排列（画家算法），id 与下标一致。
    let depths: Vec<f64> = plan
        .elements
        .iter()
        .map(|e| {
            let sum: f64 = e
                .norm
                .iter()
                .zip(&e.z)
                .map(|(&(x, y), &z)| proj.project((x, y, z)).2)
                .sum();
            sum / e.norm.len() as f64
        })
        .collect();
    assert!(depths.windows(2).all(|w| w[0] >= w[1] - 1e-9), "{depths:?}");
    assert!(
        plan.elements
            .iter()
            .enumerate()
            .all(|(i, e)| e.id as usize == i)
    );
    let text = r.to_plain();
    for label in ["a", "b", "p", "q"] {
        assert!(
            text.split_whitespace().any(|w| w == label),
            "缺 {label}\n{text}"
        );
    }
    // 图元画出来了，且能命中。
    let hits = (0..r.height())
        .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| r.hit(x, y).is_some())
        .count();
    assert!(hits > 20, "{text}");
}

#[test]
fn dragging_a_3d_view_rotates_the_camera() {
    let mut c = Chart::from_json(BARS).unwrap();
    let mut state = ChartState::default();
    c.render(60, 24, &state, Instant::now());
    let (px, py, pw, ph) = c.plan().unwrap().views[0].plot;
    let (x, y) = ((px + pw / 2.0) as u16, (py + ph / 2.0) as u16);
    for input in [
        Input::DragStart(x, y),
        Input::Drag(x + 10, y),
        Input::DragEnd(x + 10, y),
    ] {
        for a in c.handle(&state, input) {
            state.apply(a);
        }
    }
    let (yaw, pitch) = state.rotation[&0];
    assert!((yaw - 330.0).abs() < 1e-9 && pitch == 0.0, "{yaw} {pitch}");
    assert!(state.orbit.is_none());
    let before = c.plan().unwrap().elements[0].bbox;
    c.render(60, 24, &state, Instant::now());
    assert_ne!(c.plan().unwrap().elements[0].bbox, before, "旋转后重新投影");
}

#[test]
fn surface3d_colours_quads_by_height() {
    let mut rows = Vec::new();
    for i in 0..6 {
        for j in 0..6 {
            rows.push(format!(r#"{{"x": {i}, "y": {j}, "z": {}}}"#, i * j));
        }
    }
    let spec = format!(
        r#"{{"type": "surface3D", "data": [{}], "encode": {{"x": "x", "y": "y", "z": "z"}},
            "coordinate": {{"type": "cartesian3D"}}, "depth": 300,
            "camera": {{"rotate": [30, 30, 0]}}}}"#,
        rows.join(",")
    );
    let mut c = Chart::from_json(&spec).unwrap();
    let r = c.render(60, 24, &ChartState::default(), Instant::now());
    let mut colours = std::collections::HashSet::new();
    for y in 0..r.height() {
        for x in 0..r.width() {
            if let Some(fg) = r.cell(x, y).fg.filter(|_| r.hit(x, y).is_some()) {
                colours.insert(fg);
            }
        }
    }
    assert!(colours.len() > 4, "按高度着色：{colours:?}");
}
