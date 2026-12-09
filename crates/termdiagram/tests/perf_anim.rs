//! 动画帧的性能门槛（release）：5000 节点 / 10000 边的字符格几何，只画 120×40 视口时，过渡帧与流动帧的耗时。
//!
//! ```sh
//! cd crates/termdiagram && cargo test --release --test perf_anim -- --nocapture
//! ```
//!
//! debug 构建只跑一遍不比门槛（防止编不过 / panic），数字以 release 为准。

use std::sync::Arc;
use std::time::{Duration, Instant};
use termdiagram::anim::Animator;
use termdiagram::render::{self, Theme};
use vizshape::geom::{
    Align, Font, FontSize, Geometry, Keys, Marker, Paint, Point, Prim, Rect, Role, ShapeKind,
    Stroke, Symbol,
};
use vizshape::motion::{Flow, Motion, Pulse};
use vizshape::text::Label;
use vizshape::tween::Cause;

/// 网格的列数（100 × 50 = 5000 个节点）。
const COLS: usize = 100;
/// 网格的行数。
const ROWS: usize = 50;
/// 视口。
const VIEW: (u16, u16) = (120, 40);
/// 每个场景计时的帧数。
const FRAMES: u32 = 60;

/// 合成大图：节点 8×3、横向间距 12 列、纵向 6 行；每个节点连右邻与下邻（正交折线），再补 L 形长边凑满
/// 10000 条；全部边流动，每 10 个节点一个呼吸、每 25 个一个涟漪。`shift` 把整张图平移（过渡的另一端）。
///
/// 示例：`big(0)` -> 5000 个节点、10000 条边。
fn big(shift: f64) -> Geometry {
    let pos = |i: usize| {
        (
            (i % COLS) as f64 * 12.0 + shift,
            (i / COLS) as f64 * 6.0 + shift / 2.0,
        )
    };
    let mut prims = Vec::new();
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for i in 0..COLS * ROWS {
        let (x, y) = pos(i);
        prims.push(Prim::Shape {
            rect: Rect::new(x, y, 8.0, 3.0),
            kind: ShapeKind::Node(Symbol::Rect),
            paint: Paint::default(),
            role: Role::Node(i),
        });
        if i % COLS + 1 < COLS {
            edges.push((i, i + 1));
        }
        if i + COLS < COLS * ROWS {
            edges.push((i, i + COLS));
        }
    }
    let mut k = 0;
    while edges.len() < 10_000 {
        edges.push((k, k + 2 * COLS + 3));
        k += 7;
    }
    for (e, &(a, b)) in edges.iter().enumerate() {
        let ((ax, ay), (bx, by)) = (pos(a), pos(b));
        let points = if ay == by {
            vec![Point::new(ax + 8.0, ay + 1.5), Point::new(bx, by + 1.5)]
        } else if ax == bx {
            vec![Point::new(ax + 4.5, ay + 3.0), Point::new(bx + 4.5, by)]
        } else {
            // L 形：从下边出发，先下到目标行再横过去。
            vec![
                Point::new(ax + 4.5, ay + 3.0),
                Point::new(ax + 4.5, by + 1.5),
                Point::new(bx, by + 1.5),
            ]
        };
        prims.push(Prim::Path {
            points,
            stroke: Stroke::default(),
            start: Marker::None,
            end: Marker::Arrow,
            role: Role::Edge(e),
        });
    }
    for i in 0..COLS * ROWS {
        let (x, y) = pos(i);
        prims.push(Prim::Text {
            rect: Rect::new(x + 1.0, y + 1.0, 6.0, 1.0),
            label: Label::plain(&format!("n{i}")),
            align: Align::Center,
            font: Font::regular(FontSize::CELL),
            color: None,
            background: false,
            angle: 0.0,
            role: Role::Node(i),
        });
    }
    let flow = Flow {
        dash: [1.0, 1.0],
        speed: 5.0,
    };
    Geometry {
        width: COLS as f64 * 12.0 + 4.0,
        height: ROWS as f64 * 6.0 + 4.0,
        prims,
        keys: Keys {
            nodes: (0..COLS * ROWS)
                .map(|i| Arc::from(format!("n{i}")))
                .collect(),
            edges: (0..edges.len())
                .map(|i| Arc::from(format!("e{i}")))
                .collect(),
            clusters: Vec::new(),
        },
        flows: (0..edges.len()).map(|e| (e, flow)).collect(),
        pulses: (0..COLS * ROWS)
            .filter_map(|i| {
                if i % 25 == 0 {
                    Some((
                        i,
                        Pulse::Ripple {
                            period: 5000.0,
                            rings: 5,
                            spread: 3.0,
                            color: None,
                        },
                    ))
                } else if i % 10 == 0 {
                    Some((
                        i,
                        Pulse::Breathe {
                            period: 1000.0,
                            width: 2.5,
                            color: None,
                        },
                    ))
                } else {
                    None
                }
            })
            .collect(),
        motion: Some(Arc::new(Motion::g6_default())),
        ..Geometry::default()
    }
}

/// 计时：跑 `FRAMES` 帧，返回每帧平均耗时。
fn time(mut f: impl FnMut(u32)) -> Duration {
    f(0);
    let t = Instant::now();
    for i in 0..FRAMES {
        f(i);
    }
    t.elapsed() / FRAMES
}

#[test]
fn transition_and_flow_frames_only_pay_for_the_viewport() {
    let release = !cfg!(debug_assertions);
    let (from, to) = (big(0.0), big(3.0));
    let theme = Theme::default();

    let t = Instant::now();
    let full = render::draw(&to, &theme);
    let full_ms = t.elapsed();

    let mut a = Animator::new(from, theme);
    let t0 = Instant::now();
    let tb = Instant::now();
    assert!(a.set_geometry(to, Cause::Layout, t0));
    let build = tb.elapsed();
    let total = a.transition().expect("过渡中").total_ms;
    let mid = t0 + Duration::from_secs_f64(f64::from(total) / 2000.0);
    // 视口放在图中间。
    let origin = (500, 120);
    let tween_frame = time(|_| {
        let g = a.draw_window(mid, origin, VIEW);
        assert_eq!(g.width(), 120);
    });
    let end = t0 + Duration::from_secs(10);
    let flow_frame = time(|i| {
        let g = a.draw_window(end + Duration::from_millis(u64::from(i) * 33), origin, VIEW);
        assert_eq!(g.height(), 40);
    });
    println!(
        "5000 节点 / 10000 边（{}×{} 格）：整张静态绘制 {:?}；建过渡 {:?}；\
         视口 120×40 过渡帧 {:?}；流动 + 呼吸 + 涟漪帧 {:?}",
        full.width(),
        full.height(),
        full_ms,
        build,
        tween_frame,
        flow_frame
    );
    if release {
        assert!(
            tween_frame < Duration::from_millis(8),
            "过渡帧 {tween_frame:?}"
        );
        assert!(
            flow_frame < Duration::from_millis(4),
            "流动帧 {flow_frame:?}"
        );
    }
}
