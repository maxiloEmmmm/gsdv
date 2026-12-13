//! The embedded TeX trees, each deflated into one stream by `build.rs` and
//! inflated once on first use: LaTeX sources and `TeXfonts/*.tfm`
//! ([`mem_files`]), and PGF/TikZ's files on top of them ([`tikz_files`]).

use std::sync::{Arc, OnceLock};

use texmath::MemFiles;

include!(concat!(env!("OUT_DIR"), "/tex_meta.rs"));
include!(concat!(env!("OUT_DIR"), "/tikz_meta.rs"));

/// The deflated archive (format: `build.rs`).
static ARCHIVE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tex.deflate"));

/// The deflated PGF/TikZ archive (same format).
static TIKZ_ARCHIVE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tikz.deflate"));

/// Bytes of the archive as embedded in the binary.
/// Example: `compressed_len()` -> about 0.75 MB.
pub fn compressed_len() -> usize {
    ARCHIVE.len()
}

/// Bytes of the PGF/TikZ archive as embedded in the binary.
/// Example: `tikz_compressed_len()` -> about 0.5 MB.
pub fn tikz_compressed_len() -> usize {
    TIKZ_ARCHIVE.len()
}

/// The TeX tree keyed as TeX opens the files (`latex.ltx`,
/// `amsmath.sty`, `TeXfonts/cmr10.tfm`). The first call inflates the
/// archive (≈ 20 ms, release); later calls clone the map (the file bytes are
/// shared `Arc`s).
/// Example: `mem_files()["TeXfonts/cmr10.tfm"].len()` -> `1296`.
pub fn mem_files() -> MemFiles {
    /// The one inflated copy, owned here for the process's lifetime.
    static FILES: OnceLock<MemFiles> = OnceLock::new();
    FILES
        .get_or_init(|| unpack(ARCHIVE, RAW_LEN, ENTRIES))
        .clone()
}

/// [`mem_files`] plus PGF/TikZ's files under the names TeX opens
/// (`tikz.sty`, `pgfcore.code.tex`, `tikzlibrarycalc.code.tex`): the input
/// of the TikZ snapshot. The first call inflates the PGF archive
/// (≈ 10 ms, release); the formula tree is shared with [`mem_files`].
/// Example: `tikz_files().contains_key("tikz.sty")` -> `true`.
pub fn tikz_files() -> MemFiles {
    /// PGF's inflated files, owned here for the process's lifetime.
    static PGF: OnceLock<MemFiles> = OnceLock::new();
    let mut files = mem_files();
    let pgf = PGF.get_or_init(|| unpack(TIKZ_ARCHIVE, TIKZ_RAW_LEN, TIKZ_ENTRIES));
    files.extend(pgf.iter().map(|(key, data)| (key.clone(), data.clone())));
    files
}

/// Inflates and splits an archive of `raw_len` bytes and `entries`
/// files. The archive is built by this crate's `build.rs`, so a malformed
/// one is a build bug and panics.
/// Example: archive of `[("a.tex", b"x")]`, 18, 1 -> `{"a.tex": b"x"}`.
fn unpack(archive: &[u8], raw_len: usize, entries: usize) -> MemFiles {
    let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(archive, raw_len)
        .expect("texbundle: embedded archive does not inflate");
    assert_eq!(raw.len(), raw_len, "texbundle: archive length");
    let mut files = MemFiles::with_capacity(entries);
    let mut rest = raw.as_slice();
    // Reads `u32 LE length` then that many bytes. Example: `[1,0,0,0,b'x']` -> `b"x"`.
    let mut field = || {
        let (len, tail) = rest.split_at(4);
        let len = u32::from_le_bytes(len.try_into().unwrap()) as usize;
        let (bytes, tail) = tail.split_at(len);
        rest = tail;
        bytes
    };
    for _ in 0..entries {
        let key = String::from_utf8(field().to_vec()).expect("texbundle: key is UTF-8");
        let data: Arc<[u8]> = Arc::from(field());
        files.insert(key, data);
    }
    files
}

#[cfg(test)]
#[path = "archive_test.rs"]
mod archive_test;
