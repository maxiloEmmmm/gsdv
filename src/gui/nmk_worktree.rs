//! Where NMK keeps a workspace's state on disk and the parts of a K's private worktree that
//! are not git: its build cache (seeded from the shared `target/`), `TMPDIR` and removal.
//! Which branch a tree holds is `nmk_branch`.
pub(crate) use super::nmk_git::git;
use anyhow::Result;
use std::path::{Path, PathBuf};
use tokio::process::Command;

/// Durable per-workspace directory, e.g. /ws -> ~/.gsdv/nmk/3f2a…; follows `GSDV_STORE_PATH`.
pub(crate) fn workspace_dir(workspace: &Path) -> Option<PathBuf> {
    let root = match std::env::var_os("GSDV_STORE_PATH") {
        Some(store) => Path::new(&store).parent()?.join("nmk"),
        None => crate::home::home_dir()?.join(".gsdv").join("nmk"),
    };
    Some(root.join(workspace_hash(workspace)))
}

/// Stable short name of a workspace path, e.g. /ws -> "3f2a0c…" (16 hex digits).
pub(crate) fn workspace_hash(workspace: &Path) -> String {
    let hash = xxhash_rust::xxh3::xxh3_64(workspace.as_os_str().as_encoded_bytes());
    format!("{hash:016x}")
}

/// Private temporary directory of a worker, e.g. k2 -> <dir>/tmp/k2 (exported as TMPDIR).
pub(crate) fn tmp_dir(dir: &Path, worker: &str) -> PathBuf {
    dir.join("tmp").join(worker)
}

/// Maximum live worktrees per workspace, e.g. `GSDV_NMK_MAX_WORKTREES=3` -> 3 (default 6).
pub(crate) fn max_worktrees() -> usize {
    std::env::var("GSDV_NMK_MAX_WORKTREES")
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .filter(|max| *max > 0)
        .unwrap_or(6)
}


/// Top of the repository holding `workspace`, e.g. /ws/app -> Some(/ws); a plain folder -> None.
pub(crate) async fn repo_root(workspace: &Path) -> Option<PathBuf> {
    git(workspace, &["rev-parse", "--show-toplevel"], &[])
        .await
        .ok()
        .map(PathBuf::from)
}

/// Delete a worker's worktree, build cache and TMPDIR, e.g. after parking k4. Unfinished work
/// is committed as wip on the change's branch first, so it survives the removal.
pub(crate) async fn remove(repo: &Path, dir: &Path, worker: &str) -> Result<()> {
    let path = dir.join("worktrees").join(worker);
    if path.join(".git").exists()
        && let Err(error) = super::nmk_branch::wip(&path).await
    {
        log::warn!("NMK could not keep {worker}'s unfinished work: {error:#}");
    }
    let _ops = super::nmk_branch::lock_trees().await;
    if path.exists() {
        let target = path.to_string_lossy().into_owned();
        let _ = git(repo, &["worktree", "remove", "--force", &target], &[]).await;
        let _ = tokio::fs::remove_dir_all(&path).await;
    }
    let _ = tokio::fs::remove_dir_all(dir.join("build").join(worker)).await;
    let _ = tokio::fs::remove_dir_all(tmp_dir(dir, worker)).await;
    let _ = git(repo, &["worktree", "prune"], &[]).await;
    Ok(())
}


/// What seeding a build cache did, e.g. cloned ["debug", "x86_64-apple-ios"], skipped a mount.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SeedReport {
    /// Top-level entries of target/ cloned fully or in part, e.g. "x86_64-apple-darwin".
    pub cloned: Vec<String>,
    /// Paths left out with the reason, e.g. "debug/examples: mount point".
    pub skipped: Vec<String>,
}

/// Architectures that start a rustc target triple, e.g. "aarch64" in aarch64-apple-ios-sim.
const TRIPLE_ARCHES: [&str; 22] = [
    "x86",
    "i386",
    "i586",
    "i686",
    "aarch64",
    "arm",
    "thumb",
    "wasm",
    "riscv",
    "mips",
    "powerpc",
    "s390x",
    "sparc",
    "loongarch",
    "nvptx",
    "bpf",
    "avr",
    "msp430",
    "hexagon",
    "csky",
    "m68k",
    "xtensa",
];

/// Whether a name has the shape of a rustc target triple, e.g. "x86_64-apple-ios" -> true,
/// "c47-k12-cargo" (a K's own CARGO_TARGET_DIR) -> false.
fn triple_shaped(name: &str) -> bool {
    let parts: Vec<&str> = name.split('-').collect();
    (2..=5).contains(&parts.len())
        && parts.iter().all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
        })
        && TRIPLE_ARCHES.iter().any(|arch| parts[0].starts_with(arch))
}

/// Whether a folder is a cargo profile output, e.g. target/debug holds `.fingerprint` and `deps`.
async fn profile_dir(path: &Path) -> bool {
    tokio::fs::metadata(path.join(".fingerprint")).await.is_ok()
        || tokio::fs::metadata(path.join("deps")).await.is_ok()
}

/// Files cargo itself keeps at the top of target/.
const CARGO_FILES: [&str; 2] = ["CACHEDIR.TAG", ".rustc_info.json"];
/// Built-in cargo profile folders.
const CARGO_PROFILES: [&str; 2] = ["debug", "release"];

/// Whether a top-level entry of target/ is cargo output: `debug/`, `release/`, a custom
/// profile folder, a `<target-triple>/` folder holding a profile, or cargo's
/// `CACHEDIR.TAG` / `.rustc_info.json`. Evidence and scratch folders a K left in target/
/// (and nested CARGO_TARGET_DIRs, which look like a triple folder but are not named like one)
/// are not. Example: "x86_64-apple-ios" with debug/deps -> true, "c17-photo.dlxYkf" -> false.
async fn cargo_output(path: &Path, name: &str) -> bool {
    if CARGO_FILES.contains(&name) || CARGO_PROFILES.contains(&name) {
        return true;
    }
    if !tokio::fs::metadata(path)
        .await
        .is_ok_and(|meta| meta.is_dir())
    {
        return false;
    }
    if profile_dir(path).await {
        // A custom profile, e.g. target/perf.
        return true;
    }
    if !triple_shaped(name) {
        return false;
    }
    let Ok(mut entries) = tokio::fs::read_dir(path).await else {
        return false;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        if profile_dir(&entry.path()).await {
            return true;
        }
    }
    false
}

/// Seed a new K's build cache from the shared checkout so its first build is warm.
/// Only cargo output is cloned (see [`cargo_output`]): profiles and `<triple>/<profile>` trees
/// alike, never doc/ or what Ks put in target/. An entry that fails is redone child by child,
/// so a mount point or an unreadable folder only loses itself. Only runs when the cache does
/// not exist yet.
/// Example: /ws/target/{debug,x86_64-apple-ios,doc,c17-evidence} -> build/k2/{debug,x86_64-apple-ios}.
pub(crate) async fn seed_build(sources: &[PathBuf], build: &Path) -> SeedReport {
    let mut report = SeedReport::default();
    if build.exists() {
        return report;
    }
    if let Err(error) = tokio::fs::create_dir_all(build).await {
        report.skipped.push(format!("{}: {error}", build.display()));
        return report;
    }
    // macOS only: `cp -c` clones without copying data; elsewhere a cold cache is cheaper.
    if !cfg!(target_os = "macos") {
        return report;
    }
    let Some(target) = sources
        .iter()
        .map(|root| root.join("target"))
        .find(|target| target.is_dir())
    else {
        return report;
    };
    let Ok(device) = tokio::fs::metadata(&target).await.map(|m| device_of(&m)) else {
        return report;
    };
    // Folders to clone entry by entry: (source, destination, path shown in the report).
    let mut pending = vec![(target, build.to_owned(), String::new())];
    while let Some((src, dst, shown)) = pending.pop() {
        let mut names = Vec::new();
        match tokio::fs::read_dir(&src).await {
            Ok(mut entries) => {
                while let Ok(Some(entry)) = entries.next_entry().await {
                    names.push(entry.file_name());
                }
            }
            Err(error) => report.skipped.push(format!("{shown}: {error}")),
        }
        names.sort();
        for name in names {
            let top = shown.is_empty();
            // Documentation, evidence and scratch folders never speed up a build.
            if top && !cargo_output(&src.join(&name), &name.to_string_lossy()).await {
                continue;
            }
            let rel = if top {
                name.to_string_lossy().into_owned()
            } else {
                format!("{shown}/{}", name.to_string_lossy())
            };
            let (from, to) = (src.join(&name), dst.join(&name));
            let Ok(meta) = tokio::fs::symlink_metadata(&from).await else {
                report.skipped.push(format!("{rel}: unreadable"));
                continue;
            };
            // `cp -c` cannot clone across devices, and a mounted disk image is not build output.
            if !meta.file_type().is_symlink() && device_of(&meta) != device {
                report.skipped.push(format!("{rel}: mount point"));
                continue;
            }
            match clone(&from, &to).await {
                Ok(()) => {}
                Err(_) if meta.is_dir() => {
                    // Keep what can be cloned: redo this folder entry by entry.
                    let _ = tokio::fs::remove_dir_all(&to).await;
                    match tokio::fs::create_dir_all(&to).await {
                        Ok(()) => pending.push((from, to, rel.clone())),
                        Err(error) => report.skipped.push(format!("{rel}: {error}")),
                    }
                }
                Err(error) => {
                    let _ = tokio::fs::remove_file(&to).await;
                    report.skipped.push(format!("{rel}: {error:#}"));
                    continue;
                }
            }
            if top {
                report.cloned.push(rel);
            }
        }
    }
    report
}

/// Clone one file or tree with APFS clonefile, keeping mtimes, e.g. target/debug -> build/k2/debug.
async fn clone(from: &Path, to: &Path) -> Result<()> {
    // -p keeps mtimes; without it cargo sees every artifact as stale and rebuilds all.
    let output = Command::new("cp")
        .arg("-cRp")
        .arg(from)
        .arg(to)
        .kill_on_drop(true)
        .output()
        .await?;
    anyhow::ensure!(
        output.status.success(),
        "cp: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

/// Device number of a file, e.g. a mounted disk image differs from its parent folder.
#[cfg(unix)]
fn device_of(meta: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.dev()
}

/// No device numbers off Unix; seeding is macOS-only anyway.
#[cfg(not(unix))]
fn device_of(_meta: &std::fs::Metadata) -> u64 {
    0
}

/// Per-worker build cache directory, e.g. k2 -> <dir>/build/k2 (used as CARGO_TARGET_DIR).
pub(crate) fn build_dir(dir: &Path, worker: &str) -> PathBuf {
    dir.join("build").join(worker)
}
