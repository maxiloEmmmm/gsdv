//! The TikZ corpora typeset from texbundle alone equal the run on a disk
//! TeX tree (driven by `tests/e2e/third_party/texbundle_tikz.sh`):
//!
//! - first-use latency, as the GUI meets it: inflating the formula tree
//!   ([`texbundle::mem_files`]) and PGF ([`texbundle::tikz_files`]), then
//!   [`texbundle::tikz_snapshot`] (INITEX in memory + TikZ snapshot), a
//!   new engine and its first picture, each timed; resident memory;
//! - the formula tree holds no pgf file (the formula snapshot never pays
//!   for PGF);
//! - every picture of every corpus, each in a new document, with the
//!   bundle's snapshot and with a snapshot of the disk tree (the
//!   `rtex_tikz_corpus.sh` tree: the full LaTeX tree with CTAN's pgf
//!   flattened into it): both typeset, and the results are identical
//!   (`Result<MathBox, MathError>`: box dimensions, glyphs, rules,
//!   specials); the `texmath::pgf` instruction lists are identical too and
//!   hold no unsupported instruction;
//! - typesetting time per picture (bundle; a new document each, and all
//!   pictures of a corpus in one document as a Markdown file has them):
//!   mean, p50, p95, max: the base of the GUI's time limit;
//! - embedded sizes (deflated formula tree, deflated PGF).
//!
//! Usage: `tikz_corpus --corpus DIR [--corpus DIR …] --tree DIR --out DIR`
//! -> summary (also `OUT/summary.txt`), exit status 0 when accepted.
//! Example: `tikz_corpus --corpus ~/.cache/gsdv-work/tex-ref/tikz --tree tikz/run/tree --out /tmp/t`.

#[allow(dead_code)]
#[path = "../../texmath/examples/corpus/json.rs"]
mod json;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use texmath::{Engine, MathBox, MathError, MemFiles, Mode, Snapshot, TIKZ_PREAMBLE, pgf};

/// One corpus sample (`corpus.jsonl`).
struct Sample {
    /// Sample id, e.g. `tikz-001`.
    id: String,
    /// The picture's source.
    tex: String,
}

/// Reads `DIR/corpus.jsonl`. Example: 241 lines -> 241 samples.
fn read_corpus(dir: &Path) -> Vec<Sample> {
    let path = dir.join("corpus.jsonl");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let v = json::parse(l).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let s = |k: &str| v.get(k).and_then(|x| x.as_str()).expect(k).to_string();
            Sample {
                id: s("id"),
                tex: s("tex"),
            }
        })
        .collect()
}

/// The disk tree's files as TeX opens them: top-level files (minus run
/// artifacts and formats) and `TeXfonts/*.tfm`.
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
                let data = std::fs::read(&p).expect("read");
                files.insert(format!("{prefix}{name}"), Arc::from(data));
            }
        }
    };
    add(tree, "");
    add(&tree.join("TeXfonts"), "TeXfonts/");
    files
}

/// Resident memory of this process in KiB (`ps -o rss=`). Example: `Some(120000)`.
fn rss_kib() -> Option<u64> {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// MiB between two `rss_kib` readings. Example: `(Some(1024), Some(3072))` -> `"2.0"`.
fn mib(a: Option<u64>, b: Option<u64>) -> String {
    match (a, b) {
        (Some(a), Some(b)) => format!("{:.1}", (b as f64 - a as f64) / 1024.0),
        _ => "?".to_string(),
    }
}

/// Milliseconds since `t`. Example: 1.5 ms elapsed -> `1.5`.
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

/// One line of a result. Example: `Err(Error(d))` -> `"Error: Undefined control sequence"`.
fn describe(r: &Result<MathBox, MathError>) -> String {
    match r {
        Ok(b) => format!("Ok {} {} {}", b.width(), b.height(), b.depth()),
        Err(MathError::Incomplete(d)) => format!("Incomplete: {}", d.message),
        Err(MathError::Error(d)) => format!("Error: {}", d.message),
        Err(MathError::Fatal(d)) => format!("Fatal: {}", d.message),
    }
}

/// `mean p50 p95 max` of timings in ms. Example: `[1, 2, 3]` -> `"mean 2.00 p50 2.00 p95 3.00 max 3.00"`.
fn stats(times: &[f64]) -> String {
    let mut t = times.to_vec();
    t.sort_by(f64::total_cmp);
    if t.is_empty() {
        return "no samples".to_string();
    }
    let at = |q: f64| t[((t.len() - 1) as f64 * q).round() as usize];
    format!(
        "mean {:.2} p50 {:.2} p95 {:.2} max {:.2}",
        t.iter().sum::<f64>() / t.len() as f64,
        at(0.5),
        at(0.95),
        at(1.0)
    )
}

/// Where two boxes' draw lists first differ (glyph fonts by name).
/// Example: glyph `cmr10 65` vs `cmr10 66` at item 3 -> `"; item 3: … vs …"`.
fn first_difference(a: &Result<MathBox, MathError>, b: &Result<MathBox, MathError>) -> String {
    let (Ok(a), Ok(b)) = (a, b) else {
        return String::new();
    };
    let show = |m: &MathBox| -> Vec<String> {
        m.draw_list()
            .iter()
            .map(|d| match d {
                texmath::DrawItem::Glyph { x, y, font, code } => {
                    format!("g {} {code} {x} {y}", m.fonts[*font].name)
                }
                texmath::DrawItem::Rule {
                    x,
                    y,
                    width,
                    height,
                } => format!("r {x} {y} {width} {height}"),
                texmath::DrawItem::Special { x, y, special } => {
                    format!("s {x} {y} {}", m.specials[*special])
                }
            })
            .collect()
    };
    let (sa, sb) = (show(a), show(b));
    let k = sa
        .iter()
        .zip(&sb)
        .position(|(x, y)| x != y)
        .unwrap_or(sa.len().min(sb.len()));
    let at = |v: &[String]| v.get(k).cloned().unwrap_or_else(|| "<none>".to_string());
    format!(
        "; item {k} of {}/{}: `{}` vs `{}`",
        sa.len(),
        sb.len(),
        at(&sa),
        at(&sb)
    )
}

/// Outcome of one corpus.
struct CorpusRun {
    /// Summary lines.
    lines: Vec<String>,
    /// Every gate passed.
    ok: bool,
    /// Per-picture typeset times (bundle, fresh documents), ms.
    times: Vec<f64>,
    /// The slowest picture: (ms, id).
    slowest: (f64, String),
}

/// Typesets `samples` with both snapshots, a new document each, and
/// compares; then all of them in one bundle document (timed only).
/// Example: 241 equal pictures -> lines with `241/241`, `ok = true`.
fn run_corpus(
    name: &str,
    samples: &[Sample],
    bundle: &Arc<Snapshot>,
    disk: &Arc<Snapshot>,
) -> CorpusRun {
    let n = samples.len();
    let mut ours = Engine::new(bundle.clone());
    let mut theirs = Engine::new(disk.clone());
    let (mut typeset, mut identical, mut same_ops, mut unsupported) = (0, 0, 0, 0);
    let mut failures = Vec::new();
    let mut times = Vec::with_capacity(n);
    let mut slowest = (0.0, String::new());
    for s in samples {
        ours.begin_document();
        theirs.begin_document();
        let t = Instant::now();
        let a = ours.typeset(&s.tex, Mode::Text);
        let took = ms(t);
        times.push(took);
        if took > slowest.0 {
            slowest = (took, s.id.clone());
        }
        let b = theirs.typeset(&s.tex, Mode::Text);
        if a.is_ok() && b.is_ok() {
            typeset += 1;
        }
        if a == b {
            identical += 1;
        } else {
            failures.push(format!(
                "{} bundle `{}` disk `{}`{}",
                s.id,
                describe(&a),
                describe(&b),
                first_difference(&a, &b)
            ));
        }
        if let (Ok(a), Ok(b)) = (&a, &b) {
            let ops = pgf::parse(&a.draw_list(), &a.specials);
            if ops == pgf::parse(&b.draw_list(), &b.specials) {
                same_ops += 1;
            }
            unsupported += pgf::unsupported(&ops).len();
        }
    }
    ours.begin_document();
    let mut seq = Vec::with_capacity(n);
    for s in samples {
        let t = Instant::now();
        let _ = ours.typeset(&s.tex, Mode::Text);
        seq.push(ms(t));
    }
    let gate = |b: bool| if b { "ok" } else { "FAIL" };
    let mut lines = vec![
        format!("== corpus {name}: {n} pictures, each in a new document"),
        format!(
            "typeset with both snapshots: {typeset}/{n} [{}]",
            gate(typeset == n)
        ),
        format!(
            "bundle result = disk result (dims, glyphs, rules, specials): {identical}/{n} [{}]",
            gate(identical == n)
        ),
        format!(
            "bundle pgf instruction list = disk: {same_ops}/{n} [{}]",
            gate(same_ops == n)
        ),
        format!(
            "unsupported instructions: {unsupported} [{}]",
            gate(unsupported == 0)
        ),
    ];
    lines.extend(failures.iter().map(|f| format!("  {f}")));
    lines.push(format!("typeset ms (new document each): {}", stats(&times)));
    lines.push(format!(
        "typeset ms (one document, in order): {}",
        stats(&seq)
    ));
    times.extend(seq);
    CorpusRun {
        lines,
        ok: typeset == n && identical == n && same_ops == n && unsupported == 0,
        times,
        slowest,
    }
}

/// Runs the checks, prints the summary and exits with 0 when accepted.
/// Example: see the module documentation.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let all = |name: &str| -> Vec<PathBuf> {
        args.windows(2)
            .filter(|w| w[0] == name)
            .map(|w| PathBuf::from(&w[1]))
            .collect()
    };
    let corpora = all("--corpus");
    let tree = all("--tree").pop().expect("--tree DIR");
    let out = all("--out").pop().expect("--out DIR");
    assert!(!corpora.is_empty(), "--corpus DIR");
    std::fs::create_dir_all(&out).expect("mkdir out");
    let mut lines = Vec::new();
    let gate = |b: bool| if b { "ok" } else { "FAIL" };

    // First use, as the GUI meets it.
    let rss0 = rss_kib();
    let t = Instant::now();
    let formula_files = texbundle::mem_files();
    let inflate_tex = ms(t);
    let t = Instant::now();
    let files = texbundle::tikz_files();
    let inflate_pgf = ms(t);
    let t = Instant::now();
    let bundle = match texbundle::tikz_snapshot() {
        Ok(s) => Arc::new(s),
        Err(e) => {
            eprintln!("texbundle::tikz_snapshot: {e}");
            std::process::exit(2);
        }
    };
    let snapshot_ms = ms(t);
    let rss1 = rss_kib();
    let t = Instant::now();
    let mut first = Engine::new(bundle.clone());
    let engine_ms = ms(t);
    let t = Instant::now();
    let probe = first.typeset(
        r"\begin{tikzpicture}\draw[->] (0,0) -- node[above]{$x^2$} (2,0);\end{tikzpicture}",
        Mode::Text,
    );
    let first_ms = ms(t);
    drop(first);
    let pgf_keys = files.len() - formula_files.len();
    let formula_has_pgf = formula_files.contains_key("tikz.sty");
    lines.push(format!(
        "first use: inflate formula tree {inflate_tex:.0} ms, inflate PGF {inflate_pgf:.0} ms, \
         tikz_snapshot (format + snapshot) {snapshot_ms:.0} ms, new engine {engine_ms:.1} ms, \
         first picture {first_ms:.1} ms; total {:.0} ms; resident +{} MiB",
        inflate_tex + inflate_pgf + snapshot_ms + engine_ms + first_ms,
        mib(rss0, rss1)
    ));
    lines.push(format!(
        "first picture typesets: {} [{}]",
        describe(&probe),
        gate(probe.is_ok())
    ));
    lines.push(format!(
        "PGF files only in tikz_files: {pgf_keys}; formula tree holds tikz.sty: {formula_has_pgf} [{}]",
        gate(pgf_keys == 124 && !formula_has_pgf)
    ));
    lines.push(format!(
        "embedded: formula tree {:.2} MB deflated, PGF {:.2} MB deflated ({:.2} MB raw, {} files)",
        texbundle::compressed_len() as f64 / 1e6,
        texbundle::tikz_compressed_len() as f64 / 1e6,
        files
            .iter()
            .filter(|(k, _)| !formula_files.contains_key(*k))
            .map(|(_, d)| d.len())
            .sum::<usize>() as f64
            / 1e6,
        pgf_keys
    ));
    let mut ok = probe.is_ok() && pgf_keys == 124 && !formula_has_pgf;

    // The disk tree's snapshot, for comparison.
    let disk_files = load_tree(&tree);
    let fmt = texmath::build_format(&disk_files, "latex.ltx").unwrap_or_else(|e| {
        eprintln!("disk format: {e}");
        std::process::exit(2)
    });
    let bundle_fmt = texbundle::latex_format(&formula_files).expect("bundle format");
    // Reported only: a format records the minute it was dumped (§241).
    lines.push(format!(
        "format bytes: bundle = disk tree: {}",
        bundle_fmt == fmt
    ));
    let disk = match Snapshot::new(fmt, disk_files, TIKZ_PREAMBLE) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            eprintln!("disk snapshot: {e}");
            std::process::exit(2);
        }
    };

    let mut times = Vec::new();
    let mut slowest = (0.0, String::new());
    for dir in &corpora {
        let samples = read_corpus(dir);
        let name = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let run = run_corpus(&name, &samples, &bundle, &disk);
        ok &= run.ok;
        lines.extend(run.lines);
        times.extend(run.times);
        if run.slowest.0 > slowest.0 {
            slowest = run.slowest;
        }
    }
    lines.push(format!(
        "== all corpora: typeset ms per picture {}; slowest in a new document {} ({:.1} ms)",
        stats(&times),
        slowest.1,
        slowest.0
    ));

    let summary = lines.join("\n") + "\n";
    print!("{summary}");
    std::fs::write(out.join("summary.txt"), summary).expect("write summary");
    std::process::exit(if ok { 0 } else { 1 });
}
