//! The git check every NMK start runs before any M, K or lane job, and the one-time migration
//! of a v1 ledger to branches.
//!
//! NMK works on commits only (decision A): no git, no identity or a git older than 2.40 pauses
//! NMK with the reason; N keeps running. Whether a repository has commits and a usable target
//! branch is checked when it is first used (a block item of that change, not a pause; design
//! 2.4). A v1 ledger (always the workspace's own repo) first needs that checkout committed once
//! (its uncommitted state was the "truth" v1 moved around); then every open delivery and every
//! K's unfinished work becomes a branch, deliveries that no longer apply go back to their K,
//! the v1 trees and refs are removed (4.9).
use super::*;
use crate::nmk_branch::{self, WIP_MESSAGE};
use crate::nmk_journal::NmkEvent;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{GIT_ACTOR, GSDV_ACTOR, NmkDelivery, NmkState};
use crate::nmk_startup::{StartupStep, StartupTask};
use crate::{nmk_git, nmk_journal, nmk_trunk, nmk_worktree};
use serde_json::json;

/// Test seam: while this file exists, the git check holds after announcing itself, so an
/// E2E can see the status line. Example: GSDV_NMK_STARTUP_HOLD_FILE=/tmp/hold.
const HOLD_ENV: &str = "GSDV_NMK_STARTUP_HOLD_FILE";

/// Refs of v1 (snapshot chain, work and backup refs), deleted by the migration.
const V1_REFS: &str = "refs/gsdv-nmk/";

/// v1's snapshot ref; the newest snapshot a v1 commit contains is its patch base.
const V1_SNAPSHOT: &str = "refs/gsdv-nmk/snapshot";

/// Top-level folder names that hold build output or evidence and belong in `.gitignore`.
const ARTIFACT_DIRS: [&str; 8] = [
    "target",
    "acceptance",
    "build",
    "dist",
    "node_modules",
    "DerivedData",
    ".build",
    "evidence",
];

/// One open v1 work item to turn into a branch: a K's delivery and/or unfinished work.
#[derive(Debug, Clone)]
pub struct LegacyItem {
    /// Change, e.g. "c86".
    change: String,
    /// K, e.g. "k1".
    worker: String,
    /// Branch it becomes, e.g. "nmk/c86".
    branch: String,
    /// Current-plan delivery: (plan, base snapshot, head).
    delivery: Option<(u64, String, String)>,
    /// The K's v1 tree, when it holds this change.
    tree: Option<PathBuf>,
}

/// What became of one item.
#[derive(Debug, Clone)]
pub struct MigratedItem {
    /// The item.
    item: LegacyItem,
    /// The delivery's commit on the branch (None without a delivery or on a conflict).
    delivered: Option<String>,
    /// Added files `.gitignore` ignores now, left out of the branch, e.g. ["acceptance/…"].
    dropped: Vec<String>,
    /// It does not apply on the trunk: the v1 patch saved for the K, e.g. ".../c86-k1.patch".
    conflict: Option<PathBuf>,
}

/// The migration's result.
#[derive(Debug, Clone, Default)]
pub struct Migrated {
    /// Every item.
    items: Vec<MigratedItem>,
}

/// What the git check found.
#[derive(Debug)]
pub enum GitChecked {
    /// NMK can run; the one-time v1 migration, when it ran now.
    Ready {
        /// The one-time migration, if it ran now.
        migrated: Option<Migrated>,
    },
    /// NMK cannot run here yet; the reason tells the user what to do.
    Blocked(String),
}

/// Wait while the hold file of [`HOLD_ENV`] exists (at most 60 s); no-op without it.
async fn hold() {
    let Some(file) = std::env::var_os(HOLD_ENV) else {
        return;
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while Path::new(&file).exists() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Sender of startup progress for one workspace and step, e.g. (Migration, 2, 5, "c70/k8").
pub(super) fn startup_progress(
    tx: EventSink,
    path: PathBuf,
    step: StartupStep,
) -> impl Fn(usize, usize, &str) + Send + Sync {
    move |done, total, item| {
        let task = StartupTask {
            step,
            item: item.to_owned(),
            done,
            total,
        };
        (tx)(RuntimeEvent::Startup(path.clone(), Some(task)));
    }
}

/// Open v1 work to migrate, with the branch each gets: current-plan deliveries of changes
/// not yet in the shared checkout, and trees that hold an open change.
/// Example: c86 delivered by k1 and worked on by k6 -> [c86/k1 nmk/c86, c86/k6 nmk/c86-k6].
fn legacy_items(state: &mut NmkState) -> Vec<LegacyItem> {
    let open: Vec<String> = state
        .changes
        .iter()
        .filter(|(_, change)| !change.accepted() || change.legacy_landing)
        .map(|(id, _)| id.clone())
        .collect();
    let mut items: Vec<LegacyItem> = Vec::new();
    for id in &open {
        let change = &state.changes[id];
        let plan = change.plan_round();
        for (worker, delivery) in &change.deliveries {
            let Some(base) = delivery
                .legacy_base
                .clone()
                .filter(|_| delivery.plan == plan)
            else {
                continue;
            };
            items.push(LegacyItem {
                change: id.clone(),
                worker: worker.clone(),
                branch: String::new(),
                delivery: Some((delivery.plan, base, delivery.head.clone())),
                tree: None,
            });
        }
    }
    for (worker, tree) in &state.worktrees {
        let Some(change) = tree.change.as_ref().filter(|c| open.contains(*c)) else {
            continue;
        };
        match items
            .iter_mut()
            .find(|item| &item.change == change && &item.worker == worker)
        {
            Some(item) => item.tree = Some(tree.path.clone()),
            None => items.push(LegacyItem {
                change: change.clone(),
                worker: worker.clone(),
                branch: String::new(),
                delivery: None,
                tree: Some(tree.path.clone()),
            }),
        }
    }
    items.sort_by(|a, b| {
        (crate::nmk_scheduler::serial(&a.change), &a.worker)
            .cmp(&(crate::nmk_scheduler::serial(&b.change), &b.worker))
    });
    for item in &mut items {
        item.branch = state
            .assign_legacy_branch(&item.change, &item.worker)
            .unwrap_or_default();
    }
    items
}

/// Why the shared checkout cannot be migrated yet: uncommitted paths and the artifact folders
/// among them that `.gitignore` should cover first; None when it is clean.
fn uncommitted_reason(dirty: &[String]) -> Option<String> {
    if dirty.is_empty() {
        return None;
    }
    let artifacts: Vec<String> = dirty
        .iter()
        .filter(|path| {
            let top = path.split('/').next().unwrap_or_default();
            ARTIFACT_DIRS.contains(&top)
        })
        .map(|path| path.split('/').next().unwrap_or_default().to_owned() + "/")
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let ignore = if artifacts.is_empty() {
        "Check .gitignore first: build output and evidence never go into the repository.".to_owned()
    } else {
        format!(
            "Add these build-output or evidence folders to .gitignore first: {}.",
            artifacts.join(", ")
        )
    };
    Some(format!(
        "NMK now works on commits: Ks, the trial worktree and the trunk only see committed work. The shared checkout has {} uncommitted paths ({}). {ignore} Then commit everything once as yourself (git add -A && git commit) and confirm recovery in M; gsdv then moves the open changes to branches.",
        dirty.len(),
        nmk_branch::sample(dirty)
    ))
}

/// The quick part of the check: git version and commit identity, each bounded by
/// [`nmk_git::CHECK_TIMEOUT`] (design 2.4: repositories are checked on first use).
/// Example: no user.email -> Err(reason).
async fn preflight(workspace: &Path) -> anyhow::Result<Result<(), String>> {
    let language = crate::data::load_app_language();
    let tr = |key| crate::i18n::text(language, key).to_owned();
    if let Err(problem) = nmk_git::require_version().await {
        return Ok(Err(problem.message(language)));
    }
    match nmk_git::has_identity(workspace).await {
        Ok(true) => Ok(Ok(())),
        Ok(false) => Ok(Err(tr(
            "gsdv commits accepted changes as you: set user.name and user.email in git (git config --global user.name …), then confirm recovery in M.",
        ))),
        Err(problem) => Ok(Err(problem.message(language))),
    }
}

/// Remove the single trial worktree of a converted single-repo ledger (each lane rebuilds its
/// own), e.g. <dir>/integration.
async fn remove_old_trial(repo: &Path, path: &Path) {
    let target = path.to_string_lossy().into_owned();
    let _ = nmk_git::git(repo, &["worktree", "remove", "--force", &target], &[]).await;
    let _ = tokio::fs::remove_dir_all(path).await;
    let _ = nmk_git::git(repo, &["worktree", "prune"], &[]).await;
}

/// The whole check in the background: [`preflight`]; then, in the workspace's own repository
/// (the only one older ledgers knew), the old trial worktree's removal and the v1 migration.
/// `legacy` is that repository's old trunk branch, e.g. Some("main").
async fn check(
    workspace: PathBuf,
    dir: PathBuf,
    legacy: Option<String>,
    migrate: Option<Vec<LegacyItem>>,
    old_trial: Option<PathBuf>,
    progress: &(dyn Fn(StartupStep, usize, usize, &str) + Send + Sync),
) -> anyhow::Result<GitChecked> {
    if let Err(reason) = preflight(&workspace).await? {
        return Ok(GitChecked::Blocked(reason));
    }
    let Some(repo) = nmk_worktree::repo_root(&workspace).await else {
        // No repository at the workspace root: nothing of the single-repo era to convert.
        return Ok(GitChecked::Ready { migrated: None });
    };
    let _trees = nmk_branch::lock_trees().await;
    if let Some(path) = &old_trial {
        remove_old_trial(&repo, path).await;
    }
    let has_legacy_refs = has_v1_refs(&repo).await?;
    let mut migrated = None;
    match migrate {
        Some(items) if !items.is_empty() || has_legacy_refs => {
            let branch = match legacy {
                Some(branch) => branch,
                None => match nmk_trunk::current_branch(&repo).await? {
                    Some(branch) => branch,
                    None => {
                        return Ok(GitChecked::Blocked(
                            crate::i18n::text(
                                crate::data::load_app_language(),
                                "The workspace repository is on a detached HEAD. Check out the branch NMK worked on, then confirm recovery in M.",
                            )
                            .into(),
                        ));
                    }
                },
            };
            let dirty = nmk_trunk::status(&repo).await?;
            if let Some(reason) = uncommitted_reason(&dirty) {
                return Ok(GitChecked::Blocked(reason));
            }
            let head = nmk_trunk::branch_head(&repo, &branch)
                .await?
                .ok_or_else(|| anyhow::anyhow!("branch {branch} is gone"))?;
            migrated = Some(migrate_items(&repo, &dir, &head, items, progress).await?);
        }
        None if has_legacy_refs => {
            // The migrated ledger survived a restart before cleanup finished.
            cleanup_legacy(&repo, &dir).await?;
        }
        _ => {}
    }
    Ok(GitChecked::Ready { migrated })
}

/// Whether v1 refs exist, e.g. refs/gsdv-nmk/snapshot -> true.
async fn has_v1_refs(repo: &Path) -> anyhow::Result<bool> {
    let refs = nmk_git::git(repo, &["for-each-ref", "--format=%(refname)", V1_REFS], &[]).await?;
    Ok(!refs.is_empty())
}

/// Turn every item into a branch on `trunk`, then remove the v1 trees and refs.
async fn migrate_items(
    repo: &Path,
    dir: &Path,
    trunk: &str,
    items: Vec<LegacyItem>,
    progress: &(dyn Fn(StartupStep, usize, usize, &str) + Send + Sync),
) -> anyhow::Result<Migrated> {
    let mut out = Migrated::default();
    let total = items.len();
    let scratch = dir.join("migration");
    for (done, item) in items.into_iter().enumerate() {
        progress(
            StartupStep::Migration,
            done,
            total,
            &format!("{}/{}", item.change, item.worker),
        );
        out.items
            .push(migrate_item(repo, &scratch, trunk, item).await?);
    }
    progress(StartupStep::Migration, total, total, "");
    Ok(out)
}

/// Remove v1 material after the updated ledger has been persisted.
/// Example: a saved migrated ledger -> remove v1 worktrees and snapshot refs.
async fn cleanup_legacy(repo: &Path, dir: &Path) -> anyhow::Result<()> {
    // The v1 trees go: every K gets a fresh tree on its branch when it next works.
    let trees = dir.join("worktrees");
    if let Ok(mut entries) = tokio::fs::read_dir(&trees).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            let target = path.to_string_lossy().into_owned();
            let _ = nmk_git::git(repo, &["worktree", "remove", "--force", &target], &[]).await;
            let _ = tokio::fs::remove_dir_all(&path).await;
        }
    }
    let trial = dir.join("integration");
    if trial.exists() {
        let target = trial.to_string_lossy().into_owned();
        let _ = nmk_git::git(repo, &["worktree", "remove", "--force", &target], &[]).await;
        let _ = tokio::fs::remove_dir_all(&trial).await;
    }
    let _ = nmk_git::git(repo, &["worktree", "prune"], &[]).await;
    let refs = nmk_git::git(repo, &["for-each-ref", "--format=%(refname)", V1_REFS], &[]).await?;
    for name in refs.lines() {
        nmk_git::git(repo, &["update-ref", "-d", name], &[]).await?;
    }
    Ok(())
}

/// One item: the delivery as a commit on the trunk, then the K's later unfinished work as a
/// wip commit; a part that does not apply saves the v1 patch for the K instead.
/// Example: c86/k1 delivered (5 files, 4 under acceptance/) -> nmk/c86 with 1 file, 4 dropped.
async fn migrate_item(
    repo: &Path,
    scratch: &Path,
    trunk: &str,
    item: LegacyItem,
) -> anyhow::Result<MigratedItem> {
    let mut parent = trunk.to_owned();
    let mut delivered = None;
    let mut dropped = Vec::new();
    // The v1 commit range still to bring over: (base, head, message).
    let mut parts: Vec<(String, String, String)> = Vec::new();
    if let Some((plan, base, head)) = &item.delivery {
        let message = format!(
            "{} plan {plan} by {} (moved from NMK v1)",
            item.change, item.worker
        );
        parts.push((base.clone(), head.clone(), message));
    }
    let latest = match &item.tree {
        Some(tree) if tree.join(".git").exists() => {
            // Uncommitted work of the K becomes a commit on its detached v1 HEAD.
            nmk_branch::wip(tree).await?;
            Some(nmk_git::git(tree, &["rev-parse", "HEAD"], &[]).await?)
        }
        _ => None,
    };
    if let Some(latest) = latest {
        match &item.delivery {
            Some((_, _, head)) => {
                let (descends, _, _) =
                    nmk_git::git_exit(repo, &["merge-base", "--is-ancestor", head, &latest], &[])
                        .await?;
                if descends && &latest != head {
                    parts.push((head.clone(), latest, WIP_MESSAGE.into()));
                }
            }
            None => {
                let base = nmk_git::git(repo, &["merge-base", &latest, V1_SNAPSHOT], &[]).await?;
                parts.push((base, latest, WIP_MESSAGE.into()));
            }
        }
    }
    for (index, (base, head, message)) in parts.iter().enumerate() {
        match nmk_branch::from_patch(repo, scratch, &parent, base, head, message).await? {
            Some((commit, lost)) => {
                parent = commit;
                dropped.extend(lost);
                if index == 0 && item.delivery.is_some() {
                    delivered = Some(parent.clone());
                }
            }
            None => {
                // Keep the whole v1 work as one patch for the K; no branch is made.
                let first = &parts[0].0;
                let last = &parts[parts.len() - 1].1;
                let file = scratch.join(format!("{}-{}.patch", item.change, item.worker));
                let diff = [
                    "diff-tree",
                    "-r",
                    "-p",
                    "--binary",
                    "--full-index",
                    first.as_str(),
                    last.as_str(),
                ];
                let patch = nmk_git::git_raw(repo, &diff, &[]).await?;
                tokio::fs::create_dir_all(scratch).await?;
                tokio::fs::write(&file, patch).await?;
                return Ok(MigratedItem {
                    item,
                    delivered: None,
                    dropped,
                    conflict: Some(file),
                });
            }
        }
    }
    if parent != trunk {
        nmk_branch::set_branch(repo, &item.branch, &parent).await?;
    }
    Ok(MigratedItem {
        item,
        delivered,
        dropped,
        conflict: None,
    })
}
impl WorkspaceRuntime {
    /// Whether the git check passed in this process; starts it otherwise (in the background),
    /// once the engine is engaged. M, K and the lane wait for it. Example: first need -> false.
    pub(super) fn nmk_git_ready(&mut self, index: usize) -> bool {
        let path = self.slots[index].data.path.clone();
        let view = self.slots[index].nmk.get_or_insert_default();
        if view.git_ready {
            return true;
        }
        // Nothing needed NMK yet (or git itself failed): no migration, no repository checks.
        if view.git_checking || view.engine() != crate::workspace::nmk_entry::EngineStage::Ready {
            return false;
        }
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return false;
        };
        view.git_checking = true;
        let state = &mut self.slots[index].data.nmk;
        // Older single-repo ledgers become lanes once (migration 4.3); the tree is loaded
        // again so the workspace repo's spec branch follows its old trunk.
        let converting = !state.multi_repo;
        let old_trial = state.convert_to_lanes();
        let legacy = state.legacy_trunks.get(Path::new("")).cloned();
        let migrate = (!state.git_native).then(|| legacy_items(state));
        self.mark_workspace_store_dirty();
        if converting {
            nmk_journal::record(
                &path,
                NmkEvent::Migrated,
                json!({"multi_repo": true, "legacy_trunks": self.slots[index].data.nmk.legacy_trunks,
                    "lanes": self.slots[index].data.nmk.lanes.iter().map(|lane| lane.key.to_string()).collect::<Vec<_>>()}),
            );
            (self.present)(Presentation::Refresh(path.clone()));
        }
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            startup_progress(tx.clone(), path.clone(), StartupStep::GitCheck)(0, 0, "");
            hold().await;
            let report = {
                let tx = tx.clone();
                let path = path.clone();
                move |step: StartupStep, done: usize, total: usize, item: &str| {
                    startup_progress(tx.clone(), path.clone(), step)(done, total, item);
                }
            };
            let checked = check(path.clone(), dir, legacy, migrate, old_trial, &report)
                .await
                .unwrap_or_else(|error| {
                    GitChecked::Blocked(format!("git check failed: {error:#}"))
                });
            (tx)(RuntimeEvent::GitChecked(path, Box::new(checked)));
        });
        false
    }

    /// Show or clear the startup work of a workspace, e.g. "Moving open changes to branches (2/5)".
    pub(super) fn nmk_startup_progress(&mut self, path: &Path, task: Option<StartupTask>) {
        if let Some(view) = self.nmk_view_entry(path) {
            view.startup = task;
        }
    }

    /// Apply the git check: record the trunk and the migration and let the waiting work start,
    /// or pause NMK with the reason (N keeps running). Example: dirty v1 checkout -> paused.
    pub(super) fn nmk_git_checked(&mut self, path: &Path, checked: GitChecked) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        if let Some(view) = self.nmk_view_mut(path) {
            view.git_checking = false;
            view.startup = None;
        }
        let manager = self.nmk_pause_manager(index);
        match checked {
            GitChecked::Blocked(reason) => {
                log::warn!("NMK paused for {}: {reason}", path.display());
                self.pause_nmk_environment(index, &manager, GIT_ACTOR, &reason, None);
                return;
            }
            GitChecked::Ready { migrated } => {
                self.slots[index].data.nmk.git_native = true;
                self.mark_workspace_store_dirty();
                if let Some(migrated) = migrated {
                    self.nmk_migrated(index, migrated);
                    let view = self.slots[index].nmk.get_or_insert_default();
                    view.git_checking = true;
                    view.migration_cleanup = true;
                    return;
                }
            }
        }
        self.nmk_finish_git_start(index);
    }

    /// Start cleanup only after the workspace writer saved every pending edit.
    /// Example: a saved branch-based ledger starts background removal of v1 refs.
    pub fn nmk_finalize_saved_migrations(&mut self) {
        for slot in &mut self.slots {
            let Some(view) = slot.nmk.as_mut() else {
                continue;
            };
            if !std::mem::take(&mut view.migration_cleanup) {
                continue;
            }
            let path = slot.data.path.clone();
            let tx = self.app_event_tx.clone();
            crate::task::spawn_on(&self.background_runtime, async move {
                let outcome = async {
                    let repo = nmk_worktree::repo_root(&path)
                        .await
                        .ok_or_else(|| anyhow::anyhow!("workspace repository disappeared"))?;
                    let dir = nmk_worktree::workspace_dir(&path)
                        .ok_or_else(|| anyhow::anyhow!("workspace NMK directory disappeared"))?;
                    let _trees = nmk_branch::lock_trees().await;
                    cleanup_legacy(&repo, &dir).await
                }
                .await
                .map_err(|error| format!("NMK migration cleanup failed: {error:#}"));
                (tx)(RuntimeEvent::MigrationCleaned(path, outcome));
            });
        }
    }

    /// Finish startup after cleanup, or pause with the error for recovery.
    /// Example: legacy refs removed -> unlock the Git gate for M and K.
    pub(super) fn nmk_migration_cleaned(&mut self, path: &Path, outcome: Result<(), String>) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        if let Some(view) = self.nmk_view_mut(path) {
            view.git_checking = false;
        }
        match outcome {
            Ok(()) => self.nmk_finish_git_start(index),
            Err(reason) => {
                let manager = self.nmk_pause_manager(index);
                self.pause_nmk_environment(index, &manager, GIT_ACTOR, &reason, None);
            }
        }
    }

    /// Open the Git gate after initialization, e.g. start queued dispatches on main.
    fn nmk_finish_git_start(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        if let Some(view) = self.nmk_view_mut(&path) {
            view.git_ready = true;
        }
        if self.slots[index].data.nmk.upgrade_dependencies() {
            self.mark_workspace_store_dirty();
            self.mark_nmk_topology_dirty(index);
        }
        // The start is one of the moments the shared checkout is looked at, and a deferred
        // check-off is tried.
        self.slots[index].nmk.get_or_insert_default().tick_retry = true;
        self.nmk_probe_repos(index);
        self.nmk_advance_all(index);
        // Recorded gate and landing runs go on before the lane picks its next job (G8).
        self.nmk_suite_resume(index);
        self.nmk_run_merge(index);
        // Managers with work and workers with open assignments start now, in either view.
        self.resume_nmk_workspace(index);
    }

    /// The manager whose tab shows a git pause, e.g. the open M, else m1.
    pub(super) fn nmk_pause_manager(&self, index: usize) -> String {
        let state = &self.slots[index].data.nmk;
        self.nmk_view(&self.slots[index].data.path)
            .and_then(|view| view.active_manager.clone())
            .filter(|id| state.managers.contains_key(id))
            .or_else(|| state.managers.keys().next().cloned())
            .unwrap_or_else(|| crate::nmk_model::FIRST_MANAGER.into())
    }

    /// Record the migration in the ledger: branches and deliveries, returns for what did not
    /// apply, v1 trees gone, accepted-but-unlanded changes queued for the trunk.
    fn nmk_migrated(&mut self, index: usize, migrated: Migrated) {
        let path = self.slots[index].data.path.clone();
        let mut rows = Vec::new();
        let mut returns: Vec<(String, String, String)> = Vec::new();
        let state = &mut self.slots[index].data.nmk;
        state.worktrees.clear();
        for lane in &mut state.lanes {
            lane.trial = None;
        }
        for done in &migrated.items {
            let item = &done.item;
            rows.push(
                json!({"change": item.change, "agent": item.worker, "branch": item.branch,
                "delivery": item.delivery.is_some(), "tree": item.tree.is_some(),
                "dropped": done.dropped, "conflict": done.conflict}),
            );
            let Some(change) = state.changes.get_mut(&item.change) else {
                continue;
            };
            if let Some(file) = &done.conflict {
                change.branches.remove(&item.worker);
                let text = format!(
                    "gsdv moved NMK to git branches. {}'s work on {} no longer applies on the trunk, so it goes back to {}: the v1 work is kept as a patch at {} (apply what still matters on the new branch, resolve, commit, deliver again).",
                    item.worker,
                    item.change,
                    item.worker,
                    file.display()
                );
                returns.push((item.change.clone(), item.worker.clone(), text));
                continue;
            }
            if let (Some((plan, _, _)), Some(head)) = (&item.delivery, &done.delivered)
                && let Some(delivery) = change.deliveries.get_mut(&item.worker)
            {
                *delivery = NmkDelivery {
                    plan: *plan,
                    branch: item.branch.clone(),
                    head: head.clone(),
                    tested_tree: None,
                    conflict: delivery.conflict,
                    legacy_base: None,
                };
            }
        }
        for change in state.changes.values_mut() {
            for delivery in change.deliveries.values_mut() {
                delivery.legacy_base = None;
            }
        }
        // Accepted before the upgrade and not yet written: they land now, in serial order.
        let mut landing: Vec<String> = state
            .changes
            .iter_mut()
            .filter_map(|(id, change)| {
                std::mem::take(&mut change.legacy_landing).then(|| id.clone())
            })
            .collect();
        landing.sort_by_key(|id| crate::nmk_scheduler::serial(id));
        state.land_queue.extend(landing);
        nmk_journal::record(
            &path,
            NmkEvent::Migrated,
            json!({"items": rows, "land_queue": state.land_queue}),
        );
        log::info!(
            "NMK migrated {} open items to branches ({} returned)",
            migrated.items.len(),
            returns.len()
        );
        self.mark_nmk_topology_dirty(index);
        for (change, worker, text) in returns {
            let in_review = self.slots[index]
                .data
                .nmk
                .changes
                .get(&change)
                .and_then(|c| c.pending_review())
                .is_some_and(|review| review.results.contains_key(&worker));
            if in_review || self.slots[index].data.nmk.landing(&change) {
                self.nmk_bounce(index, &change, &worker, &text, &text);
                continue;
            }
            let state = &mut self.slots[index].data.nmk;
            if state
                .changes
                .get(&change)
                .is_some_and(|c| c.results.contains_key(&worker))
            {
                state.reopen_conflict(&change, &worker, &text);
            }
            // M sees it in its next digest; the K hears it when it gets the change back.
            state.log_note(GSDV_ACTOR, &worker, Some(&change), &text);
            let plan = state.changes.get(&change).map(|c| c.plan_round());
            if state.active_assignment(&worker) == Some(change.as_str())
                && let Some(plan) = plan
            {
                self.nmk_notify(
                    index,
                    &worker,
                    None,
                    MailEntry::new(Some((&change, plan)), text),
                );
            }
        }
    }
}
