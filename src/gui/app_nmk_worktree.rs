//! Worker worktrees, driven from the UI drain: one active change per tree, the cap and its
//! queue, installation, removal and the processes left behind.
//!
//! Git runs on the background runtime; the drain only records outcomes.
use super::*;
use crate::gui::nmk_journal::NmkEvent;
use crate::gui::nmk_mailbox::MailEntry;
use crate::gui::nmk_model::NmkWorktree;
use crate::gui::nmk_worktree::{SeedReport, TreeStart};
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

/// A prepared worktree: repository root, the tree, how its build cache was seeded and the
/// files merging the latest snapshot left conflict markers in, e.g. ["src/a.rs"].
pub(super) type PreparedTree = (PathBuf, NmkWorktree, SeedReport, Vec<String>);

/// Outcome of preparing a worktree, or `None` outside git.
pub(super) type WorktreeReady = Result<Option<PreparedTree>, String>;

/// How a K's tree gets to its active change, decided from the ledger in the drain.
#[derive(Debug, Clone)]
struct TreePlan {
    /// The change the tree must hold, e.g. "c4".
    change: String,
    /// Change the existing tree holds now, set aside under its work ref first.
    save: Option<String>,
    /// Keep the current HEAD and only merge the latest snapshot in (the tree already holds it).
    in_place: bool,
    /// Plan of the change the tree is brought up to date for, e.g. 2.
    plan: u64,
}

impl GsdvGuiApp {
    /// Make sure `worker`'s tree holds its active change before it runs. Returns true when the
    /// K must wait: its tree is being prepared, or the cap is reached and it queues for a slot.
    /// A tree already on that change and plan with work in progress is kept as is; a tree
    /// whose change was delivered (a return, a conflict) or moved to a newer plan (an amend, a
    /// redispatch) merges the latest shared snapshot in place, so files added to the shared
    /// checkout since show up (I-31); any other tree is switched, its unfinished work set
    /// aside first.
    /// Example: 4th K with GSDV_NMK_MAX_WORKTREES=3 and no idle K -> queued, true.
    pub(super) fn nmk_prepare_worktree(&mut self, index: usize, worker: &str) -> bool {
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
        // The startup checks may still rewrite trees; they resume every K when done.
        if view.awaiting_tree(worker) || !view.trees_checked {
            return true;
        }
        let Some(change) = state.active_assignment(worker).map(str::to_owned) else {
            return false;
        };
        if let Some(tree) = state.worktrees.get(worker) {
            // Never touch a tree with an uncommitted result or a running turn.
            let busy = state.merge_queue.iter().any(|job| job.worker == worker)
                || view.live.get(worker).is_some_and(|live| live.busy);
            if busy {
                return false;
            }
            match tree.change.as_deref() {
                // A tree from before one-change-per-K: it holds this work; adopt it.
                None => {
                    let state = &mut self.workspaces[index].nmk;
                    if let Some(tree) = state.worktrees.get_mut(worker) {
                        tree.change = Some(change);
                    }
                    self.mark_workspace_store_dirty();
                    return false;
                }
                Some(held)
                    if held == change
                        && !tree.settled
                        && tree.plan == state.changes.get(&change).map(|c| c.plan_round()) =>
                {
                    return false;
                }
                _ => {}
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

    /// Ledger decision for the K's next tree operation, e.g. c4 returned while the tree still
    /// holds c4 -> in place; c6 after c4 -> switch, c4 set aside.
    fn nmk_tree_plan(&self, index: usize, worker: &str) -> Option<TreePlan> {
        let state = &self.workspaces[index].nmk;
        let change = state.active_assignment(worker)?.to_owned();
        let held = state.worktrees.get(worker).and_then(|t| t.change.clone());
        Some(TreePlan {
            in_place: held.as_deref() == Some(change.as_str()),
            save: held,
            plan: state.changes[&change].plan_round(),
            change,
        })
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

    /// An installed tree whose K has nothing left to lose: no open (or queued) work, no
    /// uncommitted result, no result that M or N is still ruling on (a return reuses the tree
    /// in place), and, when running, idle for at least `GSDV_NMK_EVICT_IDLE_SECS`. A K that is
    /// not running goes first, then the one idle longest.
    /// Example: k2 accepted and idle 5 min, k3 awaiting review -> k2.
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

    /// Create, switch or rebase `worker`'s tree in the background; the K starts when it is
    /// ready. Example: k2 moves from delivered c4 to c6 -> c4 saved, tree at the latest snapshot.
    fn nmk_spawn_worktree(&mut self, index: usize, worker: &str) {
        let path = self.workspaces[index].path.clone();
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let Some(plan) = self.nmk_tree_plan(index, worker) else {
            return;
        };
        let view = self.nmk_views.entry(path.clone()).or_default();
        view.worktree_pending.insert(worker.to_owned());
        view.statuses
            .insert(worker.to_owned(), "Preparing worktree…".into());
        nmk_journal::record(
            &path,
            NmkEvent::WorktreePrepare,
            json!({"agent": worker, "change": plan.change, "plan": plan.plan,
                "in_place": plan.in_place}),
        );
        let tx = self.app_event_tx.clone();
        let worker = worker.to_owned();
        self.background_runtime.spawn(async move {
            let result: WorktreeReady = async {
                let Some(repo) = nmk_worktree::repo_root(&path).await else {
                    return Ok(None);
                };
                let subdir = path.strip_prefix(&repo).unwrap_or(Path::new("")).to_owned();
                let snapshot = nmk_worktree::snapshot(&repo, &dir).await?;
                let tree_path = dir.join("worktrees").join(&worker);
                if let Some(held) = &plan.save
                    && tree_path.join(".git").exists()
                {
                    // Work of the change the tree held stays reachable under its work ref.
                    nmk_worktree::save_work(&tree_path, held, &worker).await?;
                }
                // Only the shared snapshot is ever merged in: what else a tree held would ship
                // as this change (I-36).
                let start = if plan.in_place {
                    TreeStart {
                        from: None,
                        onto: Some(snapshot),
                        plan: plan.plan,
                    }
                } else {
                    match nmk_worktree::work_head(&repo, &plan.change, &worker).await {
                        // Back to a change it worked on: its commits, then the latest snapshot.
                        Some(head) => TreeStart {
                            from: Some(head),
                            onto: Some(snapshot),
                            plan: plan.plan,
                        },
                        None => TreeStart {
                            from: Some(snapshot),
                            onto: None,
                            plan: plan.plan,
                        },
                    }
                };
                let (tree, markers) =
                    nmk_worktree::prepare(&repo, &dir, &worker, &start, &subdir, &plan.change)
                        .await?;
                // Awaited here: the K starts (and compiles) only after its cache is seeded.
                let sources = [path.clone(), repo.clone()];
                let build = nmk_worktree::build_dir(&dir, &worker);
                let seed = nmk_worktree::seed_build(&sources, &build).await;
                Ok(Some((repo, tree, seed, markers)))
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
                && state.active_assignment(&worker).is_some();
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
        let mut conflicted = None;
        match result {
            Ok(Some((repo, tree, seed, markers))) => {
                view.repo = Some(Some(repo));
                nmk_journal::record(
                    path,
                    NmkEvent::WorktreeReady,
                    json!({"agent": worker, "change": tree.change, "plan": tree.plan,
                        "base": tree.base, "seeded": seed.cloned, "skipped": seed.skipped,
                        "markers": markers}),
                );
                if !markers.is_empty()
                    && let Some(change) = tree.change.clone()
                {
                    conflicted = Some((change, tree.plan.unwrap_or_default(), markers));
                }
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
                    NmkEvent::WorktreeFailed,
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
            .active_assignment(worker)
            .is_some();
        if (has_mail || has_work)
            && !self.nmk_host_running(index, worker)
            && let Err(error) = self.start_nmk_node(index, worker)
        {
            self.push_toast(format!("{worker}: {error}"), theme::danger());
        }
        // After the start: a resumed K first gets its recovery summary, then these notes.
        if let Some(seed) = cold {
            self.nmk_report_seed(index, worker, &seed);
        }
        if let Some((change, plan, markers)) = conflicted {
            let text = format!(
                "gsdv merged the latest shared checkout into your worktree for {change} plan {plan}; conflict markers are left in: {}. Resolve them and keep your change.",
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
        state.log_note(crate::gui::nmk_model::GSDV_ACTOR, worker, None, &text);
        self.mark_workspace_store_dirty();
        // Not deduplicated: the same cold cache after every re-seed is news, not a replay.
        let entry = MailEntry {
            dedupe: false,
            ..MailEntry::new(None, text)
        };
        self.nmk_notify(index, worker, None, entry);
    }

    /// Release a worker's worktree, build cache and TMPDIR in the background, e.g. parking k4
    /// or evicting idle k2 for a queued K. A K still running there is stopped with everything
    /// it started, since its working directory is about to disappear. Its delivered and
    /// set-aside work stays under the work refs.
    pub(super) fn nmk_remove_worktree(&mut self, index: usize, worker: &str) {
        let path = self.workspaces[index].path.clone();
        if self.nmk_host_running(index, worker) {
            self.stop_nmk_node(index, worker);
            self.nmk_reap(index, Some(worker));
        }
        let removed = self.workspaces[index].nmk.worktrees.remove(worker);
        if removed.is_some() {
            self.mark_workspace_store_dirty();
        }
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        nmk_journal::record(&path, NmkEvent::WorktreeRemoved, json!({"agent": worker}));
        let worker = worker.to_owned();
        self.background_runtime.spawn(async move {
            if let Some(tree) = removed {
                let repo = nmk_worktree::repo_root(&path).await.unwrap_or(path);
                if let Some(change) = &tree.change
                    && !tree.settled
                {
                    // Unfinished work (e.g. a change amended away) survives the removal.
                    let _ = nmk_worktree::save_work(&tree.path, change, &worker).await;
                }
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
                NmkEvent::Reaped,
                json!({"agent": scope, "processes": processes}),
            );
        });
    }
}
