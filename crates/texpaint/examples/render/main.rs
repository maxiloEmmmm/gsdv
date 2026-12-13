//! Renders formulas through texmath and texpaint into PGM images, and
//! optionally scores them against reference rasters.
//!
//! Usage: `render [--corpus DIR] [--box-glyphs] [--out DIR] [--reference DIR]
//! [--px-per-pt F] [--gate-raster] [--gate-perf] [FORMULA ...]`
//!
//! Everything TeX needs comes from texbundle: the snapshot
//! (`texbundle::snapshot`, format built in memory) and the Type 1 fonts
//! (`texbundle::pfb` behind a `FontStore`).
//! - `--corpus`: typeset the corpus's normal samples (`llm`, `paper`) in
//!   their placement; otherwise the formulas given as arguments (inline);
//! - `--box-glyphs`: draw glyphs as their TFM boxes (`BoxGlyphs`) instead
//!   of their outlines;
//! - `--out`: write `<id>.pgm` per formula (black ink on white) and, with
//!   `--reference`, `<id>.diff.ppm` for the worst cases;
//! - `--reference`: `<id>.pgm` reference rasters (`texpaint_reference.py`)
//!   at the same `--px-per-pt`, scored by ink IoU (coverage-weighted, and
//!   of the 50% masks) and ink bounding boxes;
//! - `--gate-raster`: every scored formula (but the colour category, see
//!   [`UNGATED_CATEGORIES`]) must reach a coverage-weighted IoU >= 0.97
//!   and ink boxes within 1 px (see [`MIN_SOFT_IOU`]);
//! - `--gate-perf`: the median render time must stay under 0.3 ms;
//! - `--px-per-pt`: pixels per TeX point (default 2.8).
//!
//! Prints counts, render times and, with a reference, the scores and the
//! worst cases. Exits with 1 when a formula loses a glyph, has no ink, or
//! misses a requested gate.
//!
//! Example: `render --corpus tex-ref/corpus --px-per-pt 8 --reference /tmp/ref`
//! -> `soft IoU >= 0.97: 660/660 …`.

mod compare;

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use texmath::{Engine, Mode};
use texpaint::{BoxGlyphs, Coverage, FontStore, GlyphSource, render};

/// Largest image a formula may take, in pixels (16 Mpx).
const MAX_PIXELS: usize = 1 << 24;

/// Gate: smallest coverage-weighted ink IoU (`Σ min / Σ max`) per formula.
/// The IoU of 50% masks is reported but not gated: a stroke edge or a
/// straight edge sitting near half a pixel flips whole rows of the mask
/// for differences far below a pixel (the reference against itself moved
/// by 0.05 px: mask IoU 0.74 on `\begin{Vmatrix} x \end{Vmatrix}` at
/// 2.8 px/pt), so at any resolution a few formulas whose glyphs agree to
/// 0.01pt land just under 0.97.
const MIN_SOFT_IOU: f64 = 0.97;

/// Reported threshold for the IoU of 50% masks.
const MASK_IOU: f64 = 0.97;

/// Gate: largest ink bounding box edge difference per formula, px.
const MAX_BBOX_DIFF: i64 = 1;

/// Ink mask threshold: a pixel at least half covered.
const MASK_AT: u8 = 128;

/// Bounding box threshold, the same as the mask: faint antialiasing
/// fringes are where two exact renderers may differ by rounding.
const BOX_AT: u8 = 128;

/// Gate: median render time per formula.
const MAX_P50: Duration = Duration::from_micros(300);

/// Corpus categories scored but not gated: texmath's draw list has no
/// colour (`\color`, `\colorbox` specials are dropped) and texpaint draws
/// one-colour coverage, while the reference's ink depends on the colour
/// (gray ink is half ink, a white `\fcolorbox` background none).
const UNGATED_CATEGORIES: &[&str] = &["llm/color"];

/// One formula to render.
struct Sample {
    /// Name of its image, e.g. `llm-0001`.
    id: String,
    /// Corpus category, e.g. `llm/frac` (empty for arguments).
    category: String,
    /// LaTeX source.
    tex: String,
    /// Inline or display placement.
    mode: Mode,
}

/// The normal samples of `corpus.jsonl`.
/// Example: a line with `"wrap": "inline"` -> `Mode::Inline`.
fn read_corpus(dir: &Path) -> Vec<Sample> {
    let text = std::fs::read_to_string(dir.join("corpus.jsonl")).expect("corpus.jsonl");
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).expect("corpus line");
            let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
            let style = s("source_style");
            (style == "llm" || style == "paper").then(|| Sample {
                id: s("id"),
                category: s("category"),
                tex: s("tex"),
                mode: if s("wrap") == "inline" {
                    Mode::Inline
                } else {
                    Mode::Display
                },
            })
        })
        .collect()
}

/// Writes a binary PGM with ink black on white and the reference point
/// in a `# origin X Y` comment.
/// Example: alpha `[0, 255]`, 2×1 -> `P5 # origin 0 1 2 1 255` + `[255, 0]`.
fn write_pgm(path: &Path, c: &Coverage) {
    let mut data = format!(
        "P5\n# origin {} {}\n{} {}\n255\n",
        c.origin.0, c.origin.1, c.width, c.height
    )
    .into_bytes();
    data.extend(c.alpha.iter().map(|a| 255 - a));
    std::fs::write(path, data).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

/// Percentile of sorted durations in µs. Example: `pct(&v, 50)` -> median.
fn pct(sorted: &[Duration], p: usize) -> f64 {
    sorted[(sorted.len() - 1) * p / 100].as_secs_f64() * 1e6
}

/// Typesets, renders, scores; prints the summary.
/// Example: `render x^2` -> `typeset 1/1 …`.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut corpus = None;
    let mut box_glyphs = false;
    let mut out: Option<PathBuf> = None;
    let mut reference: Option<PathBuf> = None;
    let mut px_per_pt = 2.8f64;
    let (mut gate_raster, mut gate_perf) = (false, false);
    let mut formulas = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--corpus" => corpus = it.next().map(PathBuf::from),
            "--out" => out = it.next().map(PathBuf::from),
            "--reference" => reference = it.next().map(PathBuf::from),
            "--box-glyphs" => box_glyphs = true,
            "--px-per-pt" => px_per_pt = it.next().and_then(|v| v.parse().ok()).expect("number"),
            "--gate-raster" => gate_raster = true,
            "--gate-perf" => gate_perf = true,
            _ => formulas.push(a),
        }
    }
    let samples: Vec<Sample> = match &corpus {
        Some(dir) => read_corpus(dir),
        None => formulas
            .into_iter()
            .enumerate()
            .map(|(i, tex)| Sample {
                id: format!("formula-{i}"),
                category: String::new(),
                tex,
                mode: Mode::Inline,
            })
            .collect(),
    };
    if let Some(o) = &out {
        std::fs::create_dir_all(o).expect("mkdir --out");
    }
    let store = (!box_glyphs).then(|| FontStore::new(|tfm| texbundle::pfb(tfm).map(Cow::Borrowed)));
    let snapshot = Arc::new(texbundle::snapshot().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2)
    }));
    let mut engine = Engine::new(snapshot);

    let px_per_sp = px_per_pt / 65536.0;
    let (mut typeset, mut empty, mut missing) = (0, 0, 0);
    let mut bad: Vec<String> = Vec::new();
    let mut times = Vec::new();
    let mut pixels = 0u64;
    let mut scores: Vec<Scored> = Vec::new();
    let mut kept: HashMap<String, Coverage> = HashMap::new();
    let mut no_reference = 0;
    for s in &samples {
        // Each reference sample is a document of its own (equation
        // numbers start at 1).
        engine.begin_document();
        let b = match engine.typeset(&s.tex, s.mode) {
            Ok(b) => b,
            Err(e) => {
                bad.push(format!("  {}: typeset: {e}", s.id));
                continue;
            }
        };
        typeset += 1;
        let draw = b.draw_list();
        let boxes;
        let glyphs: &dyn GlyphSource = match &store {
            Some(st) => st,
            None => {
                boxes = BoxGlyphs::from_math_box(&b);
                &boxes
            }
        };
        // Fonts are parsed on first use: the first render of a formula
        // that brings a new font is not representative; time the second.
        let _ = render(&draw, &b.fonts, glyphs, px_per_sp, MAX_PIXELS);
        let t = Instant::now();
        let c = match render(&draw, &b.fonts, glyphs, px_per_sp, MAX_PIXELS) {
            Ok(c) => c,
            Err(e) => {
                bad.push(format!("  {}: {e}", s.id));
                continue;
            }
        };
        times.push(t.elapsed());
        pixels += c.width as u64 * c.height as u64;
        missing += c.missing_glyphs;
        if c.missing_glyphs > 0 {
            bad.push(format!("  {}: {} glyphs missing", s.id, c.missing_glyphs));
        }
        if c.alpha.iter().all(|&a| a == 0) {
            empty += 1;
            if !draw.is_empty() {
                bad.push(format!("  {}: no ink from {} items", s.id, draw.len()));
            }
        }
        if let Some(o) = &out
            && c.width > 0
        {
            write_pgm(&o.join(format!("{}.pgm", s.id)), &c);
        }
        if let Some(dir) = &reference {
            match compare::read_reference(&dir.join(format!("{}.pgm", s.id))) {
                Some(r) => {
                    scores.push(Scored {
                        id: s.id.clone(),
                        gated: !UNGATED_CATEGORIES.contains(&s.category.as_str()),
                        score: compare::score(&c, &r, MASK_AT, BOX_AT),
                    });
                    kept.insert(s.id.clone(), c);
                }
                None => no_reference += 1,
            }
        }
    }
    times.sort();
    println!(
        "typeset {typeset}/{} samples, empty {empty}, missing glyphs {missing}, glyphs from {}",
        samples.len(),
        if store.is_some() {
            "Type 1 fonts"
        } else {
            "TFM boxes"
        }
    );
    if !times.is_empty() {
        let p50 = times[(times.len() - 1) / 2];
        println!(
            "render at {px_per_pt} px/pt: p50 {:.1} µs, p90 {:.1} µs, max {:.1} µs, avg {} px/formula",
            pct(&times, 50),
            pct(&times, 90),
            pct(&times, 100),
            pixels / times.len() as u64
        );
        if gate_perf && p50 > MAX_P50 {
            bad.push(format!("  render p50 {p50:?} > {MAX_P50:?}"));
        }
    }
    if reference.is_some() {
        report_scores(&mut scores, no_reference, gate_raster, &mut bad);
        if let (Some(o), Some(dir)) = (&out, &reference) {
            for Scored { id, .. } in scores.iter().take(10) {
                let r = compare::read_reference(&dir.join(format!("{id}.pgm"))).unwrap();
                compare::write_diff(&o.join(format!("{id}.diff.ppm")), &kept[id], &r);
            }
        }
    }
    if !bad.is_empty() {
        println!("problems ({}):\n{}", bad.len(), bad.join("\n"));
        std::process::exit(1);
    }
}

/// One formula's score against its reference.
struct Scored {
    /// Sample id.
    id: String,
    /// Whether the raster gate applies (not an [`UNGATED_CATEGORIES`] sample).
    gated: bool,
    /// The comparison.
    score: compare::Score,
}

/// Prints the score summary and the worst cases (sorting `scores` worst
/// first); with `gate`, gated formulas missing a threshold go to `bad`.
/// Example: 669 scores -> `gated 660: soft IoU >= 0.97: 660/660, …`.
fn report_scores(scores: &mut [Scored], no_reference: usize, gate: bool, bad: &mut Vec<String>) {
    scores.sort_by(|a, b| a.score.soft_iou.total_cmp(&b.score.soft_iou));
    let gated: Vec<&Scored> = scores.iter().filter(|s| s.gated).collect();
    let n = gated.len();
    let soft_ok = gated
        .iter()
        .filter(|s| s.score.soft_iou >= MIN_SOFT_IOU)
        .count();
    let iou_ok = gated.iter().filter(|s| s.score.iou >= MASK_IOU).count();
    let box_ok = gated
        .iter()
        .filter(|s| s.score.bbox_diff <= MAX_BBOX_DIFF)
        .count();
    let pick = |f: fn(&compare::Score) -> f64| {
        let mut v: Vec<f64> = gated.iter().map(|s| f(&s.score)).collect();
        v.sort_by(f64::total_cmp);
        v
    };
    let ious = pick(|s| s.iou);
    let softs = pick(|s| s.soft_iou);
    let mean_diff = gated.iter().map(|s| s.score.mean_diff).sum::<f64>() / n.max(1) as f64;
    println!(
        "compared {} (no reference: {no_reference}); gated {n}: soft IoU >= {MIN_SOFT_IOU}: {soft_ok}/{n}, bbox within {MAX_BBOX_DIFF} px: {box_ok}/{n} (mask IoU >= {MASK_IOU}: {iou_ok}/{n}, not gated)",
        scores.len()
    );
    if n > 0 {
        println!(
            "IoU min {:.4}, p10 {:.4}, p50 {:.4}; soft IoU min {:.4}, p10 {:.4}, p50 {:.4}; mean |ink difference| {:.4}",
            ious[0],
            ious[n / 10],
            ious[n / 2],
            softs[0],
            softs[n / 10],
            softs[n / 2],
            mean_diff
        );
    }
    println!("worst cases:");
    for s in gated.iter().take(10) {
        let c = &s.score;
        println!(
            "  {}: IoU {:.4}, soft IoU {:.4}, bbox diff {} px, mean diff {:.4}",
            s.id, c.iou, c.soft_iou, c.bbox_diff, c.mean_diff
        );
    }
    let mut by_box = gated.clone();
    by_box.sort_by_key(|s| std::cmp::Reverse(s.score.bbox_diff));
    for s in by_box.iter().take(5).filter(|s| s.score.bbox_diff > 0) {
        println!(
            "  bbox: {}: {} px (IoU {:.4})",
            s.id, s.score.bbox_diff, s.score.iou
        );
    }
    for s in scores.iter().filter(|s| !s.gated) {
        let c = &s.score;
        println!(
            "  not gated (colour): {}: IoU {:.4}, bbox diff {} px",
            s.id, c.iou, c.bbox_diff
        );
    }
    if gate {
        for s in &gated {
            if s.score.soft_iou < MIN_SOFT_IOU || s.score.bbox_diff > MAX_BBOX_DIFF {
                bad.push(format!(
                    "  {}: soft IoU {:.4}, mask IoU {:.4}, bbox diff {} px",
                    s.id, s.score.soft_iou, s.score.iou, s.score.bbox_diff
                ));
            }
        }
    }
}
