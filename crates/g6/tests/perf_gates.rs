//! 性能关卡（只在 release 下运行）：
//!
//! ```sh
//! cd crates/g6 && cargo test --release --test perf_gates -- --nocapture
//! ```
//!
//! - 2000 个节点（约 3000 条边）的 grid / circular / concentric / radial 布局各 < 50ms（graphlayout，中位数）。
//! - 500 个节点的 dagre（分层）布局 < 150ms。
//! - 2000 个节点的 G6 options 端到端（解析 + 像素布局 + 边路径 + 标签）< 100ms。
#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

use std::time::{Duration, Instant};

use diagram::metrics::PixelMetrics;
use diagram::{LayoutOptions, layout};
use graphlayout::{
    CircularLayout, ConcentricLayout, Edge, Graph, GridLayout, LayeredLayout, Layout, Node,
    RadialLayout,
};

/// 确定性的伪随机数（线性同余）。
struct Lcg(u64);

impl Lcg {
    /// `[0, n)`。
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

/// `n` 个 32×32 节点：一棵随机树加 n/2 条随机边。
fn graph(n: usize) -> Graph {
    let mut rng = Lcg(11);
    let nodes = vec![
        Node {
            width: 32.0,
            height: 32.0,
            cluster: None
        };
        n
    ];
    let mut edges: Vec<Edge> = (1..n)
        .map(|i| Edge::new(rng.next(i as u64) as usize, i))
        .collect();
    for _ in 0..n / 2 {
        edges.push(Edge::new(
            rng.next(n as u64) as usize,
            rng.next(n as u64) as usize,
        ));
    }
    Graph {
        nodes,
        edges,
        clusters: Vec::new(),
    }
}

/// 中位数耗时（跑 5 次）。
fn median(f: &dyn Fn()) -> Duration {
    let mut t: Vec<Duration> = (0..5)
        .map(|_| {
            let t0 = Instant::now();
            f();
            t0.elapsed()
        })
        .collect();
    t.sort();
    t[2]
}

#[test]
#[cfg_attr(debug_assertions, ignore = "release only")]
fn center_layouts_2000_nodes_under_50ms() {
    let g = graph(2000);
    let cases: Vec<(&str, Box<dyn Layout>)> = vec![
        (
            "grid",
            Box::new(GridLayout {
                width: 800.0,
                height: 600.0,
                ..GridLayout::default()
            }),
        ),
        (
            "circular",
            Box::new(CircularLayout {
                width: 800.0,
                height: 600.0,
                ..CircularLayout::default()
            }),
        ),
        (
            "concentric",
            Box::new(ConcentricLayout {
                width: 800.0,
                height: 600.0,
                ..ConcentricLayout::default()
            }),
        ),
        (
            "radial",
            Box::new(RadialLayout {
                width: 800.0,
                height: 600.0,
                prevent_overlap: true,
                ..RadialLayout::default()
            }),
        ),
    ];
    for (name, l) in cases {
        let dt = median(&|| {
            let p = l.layout(&g).expect("layout");
            assert_eq!(p.nodes.len(), 2000);
        });
        eprintln!("{name} 2000 nodes: {dt:?}");
        assert!(dt < Duration::from_millis(50), "{name}: {dt:?}");
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "release only")]
fn dagre_500_nodes_under_150ms() {
    let g = graph(500);
    let dt = median(&|| {
        LayeredLayout::default().layout(&g).expect("layout");
    });
    eprintln!("dagre 500 nodes: {dt:?}");
    assert!(dt < Duration::from_millis(150), "dagre: {dt:?}");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "release only")]
fn g6_options_2000_nodes_end_to_end_under_100ms() {
    let mut rng = Lcg(5);
    let nodes: Vec<String> = (0..2000)
        .map(|i| format!(r#"{{"id":"n{i}","data":{{"c":"{}"}}}}"#, i % 7))
        .collect();
    let edges: Vec<String> = (1..2000)
        .map(|i| format!(r#"{{"source":"n{}","target":"n{i}"}}"#, rng.next(i)))
        .collect();
    for ty in ["grid", "circular", "radial"] {
        let src = format!(
            r#"{{"data":{{"nodes":[{}],"edges":[{}]}},"layout":{{"type":"{ty}"}},"node":{{"palette":{{"type":"group","field":"c"}},"style":{{"labelText":{{"expr":"d.id"}}}}}},"edge":{{"style":{{"endArrow":true}}}}}}"#,
            nodes.join(","),
            edges.join(",")
        );
        let dt = median(&|| {
            let p = g6::parse(&src).expect("parse");
            let g =
                layout(&p, &PixelMetrics::new(16.0), &LayoutOptions::default()).expect("layout");
            assert!(g.prims.len() > 4000);
        });
        eprintln!("g6 end-to-end {ty} 2000 nodes: {dt:?}");
        assert!(dt < Duration::from_millis(100), "{ty}: {dt:?}");
    }
}
