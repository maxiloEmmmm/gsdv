//! Texts gsdv hands an agent (launch instructions, multi-line NMK digests) travel as files
//! under `/tmp/gsdv/<workspace-hash>/`, so the agent's terminal shows one short line and a
//! launch argument stays far below its size cap (Linux: 128 KiB). This module is the only
//! owner of that directory: it writes the files, words the lines that point at them, and
//! deletes files older than a day.
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Root of every workspace's agent files. The literal path is what agents see.
const ROOT: &str = "/tmp/gsdv/";
/// Suffix of every agent file; only these are swept.
const SUFFIX: &str = ".agent.md";
/// Age after which a file is deleted (an agent reads its file right away).
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// Directory of `workspace`'s agent files. Example: /ws -> /tmp/gsdv/3f2a0c…
fn dir(workspace: &Path) -> PathBuf {
    Path::new(ROOT).join(crate::nmk_worktree::workspace_hash(workspace))
}

/// Write `text` to a new owner-only file and return its path; sweeps old files first.
/// Example: (/ws, "[NMK digest for m1 · 2 events]\n…") -> /tmp/gsdv/3f2a…/9c1e….agent.md.
pub fn write(workspace: &Path, text: &str) -> std::io::Result<PathBuf> {
    sweep(workspace);
    let dir = dir(workspace);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{:032x}{SUFFIX}", rand::random::<u128>()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&path)?.write_all(text.as_bytes())?;
    Ok(path)
}

/// Delete `workspace`'s agent files whose mtime is more than 24 hours old; errors are
/// ignored (a missing directory means nothing to sweep). Example: a 25 h old file -> gone.
pub fn sweep(workspace: &Path) {
    let Ok(entries) = std::fs::read_dir(dir(workspace)) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().ends_with(SUFFIX) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| now.duration_since(modified).unwrap_or_default() > MAX_AGE);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The line delivered instead of a multi-line message.
/// Example: /tmp/gsdv/3f2a…/9c1e….agent.md -> "消息在 /tmp/gsdv/3f2a…/9c1e….agent.md".
pub fn message_line(path: &Path) -> String {
    format!("消息在 {}", path.display())
}

/// The line a launch carries instead of gsdv's instructions.
/// Example: /tmp/gsdv/3f2a…/1b7d….agent.md -> "说明在 /tmp/gsdv/3f2a…/1b7d….agent.md，先读完再做".
pub fn launch_line(path: &Path) -> String {
    format!("说明在 {}，先读完再做", path.display())
}

/// Whether `text` is one line naming an agent file, i.e. something gsdv sent, not typed.
/// Example: "消息在 /tmp/gsdv/3f2a…/9c1e….agent.md" -> true; "看看 /tmp" -> false.
pub fn names_file(text: &str) -> bool {
    !text.contains('\n')
        && text
            .find(ROOT)
            .is_some_and(|start| text[start..].contains(SUFFIX))
}
