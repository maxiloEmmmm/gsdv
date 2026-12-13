//! The embedded TeX tree: LaTeX sources and `TeXfonts/*.tfm`, deflated
//! into one stream by `build.rs`, inflated once on first use.

use std::sync::{Arc, OnceLock};

use texmath::MemFiles;

include!(concat!(env!("OUT_DIR"), "/tex_meta.rs"));

/// The deflated archive (format: `build.rs`).
static ARCHIVE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tex.deflate"));

/// Bytes of the archive as embedded in the binary.
/// Example: `compressed_len()` -> about 0.75 MB.
pub fn compressed_len() -> usize {
    ARCHIVE.len()
}

/// The TeX tree keyed as TeX opens the files (`latex.ltx`,
/// `amsmath.sty`, `TeXfonts/cmr10.tfm`). The first call inflates the
/// archive (≈ 20 ms, release); later calls clone the map (the file bytes are
/// shared `Arc`s).
/// Example: `mem_files()["TeXfonts/cmr10.tfm"].len()` -> `1296`.
pub fn mem_files() -> MemFiles {
    /// The one inflated copy, owned here for the process's lifetime.
    static FILES: OnceLock<MemFiles> = OnceLock::new();
    FILES.get_or_init(|| unpack(ARCHIVE)).clone()
}

/// Inflates and splits the archive. The archive is built by this crate's
/// `build.rs`, so a malformed one is a build bug and panics.
/// Example: archive of `[("a.tex", b"x")]` -> `{"a.tex": b"x"}`.
fn unpack(archive: &[u8]) -> MemFiles {
    let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(archive, RAW_LEN)
        .expect("texbundle: embedded archive does not inflate");
    assert_eq!(raw.len(), RAW_LEN, "texbundle: archive length");
    let mut files = MemFiles::with_capacity(ENTRIES);
    let mut rest = raw.as_slice();
    // Reads `u32 LE length` then that many bytes. Example: `[1,0,0,0,b'x']` -> `b"x"`.
    let mut field = || {
        let (len, tail) = rest.split_at(4);
        let len = u32::from_le_bytes(len.try_into().unwrap()) as usize;
        let (bytes, tail) = tail.split_at(len);
        rest = tail;
        bytes
    };
    for _ in 0..ENTRIES {
        let key = String::from_utf8(field().to_vec()).expect("texbundle: key is UTF-8");
        let data: Arc<[u8]> = Arc::from(field());
        files.insert(key, data);
    }
    files
}

#[cfg(test)]
#[path = "archive_test.rs"]
mod archive_test;
