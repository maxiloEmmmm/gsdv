use crate::geom::{
    Align, Curve, Font, FontSize, Geometry, Keys, LineKind, Marker, Paint, Point, Prim, Rect, Role,
    ShapeKind, Stroke, Symbol,
};
use crate::motion::{Effect, Fields, Motion, Stage, Timing};
use crate::style::Rgb;
use crate::text::Label;
use crate::tween::{Cause, MIN_SCALE, Tween, TweenOpts, same_structure, tween};
use std::sync::Arc;

/// 节点：40×20 的矩形 + 同框的文字，中心在 `(cx, cy)`。
fn node(i: usize, cx: f64, cy: f64, text: &str) -> [Prim; 2] {
    let rect = Rect::new(cx - 20.0, cy - 10.0, 40.0, 20.0);
    [
        Prim::Shape {
            rect,
            kind: ShapeKind::Node(Symbol::Rect),
            paint: Paint {
                fill: Some(Rgb(200, 200, 255)),
                ..Paint::default()
            },
            role: Role::Node(i),
        },
        Prim::Text {
            rect,
            label: Label::plain(text),
            align: Align::Center,
            font: Font::regular(FontSize::px(12.0)),
            color: None,
            background: false,
            angle: 0.0,
            role: Role::Node(i),
        },
    ]
}

/// 边：折线 + 末端箭头。
fn edge(i: usize, pts: &[(f64, f64)]) -> Prim {
    Prim::Path {
        points: pts.iter().map(|&(x, y)| Point::new(x, y)).collect(),
        stroke: Stroke {
            kind: LineKind::Solid,
            color: Some(Rgb(0, 0, 0)),
            width: Some(1.0),
        },
        start: Marker::None,
        end: Marker::Arrow,
        role: Role::Edge(i),
    }
}

/// 几何：图元、节点 id、边 id（空表示没有 keys），G6 默认动效、曲线 `Linear`。
fn geom(prims: Vec<Prim>, nodes: &[&str], edges: &[&str]) -> Geometry {
    Geometry {
        width: 400.0,
        height: 300.0,
        prims,
        curve: Curve::Linear,
        keys: Keys {
            nodes: nodes.iter().map(|s| Arc::from(*s)).collect(),
            edges: edges.iter().map(|s| Arc::from(*s)).collect(),
            clusters: Vec::new(),
        },
        motion: Some(Arc::new(Motion::g6_default())),
        ..Geometry::default()
    }
}

/// 线性缓动、1000 ms 的 G6 默认表（便于算中间帧）。
fn linear_motion() -> Arc<Motion> {
    let mut m = Motion::g6_default();
    for s in [&mut m.node, &mut m.edge, &mut m.combo] {
        for st in s.stages.iter_mut().flatten() {
            for e in st.iter_mut() {
                e.timing.ease = crate::motion::Ease::Linear;
            }
        }
    }
    Arc::new(m)
}

/// 一帧：`(几何, 透明度)`。
fn frame(tw: &Tween, t: f32) -> (Geometry, Vec<f32>) {
    let (mut g, mut a) = (Geometry::default(), Vec::new());
    tw.frame_into(t, &mut g, &mut a);
    (g, a)
}

/// 去掉折线 / 多边形里与前后共线的点（插入点），Role 统一成装饰，便于与原几何比较。
fn plain(p: &Prim) -> Prim {
    let mut p = p.clone();
    match &mut p {
        Prim::Path { points, role, .. } => {
            *role = Role::Decoration;
            let mut out: Vec<Point> = Vec::new();
            for (i, &q) in points.iter().enumerate() {
                if i > 0 && i + 1 < points.len() {
                    let (a, b) = (*out.last().unwrap_or(&q), points[i + 1]);
                    let cross = (q.x - a.x) * (b.y - a.y) - (q.y - a.y) * (b.x - a.x);
                    if cross.abs() < 1e-6 {
                        continue;
                    }
                }
                out.push(q);
            }
            *points = out;
        }
        Prim::Shape { role, .. } | Prim::Text { role, .. } | Prim::Polygon { role, .. } => {
            *role = Role::Decoration
        }
    }
    p
}

/// 两组图元作为多重集合相等（忽略顺序与 Role，折线去掉插入点）。
fn same_set(a: &[Prim], b: &[Prim]) -> bool {
    let mut rest: Vec<Prim> = b.iter().map(plain).collect();
    for p in a.iter().map(plain) {
        match rest.iter().position(|q| *q == p) {
            Some(i) => {
                rest.swap_remove(i);
            }
            None => return false,
        }
    }
    rest.is_empty()
}

/// 帧里可见（透明度 > 0）的图元。
fn visible(g: &Geometry, alpha: &[f32]) -> Vec<Prim> {
    g.prims
        .iter()
        .zip(alpha)
        .filter(|(_, a)| **a > 0.0)
        .map(|(p, _)| p.clone())
        .collect()
}

/// 节点 `i` 的形状外框中心。
fn node_center(g: &Geometry, i: usize) -> Point {
    g.prims
        .iter()
        .find_map(|p| match p {
            Prim::Shape {
                rect,
                role: Role::Node(j),
                ..
            } if *j == i => Some(rect.center()),
            _ => None,
        })
        .expect("节点")
}

/// 检查 t=0 帧可见部分 == 原 `from`、t=total 帧 == 规范化的 `to` 且可见、不在退场的部分 == 原 `to`。
fn check_ends(tw: &Tween, from: &Geometry, to: &Geometry) {
    assert!(same_structure(&tw.from, &tw.to));
    assert_eq!(tw.from.prims.len(), tw.tracks.len());
    let (g0, a0) = frame(tw, 0.0);
    assert!(
        same_set(&visible(&g0, &a0), &from.prims),
        "t=0 帧与 from 不同：{:#?}",
        visible(&g0, &a0)
    );
    let (g1, mut a1) = frame(tw, tw.total);
    assert_eq!(g1.prims, tw.to.prims);
    for (a, t) in a1.iter_mut().zip(&tw.tracks) {
        if t.leaving {
            *a = 0.0;
        }
    }
    assert!(
        same_set(&visible(&g1, &a1), &to.prims),
        "t=total 帧与 to 不同"
    );
}

#[test]
fn moved_added_and_removed_elements_pair_by_id() {
    let mut a = vec![];
    a.extend(node(0, 0.0, 0.0, "a"));
    a.extend(node(1, 200.0, 0.0, "c"));
    a.push(edge(0, &[(20.0, 0.0), (180.0, 0.0)]));
    let from = geom(a, &["a", "c"], &["a-c"]);
    let mut b = vec![];
    b.extend(node(0, 100.0, 0.0, "a"));
    b.extend(node(1, 0.0, 100.0, "b"));
    b.push(edge(
        0,
        &[(100.0, 10.0), (100.0, 50.0), (0.0, 50.0), (0.0, 90.0)],
    ));
    let to = geom(b, &["a", "b"], &["a-b"]);
    let tw = tween(&from, &to, Cause::Data, TweenOpts::default()).expect("有过渡");
    check_ends(&tw, &from, &to);
    assert_eq!(tw.total, 1000.0);
    // 节点 a 平移；b 淡入；c 与边 a-c 退场（重编号到 Node(2) / Edge(1)，keys 补上 id）。
    assert_eq!(tw.to.keys.nodes.len(), 3);
    assert_eq!(&*tw.to.keys.nodes[2], "c");
    assert_eq!(&*tw.to.keys.edges[1], "a-c");
    let exits: Vec<_> = tw
        .tracks
        .iter()
        .zip(&tw.to.prims)
        .filter(|(t, _)| t.leaving)
        .map(|(t, p)| (t.alpha, p.role()))
        .collect();
    assert_eq!(
        exits,
        vec![
            ([1.0, 0.0], Role::Node(2)),
            ([1.0, 0.0], Role::Node(2)),
            ([1.0, 0.0], Role::Edge(1)),
        ]
    );
    // 退场节点插在最后一个节点图元之后（同层末尾）。
    let roles: Vec<Role> = tw.to.prims.iter().map(Prim::role).collect();
    assert_eq!(
        roles,
        vec![
            Role::Node(0),
            Role::Node(0),
            Role::Node(1),
            Role::Node(1),
            Role::Node(2),
            Role::Node(2),
            Role::Edge(0),
            Role::Edge(1),
        ]
    );
    // 新节点 b 的透明度 0 → 1。
    assert_eq!(tw.tracks[2].alpha, [0.0, 1.0]);
}

#[test]
fn same_id_at_a_new_index_interpolates_its_position() {
    let mut a = vec![];
    a.extend(node(0, 0.0, 0.0, "a"));
    a.extend(node(1, 100.0, 0.0, "b"));
    let mut from = geom(a, &["a", "b"], &[]);
    from.motion = Some(linear_motion());
    // 换了顺序与位置：b 在前、a 在后。
    let mut b = vec![];
    b.extend(node(0, 100.0, 100.0, "b"));
    b.extend(node(1, 0.0, 100.0, "a"));
    let mut to = geom(b, &["b", "a"], &[]);
    to.motion = Some(linear_motion());
    let tw = tween(&from, &to, Cause::Layout, TweenOpts::default()).expect("有过渡");
    check_ends(&tw, &from, &to);
    let (mid, _) = frame(&tw, 500.0);
    // `to` 里 Node(1) 是 a：(0,0) → (0,100)。
    assert_eq!(node_center(&mid, 1), Point::new(0.0, 50.0));
    assert_eq!(node_center(&mid, 0), Point::new(100.0, 50.0));
    assert!(tw.tracks.iter().all(|t| !t.leaving));
}

#[test]
fn without_keys_elements_pair_by_role_index() {
    let mut a = vec![];
    a.extend(node(0, 0.0, 0.0, "a"));
    let mut from = geom(a, &[], &[]);
    from.motion = Some(linear_motion());
    let mut b = vec![];
    b.extend(node(0, 60.0, 0.0, "a"));
    let mut to = geom(b, &[], &[]);
    to.motion = Some(linear_motion());
    let tw = tween(&from, &to, Cause::Data, TweenOpts::default()).expect("有过渡");
    assert_eq!(tw.to.prims.len(), 2);
    let (mid, alpha) = frame(&tw, 500.0);
    assert_eq!(node_center(&mid, 0), Point::new(30.0, 0.0));
    assert_eq!(alpha, vec![1.0, 1.0]);
}

#[test]
fn changed_text_cross_fades() {
    let from = geom(node(0, 0.0, 0.0, "old").to_vec(), &["a"], &[]);
    let to = geom(node(0, 50.0, 0.0, "new").to_vec(), &["a"], &[]);
    let tw = tween(&from, &to, Cause::Data, TweenOpts::default()).expect("有过渡");
    check_ends(&tw, &from, &to);
    // 形状、旧文字（淡出）、新文字（淡入）。
    assert_eq!(tw.to.prims.len(), 3);
    let texts: Vec<_> = tw
        .to
        .prims
        .iter()
        .zip(&tw.tracks)
        .filter_map(|(p, t)| match p {
            Prim::Text { label, .. } => Some((label.text(), t.alpha, t.leaving)),
            _ => None,
        })
        .collect();
    assert_eq!(
        texts,
        vec![
            ("old".to_string(), [1.0, 0.0], true),
            ("new".to_string(), [0.0, 1.0], false),
        ]
    );
    // 旧文字随节点移到新位置，新文字从旧位置出发。
    let Prim::Text { rect, .. } = &tw.to.prims[1] else {
        panic!("旧文字")
    };
    assert_eq!(rect.center(), Point::new(50.0, 0.0));
    let Prim::Text { rect, .. } = &tw.from.prims[2] else {
        panic!("新文字")
    };
    assert_eq!(rect.center(), Point::new(0.0, 0.0));
}

#[test]
fn changed_shape_kind_cross_fades() {
    let from = geom(node(0, 0.0, 0.0, "a").to_vec(), &["a"], &[]);
    let mut b = node(0, 0.0, 0.0, "a").to_vec();
    if let Prim::Shape { kind, .. } = &mut b[0] {
        *kind = ShapeKind::Node(Symbol::Circle);
    }
    let to = geom(b, &["a"], &[]);
    let tw = tween(&from, &to, Cause::Data, TweenOpts::default()).expect("有过渡");
    check_ends(&tw, &from, &to);
    let kinds: Vec<_> = tw
        .to
        .prims
        .iter()
        .zip(&tw.tracks)
        .filter_map(|(p, t)| match p {
            Prim::Shape { kind, .. } => Some((*kind, t.alpha)),
            _ => None,
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            (ShapeKind::Node(Symbol::Rect), [1.0, 0.0]),
            (ShapeKind::Node(Symbol::Circle), [0.0, 1.0]),
        ]
    );
}

#[test]
fn collapse_moves_descendants_into_the_target() {
    let mut a = vec![];
    a.extend(node(0, 100.0, 0.0, "p"));
    a.extend(node(1, 0.0, 100.0, "c1"));
    a.extend(node(2, 200.0, 100.0, "c2"));
    a.push(edge(0, &[(100.0, 10.0), (0.0, 90.0)]));
    a.push(edge(1, &[(100.0, 10.0), (200.0, 90.0)]));
    let from = geom(a, &["p", "c1", "c2"], &["p-c1", "p-c2"]);
    let to = geom(node(0, 100.0, 0.0, "p").to_vec(), &["p"], &[]);
    let tw = tween(
        &from,
        &to,
        Cause::Collapse {
            target: Role::Node(0),
        },
        TweenOpts::default(),
    )
    .expect("有过渡");
    check_ends(&tw, &from, &to);
    let target = Point::new(100.0, 0.0);
    for (p, t) in tw.to.prims.iter().zip(&tw.tracks).skip(2) {
        assert!(t.leaving);
        match p {
            // 节点 collapse 只动位置（G6 node-collapse 是 x / y）：不淡出、尺寸不变。
            Prim::Shape { rect, .. } | Prim::Text { rect, .. } => {
                assert_eq!(rect.center(), target);
                assert_eq!((rect.w, rect.h), (40.0, 20.0));
                assert_eq!(t.alpha, [1.0, 1.0]);
            }
            // 边 path-out：收成目标处近乎退化的路径（不完全退化，保持点数与形状）。
            Prim::Path { points, .. } => {
                for q in points {
                    assert!((q.x - target.x).abs() <= 100.0 * MIN_SCALE + 1e-9);
                    assert!((q.y - target.y).abs() <= 100.0 * MIN_SCALE + 1e-9);
                }
                assert_ne!(points[0], points[1]);
            }
            Prim::Polygon { .. } => unreachable!(),
        }
    }
}

#[test]
fn expand_grows_descendants_out_of_the_target() {
    let from = geom(node(0, 100.0, 0.0, "p").to_vec(), &["p"], &[]);
    let mut b = vec![];
    b.extend(node(0, 100.0, 0.0, "p"));
    b.extend(node(1, 0.0, 100.0, "c1"));
    b.push(edge(0, &[(100.0, 10.0), (0.0, 90.0)]));
    let to = geom(b, &["p", "c1"], &["p-c1"]);
    let tw = tween(
        &from,
        &to,
        Cause::Expand {
            target: Role::Node(0),
        },
        TweenOpts::default(),
    )
    .expect("有过渡");
    // 展开的后代从目标位置出发（G6 node-expand 只动位置，所以 t=0 时它们在目标处可见）。
    assert!(same_structure(&tw.from, &tw.to));
    assert_eq!(frame(&tw, tw.total).0.prims, tw.to.prims);
    assert_eq!(node_center(&tw.from, 1), Point::new(100.0, 0.0));
    let Prim::Path { points, .. } = &tw.from.prims[4] else {
        panic!("边")
    };
    assert!(
        points
            .iter()
            .all(|q| (q.x - 100.0).abs() <= 5.0 && q.y.abs() <= 5.0)
    );
    assert!(tw.tracks.iter().all(|t| !t.leaving));
}

#[test]
fn nothing_to_animate_returns_none() {
    let g = geom(node(0, 0.0, 0.0, "a").to_vec(), &["a"], &[]);
    assert!(tween(&g, &g, Cause::Data, TweenOpts::default()).is_none());
    // 没有动效配置。
    let mut moved = geom(node(0, 50.0, 0.0, "a").to_vec(), &["a"], &[]);
    let with = tween(&g, &moved, Cause::Data, TweenOpts::default());
    assert!(with.is_some());
    moved.motion = None;
    assert!(tween(&g, &moved, Cause::Data, TweenOpts::default()).is_none());
    // update 关闭：变化直接生效。
    let mut m = Motion::g6_default();
    m.node.set(Stage::Update, None);
    moved.motion = Some(Arc::new(m));
    assert!(tween(&g, &moved, Cause::Data, TweenOpts::default()).is_none());
}

#[test]
fn initial_enter_follows_the_motion_flag() {
    let to = geom(node(0, 0.0, 0.0, "a").to_vec(), &["a"], &[]);
    let tw = tween(
        &Geometry::default(),
        &to,
        Cause::Initial,
        TweenOpts::default(),
    )
    .expect("G6 首次显示播 enter");
    check_ends(&tw, &Geometry::default(), &to);
    assert!(tw.tracks.iter().all(|t| t.alpha == [0.0, 1.0]));
    let mut mm = to.clone();
    mm.motion = Some(Arc::new(Motion::mermaid_default()));
    assert!(
        tween(
            &Geometry::default(),
            &mm,
            Cause::Initial,
            TweenOpts::default()
        )
        .is_none()
    );
}

#[test]
fn polyline_point_counts_are_padded() {
    let from = geom(vec![edge(0, &[(0.0, 0.0), (100.0, 0.0)])], &[], &["e"]);
    let to = geom(
        vec![edge(
            0,
            &[(0.0, 50.0), (0.0, 80.0), (100.0, 80.0), (100.0, 100.0)],
        )],
        &[],
        &["e"],
    );
    let tw = tween(&from, &to, Cause::Data, TweenOpts::default()).expect("有过渡");
    check_ends(&tw, &from, &to);
    let Prim::Path { points, .. } = &tw.from.prims[0] else {
        panic!("边")
    };
    assert_eq!(points.len(), 4);
    assert_eq!(points[0], Point::new(0.0, 0.0));
    assert_eq!(points[3], Point::new(100.0, 0.0));
}

#[test]
fn flatten_curves_turns_edges_into_linear_polylines() {
    let pts = [(0.0, 0.0), (0.0, 50.0), (80.0, 50.0), (80.0, 100.0)];
    let mut from = geom(vec![edge(0, &pts)], &[], &["e"]);
    from.curve = Curve::Basis;
    let mut to = geom(
        vec![edge(0, &[(10.0, 0.0), (10.0, 60.0), (90.0, 60.0)])],
        &[],
        &["e"],
    );
    to.curve = Curve::Basis;
    let opts = TweenOpts {
        flatten_curves: true,
        ..TweenOpts::default()
    };
    let tw = tween(&from, &to, Cause::Data, opts).expect("有过渡");
    assert!(same_structure(&tw.from, &tw.to));
    assert_eq!(tw.from.curve, Curve::Linear);
    assert!(tw.to.edge_curves.is_empty());
    let Prim::Path { points, .. } = &tw.from.prims[0] else {
        panic!("边")
    };
    let flat = crate::curve::flatten(
        &pts.map(|(x, y)| Point::new(x, y)),
        Curve::Basis,
        crate::curve::ROUNDED_RADIUS,
    );
    // 起点是旧曲线的展平（新曲线点少时旧的不需要插点）。
    assert_eq!(points, &flat);
}

#[test]
fn edge_curve_change_without_flatten_cross_fades_on_a_new_edge_index() {
    let mut from = geom(
        vec![edge(0, &[(0.0, 0.0), (0.0, 50.0), (80.0, 50.0)])],
        &[],
        &["e"],
    );
    from.curve = Curve::Basis;
    let mut to = from.clone();
    to.curve = Curve::Step;
    let tw = tween(&from, &to, Cause::Data, TweenOpts::default()).expect("有过渡");
    assert!(same_structure(&tw.from, &tw.to));
    let roles: Vec<_> = tw.to.prims.iter().map(Prim::role).collect();
    assert_eq!(roles, vec![Role::Edge(1), Role::Edge(0)]);
    assert_eq!(tw.to.curve, Curve::Step);
    assert_eq!(tw.to.edge_curves, vec![(1, Curve::Basis)]);
}

#[test]
fn zoom_in_grows_from_a_tiny_size_at_the_center() {
    let mut m = Motion::g6_default();
    m.node
        .set(Stage::Enter, Effect::named("zoom-in", Timing::G6_DEFAULT));
    let mut to = geom(node(0, 50.0, 50.0, "a").to_vec(), &["a"], &[]);
    to.motion = Some(Arc::new(m));
    let tw = tween(&Geometry::default(), &to, Cause::Data, TweenOpts::default()).expect("进场");
    let Prim::Shape { rect, .. } = &tw.from.prims[0] else {
        panic!("形状")
    };
    assert_eq!(rect.center(), Point::new(50.0, 50.0));
    assert!((rect.w - 40.0 * MIN_SCALE).abs() < 1e-9);
    assert_eq!(tw.tracks[0].alpha, [0.0, 1.0]);
    assert_eq!(tw.tracks[0].fields, Fields::SIZE | Fields::OPACITY);
}

#[test]
fn edge_update_merges_path_and_key_stroke_effects() {
    let from = geom(vec![edge(0, &[(0.0, 0.0), (100.0, 0.0)])], &[], &["e"]);
    let mut b = edge(0, &[(0.0, 10.0), (100.0, 10.0)]);
    if let Prim::Path { stroke, .. } = &mut b {
        stroke.color = Some(Rgb(255, 0, 0));
    }
    let to = geom(vec![b], &[], &["e"]);
    let tw = tween(&from, &to, Cause::Data, TweenOpts::default()).expect("有过渡");
    assert_eq!(tw.tracks[0].fields, Fields::PATH | Fields::STROKE);
    let (mid, _) = frame(&tw, 500.0);
    let Prim::Path { stroke, .. } = &mid.prims[0] else {
        panic!("边")
    };
    let c = stroke.color.expect("颜色");
    assert!(c.0 > 0 && c.0 < 255);
}

#[test]
fn colors_not_listed_take_the_end_value_immediately() {
    // 边的 update 没有 FILL / TEXT：标签文字色直接取终点。
    let mut a = node(0, 0.0, 0.0, "a").to_vec();
    let mut b = node(0, 10.0, 0.0, "a").to_vec();
    if let (Prim::Text { color: ca, .. }, Prim::Text { color: cb, .. }) = (&mut a[1], &mut b[1]) {
        *ca = Some(Rgb(0, 0, 0));
        *cb = Some(Rgb(255, 255, 255));
    }
    let from = geom(a, &["a"], &[]);
    let to = geom(b, &["a"], &[]);
    let tw = tween(&from, &to, Cause::Data, TweenOpts::default()).expect("有过渡");
    let Prim::Text { color, .. } = &tw.from.prims[1] else {
        panic!("文字")
    };
    assert_eq!(*color, Some(Rgb(255, 255, 255)));
}
