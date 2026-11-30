//! 与 mermaid 参考渲染对照（参考图由 `crates/mermaid/tools/mermaid-ref/render-refs.sh` 生成）：
//!
//! ```sh
//! cd crates/eguidiagram && cargo run --release --features offscreen --example compare -- \
//!   [--corpus ~/.cache/gsdv-work/mermaid/corpus] [--refs ~/.cache/gsdv-work/mermaid/ref] [--out ~/.cache/gsdv-work/mermaid/compare] \
//!   [--kind flowchart|sequence] [--filter 098,101] [--baseline old/scores.tsv] [--shots 098,s:001] [--worst 25] [--curve rounded]
//! ```
//!
//! 每个语料文件：用 mermaid 默认字体与主题离屏渲染（1 单位 = 1px，与参考图同一比例），打结构容差分与
//! 像素严格分（见 `eguidiagram::compare`）。输出 `<out>/scores.tsv`（每文件一行）、`<out>/report.md`
//! （各特性分桶的 mean / median / p90；给了 `--baseline` 时并列前后对比）、`<out>/shots/*.png`
//! （参考 | 我们 | 叠加）。

use eguidiagram::Style;
use eguidiagram::compare::{
    SBox, SLine, SText, Structure, align_pair, pixel_scores, side_by_side, structure_score,
};
use eguidiagram::offscreen::{Image, Offscreen};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, Default)]
struct Row {
    kind: String,
    name: String,
    status: String,
    tolerant: f64,
    strict: f64,
    pix_tol: f64,
    text: f64,
    boxes: f64,
    lines: f64,
    tags: Vec<String>,
}

struct Args {
    corpus: PathBuf,
    refs: PathBuf,
    out: PathBuf,
    kinds: Vec<String>,
    filter: Vec<String>,
    baseline: Option<PathBuf>,
    shots: Vec<String>,
    worst: usize,
    curve: Option<diagram::geom::Curve>,
}

/// 语料与参考图的缓存目录（`crates/mermaid/tools/corpus.sh` 与 `render-refs.sh` 的默认输出）。
///
/// 示例：`cache_dir("ref")` -> `$HOME/.cache/gsdv-work/mermaid/ref`。
fn cache_dir(sub: &str) -> PathBuf {
    let home = std::env::var_os("HOME").unwrap_or_default();
    PathBuf::from(home)
        .join(".cache/gsdv-work/mermaid")
        .join(sub)
}

fn args() -> Args {
    let mut a = Args {
        corpus: cache_dir("corpus"),
        refs: cache_dir("ref"),
        out: cache_dir("compare"),
        kinds: vec!["flowchart".into(), "sequence".into()],
        filter: Vec::new(),
        baseline: None,
        shots: Vec::new(),
        worst: 25,
        curve: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let v = it.next().unwrap_or_default();
        let list = |v: &str| v.split(',').map(str::to_string).collect::<Vec<_>>();
        match k.as_str() {
            "--corpus" => a.corpus = v.into(),
            "--refs" => a.refs = v.into(),
            "--out" => a.out = v.into(),
            "--kind" => a.kinds = list(&v),
            "--filter" => a.filter = list(&v),
            "--baseline" => a.baseline = Some(v.into()),
            "--shots" => a.shots = list(&v),
            "--worst" => a.worst = v.parse().unwrap_or(25),
            "--curve" => a.curve = diagram::geom::Curve::from_name(&v),
            _ => {
                eprintln!("unknown argument {k}");
                std::process::exit(2);
            }
        }
    }
    a
}

/// 特性分桶（从源码粗略识别）。
fn tags(kind: &str, src: &str) -> Vec<String> {
    let mut t = vec![format!("{kind}:all")];
    let lines: Vec<String> = src.lines().map(|l| l.trim().to_string()).collect();
    let starts = |w: &str| {
        lines.iter().any(|l| {
            l.split(|c: char| c.is_whitespace() || c == ':')
                .next()
                .is_some_and(|f| f.eq_ignore_ascii_case(w))
        })
    };
    let config =
        src.contains("%%{") || (src.trim_start().starts_with("---") && src.contains("config:"));
    let mut add = |on: bool, name: &str| {
        if on {
            t.push(format!("{kind}:{name}"));
        }
    };
    add(config, "config");
    if kind == "flowchart" {
        use diagram::flowchart::{Direction, EndRef};
        use diagram::geom::{LineKind, Marker, Symbol};
        let Ok(parsed) = mermaid::parse(src) else {
            return t;
        };
        let diagram::Diagram::Flowchart(fc) = &parsed.diagram else {
            return t;
        };
        let dir = match fc.direction {
            Direction::TB => "TB",
            Direction::BT => "BT",
            Direction::LR => "LR",
            Direction::RL => "RL",
        };
        add(true, &format!("dir-{dir}"));
        let sub = !fc.clusters.is_empty();
        add(sub, "subgraph");
        add(fc.clusters.len() >= 2, "subgraph-multi");
        add(
            fc.clusters.iter().any(|c| c.parent.is_some()),
            "subgraph-nested",
        );
        add(
            fc.edges.iter().any(|e| {
                let cl = |r: &EndRef| match r {
                    EndRef::Node(n) => fc.node_cluster.get(*n).copied().flatten(),
                    EndRef::Cluster(c) => Some(*c),
                };
                matches!(e.from, EndRef::Cluster(_))
                    || matches!(e.to, EndRef::Cluster(_))
                    || cl(&e.from) != cl(&e.to)
            }) && sub,
            "subgraph-cross-edges",
        );
        add(fc.nodes.iter().any(|n| n.shape != Symbol::Rect), "shapes");
        add(
            fc.edges.iter().any(|e| {
                e.kind != LineKind::Solid
                    || !matches!(e.end, Marker::Arrow | Marker::None)
                    || e.start != Marker::None
            }),
            "edge-styles",
        );
        add(fc.edges.iter().any(|e| e.label.is_some()), "edge-labels");
        add(
            starts("classDef") || starts("style") || starts("linkStyle") || src.contains(":::"),
            "styled",
        );
        add(fc.nodes.len() >= 15, "large");
    } else {
        add(
            ["loop", "alt", "opt", "par", "critical", "break"]
                .iter()
                .any(|w| starts(w)),
            "fragments",
        );
        add(starts("rect"), "rect");
        add(starts("note"), "notes");
        add(
            starts("activate") || src.contains(">>+") || src.contains(">>-") || src.contains("->+"),
            "activations",
        );
        add(starts("autonumber"), "autonumber");
        add(starts("box"), "box");
        add(starts("create") || starts("destroy"), "create-destroy");
        add(starts("actor") || src.contains("\"type\""), "actors");
        add(
            src.contains("-x") || src.contains("-)") || src.contains("<<->>"),
            "arrows",
        );
    }
    t
}

fn read_ref(path: &Path) -> Option<(bool, Structure)> {
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    let ok = v["ok"].as_bool().unwrap_or(false);
    let f = |x: &serde_json::Value, k: &str| x[k].as_f64().unwrap_or(0.0);
    let rect = |x: &serde_json::Value| [f(x, "x"), f(x, "y"), f(x, "w"), f(x, "h")];
    let mut s = Structure::default();
    for b in v["boxes"].as_array().into_iter().flatten() {
        let kind = b["kind"].as_str().unwrap_or("").to_string();
        if kind == "fragment-tab" {
            continue;
        }
        s.boxes.push(SBox {
            kind,
            rect: rect(b),
        });
    }
    for l in v["lines"].as_array().into_iter().flatten() {
        let pts: Vec<[f64; 2]> = l["points"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?]))
            .collect();
        s.lines.push(SLine {
            kind: l["kind"].as_str().unwrap_or("").to_string(),
            points: eguidiagram::compare::resample(&pts, 4.0),
        });
    }
    for t in v["texts"].as_array().into_iter().flatten() {
        s.texts.push(SText {
            text: t["text"].as_str().unwrap_or("").to_string(),
            rect: rect(t),
        });
    }
    Some((ok, s))
}

const PAD: f32 = 8.0;

fn score_one(
    off: &mut Offscreen,
    style: &Style,
    kind: &str,
    file: &Path,
    refs: &Path,
    (shot_dir, curve): (Option<&Path>, Option<diagram::geom::Curve>),
) -> Row {
    let name = file
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let src = fs::read_to_string(file).unwrap_or_default();
    let mut row = Row {
        kind: kind.into(),
        name: name.clone(),
        tags: tags(kind, &src),
        ..Row::default()
    };
    let Some((ref_ok, rs)) = read_ref(&refs.join(kind).join(format!("{name}.json"))) else {
        row.status = "no-ref".into();
        return row;
    };
    let mut geom =
        match mermaid::parse(&src).and_then(|p| diagram::egui::layout(&p, Some(&off.ctx), style)) {
            Ok(g) => g,
            Err(_) if !ref_ok => {
                row.status = "both-reject".into();
                return row;
            }
            Err(_) => {
                row.status = "our-error".into();
                return row;
            }
        };
    if !ref_ok {
        row.status = "ref-reject".into();
        return row;
    }
    if let Some(c) = curve {
        geom.curve = c;
    }
    let ours = Structure::from_geometry(&geom, f64::from(PAD));
    if std::env::var_os("COMPARE_DUMP").is_some() {
        // 调试：两边的框（种类、x、y、w、h）。
        for (side, s) in [("ours", &ours), ("ref", &rs)] {
            for b in &s.boxes {
                let r = b.rect.map(|v| v.round());
                eprintln!("{name} {side} {} {r:?}", b.kind);
            }
        }
    }
    let s = structure_score(&ours, &rs);
    row.tolerant = s.total;
    row.text = s.text;
    row.boxes = s.boxes;
    row.lines = s.lines;
    let img = off.render(&geom, style, PAD);
    let ref_png = refs.join(kind).join(format!("{name}.png"));
    match Image::load_png(&ref_png) {
        Ok(r) => {
            let (a, b) = align_pair(&r, &img, 6);
            let (strict, pt) = pixel_scores(&a, &b);
            row.strict = strict;
            row.pix_tol = pt;
            if let Some(dir) = shot_dir {
                let _ = side_by_side(&a, &b).save_png(&dir.join(format!("{kind}-{name}.png")));
            }
        }
        Err(_) => {
            row.strict = 1.0;
            row.pix_tol = 1.0;
        }
    }
    row.status = "ok".into();
    row
}

fn stats(v: &mut [f64]) -> (f64, f64, f64) {
    if v.is_empty() {
        return (f64::NAN, f64::NAN, f64::NAN);
    }
    v.sort_by(f64::total_cmp);
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    let q = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
    (mean, q(0.5), q(0.9))
}

fn read_tsv(path: &Path) -> Vec<Row> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            if c.len() < 10 {
                return None;
            }
            let f = |i: usize| c[i].parse().unwrap_or(f64::NAN);
            Some(Row {
                kind: c[0].into(),
                name: c[1].into(),
                status: c[2].into(),
                tolerant: f(3),
                strict: f(4),
                pix_tol: f(5),
                text: f(6),
                boxes: f(7),
                lines: f(8),
                tags: c[9].split(',').map(str::to_string).collect(),
            })
        })
        .collect()
}

fn buckets(rows: &[Row]) -> BTreeMap<String, Vec<&Row>> {
    let mut b: BTreeMap<String, Vec<&Row>> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.status == "ok") {
        for t in &r.tags {
            b.entry(t.clone()).or_default().push(r);
        }
    }
    b
}

fn main() {
    let a = args();
    let shots_dir = a.out.join("shots");
    fs::create_dir_all(&shots_dir).expect("out dir");
    let mut jobs: Vec<(String, PathBuf)> = Vec::new();
    for kind in &a.kinds {
        let Ok(rd) = fs::read_dir(a.corpus.join(kind)) else {
            continue;
        };
        let mut files: Vec<PathBuf> = rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
            .collect();
        files.sort();
        for f in files {
            let stem = f
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            if a.filter.is_empty()
                || a.filter
                    .iter()
                    .any(|x| *x == stem || *x == format!("{}:{stem}", &kind[..1]))
            {
                jobs.push((kind.clone(), f));
            }
        }
    }
    let shot_set: Vec<String> = a.shots.clone();
    let queue = Mutex::new(jobs.into_iter().enumerate().collect::<Vec<_>>());
    let results = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(8);
    let start = std::time::Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let (mut off, style) = Offscreen::with_mermaid_fonts();
                loop {
                    let Some((i, (kind, file))) = queue.lock().unwrap().pop() else {
                        break;
                    };
                    let stem = file
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    let want_shot = shot_set.iter().any(|s| {
                        *s == stem || *s == format!("{}:{stem}", &kind[..1]) || s == "all"
                    });
                    let row = catch_unwind(AssertUnwindSafe(|| {
                        score_one(
                            &mut off,
                            &style,
                            &kind,
                            &file,
                            &a.refs,
                            (want_shot.then_some(shots_dir.as_path()), a.curve),
                        )
                    }))
                    .unwrap_or_else(|_| {
                        // panic 后重建渲染器（egui 上下文可能处于半帧状态）。
                        (off, _) = Offscreen::with_mermaid_fonts();
                        Row {
                            kind: kind.clone(),
                            name: stem.clone(),
                            status: "panic".into(),
                            ..Row::default()
                        }
                    });
                    results.lock().unwrap().push((i, row));
                }
            });
        }
    });
    let mut rows: Vec<(usize, Row)> = results.into_inner().unwrap();
    rows.sort_by_key(|r| r.0);
    let rows: Vec<Row> = rows.into_iter().map(|r| r.1).collect();
    // scores.tsv
    let mut tsv =
        String::from("kind\tname\tstatus\ttolerant\tstrict\tpix_tol\ttext\tboxes\tlines\ttags\n");
    for r in &rows {
        let _ = writeln!(
            tsv,
            "{}\t{}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{}",
            r.kind,
            r.name,
            r.status,
            r.tolerant,
            r.strict,
            r.pix_tol,
            r.text,
            r.boxes,
            r.lines,
            r.tags.join(",")
        );
    }
    fs::write(a.out.join("scores.tsv"), tsv).expect("write scores");
    // report.md
    let base = a.baseline.as_deref().map(read_tsv).unwrap_or_default();
    let base_b = buckets(&base);
    let mut md = String::new();
    let mut status: BTreeMap<(String, String), usize> = BTreeMap::new();
    for r in &rows {
        *status
            .entry((r.kind.clone(), r.status.clone()))
            .or_default() += 1;
    }
    let _ = writeln!(md, "# eguidiagram vs mermaid-cli\n");
    let _ = writeln!(
        md,
        "{} files in {:.1}s. Scores are mean error (0 = identical, lower is better), in %.\n",
        rows.len(),
        start.elapsed().as_secs_f64()
    );
    for ((k, s), n) in &status {
        let _ = writeln!(md, "- {k} {s}: {n}");
    }
    let _ = writeln!(md);
    let head = if base.is_empty() {
        "| bucket | n | tolerant mean | median | p90 | strict mean | median | p90 | text | boxes | lines |\n|---|---|---|---|---|---|---|---|---|---|---|"
    } else {
        "| bucket | n | tolerant before | after | Δ | median after | p90 after | strict before | after | Δ | text | boxes | lines |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|"
    };
    let _ = writeln!(md, "{head}");
    for (name, list) in buckets(&rows) {
        let mut tol: Vec<f64> = list.iter().map(|r| r.tolerant).collect();
        let mut st: Vec<f64> = list.iter().map(|r| r.strict).collect();
        let mean =
            |f: fn(&Row) -> f64| list.iter().map(|r| f(r)).sum::<f64>() / list.len() as f64 * 100.0;
        let (tm, tmed, tp) = stats(&mut tol);
        let (sm, smed, sp) = stats(&mut st);
        let p = |v: f64| v * 100.0;
        if base.is_empty() {
            let _ = writeln!(
                md,
                "| {name} | {} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |",
                list.len(),
                p(tm),
                p(tmed),
                p(tp),
                p(sm),
                p(smed),
                p(sp),
                mean(|r| r.text),
                mean(|r| r.boxes),
                mean(|r| r.lines)
            );
        } else {
            // 前后对比只在两边都 ok 的文件上算。
            let before: Vec<&Row> = base_b.get(&name).cloned().unwrap_or_default();
            let names: std::collections::HashSet<&str> =
                before.iter().map(|r| r.name.as_str()).collect();
            let after: Vec<&&Row> = list
                .iter()
                .filter(|r| names.contains(r.name.as_str()))
                .collect();
            let anames: std::collections::HashSet<&str> =
                after.iter().map(|r| r.name.as_str()).collect();
            let before: Vec<&Row> = before
                .into_iter()
                .filter(|r| anames.contains(r.name.as_str()))
                .collect();
            let m = |v: &[f64]| {
                if v.is_empty() {
                    f64::NAN
                } else {
                    v.iter().sum::<f64>() / v.len() as f64 * 100.0
                }
            };
            let tb = m(&before.iter().map(|r| r.tolerant).collect::<Vec<_>>());
            let ta = m(&after.iter().map(|r| r.tolerant).collect::<Vec<_>>());
            let sb = m(&before.iter().map(|r| r.strict).collect::<Vec<_>>());
            let sa = m(&after.iter().map(|r| r.strict).collect::<Vec<_>>());
            let _ = writeln!(
                md,
                "| {name} | {} | {tb:.1} | {ta:.1} | {:+.1} | {:.1} | {:.1} | {sb:.1} | {sa:.1} | {:+.1} | {:.1} | {:.1} | {:.1} |",
                after.len(),
                ta - tb,
                p(tmed),
                p(tp),
                sa - sb,
                mean(|r| r.text),
                mean(|r| r.boxes),
                mean(|r| r.lines)
            );
        }
    }
    let mut ok: Vec<&Row> = rows.iter().filter(|r| r.status == "ok").collect();
    ok.sort_by(|x, y| y.tolerant.total_cmp(&x.tolerant));
    let _ = writeln!(md, "\n## worst {} (tolerant)\n", a.worst);
    let _ = writeln!(
        md,
        "| file | tolerant | strict | text | boxes | lines | tags |\n|---|---|---|---|---|---|---|"
    );
    for r in ok.iter().take(a.worst) {
        let _ = writeln!(
            md,
            "| {}/{} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {} |",
            r.kind,
            r.name,
            r.tolerant * 100.0,
            r.strict * 100.0,
            r.text * 100.0,
            r.boxes * 100.0,
            r.lines * 100.0,
            r.tags
                .iter()
                .filter(|t| !t.ends_with(":all"))
                .map(|t| t.split(':').nth(1).unwrap_or(""))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    let errs: Vec<String> = rows
        .iter()
        .filter(|r| r.status == "our-error" || r.status == "panic")
        .map(|r| format!("{}/{} ({})", r.kind, r.name, r.status))
        .collect();
    if !errs.is_empty() {
        let _ = writeln!(md, "\n## our errors / panics\n\n{}", errs.join("\n"));
    }
    fs::write(a.out.join("report.md"), &md).expect("write report");
    // 终端：只打总表。
    for l in md.lines().take_while(|l| !l.starts_with("## worst")) {
        println!("{l}");
    }
}
