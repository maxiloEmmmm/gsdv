//! What gsdv says in an agent's dialogue by itself (its first prompt, a clicked 待确认 item): the
//! text goes to a file and the dialogue shows one line naming it, so the user's screen stays
//! readable. The files are `<nmk dir>/say/<name>.md`; saying the same thing again replaces one.
use std::path::{Path, PathBuf};

/// Write `text` for the dialogue and return the line to send. Example: (/…/nmk/3f2a, "d155",
/// "这是待确认 d155：…") -> Ok("Read this first: /…/nmk/3f2a/say/d155.md"); a full disk -> Err.
pub async fn say(dir: &Path, name: &str, text: &str) -> std::io::Result<String> {
    let folder: PathBuf = dir.join("say");
    tokio::fs::create_dir_all(&folder).await?;
    let file = folder.join(format!("{name}.md"));
    tokio::fs::write(&file, text).await?;
    Ok(format!("Read this first: {}", file.display()))
}
