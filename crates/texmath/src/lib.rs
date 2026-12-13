//! Formula typesetting sessions on rtex and real LaTeX: give a formula's
//! LaTeX source, get the exact box tree TeX builds, or an error that says
//! whether the input is unfinished (streaming), wrong, or fatal.
//!
//! - [`Snapshot`]: the LaTeX format loaded once, the preamble read and the
//!   document begun; read-only, shared by every engine.
//! - [`Engine`]: one document. Formulas are set one after the other in
//!   the same document ([`Engine::typeset`]); [`Engine::begin_document`]
//!   and fatal errors restore the snapshot.
//! - [`MathBox`]: the box tree with positions in sp; [`MathBox::draw_list`]
//!   flattens it into glyphs and rules.
//! - [`MathError`]: `Incomplete`, `Error` or `Fatal`, with TeX's message,
//!   help and the position in the source.
//! - [`build_format`]: INITEX in memory, dumping the format (`latex.fmt`)
//!   that a snapshot loads, without touching the disk.
//! - [`pgf`]: gsdv's PGF system driver and the parser of a TikZ picture's
//!   specials into drawing instructions.
//! - [`color_special`]: the dvips colour specials (`color push …`,
//!   `color pop`) of formulas and pictures, one parser for both.
//!
//! See `README.md` for the lifecycle, memory use and the rules.

mod classify;
mod draw;
mod dvips_color;
mod engine;
mod extract;
mod format;
mod mathbox;
pub mod pgf;
mod placement;
mod snapshot;
mod source;

pub use classify::{
    Diagnostic, INCOMPLETE, IncompleteRule, LONE_ESCAPE, MathError, OPEN_CONTROL_WORD, OPEN_GROUP,
    incomplete_reason,
};
pub use draw::DrawItem;
pub use dvips_color::{ColorSpecial, color_special};
pub use engine::{Engine, INTERRUPTED};
pub use format::{FormatError, build_format};
pub use mathbox::{Font, LeaderContent, LeaderKind, Leaders, MathBox, Node, NodeKind, OtherKind};
pub use placement::Mode;
pub use rtex::host::MemFiles;
pub use snapshot::{DEFAULT_PREAMBLE, Snapshot, SnapshotError, TIKZ_PREAMBLE};

/// Compile-time check of the threading contract: one snapshot is shared
/// by engines on several threads, each engine is moved to one thread.
const _: fn() = || {
    /// Requires `Send + Sync`. Example: `shared::<Snapshot>()`.
    fn shared<T: Send + Sync>() {}
    /// Requires `Send`. Example: `movable::<Engine>()`.
    fn movable<T: Send>() {}
    shared::<Snapshot>();
    movable::<Engine>();
};
