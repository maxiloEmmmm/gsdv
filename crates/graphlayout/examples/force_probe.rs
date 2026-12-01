//! 力导向布局的耗时探针（release）：`cargo run --release --example force_probe -- d3 1000 2000 [次数]`。
//!
//! 生成确定的随机图（一棵随机树加随机边），跑指定的布局若干次并打印每次耗时。

use graphlayout::{
    D3ForceLayout, Edge, ForceAtlas2Layout, ForceLayout, FruchtermanLayout, Graph, Layout, Node,
};
use std::time::Instant;

/// 入口。示例：`force_probe d3 1000 2000 5` -> 五行耗时。
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let kind = args.first().map_or("d3", String::as_str);
    let n: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let m: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2 * n);
    let reps: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(5);
    let mut s: u64 = 23;
    let mut next = |k: u64| {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (s >> 33) % k.max(1)
    };
    let mut edges: Vec<Edge> = (1..n)
        .map(|i| Edge::new(next(i as u64) as usize, i))
        .collect();
    while edges.len() < m {
        let (a, b) = (next(n as u64) as usize, next(n as u64) as usize);
        if a != b {
            edges.push(Edge::new(a, b));
        }
    }
    let g = Graph {
        nodes: vec![
            Node {
                width: 32.0,
                height: 32.0,
                cluster: None
            };
            n
        ],
        edges,
        clusters: Vec::new(),
    };
    let (w, h) = (800.0, 600.0);
    let l: Box<dyn Layout> = match kind {
        "force" => Box::new(ForceLayout {
            width: w,
            height: h,
            ..ForceLayout::default()
        }),
        "fr" => Box::new(FruchtermanLayout {
            width: w,
            height: h,
            ..FruchtermanLayout::default()
        }),
        "fa2" => Box::new(ForceAtlas2Layout {
            width: w,
            height: h,
            ..ForceAtlas2Layout::default()
        }),
        _ => Box::new(D3ForceLayout {
            width: w,
            height: h,
            ..D3ForceLayout::default()
        }),
    };
    for _ in 0..reps {
        let t = Instant::now();
        let p = l.layout(&g).expect("layout");
        println!(
            "{kind} {n}/{}: {:?} (w {:.0})",
            g.edges.len(),
            t.elapsed(),
            p.width
        );
    }
}
