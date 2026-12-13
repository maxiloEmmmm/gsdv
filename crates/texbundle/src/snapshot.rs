//! One call from nothing to a ready [`Snapshot`]: inflate the tree, build
//! the format, load it with texmath's default preamble ([`snapshot`]) or
//! with PGF/TikZ ([`tikz_snapshot`]).

use std::fmt;

use texmath::{DEFAULT_PREAMBLE, FormatError, Snapshot, SnapshotError, TIKZ_PREAMBLE};

use crate::archive::{mem_files, tikz_files};
use crate::format::shared_format;

/// Why the bundle could not produce a snapshot.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum BundleError {
    /// INITEX on `latex.ltx` dumped no format.
    Format(FormatError),
    /// The format did not load or the preamble failed.
    Snapshot(SnapshotError),
}

impl fmt::Display for BundleError {
    /// One line naming the stage. Example: `LaTeX format: no format dumped: …`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BundleError::Format(e) => write!(f, "LaTeX format: {e}"),
            BundleError::Snapshot(e) => write!(f, "LaTeX snapshot: {e}"),
        }
    }
}

impl std::error::Error for BundleError {}

/// The snapshot every formula engine starts from, built only from the
/// bundle: [`mem_files`], the process's one LaTeX format (INITEX on
/// the first call of this or [`tikz_snapshot`]), then
/// `Snapshot::new(fmt, files, DEFAULT_PREAMBLE)`. Takes ≈ 0.3 s (release)
/// with INITEX, ≈ 0.1 s without; call it once and share the result with
/// `Arc`.
/// Example: `Engine::new(Arc::new(snapshot()?)).typeset(r"\frac ab", Mode::Inline)` -> `Ok(..)`.
pub fn snapshot() -> Result<Snapshot, BundleError> {
    let fmt = shared_format().map_err(BundleError::Format)?;
    Snapshot::new(fmt, mem_files(), DEFAULT_PREAMBLE).map_err(BundleError::Snapshot)
}

/// The snapshot TikZ pictures start from, built only from the bundle:
/// the same format as [`snapshot`] (one per process; INITEX reads no pgf
/// file), then `Snapshot::new(fmt, tikz_files(), TIKZ_PREAMBLE)`
/// (PGF/TikZ with gsdv's driver, which texmath supplies, and 37
/// libraries). Takes ≈ 0.5 s (release) with INITEX, ≈ 0.2 s less after
/// [`snapshot`]; call it once and share the result with `Arc`. Typeset
/// pictures with `Mode::Text`.
/// Example: `Engine::new(Arc::new(tikz_snapshot()?)).typeset(r"\tikz\draw(0,0)--(1,1);", Mode::Text)` -> `Ok(..)`.
pub fn tikz_snapshot() -> Result<Snapshot, BundleError> {
    let fmt = shared_format().map_err(BundleError::Format)?;
    Snapshot::new(fmt, tikz_files(), TIKZ_PREAMBLE).map_err(BundleError::Snapshot)
}

#[cfg(test)]
#[path = "snapshot_test.rs"]
mod snapshot_test;
