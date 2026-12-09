use super::*;
use crate::fx::{Fx, LoopIndex, Loops};
use crate::render::{draw, draw_window};
use std::sync::Arc;
use std::time::Duration;
use vizshape::geom::{
    Align, Font, FontSize, Keys, Marker, Paint, Point, Prim, Rect, ShapeKind, Stroke, Symbol,
};
use vizshape::motion::{Flow, Motion, Pulse};
use vizshape::text::Label;

/// 节点框 + 标签。示例：`node(0, 2, 1, "a")` -> 8×3 的框在 (2, 1)，标签在框里。
fn node(i: usize, x: f64, y: f64, text: &str) -> [Prim; 2] {
    let rect = Rect::new(x, y, 8.0, 3.0);
    [
        Prim::Shape {
            rect,
            kind: ShapeKind::Node(Symbol::Rect),
            paint: Paint::default(),
            role: Role::Node(i),
        },
        Prim::Text {
            rect: Rect::new(x + 1.0, y + 1.0, 6.0, 1.0),
            label: Label::plain(text),
            align: Align::Center,
            font: Font::regular(FontSize::CELL),
            color: None,
            background: false,
            angle: 0.0,
            role: Role::Node(i),
        },
    ]
}

/// 一条带箭头的边。示例：`edge(0, &[(10, 2.5), (20, 2.5)])` -> 横线。
fn edge(i: usize, pts: &[(f64, f64)]) -> Prim {
    Prim::Path {
        points: pts.iter().map(|&(x, y)| Point::new(x, y)).collect(),
        stroke: Stroke::default(),
        start: Marker::None,
        end: Marker::Arrow,
        role: Role::Edge(i),
    }
}

/// 几何：节点按 `(id, x, y)`，边按 `(id, 点)`；带 mermaid 的默认过渡。
fn geom(nodes: &[(&str, f64, f64)], edges: &[(&str, Vec<(f64, f64)>)]) -> Geometry {
    let mut prims = Vec::new();
    for (i, &(id, x, y)) in nodes.iter().enumerate() {
        prims.extend(node(i, x, y, id));
    }
    for (i, (_, pts)) in edges.iter().enumerate() {
        prims.push(edge(i, pts));
    }
    Geometry {
        width: 60.0,
        height: 16.0,
        prims,
        keys: Keys {
            nodes: nodes.iter().map(|n| Arc::from(n.0)).collect(),
            edges: edges.iter().map(|e| Arc::from(e.0)).collect(),
            clusters: Vec::new(),
        },
        motion: Some(Arc::new(Motion::mermaid_default())),
        ..Geometry::default()
    }
}

/// 旧图：a → b。
fn before() -> Geometry {
    geom(
        &[("a", 0.0, 0.0), ("b", 20.0, 0.0)],
        &[("e1", vec![(8.0, 1.5), (20.0, 1.5)])],
    )
}

/// 新图：b 下移、新增 c，a → b 改走折线。
fn after() -> Geometry {
    geom(
        &[("a", 0.0, 0.0), ("b", 20.0, 8.0), ("c", 40.0, 0.0)],
        &[(
            "e1",
            vec![(8.0, 1.5), (14.5, 1.5), (14.5, 9.5), (20.0, 9.5)],
        )],
    )
}

/// 整张画布的纯文字。
fn text(g: &Grid) -> String {
    g.to_plain()
}

/// 画面（字形、颜色、属性）；不比画布的绘制暂存（盲文挡板）。
fn shown(g: &Grid) -> String {
    g.to_ansi()
}

#[test]
fn transition_starts_at_static_from_and_ends_at_static_to() {
    let now = Instant::now();
    let mut a = Animator::new(before(), Theme::default());
    assert!(a.set_geometry(after(), Cause::Data, now));
    let size = (60, 16);
    let first = a.draw_window(now, (0, 0), size);
    let from = draw_window(&before(), &Theme::default(), (0, 0), size, &Fx::NONE);
    assert_eq!(text(&first), text(&from));
    assert_eq!(
        shown(&first),
        shown(&from),
        "t = 0 的颜色也与静态 from 一致"
    );
    let total = a.transition().expect("过渡中").total_ms;
    let end = now + Duration::from_secs_f64(f64::from(total) / 1000.0);
    // 结束那一刻按插值几何画（还没 settle）：与静态 to 一致。
    let tw = a.run.as_ref().expect("过渡中").tween.clone();
    let (mut f, mut alpha) = (Geometry::default(), Vec::new());
    tw.frame_into(total, &mut f, &mut alpha);
    let fx = Fx {
        alpha: Some(&alpha),
        loops: None,
    };
    let last = draw_window(&f, &Theme::default(), (0, 0), size, &fx);
    let to = draw_window(&after(), &Theme::default(), (0, 0), size, &Fx::NONE);
    assert_eq!(shown(&last), shown(&to));
    assert_eq!(shown(&a.draw_window(end, (0, 0), size)), shown(&to));
    assert!(!a.transitioning(end));
}

#[test]
fn transition_midway_moves_and_fades() {
    let now = Instant::now();
    let mut a = Animator::new(before(), Theme::default());
    a.set_geometry(after(), Cause::Data, now);
    let mid = a.draw_window(now + Duration::from_millis(150), (0, 0), (60, 16));
    let (from, to) = (
        draw(&before(), &Theme::default()),
        draw(&after(), &Theme::default()),
    );
    assert_ne!(shown(&mid), shown(&from));
    assert_ne!(shown(&mid), shown(&to));
}

#[test]
fn interrupted_transition_continues_from_current_frame() {
    let now = Instant::now();
    let mut a = Animator::new(before(), Theme::default());
    a.set_geometry(after(), Cause::Data, now);
    let t1 = now + Duration::from_millis(200);
    let shown = a.draw_window(t1, (0, 0), (60, 16));
    // 打断：换回旧图。新过渡的第一帧接着当前画面（位置相同；正在淡入、透明度不到一半的 c 不保留）。
    assert!(a.set_geometry(before(), Cause::Data, t1));
    let next = a.draw_window(t1, (0, 0), (60, 16));
    let row = |g: &Grid, y| g.row_text(y);
    for y in 0..16 {
        if !row(&shown, y).contains('c') {
            assert_eq!(row(&next, y), row(&shown, y), "第 {y} 行");
        }
    }
}

#[test]
fn window_draw_matches_full_draw_crop() {
    let g = after();
    let full = draw(&g, &Theme::default());
    let win = draw_window(&g, &Theme::default(), (13, 1), (20, 9), &Fx::NONE);
    let mut crop = Grid::new(20, 9);
    crop.blit(&full, (13, 1), (20, 9), (0, 0));
    assert_eq!(shown(&win), shown(&crop));
}

/// 带流动的几何：一条 30 格的横边。
fn flowing(flow: Flow) -> Geometry {
    let mut g = geom(
        &[("a", 0.0, 0.0), ("b", 40.0, 0.0)],
        &[("e1", vec![(8.0, 1.5), (40.0, 1.5)])],
    );
    g.flows = vec![(0, flow)];
    g
}

/// 流动边在时刻 `t` 的第 1 行。
fn flow_row(g: &Geometry, t: f32) -> String {
    let ix = LoopIndex::of(g);
    let fx = Fx {
        alpha: None,
        loops: Some(Loops {
            t_ms: t,
            index: &ix,
        }),
    };
    draw_window(g, &Theme::default(), (0, 0), (60, 16), &fx).row_text(1)
}

#[test]
fn flow_phase_moves_with_time_and_repeats_each_period() {
    let f = Flow {
        dash: [2.0, 1.0],
        speed: 5.0,
    };
    let g = flowing(f);
    // 周期 3 格、5 格/秒：600 ms 走一个周期。
    let (r0, r1, r_period) = (flow_row(&g, 0.0), flow_row(&g, 200.0), flow_row(&g, 600.0));
    assert_ne!(r0, r1, "相位推进后字符不同");
    assert_eq!(r0, r_period, "一个周期后回到原样");
    assert!(r0.contains('·'), "空段画暗点：{r0}");
    assert!(
        r0.contains("▶│") && r1.contains("▶│"),
        "箭头总画：{r0}\n{r1}"
    );
    // 实段 2 格、空段 1 格：中段每 3 格一个 `·`。
    let mid: String = r0.chars().skip(12).take(18).collect();
    assert_eq!(mid.matches('·').count(), 6, "{mid}");
}

#[test]
fn flow_moves_from_source_to_target() {
    let g = flowing(Flow {
        dash: [1.0, 3.0],
        speed: 5.0,
    });
    // 中段（第 9..38 列）画线的列。
    let lit = |r: &str| -> Vec<usize> {
        r.chars()
            .enumerate()
            .filter(|&(i, c)| (9..38).contains(&i) && c == '─')
            .map(|(i, _)| i)
            .collect()
    };
    // 200 ms 走 1 格：实段整体向终点（右）挪一格。
    let (a, b) = (flow_row(&g, 0.0), flow_row(&g, 200.0));
    let (la, lb) = (lit(&a), lit(&b));
    assert!(!la.is_empty(), "{a}");
    assert!(la.iter().all(|x| lb.contains(&(x + 1))), "{a}\n{b}");
}

#[test]
fn static_draw_ignores_flows() {
    let g = flowing(Flow {
        dash: [1.0, 1.0],
        speed: 5.0,
    });
    assert!(!draw(&g, &Theme::default()).row_text(1).contains('·'));
}

/// 带一个循环动效的单节点几何。
fn pulsing(p: Pulse) -> Geometry {
    let mut g = geom(&[("a", 10.0, 5.0)], &[]);
    g.pulses = vec![(0, p)];
    g
}

/// 循环动效在时刻 `t` 的整张画布。
fn pulse_frame(g: &Geometry, t: f32) -> Grid {
    let ix = LoopIndex::of(g);
    let fx = Fx {
        alpha: None,
        loops: Some(Loops {
            t_ms: t,
            index: &ix,
        }),
    };
    draw_window(g, &Theme::default(), (0, 0), (30, 13), &fx)
}

#[test]
fn breathing_node_swells_and_changes_color() {
    let g = pulsing(Pulse::Breathe {
        period: 1000.0,
        width: 2.5,
        color: Some(vizshape::style::Rgb(255, 0, 0)),
    });
    let (rest, peak) = (pulse_frame(&g, 0.0), pulse_frame(&g, 1000.0));
    assert!(rest.row_text(5).contains('┌'));
    assert!(peak.row_text(5).contains('┏'), "相位过半换粗线");
    assert_ne!(rest.cell(10, 5).fg, peak.cell(10, 5).fg);
    // 单程 1000 ms：2000 ms 回到原样。
    assert_eq!(shown(&pulse_frame(&g, 2000.0)), shown(&rest));
}

#[test]
fn ripple_rings_expand_outside_the_node() {
    let g = pulsing(Pulse::Ripple {
        period: 1000.0,
        rings: 1,
        spread: 3.0,
        color: None,
    });
    // 刚出发：外扩 1 列 / 1 行；后来：外扩 3 列 / 2 行。
    let near = pulse_frame(&g, 0.0);
    assert_eq!(near.cell(9, 4).ch, '╭');
    let far = pulse_frame(&g, 700.0);
    assert_eq!(far.cell(7, 3).ch, '╭');
    assert_eq!(far.cell(9, 4).ch, ' ');
}

#[test]
fn next_frame_only_while_animating_and_visible() {
    let now = Instant::now();
    let still = Animator::new(before(), Theme::default());
    assert_eq!(still.next_frame(now, true), None);
    let looping = Animator::new(
        flowing(Flow {
            dash: [1.0, 1.0],
            speed: 5.0,
        }),
        Theme::default(),
    );
    assert!(looping.next_frame(now, true).is_some());
    assert_eq!(looping.next_frame(now, false), None, "不可见时不请求帧");
    let mut moving = Animator::new(before(), Theme::default());
    moving.set_geometry(after(), Cause::Data, now);
    assert_eq!(
        moving.next_frame(now, true),
        Some(now + vizcomp::anim_clock::TWEEN_INTERVAL)
    );
    let later = now + Duration::from_secs(5);
    moving.settle(later);
    assert_eq!(moving.next_frame(later, true), None);
}

#[test]
fn role_of_finds_nodes_then_clusters() {
    let mut g = before();
    g.keys.clusters = vec![Arc::from("grp")];
    assert_eq!(role_of(&g, "b"), Some(Role::Node(1)));
    assert_eq!(role_of(&g, "grp"), Some(Role::Cluster(0)));
    assert_eq!(role_of(&g, "zz"), None);
}
