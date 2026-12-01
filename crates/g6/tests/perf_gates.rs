//! 性能关卡（只在 release 下运行）：
//!
//! ```sh
//! cd crates/g6 && cargo test --release --test perf_gates -- --nocapture
//! ```
//!
//! - 2000 个节点（约 3000 条边）的 grid / circular / concentric / radial 布局各 < 50ms（graphlayout，中位数）。
//! - 500 个节点的 dagre（分层）布局 < 150ms。
//! - 2000 个节点的 G6 options 端到端（解析 + 像素布局 + 边路径 + 标签）< 100ms。
//! - 力导向族（P2，固定种子、迭代按大小封顶）：d3-force 1000 节点 / 2000 边 < 150ms；fruchterman 500 节点 < 150ms；
//!   force-atlas2 1000 节点 < 200ms；G6 force 1000 节点 < 200ms；mds 2000 节点 < 100ms；combo-combined 1000 节点
//!   （20 个 combo）< 200ms；终端渲染一张 500 节点的 force 图（五档都放不下，布局只跑一次）< 250ms。
//! - 树布局（P3）：compact-box / dendrogram / indented / mindmap / fishbone / snake 在 5000 个节点的随机树
//!   与 5000 层的链上各 < 50ms。
#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

use std::time::{Duration, Instant};

use diagram::metrics::PixelMetrics;
use diagram::{LayoutOptions, layout};
use graphlayout::{
    CircularLayout, Cluster, ComboCombinedLayout, ConcentricLayout, D3ForceLayout, Edge,
    ForceAtlas2Layout, ForceLayout, FruchtermanLayout, Graph, GridLayout, LayeredLayout, Layout,
    MdsLayout, Node, RadialLayout,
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

/// `n` 个 32×32 节点、`m` 条边：一棵随机树，其余是随机边（自环跳过）。
fn graph_m(n: usize, m: usize) -> Graph {
    let mut g = graph(n);
    let mut rng = Lcg(23);
    g.edges.truncate(n - 1);
    while g.edges.len() < m {
        let (a, b) = (rng.next(n as u64) as usize, rng.next(n as u64) as usize);
        if a != b {
            g.edges.push(Edge::new(a, b));
        }
    }
    g
}

/// 力导向族、MDS 与组合布局的时间上限（见文件头）。
#[test]
#[cfg_attr(debug_assertions, ignore = "release only")]
fn force_layouts_under_budget() {
    let (w, h) = (800.0, 600.0);
    let g1000 = graph_m(1000, 2000);
    let g500 = graph_m(500, 1000);
    let g2000 = graph(2000);
    let mut gc = graph_m(1000, 2000);
    gc.clusters = (0..20)
        .map(|_| Cluster {
            parent: None,
            padding: 10.0,
        })
        .collect();
    for (i, nd) in gc.nodes.iter_mut().enumerate() {
        nd.cluster = Some(i % 20);
    }
    let cases: Vec<(&str, &Graph, Box<dyn Layout>, u64)> = vec![
        (
            "d3-force 1000/2000",
            &g1000,
            Box::new(D3ForceLayout {
                width: w,
                height: h,
                ..D3ForceLayout::default()
            }),
            150,
        ),
        (
            "fruchterman 500",
            &g500,
            Box::new(FruchtermanLayout {
                width: w,
                height: h,
                ..FruchtermanLayout::default()
            }),
            150,
        ),
        (
            "force-atlas2 1000",
            &g1000,
            Box::new(ForceAtlas2Layout {
                width: w,
                height: h,
                ..ForceAtlas2Layout::default()
            }),
            200,
        ),
        (
            "force 1000",
            &g1000,
            Box::new(ForceLayout {
                width: w,
                height: h,
                ..ForceLayout::default()
            }),
            200,
        ),
        (
            "mds 2000",
            &g2000,
            Box::new(MdsLayout {
                width: w,
                height: h,
                ..MdsLayout::default()
            }),
            100,
        ),
        (
            "combo-combined 1000",
            &gc,
            Box::new(ComboCombinedLayout {
                width: w,
                height: h,
                ..ComboCombinedLayout::default()
            }),
            200,
        ),
    ];
    // 全部量完再判定，一次看到所有数字。
    let mut slow = Vec::new();
    for (name, g, l, ms) in cases {
        let dt = median(&|| {
            let p = l.layout(g).expect("layout");
            assert_eq!(p.nodes.len(), g.nodes.len());
            assert!(p.nodes.iter().all(|r| r.x.is_finite() && r.y.is_finite()));
        });
        eprintln!("{name}: {dt:?} (limit {ms}ms)");
        if dt >= Duration::from_millis(ms) {
            slow.push(format!("{name}: {dt:?}"));
        }
    }
    assert!(slow.is_empty(), "{slow:?}");
}

/// 终端渲染一张 500 节点的 force 图：像素布局只跑一次（约 140ms），各换算档复用、只按字符格框去重叠；
/// P1 的做法（每档重跑布局）要五倍的时间。
#[test]
#[cfg_attr(debug_assertions, ignore = "release only")]
fn term_force_500_nodes_under_250ms() {
    let mut rng = Lcg(7);
    let nodes: Vec<String> = (0..500).map(|i| format!(r#"{{"id":"n{i}"}}"#)).collect();
    let edges: Vec<String> = (1..500)
        .map(|i| format!(r#"{{"source":"n{}","target":"n{i}"}}"#, rng.next(i)))
        .collect();
    let src = format!(
        r#"{{"data":{{"nodes":[{}],"edges":[{}]}},"layout":{{"type":"force"}}}}"#,
        nodes.join(","),
        edges.join(",")
    );
    let p = g6::parse(&src).expect("parse");
    let dt = median(&|| {
        let mut t = diagram::term::TermDiagram::new(p.clone());
        // 10 列放不下：五档都要算一遍。
        let r = t.render(10).expect("render");
        assert!(!r.fits);
    });
    eprintln!("term force 500 nodes (5 attempts): {dt:?}");
    assert!(dt < Duration::from_millis(250), "term force: {dt:?}");
}

/// `n` 个 32×32 节点的随机树（节点 i 的父节点在 `[0, i)` 里随机）；`chain` 时是一条链（最深的情形）。
fn tree(n: usize, chain: bool) -> Graph {
    let mut rng = Lcg(5);
    Graph {
        nodes: vec![
            Node {
                width: 32.0,
                height: 32.0,
                cluster: None
            };
            n
        ],
        edges: (1..n)
            .map(|i| {
                let p = if chain {
                    i - 1
                } else {
                    rng.next(i as u64) as usize
                };
                Edge::new(p, i)
            })
            .collect(),
        clusters: Vec::new(),
    }
}

/// P3：树布局 5000 个节点 < 50ms（随机树与 5000 层的链各一次，中位数）。
#[test]
#[cfg_attr(debug_assertions, ignore = "release only")]
fn tree_layouts_5000_nodes_under_50ms() {
    use graphlayout::{FishboneLayout, Param, SnakeLayout, TreeDirection, TreeKind, TreeLayout};
    let boxed = |kind: TreeKind, direction: TreeDirection, radial: bool| -> Box<dyn Layout> {
        Box::new(TreeLayout {
            kind,
            direction,
            width: Param::Const(32.0),
            height: Param::Const(32.0),
            hgap: Param::Const(40.0),
            vgap: Param::Const(8.0),
            radial,
            ..TreeLayout::default()
        })
    };
    let dendro = TreeKind::Dendrogram {
        node_sep: 20.0,
        rank_sep: 100.0,
        sub_tree_sep: 10.0,
    };
    let indented = TreeKind::Indented {
        indent: Param::Const(20.0),
        drop_cap: true,
        center: false,
    };
    let mindmap = TreeKind::Mindmap {
        sub_tree_sep: Param::Default,
    };
    let cases: Vec<(&str, Box<dyn Layout>)> = vec![
        (
            "compact-box LR",
            boxed(TreeKind::CompactBox, TreeDirection::LR, false),
        ),
        (
            "compact-box H radial",
            boxed(TreeKind::CompactBox, TreeDirection::H, true),
        ),
        ("dendrogram TB", boxed(dendro, TreeDirection::TB, false)),
        ("indented H", boxed(indented, TreeDirection::H, false)),
        ("mindmap H", boxed(mindmap, TreeDirection::H, false)),
        ("fishbone", Box::new(FishboneLayout::default())),
        ("snake", Box::new(SnakeLayout::default())),
    ];
    for chain in [false, true] {
        let g = tree(5000, chain);
        for (name, l) in &cases {
            let dt = median(&|| {
                let p = l.layout(&g).expect("layout");
                assert_eq!(p.nodes.len(), 5000);
                assert!(p.nodes.iter().all(|r| r.x.is_finite() && r.y.is_finite()));
            });
            eprintln!("{name} 5000 nodes (chain {chain}): {dt:?}");
            assert!(
                dt < Duration::from_millis(50),
                "{name} chain {chain}: {dt:?}"
            );
        }
    }
}
