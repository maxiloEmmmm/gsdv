//! The LaTeX format, built in memory from the bundle's files.

use std::sync::{Arc, OnceLock};

use texmath::{FormatError, MemFiles, build_format};

/// The format's source in the bundle (LaTeX2e kernel).
pub const FORMAT_SOURCE: &str = "latex.ltx";

/// Runs rtex's INITEX on `latex.ltx` with every input from `files`
/// (normally [`crate::mem_files`]) and returns the dumped `latex.fmt`.
/// Nothing touches the disk.
/// Example: `latex_format(&mem_files())` -> `Ok(fmt)` (≈ 7.5 MB) in ≈ 0.2 s (release).
pub fn latex_format(files: &MemFiles) -> Result<Arc<[u8]>, FormatError> {
    build_format(files, FORMAT_SOURCE)
}

/// The bundle's format: [`latex_format`] of [`crate::mem_files`], built
/// on the first call and kept for the process (≈ 7.5 MB), the one copy
/// that [`crate::snapshot`] and [`crate::tikz_snapshot`] share. A
/// concurrent caller waits for that build; a failure is kept too.
/// Example: `shared_format()` twice -> the same `Arc`, INITEX run once.
pub(crate) fn shared_format() -> Result<Arc<[u8]>, FormatError> {
    /// The built format (or why INITEX dumped none), owned here.
    static FORMAT: OnceLock<Result<Arc<[u8]>, FormatError>> = OnceLock::new();
    FORMAT
        .get_or_init(|| latex_format(&crate::mem_files()))
        .clone()
}
