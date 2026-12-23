//! `ledger.json`: where the ledger lives and how it is read and written. The runtime marks
//! the ledger dirty and its writer calls [`save`]; nothing here runs on its own.
use super::Ledger;
use std::io;
use std::path::{Path, PathBuf};

/// File name of the ledger inside the workspace NMK dir.
pub const FILE: &str = "ledger.json";

/// The ledger file of a workspace, following `GSDV_STORE_PATH`, e.g. /ws ->
/// ~/.gsdv/nmk/<hash>/ledger.json; None without a home directory.
pub fn path(workspace: &Path) -> Option<PathBuf> {
    crate::nmk_worktree::workspace_dir(workspace).map(|dir| dir.join(FILE))
}

/// Kinds of questions only an older gsdv asked (a main dialogue asks in its conversation now);
/// they are dropped when a ledger is read.
const DROPPED_KINDS: [&str; 2] = ["proposal", "confirm_stop_m"];

/// Parse a ledger and make sure Main is there. Example: "{}" -> an empty ledger with NS "main"; one
/// with a pending proposal d3 as Main's focus -> neither d3 nor the focus.
pub fn parse(text: &str) -> serde_json::Result<Ledger> {
    let mut json: serde_json::Value = serde_json::from_str(text)?;
    if let Some(questions) = json
        .get_mut("questions")
        .and_then(|all| all.as_object_mut())
    {
        questions.retain(|_, question| {
            let kind = question["kind"]["kind"].as_str();
            kind.is_none_or(|kind| !DROPPED_KINDS.contains(&kind))
        });
    }
    let mut ledger: Ledger = serde_json::from_value(json)?;
    for ns in ledger.ns.values_mut() {
        ns.focus
            .take_if(|focus| !ledger.questions.contains_key(focus));
    }
    ledger.ensure_main();
    Ok(ledger)
}

/// Read a ledger file; a missing one is an empty ledger with Main. Example: no file ->
/// Ok(Ledger::default()); broken JSON -> Err(InvalidData), so a bad file is never overwritten
/// by an empty ledger without the caller deciding.
pub fn load(path: &Path) -> io::Result<Ledger> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Ledger::default()),
        Err(error) => Err(error),
    }
}

/// Write a ledger atomically (temporary file, then rename), creating its directory. Example:
/// (path, ledger) -> the file holds either the old or the complete new ledger.
pub fn save(path: &Path, ledger: &Ledger) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(ledger).map_err(io::Error::other)?;
    crate::data::write_file_atomic(path, json)
}
