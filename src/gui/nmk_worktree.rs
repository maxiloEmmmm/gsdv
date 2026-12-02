//! Private git worktrees for workers: snapshots of the shared checkout, one change per tree,
//! and the commit of a delivered result.
//!
//! The shared checkout is never committed to. A snapshot commit is built with a
//! throwaway index and workers branch from it in detached worktrees. What happens to a
//! delivered patch afterwards (integration, then the shared checkout) is `nmk_integration`.
pub(crate) use super::nmk_git::git;
use super::nmk_model::NmkWorktree;
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};
use tokio::process::Command;

/// Ref that keeps the latest snapshot reachable, so `git gc` cannot drop a worker's base.
/// Snapshots chain on it, so the newest one a commit contains is its merge base with it.
pub(crate) const SNAPSHOT_REF: &str = "refs/gsdv-nmk/snapshot";

/// Serializes `worktree add/remove`: evicting k2 and re-dispatching it right away must not
/// delete the folder the new tree is being created in. FIFO, so they run in call order.
static TREE_OPS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Hold off `prepare` and `remove` while every tree is checked, e.g. the one-time repair.
pub(crate) async fn lock_trees() -> tokio::sync::MutexGuard<'static, ()> {
    TREE_OPS.lock().await
}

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
    // Off only with the value 0, e.g. GSDV_NMK_WORKTREES=0.
    std::env::var("GSDV_NMK_WORKTREES").map_or(true, |value| value.trim().parse() != Ok(0))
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
    let (commit, index) = snapshot_indexed(repo, scratch).await?;
    let _ = tokio::fs::remove_file(&index).await;
    Ok(commit)
}

/// [`snapshot`] that also returns the index it was built with; the caller deletes it. That
/// index holds the stat data of every file it hashed, so a later two-tree `read-tree -u` on
/// it writes the shared checkout and refuses files the user changed since.
/// Example: /ws -> ("3f2a…", <scratch>/snapshot-1a2b.index).
pub(crate) async fn snapshot_indexed(repo: &Path, scratch: &Path) -> Result<(String, PathBuf)> {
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
        let latest = git(repo, &["rev-parse", "--verify", "-q", SNAPSHOT_REF], &[])
            .await
            .ok();
        if let Some(latest) = &latest {
            // Unchanged shared checkout: same commit, so callers can tell "nothing moved".
            let spec = format!("{latest}^{{tree}}");
            if git(repo, &["rev-parse", &spec], &[]).await.ok().as_deref() == Some(&tree) {
                return Ok(latest.clone());
            }
        }
        let previous = latest.or(head);
        let mut args = vec!["commit-tree", tree.as_str(), "-m", "gsdv nmk snapshot"];
        if let Some(parent) = previous.as_deref() {
            args.extend(["-p", parent]);
        }
        let commit = git(repo, &args, &[]).await?;
        git(repo, &["update-ref", SNAPSHOT_REF, &commit], &[]).await?;
        Ok(commit)
    }
    .await;
    match result {
        Ok(commit) => Ok((commit, index)),
        Err(error) => {
            let _ = tokio::fs::remove_file(&index).await;
            Err(error)
        }
    }
}

/// Ref holding a K's latest commit for one change, e.g. ("c4", "k2") -> refs/gsdv-nmk/work/c4/k2.
/// It keeps delivered and set-aside work reachable after the tree moves on or is removed.
pub(crate) fn work_ref(change: &str, worker: &str) -> String {
    format!("refs/gsdv-nmk/work/{change}/{worker}")
}

/// Commit of a work ref, e.g. ("c4", "k2") after a delivery -> Some("3f2a…"); none yet -> None.
pub(crate) async fn work_head(repo: &Path, change: &str, worker: &str) -> Option<String> {
    git(
        repo,
        &["rev-parse", "--verify", "-q", &work_ref(change, worker)],
        &[],
    )
    .await
    .ok()
}

/// Set aside what a tree holds for `change` before it switches to other work: uncommitted edits
/// become a commit and the work ref points at it. Example: c4 half done -> "c4 wip by k2".
pub(crate) async fn save_work(path: &Path, change: &str, worker: &str) -> Result<()> {
    commit_all(path, &format!("{change} wip by {worker}")).await?;
    git(
        path,
        &["update-ref", &work_ref(change, worker), "HEAD"],
        &[],
    )
    .await?;
    Ok(())
}

/// Delete every work ref of a change once it reached the shared checkout, e.g. c4 -> all Ks.
pub(crate) async fn drop_work(repo: &Path, change: &str) {
    let prefix = format!("refs/gsdv-nmk/work/{change}/");
    let Ok(refs) = git(repo, &["for-each-ref", "--format=%(refname)", &prefix], &[]).await else {
        return;
    };
    for name in refs.lines() {
        let _ = git(repo, &["update-ref", "-d", name], &[]).await;
    }
}

/// Where a worker's tree should start for its active change, e.g. a fresh change -> the snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TreeStart {
    /// Commit to check out, or None to keep the current HEAD (rebase in place).
    pub from: Option<String>,
    /// Shared snapshot merged in afterwards, which becomes the patch base. Never anything
    /// else: content merged in but not in the base would ship as this change (I-36).
    pub onto: Option<String>,
    /// Plan of the change the tree is brought up to date for, e.g. 2.
    pub plan: u64,
}

/// Create or switch a worker's worktree, e.g. k2 -> <dir>/worktrees/k2 at `start.from`, then
/// merge `start.onto` (conflict markers are left for the K). Reset keeps ignored files
/// (dependency folders) so warm caches survive between assignments.
/// Example: from snapshot S, no onto -> base S; from work ref H, onto S -> base S.
/// Returns the tree and the files the merge left conflict markers in.
pub(crate) async fn prepare(
    repo: &Path,
    dir: &Path,
    worker: &str,
    start: &TreeStart,
    subdir: &Path,
    change: &str,
) -> Result<(NmkWorktree, Vec<String>)> {
    let _ops = TREE_OPS.lock().await;
    let path = dir.join("worktrees").join(worker);
    let existed = path.join(".git").exists();
    if let Some(from) = &start.from {
        if existed {
            // An abandoned conflict resolution would block checkout; a new assignment starts clean.
            let _ = git(&path, &["merge", "--abort"], &[]).await;
            git(&path, &["checkout", "--detach", "-f", from], &[]).await?;
            git(&path, &["clean", "-fd"], &[]).await?;
        } else {
            tokio::fs::create_dir_all(dir.join("worktrees")).await?;
            let target = path.to_string_lossy().into_owned();
            // A stale registration from a deleted folder would block `worktree add`.
            let _ = git(repo, &["worktree", "prune"], &[]).await;
            git(repo, &["worktree", "add", "--detach", &target, from], &[]).await?;
        }
    } else if !existed {
        bail!("worktree of {worker} is missing");
    }
    let mut tree = NmkWorktree {
        cwd: path.join(subdir),
        base: git(&path, &["rev-parse", "HEAD"], &[]).await?,
        path,
        change: Some(change.to_owned()),
        settled: false,
        plan: Some(start.plan),
    };
    let mut markers = Vec::new();
    if let Some(onto) = &start.onto {
        tree = rebase(&tree, onto).await?;
        markers = unresolved(&tree.path).await?;
    }
    Ok((tree, markers))
}

/// Find files still holding conflict markers, e.g. after `rebase` left src/a.rs unresolved.
pub(crate) async fn unresolved(path: &Path) -> Result<Vec<String>> {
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
        git(path, &["commit", "-q", "--no-verify", "-m", message], &[]).await?;
    }
    git(path, &["rev-parse", "HEAD"], &[]).await
}

/// A delivered result after gsdv committed the worker's tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Committed {
    /// The tree still holds conflict markers; nothing was committed, e.g. "src/a.rs".
    Markers(String),
    /// Other deliveries' content was taken out of the tree, but some files mix it with the
    /// K's edits; the K keeps only its part and delivers again.
    Contested {
        /// Tree afterwards: on the rebuilt work, based on its snapshot.
        tree: NmkWorktree,
        /// What happened and which files, for the K.
        detail: String,
    },
    /// The change's patch is `base..head`; `files` is empty when it changed nothing.
    Done {
        /// Tree afterwards: same base, settled on the new head.
        tree: NmkWorktree,
        /// Commit of the worker's work.
        head: String,
        /// Paths the patch touches, e.g. ["src/a.rs"].
        files: Vec<String>,
    },
}

/// Commit a worker's tree for `result` and point the change's work ref at it. The base stays
/// where the change started, so the patch carries all of this change's work across rounds.
/// `merged` lists other changes of this K already in the shared checkout, to migrate a tree
/// from before per-change bases (see [`merged_base`]). A tree whose history still holds
/// other deliveries (merged in before I-36) is rebuilt without them first (`scratch` holds
/// the throwaway index); a path where both are mixed is handed back to the K.
/// Example: k2 changed src/a.rs on c4 -> Done { files: ["src/a.rs"], .. }.
pub(crate) async fn commit_result(
    repo: &Path,
    scratch: &Path,
    worktree: &NmkWorktree,
    change: &str,
    worker: &str,
    message: &str,
    merged: &[String],
) -> Result<Committed> {
    let markers = unresolved(&worktree.path).await?;
    if !markers.is_empty() {
        // Committing now would ship conflict markers into the integration worktree.
        return Ok(Committed::Markers(format!(
            "unresolved conflict markers in {}",
            markers.join(", ")
        )));
    }
    let mut head = commit_all(&worktree.path, message).await?;
    let mut tree = worktree.clone();
    if let Some(stripped) = super::nmk_own_work::check(repo, scratch, change, worker, &head).await?
    {
        log::warn!(
            "NMK {change} by {worker} held other deliveries ({}); kept own work, backup {}",
            stripped.foreign.join(", "),
            stripped.backup
        );
        super::nmk_own_work::install(&worktree.path, &stripped.head).await?;
        git(
            repo,
            &["update-ref", &work_ref(change, worker), &stripped.head],
            &[],
        )
        .await?;
        tree.base = stripped.base;
        if !stripped.contested.is_empty() {
            tree.settled = false;
            return Ok(Committed::Contested {
                tree,
                detail: format!(
                    "your worktree had other changes merged in ({}); gsdv removed them and kept your work, but these files hold both and need you to keep only your part: {}",
                    stripped.foreign.join(", "),
                    stripped.contested.join(", ")
                ),
            });
        }
        head = stripped.head;
    }
    git(repo, &["update-ref", &work_ref(change, worker), &head], &[]).await?;
    if let Some(base) = merged_base(&worktree.path, &tree.base, &head, message, merged).await {
        log::info!(
            "NMK worktree {} base {} -> {base}: already merged before",
            worktree.path.display(),
            tree.base
        );
        tree.base = base;
    }
    let files = git(
        &worktree.path,
        &["diff", "--name-only", &tree.base, &head],
        &[],
    )
    .await?;
    tree.change = Some(change.to_owned());
    tree.settled = true;
    Ok(Committed::Done {
        tree,
        head,
        files: files.lines().map(str::to_owned).collect(),
    })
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

/// Write the binary diff between two tree-ishes to `file`, e.g. base..head -> c4-k2.patch.
/// Plumbing `diff-tree`, so no diff config (prefixes, colors, external tools) shapes it.
pub(crate) async fn write_patch(repo: &Path, base: &str, head: &str, file: &Path) -> Result<()> {
    let args = [
        "diff-tree",
        "-r",
        "-p",
        "--binary",
        "--full-index",
        "--no-textconv",
        "--no-ext-diff",
        base,
        head,
    ];
    let patch = super::nmk_git::git_raw(repo, &args, &[]).await?;
    tokio::fs::write(file, &patch).await?;
    Ok(())
}

/// Merge `onto` (the latest shared snapshot) into a worker's tree; the merged commit becomes
/// the base. Conflicts stay as markers for the K. A merge that could not even start keeps the
/// old base, so the next patch never reverts shared work.
/// Example: conflict on src/a.rs -> markers in the worktree, base = onto.
pub(crate) async fn rebase(worktree: &NmkWorktree, onto: &str) -> Result<NmkWorktree> {
    // A conflicting merge exits non-zero and leaves markers; that is the expected handoff.
    let _ = git(&worktree.path, &["merge", "--no-edit", "-q", onto], &[]).await;
    let merged = git(
        &worktree.path,
        &["merge-base", "--is-ancestor", onto, "HEAD"],
        &[],
    )
    .await
    .is_ok();
    let merging = git(
        &worktree.path,
        &["rev-parse", "-q", "--verify", "MERGE_HEAD"],
        &[],
    )
    .await
    .is_ok();
    if !merged && !merging {
        log::warn!(
            "NMK could not merge {onto} into {}; keeping base {}",
            worktree.path.display(),
            worktree.base
        );
        return Ok(worktree.clone());
    }
    Ok(NmkWorktree {
        base: onto.to_owned(),
        settled: false,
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
