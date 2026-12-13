//! The acceptance run of texmath on the formula corpus, shared by the
//! `corpus` example (a LaTeX tree on disk, `texmath_corpus.sh`) and
//! texbundle's `corpus` example (the embedded tree,
//! `texbundle_corpus.sh`), which includes this file by path.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use texmath::{
    DEFAULT_PREAMBLE, DrawItem, Engine, INTERRUPTED, MathBox, MathError, MemFiles, Mode, Snapshot,
    build_format,
};

use crate::json;

/// One corpus sample (`corpus.jsonl`).
struct Sample {
    /// Sample id, e.g. `llm-0001`.
    id: String,
    /// `group/kind`, e.g. `truncated/open-brace`.
    category: String,
    /// `llm`, `paper`, `llm-truncated`, `paper-truncated`, `llm-broken`.
    style: String,
    /// The formula's source.
    tex: String,
    /// `inline`, `display` or `env`.
    wrap: String,
}

/// Width, height, depth in sp.
type Dims = (i64, i64, i64);

/// Gate: resident memory a further engine (a clone of the snapshot) may
/// add, in MiB.
const MAX_FURTHER_ENGINE_MIB: f64 = 30.0;

/// When the watchdog of the interrupt check stops `\def\a{\a}\a`.
const WATCHDOG_DELAY: Duration = Duration::from_millis(200);

/// Gate: how long the interrupted call may take in all (the delay plus
/// TeX's way to its next interrupt check and the restore).
const MAX_INTERRUPTED_CALL: Duration = Duration::from_secs(2);

/// The reference's result for one sample (`reference.jsonl`).
struct Reference {
    /// The main box's dimensions, if XeTeX typeset it.
    main: Option<Dims>,
    /// `\hbox{$\displaystyle ..$}`'s dimensions, if measured.
    display_hbox: Option<Dims>,
    /// Why that measurement failed, if it did.
    display_hbox_error: Option<String>,
}

/// texmath's result for one sample: the main formula and, for normal
/// displays, the `\displaystyle` inline measurement.
#[derive(Clone, PartialEq, Debug)]
struct Outcome {
    /// `typeset(tex, mode)`.
    main: Result<MathBox, MathError>,
    /// `typeset("\displaystyle " + tex, Inline)` when measured.
    display_hbox: Option<Result<MathBox, MathError>>,
}

/// The four results of the classifier.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Class {
    /// Typeset.
    Ok,
    /// `MathError::Incomplete`.
    Incomplete,
    /// `MathError::Error`.
    Error,
    /// `MathError::Fatal`.
    Fatal,
}

/// The class of a result. Example: `Ok(_)` -> `Class::Ok`.
fn class_of(r: &Result<MathBox, MathError>) -> Class {
    match r {
        Ok(_) => Class::Ok,
        Err(MathError::Incomplete(_)) => Class::Incomplete,
        Err(MathError::Error(_)) => Class::Error,
        Err(MathError::Fatal(_)) => Class::Fatal,
    }
}

/// Reads a JSON Lines file. Example: two lines -> two values.
fn read_jsonl(path: &Path) -> Vec<json::Value> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| json::parse(l).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
        .collect()
}

/// The dimensions of a reference box object. Example: `{"wd_sp":1,..}` -> `(1,..)`.
fn dims(v: Option<&json::Value>) -> Option<Dims> {
    let v = v?;
    Some((
        v.get("wd_sp")?.as_i64()?,
        v.get("ht_sp")?.as_i64()?,
        v.get("dp_sp")?.as_i64()?,
    ))
}

/// The dimensions of a typeset box. Example: `$x$` -> `(wd, ht, dp)`.
fn box_dims(b: &MathBox) -> Dims {
    (b.width() as i64, b.height() as i64, b.depth() as i64)
}

/// Resident memory of this process in KiB (`ps -o rss=`). Example: `Some(120000)`.
fn rss_kib() -> Option<u64> {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// The mode of a corpus placement. Example: `"inline"` -> `Mode::Inline`.
fn mode_of(wrap: &str) -> Mode {
    if wrap == "inline" {
        Mode::Inline
    } else {
        Mode::Display
    }
}

/// `true` for the normal (llm, paper) samples.
fn is_normal(s: &Sample) -> bool {
    s.style == "llm" || s.style == "paper"
}

/// Typesets one sample as the corpus reference measures it.
/// Example: a normal display -> main box and `\displaystyle` hbox.
fn run_sample(engine: &mut Engine, s: &Sample) -> Outcome {
    let main = engine.typeset(&s.tex, mode_of(&s.wrap));
    let display_hbox = (is_normal(s) && s.wrap == "display" && main.is_ok())
        .then(|| engine.typeset(&format!("\\displaystyle {}", s.tex), Mode::Inline));
    Outcome { main, display_hbox }
}

/// Short text of a result for reports. Example: `Err(Error(..))` -> `error: …`.
fn describe(r: &Result<MathBox, MathError>) -> String {
    match r {
        Ok(b) => format!("ok wd={} ht={} dp={}", b.width(), b.height(), b.depth()),
        Err(e) => e.to_string(),
    }
}

/// The expected class of a sample of the error groups.
/// Example: `truncated/valid-prefix` -> `Ok`; `truncated/open-brace` -> `Incomplete`.
fn expected_class(s: &Sample) -> Class {
    if s.category == "truncated/valid-prefix" {
        Class::Ok
    } else if s.category.starts_with("truncated/") {
        Class::Incomplete
    } else {
        Class::Error
    }
}

/// What one acceptance run is given.
pub struct Setup {
    /// `corpus.jsonl` and `reference.jsonl` (XeTeX reference).
    pub corpus: PathBuf,
    /// Where `summary.txt`, `results.jsonl` and `latex-memory.fmt` go.
    pub out: PathBuf,
    /// Only these sample ids (empty: all).
    pub only: Vec<String>,
    /// The TeX tree, keyed as TeX opens the files; the format is built
    /// from it in memory and every input comes from it.
    pub files: MemFiles,
    /// A `latex.fmt` dumped on disk by rtex's INITEX: when given, it must
    /// give the in-memory format's results on every sample.
    pub disk_fmt: Option<Arc<[u8]>>,
}

/// The outcome of an acceptance run.
pub struct Report {
    /// Every gate passed.
    pub accepted: bool,
    /// TFM names of every font a glyph of a typeset box uses (the fonts a
    /// renderer must draw).
    pub glyph_fonts: BTreeSet<String>,
    /// The summary's lines (also in `summary.txt`).
    pub lines: Vec<String>,
}

/// TFM names of the fonts `b`'s glyphs use. Example: `$x$` -> `["cmmi10"]`.
fn glyph_fonts(b: &MathBox) -> Vec<&str> {
    b.draw_list()
        .into_iter()
        .filter_map(|d| match d {
            DrawItem::Glyph { font, .. } => Some(b.fonts[font].name.as_str()),
            DrawItem::Rule { .. } | DrawItem::Special { .. } => None,
        })
        .collect()
}

/// Runs the acceptance: format in memory, snapshot, sequential and fresh
/// engines, the comparisons, the fatal checks, timings; writes the
/// summary and the results to `setup.out`.
/// Example: `run(Setup { corpus, out, only: vec![], files, disk_fmt: None })` -> `Report { accepted: true, .. }`.
pub fn run(setup: Setup) -> Report {
    let Setup {
        corpus,
        out,
        only,
        files,
        disk_fmt,
    } = setup;
    std::fs::create_dir_all(&out).expect("mkdir out");

    let mut samples: Vec<Sample> = read_jsonl(&corpus.join("corpus.jsonl"))
        .iter()
        .map(|v| Sample {
            id: v.get("id").and_then(|x| x.as_str()).unwrap().to_string(),
            category: v
                .get("category")
                .and_then(|x| x.as_str())
                .unwrap()
                .to_string(),
            style: v
                .get("source_style")
                .and_then(|x| x.as_str())
                .unwrap()
                .to_string(),
            tex: v.get("tex").and_then(|x| x.as_str()).unwrap().to_string(),
            wrap: v.get("wrap").and_then(|x| x.as_str()).unwrap().to_string(),
        })
        .collect();
    if !only.is_empty() {
        samples.retain(|s| only.contains(&s.id));
    }
    let refs: HashMap<String, Reference> = read_jsonl(&corpus.join("reference.jsonl"))
        .iter()
        .map(|v| {
            let id = v.get("id").and_then(|x| x.as_str()).unwrap().to_string();
            let ok = v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false);
            (
                id,
                Reference {
                    main: if ok { dims(v.get("box")) } else { None },
                    display_hbox: dims(v.get("display_hbox")),
                    display_hbox_error: v
                        .get("display_hbox_error")
                        .and_then(|x| x.as_str())
                        .map(str::to_string),
                },
            )
        })
        .collect();

    // The format, built in memory from the tree's files (INITEX
    // `*latex.ltx`), next to the one rtex_latex_format.sh dumped on disk.
    let t = Instant::now();
    let fmt = build_format(&files, "latex.ltx").unwrap_or_else(|e| {
        eprintln!("in-memory format: {e}");
        std::process::exit(2)
    });
    let format_ms = t.elapsed().as_secs_f64() * 1e3;

    // The snapshot: the in-memory format and files from memory.
    let rss_s = rss_kib();
    let t = Instant::now();
    let snapshot = Arc::new(
        Snapshot::new(fmt.clone(), files.clone(), DEFAULT_PREAMBLE).unwrap_or_else(|e| {
            eprintln!("snapshot: {e}");
            std::process::exit(2)
        }),
    );
    let snapshot_ms = t.elapsed().as_secs_f64() * 1e3;

    // One engine's memory and the cost of restoring one. The first clone
    // also brings the snapshot's untouched pages in; the second does not.
    let rss0 = rss_kib();
    let t = Instant::now();
    let mut seq = Engine::new(snapshot.clone());
    let new_ms = t.elapsed().as_secs_f64() * 1e3;
    let rss1 = rss_kib();
    let mut fresh = Engine::new(snapshot.clone());
    let rss2 = rss_kib();
    let restores = 10;
    let t = Instant::now();
    for _ in 0..restores {
        seq.begin_document();
    }
    let restore_ms = t.elapsed().as_secs_f64() * 1e3 / restores as f64;

    // Sequential: one engine for the whole corpus, in corpus order.
    let mut seq_results: Vec<(Outcome, i32)> = Vec::new();
    let mut normal_calls = 0usize;
    let mut normal_secs = 0.0f64;
    for s in &samples {
        let counter = seq.counter("equation").unwrap_or(0);
        let t = Instant::now();
        let o = run_sample(&mut seq, s);
        if is_normal(s) {
            normal_secs += t.elapsed().as_secs_f64();
            normal_calls += 1 + o.display_hbox.is_some() as usize;
        }
        seq_results.push((o, counter));
    }

    // Fresh: every sample in a new document, with the sequential run's
    // equation counter (the one state a document legitimately carries).
    let mut same = 0usize;
    let mut differ: Vec<String> = Vec::new();
    for (s, (o, counter)) in samples.iter().zip(&seq_results) {
        fresh.begin_document();
        if *counter != 0 {
            fresh
                .typeset(
                    &format!("\\setcounter{{equation}}{{{counter}}}"),
                    Mode::Inline,
                )
                .expect("setcounter");
        }
        let f = run_sample(&mut fresh, s);
        if f == *o {
            same += 1;
        } else {
            differ.push(format!(
                "  {}: sequential {} / fresh {}",
                s.id,
                describe(&o.main),
                describe(&f.main)
            ));
        }
    }

    // The disk-built format: one engine for the whole corpus must give
    // the in-memory format's results.
    let mut disk_same = samples.len();
    if let Some(disk_fmt) = &disk_fmt {
        let disk_snapshot = Arc::new(
            Snapshot::new(disk_fmt.clone(), files, DEFAULT_PREAMBLE).unwrap_or_else(|e| {
                eprintln!("snapshot (disk format): {e}");
                std::process::exit(2)
            }),
        );
        let mut disk = Engine::new(disk_snapshot);
        disk_same = 0;
        for (s, (o, _)) in samples.iter().zip(&seq_results) {
            let d = run_sample(&mut disk, s);
            if d == *o {
                disk_same += 1;
            } else {
                differ.push(format!(
                    "  {}: in-memory format {} / disk format {}",
                    s.id,
                    describe(&o.main),
                    describe(&d.main)
                ));
            }
        }
    }

    // Normal samples: coverage and sizes.
    let mut lines: Vec<String> = Vec::new();
    let mut results = String::new();
    let normal: Vec<(&Sample, &Outcome)> = samples
        .iter()
        .zip(seq_results.iter().map(|(o, _)| o))
        .filter(|(s, _)| is_normal(s))
        .collect();
    let mut n_ok = 0;
    let mut n_dims = 0;
    let mut failures = Vec::new();
    for (s, o) in &normal {
        let r = &refs[&s.id];
        let Ok(b) = &o.main else {
            failures.push(format!("  {}: {}", s.id, describe(&o.main)));
            continue;
        };
        n_ok += 1;
        let mut good = r.main == Some(box_dims(b));
        match (&o.display_hbox, &r.display_hbox, &r.display_hbox_error) {
            (Some(Ok(h)), Some(want), _) => good &= box_dims(h) == *want,
            (Some(Err(_)), None, Some(_)) => {}
            (None, None, None) => {}
            _ => good = false,
        }
        if good {
            n_dims += 1;
        } else {
            failures.push(format!(
                "  {}: sizes differ: main {:?} want {:?}; display-hbox {:?} want {:?}/{:?}",
                s.id,
                box_dims(b),
                r.main,
                o.display_hbox.as_ref().map(describe),
                r.display_hbox,
                r.display_hbox_error
            ));
        }
    }
    let total = normal.len();
    lines.push(format!("normal samples: {total}"));
    lines.push(format!("  typeset (Ok)                  : {n_ok}/{total}"));
    lines.push(format!(
        "  wd/ht/dp equal to reference   : {n_dims}/{total}"
    ));
    lines.push(format!(
        "  sequential = fresh engine     : {same}/{} (all samples, box trees and errors)",
        samples.len()
    ));
    // The formats may differ only in the words that hold the time of the
    // run (§241 `\time`, `\day`, … in eqtb; the date in format_ident):
    // none when both ran in the same minute.
    match &disk_fmt {
        Some(disk_fmt) => {
            let words_differ = if fmt.len() == disk_fmt.len() {
                fmt.chunks(8)
                    .zip(disk_fmt.chunks(8))
                    .filter(|(a, b)| a != b)
                    .count()
                    .to_string()
            } else {
                format!("sizes {}/{}", fmt.len(), disk_fmt.len())
            };
            lines.push(format!(
                "  in-memory = disk format       : {disk_same}/{} (all samples, box trees and errors; fmt {} bytes, words differing: {words_differ}, saved as latex-memory.fmt)",
                samples.len(),
                fmt.len()
            ));
        }
        None => lines.push(format!(
            "  in-memory format              : {} bytes, saved as latex-memory.fmt (no disk format to compare)",
            fmt.len()
        )),
    }
    for f in &failures {
        lines.push(f.clone());
    }
    for d in &differ {
        lines.push(d.clone());
    }

    // Truncated and broken samples: confusion matrix.
    let mut trunc_error = 0;
    for (title, styles) in [
        ("truncated", &["llm-truncated", "paper-truncated"][..]),
        ("broken", &["llm-broken"][..]),
    ] {
        let rows: Vec<(&Sample, &Outcome)> = samples
            .iter()
            .zip(seq_results.iter().map(|(o, _)| o))
            .filter(|(s, _)| styles.contains(&s.style.as_str()))
            .collect();
        if rows.is_empty() {
            continue;
        }
        let mut matrix: BTreeMap<(Class, Class), usize> = BTreeMap::new();
        let mut wrong = Vec::new();
        for (s, o) in &rows {
            let want = expected_class(s);
            let got = class_of(&o.main);
            *matrix.entry((want, got)).or_default() += 1;
            if title == "truncated" && matches!(got, Class::Error | Class::Fatal) {
                trunc_error += 1;
            }
            if want != got {
                wrong.push(format!(
                    "  {} [{}] {:?} -> {:?}: {} | tex: {}",
                    s.id,
                    s.category,
                    want,
                    got,
                    describe(&o.main),
                    s.tex.replace('\n', "¶")
                ));
            }
        }
        lines.push(String::new());
        lines.push(format!("{title} samples: {} (expected -> got)", rows.len()));
        for ((w, g), n) in &matrix {
            lines.push(format!("  {w:?} -> {g:?}: {n}"));
        }
        lines.push(format!("  misjudged: {}", wrong.len()));
        lines.extend(wrong);
        if title == "broken" {
            let mut by_class: BTreeMap<String, Vec<&str>> = BTreeMap::new();
            for (s, o) in &rows {
                if s.category == "broken/unicode" {
                    by_class
                        .entry(describe(&o.main))
                        .or_default()
                        .push(s.id.as_str());
                }
            }
            lines.push("  unicode samples (8-bit input, LaTeX's UTF-8 handling):".to_string());
            for (k, ids) in by_class {
                lines.push(format!("    {}: {k}", ids.join(" ")));
            }
        }
    }

    // A fatal error resets the engine, and the next formula typesets.
    lines.push(String::new());
    let mut fatal_ok = true;
    let mut e = Engine::new(snapshot.clone());
    let defined = e
        .typeset("\\newcommand\\R{\\mathbb{R}}", Mode::Inline)
        .is_ok()
        && e.typeset("x \\in \\R", Mode::Inline).is_ok();
    lines.push(format!(
        "document state: \\newcommand then use in the next formula: {defined}"
    ));
    fatal_ok &= defined;
    for bad in ["\\def\\a{\\a\\a}\\a", "x \\csname @@end\\endcsname"] {
        let r = e.typeset(bad, Mode::Inline);
        let next = e.typeset("\\frac{a}{b}", Mode::Inline);
        let after_reset = e.typeset("\\R^n", Mode::Inline);
        let next_ok = matches!(&next, Ok(b) if Some(box_dims(b)) == refs.get("llm-0001").and_then(|r| r.main));
        let reset = matches!(after_reset, Err(MathError::Error(_)));
        let pass = class_of(&r) == Class::Fatal && next_ok && reset;
        fatal_ok &= pass;
        lines.push(format!(
            "fatal {:?}: {} -> next \\frac{{a}}{{b}}: {}; \\R after reset: {} [{}]",
            bad,
            describe(&r),
            describe(&next),
            describe(&after_reset),
            if pass { "pass" } else { "FAIL" }
        ));
    }

    // A watchdog interrupts an endless loop that uses no memory; the
    // engine is restored, and a signal raised between calls is stale.
    let frac = refs.get("llm-0001").and_then(|r| r.main);
    let mut e = Engine::new(snapshot.clone());
    let handle = e.interrupt_handle();
    let t = Instant::now();
    let watchdog = std::thread::spawn(move || {
        std::thread::sleep(WATCHDOG_DELAY);
        handle.store(true, Ordering::Relaxed);
    });
    let r = e.typeset("\\def\\a{\\a}\\a", Mode::Inline);
    let interrupted = t.elapsed();
    watchdog.join().expect("watchdog");
    let next = e.typeset("\\frac{a}{b}", Mode::Inline);
    e.interrupt_handle().store(true, Ordering::Relaxed); // a late watchdog
    let stale = e.typeset("\\frac{a}{b}", Mode::Inline);
    let pass = matches!(&r, Err(MathError::Fatal(d)) if d.message == INTERRUPTED)
        && interrupted < MAX_INTERRUPTED_CALL
        && matches!(&next, Ok(b) if Some(box_dims(b)) == frac)
        && matches!(&stale, Ok(b) if Some(box_dims(b)) == frac);
    fatal_ok &= pass;
    lines.push(format!(
        "interrupt \\def\\a{{\\a}}\\a after {} ms: {} in {:.0} ms -> next \\frac{{a}}{{b}}: {}; after a stale signal: {} [{}]",
        WATCHDOG_DELAY.as_millis(),
        describe(&r),
        interrupted.as_secs_f64() * 1e3,
        describe(&next),
        describe(&stale),
        if pass { "pass" } else { "FAIL" }
    ));

    // Timing and memory.
    lines.push(String::new());
    lines.push(format!("format in memory (INITEX)     : {format_ms:.1} ms"));
    lines.push(format!(
        "snapshot (format + preamble)  : {snapshot_ms:.1} ms"
    ));
    lines.push(format!("new engine (clone)            : {new_ms:.1} ms"));
    lines.push(format!(
        "restore from snapshot (avg {restores}) : {restore_ms:.1} ms"
    ));
    if normal_calls > 0 {
        lines.push(format!(
            "typeset, reused engine        : {:.2} ms per formula ({} calls on normal samples)",
            normal_secs * 1e3 / normal_calls as f64,
            normal_calls
        ));
    }
    // Gate: an engine copies only the used parts of rtex's big arrays.
    let mut memory_ok = false;
    if let (Some(s), Some(a), Some(b), Some(c)) = (rss_s, rss0, rss1, rss2) {
        let further = c.saturating_sub(b) as f64 / 1024.0;
        memory_ok = further < MAX_FURTHER_ENGINE_MIB;
        lines.push(format!(
            "resident memory, snapshot     : {:.1} MiB",
            a.saturating_sub(s) as f64 / 1024.0
        ));
        lines.push(format!(
            "resident memory, first engine : {:.1} MiB (with the snapshot's pages it reads)",
            b.saturating_sub(a) as f64 / 1024.0
        ));
        lines.push(format!(
            "resident memory, each further : {further:.1} MiB (limit {MAX_FURTHER_ENGINE_MIB} MiB) [{}]",
            if memory_ok { "pass" } else { "FAIL" }
        ));
    } else {
        lines.push("resident memory: not measurable (ps -o rss=) [FAIL]".to_string());
    }

    for (s, (o, _)) in samples.iter().zip(&seq_results) {
        let (kind, msg, pos) = match &o.main {
            Ok(_) => ("ok", String::new(), 0),
            Err(e) => {
                let d = e.diagnostic();
                let k = match class_of(&o.main) {
                    Class::Incomplete => "incomplete",
                    Class::Error => "error",
                    _ => "fatal",
                };
                (k, d.message.clone(), d.position)
            }
        };
        let dims = o.main.as_ref().ok().map(box_dims);
        let _ = writeln!(
            results,
            "{{\"id\":{},\"category\":{},\"result\":{},\"message\":{},\"position\":{},\"dims\":{}}}",
            json::quote(&s.id),
            json::quote(&s.category),
            json::quote(kind),
            json::quote(&msg),
            pos,
            dims.map_or("null".to_string(), |(w, h, d)| format!("[{w},{h},{d}]"))
        );
    }
    let text = lines.join("\n") + "\n";
    std::fs::write(out.join("summary.txt"), &text).expect("summary");
    std::fs::write(out.join("results.jsonl"), results).expect("results");
    std::fs::write(out.join("latex-memory.fmt"), &fmt).expect("fmt");

    let accepted = n_ok == total
        && n_dims == total
        && same == samples.len()
        && disk_same == samples.len()
        && trunc_error == 0
        && fatal_ok
        && memory_ok;
    let mut fonts = BTreeSet::new();
    for (o, _) in &seq_results {
        for b in std::iter::once(&o.main)
            .chain(o.display_hbox.as_ref())
            .filter_map(|r| r.as_ref().ok())
        {
            fonts.extend(glyph_fonts(b).into_iter().map(str::to_string));
        }
    }
    Report {
        accepted,
        glyph_fonts: fonts,
        lines,
    }
}
