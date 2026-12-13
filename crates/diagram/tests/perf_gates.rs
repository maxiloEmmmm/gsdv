//! 性能关卡（只在 release 下运行）：
//!
//! ```sh
//! cargo test -p diagram --features term --release --test perf_gates -- --nocapture
//! ```
//!
//! - 200 个节点（含子图、带标签的边、长边、回边）的 flowchart 布局 < 50ms。
//! - 200 个节点分在 20 个（部分嵌套的）子图里、大量跨子图边的复合图 flowchart 布局 < 50ms。
//! - 300 条消息（含片段、激活、便签）的 sequenceDiagram 布局 < 50ms。
#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

use std::time::{Duration, Instant};

use diagram::metrics::{CellLayout, PixelMetrics};
use diagram::term::TermDiagram;
use diagram::{LayoutOptions, layout};
use mermaid::parse;
use termdiagram::CellMetrics;

/// 确定性的伪随机数（线性同余）。
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

/// 200 个节点：主干是分层的树，加上跨层边、回边与 4 个子图。
pub fn flowchart_200() -> String {
    let mut rng = Lcg(7);
    let mut s = String::from("flowchart TD\n");
    for i in 1..200u64 {
        let parent = rng.next(i);
        if i % 7 == 0 {
            s.push_str(&format!("  n{parent} -->|step {i}| n{i}[Node {i}]\n"));
        } else if i % 11 == 0 {
            s.push_str(&format!("  n{parent} -.-> n{i}{{Check {i}}}\n"));
        } else {
            s.push_str(&format!("  n{parent} --> n{i}(Task {i})\n"));
        }
    }
    for _ in 0..60 {
        let a = rng.next(200);
        let b = rng.next(200);
        s.push_str(&format!("  n{a} --> n{b}\n"));
    }
    for g in 0..4u64 {
        s.push_str(&format!("  subgraph g{g} [Group {g}]\n"));
        for k in 0..8u64 {
            s.push_str(&format!("    n{}\n", 20 + g * 40 + k));
        }
        s.push_str("  end\n");
    }
    s
}

/// 复合图：200 个节点分在 20 个子图里（每 5 个里有一个嵌在前一个里），子图内是链，另有
/// 150 条跨子图的边（含标签与回边），所以子图都是复合子图（成员留在父图里分层）。
pub fn flowchart_compound_200() -> String {
    let mut rng = Lcg(23);
    let mut s = String::from("flowchart TD\n");
    for g in 0..20u64 {
        let nested = g % 5 == 4;
        s.push_str(&format!("  subgraph c{g} [Cluster {g}]\n"));
        for k in 0..10u64 {
            let i = g * 10 + k;
            if k == 0 {
                s.push_str(&format!("    n{i}[Node {i}]\n"));
            } else {
                s.push_str(&format!(
                    "    n{} --> n{i}[Node {i}]\n",
                    i - 1 - rng.next(k.min(3))
                ));
            }
        }
        if !nested {
            s.push_str("  end\n");
        }
        if g % 5 == 3 {
            // 下一个子图嵌在这个里面。
            continue;
        }
        if nested {
            s.push_str("  end\n  end\n");
        }
    }
    for e in 0..150u64 {
        let a = rng.next(200);
        let b = rng.next(200);
        if e % 9 == 0 {
            s.push_str(&format!("  n{a} -->|cross {e}| n{b}\n"));
        } else {
            s.push_str(&format!("  n{a} --> n{b}\n"));
        }
    }
    s
}

/// 300 条消息：8 个参与者，循环 / 分支片段、激活与便签。
pub fn sequence_300() -> String {
    let mut rng = Lcg(11);
    let mut s = String::from("sequenceDiagram\n  autonumber\n");
    for p in 0..8 {
        s.push_str(&format!("  participant P{p} as Service {p}\n"));
    }
    let mut msgs = 0;
    while msgs < 300 {
        let block = rng.next(4);
        if block == 0 {
            s.push_str("  loop every tick\n");
        } else if block == 1 {
            s.push_str("  alt ok\n");
        }
        for _ in 0..6 {
            let a = rng.next(8);
            let b = rng.next(8);
            let arrow = ["->>", "-->>", "-)", "-x"][rng.next(4) as usize];
            s.push_str(&format!("  P{a}{arrow}P{b}: message {msgs}\n"));
            msgs += 1;
            if msgs % 25 == 0 {
                s.push_str(&format!("  Note over P{a},P{b}: checkpoint {msgs}\n"));
            }
        }
        if block == 1 {
            s.push_str("  else failed\n  P0->>P1: retry\n");
            msgs += 1;
        }
        if block <= 1 {
            s.push_str("  end\n");
        }
    }
    s
}

fn median_layout(src: &str, pixels: bool) -> Duration {
    let parsed = parse(src).expect("能解析");
    let opts = LayoutOptions::default();
    let mut times = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        let g = if pixels {
            layout(&parsed, &PixelMetrics::new(14.0), &opts)
        } else {
            layout(&parsed, &CellLayout::comfortable(&CellMetrics), &opts)
        };
        times.push(t.elapsed());
        assert!(g.is_ok(), "{:?}", g.err());
    }
    times.sort();
    times[2]
}

#[cfg(not(debug_assertions))]
#[test]
fn flowchart_200_nodes_lays_out_under_50ms() {
    let src = flowchart_200();
    let cells = median_layout(&src, false);
    let pixels = median_layout(&src, true);
    let t = Instant::now();
    let mut d = mermaid::parse(&src).map(TermDiagram::new).unwrap();
    d.render(100).unwrap();
    let full = t.elapsed();
    eprintln!(
        "flowchart 200: layout cells {cells:?}, pixels {pixels:?}; parse + render(100) {full:?}"
    );
    assert!(cells < Duration::from_millis(50), "{cells:?}");
    assert!(pixels < Duration::from_millis(50), "{pixels:?}");
}

#[cfg(not(debug_assertions))]
#[test]
fn compound_flowchart_200_nodes_lays_out_under_50ms() {
    let src = flowchart_compound_200();
    let cells = median_layout(&src, false);
    let pixels = median_layout(&src, true);
    let t = Instant::now();
    let mut d = mermaid::parse(&src).map(TermDiagram::new).unwrap();
    d.render(100).unwrap();
    let full = t.elapsed();
    eprintln!(
        "compound flowchart 200: layout cells {cells:?}, pixels {pixels:?}; parse + render(100) {full:?}"
    );
    assert!(cells < Duration::from_millis(50), "{cells:?}");
    assert!(pixels < Duration::from_millis(50), "{pixels:?}");
}

#[cfg(not(debug_assertions))]
#[test]
fn sequence_300_messages_lays_out_under_50ms() {
    let src = sequence_300();
    let cells = median_layout(&src, false);
    let pixels = median_layout(&src, true);
    let t = Instant::now();
    let mut d = mermaid::parse(&src).map(TermDiagram::new).unwrap();
    d.render(100).unwrap();
    let full = t.elapsed();
    eprintln!(
        "sequence 300: layout cells {cells:?}, pixels {pixels:?}; parse + render(100) {full:?}"
    );
    assert!(cells < Duration::from_millis(50), "{cells:?}");
    assert!(pixels < Duration::from_millis(50), "{pixels:?}");
}
