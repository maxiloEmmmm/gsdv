//! Renders the TikZ corpus through texmath (gsdv's PGF driver) and
//! texpaint's picture renderer, and scores the images against reference
//! rasters (`tests/e2e/third_party/texpaint_tikz_reference.py`: Tectonic
//! with PGF's dvipdfmx driver, rendered by CoreGraphics).
//!
//! Usage: `tikz --corpus DIR --tree DIR [--px-per-pt F] [--reference DIR]
//! [--out DIR] [--only ID,ID] [--gate-raster] [--gate-perf] [--dump]`
//! - `--corpus`: `corpus.jsonl` (`id`, `category`, `tex`);
//! - `--tree`: the LaTeX tree with CTAN's pgf flattened into it (as
//!   `rtex_tikz_corpus.sh` leaves it in `$TIKZ_CORPUS/run/tree`); its
//!   files and `TeXfonts/*.tfm` are loaded into memory, the format is
//!   built there and a snapshot made with `texmath::TIKZ_PREAMBLE`;
//! - glyphs come from texbundle's Type 1 fonts (`FontStore`);
//! - `--reference`: `<id>.ppm` reference rasters at the same
//!   `--px-per-pt`, scored per channel (`compare.rs` of the formula
//!   example): coverage-weighted IoU and ink bounding boxes;
//! - `--gate-raster`: every scored picture reaches soft IoU >= 0.95 and
//!   bounding boxes within 2 px ([`MIN_SOFT_IOU`], [`MAX_BBOX_DIFF`]);
//! - `--gate-perf`: the median render time stays under 5 ms;
//! - `--out`: `<id>.ppm` (over white, `# ref X Y`) and, with a
//!   reference, `<id>.diff.ppm` of the worst cases;
//! - `--dump`: prints every picture's instruction list;
//! - `--repeat N`: renders every picture N times and times the fastest
//!   (steadier timings, and something for a profiler to sample).
//!
//! Pictures that stroke (`S`, `s`, `B`, `b`) are also counted apart, so
//! that stroke geometry and the rest of the imaging model show separately.
//!
//! Example: `tikz --corpus tex-ref/tikz --tree tex-ref/tikz/run/tree
//! --px-per-pt 4 --reference /tmp/ref --gate-raster` -> scores, exit 0.

#[allow(dead_code)]
#[path = "../render/compare.rs"]
mod compare;

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use texmath::pgf::{self, Op};
use texmath::{Engine, MemFiles, Mode, Snapshot, TIKZ_PREAMBLE, build_format};
use texpaint::{FontStore, PictureImage, render_picture};

/// Largest image a picture may take, in pixels (16 Mpx).
const MAX_PIXELS: usize = 1 << 24;

/// Gate: smallest coverage-weighted IoU per picture (see the e2e script
/// for what keeps it below 1: anti-aliasing of strokes, shading
/// smoothness, CoreGraphics' glyph ink).
const MIN_SOFT_IOU: f64 = 0.95;

/// Gate: largest ink bounding box edge difference per picture, px.
const MAX_BBOX_DIFF: i64 = 2;

/// Mask threshold (darkness `255 - min(R, G, B)`, the mask IoU is
/// reported only): between the darkness of xcolor's common tints
/// (`red!35` 89, `red!40` 102), so that a flat tint does not sit on the
/// threshold and flip whole areas by a rounding step (`red!50` is 127.5).
const MASK_AT: u8 = 96;

/// Bounding box threshold: low enough that TikZ's thin help lines
/// (0.2pt gray, darkness about 100 at 4 px/pt) count fully, between the
/// tints `!10` (25.5) and `!15` (38).
const BOX_AT: u8 = 32;

/// Gate: median render time per picture.
const MAX_P50: Duration = Duration::from_millis(5);

/// One corpus picture.
struct Sample {
    /// Id, e.g. `tikz-001`.
    id: String,
    /// Category, e.g. `path/line`.
    category: String,
    /// TeX source.
    tex: String,
}

/// One scored picture.
struct Scored {
    /// Sample id.
    id: String,
    /// Category.
    category: String,
    /// Whether its instructions stroke.
    strokes: bool,
    /// The comparison.
    score: compare::Score,
}

/// The samples of `corpus.jsonl`. Example: 241 lines -> 241 samples.
fn read_corpus(dir: &Path) -> Vec<Sample> {
    let text = std::fs::read_to_string(dir.join("corpus.jsonl")).expect("corpus.jsonl");
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).expect("corpus line");
            let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
            Sample {
                id: s("id"),
                category: s("category"),
                tex: s("tex"),
            }
        })
        .collect()
}

/// The tree's files as TeX opens them (top level and `TeXfonts/`).
/// Example: `tree/tikz.sty` -> key `tikz.sty`.
fn load_tree(tree: &Path) -> MemFiles {
    let mut files = MemFiles::new();
    let mut add = |dir: &Path, prefix: &str| {
        for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
            let p = e.expect("dir entry").path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            let skip = [".log", ".fot", ".aux", ".dvi", ".fmt"]
                .iter()
                .any(|x| name.ends_with(x));
            if p.is_file() && !skip {
                files.insert(
                    format!("{prefix}{name}"),
                    Arc::from(std::fs::read(&p).expect("read")),
                );
            }
        }
    };
    add(tree, "");
    add(&tree.join("TeXfonts"), "TeXfonts/");
    files
}

/// Whether instructions stroke anywhere (containers and pattern cells
/// included). Example: `[Picture { ops: [Stroke] }]` -> `true`.
fn strokes(ops: &[Op]) -> bool {
    ops.iter().any(|op| match op {
        Op::Stroke | Op::CloseStroke | Op::FillStroke(_) | Op::CloseFillStroke(_) => true,
        Op::Picture { ops, .. }
        | Op::TextBox { ops, .. }
        | Op::SoftMask { ops, .. }
        | Op::Group { ops, .. } => strokes(ops),
        Op::FillColorN {
            pattern: Some(p), ..
        }
        | Op::StrokeColorN {
            pattern: Some(p), ..
        } => strokes(&p.ops),
        _ => false,
    })
}

/// A picture composited over white (`compare`'s image format).
/// Example: an opaque red pixel -> `[255, 0, 0]`.
fn over_white(p: &PictureImage) -> compare::Image {
    let rgb = p
        .rgba
        .chunks_exact(4)
        .flat_map(|c| {
            let k = 255 - c[3];
            [c[0] + k, c[1] + k, c[2] + k]
        })
        .collect();
    compare::Image {
        width: p.width as usize,
        height: p.height as usize,
        rx: p.origin.0 as i64,
        ry: p.origin.1 as i64,
        rgb,
    }
}

/// Percentile of sorted values. Example: `pct(&v, 50)` -> median.
fn pct<T: Copy>(sorted: &[T], p: usize) -> T {
    sorted[(sorted.len() - 1) * p / 100]
}

/// Typesets, renders, scores; prints the summary.
/// Example: `tikz --corpus c --tree t` -> `rendered 241/241 …`.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let flag = |name: &str| args.iter().any(|a| a == name);
    let corpus = PathBuf::from(arg("--corpus").expect("--corpus DIR"));
    let tree = PathBuf::from(arg("--tree").expect("--tree DIR"));
    let px_per_pt: f64 = arg("--px-per-pt").map_or(4.0, |v| v.parse().expect("number"));
    let reference = arg("--reference").map(PathBuf::from);
    let out = arg("--out").map(PathBuf::from);
    let only: Vec<String> = arg("--only")
        .map(|s| s.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    let (gate_raster, gate_perf, dump) =
        (flag("--gate-raster"), flag("--gate-perf"), flag("--dump"));
    let repeat: usize = arg("--repeat").map_or(1, |v| v.parse().expect("number"));
    if let Some(o) = &out {
        std::fs::create_dir_all(o).expect("mkdir --out");
    }

    let mut samples = read_corpus(&corpus);
    if !only.is_empty() {
        samples.retain(|s| only.contains(&s.id));
    }
    let files = load_tree(&tree);
    let fmt = build_format(&files, "latex.ltx").unwrap_or_else(|e| {
        eprintln!("in-memory format: {e}");
        std::process::exit(2)
    });
    let snapshot = Arc::new(
        Snapshot::new(fmt, files, TIKZ_PREAMBLE).unwrap_or_else(|e| {
            eprintln!("snapshot: {e}");
            std::process::exit(2)
        }),
    );
    let mut engine = Engine::new(snapshot);
    let store = FontStore::new(|tfm| texbundle::pfb(tfm).map(Cow::Borrowed));
    let px_per_sp = px_per_pt / 65536.0;

    let mut bad: Vec<String> = Vec::new();
    let mut times = Vec::new();
    let mut slow: Vec<(Duration, String)> = Vec::new();
    let mut scores: Vec<Scored> = Vec::new();
    let mut kept: Vec<(String, compare::Image)> = Vec::new();
    let (mut rendered, mut missing, mut no_reference, mut pixels) = (0, 0, 0, 0u64);
    let mut unsupported: Vec<String> = Vec::new();
    for s in &samples {
        engine.begin_document();
        let b = match engine.typeset(&s.tex, Mode::Text) {
            Ok(b) => b,
            Err(e) => {
                bad.push(format!("  {}: typeset: {e:?}", s.id));
                continue;
            }
        };
        let ops = pgf::parse(&b.draw_list(), &b.specials);
        if dump {
            println!("== {} [{}]\n{ops:#?}", s.id, s.category);
        }
        // Fonts are parsed on first use: time the second render.
        let _ = render_picture(&ops, &b.fonts, &store, px_per_sp, MAX_PIXELS);
        let mut best = Duration::MAX;
        let mut result = None;
        for _ in 0..repeat.max(1) {
            let t = Instant::now();
            let r = render_picture(&ops, &b.fonts, &store, px_per_sp, MAX_PIXELS);
            best = best.min(t.elapsed());
            result = Some(r);
        }
        let p = match result.expect("rendered once") {
            Ok(p) => p,
            Err(e) => {
                bad.push(format!("  {}: {e}", s.id));
                continue;
            }
        };
        times.push(best);
        slow.push((best, format!("{} ({}×{} px)", s.id, p.width, p.height)));
        rendered += 1;
        pixels += p.width as u64 * p.height as u64;
        missing += p.missing_glyphs;
        if p.missing_glyphs > 0 {
            bad.push(format!("  {}: {} glyphs missing", s.id, p.missing_glyphs));
        }
        for u in &p.unsupported {
            unsupported.push(format!("  {}: {u}", s.id));
        }
        let img = over_white(&p);
        if let Some(o) = &out
            && img.width > 0
        {
            compare::write_ppm(&o.join(format!("{}.ppm", s.id)), &img);
        }
        if let Some(dir) = &reference {
            match compare::read_reference(&dir.join(format!("{}.ppm", s.id))) {
                Some(r) => {
                    scores.push(Scored {
                        id: s.id.clone(),
                        category: s.category.clone(),
                        strokes: strokes(&ops),
                        score: compare::score(&img, &r, MASK_AT, BOX_AT),
                    });
                    kept.push((s.id.clone(), img));
                }
                None => no_reference += 1,
            }
        }
    }
    times.sort();
    println!(
        "rendered {rendered}/{} pictures at {px_per_pt} px/pt, missing glyphs {missing}",
        samples.len()
    );
    if !times.is_empty() {
        let us = |d: Duration| d.as_secs_f64() * 1e6;
        println!(
            "render: p50 {:.0} µs, p90 {:.0} µs, max {:.0} µs, avg {} px/picture",
            us(pct(&times, 50)),
            us(pct(&times, 90)),
            us(pct(&times, 100)),
            pixels / times.len() as u64
        );
        slow.sort_by_key(|s| std::cmp::Reverse(s.0));
        let names: Vec<String> = slow
            .iter()
            .take(3)
            .map(|(d, n)| format!("{n} {:.0} µs", us(*d)))
            .collect();
        println!("slowest: {}", names.join(", "));
        if gate_perf && pct(&times, 50) > MAX_P50 {
            bad.push(format!("  render p50 {:?} > {MAX_P50:?}", pct(&times, 50)));
        }
    }
    println!("unsupported: {}", unsupported.len());
    for u in &unsupported {
        println!("{u}");
    }
    if reference.is_some() {
        report(&mut scores, no_reference, gate_raster, &mut bad);
        if let (Some(o), Some(dir)) = (&out, &reference) {
            for s in scores.iter().take(15) {
                let r = compare::read_reference(&dir.join(format!("{}.ppm", s.id))).unwrap();
                let ours = &kept.iter().find(|(id, _)| *id == s.id).unwrap().1;
                compare::write_diff(&o.join(format!("{}.diff.ppm", s.id)), ours, &r);
            }
        }
    }
    if !bad.is_empty() {
        println!("problems ({}):\n{}", bad.len(), bad.join("\n"));
        std::process::exit(1);
    }
}

/// Prints the score distribution and the worst cases (sorting `scores`
/// worst first), stroking pictures apart; with `gate`, pictures missing
/// a threshold go to `bad`.
/// Example: 241 scores -> `soft IoU >= 0.95: 241/241 …`.
fn report(scores: &mut [Scored], no_reference: usize, gate: bool, bad: &mut Vec<String>) {
    scores.sort_by(|a, b| a.score.soft_iou.total_cmp(&b.score.soft_iou));
    let ok = |s: &Scored| s.score.soft_iou >= MIN_SOFT_IOU && s.score.bbox_diff <= MAX_BBOX_DIFF;
    let n = scores.len();
    let line = |name: &str, v: Vec<&Scored>| {
        let m = v.len();
        let pass = v.iter().filter(|s| ok(s)).count();
        let soft = v
            .iter()
            .filter(|s| s.score.soft_iou >= MIN_SOFT_IOU)
            .count();
        let bbox = v
            .iter()
            .filter(|s| s.score.bbox_diff <= MAX_BBOX_DIFF)
            .count();
        println!(
            "{name}: pass {pass}/{m} (soft IoU >= {MIN_SOFT_IOU}: {soft}, bbox within {MAX_BBOX_DIFF} px: {bbox})"
        );
    };
    println!("compared {n} (no reference: {no_reference})");
    line("all", scores.iter().collect());
    line(
        "without strokes",
        scores.iter().filter(|s| !s.strokes).collect(),
    );
    line(
        "with strokes",
        scores.iter().filter(|s| s.strokes).collect(),
    );
    if n > 0 {
        let mut soft: Vec<f64> = scores.iter().map(|s| s.score.soft_iou).collect();
        soft.sort_by(f64::total_cmp);
        let mut iou: Vec<f64> = scores.iter().map(|s| s.score.iou).collect();
        iou.sort_by(f64::total_cmp);
        println!(
            "soft IoU: min {:.4}, p10 {:.4}, p25 {:.4}, p50 {:.4}, p90 {:.4}; mask IoU p50 {:.4}",
            soft[0],
            pct(&soft, 10),
            pct(&soft, 25),
            pct(&soft, 50),
            pct(&soft, 90),
            pct(&iou, 50)
        );
        let buckets = [0.0, 0.8, 0.9, 0.95, 0.97, 0.98, 0.99, 1.01];
        let hist: Vec<String> = buckets
            .windows(2)
            .map(|w| {
                let c = soft.iter().filter(|&&v| v >= w[0] && v < w[1]).count();
                format!("[{:.2},{:.2}): {c}", w[0], w[1].min(1.0))
            })
            .collect();
        println!("soft IoU histogram: {}", hist.join(", "));
    }
    println!("worst cases:");
    for s in scores.iter().take(15) {
        let c = &s.score;
        println!(
            "  {} [{}]{}: soft IoU {:.4}, mask IoU {:.4}, bbox diff {} px, mean diff {:.4}",
            s.id,
            s.category,
            if s.strokes { " (strokes)" } else { "" },
            c.soft_iou,
            c.iou,
            c.bbox_diff,
            c.mean_diff
        );
    }
    let mut by_box: Vec<&Scored> = scores.iter().collect();
    by_box.sort_by_key(|s| std::cmp::Reverse(s.score.bbox_diff));
    for s in by_box.iter().take(5).filter(|s| s.score.bbox_diff > 0) {
        println!(
            "  bbox: {}: {} px (soft IoU {:.4})",
            s.id, s.score.bbox_diff, s.score.soft_iou
        );
    }
    if gate {
        for s in scores.iter().filter(|s| !ok(s)) {
            bad.push(format!(
                "  {}{}: soft IoU {:.4}, bbox diff {} px",
                s.id,
                if s.strokes { " (strokes)" } else { "" },
                s.score.soft_iou,
                s.score.bbox_diff
            ));
        }
    }
}
