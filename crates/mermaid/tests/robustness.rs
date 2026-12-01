//! 随机输入的稳健性（只在 release 下跑，与 `perf_gates` 同样的模式）：
//!
//! ```sh
//! cd crates/mermaid && cargo test --release --test robustness -- --nocapture
//! TERMDIAGRAM_FUZZ_CORPUS=~/.cache/gsdv-work/mermaid/corpus TERMDIAGRAM_FUZZ_CASES=20000 \
//!   cargo test --release --test robustness -- --nocapture
//! ```
//!
//! 种子是内置的样例（可以用 `TERMDIAGRAM_FUZZ_CORPUS` 再加一个目录下的全部 `.mmd`），每个用例对种子做
//! 1～8 次确定性的变异（删 / 复制 / 交换片段、插入语法记号、随机字符、深嵌套、超长行），另有一部分
//! 是纯随机的记号串。每个用例：解析、字符格与像素度量各布局一次、终端渲染 100 与 60 列。断言：
//! 不 panic、单个用例 < 250ms、几何尺寸有限且有界、图元数与字符格数有界。
#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use diagram::diag::Limits;
use diagram::geom::{Geometry, Prim};
use diagram::metrics::{CellLayout, PixelMetrics};
use diagram::term::TermDiagram;
use diagram::{LayoutOptions, layout};
use mermaid::parse;
use termdiagram::CellMetrics;

/// 确定性的伪随机数（xorshift64*）。
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

const SEEDS: &[&str] = &[
    "flowchart TD\n  A([Start]) --> B{Valid?}\n  B -->|yes| C[(Store)]\n  B -->|no| D{{Retry}}\n  D -.-> A\n  C ==> E((Done))\n  subgraph S [Storage]\n    C\n  end",
    "flowchart TB\n    c1-->a2\n    subgraph one\n    a1-->a2\n    end\n    subgraph two\n    b1-->b2\n    end\n    subgraph three\n    c1-->c2\n    end",
    "graph LR\n  A[Hard] -->|Text| B(Round)\n  B --> C{Decision}\n  C -->|One| D[Result 1]\n  C -->|Two| E[Result 2]\n  classDef red fill:#f00\n  class D red\n  linkStyle 0 stroke:#f66,stroke-width:2px",
    "---\ntitle: T\nconfig:\n  theme: forest\n  flowchart:\n    curve: linear\n---\nflowchart RL\n  subgraph outer\n    direction TB\n    subgraph inner\n      x --> y\n    end\n    y --> z\n  end\n  z --> outer\n  w@{ shape: cyl, label: \"DB\" } e1@--> x\n  e1@{ curve: step }",
    "%%{init: {'theme':'dark','flowchart':{'nodeSpacing':80}}}%%\nflowchart BT\n  a & b --> c & d\n  c --o e --x f\n  f <--> a\n  g ~~~ h\n  click a callback",
    "sequenceDiagram\n  autonumber\n  participant A as Alice\n  actor B as Bob\n  A->>+B: Hello\n  loop every minute\n    B-->>A: ping\n  end\n  Note right of B: a note\n  B-->>-A: done",
    "sequenceDiagram\n  box Aqua Group\n  participant a\n  participant b\n  end\n  a ->>b: Hello Bob?\n  create participant c\n  b ->> c: hi\n  destroy c\n  b -x c: bye\n  alt ok\n    a-|\\b: half\n  else no\n    a()->>()b: central\n  end\n  par x\n    a-)b: async\n  and y\n    rect rgb(0,0,255)\n      b->>a: in rect\n    end\n  end\n  critical c\n    a->>a: self\n  option o\n    Note over a,b: over\n  end",
];

const TOKENS: &[&str] = &[
    "-->",
    "---",
    "-.->",
    "==>",
    "~~~",
    "--o",
    "--x",
    "<-->",
    "|lbl|",
    "-- t -->",
    "[",
    "]",
    "(",
    ")",
    "{",
    "}",
    "((",
    "))",
    "[(",
    ")]",
    "{{",
    "}}",
    ">",
    "[/",
    "/]",
    "\"",
    "`",
    "\n",
    ";",
    ":::",
    "@{",
    "subgraph ",
    "end",
    "direction LR",
    "classDef c fill:#f00",
    "style A fill:#0f0",
    "linkStyle 0 ",
    "%%",
    "%%{init: {",
    "}%%",
    "---\n",
    "loop x",
    "alt y",
    "else",
    "opt",
    "par",
    "and",
    "critical",
    "break",
    "rect rgb(1,2,3)",
    "Note over A,B: n",
    "Note left of A: n",
    "activate A",
    "deactivate A",
    "->>",
    "-->>",
    "-x",
    "-)",
    "<<->>",
    "+",
    "-",
    "()",
    "autonumber",
    "box",
    "create participant Z",
    "destroy A",
    "participant A as B",
    "actor X",
    "title t",
    "<br>",
    "&amp;",
    "#9829;",
    "图",
    "\u{200b}",
    "\t",
    "A",
    "B",
    "x1",
    "  ",
];

fn mutate(rng: &mut Rng, src: &str) -> String {
    let mut s: Vec<char> = src.chars().collect();
    let rounds = 1 + rng.below(8);
    for _ in 0..rounds {
        let n = s.len();
        match rng.below(9) {
            0 if n > 0 => {
                // 删一段。
                let a = rng.below(n);
                let b = (a + 1 + rng.below(20)).min(n);
                s.drain(a..b);
            }
            1 if n > 0 => {
                // 复制一段到别处。
                let a = rng.below(n);
                let b = (a + 1 + rng.below(40)).min(n);
                let piece: Vec<char> = s[a..b].to_vec();
                let at = rng.below(s.len() + 1);
                s.splice(at..at, piece);
            }
            2 | 3 => {
                let tok = TOKENS[rng.below(TOKENS.len())];
                let at = rng.below(n + 1);
                s.splice(at..at, tok.chars());
            }
            4 => {
                // 随机字符（含控制字符、宽字符、代理以外的任意标量）。
                let c = char::from_u32((rng.next() % 0x3_0000) as u32).unwrap_or('?');
                let at = rng.below(n + 1);
                s.insert(at, c);
            }
            5 => {
                // 交换两行。
                let text: String = s.iter().collect();
                let mut lines: Vec<&str> = text.split('\n').collect();
                if lines.len() > 1 {
                    let (a, b) = (rng.below(lines.len()), rng.below(lines.len()));
                    lines.swap(a, b);
                }
                s = lines.join("\n").chars().collect();
            }
            6 => {
                // 深嵌套。
                let depth = 1 + rng.below(60);
                let (open, close) = if rng.below(2) == 0 {
                    ("\nsubgraph s\n", "\nend\n")
                } else {
                    ("\nloop l\n", "\nend\n")
                };
                let at = rng.below(n + 1);
                let mut ins = open.repeat(depth);
                ins.push_str("A-->B");
                if rng.below(2) == 0 {
                    ins.push_str(&close.repeat(depth));
                }
                s.splice(at..at, ins.chars());
            }
            7 => {
                // 超长行 / 超长链 / 很多边。
                let k = 1 + rng.below(200);
                let ins = match rng.below(3) {
                    0 => "x".repeat(k * 20),
                    1 => (0..k).map(|i| format!("n{i}-->")).collect::<String>() + "end1",
                    _ => format!("\nA -{}-> B\n", "-".repeat(k)),
                };
                let at = rng.below(n + 1);
                s.splice(at..at, ins.chars());
            }
            _ => {
                let at = rng.below(n + 1);
                s.splice(at..at, "\n".chars());
            }
        }
    }
    s.into_iter().collect()
}

fn random_tokens(rng: &mut Rng) -> String {
    let header = [
        "flowchart TD\n",
        "graph LR\n",
        "sequenceDiagram\n",
        "",
        "flowchart\n",
    ];
    let mut s = header[rng.below(header.len())].to_string();
    for _ in 0..rng.below(120) {
        s.push_str(TOKENS[rng.below(TOKENS.len())]);
        if rng.below(3) == 0 {
            s.push(' ');
        }
    }
    s
}

fn check_geom(g: &Geometry, what: &str, src: &str) {
    let ok = g.width.is_finite()
        && g.height.is_finite()
        && g.width >= 0.0
        && g.height >= 0.0
        && g.width < 5.0e6
        && g.height < 5.0e6;
    assert!(ok, "{what}: geometry {}x{} for\n{src:?}", g.width, g.height);
    assert!(g.prims.len() < 400_000, "{what}: {} prims", g.prims.len());
    for p in &g.prims {
        let finite = match p {
            Prim::Shape { rect, .. } | Prim::Text { rect, .. } => {
                rect.x.is_finite() && rect.y.is_finite() && rect.w.is_finite() && rect.h.is_finite()
            }
            Prim::Path { points, .. } | Prim::Polygon { points, .. } => {
                points.iter().all(|q| q.x.is_finite() && q.y.is_finite())
            }
        };
        assert!(finite, "{what}: non-finite prim {p:?} for\n{src:?}");
    }
}

/// 一个用例；返回耗时。
fn run_case(src: &str) -> Duration {
    let t = Instant::now();
    if let Ok(parsed) = parse(src) {
        let opts = LayoutOptions::default();
        if let Ok(g) = layout(&parsed, &CellLayout::comfortable(&CellMetrics), &opts) {
            check_geom(&g, "cells", src);
        }
        let wrap = LayoutOptions {
            max_label_width: Some(200.0),
            ..LayoutOptions::default()
        };
        if let Ok(g) = layout(&parsed, &PixelMetrics::new(16.0), &wrap) {
            check_geom(&g, "pixels", src);
        }
    }
    if let Ok(mut d) = mermaid::parse(src).map(TermDiagram::new) {
        for w in [100, 60] {
            if let Ok(r) = d.render(w) {
                let cells = r.grid.width() * r.grid.height();
                assert!(
                    cells <= Limits::default().max_cells,
                    "{cells} cells for\n{src:?}"
                );
            }
        }
    }
    t.elapsed()
}

fn seeds() -> Vec<String> {
    let mut out: Vec<String> = SEEDS.iter().map(|s| s.to_string()).collect();
    if let Ok(dir) = std::env::var("TERMDIAGRAM_FUZZ_CORPUS") {
        let mut stack = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "mmd")
                    && let Ok(s) = std::fs::read_to_string(&p)
                {
                    out.push(s);
                }
            }
        }
    }
    out
}

#[cfg(not(debug_assertions))]
#[test]
fn random_and_mutated_inputs_never_panic_and_stay_bounded() {
    let cases: usize = std::env::var("TERMDIAGRAM_FUZZ_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4000);
    let seeds = seeds();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut worst = (Duration::ZERO, String::new());
    let mut total = Duration::ZERO;
    for i in 0..cases {
        let src = if i % 5 == 4 {
            random_tokens(&mut rng)
        } else {
            let seed = rng.below(seeds.len());
            mutate(&mut rng, &seeds[seed])
        };
        let r = catch_unwind(AssertUnwindSafe(|| run_case(&src)));
        let dt = match r {
            Ok(dt) => dt,
            Err(_) => panic!("case {i} panicked on input:\n{src:?}"),
        };
        total += dt;
        if dt > worst.0 {
            worst = (dt, src);
        }
    }
    eprintln!(
        "robustness: {cases} cases from {} seeds in {:.2}s, slowest {:.1}ms",
        seeds.len(),
        total.as_secs_f64(),
        worst.0.as_secs_f64() * 1000.0
    );
    assert!(
        worst.0 < Duration::from_millis(250),
        "slowest case took {:?}:\n{:?}",
        worst.0,
        worst.1
    );
}
