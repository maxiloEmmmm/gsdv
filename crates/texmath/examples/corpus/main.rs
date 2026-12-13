//! Acceptance run of texmath on the formula corpus (driven by
//! `tests/e2e/third_party/texmath_corpus.sh`); the run itself is
//! `accept.rs`.
//!
//! Usage: `corpus --corpus DIR --tree DIR --out DIR [--only ID,ID]`
//! - `--corpus`: `corpus.jsonl` and `reference.jsonl` (XeTeX reference);
//! - `--tree`: the LaTeX tree of `rtex_latex_format.sh` with `latex.fmt`;
//!   its files and `TeXfonts/*.tfm` are loaded into memory, the format is
//!   built from them in memory (`build_format`) and compared with the
//!   tree's disk-built `latex.fmt`, sample by sample;
//! - `--out`: `summary.txt` and `results.jsonl` are written here.
//!
//! Example: `corpus --corpus ~/.cache/gsdv-work/tex-ref/corpus --tree
//! latex-run/tree --out latex-run/texmath` -> summary, exit status 0 when
//! accepted.

mod accept;
mod json;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use texmath::MemFiles;

/// The TeX tree's files as TeX opens them: the top-level files (minus
/// run artifacts and the format) and `TeXfonts/*.tfm`.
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
                let data = std::fs::read(&p).expect("read");
                files.insert(format!("{prefix}{name}"), Arc::from(data));
            }
        }
    };
    add(tree, "");
    add(&tree.join("TeXfonts"), "TeXfonts/");
    files
}

/// Loads the tree and its disk-built format, runs the acceptance, prints
/// the summary and exits with 0 when accepted.
/// Example: `corpus --corpus C --tree T --out O` -> `O/summary.txt`, status 0.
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
    let only: Vec<String> = arg("--only")
        .map(|s| s.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    let files = load_tree(&tree);
    let disk_fmt: Arc<[u8]> = Arc::from(std::fs::read(tree.join("latex.fmt")).expect("latex.fmt"));
    let report = accept::run(accept::Setup {
        corpus,
        out,
        only,
        files,
        disk_fmt: Some(disk_fmt),
    });
    print!("{}", report.lines.join("\n") + "\n");
    // The fonts a renderer must draw for the corpus.
    let fonts: Vec<&str> = report.glyph_fonts.iter().map(String::as_str).collect();
    println!("glyph fonts ({}): {}", fonts.len(), fonts.join(" "));
    std::process::exit(if report.accepted { 0 } else { 1 });
}
