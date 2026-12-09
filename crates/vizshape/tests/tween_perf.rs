//! 过渡的性能关卡（耗时上限只在 release 检查；`cargo test --release --test tween_perf -- --nocapture` 打印数字）。
//!
//! 规模：5000 个带标签的节点、10000 条边；一半节点挪位置（连着的边跟着变），节点与边各 5% 删除、5% 新增。
//! 测：`tween` 建过渡的耗时与峰值内存、`frame_into` 每帧耗时与稳态分配次数（必须为 0）。

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;
use vizshape::geom::{
    Align, Curve, Font, FontSize, Geometry, Keys, LineKind, Marker, Paint, Point, Prim, Rect, Role,
    ShapeKind, Stroke, Symbol,
};
use vizshape::motion::Motion;
use vizshape::text::Label;
use vizshape::tween::{Cause, TweenOpts, same_structure, tween};

/// 计数分配器：开启计数时统计分配次数、当前与峰值字节数。
struct Counting;

/// 是否在计数。
static COUNTING: AtomicBool = AtomicBool::new(false);
/// 分配次数。
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
/// 当前字节（计数窗口内的净值）。
static LIVE: AtomicUsize = AtomicUsize::new(0);
/// 峰值字节。
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// 记一次分配。
fn note_alloc(size: usize) {
    if COUNTING.load(Ordering::Relaxed) {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        let now = LIVE.fetch_add(size, Ordering::Relaxed) + size;
        PEAK.fetch_max(now, Ordering::Relaxed);
    }
}

/// 记一次释放。
fn note_free(size: usize) {
    if COUNTING.load(Ordering::Relaxed) {
        // 窗口外分配、窗口内释放的块可能让净值为负：饱和到 0。
        let _ = LIVE.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
            Some(v.saturating_sub(size))
        });
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_alloc(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note_free(layout.size());
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note_free(layout.size());
        note_alloc(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// 开始计数（清零）。
fn start_counting() {
    ALLOCS.store(0, Ordering::Relaxed);
    LIVE.store(0, Ordering::Relaxed);
    PEAK.store(0, Ordering::Relaxed);
    COUNTING.store(true, Ordering::Relaxed);
}

/// 停止计数，返回 `(分配次数, 峰值字节)`。
fn stop_counting() -> (usize, usize) {
    COUNTING.store(false, Ordering::Relaxed);
    (ALLOCS.load(Ordering::Relaxed), PEAK.load(Ordering::Relaxed))
}

/// 节点数。
const NODES: usize = 5000;
/// 边数。
const EDGES: usize = 10000;
/// 每行节点数（网格布局）。
const COLS: usize = 100;

/// 节点 `k` 在网格里的中心（`moved` 时右移半格、下移 30）。
fn pos(k: usize, moved: bool) -> Point {
    let (x, y) = ((k % COLS) as f64 * 120.0, (k / COLS) as f64 * 80.0);
    if moved {
        Point::new(x + 60.0, y + 30.0)
    } else {
        Point::new(x, y)
    }
}

/// 一张图：`ids` 里的节点（id = 下标）、`edges` 里的边 `(id, 源, 汇)`；`moved(k)` 的节点挪位置。
fn graph(
    ids: &[usize],
    edges: &[(usize, usize, usize)],
    moved: &dyn Fn(usize) -> bool,
    curve: Curve,
) -> Geometry {
    let mut prims = Vec::with_capacity(ids.len() * 2 + edges.len());
    for (j, &(_, s, t)) in edges.iter().enumerate() {
        let (a, b) = (pos(s, moved(s)), pos(t, moved(t)));
        let my = (a.y + b.y) / 2.0;
        prims.push(Prim::Path {
            points: vec![
                Point::new(a.x, a.y + 10.0),
                Point::new(a.x, my),
                Point::new(b.x, my),
                Point::new(b.x, b.y - 10.0),
            ],
            stroke: Stroke {
                kind: LineKind::Solid,
                color: None,
                width: Some(1.0),
            },
            start: Marker::None,
            end: Marker::Arrow,
            role: Role::Edge(j),
        });
    }
    for (i, &k) in ids.iter().enumerate() {
        let c = pos(k, moved(k));
        let rect = Rect::new(c.x - 30.0, c.y - 10.0, 60.0, 20.0);
        prims.push(Prim::Shape {
            rect,
            kind: ShapeKind::Node(Symbol::Round),
            paint: Paint::default(),
            role: Role::Node(i),
        });
        prims.push(Prim::Text {
            rect,
            label: Label::plain(&format!("node {k}")),
            align: Align::Center,
            font: Font::regular(FontSize::px(12.0)),
            color: None,
            background: false,
            angle: 0.0,
            role: Role::Node(i),
        });
    }
    Geometry {
        width: COLS as f64 * 120.0 + 60.0,
        height: (NODES / COLS) as f64 * 80.0 + 30.0,
        prims,
        curve,
        keys: Keys {
            nodes: ids.iter().map(|k| Arc::from(format!("n{k}"))).collect(),
            edges: edges
                .iter()
                .map(|(id, _, _)| Arc::from(format!("e{id}")))
                .collect(),
            clusters: Vec::new(),
        },
        motion: Some(Arc::new(Motion::g6_default())),
        ..Geometry::default()
    }
}

/// 一对几何：旧图 → 新图（一半节点移动、各 5% 增删）。
fn pair(curve: Curve) -> (Geometry, Geometry) {
    let old_ids: Vec<usize> = (0..NODES).collect();
    // 删掉每 20 个里的第 0 个，新增 NODES.. 的 5%。
    let mut new_ids: Vec<usize> = (0..NODES).filter(|k| !k.is_multiple_of(20)).collect();
    new_ids.extend(NODES..NODES + NODES / 20);
    let edge = |id: usize| (id, id % NODES, (id * 7 + 13) % NODES);
    let old_edges: Vec<_> = (0..EDGES).map(edge).collect();
    let alive = |k: usize| !k.is_multiple_of(20) || k >= NODES;
    let mut new_edges: Vec<_> = (0..EDGES)
        .filter(|id| id % 20 != 1)
        .map(edge)
        .filter(|&(_, s, t)| alive(s) && alive(t))
        .collect();
    new_edges.extend(
        (EDGES..EDGES + EDGES / 20).map(|id| (id, NODES + id % (NODES / 20), (id * 3) % NODES)),
    );
    let new_edges: Vec<_> = new_edges
        .into_iter()
        .filter(|&(_, s, t)| alive(s) && alive(t))
        .collect();
    let from = graph(&old_ids, &old_edges, &|_| false, curve);
    let to = graph(&new_ids, &new_edges, &|k| k.is_multiple_of(2), curve);
    (from, to)
}

/// 跑一组：打印并返回 `(build 毫秒, 每帧毫秒)`。
fn run(name: &str, curve: Curve, opts: TweenOpts) -> (f64, f64) {
    let (from, to) = pair(curve);
    // 预热一次。
    let tw = tween(&from, &to, Cause::Data, opts).expect("有过渡");
    assert!(same_structure(&tw.from, &tw.to));
    let runs = 5;
    let t0 = Instant::now();
    for _ in 0..runs {
        std::hint::black_box(tween(&from, &to, Cause::Data, opts));
    }
    let build_ms = t0.elapsed().as_secs_f64() * 1000.0 / runs as f64;
    start_counting();
    let tw = tween(&from, &to, Cause::Data, opts).expect("有过渡");
    let (build_allocs, build_peak) = stop_counting();

    let (mut out, mut alpha) = (Geometry::default(), Vec::new());
    tw.frame_into(0.0, &mut out, &mut alpha);
    let frames = 60;
    start_counting();
    let t0 = Instant::now();
    for k in 1..=frames {
        tw.frame_into(tw.total * k as f32 / frames as f32, &mut out, &mut alpha);
    }
    let frame_ms = t0.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    let (frame_allocs, _) = stop_counting();
    println!(
        "{name}: prims {} → {} (规范化 {}), build {build_ms:.2} ms（峰值 {:.1} MB，{build_allocs} 次分配），\
         frame_into {frame_ms:.3} ms/帧（{frame_allocs} 次分配）",
        from.prims.len(),
        to.prims.len(),
        tw.to.prims.len(),
        build_peak as f64 / 1e6,
    );
    assert_eq!(frame_allocs, 0, "稳态 frame_into 不能分配");
    (build_ms, frame_ms)
}

#[test]
fn tween_5000_nodes_10000_edges() {
    let (b1, f1) = run("折线（终端 / 不展平）", Curve::Linear, TweenOpts::default());
    let (b2, f2) = run(
        "basis 曲线（矢量 / 展平）",
        Curve::Basis,
        TweenOpts {
            flatten_curves: true,
            ..TweenOpts::default()
        },
    );
    if !cfg!(debug_assertions) {
        assert!(b1 < 80.0 && b2 < 150.0, "build 太慢：{b1:.1} / {b2:.1} ms");
        assert!(
            f1 < 4.0 && f2 < 8.0,
            "frame_into 太慢：{f1:.2} / {f2:.2} ms"
        );
    }
}
