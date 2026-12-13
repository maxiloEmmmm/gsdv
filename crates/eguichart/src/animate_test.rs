use super::*;
use crate::scene::MarkerShape;

#[test]
fn lut_samples_the_same_curve_as_termchart() {
    // TUI（termchart 逐帧求值）与 GUI（eguichart CPU / GPU 查 LUT）用同一条曲线：采样点逐位相同，中间线性插值。
    for name in [
        termchart::animate::DEFAULT_EASING,
        DEFAULT_EASING,
        "ease",
        "ease-in",
        "ease-in-out",
        "easeOutBounce",
        "steps(4)",
        "spring",
        "cubicInOut",
    ] {
        let t = lut(name);
        for (i, v) in t.iter().enumerate() {
            let x = i as f64 / (LUT_SIZE - 1) as f64;
            assert_eq!(*v, termchart::animate::ease(name, x) as f32, "{name} @ {i}");
        }
        for raw in [0.1f32, 0.3, 0.8] {
            let want = termchart::animate::ease(name, f64::from(raw)) as f32;
            assert!((lut_at(&t, raw) - want).abs() < 2e-3, "{name} @ {raw}");
        }
    }
    let t = lut(termchart::animate::DEFAULT_EASING);
    assert!((lut_at(&t, 0.5) - 0.5).abs() < 1e-6);
    // GUI 照 G2：不写 easing 就是 linear（终端是 in-out-cubic）。
    assert_eq!(DEFAULT_EASING, "linear");
    assert!((lut_at(&lut(DEFAULT_EASING), 0.25) - 0.25).abs() < 1e-6);
}

#[test]
fn slot_progress_respects_delay_and_zero_duration() {
    let s = Slot::new(100.0, 200.0, 0);
    assert_eq!(s.raw(50.0), 0.0);
    assert_eq!(s.raw(200.0), 0.5);
    assert_eq!(s.raw(400.0), 1.0);
    let z = Slot::new(100.0, 0.0, 0);
    assert_eq!(z.raw(99.0), 0.0);
    assert_eq!(z.raw(100.0), 1.0);
}

#[test]
fn lerp_prim_interpolates_rect_sector_and_markers() {
    let a = Prim::Rect {
        rect: Rect::from_min_max(pos2(0.0, 100.0), pos2(10.0, 100.0)),
        radius: [0.0; 4],
        fill: Some(Color32::RED),
        stroke: None,
    };
    let b = Prim::Rect {
        rect: Rect::from_min_max(pos2(0.0, 20.0), pos2(10.0, 100.0)),
        radius: [4.0; 4],
        fill: Some(Color32::BLUE),
        stroke: None,
    };
    let Prim::Rect { rect, radius, .. } = lerp_prim(&a, &b, 0.5) else {
        panic!()
    };
    assert_eq!(rect.min.y, 60.0);
    assert_eq!(radius, [2.0; 4]);
    let s = |a1: f32| Sector {
        center: pos2(50.0, 50.0),
        r0: 0.0,
        r1: 40.0,
        a0: 0.0,
        a1,
        corner: 0.0,
        fill: Some(Color32::RED),
        stroke: None,
    };
    let pa = Prim::Sector {
        sector: s(0.0),
        pts: Vec::new(),
        stroke: None,
    };
    let pb = Prim::Sector {
        sector: s(2.0),
        pts: Vec::new(),
        stroke: None,
    };
    let Prim::Sector { sector, pts, .. } = lerp_prim(&pa, &pb, 0.25) else {
        panic!()
    };
    assert_eq!(sector.a1, 0.5);
    assert!(pts.len() > 3, "CPU polygon regenerated");
    let m = |r: f32, x: f32| Marker {
        shape: MarkerShape::Circle,
        center: pos2(x, 0.0),
        radius: r,
        fill: Some(Color32::RED),
        stroke: None,
        paint: 0,
    };
    let Prim::Markers(list) = lerp_prim(
        &Prim::Markers(vec![m(0.0, 0.0)]),
        &Prim::Markers(vec![m(4.0, 10.0)]),
        0.5,
    ) else {
        panic!()
    };
    assert_eq!((list[0].radius, list[0].center.x), (2.0, 5.0));
}

#[test]
fn resample_pair_gives_equal_counts_with_aligned_winding() {
    let rect = vec![
        pos2(0.0, 0.0),
        pos2(10.0, 0.0),
        pos2(10.0, 10.0),
        pos2(0.0, 10.0),
    ];
    let circle_ccw: Vec<Pos2> = circle(pos2(5.0, 5.0), 5.0).into_iter().rev().collect();
    let (a, b) = resample_pair(&rect, &circle_ccw);
    assert_eq!(a.len(), b.len());
    assert!(a.len() >= 48);
    assert_eq!(signed_area(&a) < 0.0, signed_area(&b) < 0.0);
}

#[test]
fn path_truncation_cuts_midway_and_area_table_maps_x_to_length() {
    let pts = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0)];
    let t = truncate(&pts, 15.0);
    assert_eq!(t, vec![pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 5.0)]);
    let mut s = Slot::new(0.0, 300.0, 0);
    s.path_x = Some(vec![[0.0, 0.0], [10.0, 10.0], [20.0, 30.0]].into());
    assert_eq!(s.s_at_x(15.0), 20.0);
    assert_eq!(s.x_at_s(20.0), 15.0);
}

#[test]
fn stream_shift_keeps_overlap_and_shows_new_points_directly() {
    let style = LineStyle::solid(1.0, Color32::RED);
    let old = Prim::Stroke {
        pts: vec![pos2(0.0, 0.0), pos2(1.0, 1.0)],
        closed: false,
        style: style.clone(),
    };
    let new = Prim::Stroke {
        pts: vec![pos2(0.0, 5.0), pos2(1.0, 5.0), pos2(2.0, 5.0)],
        closed: false,
        style,
    };
    let Some(Prim::Stroke { pts, .. }) = stream_shift(&old, &new) else {
        panic!()
    };
    assert_eq!(pts, vec![pos2(0.0, 5.0), pos2(0.0, 0.0), pos2(1.0, 1.0)]);
}

#[test]
fn anim_frame_without_animation_falls_back_to_static() {
    let mut a = Anim::default();
    let now = Instant::now();
    assert!(a.next_frame(now).is_none());
    a.start(None, now);
    assert!(a.ms(now).is_none());
    // 冻结超过上限后不再要求重画（后台任务丢了也不会一直停着）。
    a.freeze = Some(now);
    assert!(a.next_frame(now + FREEZE_LIMIT * 2).is_none());
}
