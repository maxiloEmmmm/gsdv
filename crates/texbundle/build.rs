//! Packs the checked-in assets for embedding:
//!
//! - `assets/tex/**` (LaTeX sources and `TeXfonts/*.tfm`) becomes one raw
//!   deflate stream `OUT_DIR/tex.deflate`: entries sorted by key, each
//!   `u32 LE key length, key, u32 LE data length, data`. The key is the
//!   path below `assets/tex/` with `/`, as TeX opens the file
//!   (`amsmath.sty`, `TeXfonts/cmr10.tfm`). `OUT_DIR/tex_meta.rs` holds the
//!   raw length and the entry count.
//! - `assets/fonts/*.pfb` stay uncompressed: `OUT_DIR/pfb_table.rs` is a
//!   table `(stem, include_bytes!(..))` sorted by stem.
//!
//! The output depends only on the files' names and bytes (sorted walk,
//! fixed deflate level), so builds are reproducible.

use std::fs;
use std::path::{Path, PathBuf};

/// Deflate level for the TeX tree: 6 compresses the tree within 0.5% of
/// level 10 (745 vs 742 KB) in less than half the build-script time.
const LEVEL: u8 = 6;

/// Every regular file below `dir`, recursively, as (key, path), sorted by
/// key; dot files are skipped. Example: `assets/tex` -> `[("TeXfonts/cmr10.tfm", ..), ("amsmath.sty", ..)]`.
fn walk(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((d, prefix)) = stack.pop() {
        for e in fs::read_dir(&d).unwrap_or_else(|e| panic!("{}: {e}", d.display())) {
            let p = e.expect("dir entry").path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let key = format!("{prefix}{name}");
            if p.is_dir() {
                stack.push((p, format!("{key}/")));
            } else {
                out.push((key, p));
            }
        }
    }
    out.sort();
    out
}

/// Builds the TeX archive and its metadata in `out`.
/// Example: 161 files, 4.3 MB -> `tex.deflate` (≈ 0.75 MB), `tex_meta.rs`.
fn pack_tex(root: &Path, out: &Path) {
    let files = walk(&root.join("assets/tex"));
    let mut raw = Vec::new();
    for (key, path) in &files {
        let data = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        raw.extend_from_slice(&(key.len() as u32).to_le_bytes());
        raw.extend_from_slice(key.as_bytes());
        raw.extend_from_slice(&(data.len() as u32).to_le_bytes());
        raw.extend_from_slice(&data);
    }
    let packed = miniz_oxide::deflate::compress_to_vec(&raw, LEVEL);
    fs::write(out.join("tex.deflate"), &packed).expect("write tex.deflate");
    let meta = format!(
        "/// Bytes of the inflated archive.\npub(crate) const RAW_LEN: usize = {};\n\
         /// Number of entries.\npub(crate) const ENTRIES: usize = {};\n",
        raw.len(),
        files.len()
    );
    fs::write(out.join("tex_meta.rs"), meta).expect("write tex_meta.rs");
}

/// Writes the Type 1 font table to `out/pfb_table.rs`.
/// Example: `assets/fonts/cmr10.pfb` -> `("cmr10", include_bytes!("…/cmr10.pfb")),`.
fn pack_fonts(root: &Path, out: &Path) {
    let mut table = String::from(
        "/// `(stem, pfb bytes)`, sorted by stem.\npub(crate) static PFB: &[(&str, &[u8])] = &[\n",
    );
    let mut fonts: Vec<(String, PathBuf)> = walk(&root.join("assets/fonts"))
        .into_iter()
        .filter_map(|(key, path)| Some((key.strip_suffix(".pfb")?.to_string(), path)))
        .collect();
    fonts.sort(); // by stem: `fonts::pfb` searches it binary
    for (stem, path) in fonts {
        assert!(!stem.contains('/'), "fonts are flat: {stem}");
        table.push_str(&format!(
            "    ({stem:?}, include_bytes!({:?})),\n",
            path.display().to_string()
        ));
    }
    table.push_str("];\n");
    fs::write(out.join("pfb_table.rs"), table).expect("write pfb_table.rs");
}

/// Entry point: packs both asset kinds into `OUT_DIR`.
/// Example: `cargo build -p texbundle` -> `OUT_DIR/{tex.deflate,tex_meta.rs,pfb_table.rs}`.
fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    // A directory makes cargo rescan every file below it.
    println!("cargo::rerun-if-changed=assets/tex");
    println!("cargo::rerun-if-changed=assets/fonts");
    pack_tex(&root, &out);
    pack_fonts(&root, &out);
}
