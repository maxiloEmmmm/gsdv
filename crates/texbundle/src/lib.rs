//! The TeX runtime shipped inside gsdv, so formulas and TikZ pictures
//! typeset without a TeX installation: exactly the LaTeX sources that
//! INITEX on `latex.ltx` and texmath's `DEFAULT_PREAMBLE` read, the TFMs
//! their font declarations can load, a Type 1 font for each TFM, and the
//! PGF/TikZ files that `TIKZ_PREAMBLE` opens. Every file is unmodified,
//! under its original name; `assets/MANIFEST.tsv` lists its package,
//! version, license, upstream and sha256, `THIRD_PARTY.md` sums up the
//! licenses.
//!
//! - [`mem_files`]: the tree as texmath's `MemFiles` (inflated once).
//! - [`latex_format`]: INITEX in memory → `latex.fmt` bytes.
//! - [`snapshot`]: the process's one format (built on first use, shared
//!   with [`tikz_snapshot`]), then `Snapshot::new` with `DEFAULT_PREAMBLE`.
//! - [`tikz_files`], [`tikz_snapshot`]: the same with PGF/TikZ and
//!   `TIKZ_PREAMBLE` (a separate archive and snapshot: formulas never pay
//!   for PGF).
//! - [`pfb`]: the Type 1 font of a TFM name.
//! - [`THIRD_PARTY`], [`LICENSES`]: the notices to show (gsdv: About →
//!   Open-source licenses).

mod archive;
mod fonts;
mod format;
mod notices;
mod snapshot;

pub use archive::{compressed_len, mem_files, tikz_compressed_len, tikz_files};
pub use fonts::{pfb, pfb_bytes};
pub use format::{FORMAT_SOURCE, latex_format};
pub use notices::{LICENSES, THIRD_PARTY};
pub use snapshot::{BundleError, snapshot, tikz_snapshot};
