//! Acceptance run of texmath with PGF/TikZ on the TikZ corpus (driven by
//! `tests/e2e/third_party/rtex_tikz_corpus.sh`).
//!
//! Usage: `tikz_corpus --corpus DIR --tree DIR --out DIR [--driver gsdv,dvipdfmx,dvips] [--only ID,ID] [--dump]`
//! - `--corpus`: `corpus.jsonl` and `reference-<driver>.jsonl` (Tectonic
//!   reference: box sizes and the drawing items of the shipped box);
//! - `--tree`: the LaTeX tree of `rtex_latex_format.sh` with CTAN's pgf
//!   files flattened into it; its files and `TeXfonts/*.tfm` are loaded
//!   into memory and the format is built there (`build_format`);
//! - `--out`: `summary.txt`, `results-<driver>.jsonl` and
//!   `equivalence.jsonl` (`--dump`: both sides' instruction lists in
//!   `dump/<id>.gsdv.txt`, `dump/<id>.dvipdfmx.txt`).
//!
//! For each driver a snapshot is made from `TIKZ_PREAMBLE` (gsdv's
//! driver, or PGF's `dvipdfmx`/`dvips` substituted), and every sample is
//! typeset with `Mode::Text` in a new document (`begin_document`), as
//! the reference typesets each in its own. Gates:
//! - every sample typesets, and its wd/ht/dp equal the reference's to
//!   the sp (gsdv: the dvipdfmx reference's);
//! - dvipdfmx, dvips: its glyphs, rules and specials (texts and
//!   positions) equal those of the reference's DVI, item by item;
//! - gsdv: `texmath::pgf::parse` of its items equals the parse of the
//!   dvipdfmx reference's items translated into the gsdv driver's terms
//!   (`translate.rs`, with dvipdfmx's resources from PGF's page boxes
//!   of the same document typeset on rtex), op by op; no instruction is
//!   unsupported.
//!
//! Example: `tikz_corpus --corpus ~/.cache/gsdv-work/tex-ref/tikz --tree
//! tikz/run/tree --out tikz/run/texmath` -> summaries, exit status 0 when
//! accepted.

mod equiv;
#[allow(dead_code)]
#[path = "../corpus/json.rs"]
mod json;
mod translate;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use texmath::{
    DrawItem, Engine, MathBox, MathError, MemFiles, Mode, Snapshot, TIKZ_PREAMBLE, build_format,
    pgf,
};

use translate::{Counts, Resources, Translator};

/// One corpus sample (`corpus.jsonl`).
struct Sample {
    /// Sample id, e.g. `tikz-001`.
    id: String,
    /// `group/kind`, e.g. `path/line`.
    category: String,
    /// The picture's source.
    tex: String,
}

/// One drawing item, as the reference writes it and as texmath's draw
/// list gives it (sp, relative to the box's reference point, `y` down).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Item {
    /// A character: font name, size, code, baseline-left position.
    Glyph(String, i64, i64, i64, i64),
    /// A rule: top-left corner, width, height.
    Rule(i64, i64, i64, i64),
    /// A special: position and text.
    Special(i64, i64, String),
}

impl std::fmt::Display for Item {
    /// One line per item. Example: `Special(0, 0, "pdf:bcontent")` -> `s 0 0 pdf:bcontent`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Item::Glyph(n, s, c, x, y) => write!(f, "g {n} {s} {c} {x} {y}"),
            Item::Rule(x, y, w, h) => write!(f, "r {x} {y} {w} {h}"),
            Item::Special(x, y, t) => write!(f, "s {x} {y} {t}"),
        }
    }
}

/// Width, height, depth in sp.
type Dims = (i64, i64, i64);

/// The reference's result for one sample.
struct Reference {
    /// XeTeX typeset it without error.
    ok: bool,
    /// The first error, if any.
    error: Option<String>,
    /// The box's dimensions.
    dims: Option<Dims>,
    /// The drawing items of the shipped box.
    items: Vec<Item>,
}

/// Reads a JSON Lines file. Example: two lines -> two values.
fn read_jsonl(path: &Path) -> Vec<json::Value> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| json::parse(l).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
        .collect()
}

/// A string member. Example: `{"id":"x"}`, `"id"` -> `"x"`.
fn str_of(v: &json::Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(str::to_string)
}

/// An item of the reference (`["g", font, size, code, x, y]`,
/// `["r", x, y, w, h]`, `["s", x, y, text]`).
/// Example: `["r",0,-5,10,5]` -> `Item::Rule(0, -5, 10, 5)`.
fn item_of(v: &json::Value) -> Item {
    let json::Value::Arr(a) = v else {
        panic!("item is not an array")
    };
    let n = |k: usize| a[k].as_i64().expect("number");
    match a[0].as_str() {
        Some("g") => Item::Glyph(a[1].as_str().unwrap().to_string(), n(2), n(3), n(4), n(5)),
        Some("r") => Item::Rule(n(1), n(2), n(3), n(4)),
        Some("s") => Item::Special(n(1), n(2), a[3].as_str().unwrap().to_string()),
        k => panic!("item kind {k:?}"),
    }
}

/// The reference file of one driver: its preamble and the records by id.
/// Example: `reference-dvipdfmx.jsonl` -> `(preamble, [(id, ref), ..])`.
fn read_reference(path: &Path) -> (String, Vec<(String, Reference)>) {
    let lines = read_jsonl(path);
    let preamble = str_of(&lines[0], "preamble").expect("meta line with the preamble");
    let refs = lines[1..]
        .iter()
        .map(|v| {
            let dims = match (v.get("wd"), v.get("ht"), v.get("dp")) {
                (Some(w), Some(h), Some(d)) => Some((
                    w.as_i64().unwrap(),
                    h.as_i64().unwrap(),
                    d.as_i64().unwrap(),
                )),
                _ => None,
            };
            let items = match v.get("items") {
                Some(json::Value::Arr(a)) => a.iter().map(item_of).collect(),
                _ => Vec::new(),
            };
            (
                str_of(v, "id").unwrap(),
                Reference {
                    ok: v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false),
                    error: str_of(v, "error"),
                    dims,
                    items,
                },
            )
        })
        .collect();
    (preamble, refs)
}

/// texmath's drawing items of a box (draw list, fonts and specials
/// resolved). Example: `\hbox{x}` -> `[Glyph("cmr10", 655360, 120, 0, 0)]`.
fn items_of(b: &MathBox) -> Vec<Item> {
    b.draw_list()
        .into_iter()
        .map(|d| match d {
            DrawItem::Glyph { x, y, font, code } => {
                let f = &b.fonts[font];
                Item::Glyph(
                    f.name.clone(),
                    f.size as i64,
                    code as i64,
                    x as i64,
                    y as i64,
                )
            }
            DrawItem::Rule {
                x,
                y,
                width,
                height,
            } => Item::Rule(x as i64, y as i64, width as i64, height as i64),
            DrawItem::Special { x, y, special } => {
                Item::Special(x as i64, y as i64, b.specials[special].clone())
            }
        })
        .collect()
}

/// The TeX tree's files as TeX opens them: the top-level files (minus
/// run artifacts and the format) and `TeXfonts/*.tfm`.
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

/// A one-line description of a typeset result.
/// Example: `Err(Error(d))` -> `"Error: Undefined control sequence"`.
fn describe(r: &Result<MathBox, MathError>) -> String {
    match r {
        Ok(b) => format!("Ok {} {} {}", b.width(), b.height(), b.depth()),
        Err(MathError::Incomplete(d)) => format!("Incomplete: {}", d.message),
        Err(MathError::Error(d)) => format!("Error: {}", d.message),
        Err(MathError::Fatal(d)) => format!("Fatal: {}", d.message),
    }
}

/// The verdict of one sample against the reference: `None` when equal
/// (sizes, and the drawing items when `items` is set), else the reason.
/// Example: equal boxes -> `None`.
fn verdict(r: &Result<MathBox, MathError>, reference: &Reference, items: bool) -> Option<String> {
    let b = match r {
        Ok(b) => b,
        Err(_) => return Some(describe(r)),
    };
    if !reference.ok {
        return Some(format!(
            "reference failed ({})",
            reference.error.as_deref().unwrap_or("?")
        ));
    }
    let dims = (b.width() as i64, b.height() as i64, b.depth() as i64);
    if Some(dims) != reference.dims {
        return Some(format!("dims {dims:?} != reference {:?}", reference.dims));
    }
    if !items {
        return None;
    }
    let items = items_of(b);
    if items != reference.items {
        let k = items
            .iter()
            .zip(&reference.items)
            .position(|(a, b)| a != b)
            .unwrap_or(items.len().min(reference.items.len()));
        let show = |v: &[Item]| v.get(k).map_or("<none>".to_string(), |i| i.to_string());
        return Some(format!(
            "items differ at {k} of {}/{}: texmath `{}` reference `{}`",
            items.len(),
            reference.items.len(),
            show(&items),
            show(&reference.items)
        ));
    }
    None
}

/// What a driver's run leaves for the equivalence check.
struct DriverRun {
    /// The gates passed.
    ok: bool,
    /// Each sample's box in a new document (`None`: failed).
    boxes: Vec<Option<MathBox>>,
    /// Each sample's PGF page boxes (`\pgfutil@abc`, `\pgfutil@abb`)
    /// right after it, when asked for.
    page_boxes: Vec<Vec<Item>>,
}

/// The source that typesets PGF's page boxes of the document so far:
/// the material `\pgfutil@abc` expands to, then `\box\pgfutil@abb`.
const PAGE_BOXES: &str = r"\csname pgfutil@abc\endcsname\box\csname pgfutil@abb\endcsname";

/// Runs the corpus with one pgfsys driver (`gsdv`: `TIKZ_PREAMBLE`
/// itself, sizes compared with the dvipdfmx reference). `page_boxes`
/// keeps PGF's page boxes after each sample.
/// Example: `run_driver("dvipdfmx", ..)` -> summary lines, boxes.
#[allow(clippy::too_many_arguments)]
fn run_driver(
    driver: &str,
    samples: &[Sample],
    corpus: &Path,
    fmt: &Arc<[u8]>,
    files: &MemFiles,
    out: &Path,
    lines: &mut Vec<String>,
    page_boxes: bool,
) -> DriverRun {
    let gsdv = driver == "gsdv";
    let ref_driver = if gsdv { "dvipdfmx" } else { driver };
    let preamble = TIKZ_PREAMBLE.replace("pgfsys-gsdv.def", &format!("pgfsys-{driver}.def"));
    let (ref_preamble, refs) =
        read_reference(&corpus.join(format!("reference-{ref_driver}.jsonl")));
    let mut run = DriverRun {
        ok: false,
        boxes: Vec::new(),
        page_boxes: Vec::new(),
    };
    lines.push(format!("== driver pgfsys-{driver}.def"));
    let ref_as_ours = ref_preamble.replace(
        &format!("pgfsys-{ref_driver}.def"),
        &format!("pgfsys-{driver}.def"),
    );
    if ref_as_ours != preamble {
        lines.push("reference preamble differs from TIKZ_PREAMBLE [FAIL]".to_string());
        return run;
    }

    let rss_s = rss_kib();
    let t = Instant::now();
    let snapshot = match Snapshot::new(fmt.clone(), files.clone(), &preamble) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            lines.push(format!("snapshot: {e} [FAIL]"));
            if let texmath::SnapshotError::Preamble(errs) = &e {
                for r in errs.iter().take(5) {
                    lines.push(format!("  {}", r.message));
                }
            }
            return run;
        }
    };
    let snapshot_ms = t.elapsed().as_secs_f64() * 1e3;
    let rss0 = rss_kib();
    let t = Instant::now();
    let mut engine = Engine::new(snapshot.clone());
    let new_ms = t.elapsed().as_secs_f64() * 1e3;
    let rss1 = rss_kib();
    let further = Engine::new(snapshot.clone());
    let rss2 = rss_kib();
    drop(further);
    let restores = 10;
    let t = Instant::now();
    for _ in 0..restores {
        engine.begin_document();
    }
    let restore_ms = t.elapsed().as_secs_f64() * 1e3 / restores as f64;

    let mut results = String::new();
    let (mut typeset, mut sized, mut exact) = (0, 0, 0);
    let mut failures = Vec::new();
    let mut typeset_ms = 0.0;
    let mut fresh: Vec<Option<MathBox>> = Vec::new();
    let mut compared: Vec<(&Sample, Result<MathBox, MathError>)> = Vec::new();
    for s in samples {
        let Some(reference) = refs.iter().find(|(id, _)| *id == s.id).map(|(_, r)| r) else {
            failures.push(format!("{} no reference", s.id));
            fresh.push(None);
            run.page_boxes.push(Vec::new());
            continue;
        };
        engine.begin_document();
        let t = Instant::now();
        let r = engine.typeset(&s.tex, Mode::Text);
        typeset_ms += t.elapsed().as_secs_f64() * 1e3;
        if page_boxes {
            let pb = engine.typeset(PAGE_BOXES, Mode::Text);
            run.page_boxes
                .push(pb.as_ref().map(items_of).unwrap_or_default());
        }
        if let Ok(b) = &r {
            typeset += 1;
            if reference.dims == Some((b.width() as i64, b.height() as i64, b.depth() as i64)) {
                sized += 1;
            }
        }
        let v = verdict(&r, reference, !gsdv);
        if v.is_none() {
            exact += 1;
        } else {
            failures.push(format!("{} [{}] {}", s.id, s.category, v.clone().unwrap()));
        }
        let _ = writeln!(
            results,
            "{{\"id\":{},\"result\":{},\"verdict\":{}}}",
            json::quote(&s.id),
            json::quote(&describe(&r)),
            v.map_or("null".to_string(), |x| json::quote(&x))
        );
        fresh.push(r.clone().ok());
        compared.push((s, r));
    }

    // The same samples one after the other in one document (no restore):
    // how many give the fresh document's result. PGF numbers its
    // shadings, patterns and fadings globally, so a difference is not an
    // error; reported only.
    engine.begin_document();
    let t = Instant::now();
    let differ: Vec<&str> = compared
        .iter()
        .filter(|(s, f)| engine.typeset(&s.tex, Mode::Text) != *f)
        .map(|(s, _)| s.id.as_str())
        .collect();
    let same = compared.len() - differ.len();
    let seq_ms = t.elapsed().as_secs_f64() * 1e3;
    std::fs::write(out.join(format!("results-{driver}.jsonl")), results).expect("write results");

    let n = samples.len();
    let gate = |b: bool| if b { "ok" } else { "FAIL" };
    lines.push(format!(
        "typeset without error : {typeset}/{n} [{}]",
        gate(typeset == n)
    ));
    lines.push(format!(
        "wd/ht/dp = {ref_driver} reference: {sized}/{n} [{}]",
        gate(sized == n)
    ));
    if !gsdv {
        lines.push(format!(
            "items (glyphs, rules, specials with text and position) = reference: {exact}/{n} [{}]",
            gate(exact == n)
        ));
    }
    run.ok = typeset == n && sized == n && exact == n;
    for f in &failures {
        lines.push(format!("  {f}"));
    }
    lines.push(format!(
        "one document, no restores: {same}/{n} equal the fresh document's result (reported only; \
         differ: {})",
        differ.join(" ")
    ));
    lines.push(format!(
        "timings: snapshot {snapshot_ms:.0} ms; new engine {new_ms:.1} ms; restore {restore_ms:.1} ms; \
         typeset {:.2} ms per picture (fresh document); {:.2} ms per picture in one document",
        typeset_ms / n.max(1) as f64,
        seq_ms / n.max(1) as f64
    ));
    lines.push(format!(
        "resident memory: snapshot {} MiB; first engine {} MiB; each further engine {} MiB",
        mib(rss_s, rss0),
        mib(rss0, rss1),
        mib(rss1, rss2)
    ));
    run.boxes = fresh;
    run
}

/// Names of the rewriting categories a picture's translation used.
/// Example: `{text_box: 2, ..}` -> `["text box"]`.
fn categories(c: &Counts) -> Vec<&'static str> {
    [
        ("picture", c.picture),
        ("text box", c.text_box),
        ("ExtGState", c.ext_gstate),
        ("pattern", c.pattern),
        ("shading", c.shading),
        ("soft mask", c.soft_mask),
        ("transparency group", c.group),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .map(|(k, _)| k)
    .collect()
}

/// Semantic equivalence of the gsdv driver's pictures with the dvipdfmx
/// reference (module `equiv`), and unsupported instructions; returns
/// `true` when every picture is equivalent and nothing is unsupported.
/// `dump` writes both sides' instruction lists to `out/dump/<id>.*.txt`.
/// Example: `equivalence(..)` -> summary lines, `equivalence.jsonl`.
fn equivalence(
    samples: &[Sample],
    gsdv: &DriverRun,
    dvipdfmx: &DriverRun,
    corpus: &Path,
    out: &Path,
    lines: &mut Vec<String>,
    dump: bool,
) -> bool {
    let (_, refs) = read_reference(&corpus.join("reference-dvipdfmx.jsonl"));
    let n = samples.len();
    let mut total = Counts::default();
    let (mut equal, mut unsupported_pics, mut unsupported_ops, mut marks) = (0, 0, 0, 0);
    let mut diffs = Vec::new();
    let mut problems = Vec::new();
    let mut unsupported_list = Vec::new();
    let mut results = String::new();
    for (k, s) in samples.iter().enumerate() {
        let reference = refs.iter().find(|(id, _)| *id == s.id).map(|(_, r)| r);
        let (Some(b), Some(reference)) = (&gsdv.boxes[k], reference) else {
            diffs.push(format!("{} no box or reference", s.id));
            continue;
        };
        let mut fonts = equiv::Fonts::default();
        let ours = equiv::ops_of(&items_of(b), &mut fonts);
        let res = Resources::collect(&dvipdfmx.page_boxes[k]);
        let mut tr = Translator::new(&res);
        let translated = tr.items(&reference.items);
        let theirs = equiv::ops_of(&translated, &mut fonts);
        total.add(&tr.counts);
        if dump {
            let dir = out.join("dump");
            std::fs::create_dir_all(&dir).expect("mkdir dump");
            for (side, ops) in [("gsdv", &ours), ("dvipdfmx", &theirs)] {
                let text = equiv::lines(ops).join("\n") + "\n";
                std::fs::write(dir.join(format!("{}.{side}.txt", s.id)), text).expect("dump");
            }
        }
        let (ours_cmp, n_marks) = equiv::without_marks(ours.clone());
        marks += n_marks;
        let diff = equiv::difference(&ours_cmp, &theirs);
        let cats = categories(&tr.counts);
        match &diff {
            None => equal += 1,
            Some(d) => diffs.push(format!(
                "{} [{}] ({}) {d}",
                s.id,
                s.category,
                cats.join(", ")
            )),
        }
        for p in &tr.problems {
            problems.push(format!("{} {p}", s.id));
        }
        let unsup = pgf::unsupported(&ours);
        if !unsup.is_empty() {
            unsupported_pics += 1;
            unsupported_ops += unsup.len();
            unsupported_list.push(format!("{} [{}] {}", s.id, s.category, unsup.join(" | ")));
        }
        let _ = writeln!(
            results,
            "{{\"id\":{},\"ops\":{},\"equal\":{},\"difference\":{},\"rewritten\":{},\"unsupported\":{}}}",
            json::quote(&s.id),
            equiv::lines(&ours).len(),
            diff.is_none(),
            diff.as_deref().map_or("null".to_string(), json::quote),
            json::quote(&cats.join(",")),
            unsup.len()
        );
    }
    std::fs::write(out.join("equivalence.jsonl"), results).expect("write equivalence");
    let gate = |b: bool| if b { "ok" } else { "FAIL" };
    lines.push(
        "== equivalence: pgf::parse(gsdv items) = pgf::parse(dvipdfmx reference items, translated)"
            .to_string(),
    );
    lines.push(format!(
        "pictures with equal instruction lists: {equal}/{n} [{}]",
        gate(equal == n)
    ));
    for d in &diffs {
        lines.push(format!("  {d}"));
    }
    lines.push(format!(
        "dvipdfmx constructs rewritten (corpus total): picture {}, text box {}, ExtGState {}, \
         pattern {}, shading {}, soft mask {}, transparency group {}; gsdv position marks \
         left out (no dvipdfmx special): {marks}",
        total.picture,
        total.text_box,
        total.ext_gstate,
        total.pattern,
        total.shading,
        total.soft_mask,
        total.group
    ));
    lines.push(format!(
        "unresolved dvipdfmx resources: {} [{}]",
        problems.len(),
        gate(problems.is_empty())
    ));
    for p in &problems {
        lines.push(format!("  {p}"));
    }
    lines.push(format!(
        "unsupported instructions (gsdv): {unsupported_ops} in {unsupported_pics}/{n} pictures [{}]",
        gate(unsupported_ops == 0)
    ));
    for u in &unsupported_list {
        lines.push(format!("  {u}"));
    }
    equal == n && problems.is_empty() && unsupported_ops == 0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let corpus = PathBuf::from(arg("--corpus").expect("--corpus DIR"));
    let tree = PathBuf::from(arg("--tree").expect("--tree DIR"));
    let out = PathBuf::from(arg("--out").expect("--out DIR"));
    let drivers: Vec<String> = arg("--driver")
        .unwrap_or_else(|| "gsdv,dvipdfmx,dvips".to_string())
        .split(',')
        .map(str::to_string)
        .collect();
    let only: Vec<String> = arg("--only")
        .map(|s| s.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    std::fs::create_dir_all(&out).expect("mkdir out");

    let mut samples: Vec<Sample> = read_jsonl(&corpus.join("corpus.jsonl"))
        .iter()
        .map(|v| Sample {
            id: str_of(v, "id").unwrap(),
            category: str_of(v, "category").unwrap(),
            tex: str_of(v, "tex").unwrap(),
        })
        .collect();
    if !only.is_empty() {
        samples.retain(|s| only.contains(&s.id));
    }

    let files = load_tree(&tree);
    let t = Instant::now();
    let fmt = build_format(&files, "latex.ltx").unwrap_or_else(|e| {
        eprintln!("in-memory format: {e}");
        std::process::exit(2)
    });
    let mut lines = vec![format!(
        "TikZ corpus: {} samples; format built in memory in {:.0} ms",
        samples.len(),
        t.elapsed().as_secs_f64() * 1e3
    )];
    let want = |d: &str| drivers.iter().any(|x| x == d);
    let mut ok = true;
    let mut runs: Vec<(&str, DriverRun)> = Vec::new();
    // dvipdfmx first: the gsdv equivalence needs its page boxes.
    for d in ["dvipdfmx", "dvips", "gsdv"] {
        if want(d) || (d == "dvipdfmx" && want("gsdv")) {
            let r = run_driver(
                d,
                &samples,
                &corpus,
                &fmt,
                &files,
                &out,
                &mut lines,
                d == "dvipdfmx" && want("gsdv"),
            );
            ok &= r.ok;
            runs.push((d, r));
        }
    }
    let run_of = |d: &str| runs.iter().find(|(x, _)| *x == d).map(|(_, r)| r);
    if let (Some(g), Some(p)) = (run_of("gsdv"), run_of("dvipdfmx")) {
        let dump = args.iter().any(|a| a == "--dump");
        ok &= equivalence(&samples, g, p, &corpus, &out, &mut lines, dump);
    }
    let summary = lines.join("\n") + "\n";
    print!("{summary}");
    std::fs::write(out.join("summary.txt"), summary).expect("write summary");
    std::process::exit(if ok { 0 } else { 1 });
}
