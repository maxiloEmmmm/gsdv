//! Finds which files of a LaTeX tree the bundle needs: greedy elimination.
//! A file can go when, without it, INITEX on `latex.ltx` dumps the same
//! format bytes, the snapshot with `DEFAULT_PREAMBLE` builds, and one
//! engine gives the same results (box trees and errors) on
//!
//! - every formula of the corpus (`corpus.jsonl`), and
//! - every font shape the tree declares (`\DeclareFontShape{E}{F}{S}{Sh}`
//!   in any file) at every LaTeX size from 5 pt to 24.88 pt, as
//!   `\text{\fontsize{s}{s}\usefont{E}{F}{S}{Sh}A}`; only probes that
//!   typeset with the full tree count (one whose font is missing anyway,
//!   e.g. T1 without EC fonts, tests nothing).
//!
//! Files are tried one by one in name order (sources, then
//! `TeXfonts/`), each against the set left so far, so the result works
//! as a whole. Used to choose `assets/tex/` when the LaTeX sources are
//! updated.
//!
//! `language.dat` is never a candidate: every set holds the head of the
//! tree's (TeX Live's) `language.dat` up to the english block, as
//! `rtex_latex_format.sh` and `populate.sh` cut it ([`language_head`]).
//! hyphen.cfg then loads hyphen.tex as `\language0` with
//! `\lefthyphenmin=2 \righthyphenmin=3`, as TeX Live's formats do;
//! without it they stay 0 and paragraphs (TikZ nodes with `text width`)
//! hyphenate differently from LaTeX.
//!
//! Usage: `prune --tree DIR --corpus DIR` (tree: LaTeX sources and
//! `TeXfonts/*.tfm`, as `~/.cache/gsdv-work/tex-ref/latex`) -> `keep KEY` /
//! `drop KEY` lines, then a summary.
//! Example: `cargo run --release -p texbundle --example prune -- --tree ~/.cache/gsdv-work/tex-ref/latex --corpus ~/.cache/gsdv-work/tex-ref/corpus`.

#[path = "../../texmath/examples/corpus/json.rs"]
#[allow(dead_code)] // the corpus example's reader; this tool needs only part of it
mod json;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use texmath::{DEFAULT_PREAMBLE, Engine, MathBox, MathError, MemFiles, Mode, Snapshot};

/// Files of the source tree that are never candidates: the tree's own
/// manifest, and TeX Live's full `language.dat` (its head is loaded
/// instead, see [`language_head`]).
const NOT_TEX: &[&str] = &["MANIFEST.tsv", "language.dat"];

/// The bundle's `language.dat`: never a candidate.
const LANGUAGE_DAT: &str = "language.dat";

/// TeX Live's `language.dat` up to and including the line `=american`
/// (the english block: `english hyphen.tex` and its synonyms), as
/// `sed -n '1,/^=american$/p'` in rtex_latex_format.sh cuts it.
/// Example: `"% c\nenglish hyphen.tex\n=american\ngerman x\n"` -> `"% c\nenglish hyphen.tex\n=american\n"`.
fn language_head(full: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in full.split_inclusive(|&b| b == b'\n') {
        out.extend_from_slice(line);
        if line.strip_suffix(b"\n").unwrap_or(line) == b"=american" {
            break;
        }
    }
    out
}

/// LaTeX's standard sizes (size10.clo and the `.fd` size ranges).
const SIZES: &[&str] = &[
    "5", "6", "7", "8", "9", "10", "10.95", "12", "14.4", "17.28", "20.74", "24.88",
];

/// One formula to typeset.
struct Probe {
    /// Source.
    tex: String,
    /// Placement.
    mode: Mode,
    /// Compared only when the full tree typesets it.
    only_if_ok: bool,
    /// Restore the snapshot first (`begin_document`): each font shape
    /// starts afresh, so the probes never fill rtex's font table (§11
    /// `font_max`).
    fresh: bool,
}

/// What one candidate tree gives.
struct Outcome {
    /// The dumped format.
    fmt: Arc<[u8]>,
    /// One result per probe, in order.
    results: Vec<Result<MathBox, MathError>>,
}

/// The tree's files keyed as TeX opens them.
/// Example: `tree/amsmath.sty` -> `amsmath.sty`; `tree/TeXfonts/cmr10.tfm` -> `TeXfonts/cmr10.tfm`.
fn load_tree(tree: &Path) -> MemFiles {
    let mut files = MemFiles::new();
    for (dir, prefix) in [
        (tree.to_path_buf(), ""),
        (tree.join("TeXfonts"), "TeXfonts/"),
    ] {
        for e in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
            let p = e.expect("dir entry").path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.is_file() && !NOT_TEX.contains(&name.as_str()) {
                files.insert(
                    format!("{prefix}{name}"),
                    Arc::from(std::fs::read(&p).expect("read")),
                );
            }
        }
    }
    let full = std::fs::read(tree.join(LANGUAGE_DAT)).expect("the tree's language.dat");
    files.insert(LANGUAGE_DAT.to_string(), Arc::from(language_head(&full)));
    files
}

/// Every `\DeclareFontShape{E}{F}{S}{Sh}` in the files, deduplicated.
/// Example: `ot1cmr.fd` -> `("OT1","cmr","m","n")`, `("OT1","cmr","bx","it")`, ….
fn font_shapes(files: &MemFiles) -> BTreeSet<[String; 4]> {
    const KEY: &[u8] = b"\\DeclareFontShape{";
    let mut shapes = BTreeSet::new();
    for data in files.values() {
        let mut i = 0;
        while let Some(at) = data[i..].windows(KEY.len()).position(|w| w == KEY) {
            i += at + KEY.len() - 1;
            // four brace groups without nesting; anything else is a macro's body
            let mut args: Vec<String> = Vec::new();
            let mut j = i;
            while args.len() < 4 && data.get(j) == Some(&b'{') {
                let Some(end) = data[j..].iter().position(|&b| b == b'}') else {
                    break;
                };
                let arg = &data[j + 1..j + end];
                if arg.iter().any(|b| !b.is_ascii_alphanumeric()) {
                    break;
                }
                args.push(String::from_utf8_lossy(arg).into_owned());
                j += end + 1;
            }
            if let Ok(a) = <[String; 4]>::try_from(args) {
                shapes.insert(a);
            }
        }
    }
    shapes
}

/// The corpus formulas and the font probes.
/// Example: 818 corpus samples + 30 shapes × 12 sizes -> 1178 probes.
fn probes(corpus: &Path, files: &MemFiles) -> Vec<Probe> {
    let text = std::fs::read_to_string(corpus.join("corpus.jsonl")).expect("corpus.jsonl");
    let mut out: Vec<Probe> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let v = json::parse(l).expect("corpus line");
            let wrap = v.get("wrap").and_then(|x| x.as_str()).unwrap();
            Probe {
                tex: v.get("tex").and_then(|x| x.as_str()).unwrap().to_string(),
                mode: if wrap == "inline" {
                    Mode::Inline
                } else {
                    Mode::Display
                },
                only_if_ok: false,
                fresh: false,
            }
        })
        .collect();
    for [e, f, s, sh] in font_shapes(files) {
        for (i, size) in SIZES.iter().enumerate() {
            out.push(Probe {
                tex: format!("\\text{{\\fontsize{{{size}}}{{{size}}}\\usefont{{{e}}}{{{f}}}{{{s}}}{{{sh}}}A}}"),
                mode: Mode::Inline,
                only_if_ok: true,
                fresh: i == 0,
            });
        }
    }
    out
}

/// Format, snapshot and every probe with `files`; `None` when the format
/// or the snapshot fails (or rtex panics).
/// Example: the full tree -> `Some(Outcome { fmt, results })`.
fn evaluate(files: &MemFiles, probes: &[Probe]) -> Option<Outcome> {
    std::panic::catch_unwind(|| {
        let fmt = texmath::build_format(files, "latex.ltx").ok()?;
        let snap = Snapshot::new(fmt.clone(), files.clone(), DEFAULT_PREAMBLE).ok()?;
        let mut engine = Engine::new(Arc::new(snap));
        let results = probes
            .iter()
            .map(|p| {
                if p.fresh {
                    engine.begin_document();
                }
                engine.typeset(&p.tex, p.mode)
            })
            .collect();
        Some(Outcome { fmt, results })
    })
    .ok()
    .flatten()
}

/// `true` when `got` gives `want`'s results on every compared probe.
/// Example: identical runs -> `true`.
fn same_results(want: &Outcome, got: &Outcome, probes: &[Probe]) -> bool {
    probes
        .iter()
        .zip(want.results.iter().zip(&got.results))
        .all(|(p, (w, g))| (p.only_if_ok && w.is_err()) || w == g)
}

/// Runs the elimination and prints the verdicts.
/// Example: see the module documentation.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
            .unwrap_or_else(|| panic!("{name} DIR"))
    };
    let (tree, corpus) = (arg("--tree"), arg("--corpus"));
    let mut files = load_tree(&tree);
    let probes = probes(&corpus, &files);
    let baseline = evaluate(&files, &probes).expect("the full tree must work");
    let compared = probes
        .iter()
        .zip(&baseline.results)
        .filter(|(p, r)| !p.only_if_ok || r.is_ok())
        .count();
    eprintln!(
        "{} files, {} probes ({compared} compared)",
        files.len(),
        probes.len()
    );
    // Font probes the full tree cannot typeset (not compared).
    for (p, r) in probes.iter().zip(&baseline.results) {
        if let (true, Err(e)) = (p.only_if_ok, r) {
            eprintln!("not compared: {} -> {e}", p.tex);
        }
    }

    // Sources first, then fonts: a font is needed only through a source.
    let mut keys: Vec<String> = files
        .keys()
        .filter(|k| *k != LANGUAGE_DAT)
        .cloned()
        .collect();
    keys.sort_by_key(|k| (k.starts_with("TeXfonts/"), k.clone()));
    // The format of the current set; refreshed when only its time words
    // (§241, the minute of the run) may have moved.
    let mut current_fmt = baseline.fmt.clone();
    let (mut kept, mut dropped) = (Vec::new(), Vec::new());
    for key in keys {
        let data = files.remove(&key).unwrap();
        let ok = evaluate(&files, &probes).is_some_and(|got| {
            if got.fmt != current_fmt {
                current_fmt = files_fmt_with(&files, &key, &data);
            }
            got.fmt == current_fmt && same_results(&baseline, &got, &probes)
        });
        if ok {
            println!("drop {key}");
            dropped.push(key);
        } else {
            println!("keep {key}");
            files.insert(key.clone(), data);
            kept.push(key);
        }
    }
    let last = evaluate(&files, &probes).expect("the kept set must work");
    assert!(same_results(&baseline, &last, &probes), "kept set differs");
    eprintln!("kept {}, dropped {}", kept.len(), dropped.len());
}

/// The format of `files` plus `key` (the set before removing it), built
/// now, so that its time words are this minute's.
/// Example: `files_fmt_with(&files, "x.sty", data)` -> fresh `latex.fmt`.
fn files_fmt_with(files: &MemFiles, key: &str, data: &Arc<[u8]>) -> Arc<[u8]> {
    let mut with = files.clone();
    with.insert(key.to_string(), data.clone());
    texmath::build_format(&with, "latex.ltx").expect("the current set dumps a format")
}
