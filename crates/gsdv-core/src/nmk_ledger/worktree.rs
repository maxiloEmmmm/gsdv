//! The worktree of a change: one per change, one branch, created by gsdv (copy-on-write)
//! and returned or rebuilt idempotently when a K asks for it.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One change's checkout, keyed by change ID in [`super::Ledger::worktrees`], e.g. c34 ->
/// {repo: "", path: <nmk dir>/worktrees/c34, cwd: same, seeded: true}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    /// Repository relative to the workspace ("" = the workspace's own), e.g. "svc/a".
    #[serde(default)]
    pub repo: PathBuf,
    /// Root of the checkout, e.g. ~/.gsdv/nmk/<ws>/worktrees/c34.
    pub path: PathBuf,
    /// The workspace's place inside it, where the K works, e.g. <path>/svc/a.
    pub cwd: PathBuf,
    /// Its untracked seed files (build caches, local config) were copied in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub seeded: bool,
}

impl Worktree {
    /// Where a change's worktree lives in the workspace NMK dir, e.g. (<dir>, "c34") ->
    /// <dir>/worktrees/c34.
    pub fn path_for(nmk_dir: &Path, change: &str) -> PathBuf {
        nmk_dir.join("worktrees").join(change)
    }
}
