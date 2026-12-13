//! Helpers shared by the corpus examples of texmath, texbundle and
//! texpaint (each includes this file with `#[path]`): the disk TeX tree
//! as `MemFiles`, resident memory, result lines and JSON strings.

use std::path::Path;
use std::sync::Arc;

use texmath::{MathBox, MathError, MemFiles};

/// The TeX tree's files as TeX opens them: the top-level files (minus
/// run artifacts and formats) and `TeXfonts/*.tfm`.
/// Example: `tree/amsmath.sty` -> key `amsmath.sty`;
/// `tree/TeXfonts/cmr10.tfm` -> key `TeXfonts/cmr10.tfm`.
pub fn load_tree(tree: &Path) -> MemFiles {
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
pub fn rss_kib() -> Option<u64> {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// MiB between two `rss_kib` readings. Example: `(Some(1024), Some(3072))` -> `"2.0"`.
pub fn mib(a: Option<u64>, b: Option<u64>) -> String {
    match (a, b) {
        (Some(a), Some(b)) => format!("{:.1}", (b as f64 - a as f64) / 1024.0),
        _ => "?".to_string(),
    }
}

/// A one-line description of a typeset result.
/// Example: `Err(Error(d))` -> `"Error: Undefined control sequence"`.
pub fn describe(r: &Result<MathBox, MathError>) -> String {
    match r {
        Ok(b) => format!("Ok {} {} {}", b.width(), b.height(), b.depth()),
        Err(MathError::Incomplete(d)) => format!("Incomplete: {}", d.message),
        Err(MathError::Error(d)) => format!("Error: {}", d.message),
        Err(MathError::Fatal(d)) => format!("Fatal: {}", d.message),
    }
}

/// Reads a JSON Lines file (blank lines skipped). Example: two lines -> two values.
pub fn read_jsonl(path: &Path) -> Vec<serde_json::Value> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
        .collect()
}

/// `s` as a JSON string. Example: `quote("a\"b")` -> `"\"a\\\"b\""`.
pub fn quote(s: &str) -> String {
    serde_json::Value::from(s).to_string()
}
