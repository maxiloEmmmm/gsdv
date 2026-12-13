//! Renders formulas through texmath and texpaint into PGM images.
//!
//! Usage: `render --tree DIR [--corpus DIR] [--out DIR] [--px-per-pt F] [FORMULA ...]`
//! - `--tree`: the LaTeX tree of `rtex_latex_format.sh` (its files and
//!   `TeXfonts/*.tfm`); the format is built from it in memory;
//! - `--corpus`: typeset every sample of `corpus.jsonl` (in its placement);
//!   otherwise the formulas given as arguments (inline);
//! - `--out`: write `<id>.pgm` per rendered formula (black ink on white);
//! - `--px-per-pt`: pixels per TeX point (default 2.8).
//!
//! Glyphs are drawn as their TFM boxes ([`texpaint::BoxGlyphs`]) until
//! real outlines are wired in. Prints counts and render times; exits
//! with 1 when a typeset formula loses a glyph or has no ink.
//!
//! Example: `render --tree latex-run/tree --corpus tex-ref/corpus --out /tmp/pgm`
//! -> `rendered 818/818 …, render p50 …`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use texmath::{DEFAULT_PREAMBLE, Engine, MemFiles, Mode, Snapshot, build_format};
use texpaint::{BoxGlyphs, Coverage, render};

/// Largest image a formula may take, in pixels (16 Mpx).
const MAX_PIXELS: usize = 1 << 24;

/// One formula to render.
struct Sample {
    /// Name of its image, e.g. `llm-0001`.
    id: String,
    /// LaTeX source.
    tex: String,
    /// Inline or display placement.
    mode: Mode,
}

/// The tree's files as TeX opens them: top-level files (minus run
/// artifacts and the format) and `TeXfonts/*.tfm`.
/// Example: `tree/amsmath.sty` -> key `amsmath.sty`.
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
                    Arc::from(std::fs::read(&p).unwrap()),
                );
            }
        }
    };
    add(tree, "");
    add(&tree.join("TeXfonts"), "TeXfonts/");
    files
}

/// The samples of `corpus.jsonl`. Example: a line with `"wrap": "inline"` -> `Mode::Inline`.
fn read_corpus(dir: &Path) -> Vec<Sample> {
    let text = std::fs::read_to_string(dir.join("corpus.jsonl")).expect("corpus.jsonl");
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).expect("corpus line");
            let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
            Sample {
                id: s("id"),
                tex: s("tex"),
                mode: if s("wrap") == "inline" {
                    Mode::Inline
                } else {
                    Mode::Display
                },
            }
        })
        .collect()
}

/// Writes a binary PGM with ink black on white.
/// Example: alpha `[0, 255]`, 2×1 -> `P5 2 1 255` + `[255, 0]`.
fn write_pgm(path: &Path, c: &Coverage) {
    let mut data = format!("P5\n{} {}\n255\n", c.width, c.height).into_bytes();
    data.extend(c.alpha.iter().map(|a| 255 - a));
    std::fs::write(path, data).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

/// Percentile of sorted durations in µs. Example: `pct(&v, 50)` -> median.
fn pct(sorted: &[Duration], p: usize) -> f64 {
    let i = ((sorted.len() - 1) * p / 100).min(sorted.len() - 1);
    sorted[i].as_secs_f64() * 1e6
}

/// Typesets and renders every sample; prints the summary.
/// Example: `render --tree T x^2` -> `rendered 1/1 …`.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut tree = None;
    let mut corpus = None;
    let mut out: Option<PathBuf> = None;
    let mut px_per_pt = 2.8f64;
    let mut formulas = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--tree" => tree = it.next().map(PathBuf::from),
            "--corpus" => corpus = it.next().map(PathBuf::from),
            "--out" => out = it.next().map(PathBuf::from),
            "--px-per-pt" => px_per_pt = it.next().and_then(|v| v.parse().ok()).expect("number"),
            _ => formulas.push(a),
        }
    }
    let tree = tree.expect("--tree DIR");
    let samples: Vec<Sample> = match &corpus {
        Some(dir) => read_corpus(dir),
        None => formulas
            .into_iter()
            .enumerate()
            .map(|(i, tex)| Sample {
                id: format!("formula-{i}"),
                tex,
                mode: Mode::Inline,
            })
            .collect(),
    };
    if let Some(o) = &out {
        std::fs::create_dir_all(o).expect("mkdir --out");
    }

    let files = load_tree(&tree);
    let fmt = build_format(&files, "latex.ltx").unwrap_or_else(|e| {
        eprintln!("format: {e}");
        std::process::exit(2)
    });
    let snapshot = Arc::new(
        Snapshot::new(fmt, files, DEFAULT_PREAMBLE).unwrap_or_else(|e| {
            eprintln!("snapshot: {e}");
            std::process::exit(2)
        }),
    );
    let mut engine = Engine::new(snapshot);

    let px_per_sp = px_per_pt / 65536.0;
    let (mut typeset, mut rendered, mut empty, mut missing) = (0, 0, 0, 0);
    let mut bad: Vec<String> = Vec::new();
    let mut times = Vec::new();
    let mut pixels = 0u64;
    for s in &samples {
        let Ok(b) = engine.typeset(&s.tex, s.mode) else {
            continue;
        };
        typeset += 1;
        let draw = b.draw_list();
        let glyphs = BoxGlyphs::from_math_box(&b);
        let t = Instant::now();
        let c = match render(&draw, &b.fonts, &glyphs, px_per_sp, MAX_PIXELS) {
            Ok(c) => c,
            Err(e) => {
                bad.push(format!("  {}: {e}", s.id));
                continue;
            }
        };
        times.push(t.elapsed());
        rendered += 1;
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
    }
    times.sort();
    println!(
        "typeset {typeset}/{} samples, rendered {rendered}, empty {empty}, missing glyphs {missing}",
        samples.len()
    );
    if !times.is_empty() {
        println!(
            "render at {px_per_pt} px/pt: p50 {:.1} µs, p90 {:.1} µs, max {:.1} µs, avg {} px/formula",
            pct(&times, 50),
            pct(&times, 90),
            pct(&times, 100),
            pixels / times.len() as u64
        );
    }
    if !bad.is_empty() {
        println!("problems:\n{}", bad.join("\n"));
        std::process::exit(1);
    }
}
