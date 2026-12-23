//! What gsdv says in an agent's dialogue by itself (its first prompt, a clicked 待确认 item): the
//! text goes to a file and the dialogue shows one line naming it, so the user's screen stays
//! readable. The files are `<nmk dir>/say/<name>.md`; saying the same thing again replaces one, and
//! gsdv deletes them after [`KEEP`]; no agent has to.
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a file stays after it was last written: 7 days, as long as verification evidence.
const KEEP: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Write `text` for the dialogue and return the line to send. Example: (/…/nmk/3f2a, "d155",
/// "这是待确认 d155：…") -> Ok("Read this first: /…/nmk/3f2a/say/d155.md"); a full disk -> Err.
pub async fn say(dir: &Path, name: &str, text: &str) -> std::io::Result<String> {
    let folder: PathBuf = dir.join("say");
    tokio::fs::create_dir_all(&folder).await?;
    let file = folder.join(format!("{name}.md"));
    tokio::fs::write(&file, text).await?;
    Ok(format!("Read this first: {}", file.display()))
}

/// Delete the files not written for [`KEEP`] under the workspace's NMK dir. Example: d155.md of 8
/// days ago and m1-start.md of today -> d155.md goes; no `say` folder -> nothing.
pub async fn sweep(dir: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(dir.join("say")).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        // Of the entry itself: a symlink or a folder is not one of ours.
        let Ok(meta) = entry.metadata().await else {
            continue;
        };
        let old = meta
            .modified()
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > KEEP));
        if meta.is_file() && old {
            let _ = tokio::fs::remove_file(entry.path()).await;
        }
    }
}
