use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::*;

/// The crate's asset directory.
fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
}

/// Every file below `dir` as `prefix` + relative path.
fn list(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let name = format!("{prefix}{}", p.file_name().unwrap().to_string_lossy());
        if p.is_dir() {
            list(&p, &format!("{name}/"), out);
        } else {
            out.push((name, p));
        }
    }
}

#[test]
fn mem_files_hold_every_tex_asset_byte_for_byte() {
    let files = mem_files();
    let mut on_disk = Vec::new();
    list(&assets().join("tex"), "", &mut on_disk);
    assert_eq!(files.len(), on_disk.len());
    for (key, path) in on_disk {
        assert_eq!(
            &*files[&key],
            std::fs::read(path).unwrap().as_slice(),
            "{key}"
        );
    }
    assert!(files.contains_key("latex.ltx"));
    assert!(files.contains_key("TeXfonts/cmr10.tfm"));
}

#[test]
fn tikz_files_add_every_pgf_asset_to_the_formula_tree() {
    let files = tikz_files();
    let formula = mem_files();
    let mut pgf = Vec::new();
    list(&assets().join("tikz"), "", &mut pgf);
    assert_eq!(files.len(), formula.len() + pgf.len());
    for (key, path) in pgf {
        assert!(!formula.contains_key(&key), "{key} only in the TikZ tree");
        assert_eq!(
            &*files[&key],
            std::fs::read(path).unwrap().as_slice(),
            "{key}"
        );
    }
    assert!(files.contains_key("tikz.sty") && files.contains_key("latex.ltx"));
}

#[test]
fn mem_files_share_bytes_between_calls() {
    let (a, b) = (mem_files(), mem_files());
    assert!(std::sync::Arc::ptr_eq(&a["latex.ltx"], &b["latex.ltx"]));
}

#[test]
fn manifest_lists_exactly_the_bundled_files() {
    let manifest = std::fs::read_to_string(assets().join("MANIFEST.tsv")).unwrap();
    let listed: BTreeSet<String> = manifest
        .lines()
        .filter(|l| !l.starts_with('#'))
        .skip(1) // header row
        .map(|l| l.split('\t').next().unwrap().to_string())
        .collect();
    let mut files = Vec::new();
    list(&assets().join("tex"), "tex/", &mut files);
    list(&assets().join("fonts"), "fonts/", &mut files);
    list(&assets().join("tikz"), "tikz/", &mut files);
    let bundled: BTreeSet<String> = files.into_iter().map(|(k, _)| k).collect();
    assert_eq!(listed, bundled);
    for l in manifest.lines().filter(|l| !l.starts_with('#')) {
        assert_eq!(l.split('\t').count(), 6, "{l}");
    }
}
