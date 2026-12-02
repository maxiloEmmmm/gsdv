//! Private git worktrees for workers and the deterministic merge into the shared checkout.
//!
//! The shared checkout is never committed to. A snapshot commit is built with a
//! throwaway index, workers branch from it in detached worktrees, and each result
//! is applied back as a patch only when it applies cleanly.
use super::nmk_model::{NmkMergeStatus, NmkWorktree};
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use tokio::process::Command;

/// Identity for commits gsdv makes inside worker worktrees.
const GIT_IDENTITY: [&str; 4] = [
    "-c",
    "user.name=gsdv nmk",
    "-c",
    "user.email=gsdv-nmk@localhost",
];

/// Ref that keeps the latest snapshot reachable, so `git gc` cannot drop a worker's base.
const SNAPSHOT_REF: &str = "refs/gsdv-nmk/snapshot";

/// Serializes `worktree add/remove`: evicting k2 and re-dispatching it right away must not
/// delete the folder the new tree is being created in. FIFO, so they run in call order.
static TREE_OPS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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

/// Whether workers get private worktrees, e.g. `GSDV_NMK_WORKTREES=0` -> false.
pub(crate) fn enabled() -> bool {
    std::env::var("GSDV_NMK_WORKTREES").map_or(true, |value| value.trim() != "0")
}

/// Run git and return trimmed stdout, e.g. `rev-parse HEAD` -> "3f2a…".
async fn git(dir: &Path, args: &[&str], envs: &[(&str, &Path)]) -> Result<String> {
    let mut command = Command::new("git");
    command.args(args).current_dir(dir).kill_on_drop(true);
    for (key, value) in envs {
        command.env(key, value);
    }
    let output = command.output().await.context("run git")?;
    if !output.status.success() {
        bail!(
            "git {}: {}",
            args.first().copied().unwrap_or_default(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Top of the repository holding `workspace`, e.g. /ws/app -> Some(/ws); a plain folder -> None.
pub(crate) async fn repo_root(workspace: &Path) -> Option<PathBuf> {
    git(workspace, &["rev-parse", "--show-toplevel"], &[])
        .await
        .ok()
        .map(PathBuf::from)
}

/// Commit the shared checkout's working tree without touching its index or HEAD.
/// Example: uncommitted edits in /ws -> a commit on top of HEAD that includes them.
pub(crate) async fn snapshot(repo: &Path, scratch: &Path) -> Result<String> {
    // Concurrent snapshots (a batch of dispatches) would race on SNAPSHOT_REF and break
    // the chain that conflict merges use as their base; take them one at a time.
    static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _serial = SERIAL.lock().await;
    tokio::fs::create_dir_all(scratch).await?;
    let index = scratch.join(format!("snapshot-{:016x}.index", rand::random::<u64>()));
    let envs = [("GIT_INDEX_FILE", index.as_path())];
    let head = git(repo, &["rev-parse", "--verify", "-q", "HEAD"], &[])
        .await
        .ok();
    let result = async {
        if head.is_some() {
            git(repo, &["read-tree", "HEAD"], &envs).await?;
        }
        // Respect .gitignore so build output and caches stay out of the snapshot.
        git(repo, &["add", "-A"], &envs).await?;
        let tree = git(repo, &["write-tree"], &envs).await?;
        // Chain snapshots so a conflict merge uses the previous snapshot as its merge base;
        // with HEAD as the base, unrelated edits between two snapshots would conflict.
        let previous = git(repo, &["rev-parse", "--verify", "-q", SNAPSHOT_REF], &[])
            .await
            .ok()
            .or(head);
        let mut args = vec!["commit-tree", tree.as_str(), "-m", "gsdv nmk snapshot"];
        if let Some(parent) = previous.as_deref() {
            args.extend(["-p", parent]);
        }
        let mut full = GIT_IDENTITY.to_vec();
        full.extend(args);
        let commit = git(repo, &full, &[]).await?;
        git(repo, &["update-ref", SNAPSHOT_REF, &commit], &[]).await?;
        Ok(commit)
    }
    .await;
    let _ = tokio::fs::remove_file(&index).await;
    result
}

/// Create or reset a worker's worktree at `snapshot`, e.g. k2 -> <dir>/worktrees/k2.
/// Reset keeps ignored files (dependency folders) so warm caches survive between assignments.
pub(crate) async fn prepare(
    repo: &Path,
    dir: &Path,
    worker: &str,
    snapshot: &str,
    subdir: &Path,
) -> Result<NmkWorktree> {
    let _ops = TREE_OPS.lock().await;
    let path = dir.join("worktrees").join(worker);
    if path.join(".git").exists() {
        // An abandoned conflict resolution would block checkout; a new assignment starts clean.
        let _ = git(&path, &["merge", "--abort"], &[]).await;
        git(&path, &["checkout", "--detach", "-f", snapshot], &[]).await?;
        git(&path, &["clean", "-fd"], &[]).await?;
    } else {
        tokio::fs::create_dir_all(dir.join("worktrees")).await?;
        let target = path.to_string_lossy().into_owned();
        // A stale registration from a deleted folder would block `worktree add`.
        let _ = git(repo, &["worktree", "prune"], &[]).await;
        git(
            repo,
            &["worktree", "add", "--detach", &target, snapshot],
            &[],
        )
        .await?;
    }
    Ok(NmkWorktree {
        cwd: path.join(subdir),
        path,
        base: snapshot.to_owned(),
    })
}

/// Find files still holding conflict markers, e.g. after `rebase` left src/a.rs unresolved.
async fn unresolved(path: &Path) -> Result<Vec<String>> {
    let listed = git(path, &["diff", "--name-only", "--diff-filter=U"], &[]).await?;
    let mut files = Vec::new();
    for file in listed.lines() {
        let text = tokio::fs::read_to_string(path.join(file))
            .await
            .unwrap_or_default();
        if text
            .lines()
            .any(|line| line.starts_with("<<<<<<< ") || line.starts_with(">>>>>>> "))
        {
            files.push(file.to_owned());
        }
    }
    Ok(files)
}

/// Commit everything the worker changed, e.g. edited src/a.rs -> new HEAD; nothing -> same HEAD.
pub(crate) async fn commit_all(path: &Path, message: &str) -> Result<String> {
    git(path, &["add", "-A"], &[]).await?;
    if !git(path, &["status", "--porcelain"], &[]).await?.is_empty() {
        let mut args = GIT_IDENTITY.to_vec();
        args.extend(["commit", "-q", "--no-verify", "-m", message]);
        git(path, &args, &[]).await?;
    }
    git(path, &["rev-parse", "HEAD"], &[]).await
}

/// Apply a worker's work to the shared checkout if it applies cleanly, else report a conflict.
/// The returned tree is what the next merge diffs from: after Merged or Empty its base is
/// the commit just applied, so a second result of the same K carries only its new work.
/// Example: k2 changed src/a.rs from base -> (Merged { files: ["src/a.rs"] }, base = head).
pub(crate) async fn merge(
    repo: &Path,
    worktree: &NmkWorktree,
    message: &str,
    merged: &[String],
) -> Result<(NmkMergeStatus, NmkWorktree)> {
    let markers = unresolved(&worktree.path).await?;
    if !markers.is_empty() {
        // Committing now would ship conflict markers into the shared checkout.
        let detail = format!("unresolved conflict markers in {}", markers.join(", "));
        return Ok((NmkMergeStatus::Conflict { detail }, worktree.clone()));
    }
    let head = commit_all(&worktree.path, message).await?;
    let migrated;
    let worktree = match merged_base(&worktree.path, &worktree.base, &head, message, merged).await {
        Some(base) => {
            log::info!(
                "NMK worktree {} base {} -> {base}: already merged before",
                worktree.path.display(),
                worktree.base
            );
            migrated = NmkWorktree {
                base,
                ..worktree.clone()
            };
            &migrated
        }
        None => worktree,
    };
    let advanced = NmkWorktree {
        base: head.clone(),
        ..worktree.clone()
    };
    let files = git(
        &worktree.path,
        &["diff", "--name-only", &worktree.base, &head],
        &[],
    )
    .await?;
    if files.is_empty() {
        return Ok((NmkMergeStatus::Empty, advanced));
    }
    let patch = scratch_patch(&worktree.path, &worktree.base, &head).await?;
    let patch_arg = patch.to_string_lossy().into_owned();
    let check = git(
        repo,
        &["apply", "--check", "--whitespace=nowarn", &patch_arg],
        &[],
    )
    .await;
    let outcome = match check {
        Ok(_) => {
            git(repo, &["apply", "--whitespace=nowarn", &patch_arg], &[]).await?;
            let files = files.lines().map(str::to_owned).collect();
            (NmkMergeStatus::Merged { files }, advanced)
        }
        Err(error) => {
            let detail = error.to_string().chars().take(2000).collect();
            (NmkMergeStatus::Conflict { detail }, worktree.clone())
        }
    };
    let _ = tokio::fs::remove_file(&patch).await;
    Ok(outcome)
}

/// Base a tree from before the base-advancing fix should diff from: the newest commit after
/// `base` that gsdv made for a result the ledger records as merged (or empty) for this K.
/// Such a tree still diffs from its dispatch snapshot and would re-send (and conflict on)
/// work that already reached the shared checkout. Trees whose base already moved past their
/// merges have no such commit in range. `message` is the current job's commit subject
/// ("c75 plan 0 by k9"); `merged` the K's merged change IDs, e.g. ["c72"].
/// Example: base S0, S0..HEAD = [c75 work, "c72 plan 0 by k9"] -> Some(that c72 commit).
async fn merged_base(
    path: &Path,
    base: &str,
    head: &str,
    message: &str,
    merged: &[String],
) -> Option<String> {
    let worker = message.rsplit_once(" by ")?.1;
    if merged.is_empty() {
        return None;
    }
    let range = format!("{base}..{head}");
    // Only descendants of base: after a conflict rebase, older merged commits of this K are
    // not, and must not become the base.
    let log = git(
        path,
        &["log", "--ancestry-path", "--format=%H%x09%s", &range],
        &[],
    )
    .await
    .ok()?;
    log.lines().find_map(|line| {
        let (commit, subject) = line.split_once('\t')?;
        let (change, rest) = subject.split_once(" plan ")?;
        let by = rest.split_once(" by ")?.1;
        (by == worker && merged.iter().any(|id| id == change)).then(|| commit.to_owned())
    })
}

/// Write the binary diff between two commits next to the worktree, e.g. base..head -> k2.patch.
async fn scratch_patch(path: &Path, base: &str, head: &str) -> Result<PathBuf> {
    let output = Command::new("git")
        .args(["diff", "--binary", "--full-index", base, head])
        .current_dir(path)
        .kill_on_drop(true)
        .output()
        .await?;
    if !output.status.success() {
        bail!(
            "git diff: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let file = path.with_extension("patch");
    tokio::fs::write(&file, &output.stdout).await?;
    Ok(file)
}

/// Bring the latest shared state into a conflicted worktree so its worker can resolve it.
/// Example: conflict on src/a.rs -> markers in the worktree, base = new snapshot.
pub(crate) async fn rebase(worktree: &NmkWorktree, snapshot: &str) -> Result<NmkWorktree> {
    let mut args = GIT_IDENTITY.to_vec();
    args.extend(["merge", "--no-edit", "-q", snapshot]);
    // A conflicting merge exits non-zero and leaves markers; that is the expected handoff.
    let _ = git(&worktree.path, &args, &[]).await;
    Ok(NmkWorktree {
        base: snapshot.to_owned(),
        ..worktree.clone()
    })
}

/// Delete a worker's worktree and build cache, e.g. after parking k4.
pub(crate) async fn remove(repo: &Path, dir: &Path, worker: &str) -> Result<()> {
    let _ops = TREE_OPS.lock().await;
    let path = dir.join("worktrees").join(worker);
    if path.exists() {
        let target = path.to_string_lossy().into_owned();
        let _ = git(repo, &["worktree", "remove", "--force", &target], &[]).await;
        let _ = tokio::fs::remove_dir_all(&path).await;
    }
    let _ = tokio::fs::remove_file(path.with_extension("patch")).await;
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

/// Whether a top-level entry of target/ is cargo output: `debug/`, `release/`, a custom
/// profile folder, a `<target-triple>/` folder holding a profile, or cargo's
/// `CACHEDIR.TAG` / `.rustc_info.json`. Evidence and scratch folders a K left in target/
/// (and nested CARGO_TARGET_DIRs, which look like a triple folder but are not named like one)
/// are not. Example: "x86_64-apple-ios" with debug/deps -> true, "c17-photo.dlxYkf" -> false.
async fn cargo_output(path: &Path, name: &str) -> bool {
    match name {
        "CACHEDIR.TAG" | ".rustc_info.json" => return true,
        "debug" | "release" => return true,
        _ => {}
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
