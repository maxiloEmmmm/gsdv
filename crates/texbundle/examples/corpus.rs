//! texmath's corpus acceptance with every input from texbundle alone (no
//! disk tree; driven by `tests/e2e/third_party/texbundle_corpus.sh`), plus
//! the bundle's own checks:
//!
//! - first-use latency: inflating the tree ([`texbundle::mem_files`]), then
//!   [`texbundle::snapshot`] (INITEX in memory + snapshot), each timed;
//! - the acceptance run of `texmath/examples/corpus/accept.rs` (sizes,
//!   reuse = fresh, classification, fatal reset, interrupt, memory) on the
//!   bundle's files, without a disk format to compare;
//! - every font a glyph of the corpus uses has a Type 1 font
//!   ([`texbundle::pfb`]), and so does every TFM of the bundle;
//! - sizes: the deflated tree and the Type 1 fonts embedded.
//!
//! Usage: `corpus --corpus DIR --out DIR` -> summary, exit status 0 when
//! accepted.
//! Example: `corpus --corpus ~/.cache/gsdv-work/tex-ref/corpus --out /tmp/texbundle`.

#[path = "../../texmath/examples/corpus/accept.rs"]
mod accept;
#[allow(dead_code)]
#[path = "../../texmath/examples/common/support.rs"]
mod support;

use std::path::PathBuf;
use std::time::Instant;

/// Runs the checks, prints the summary and exits with 0 when accepted.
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
    let (corpus, out) = (arg("--corpus"), arg("--out"));

    // First use, as the GUI meets it: inflate, then format + snapshot.
    let t = Instant::now();
    let files = texbundle::mem_files();
    let inflate_ms = t.elapsed().as_secs_f64() * 1e3;
    let t = Instant::now();
    let snapshot = texbundle::snapshot();
    let snapshot_ms = t.elapsed().as_secs_f64() * 1e3;
    if let Err(e) = &snapshot {
        eprintln!("texbundle::snapshot: {e}");
        std::process::exit(2);
    }
    drop(snapshot);

    let tfms: Vec<String> = files
        .keys()
        .filter_map(|k| k.strip_prefix("TeXfonts/")?.strip_suffix(".tfm"))
        .map(str::to_string)
        .collect();
    let raw: usize = files.values().map(|d| d.len()).sum();
    let report = accept::run(accept::Setup {
        corpus,
        out,
        only: Vec::new(),
        files,
        disk_fmt: None,
    });

    let mut lines = report.lines;
    lines.push(String::new());
    let font_missing: Vec<&String> = report
        .glyph_fonts
        .iter()
        .filter(|f| texbundle::pfb(f).is_none())
        .collect();
    lines.push(format!(
        "glyph fonts of the corpus with a pfb : {}/{} (missing: {:?})",
        report.glyph_fonts.len() - font_missing.len(),
        report.glyph_fonts.len(),
        font_missing
    ));
    let mut tfm_missing: Vec<&String> = tfms
        .iter()
        .filter(|f| texbundle::pfb(f).is_none())
        .collect();
    tfm_missing.sort();
    lines.push(format!(
        "bundle TFMs with a pfb               : {}/{} (missing: {:?})",
        tfms.len() - tfm_missing.len(),
        tfms.len(),
        tfm_missing
    ));
    lines.push(format!(
        "embedded: tree {} bytes deflated ({} files, {} bytes inflated), pfb {} bytes",
        texbundle::compressed_len(),
        texbundle::mem_files().len(),
        raw,
        texbundle::pfb_bytes()
    ));
    lines.push(format!(
        "first use: inflate {inflate_ms:.1} ms + format and snapshot {snapshot_ms:.1} ms = {:.1} ms",
        inflate_ms + snapshot_ms
    ));
    print!("{}", lines.join("\n") + "\n");
    let accepted = report.accepted && font_missing.is_empty() && tfm_missing.is_empty();
    std::process::exit(if accepted { 0 } else { 1 });
}
