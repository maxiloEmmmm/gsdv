//! Worker worktrees, their cap and queue, and the in-order merge queue, driven from the UI drain.
//!
//! Git runs on the background runtime; the drain only records outcomes and
//! routes the result once its merge settled.
use super::*;
use crate::gui::nmk_mailbox::MailEntry;
use crate::gui::nmk_model::{NmkMergeJob, NmkMergeStatus, NmkWorktree};
use crate::gui::nmk_worktree::SeedReport;
use crate::gui::{nmk_journal, nmk_procs, nmk_scheduler, nmk_worktree};
use serde_json::json;

/// Idle time before a running K's tree may be taken for a queued K, e.g.
/// `GSDV_NMK_EVICT_IDLE_SECS=30` -> 30 s (default 120).
fn evict_idle() -> Duration {
    Duration::from_secs(
        std::env::var("GSDV_NMK_EVICT_IDLE_SECS")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(120),
    )
}

/// Outcome of preparing a worktree: repository root, the tree and how its build cache was
/// seeded, or `None` outside git.
pub(super) type WorktreeReady = Result<Option<(PathBuf, NmkWorktree, SeedReport)>, String>;
/// Outcome of one merge job and the tree the next merge of that K starts from: the merged
/// commit after Merged/Empty, the rebased tree after a conflict.
pub(super) type MergeDone = Result<(NmkMergeStatus, NmkWorktree), String>;

impl GsdvGuiApp {
    /// Make sure `worker` has a private worktree before it runs. Returns true when the K must
    /// wait: its tree is being prepared, or the cap is reached and it queues for a free slot.
    /// `dispatched` is the change just assigned; an existing tree is then reset to the latest
    /// shared state unless it still holds other unfinished work.
    /// Example: 4th K with GSDV_NMK_MAX_WORKTREES=3 and no idle K -> queued, true.
    pub(super) fn nmk_prepare_worktree(
        &mut self,
        index: usize,
        worker: &str,
        dispatched: Option<&str>,
    ) -> bool {
        let workspace = &self.workspaces[index];
        let path = workspace.path.clone();
        let state = &workspace.nmk;
        if !nmk_worktree::enabled() || state.agent_config(worker).work_dir.is_some() {
            return false;
        }
        let view = self.nmk_views.entry(path.clone()).or_default();
        if matches!(view.repo, Some(None)) {
            return false;
        }
        if view.awaiting_tree(worker) {
            return true;
        }
        if state.worktrees.contains_key(worker) {
            // Never reset a tree that still holds unmerged work, a running turn or another
            // open assignment of this K: `checkout -f` + `clean` would discard it.
            let keep = dispatched.is_none()
                || state.merge_queue.iter().any(|job| job.worker == worker)
                || view.live.get(worker).is_some_and(|live| live.busy)
                || state.changes.iter().any(|(id, c)| {
                    c.worker_has_open_assignment(worker)
                        && (Some(id.as_str()) != dispatched
                            || matches!(
                                c.merges.get(worker),
                                Some(NmkMergeStatus::Conflict { .. })
                            ))
                });
            if keep {
                return false;
            }
        } else if self.nmk_worktree_slots_used(index) >= nmk_worktree::max_worktrees() {
            match self.nmk_worktree_victim(index, worker) {
                Some(victim) => self.nmk_remove_worktree(index, &victim),
                None => {
                    let view = self.nmk_views.entry(path.clone()).or_default();
                    view.worktree_queue.push_back(worker.to_owned());
                    let position = view.worktree_queue.len();
                    view.statuses.insert(
                        worker.to_owned(),
                        format!("Waiting for a free worktree (queue position {position})"),
                    );
                    nmk_journal::record(
                        &path,
                        "worktree_queued",
                        json!({"agent": worker, "position": position,
                            "cap": nmk_worktree::max_worktrees()}),
                    );
                    return true;
                }
            }
        }
        self.nmk_spawn_worktree(index, worker);
        true
    }

    /// Worktrees that exist or are being created, e.g. 2 installed + 1 preparing -> 3.
    fn nmk_worktree_slots_used(&self, index: usize) -> usize {
        let workspace = &self.workspaces[index];
        let pending = self
            .nmk_views
            .get(&workspace.path)
            .map(|view| {
                view.worktree_pending
                    .iter()
                    .filter(|id| !workspace.nmk.worktrees.contains_key(*id))
                    .count()
            })
            .unwrap_or(0);
        workspace.nmk.worktrees.len() + pending
    }

    /// An installed tree whose K has nothing left to lose: no open work, no merge, no result
    /// that M or N is still ruling on (it may come back to the same K), and, when running,
    /// idle for at least `GSDV_NMK_EVICT_IDLE_SECS`. A K that is not running goes first, then
    /// the one idle longest. Example: k2 accepted and idle 5 min, k3 awaiting review -> k2.
    fn nmk_worktree_victim(&self, index: usize, worker: &str) -> Option<String> {
        let state = &self.workspaces[index].nmk;
        let view = self.nmk_views.get(&self.workspaces[index].path);
        let min_idle = evict_idle();
        state
            .worktrees
            .keys()
            .filter(|id| {
                *id != worker
                    && nmk_scheduler::worker_free(state, id)
                    && !nmk_scheduler::awaiting_verdict(state, id)
                    && !state.merge_queue.iter().any(|job| job.worker == **id)
                    && view.is_none_or(|view| !view.worktree_pending.contains(*id))
            })
            .filter_map(|id| {
                // None = not running: nothing to interrupt. Otherwise how long it has idled.
                let idle = match view.and_then(|view| view.live.get(id)) {
                    None => None,
                    Some(live) if live.busy => return None,
                    Some(_) => {
                        let since = view.and_then(|view| view.idle_since.get(id))?;
                        let idle = since.elapsed();
                        if idle < min_idle {
                            return None;
                        }
                        Some(idle)
                    }
                };
                Some((idle, id))
            })
            .max_by_key(|(idle, _)| idle.map_or(Duration::MAX, |idle| idle))
            .map(|(_, id)| id.clone())
    }

    /// Create or reset `worker`'s tree in the background; the K starts when it is ready.
    fn nmk_spawn_worktree(&mut self, index: usize, worker: &str) {
        let path = self.workspaces[index].path.clone();
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let view = self.nmk_views.entry(path.clone()).or_default();
        view.worktree_pending.insert(worker.to_owned());
        view.statuses
            .insert(worker.to_owned(), "Preparing worktree…".into());
        nmk_journal::record(&path, "worktree_prepare", json!({"agent": worker}));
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
                let build = nmk_worktree::build_dir(&dir, &worker);
                let seed = nmk_worktree::seed_build(&sources, &build).await;
                Ok(Some((repo, tree, seed)))
            }
            .await
            .map_err(|error: anyhow::Error| format!("{error:#}"));
            let _ = tx.send(AppEvent::NmkWorktreeReady(path, worker, result));
        });
    }

    /// Start queued Ks in order while slots are free, evicting idle Ks' trees when needed.
    /// Example: k3 delivered (free) and k4 queued -> k3's tree removed, k4's prepared.
    pub(super) fn nmk_drain_worktree_queue(&mut self, index: usize) {
        let path = self.workspaces[index].path.clone();
        if self.workspaces[index].nmk.environment_pause.is_some() {
            // Paused Ks may not start; the queue resumes with the workspace.
            return;
        }
        loop {
            let Some(worker) = self
                .nmk_views
                .get(&path)
                .and_then(|view| view.worktree_queue.front().cloned())
            else {
                return;
            };
            let state = &self.workspaces[index].nmk;
            let wanted = state.workers.get(&worker).is_some_and(|k| !k.parked)
                && !state.unhealthy.contains_key(&worker)
                && state
                    .changes
                    .values()
                    .any(|change| change.worker_has_open_assignment(&worker));
            if wanted && self.nmk_worktree_slots_used(index) >= nmk_worktree::max_worktrees() {
                let Some(victim) = self.nmk_worktree_victim(index, &worker) else {
                    return;
                };
                self.nmk_remove_worktree(index, &victim);
            }
            let view = self.nmk_views.entry(path.clone()).or_default();
            view.worktree_queue.pop_front();
            view.statuses.remove(&worker);
            if wanted {
                self.nmk_spawn_worktree(index, &worker);
            }
        }
    }

    /// Install a prepared worktree and start or restart the K in it.
    /// Example: k2 ran in the shared checkout -> restarted in worktrees/k2 with its session.
    pub(super) fn nmk_worktree_ready(&mut self, path: &Path, worker: &str, result: WorktreeReady) {
        let Some(index) = self.workspaces.iter().position(|w| w.path == path) else {
            return;
        };
        let view = self.nmk_views.entry(path.to_owned()).or_default();
        view.worktree_pending.remove(worker);
        view.statuses.remove(worker);
        let mut cold = None;
        match result {
            Ok(Some((repo, tree, seed))) => {
                view.repo = Some(Some(repo));
                nmk_journal::record(
                    path,
                    "worktree_ready",
                    json!({"agent": worker, "base": tree.base, "seeded": seed.cloned,
                        "skipped": seed.skipped}),
                );
                let state = &mut self.workspaces[index].nmk;
                let moved = state
                    .worktrees
                    .get(worker)
                    .is_none_or(|old| old.cwd != tree.cwd);
                state.worktrees.insert(worker.to_owned(), tree);
                self.mark_workspace_store_dirty();
                cold = (!seed.skipped.is_empty()).then_some(seed);
                if moved && self.nmk_host_running(index, worker) {
                    // The process cwd is fixed at launch; resume the same session in the new tree.
                    self.stop_nmk_node(index, worker);
                }
            }
            Ok(None) => view.repo = Some(None),
            Err(error) => {
                nmk_journal::record(
                    path,
                    "worktree_failed",
                    json!({"agent": worker, "error": error}),
                );
                log::warn!("NMK worktree for {worker} failed: {error}");
                self.pause_nmk_for_delivery_failure(path, worker, &error);
                self.push_toast(format!("{worker} worktree: {error}"), theme::danger());
            }
        }
        let has_mail = self
            .nmk_views
            .get(path)
            .and_then(|view| view.mailboxes.get(worker))
            .is_some_and(|mailbox| mailbox.has_pending());
        // A K resumed after a restart has no mail yet; its open work is reason enough.
        let has_work = self.workspaces[index]
            .nmk
            .changes
            .values()
            .any(|change| change.worker_has_open_assignment(worker));
        if (has_mail || has_work)
            && !self.nmk_host_running(index, worker)
            && let Err(error) = self.start_nmk_node(index, worker)
        {
            self.push_toast(format!("{worker}: {error}"), theme::danger());
        }
        // After the start: a resumed K first gets its recovery summary, then this note.
        if let Some(seed) = cold {
            self.nmk_report_seed(index, worker, &seed);
        }
        self.nmk_schedule_flush(path, worker);
        self.nmk_drain_worktree_queue(index);
    }

    /// Make a partly cold build cache visible: log, journal, a toast, and a CC note in M's next
    /// digest plus a line for the K itself. Example: debug/examples is a mount -> skipped.
    fn nmk_report_seed(&mut self, index: usize, worker: &str, seed: &SeedReport) {
        let text = format!(
            "build cache for {worker} seeded from target/ without: {}. Builds touching these start cold.",
            seed.skipped.join("; ")
        );
        log::warn!("NMK {text}");
        self.push_toast(text.clone(), theme::danger());
        let state = &mut self.workspaces[index].nmk;
        state.log_note("gsdv", worker, None, &text);
        self.mark_workspace_store_dirty();
        // Not deduplicated: the same cold cache after every re-seed is news, not a replay.
        let entry = MailEntry {
            dedupe: false,
            ..MailEntry::new(None, text)
        };
        self.nmk_notify(index, worker, None, entry);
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
        // Changes of this K already in the shared checkout, to migrate a tree whose base
        // predates the base-advancing fix (it would conflict on its own earlier merge).
        let merged: Vec<String> = state
            .changes
            .iter()
            .filter(|(_, change)| {
                matches!(
                    change.merges.get(&job.worker),
                    Some(NmkMergeStatus::Merged { .. } | NmkMergeStatus::Empty)
                )
            })
            .map(|(id, _)| id.clone())
            .collect();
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
                let (status, tree) = nmk_worktree::merge(&repo, &tree, &message, &merged).await?;
                if matches!(status, NmkMergeStatus::Conflict { .. }) {
                    // Hand the K a tree that already contains the latest shared state.
                    let snapshot = nmk_worktree::snapshot(&repo, &dir).await?;
                    let rebased = nmk_worktree::rebase(&tree, &snapshot).await?;
                    return Ok((status, rebased));
                }
                Ok((status, tree))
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
        if let Ok((status, tree)) = &result {
            // Even for a superseded plan: once applied, the next diff must start after it.
            if state.worktrees.contains_key(&job.worker) {
                state.worktrees.insert(job.worker.clone(), tree.clone());
            }
            let (outcome, files) = match status {
                NmkMergeStatus::Merged { files } => ("merged", files.len()),
                NmkMergeStatus::Empty => ("empty", 0),
                NmkMergeStatus::Conflict { .. } => ("conflict", 0),
                NmkMergeStatus::Queued => ("queued", 0),
            };
            nmk_journal::record(
                path,
                "merge",
                json!({"agent": job.worker, "change": job.change_id, "plan": job.plan,
                    "outcome": outcome, "files": files}),
            );
        }
        self.mark_nmk_topology_dirty(index);
        let current =
            nmk_scheduler::scope_current(&self.workspaces[index].nmk, &job.change_id, job.plan);
        match result {
            Ok((status, _)) if current => {
                let state = &mut self.workspaces[index].nmk;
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
                nmk_journal::record(
                    path,
                    "merge_failed",
                    json!({"agent": job.worker, "change": job.change_id, "error": error}),
                );
                log::warn!(
                    "NMK merge of {} by {} failed: {error}",
                    job.change_id,
                    job.worker
                );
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
        // The K may be free now, and a queued K can take its slot.
        self.nmk_drain_worktree_queue(index);
    }

    /// Release a worker's worktree, build cache and TMPDIR in the background, e.g. parking k4
    /// or evicting idle k2 for a queued K. A K still running there is stopped with everything
    /// it started, since its working directory is about to disappear.
    pub(super) fn nmk_remove_worktree(&mut self, index: usize, worker: &str) {
        let path = self.workspaces[index].path.clone();
        if self.nmk_host_running(index, worker) {
            self.stop_nmk_node(index, worker);
            self.nmk_reap(index, Some(worker));
        }
        let had_tree = self.workspaces[index]
            .nmk
            .worktrees
            .remove(worker)
            .is_some();
        if had_tree {
            self.mark_workspace_store_dirty();
        }
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        nmk_journal::record(&path, "worktree_removed", json!({"agent": worker}));
        let worker = worker.to_owned();
        self.background_runtime.spawn(async move {
            if had_tree {
                let repo = nmk_worktree::repo_root(&path).await.unwrap_or(path);
                let _ = nmk_worktree::remove(&repo, &dir, &worker).await;
            } else {
                // A K without a tree (shared checkout) still owns its TMPDIR.
                let _ = tokio::fs::remove_dir_all(nmk_worktree::tmp_dir(&dir, &worker)).await;
            }
        });
    }

    /// Stop every process an agent (or, with `None`, the whole workspace) started, including
    /// detached ones, except the live generations. Example: pause -> k10's nohup'ed ruby killed.
    pub(super) fn nmk_reap(&mut self, index: usize, agent: Option<&str>) {
        let path = self.workspaces[index].path.clone();
        let prefixes = vec![match agent {
            Some(agent) => nmk_procs::agent_prefix(&path, agent),
            None => nmk_procs::workspace_prefix(&path),
        }];
        let keep: Vec<String> = self
            .nmk_views
            .get(&path)
            .map(|view| {
                view.live
                    .iter()
                    .map(|(id, live)| nmk_procs::marker(&path, id, live.generation))
                    .collect()
            })
            .unwrap_or_default();
        let scope = agent.unwrap_or("*").to_owned();
        self.background_runtime.spawn(async move {
            let stopped = nmk_procs::stop_marked(prefixes, keep).await;
            if stopped.is_empty() {
                return;
            }
            log::info!(
                "NMK stopped {} leftover processes of {scope}",
                stopped.len()
            );
            let processes: Vec<String> = stopped
                .iter()
                .map(|(pid, name)| format!("{pid} {name}"))
                .collect();
            nmk_journal::record(
                &path,
                "reaped",
                json!({"agent": scope, "processes": processes}),
            );
        });
    }
}
