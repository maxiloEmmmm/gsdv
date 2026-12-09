//! Worker worktrees, driven from the UI drain: one active change per tree (its branch), the
//! cap and its queue, installation, removal and the processes left behind.
//!
//! Git runs on the background runtime; the drain only records outcomes.
use super::*;
use crate::nmk_branch::Switch;
use crate::nmk_journal::NmkEvent;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::NmkWorktree;
use crate::{nmk_branch, nmk_journal, nmk_procs, nmk_scheduler, nmk_worktree};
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

/// Outcome of preparing a worktree.
pub(super) type WorktreeReady = Result<(NmkWorktree, Vec<String>), String>;
impl<D: Default> WorkspaceRuntime<D> {
    /// Make sure `worker`'s tree is on the branch of its active change before it runs.
    /// Returns true when the K must wait: its tree is being prepared, or the cap is reached
    /// and it queues for a slot. A tree already on that change and plan is kept as is; a tree
    /// whose change moved to a newer plan (a return, an amend) or went back to its K merges
    /// the trunk in place, so files added to the trunk since show up (I-31); any other tree
    /// switches branch, its unfinished work committed as wip on its own branch first.
    /// Example: 4th K with GSDV_NMK_MAX_WORKTREES=3 and no idle K -> queued, true.
    pub(super) fn nmk_prepare_worktree(&mut self, index: usize, worker: &str) -> bool {
        let slot = &mut self.slots[index];
        let (workspace, view) = (&slot.data, slot.nmk.get_or_insert_default());
        let path = workspace.path.clone();
        let state = &workspace.nmk;
        // The git check (and migration) may still rebuild trees; it resumes every K when done.
        if view.awaiting_tree(worker) || !view.git_ready {
            return true;
        }
        let Some(change) = state.active_assignment(worker).map(str::to_owned) else {
            return false;
        };
        let plan = state.changes[&change].plan_round();
        if let Some(tree) = state.worktrees.get(worker) {
            // Never move a tree under a running turn; the K's idle edge retries.
            if view.live.get(worker).is_some_and(|live| live.busy) {
                return false;
            }
            if tree.change.as_deref() == Some(change.as_str()) && tree.plan == Some(plan) {
                return false;
            }
        } else if self.nmk_worktree_slots_used(index) >= nmk_worktree::max_worktrees() {
            match self.nmk_worktree_victim(index, worker) {
                Some(victim) => self.nmk_remove_worktree(index, &victim),
                None => {
                    let view = self.slots[index].nmk.get_or_insert_default();
                    view.worktree_queue.push_back(worker.to_owned());
                    let position = view.worktree_queue.len();
                    view.statuses.insert(
                        worker.to_owned(),
                        format!("Waiting for a free worktree (queue position {position})"),
                    );
                    nmk_journal::record(
                        &path,
                        NmkEvent::WorktreeQueued,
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

    /// Ledger decision for the K's next tree operation: its active change's branch and plan,
    /// e.g. c4 returned (plan 1) -> nmk/c4, merge the trunk.
    fn nmk_tree_switch(&mut self, index: usize, worker: &str) -> Option<Switch> {
        let state = &mut self.slots[index].data.nmk;
        let change = state.active_assignment(worker)?.to_owned();
        let branch = state.assign_branch(&change, worker)?;
        Some(Switch {
            plan: state.changes[&change].plan_round(),
            change,
            branch,
            // Only branches that existed before merge; a new one starts at the trunk head.
            merge_trunk: true,
        })
    }

    /// Worktrees that exist or are being created, e.g. 2 installed + 1 preparing -> 3.
    fn nmk_worktree_slots_used(&self, index: usize) -> usize {
        let workspace = &self.slots[index].data;
        let pending = self
            .nmk_view(&workspace.path)
            .map(|view| {
                view.worktree_pending
                    .iter()
                    .filter(|id| !workspace.nmk.worktrees.contains_key(*id))
                    .count()
            })
            .unwrap_or(0);
        workspace.nmk.worktrees.len() + pending
    }

    /// An installed tree whose K has nothing left to lose: no open (or queued) work, no
    /// uncommitted result, no result that M or N is still ruling on (a return reuses the tree
    /// in place), and, when running, idle for at least `GSDV_NMK_EVICT_IDLE_SECS`. A K that is
    /// not running goes first, then the one idle longest.
    /// Example: k2 accepted and idle 5 min, k3 awaiting review -> k2.
    fn nmk_worktree_victim(&self, index: usize, worker: &str) -> Option<String> {
        let state = &self.slots[index].data.nmk;
        let view = self.nmk_view(&self.slots[index].data.path);
        let min_idle = evict_idle();
        state
            .worktrees
            .keys()
            .filter(|id| {
                *id != worker
                    && nmk_scheduler::worker_free(state, id)
                    && !nmk_scheduler::awaiting_verdict(state, id)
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

    /// Create or switch `worker`'s tree onto its change's branch in the background (merging the
    /// trunk into an existing branch); the K starts when it is ready.
    /// Example: k2 moves from delivered c4 to c6 -> wip kept on nmk/c4, tree on new nmk/c6.
    fn nmk_spawn_worktree(&mut self, index: usize, worker: &str) {
        let path = self.slots[index].data.path.clone();
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let Some(trunk) = self.slots[index]
            .data
            .nmk
            .trunk
            .as_ref()
            .map(|t| t.branch.clone())
        else {
            return;
        };
        let Some(switch) = self.nmk_tree_switch(index, worker) else {
            return;
        };
        self.mark_workspace_store_dirty();
        let view = self.slots[index].nmk.get_or_insert_default();
        view.worktree_pending.insert(worker.to_owned());
        view.statuses
            .insert(worker.to_owned(), "Preparing worktree…".into());
        nmk_journal::record(
            &path,
            NmkEvent::WorktreePrepare,
            json!({"agent": worker, "change": switch.change, "plan": switch.plan,
                "branch": switch.branch}),
        );
        let tx = self.app_event_tx.clone();
        let worker = worker.to_owned();
        self.background_runtime.spawn(async move {
            let result: WorktreeReady = async {
                let repo = nmk_worktree::repo_root(&path)
                    .await
                    .ok_or_else(|| anyhow::anyhow!("the shared directory is no git repository"))?;
                let subdir = path.strip_prefix(&repo).unwrap_or(Path::new(""));
                nmk_branch::switch(&repo, &dir, &worker, &trunk, subdir, &switch).await
            }
            .await
            .map_err(|error: anyhow::Error| format!("{error:#}"));
            (tx)(RuntimeEvent::WorktreeReady(path, worker, result));
        });
    }

    /// Start queued Ks in order while slots are free, evicting idle Ks' trees when needed.
    /// Example: k3 delivered (free) and k4 queued -> k3's tree removed, k4's prepared.
    pub(super) fn nmk_drain_worktree_queue(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        if self.slots[index].data.nmk.environment_pause.is_some() {
            // Paused Ks may not start; the queue resumes with the workspace.
            return;
        }
        loop {
            let Some(worker) = self
                .nmk_view(&path)
                .and_then(|view| view.worktree_queue.front().cloned())
            else {
                return;
            };
            let state = &self.slots[index].data.nmk;
            let wanted = state.workers.get(&worker).is_some_and(|k| !k.parked)
                && !state.unhealthy.contains_key(&worker)
                && state.active_assignment(&worker).is_some();
            if wanted && self.nmk_worktree_slots_used(index) >= nmk_worktree::max_worktrees() {
                let Some(victim) = self.nmk_worktree_victim(index, &worker) else {
                    return;
                };
                self.nmk_remove_worktree(index, &victim);
            }
            let view = self.slots[index].nmk.get_or_insert_default();
            view.worktree_queue.pop_front();
            view.statuses.remove(&worker);
            if wanted {
                self.nmk_spawn_worktree(index, &worker);
            }
        }
    }

    /// Install a prepared worktree and start or restart the K in it.
    /// Example: k2 created on nmk/c4 -> started in worktrees/k2 with its session.
    pub(super) fn nmk_worktree_ready(&mut self, path: &Path, worker: &str, result: WorktreeReady) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        let view = self.slots[index].nmk.get_or_insert_default();
        view.worktree_pending.remove(worker);
        view.statuses.remove(worker);
        let mut conflicted = None;
        match result {
            Ok((tree, markers)) => {
                let branch = tree.change.as_ref().and_then(|change| {
                    self.slots[index]
                        .data
                        .nmk
                        .changes
                        .get(change)?
                        .branches
                        .get(worker)
                        .cloned()
                });
                nmk_journal::record(
                    path,
                    NmkEvent::WorktreeReady,
                    json!({"agent": worker, "change": tree.change, "plan": tree.plan,
                        "branch": branch,
                        "markers": markers}),
                );
                if !markers.is_empty()
                    && let Some(change) = tree.change.clone()
                {
                    conflicted = Some((change, tree.plan.unwrap_or_default(), markers));
                }
                let state = &mut self.slots[index].data.nmk;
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
            Err(error) => {
                nmk_journal::record(
                    path,
                    NmkEvent::WorktreeFailed,
                    json!({"agent": worker, "error": error}),
                );
                log::warn!("NMK worktree for {worker} failed: {error}");
                self.pause_nmk_for_delivery_failure(path, worker, &error);
                self.push_toast(format!("{worker} worktree: {error}"), ToastLevel::Error);
            }
        }
        let has_mail = self
            .nmk_view(path)
            .and_then(|view| view.mailboxes.get(worker))
            .is_some_and(|mailbox| mailbox.has_pending());
        // A K resumed after a restart has no mail yet; its open work is reason enough.
        let has_work = self.slots[index]
            .data
            .nmk
            .active_assignment(worker)
            .is_some();
        if (has_mail || has_work)
            && !self.nmk_host_running(index, worker)
            && let Err(error) = self.start_nmk_node(index, worker)
        {
            self.push_toast(format!("{worker}: {error}"), ToastLevel::Error);
        }
        // After the start: a resumed K first gets its recovery summary, then these notes.
        if let Some((change, plan, markers)) = conflicted {
            let text = format!(
                "gsdv merged the trunk into your branch for {change} plan {plan}; conflict markers are left in: {}. Resolve them, commit the merge and keep your change.",
                markers.join(", ")
            );
            self.nmk_notify(
                index,
                worker,
                None,
                MailEntry::new(Some((&change, plan)), text),
            );
        }
        self.nmk_schedule_flush(path, worker);
        self.nmk_drain_worktree_queue(index);
    }

    /// Release a worker's worktree and TMPDIR in the background, e.g. parking k4
    /// or evicting idle k2 for a queued K. A K still running there is stopped with everything
    /// it started, since its working directory is about to disappear. Its unfinished work is
    /// committed as wip on the change's branch first.
    pub(super) fn nmk_remove_worktree(&mut self, index: usize, worker: &str) {
        let path = self.slots[index].data.path.clone();
        if self.nmk_host_running(index, worker) {
            self.stop_nmk_node(index, worker);
            self.nmk_reap(index, Some(worker));
        }
        let removed = self.slots[index].data.nmk.worktrees.remove(worker);
        if removed.is_some() {
            self.mark_workspace_store_dirty();
        }
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        nmk_journal::record(&path, NmkEvent::WorktreeRemoved, json!({"agent": worker}));
        let worker = worker.to_owned();
        self.background_runtime.spawn(async move {
            if removed.is_some() {
                if let Some(repo) = nmk_worktree::repo_root(&path).await {
                    let _ = nmk_worktree::remove(&repo, &dir, &worker).await;
                }
            } else {
                // A K without a tree still owns its TMPDIR.
                let _ = tokio::fs::remove_dir_all(nmk_worktree::tmp_dir(&dir, &worker)).await;
            }
        });
    }

    /// Stop every process an agent (or, with `None`, the whole workspace) started, including
    /// detached ones, except the live generations. Example: pause -> k10's nohup'ed ruby killed.
    pub(super) fn nmk_reap(&mut self, index: usize, agent: Option<&str>) {
        let path = self.slots[index].data.path.clone();
        let prefixes = vec![match agent {
            Some(agent) => nmk_procs::agent_prefix(&path, agent),
            None => nmk_procs::workspace_prefix(&path),
        }];
        let keep: Vec<String> = self
            .nmk_view(&path)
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
                NmkEvent::Reaped,
                json!({"agent": scope, "processes": processes}),
            );
        });
    }
}
