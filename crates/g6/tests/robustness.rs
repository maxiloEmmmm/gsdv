//! 随机 / 变异输入的稳健性（只在 release 下跑，与 mermaid 的 `robustness` 同样的模式）：
//!
//! ```sh
//! cd crates/g6 && cargo test --release --test robustness -- --nocapture
//! G6_FUZZ_CORPUS=~/.cache/gsdv-work/g6/site G6_FUZZ_CASES=5000 cargo test --release --test robustness -- --nocapture
//! ```
//!
//! 种子是内置的 options（可以用 `G6_FUZZ_CORPUS` 再加一个目录下的全部 `.json`）。每个用例对种子做 1～6 次
//! 确定性的变异：结构变异（把 JSON 里随机一处换成别的类型 / 极端数 / 深嵌套 / 超长字符串，删键，复制数组，
//! 换元素类型与布局类型，表达式里塞随机记号）与文本变异（截断、插入随机字符）。每个用例：解析、像素布局、
//! 终端渲染 100 与 60 列。断言：不 panic、单个用例 < 500ms（P2 起力导向族在语料里最大的 1086 节点图上每次布局约 115ms，每个用例算两次：GUI 一次、终端一次，再加五档排版）、几何尺寸有限且有界。
#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use diagram::geom::{Geometry, Prim};
use diagram::metrics::PixelMetrics;
use diagram::term::TermDiagram;
use diagram::{LayoutOptions, layout};
use serde_json::{Value, json};

/// 确定性的伪随机数（xorshift64*）。
struct Rng(u64);

impl Rng {
    /// 下一个数。
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// `[0, n)`。
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

/// 内置种子：覆盖各种节点 / 边 / combo 类型、布局与回调。
fn seeds() -> Vec<Value> {
    let nodes = |n: usize| -> Vec<Value> {
        (0..n)
            .map(|i| json!({"id": format!("n{i}"), "data": {"cluster": (["a", "b", "c"][i % 3]), "v": i}, "combo": if i % 4 == 0 { json!("c1") } else { json!(null) }}))
            .collect()
    };
    let edges = |n: usize| -> Vec<Value> {
        (1..n)
            .map(|i| json!({"source": format!("n{}", i / 2), "target": format!("n{i}")}))
            .collect()
    };
    vec![
        json!({"data": {"nodes": nodes(12), "edges": edges(12), "combos": [{"id": "c1"}, {"id": "c2", "combo": "c1"}]},
               "node": {"type": "rect", "style": {"labelText": {"expr": "d.id"}, "size": [60, 24], "labelPlacement": "center"}, "palette": {"type": "group", "field": "cluster"}},
               "edge": {"type": "polyline", "style": {"endArrow": true, "labelText": "e"}},
               "layout": {"type": "antv-dagre", "rankdir": "LR", "controlPoints": true}}),
        json!({"data": {"nodes": nodes(20), "edges": edges(20)}, "layout": {"type": "grid", "sortBy": "id"},
               "node": {"style": {"labelText": {"expr": "d.data.v > 5 ? 'big' : 'small'"}}}}),
        json!({"data": {"nodes": nodes(16), "edges": edges(16)}, "layout": {"type": "circular", "startRadius": 10, "endRadius": 200, "divisions": 3},
               "edge": {"type": "cubic", "style": {"startArrow": true, "endArrowType": "diamond"}}}),
        json!({"data": {"nodes": nodes(16), "edges": edges(16)}, "layout": {"type": "concentric", "sortBy": "v", "preventOverlap": true},
               "node": {"type": "star", "style": {"size": 30}}, "theme": "dark"}),
        json!({"data": {"nodes": nodes(25), "edges": edges(25)}, "layout": {"type": "radial", "focusNode": "n0", "unitRadius": 60, "preventOverlap": true, "sortBy": "cluster"},
               "node": {"type": "hexagon"}, "edge": {"type": "quadratic"}}),
        json!({"data": {"nodes": [{"id": "a", "style": {"x": 10, "y": 10}}, {"id": "b", "style": {"x": 200, "y": 80}}, {"id": "c", "type": "donut", "style": {"x": 100, "y": 200, "donuts": [1, 2, {"value": 3, "color": "red"}]}}],
                        "edges": [{"source": "a", "target": "b", "type": "cubic-horizontal"}, {"source": "b", "target": "b"}, {"source": "c", "target": "a", "type": "cubic-vertical", "style": {"labelText": "loop"}}]},
               "node": {"style": {"iconText": "X"}}}),
        json!({"data": {"nodes": [{"id": "x", "type": "triangle", "style": {"direction": "left"}}, {"id": "y", "type": "ellipse", "style": {"size": [80, 30]}}, {"id": "z", "type": "html", "style": {"innerHTML": "<b>Hi</b><br>there"}}],
                        "edges": [{"source": "x", "target": "y"}, {"source": "y", "target": "z"}]},
               "layout": {"type": "force"}, "behaviors": ["drag-canvas"], "plugins": [{"type": "minimap"}]}),
        // P2：力导向族、MDS、组合布局、流水线、连接桩、连到 combo 的边、折叠的 combo。
        json!({"data": {"nodes": nodes(30), "edges": edges(30)},
               "layout": {"type": "d3-force", "nodeSize": {"expr": "d.data.v + 10"}, "collide": {"strength": 0.5, "iterations": 2},
                          "manyBody": {"strength": {"expr": "i ? -30 : -300"}}, "link": {"distance": {"expr": "d.source.data.v * 3"}, "strength": 0.5},
                          "x": {"strength": 0.05}, "y": {"strength": 0.05}, "alphaTarget": 0.1, "velocityDecay": 0.2}}),
        json!({"data": {"nodes": nodes(24), "edges": edges(24)},
               "layout": {"type": "fruchterman", "gravity": 5, "speed": 5, "clustering": true, "nodeClusterBy": "cluster", "clusterGravity": 16}}),
        json!({"data": {"nodes": nodes(40), "edges": edges(40)},
               "layout": {"type": "force-atlas2", "preventOverlap": true, "kr": 20, "center": [250, 250], "mode": "linlog", "dissuadeHubs": true}}),
        json!({"data": {"nodes": nodes(20), "edges": edges(20)},
               "layout": {"type": "force", "linkDistance": {"expr": "(d.source == 'n0') ? 200 : 80"}, "clustering": true, "nodeClusterBy": "cluster",
                          "preventOverlap": true, "nodeSize": 24, "maxIteration": 100}}),
        json!({"data": {"nodes": nodes(18), "edges": edges(18)}, "layout": [{"type": "mds", "linkDistance": 100}, {"type": "force", "maxSpeed": 500, "minMovement": 1.5}]}),
        json!({"data": {"nodes": nodes(16), "edges": edges(16), "combos": [{"id": "c1"}, {"id": "c2", "combo": "c1"}, {"id": "c3", "style": {"collapsed": true}}, {"id": "c4"}]},
               "layout": {"type": "combo-combined", "comboPadding": 10, "comboSpacing": 40, "innerLayout": {"type": "grid"}}}),
        json!({"data": {"nodes": [{"id": "a", "combo": "g", "style": {"ports": [{"key": "l", "placement": "left", "r": 4}, {"key": "r", "placement": [1, 0.5]}]}},
                                  {"id": "b", "combo": "h"}, {"id": "c", "combo": "h"}, {"id": "d"}],
                        "edges": [{"source": "a", "target": "d", "style": {"sourcePort": "r"}}, {"source": "d", "target": "g"}, {"source": "b", "target": "c"},
                                  {"source": "h", "target": "g"}, {"source": "c", "target": "d"}],
                        "combos": [{"id": "g", "type": "rect"}, {"id": "h", "style": {"collapsed": true, "collapsedMarkerType": "node-count"}}]},
               "layout": {"type": "d3-force", "preventOverlap": true}}),
        // P3：树布局（各方向、回调、径向、分树）、树数据、鱼骨图、蛇形、数组表达式、向心力、径向边。
        json!({"data": {"nodes": nodes(31), "edges": edges(31)},
               "node": {"style": {"labelText": {"expr": "d.id"}, "size": {"expr": "d.style.size || [30, 20]"},
                                  "labelPlacement": {"expr": "(!d.children || d.children.length == 0) ? 'right' : 'left'"}}},
               "edge": {"type": "cubic-horizontal"},
               "layout": {"type": "compact-box", "direction": "H", "getHeight": {"expr": "d.data.v + 10"}, "getWidth": 32,
                          "getVGap": {"expr": "10"}, "getHGap": 60, "getSide": {"expr": "i % 2 ? 'left' : 'right'"}}}),
        json!({"data": {"nodes": nodes(31), "edges": edges(31)}, "edge": {"type": "cubic-radial"},
               "layout": {"type": "dendrogram", "radial": true, "nodeSep": 30, "rankSep": 120, "direction": "BT"}}),
        json!({"data": {"nodes": nodes(25), "edges": edges(25)},
               "layout": {"type": "mindmap", "direction": "V", "getSubTreeSep": {"expr": "d.data.v % 3"}, "radial": true}}),
        json!({"data": {"id": "root", "children": [{"id": "a", "children": [{"id": "a1"}, {"id": "a2", "children": [{"id": "a21"}]}]}, {"id": "b"}, {"id": "c", "children": [{"id": "c1"}]}]},
               "node": {"style": {"labelText": {"expr": "d.id + ':' + d.depth"}}},
               "layout": {"type": "indented", "direction": "H", "indent": {"expr": "d.depth * 10 + 20"}, "dropCap": false, "align": "center"}}),
        json!({"data": {"nodes": nodes(33), "edges": edges(33)}, "node": {"type": "rect", "style": {"size": [32, 32]}}, "edge": {"type": "polyline"},
               "layout": {"type": "fishbone", "direction": "LR", "hGap": 40, "vGap": 48, "getRibSep": {"expr": "(d.depth == 0) ? 0 : (-50)"}}}),
        json!({"data": {"nodes": nodes(16), "edges": (1..16).map(|i| json!({"source": format!("n{}", i - 1), "target": format!("n{i}")})).collect::<Vec<_>>()},
               "layout": {"type": "snake", "cols": 4, "padding": [20, 140, 80], "rowGap": 60, "clockwise": false}}),
        json!({"data": {"nodes": nodes(20), "edges": edges(20)},
               "layout": {"type": "force", "leafCluster": true, "nodeClusterBy": "cluster", "clusterNodeStrength": 35,
                          "centripetalOptions": {"leaf": {"expr": "d.data.v"}, "single": 4, "center": {"x": 100, "y": 50}}}}),
        // 成环的"树"、多个根、空树。
        json!({"data": {"nodes": nodes(6), "edges": [{"source": "n0", "target": "n1"}, {"source": "n1", "target": "n0"}, {"source": "n2", "target": "n3"}, {"source": "n4", "target": "n4"}]},
               "layout": {"type": "compact-box", "direction": "TB"}}),
        json!({"data": {"nodes": [], "edges": []}, "layout": {"type": "fishbone"}}),
        // P4：orth 路由（端口、控制点、重叠的节点、留白数组）、斜标签（沿边、节点 transform、labelTransform、径向）。
        json!({"data": {"nodes": [{"id": "a", "style": {"x": 0, "y": 0, "size": 80}}, {"id": "b", "style": {"x": 10, "y": 20}},
                                  {"id": "c", "style": {"x": 200, "y": 90}}],
                        "edges": [{"source": "a", "target": "b"}, {"source": "a", "target": "c", "style": {"controlPoints": [[100, 5], [150, 120]]}},
                                  {"source": "c", "target": "c"}, {"source": "b", "target": "c", "style": {"labelText": "b-c"}}]},
               "node": {"type": "rect", "style": {"ports": [{"placement": "top"}, {"placement": "bottom"}],
                                                  "labelText": {"expr": "d.id"}, "labelTransform": [["rotate", 45], ["translate", 6, 2]]}},
               "edge": {"type": "polyline", "style": {"radius": 6, "router": {"type": "orth", "padding": [4, 30]},
                                                      "controlPoints": {"expr": "d.style.controlPoints"}}}}),
        json!({"data": {"nodes": nodes(24), "edges": edges(24)}, "transforms": ["place-radial-labels", {"type": "map-node-size"}],
               "node": {"style": {"labelText": {"expr": "d.id"}, "transform": "rotate(30deg) translate(4px, 0)"}},
               "edge": {"type": "polyline", "style": {"labelText": {"expr": "d.source"}, "router": {"type": "orth"}}},
               "layout": {"type": "dendrogram", "radial": true}}),
        json!({"data": {"nodes": nodes(18), "edges": edges(18)},
               "node": {"style": {"labelText": {"expr": "d.id"}, "labelPlacement": "right", "labelBackground": true}},
               "edge": {"type": "polyline", "style": {"labelText": "e", "labelAutoRotate": false, "router": {"type": "orth"}}},
               "layout": {"type": "indented", "direction": "RL", "indent": 40}}),
    ]
}

/// 随机的叶子值：各种类型与极端值。
fn random_leaf(rng: &mut Rng) -> Value {
    match rng.below(14) {
        0 => Value::Null,
        1 => json!(true),
        2 => json!(-1e308),
        3 => json!(1e308),
        4 => json!(0),
        5 => json!(-5),
        6 => json!("x".repeat(rng.below(5000))),
        7 => {
            json!({"expr": (["d.data.v / 0", "d.nope.nope", "((((", "'a' + 1", "d.id ? 1 : 'red'", "Math.sqrt(-1)"][rng.below(6)])})
        }
        8 => json!({"__fn": "(d) => d"}),
        9 => json!([1e9, -1e9]),
        10 => json!(
            [
                "circle",
                "rect",
                "star",
                "hexagon",
                "donut",
                "image",
                "html",
                "nope",
                "cubic",
                "polyline",
                "quadratic",
                "line"
            ][rng.below(12)]
        ),
        11 => json!(
            [
                "grid",
                "circular",
                "concentric",
                "radial",
                "dagre",
                "antv-dagre",
                "force",
                "mindmap",
                ""
            ][rng.below(9)]
        ),
        12 => {
            // 深嵌套。
            let mut v = json!(1);
            for _ in 0..rng.below(60) {
                v = json!([v]);
            }
            v
        }
        _ => json!("NaN"),
    }
}

/// 结构变异：随机走到一处，换掉 / 删掉 / 复制。
fn mutate(v: &mut Value, rng: &mut Rng, depth: usize) {
    match v {
        Value::Object(m) if !m.is_empty() && depth < 8 => {
            let keys: Vec<String> = m.keys().cloned().collect();
            let k = keys[rng.below(keys.len())].clone();
            match rng.below(6) {
                0 => {
                    m.remove(&k);
                }
                1 => {
                    m.insert(k, random_leaf(rng));
                }
                2 => {
                    let extra = [
                        "type",
                        "style",
                        "combo",
                        "layout",
                        "size",
                        "x",
                        "y",
                        "states",
                        "palette",
                        "sortBy",
                        "focusNode",
                        "controlPoints",
                        "source",
                        "target",
                    ];
                    m.insert(extra[rng.below(extra.len())].to_string(), random_leaf(rng));
                }
                _ => {
                    if let Some(c) = m.get_mut(&k) {
                        mutate(c, rng, depth + 1);
                    }
                }
            }
        }
        Value::Array(a) if !a.is_empty() && depth < 8 => {
            let i = rng.below(a.len());
            match rng.below(5) {
                0 => {
                    a.remove(i);
                }
                1 => {
                    let c = a[i].clone();
                    a.insert(rng.below(a.len() + 1), c);
                }
                2 => a[i] = random_leaf(rng),
                _ => mutate(&mut a[i], rng, depth + 1),
            }
        }
        _ => *v = random_leaf(rng),
    }
}

/// 检查几何：尺寸有限、不过大、图元的坐标有限。
fn check(g: &Geometry, name: &str) {
    assert!(
        g.width.is_finite() && g.height.is_finite(),
        "{name}: non-finite size"
    );
    assert!(
        g.width < 1e7 && g.height < 1e7,
        "{name}: size {}×{}",
        g.width,
        g.height
    );
    for p in &g.prims {
        let ok = match p {
            Prim::Shape { rect, .. } => rect.x.is_finite() && rect.y.is_finite(),
            Prim::Text { rect, angle, .. } => {
                rect.x.is_finite() && rect.y.is_finite() && angle.is_finite()
            }
            Prim::Path { points, .. } | Prim::Polygon { points, .. } => {
                points.iter().all(|q| q.x.is_finite() && q.y.is_finite())
            }
        };
        assert!(ok, "{name}: non-finite primitive");
    }
}

/// 跑一个用例：解析、像素布局、终端 100 / 60 列。
fn run(src: &str, name: &str) {
    let t0 = Instant::now();
    let r = catch_unwind(AssertUnwindSafe(|| {
        // P4 交互：behaviors / plugins 解析不 panic。
        let _ = g6::interaction(src);
        if let Ok(p) = g6::parse(src) {
            if let Ok(g) = layout(&p, &PixelMetrics::new(16.0), &LayoutOptions::default()) {
                check(&g, name);
                // 命中索引与状态机：几个点的命中、悬停、单击、键盘光标不 panic。
                let ix = vizcomp::graph_index::GraphIndex::of(&g, true);
                let mut st = vizcomp::graph::State::default();
                let b = vizcomp::graph::Behaviors::browse();
                for (k, at) in [
                    (0.0, 0.0),
                    (g.width / 2.0, g.height / 2.0),
                    (g.width, g.height),
                ]
                .into_iter()
                .enumerate()
                {
                    let hit = ix.hit(at, 4.0);
                    let evs = [
                        vizcomp::graph::Event::Move { at, hit },
                        vizcomp::graph::Event::Press {
                            at,
                            hit,
                            mods: Default::default(),
                        },
                        vizcomp::graph::Event::Release { at, hit },
                        vizcomp::graph::Event::Key(if k == 0 {
                            vizcomp::graph::GraphKey::Next
                        } else {
                            vizcomp::graph::GraphKey::Collapse
                        }),
                    ];
                    for e in evs {
                        for a in vizcomp::graph::handle(&st, &ix, &b, e) {
                            st.apply(&a);
                        }
                    }
                }
            }
            // 交互式折叠：每隔一个节点 / combo 折叠后重新解析、布局。
            // 只对不大的输入做（大输入第一遍已经量过时间；再解析一遍会超出单例的时间上限）。
            if src.len() < 64 * 1024
                && let diagram::Diagram::Network(n) = &p.diagram
            {
                let mut ov = g6::Overrides::default();
                for id in n
                    .nodes
                    .iter()
                    .map(|x| &x.id)
                    .chain(n.combos.iter().map(|c| &c.id))
                    .step_by(2)
                {
                    ov.collapsed.insert(id.clone(), true);
                }
                if let Ok(q) = g6::parse_state(src, &g6::Limits::default(), &ov)
                    && let Ok(g) = layout(&q, &PixelMetrics::new(16.0), &LayoutOptions::default())
                {
                    check(&g, name);
                }
            }
            let mut d = TermDiagram::new(p);
            for w in [100, 60] {
                if let Ok(r) = d.render(w) {
                    assert!(
                        r.grid.width() * r.grid.height() <= 4_000_000,
                        "{name}: too many cells"
                    );
                }
            }
        }
    }));
    assert!(
        r.is_ok(),
        "{name}: panic on input:\n{}",
        &src[..src.len().min(2000)]
    );
    let dt = t0.elapsed();
    // 调试：`G6_FUZZ_DUMP=<目录>` 时把超时的输入写出来，便于用 `render` 示例复现。
    if dt >= Duration::from_millis(500)
        && let Some(dir) = std::env::var_os("G6_FUZZ_DUMP")
    {
        let _ = std::fs::write(std::path::Path::new(&dir).join("slow.json"), src);
    }
    assert!(
        dt < Duration::from_millis(500),
        "{name}: took {dt:?} ({} bytes): {}",
        src.len(),
        &src[..src.len().min(300)]
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "release only")]
fn random_and_mutated_inputs_never_panic() {
    let mut seeds = seeds();
    if let Ok(dir) = std::env::var("G6_FUZZ_CORPUS") {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if let Ok(s) = std::fs::read_to_string(e.path())
                && let Ok(v) = serde_json::from_str::<Value>(&s)
                && s.len() < 512 * 1024
            {
                seeds.push(v);
            }
        }
    }
    let cases: usize = std::env::var("G6_FUZZ_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1500);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let t0 = Instant::now();
    for case in 0..cases {
        let mut v = seeds[rng.below(seeds.len())].clone();
        for _ in 0..1 + rng.below(6) {
            mutate(&mut v, &mut rng, 0);
        }
        let mut s = v.to_string();
        if rng.below(5) == 0 {
            // 文本变异：截断或插入随机字符。
            let at = rng.below(s.len() + 1);
            let at = (0..=at).rev().find(|&i| s.is_char_boundary(i)).unwrap_or(0);
            if rng.below(2) == 0 {
                s.truncate(at);
            } else {
                s.insert_str(at, ["{", "]", "\"", "\\u0000", "é", ",,"][rng.below(6)]);
            }
        }
        run(&s, &format!("case {case}"));
    }
    // 纯随机字节串。
    for case in 0..200 {
        let n = rng.below(300);
        let s: String = (0..n)
            .map(|_| char::from(b" {}[]\":,0123456789abcdeftrunl-.e"[rng.below(32)]))
            .collect();
        run(&s, &format!("random {case}"));
    }
    eprintln!("{cases} mutated + 200 random cases in {:?}", t0.elapsed());
}
