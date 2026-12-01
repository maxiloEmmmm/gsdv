//! 语料统计与终端渲染：解析目录里的每个 G6 options JSON，按 100 / 60 列画字符格。
//!
//! ```sh
//! cd crates/g6 && cargo run --release --example corpus -- ~/.cache/gsdv-work/g6/site [输出目录]
//! ```
//!
//! 输出：每个文件的状态（`ok` / `warn` / `error` / `panic`）、是否 P1 范围（布局类型是后续阶段的算 out-of-scope）、
//! 警告数、两种宽度下是否放得下、耗时；汇总表与最常见的警告。给了输出目录时把 100 / 60 列的文字写到
//! `<输出>/<名字>.100.txt` / `.60.txt`。

use diagram::term::TermDiagram;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;

/// 后续阶段的布局（不在 P1 范围）。
const LATER: &[&str] = &[
    "force",
    "d3-force",
    "d3-force-3d",
    "force-atlas2",
    "fruchterman",
    "fruchterman-gpu",
    "gforce",
    "mds",
    "random",
    "compact-box",
    "dendrogram",
    "indented",
    "mindmap",
    "fishbone",
    "snake",
    "combo-combined",
];

/// 文件的布局类型（数组取第一个；没有为空）。示例：`{"layout":{"type":"grid"}}` -> `"grid"`。
fn layout_type(src: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(src).unwrap_or_default();
    let l = match v.get("layout") {
        Some(serde_json::Value::Array(a)) => a.first().cloned(),
        other => other.cloned(),
    };
    l.and_then(|l| l.get("type").and_then(|t| t.as_str()).map(String::from))
        .unwrap_or_default()
}

/// 入口。示例：见文件头。
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.first().expect("语料目录");
    let out = args.get(1);
    if let Some(o) = out {
        std::fs::create_dir_all(o).expect("输出目录");
    }
    std::panic::set_hook(Box::new(|_| {}));
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .expect("语料目录")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    names.sort();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut warns: BTreeMap<String, usize> = BTreeMap::new();
    let mut out_of_scope = 0;
    let mut worst = (0.0f64, String::new());
    let mut fits = [0usize; 2];
    for path in &names {
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let src = std::fs::read_to_string(path).unwrap_or_default();
        let ly = layout_type(&src);
        let later = LATER.contains(&ly.as_str());
        if later {
            out_of_scope += 1;
        }
        let t0 = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| {
            let parsed = g6::parse(&src)?;
            let msgs: Vec<String> = parsed.warnings.iter().map(|w| w.message.clone()).collect();
            let mut d = TermDiagram::new(parsed);
            let mut texts = Vec::new();
            let mut fit = [false; 2];
            for (k, w) in [100usize, 60].into_iter().enumerate() {
                let r = d.render(w)?;
                fit[k] = r.fits;
                texts.push(r.grid.to_plain());
            }
            Ok::<_, diagram::diag::Error>((msgs, texts, fit))
        }));
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        if ms > worst.0 {
            worst = (ms, name.clone());
        }
        let status = match &result {
            Ok(Ok((msgs, texts, fit))) => {
                for m in msgs {
                    let key: String = m.chars().take(80).collect();
                    *warns.entry(key).or_default() += 1;
                }
                for k in 0..2 {
                    fits[k] += usize::from(fit[k]);
                }
                if let Some(o) = out {
                    for (w, t) in [100, 60].iter().zip(texts) {
                        let _ = std::fs::write(format!("{o}/{name}.{w}.txt"), t);
                    }
                }
                if msgs.is_empty() { "ok" } else { "warn" }
            }
            Ok(Err(e)) => {
                eprintln!("{name}: error: {}", e.diagnostic().message);
                "error"
            }
            Err(_) => {
                eprintln!("{name}: PANIC");
                "panic"
            }
        };
        *counts.entry(status).or_default() += 1;
        println!(
            "{name}\t{status}\t{}\t{ly}\t{ms:.1}ms",
            if later { "later" } else { "P1" }
        );
    }
    println!("\n== {} files", names.len());
    for (k, v) in &counts {
        println!("{k}: {v}");
    }
    println!("out-of-scope layouts (rendered with fallback): {out_of_scope}");
    println!("fit 100 cols: {}, fit 60 cols: {}", fits[0], fits[1]);
    println!("slowest: {} ({:.1} ms)", worst.1, worst.0);
    println!("\n== top warnings");
    let mut w: Vec<_> = warns.into_iter().collect();
    w.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (m, n) in w.into_iter().take(30) {
        println!("{n:4} × {m}");
    }
}
