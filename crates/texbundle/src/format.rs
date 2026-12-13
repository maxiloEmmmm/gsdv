//! The LaTeX format, built in memory from the bundle's files.

use std::sync::Arc;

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
