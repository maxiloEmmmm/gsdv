//! The path of the running gsdv executable, read once at startup: a build that replaces the
//! file later keeps this path valid for agents started afterwards (`GSDV_BIN`, hooks), where
//! Linux would report `… (deleted)` for the replaced file.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The executable gsdv was started from, resolved on first use (gsdv calls it at startup).
/// Example: started as /w/target/release/gsdv, rebuilt since -> Some("/w/target/release/gsdv").
pub fn path() -> Option<&'static Path> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| std::env::current_exe().ok().map(undeleted))
        .as_deref()
}

/// The path without the ` (deleted)` mark Linux appends once the file was replaced.
/// Example: "/w/gsdv (deleted)" -> "/w/gsdv"; "/w/gsdv" -> "/w/gsdv".
fn undeleted(path: PathBuf) -> PathBuf {
    match path
        .to_str()
        .and_then(|text| text.strip_suffix(" (deleted)"))
    {
        Some(text) => PathBuf::from(text),
        None => path,
    }
}
