//! Expiry of verification evidence (`<nmk dir>/evidence/<change>/…`): a change that landed or
//! was cancelled more than [`KEEP_MS`] ago loses its folder. Its evidence was all taken before
//! it closed, so it is at least as old. Open changes and folders the ledger does not know stay.
use crate::nmk_ledger::Ledger;
use std::collections::BTreeSet;
use std::path::Path;

/// How long evidence outlives its change: 7 days, as long as the change's archive tag.
const KEEP_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// Changes whose evidence has expired at `now` (Unix ms). Example: c1 landed 8 days ago, c2
/// cancelled yesterday, c3 open -> {"c1"}.
pub fn expired(ledger: &Ledger, now: u64) -> BTreeSet<String> {
    ledger
        .changes
        .iter()
        .filter(|(_, change)| {
            change
                .landed_at
                .or(change.cancelled.as_ref().map(|cancel| cancel.at))
                .is_some_and(|closed| closed.saturating_add(KEEP_MS) <= now)
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// Delete the evidence folders of `expired` under the workspace's NMK dir and return the changes
/// whose folder went. Only a real folder that resolves to `<dir>/evidence/<change>` is deleted:
/// a symlink there, or `evidence` itself being one, stays with what it points to. Example:
/// (dir, {"c1"}) -> ["c1"], evidence/c1 gone; evidence/c1 -> /home/u/docs is a symlink -> [].
pub async fn sweep(dir: &Path, expired: &BTreeSet<String>) -> Vec<String> {
    let root = dir.join("evidence");
    // The store itself may be reached through a symlink; from its real place on, none is allowed.
    let Ok(real) = tokio::fs::canonicalize(dir).await else {
        return Vec::new();
    };
    let real = real.join("evidence");
    if tokio::fs::canonicalize(&root).await.ok().as_ref() != Some(&real) {
        return Vec::new();
    }
    let Ok(mut entries) = tokio::fs::read_dir(&real).await else {
        return Vec::new();
    };
    let mut gone = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        // The entry's own type, not its target's: a symlink is not a folder here.
        let folder = entry.file_type().await.is_ok_and(|kind| kind.is_dir());
        if !folder || !expired.contains(&name) {
            continue;
        }
        let path = real.join(&name);
        if tokio::fs::canonicalize(&path).await.ok().as_ref() != Some(&path) {
            continue;
        }
        // Symlinks inside the folder are removed themselves, never followed.
        match tokio::fs::remove_dir_all(&path).await {
            Ok(()) => gone.push(name),
            Err(error) => log::warn!("NMK could not expire the evidence of {name}: {error}"),
        }
    }
    gone.sort();
    gone
}
