//! Worker worktrees and the in-order merge queue, driven from the UI drain.
//!
//! Git runs on the background runtime; the drain only records outcomes and
//! routes the result once its merge settled.
use super::*;
use crate::gui::nmk_mailbox::MailEntry;
use crate::gui::nmk_model::{NmkMergeJob, NmkMergeStatus, NmkWorktree};
use crate::gui::{nmk_scheduler, nmk_worktree};

/// Outcome of preparing a worktree: repository root and the tree, or `None` outside git.
pub(super) type WorktreeReady = Result<Option<(PathBuf, NmkWorktree)>, String>;
/// Outcome of one merge job, plus the rebased tree when a conflict was handed back.
pub(super) type MergeDone = Result<(NmkMergeStatus, Option<NmkWorktree>), String>;

impl GsdvGuiApp {
    /// Give `worker` a private worktree at the latest shared state before it starts.
    /// Example: first dispatch to k2 in a git workspace -> worktrees/k2 created, k2 starts there.
    pub(super) fn nmk_prepare_worktree(&mut self, index: usize, worker: &str) {
        let workspace = &self.workspaces[index];
        let path = workspace.path.clone();
        let state = &workspace.nmk;
        if !nmk_worktree::enabled() || state.agent_config(worker).work_dir.is_some() {
            return;
        }
        let view = self.nmk_views.entry(path.clone()).or_default();
        if matches!(view.repo, Some(None)) || view.worktree_pending.contains(worker) {
            return;
        }
        // Never reset a tree that still holds unmerged work or a running turn.
        if state.merge_queue.iter().any(|job| job.worker == worker)
            || view.live.get(worker).is_some_and(|live| live.busy)
            || state.changes.values().any(|c| {
                matches!(c.merges.get(worker), Some(NmkMergeStatus::Conflict { .. }))
                    && c.worker_has_open_assignment(worker)
            })
        {
            return;
        }
        if !state.worktrees.contains_key(worker)
            && state.worktrees.len() >= nmk_worktree::max_worktrees()
        {
            let victim = state
                .worktrees
                .keys()
                .find(|id| {
                    *id != worker
                        && nmk_scheduler::worker_free(state, id)
                        && !state.merge_queue.iter().any(|job| job.worker == **id)
                })
                .cloned();
            match victim {
                Some(victim) => self.nmk_remove_worktree(index, &victim),
                None => {
                    // Cap reached by busy workers: run in the shared checkout rather than block.
                    self.push_toast(
                        format!("{worker}: worktree cap reached; using the shared checkout"),
                        theme::danger(),
                    );
                    return;
                }
            }
        }
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        self.nmk_views
            .entry(path.clone())
            .or_default()
            .worktree_pending
            .insert(worker.to_owned());
        let tx = self.app_event_tx.clone();
        let worker = worker.to_owned();
        self.background_runtime.spawn(async move {
            let result: WorktreeReady = async {
                let Some(repo) = nmk_worktree::repo_root(&path).await else {
                    return Ok(None);
                };
                let subdir = path.strip_prefix(&repo).unwrap_or(Path::new("")).to_owned();
                let snapshot = nmk_worktree::snapshot(&repo, &dir).await?;
                let tree = nmk_worktree::prepare(&repo, &dir, &worker, &snapshot, &subdir).await?;
                // Awaited here: the K starts (and compiles) only after its cache is seeded.
                let sources = [path.clone(), repo.clone()];
                nmk_worktree::seed_build(&sources, &nmk_worktree::build_dir(&dir, &worker)).await;
                Ok(Some((repo, tree)))
            }
            .await
            .map_err(|error: anyhow::Error| format!("{error:#}"));
            let _ = tx.send(AppEvent::NmkWorktreeReady(path, worker, result));
        });
    }

    /// Install a prepared worktree and start or restart the K in it.
    /// Example: k2 ran in the shared checkout -> restarted in worktrees/k2 with its session.
    pub(super) fn nmk_worktree_ready(&mut self, path: &Path, worker: &str, result: WorktreeReady) {
        let Some(index) = self.workspaces.iter().position(|w| w.path == path) else {
            return;
        };
        let view = self.nmk_views.entry(path.to_owned()).or_default();
        view.worktree_pending.remove(worker);
        match result {
            Ok(Some((repo, tree))) => {
                view.repo = Some(Some(repo));
                let state = &mut self.workspaces[index].nmk;
                let moved = state
                    .worktrees
                    .get(worker)
                    .is_none_or(|old| old.cwd != tree.cwd);
                state.worktrees.insert(worker.to_owned(), tree);
                self.mark_workspace_store_dirty();
                if moved && self.nmk_host_running(index, worker) {
                    // The process cwd is fixed at launch; resume the same session in the new tree.
                    self.stop_nmk_node(index, worker);
                }
            }
            Ok(None) => view.repo = Some(None),
            Err(error) => {
                self.pause_nmk_for_delivery_failure(path, worker, &error);
                self.push_toast(format!("{worker} worktree: {error}"), theme::danger());
            }
        }
        let has_mail = self
            .nmk_views
            .get(path)
            .and_then(|view| view.mailboxes.get(worker))
            .is_some_and(|mailbox| mailbox.has_pending());
        if has_mail
            && !self.nmk_host_running(index, worker)
            && let Err(error) = self.start_nmk_node(index, worker)
        {
            self.push_toast(format!("{worker}: {error}"), theme::danger());
        }
        self.nmk_schedule_flush(path, worker);
    }

    /// Queue a result for merging when its K has a worktree, e.g. k2/c4 -> job 1. Returns false
    /// when the K works in the shared checkout and the result can be routed immediately.
    pub(super) fn nmk_queue_merge(
        &mut self,
        index: usize,
        change_id: &str,
        worker: &str,
        plan: u64,
    ) -> bool {
        let state = &mut self.workspaces[index].nmk;
        if !state.worktrees.contains_key(worker) {
            return false;
        }
        state
            .merge_queue
            .retain(|job| !(job.change_id == change_id && job.worker == worker));
        state.merge_queue.push_back(NmkMergeJob {
            change_id: change_id.to_owned(),
            worker: worker.to_owned(),
            plan,
        });
        if let Some(change) = state.changes.get_mut(change_id) {
            change
                .merges
                .insert(worker.to_owned(), NmkMergeStatus::Queued);
        }
        self.mark_workspace_store_dirty();
        self.nmk_run_merge(index);
        true
    }

    /// Start the oldest merge job if none is running, e.g. job c4/k2 -> git apply in background.
    pub(super) fn nmk_run_merge(&mut self, index: usize) {
        let path = self.workspaces[index].path.clone();
        if self.nmk_views.get(&path).is_some_and(|view| view.merging) {
            return;
        }
        let state = &mut self.workspaces[index].nmk;
        // Jobs of a superseded plan or a removed tree are dropped without a merge.
        while let Some(job) = state.merge_queue.front() {
            let current = nmk_scheduler::scope_current(state, &job.change_id, job.plan)
                && state.worktrees.contains_key(&job.worker);
            if current {
                break;
            }
            state.merge_queue.pop_front();
        }
        let Some(job) = state.merge_queue.front().cloned() else {
            return;
        };
        let tree = state.worktrees[&job.worker].clone();
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        self.nmk_views.entry(path.clone()).or_default().merging = true;
        let tx = self.app_event_tx.clone();
        let message = format!("{} plan {} by {}", job.change_id, job.plan, job.worker);
        self.background_runtime.spawn(async move {
            let result: MergeDone = async {
                let repo = nmk_worktree::repo_root(&path)
                    .await
                    .unwrap_or_else(|| path.clone());
                let status = nmk_worktree::merge(&repo, &tree, &message).await?;
                if matches!(status, NmkMergeStatus::Conflict { .. }) {
                    // Hand the K a tree that already contains the latest shared state.
                    let snapshot = nmk_worktree::snapshot(&repo, &dir).await?;
                    let rebased = nmk_worktree::rebase(&tree, &snapshot).await?;
                    return Ok((status, Some(rebased)));
                }
                Ok((status, None))
            }
            .await
            .map_err(|error: anyhow::Error| format!("{error:#}"));
            let _ = tx.send(AppEvent::NmkMerged(path, job, result));
        });
    }

    /// Record a merge outcome and route the result, e.g. Merged -> single-K review at N.
    pub(super) fn nmk_merged(&mut self, path: &Path, job: NmkMergeJob, result: MergeDone) {
        let Some(index) = self.workspaces.iter().position(|w| w.path == path) else {
            return;
        };
        self.nmk_views.entry(path.to_owned()).or_default().merging = false;
        let state = &mut self.workspaces[index].nmk;
        if state.merge_queue.front() == Some(&job) {
            state.merge_queue.pop_front();
        }
        self.mark_nmk_topology_dirty(index);
        let current =
            nmk_scheduler::scope_current(&self.workspaces[index].nmk, &job.change_id, job.plan);
        match result {
            Ok((status, rebased)) if current => {
                let state = &mut self.workspaces[index].nmk;
                if let Some(tree) = rebased {
                    state.worktrees.insert(job.worker.clone(), tree);
                }
                let change = state.changes.get_mut(&job.change_id).unwrap();
                change.merges.insert(job.worker.clone(), status.clone());
                if let NmkMergeStatus::Conflict { detail } = status {
                    // Reopen the assignment: the same K resolves and reports again.
                    change.results.remove(&job.worker);
                    change.evidence.remove(&job.worker);
                    let text = format!(
                        "merge conflict {} plan {}\nYour result does not apply to the shared checkout:\n{detail}\ngsdv merged the latest shared state into your worktree. Resolve the conflict markers, keep your change, then run `gsdv nmk result {} TEXT --plan {} --evidence CHECKLIST` again.",
                        job.change_id, job.plan, job.change_id, job.plan
                    );
                    self.nmk_notify(
                        index,
                        &job.worker,
                        None,
                        MailEntry::new(Some((&job.change_id, job.plan)), text),
                    );
                } else {
                    self.nmk_route_result(index, &job.change_id, &job.worker);
                }
            }
            Ok(_) => {}
            Err(error) => {
                self.pause_nmk_for_delivery_failure(path, &job.worker, &error);
                let manager = self.workspaces[index]
                    .nmk
                    .changes
                    .get(&job.change_id)
                    .map(|c| c.manager.clone());
                if let Some(manager) = manager {
                    self.nmk_notify(
                        index,
                        &manager,
                        None,
                        MailEntry::new(
                            Some((&job.change_id, job.plan)),
                            format!(
                                "merge failed for {} plan {} by {}: {error}",
                                job.change_id, job.plan, job.worker
                            ),
                        ),
                    );
                }
            }
        }
        self.nmk_run_merge(index);
    }

    /// Delete a worker's worktree and build cache in the background, e.g. after parking k4.
    pub(super) fn nmk_remove_worktree(&mut self, index: usize, worker: &str) {
        let path = self.workspaces[index].path.clone();
        if self.workspaces[index]
            .nmk
            .worktrees
            .remove(worker)
            .is_none()
        {
            return;
        }
        self.mark_workspace_store_dirty();
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let worker = worker.to_owned();
        self.background_runtime.spawn(async move {
            let repo = nmk_worktree::repo_root(&path).await.unwrap_or(path);
            let _ = nmk_worktree::remove(&repo, &dir, &worker).await;
        });
    }
}
