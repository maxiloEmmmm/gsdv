use super::*;
use std::time::Duration;
use vizshape::geom::{Keys, Paint, Rect, ShapeKind, Symbol};
use vizshape::motion::Motion;

/// 一个节点 `a`（x 处）；`motion` 决定有没有过渡。
fn one(x: f64, motion: bool) -> Arc<Geometry> {
    Arc::new(Geometry {
        width: 200.0,
        height: 50.0,
        prims: vec![Prim::Shape {
            rect: Rect::new(x, 0.0, 20.0, 20.0),
            kind: ShapeKind::Node(Symbol::Circle),
            paint: Paint::default(),
            role: Role::Node(0),
        }],
        keys: Keys {
            nodes: vec!["a".into()],
            ..Keys::default()
        },
        motion: motion.then(|| Arc::new(Motion::g6_default())),
        ..Geometry::default()
    })
}

/// 同步构建（在调用线程里建 tween）：记下计划。
fn sync_spawn(plans: &mut Vec<Plan>) -> impl FnMut(Plan) -> mpsc::Receiver<Built<()>> + '_ {
    move |plan: Plan| {
        let (tx, rx) = mpsc::channel();
        let tween = plan.tween(vector_opts()).map(Arc::new);
        let _ = tx.send(Built {
            target: plan.to.clone(),
            tween,
            extra: (),
        });
        plans.push(plan);
        rx
    }
}

#[test]
fn without_motion_the_new_geometry_replaces_the_old_at_once() {
    let mut a = Animator::<()>::default();
    let mut plans = Vec::new();
    let t = Instant::now();
    let (g1, g2) = (one(0.0, false), one(100.0, false));
    a.update(&g1, t, &mut sync_spawn(&mut plans));
    a.update(&g2, t, &mut sync_spawn(&mut plans));
    assert!(plans.is_empty());
    assert!(matches!(a.frame(t), Frame::Still { geom, .. } if Arc::ptr_eq(geom, &g2)));
    assert_eq!(a.next_frame(t, true), None);
}

#[test]
fn a_changed_geometry_transitions_then_settles_on_the_target() {
    let mut a = Animator::<()>::default();
    let mut plans = Vec::new();
    let t0 = Instant::now();
    let (g1, g2) = (one(0.0, true), one(100.0, true));
    a.update(&g1, t0, &mut sync_spawn(&mut plans));
    // G6 默认首次显示播 enter。
    assert_eq!(plans.len(), 1);
    assert!(matches!(plans[0].from, From::Empty));
    // 下一次 update 换入首次 enter（时钟从这时开始），播完后是静止的 g1。
    a.update(&g1, t0, &mut sync_spawn(&mut plans));
    assert!(matches!(a.frame(t0), Frame::Tween { .. }));
    let t1 = t0 + Duration::from_secs(5);
    a.update(&g1, t1, &mut sync_spawn(&mut plans));
    assert!(matches!(a.frame(t1), Frame::Still { .. }));
    a.update(&g2, t1, &mut sync_spawn(&mut plans));
    assert_eq!(plans.len(), 2);
    // 同步构建：下一次 update 换入过渡。
    a.update(&g2, t1, &mut sync_spawn(&mut plans));
    let Frame::Tween { tween, ms } = a.frame(t1 + Duration::from_millis(100)) else {
        panic!("expected a tween");
    };
    assert!((ms - 100.0).abs() < 1.0, "{ms}");
    let total = tween.total;
    assert!(a.next_frame(t1, true).is_some());
    let end = t1 + Duration::from_millis(total as u64 + 10);
    a.update(&g2, end, &mut sync_spawn(&mut plans));
    assert!(matches!(a.frame(end), Frame::Still { geom, .. } if Arc::ptr_eq(geom, &g2)));
}

#[test]
fn an_interrupt_freezes_the_frame_and_continues_from_it() {
    let mut a = Animator::<()>::default();
    let mut plans = Vec::new();
    let t0 = Instant::now();
    let (g1, g2, g3) = (one(0.0, true), one(100.0, true), one(200.0, true));
    a.set_cause(Cause::Layout);
    // 先静止显示 g1（不播首次 enter：直接构造一个没有 initial_enter 的 motion）。
    let mut m = Motion::g6_default();
    m.initial_enter = false;
    let g1 = Arc::new(Geometry {
        motion: Some(Arc::new(m)),
        ..(*g1).clone()
    });
    a.update(&g1, t0, &mut sync_spawn(&mut plans));
    assert!(plans.is_empty());
    a.update(&g2, t0, &mut sync_spawn(&mut plans));
    a.update(&g2, t0, &mut sync_spawn(&mut plans));
    assert!(matches!(a.frame(t0), Frame::Tween { .. }));
    // 过渡到一半又来 g3：新的起点是这一帧（冻结在 300 ms）。
    let mid = t0 + Duration::from_millis(300);
    let mut slow = |plan: Plan| {
        plans.push(plan);
        mpsc::channel().1
    };
    a.update(&g3, mid, &mut slow);
    let Some(From::Tween(_, ms)) = plans.last().map(|p| p.from.clone()) else {
        panic!("expected a tween start");
    };
    assert!((ms - 300.0).abs() < 1.0);
    // 构建期间冻结：再过 200 ms 画的仍是 300 ms 那一帧，不要求下一帧。
    let later = mid + Duration::from_millis(200);
    assert!(matches!(a.frame(later), Frame::Tween { ms, .. } if (ms - 300.0).abs() < 1.0));
    assert_eq!(a.next_frame(later, true), None);
}

#[test]
fn a_hold_keeps_the_dragged_node_at_the_drop_point() {
    let mut a = Animator::<()>::default();
    let mut plans = Vec::new();
    let t = Instant::now();
    let mut m = Motion::g6_default();
    m.initial_enter = false;
    let g1 = Arc::new(Geometry {
        motion: Some(Arc::new(m)),
        ..(*one(0.0, true)).clone()
    });
    a.update(&g1, t, &mut sync_spawn(&mut plans));
    a.hold(Hold {
        elems: vec![Elem::Node(0)],
        offset: (40.0, 0.0),
    });
    assert!(matches!(a.frame(t), Frame::Still { hold: Some(_), .. }));
    a.set_cause(Cause::Layout);
    let g2 = Arc::new(Geometry {
        motion: g1.motion.clone(),
        ..(*one(40.0, true)).clone()
    });
    a.update(&g2, t, &mut sync_spawn(&mut plans));
    let from = plans[0].from_geometry();
    let Prim::Shape { rect, .. } = &from.prims[0] else {
        panic!()
    };
    assert_eq!(rect.x, 40.0);
    assert_eq!(plans[0].cause, Cause::Layout);
}

#[test]
fn collapse_target_follows_the_keys() {
    let from = Geometry {
        keys: Keys {
            nodes: vec!["a".into(), "b".into()],
            ..Keys::default()
        },
        ..Geometry::default()
    };
    let to = Geometry {
        keys: Keys {
            nodes: vec!["b".into()],
            ..Keys::default()
        },
        ..Geometry::default()
    };
    assert_eq!(
        resolve(
            Cause::Collapse {
                target: Role::Node(1)
            },
            &from,
            &to
        ),
        Cause::Collapse {
            target: Role::Node(0)
        }
    );
}

#[test]
fn looping_geometry_wakes_at_loop_rate_only_when_visible() {
    let mut a = Animator::<()>::default();
    let mut plans = Vec::new();
    let t = Instant::now();
    let g = Arc::new(Geometry {
        flows: vec![(
            0,
            vizshape::motion::Flow {
                dash: [9.0, 5.0],
                speed: 45.0,
            },
        )],
        ..(*one(0.0, false)).clone()
    });
    a.update(&g, t, &mut sync_spawn(&mut plans));
    assert_eq!(
        a.next_frame(t, true),
        Some(t + vizcomp::anim_clock::LOOP_INTERVAL)
    );
    assert_eq!(a.next_frame(t, false), None);
}
