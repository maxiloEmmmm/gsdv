//! Building a format in memory: rtex's INITEX in extended mode reads a
//! format source (`latex.ltx`) from the host's files and dumps the format
//! into memory (rtex's `OutputTarget::Memory`), as
//! `tests/e2e/third_party/rtex_latex_format.sh` does on disk with
//! `rtex '*latex.ltx'`. The bytes go to [`crate::Snapshot::new`].

use std::fmt;
use std::sync::Arc;

use rtex::globals::Globals;
use rtex::host::{ErrorRecord, FileSystem, MemFiles, OutputTarget, Terminal};
use rtex::prelude::*;

use crate::snapshot::install_hook_once;

/// Why no format was dumped.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FormatError {
    /// What TeX wrote on the terminal (its last lines say why).
    pub terminal: String,
    /// The errors it reported, oldest first (INITEX has no terminal to
    /// ask, so the first error ends the run, §71).
    pub errors: Vec<ErrorRecord>,
}

impl fmt::Display for FormatError {
    /// A one-line description: the first error, or the terminal's last line.
    /// Example: `no format dumped: I can't find file `latex.ltx'`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let why = match self.errors.first() {
            Some(r) => r.message.as_str(),
            None => self.terminal.trim().lines().last().unwrap_or(""),
        };
        write!(f, "no format dumped: {why}")
    }
}

impl std::error::Error for FormatError {}

/// Runs INITEX in extended mode on `source` (the first line is
/// `*source`, etex.web §1379) with every input from `files` (keyed as TeX
/// opens them: `latex.ltx`, `expl3-code.tex`, `TeXfonts/cmr10.tfm`, …)
/// and returns the format it dumps (§1302), e.g. `latex.fmt`. Nothing is
/// read from or written to disk; the terminal is the host's with no
/// lines, so the first error stops the run (as `</dev/null` does).
/// Example: `build_format(&files, "latex.ltx")` -> `Ok(fmt)` (7.5 MB) in
/// about 0.3 s (release).
pub fn build_format(files: &MemFiles, source: &str) -> Result<Arc<[u8]>, FormatError> {
    install_hook_once();
    let mut g = Globals::new();
    g.fs = FileSystem {
        shared: Arc::new(files.clone()), // `Arc`s of the file bytes, not the bytes
        local: MemFiles::new(),
        dir: None,
        output: OutputTarget::Memory,
    };
    g.terminal = Terminal::Host;
    g.record_errors = true;
    g.tex_main(Some(format!("*{source}").into_bytes()));
    // §1328: the format is `job_name.fmt`, the only `.fmt` written
    let fmt =
        g.fs.local
            .iter()
            .find(|(name, _)| name.ends_with(".fmt"))
            .map(|(_, d)| d.clone());
    match fmt {
        Some(d) if g.history <= WARNING_ISSUED => Ok(d),
        _ => Err(FormatError {
            terminal: match &g.term_out {
                AlphaFile::TermBuffer(b) => String::from_utf8_lossy(b).into_owned(),
                _ => String::new(),
            },
            errors: std::mem::take(&mut g.error_records),
        }),
    }
}
