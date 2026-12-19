//! What gsdv tells an agent at launch (an NMK role prompt, a continue note) travels as a
//! file, not as a launch argument: one argument is capped (Linux: 128 KiB) and an N's prompt
//! grows with the documents it owns. The launch carries one line pointing at the file; the
//! agent reads it and must delete it.
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// Write `prompt` for `agent` of `workspace` to `<store>/nmk/<hash>/prompts/<agent>.md`
/// (owner-only, replaced on every launch) and return the line the launch passes instead.
/// Example: (/ws, "n-ws", "Your gsdv NMK role is n…") -> "[gsdv] gsdv 给你的说明在
/// ~/.gsdv/nmk/3f2a…/prompts/n-ws.md：…读完必须删除这个文件。".
pub fn pointer(workspace: &Path, agent: &str, prompt: &str) -> std::io::Result<String> {
    let path = path(workspace, agent)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&path)?.write_all(prompt.as_bytes())?;
    Ok(format!(
        "[gsdv] gsdv 给你的说明在 {}：先完整读完它再做任何事，照它执行；读完必须删除这个文件。",
        path.display()
    ))
}

/// Where `agent`'s prompt file goes. Example: (/ws, "k1") -> <store>/nmk/<hash>/prompts/k1.md.
fn path(workspace: &Path, agent: &str) -> std::io::Result<PathBuf> {
    let dir = crate::nmk_worktree::workspace_dir(workspace)
        .ok_or_else(|| std::io::Error::other("no gsdv store directory"))?;
    Ok(dir.join("prompts").join(format!("{agent}.md")))
}
