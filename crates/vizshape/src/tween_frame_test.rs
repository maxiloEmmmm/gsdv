use crate::geom::{
    Curve, Geometry, Keys, LineKind, Marker, Paint, Point, Prim, Rect, Role, ShapeKind, Stroke,
    Symbol,
};
use crate::motion::{Ease, Motion};
use crate::style::Rgb;
use crate::tween::{Cause, SNAPSHOT_MIN_ALPHA, TweenOpts, same_structure, tween};
use std::sync::Arc;

/// 节点形状：中心 `(cx, cy)`、20×20、填充 `fill`。
fn shape(i: usize, cx: f64, cy: f64, fill: Rgb) -> Prim {
    Prim::Shape {
        rect: Rect::new(cx - 10.0, cy - 10.0, 20.0, 20.0),
        kind: ShapeKind::Node(Symbol::Rect),
        paint: Paint {
            fill: Some(fill),
            ..Paint::default()
        },
        role: Role::Node(i),
    }
}

/// 边折线。
fn edge(i: usize, pts: &[(f64, f64)]) -> Prim {
    Prim::Path {
        points: pts.iter().map(|&(x, y)| Point::new(x, y)).collect(),
        stroke: Stroke {
            kind: LineKind::Solid,
            color: None,
            width: Some(1.0),
        },
        start: Marker::None,
        end: Marker::Arrow,
        role: Role::Edge(i),
    }
}

/// 线性缓动的 G6 默认表。
fn linear() -> Arc<Motion> {
    let mut m = Motion::g6_default();
    for s in [&mut m.node, &mut m.edge, &mut m.combo] {
        for st in s.stages.iter_mut().flatten() {
            for e in st.iter_mut() {
                e.timing.ease = Ease::Linear;
            }
        }
    }
    Arc::new(m)
}

/// 几何：图元 + 节点 / 边 id，线性动效。
fn geom(prims: Vec<Prim>, nodes: &[&str], edges: &[&str]) -> Geometry {
    Geometry {
        width: 300.0,
        height: 200.0,
        prims,
        curve: Curve::Linear,
        keys: Keys {
            nodes: nodes.iter().map(|s| Arc::from(*s)).collect(),
            edges: edges.iter().map(|s| Arc::from(*s)).collect(),
            clusters: Vec::new(),
        },
        motion: Some(linear()),
        ..Geometry::default()
    }
}

/// 形状外框中心。
fn center(p: &Prim) -> Point {
    match p {
        Prim::Shape { rect, .. } => rect.center(),
        _ => panic!("不是形状"),
    }
}

#[test]
fn frame_interpolates_position_color_and_alpha() {
    let from = geom(vec![shape(0, 0.0, 0.0, Rgb(0, 0, 0))], &["a"], &[]);
    let to = geom(
        vec![
            shape(0, 100.0, 0.0, Rgb(200, 100, 0)),
            shape(1, 0.0, 50.0, Rgb(1, 1, 1)),
        ],
        &["a", "b"],
        &[],
    );
    let tw = tween(&from, &to, Cause::Data, TweenOpts::default()).expect("有过渡");
    let (mut g, mut alpha) = (Geometry::default(), Vec::new());
    tw.frame_into(250.0, &mut g, &mut alpha);
    assert_eq!(center(&g.prims[0]), Point::new(25.0, 0.0));
    let Prim::Shape { paint, .. } = &g.prims[0] else {
        unreachable!()
    };
    assert_eq!(paint.fill, Some(Rgb(50, 25, 0)));
    assert_eq!(alpha, vec![1.0, 0.25]);
    tw.frame_into(-5.0, &mut g, &mut alpha);
    assert_eq!(g.prims, tw.from.prims);
    tw.frame_into(5000.0, &mut g, &mut alpha);
    assert_eq!(g.prims, tw.to.prims);
    assert_eq!(alpha, vec![1.0, 1.0]);
}

#[test]
fn steady_frames_reuse_the_output_allocations() {
    let from = geom(
        vec![
            shape(0, 0.0, 0.0, Rgb(0, 0, 0)),
            edge(0, &[(0.0, 0.0), (50.0, 50.0)]),
        ],
        &["a"],
        &["e"],
    );
    let to = geom(
        vec![
            shape(0, 100.0, 0.0, Rgb(0, 0, 0)),
            edge(0, &[(100.0, 0.0), (100.0, 40.0), (150.0, 50.0)]),
        ],
        &["a"],
        &["e"],
    );
    let tw = tween(&from, &to, Cause::Data, TweenOpts::default()).expect("有过渡");
    let (mut g, mut alpha) = (Geometry::default(), Vec::new());
    tw.frame_into(100.0, &mut g, &mut alpha);
    let ptrs = |g: &Geometry, a: &Vec<f32>| {
        let path = match &g.prims[1] {
            Prim::Path { points, .. } => points.as_ptr(),
            _ => panic!("边"),
        };
        (g.prims.as_ptr(), path, a.as_ptr())
    };
    let before = ptrs(&g, &alpha);
    for k in 2..10 {
        tw.frame_into(k as f32 * 100.0, &mut g, &mut alpha);
        assert_eq!(ptrs(&g, &alpha), before);
    }
}

#[test]
fn snapshot_drops_leaving_and_faint_prims_and_resumes() {
    let from = geom(
        vec![
            shape(0, 0.0, 0.0, Rgb(0, 0, 0)),
            shape(1, 0.0, 100.0, Rgb(0, 0, 0)),
        ],
        &["a", "gone"],
        &[],
    );
    let to = geom(
        vec![
            shape(0, 100.0, 0.0, Rgb(0, 0, 0)),
            shape(1, 200.0, 100.0, Rgb(0, 0, 0)),
        ],
        &["a", "new"],
        &[],
    );
    let tw = tween(&from, &to, Cause::Data, TweenOpts::default()).expect("有过渡");
    // 0.3：新节点透明度 0.3 < 0.5 当作还没出现；退场的 gone 丢掉。
    let snap = tw.snapshot(300.0);
    assert_eq!(snap.prims.len(), 1);
    assert!((center(&snap.prims[0]).x - 30.0).abs() < 1e-4);
    assert_eq!(snap.keys, tw.to.keys);
    // 0.7：新节点保留。
    let snap = tw.snapshot(700.0);
    assert_eq!(snap.prims.len(), 2);
    assert!((center(&snap.prims[0]).x - 70.0).abs() < 1e-4);
    const { assert!(0.7 >= SNAPSHOT_MIN_ALPHA) };
    // 以快照为起点继续：t=0 帧就是快照。
    let to2 = geom(
        vec![
            shape(0, 0.0, 0.0, Rgb(0, 0, 0)),
            shape(1, 200.0, 100.0, Rgb(0, 0, 0)),
        ],
        &["a", "new"],
        &[],
    );
    let tw2 = tween(&snap, &to2, Cause::Data, TweenOpts::default()).expect("有过渡");
    assert!(same_structure(&tw2.from, &tw2.to));
    let (mut g, mut alpha) = (Geometry::default(), Vec::new());
    tw2.frame_into(0.0, &mut g, &mut alpha);
    assert_eq!(g.prims, snap.prims);
    assert_eq!(alpha, vec![1.0, 1.0]);
}

#[test]
fn same_structure_checks_shape_text_and_point_counts() {
    let a = geom(vec![shape(0, 0.0, 0.0, Rgb(0, 0, 0))], &[], &[]);
    let mut moved = geom(vec![shape(0, 50.0, 9.0, Rgb(9, 9, 9))], &[], &[]);
    assert!(same_structure(&a, &moved));
    if let Prim::Shape { kind, .. } = &mut moved.prims[0] {
        *kind = ShapeKind::Node(Symbol::Circle);
    }
    assert!(!same_structure(&a, &moved));
    let p2 = geom(vec![edge(0, &[(0.0, 0.0), (1.0, 1.0)])], &[], &[]);
    let p3 = geom(
        vec![edge(0, &[(0.0, 0.0), (1.0, 1.0), (2.0, 0.0)])],
        &[],
        &[],
    );
    assert!(!same_structure(&p2, &p3));
    let mut curved = p2.clone();
    curved.curve = Curve::Basis;
    assert!(!same_structure(&p2, &curved));
    let mut no_fill = a.clone();
    if let Prim::Shape { paint, .. } = &mut no_fill.prims[0] {
        paint.fill = None;
    }
    assert!(!same_structure(&a, &no_fill));
}
