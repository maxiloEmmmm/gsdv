//! The integration lane, driven from the UI drain: commit a K's result into the integration
//! worktree, land an accepted change in the shared checkout, and rebuild the integration
//! worktree when what it should hold changed. One job at a time, in the background.
//!
//! Priority: landings, then results in arrival order, then a rebuild. The ledger says what
//! the integration worktree should hold; the lane converges on it (level-driven), so a
//! verdict, an amend or a restart only has to ask the lane to run.
use super::*;
use crate::gui::nmk_integration::{self, Conflict, Entry, Landed, Synced};
use crate::gui::nmk_journal::NmkEvent;
use crate::gui::nmk_mailbox::MailEntry;
use crate::gui::nmk_model::{
    NmkDelivery, NmkIntegrated, NmkMergeJob, NmkMergeStatus, NmkState, NmkWorktree,
};
use crate::gui::nmk_startup::StartupStep;
use crate::gui::nmk_worktree::Committed;
use crate::gui::{nmk_journal, nmk_scheduler, nmk_worktree};
use serde_json::json;

/// Pause after a failed lane job before the next try, e.g. git refused a write.
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// What committing a K's result came to, written as the `merge` row's `outcome`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MergeOutcome {
    /// The patch is in the integration worktree.
    Integrated,
    /// The K changed nothing.
    Empty,
    /// The patch does not apply on the shared checkout itself.
    Conflict,
    /// The K's tree still holds conflict markers; nothing was committed.
    Markers,
    /// The patch applies on the shared checkout but overlaps other pending deliveries.
    Waiting,
}

impl MergeOutcome {
    /// Journal value, e.g. Markers -> "markers".
    fn as_str(self) -> &'static str {
        match self {
            Self::Integrated => "integrated",
            Self::Empty => "empty",
            Self::Conflict => "conflict",
            Self::Markers => "markers",
            Self::Waiting => "waiting",
        }
    }
}

/// One unit of lane work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum LaneJob {
    /// Commit a K's result and add its patch to the integration worktree.
    Result(NmkMergeJob),
    /// Write an accepted change into the shared checkout, e.g. "c4".
    Land(String),
    /// Bring the integration worktree in line with the ledger and the shared checkout.
    Sync,
}

/// What a lane job produced; each part is present when the job got that far.
#[derive(Debug, Default)]
pub(super) struct LaneOutput {
    /// The K's commit for a result.
    committed: Option<Committed>,
    /// The K's tree afterwards (the latest snapshot merged in after a conflict).
    tree: Option<NmkWorktree>,
    /// Landing outcome.
    landed: Option<Landed>,
    /// Integration rebuild outcome.
    synced: Option<Synced>,
}

/// Outcome of one lane job, or git's error.
pub(super) type LaneDone = Result<LaneOutput, String>;

/// Deliveries the integration worktree should hold, in its current order then newcomers by
/// change: current-plan results integrated (or waiting to be) on changes not yet accepted.
/// Example: c4/k2 integrated, c6/k3 returned -> [c4/k2].
fn integration_entries(state: &NmkState) -> Vec<Entry> {
    let order: Vec<(&str, &str)> = state
        .integration
        .iter()
        .flat_map(|integration| integration.entries.iter())
        .map(|entry| (entry.change_id.as_str(), entry.worker.as_str()))
        .collect();
    let mut entries: Vec<(usize, u64, Entry)> = Vec::new();
    for (id, change) in &state.changes {
        if change.accepted() {
            continue;
        }
        for (worker, status) in &change.merges {
            let Some(delivery) = change.deliveries.get(worker) else {
                continue;
            };
            // Waiting ones are retried on every rebuild, after the integrated ones.
            if !matches!(
                status,
                NmkMergeStatus::Integrated { .. } | NmkMergeStatus::Waiting { .. }
            ) || delivery.plan != change.plan_round()
            {
                continue;
            }
            let position = order
                .iter()
                .position(|(c, w)| c == id && w == worker)
                .unwrap_or(usize::MAX);
            entries.push((
                position,
                nmk_scheduler::serial(id),
                Entry {
                    change_id: id.clone(),
                    worker: worker.clone(),
                    plan: delivery.plan,
                    base: delivery.base.clone(),
                    head: delivery.head.clone(),
                },
            ));
        }
    }
    entries.sort_by(|a, b| (a.0, a.1, &a.2.worker).cmp(&(b.0, b.1, &b.2.worker)));
    entries.into_iter().map(|(_, _, entry)| entry).collect()
}

/// Patches of one change's accepted round, e.g. c4 round 2 by k2 and k3.
fn landing_entries(state: &NmkState, change_id: &str) -> Vec<Entry> {
    let Some(change) = state.changes.get(change_id) else {
        return Vec::new();
    };
    let Some(review) = change.reviews.last() else {
        return Vec::new();
    };
    review
        .results
        .keys()
        .filter(|worker| {
            matches!(
                change.merges.get(*worker),
                Some(NmkMergeStatus::Integrated { .. })
            )
        })
        .filter_map(|worker| {
            let delivery = change.deliveries.get(worker)?;
            Some(Entry {
                change_id: change_id.to_owned(),
                worker: worker.clone(),
                plan: delivery.plan,
                base: delivery.base.clone(),
                head: delivery.head.clone(),
            })
        })
        .collect()
}

impl GsdvGuiApp {
    /// Queue a result for the lane when its K has a worktree, e.g. k2/c4 -> job 1. Returns false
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

    /// Begin landing an accepted change whose round has integrated patches; false when there
    /// is nothing to write (no private worktrees, or patches from before the integration
    /// worktree that already reached the shared checkout). Example: c4 accepted -> landing.
    pub(super) fn nmk_start_landing(&mut self, index: usize, change_id: &str) -> bool {
        let state = &mut self.workspaces[index].nmk;
        if landing_entries(state, change_id).is_empty() {
            return false;
        }
        if let Some(change) = state.changes.get_mut(change_id) {
            change.landing = true;
        }
        nmk_journal::record(
            &self.workspaces[index].path,
            NmkEvent::Landing,
            json!({"change": change_id}),
        );
        self.mark_workspace_store_dirty();
        self.nmk_run_merge(index);
        true
    }

    /// Whether the integration worktree differs from what the ledger wants, or was not
    /// checked since gsdv started. Example: c6 returned while integrated -> true.
    fn nmk_integration_stale(&self, index: usize) -> bool {
        let state = &self.workspaces[index].nmk;
        let wanted: Vec<NmkIntegrated> =
            integration_entries(state).iter().map(Entry::key).collect();
        let held = state
            .integration
            .as_ref()
            .map(nmk_integration::tried)
            .unwrap_or_default();
        let checked = self
            .nmk_views
            .get(&self.workspaces[index].path)
            .is_some_and(|view| view.integration_checked);
        wanted != held || (!checked && (state.integration.is_some() || !wanted.is_empty()))
    }

    /// Start the next lane job if none is running: a landing, else the oldest result, else a
    /// rebuild when the integration worktree is stale. Example: job c4/k2 -> commit + rebuild.
    pub(super) fn nmk_run_merge(&mut self, index: usize) {
        let path = self.workspaces[index].path.clone();
        if self.workspaces[index].nmk.environment_pause.is_some() {
            // Nothing writes to disk while paused (the disk guard may be why).
            return;
        }
        if !self.nmk_trees_ready(index) {
            // A commit now would record CRLF the old checkout wrote; the repair reruns this.
            return;
        }
        if self.nmk_views.get(&path).is_some_and(|view| {
            view.merging
                || matches!(view.repo, Some(None))
                || view.lane_retry_at.is_some_and(|at| Instant::now() < at)
        }) {
            return;
        }
        let state = &mut self.workspaces[index].nmk;
        // Jobs of a superseded plan or a removed tree are dropped without a commit.
        while let Some(job) = state.merge_queue.front() {
            let current = nmk_scheduler::scope_current(state, &job.change_id, job.plan)
                && state.worktrees.contains_key(&job.worker);
            if current {
                break;
            }
            state.merge_queue.pop_front();
        }
        let landing = state
            .changes
            .iter()
            .filter(|(_, change)| change.landing)
            .min_by_key(|(id, _)| nmk_scheduler::serial(id))
            .map(|(id, _)| id.clone());
        let job = if let Some(change) = landing {
            LaneJob::Land(change)
        } else if let Some(job) = state.merge_queue.front() {
            LaneJob::Result(job.clone())
        } else if self.nmk_integration_stale(index) {
            LaneJob::Sync
        } else {
            return;
        };
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let state = &self.workspaces[index].nmk;
        let entries = integration_entries(state);
        let current = state.integration.clone();
        let input = match &job {
            LaneJob::Result(job) => {
                let tree = state.worktrees[&job.worker].clone();
                // Other changes of this K already in the shared checkout, to migrate a tree
                // whose base predates per-change bases (it would re-send that work).
                let merged: Vec<String> = state
                    .changes
                    .iter()
                    .filter(|(id, change)| {
                        **id != job.change_id
                            && matches!(
                                change.merges.get(&job.worker),
                                Some(NmkMergeStatus::Merged { .. } | NmkMergeStatus::Empty)
                            )
                    })
                    .map(|(id, _)| id.clone())
                    .collect();
                Some((tree, merged))
            }
            _ => None,
        };
        let landed = match &job {
            LaneJob::Land(change) => landing_entries(state, change),
            _ => Vec::new(),
        };
        let view = self.nmk_views.entry(path.clone()).or_default();
        view.merging = true;
        let tx = self.app_event_tx.clone();
        // Until the first lane pass after a start, its work shows in the status area.
        let startup = (!view.integration_checked).then(|| {
            let step = if matches!(job, LaneJob::Land(_)) {
                StartupStep::Landing
            } else {
                StartupStep::Integration
            };
            super::app_nmk_repair::startup_progress(tx.clone(), path.clone(), step)
        });
        if let Some(report) = &startup {
            let item = match &job {
                LaneJob::Land(change) => change.clone(),
                LaneJob::Result(job) => format!("{}/{}", job.change_id, job.worker),
                LaneJob::Sync => String::new(),
            };
            report(0, 0, &item);
        }
        let lane = job.clone();
        self.background_runtime.spawn(async move {
            let quiet = |_: usize, _: usize, _: &str| {};
            let progress: nmk_integration::Progress<'_> = match &startup {
                Some(report) => report,
                None => &quiet,
            };
            let result: Result<LaneOutput, anyhow::Error> = async {
                let repo = nmk_worktree::repo_root(&path)
                    .await
                    .unwrap_or_else(|| path.clone());
                let mut out = LaneOutput::default();
                match &lane {
                    LaneJob::Result(job) => {
                        let (tree, merged) = input.expect("result input");
                        let message =
                            format!("{} plan {} by {}", job.change_id, job.plan, job.worker);
                        let committed = nmk_worktree::commit_result(
                            &repo,
                            &dir,
                            &tree,
                            &job.change_id,
                            &job.worker,
                            &message,
                            &merged,
                        )
                        .await?;
                        if let Committed::Contested { tree, .. } = &committed {
                            out.tree = Some(tree.clone());
                        }
                        if let Committed::Done { tree, head, files } = &committed {
                            out.tree = Some(tree.clone());
                            if !files.is_empty() {
                                let mut wanted: Vec<Entry> = entries
                                    .into_iter()
                                    .filter(|e| {
                                        !(e.change_id == job.change_id && e.worker == job.worker)
                                    })
                                    .collect();
                                wanted.push(Entry {
                                    change_id: job.change_id.clone(),
                                    worker: job.worker.clone(),
                                    plan: job.plan,
                                    base: tree.base.clone(),
                                    head: head.clone(),
                                });
                                let synced = nmk_integration::sync(
                                    &repo,
                                    &dir,
                                    &path,
                                    current.as_ref(),
                                    &wanted,
                                    progress,
                                )
                                .await?;
                                let rejected = synced.conflicts.iter().find(|c| {
                                    c.change_id == job.change_id && c.worker == job.worker
                                });
                                if rejected.is_some_and(|c| !c.alone) {
                                    // It conflicts with the shared checkout itself: merge the
                                    // latest snapshot (only accepted work) for the K to resolve.
                                    // Pending deliveries never enter a K's tree (I-36); a patch
                                    // that only overlaps them waits for their verdict instead.
                                    let snapshot = synced.integration.base.clone();
                                    out.tree = Some(nmk_worktree::rebase(tree, &snapshot).await?);
                                }
                                out.synced = Some(synced);
                            }
                        }
                        out.committed = Some(committed);
                    }
                    LaneJob::Land(change) => {
                        out.landed =
                            Some(nmk_integration::land(&repo, &dir, change, &landed).await?);
                        let synced = nmk_integration::sync(
                            &repo,
                            &dir,
                            &path,
                            current.as_ref(),
                            &entries,
                            progress,
                        )
                        .await?;
                        out.synced = Some(synced);
                    }
                    LaneJob::Sync => {
                        let synced = nmk_integration::sync(
                            &repo,
                            &dir,
                            &path,
                            current.as_ref(),
                            &entries,
                            progress,
                        )
                        .await?;
                        out.synced = Some(synced);
                    }
                }
                Ok(out)
            }
            .await;
            let result = result.map_err(|error| format!("{error:#}"));
            let _ = tx.send(AppEvent::NmkMerged(path, lane, result));
        });
    }

    /// Apply a lane outcome, e.g. a result integrated -> routed to N; a landing done -> the
    /// change is in the shared checkout and its dependents are told.
    pub(super) fn nmk_merged(&mut self, path: &Path, job: LaneJob, result: LaneDone) {
        let Some(index) = self.workspaces.iter().position(|w| w.path == path) else {
            return;
        };
        let view = self.nmk_views.entry(path.to_owned()).or_default();
        view.merging = false;
        // A startup lane step is over; the next job (still before the first full pass)
        // announces itself again.
        if view.startup.as_ref().is_some_and(|task| {
            matches!(task.step, StartupStep::Landing | StartupStep::Integration)
        }) {
            view.startup = None;
        }
        if let LaneJob::Result(result_job) = &job
            && self.workspaces[index].nmk.merge_queue.front() == Some(result_job)
        {
            self.workspaces[index].nmk.merge_queue.pop_front();
        }
        self.mark_nmk_topology_dirty(index);
        match result {
            Ok(mut out) => {
                self.nmk_views
                    .entry(path.to_owned())
                    .or_default()
                    .lane_retry_at = None;
                let own = match &job {
                    LaneJob::Result(job) => Some((job.change_id.clone(), job.worker.clone())),
                    _ => None,
                };
                if let (Some((_, worker)), Some(tree)) = (&own, out.tree.take()) {
                    // First, so a bounce below plans the K's next tree from what it is now
                    // (even for a superseded plan).
                    let state = &mut self.workspaces[index].nmk;
                    if state.worktrees.contains_key(worker) {
                        state.worktrees.insert(worker.clone(), tree);
                    }
                }
                // Why the integration refused the result just committed, if it did.
                let mut rejection = None;
                if let Some(synced) = out.synced.take() {
                    rejection = own.as_ref().and_then(|(change, worker)| {
                        synced
                            .conflicts
                            .iter()
                            .find(|c| &c.change_id == change && &c.worker == worker)
                            .cloned()
                    });
                    let own = own.as_ref().map(|(c, w)| (c.as_str(), w.as_str()));
                    self.nmk_apply_synced(index, synced, own);
                }
                match job {
                    LaneJob::Result(job) => self.nmk_result_committed(index, &job, out, rejection),
                    LaneJob::Land(change) => {
                        if let Some(landed) = out.landed {
                            self.nmk_landed(index, &change, landed);
                        }
                    }
                    LaneJob::Sync => {}
                }
            }
            Err(error) => self.nmk_lane_failed(index, &job, &error),
        }
        self.nmk_run_merge(index);
        // The K may be free now, and a queued K can take its slot.
        self.nmk_drain_worktree_queue(index);
    }

    /// Record a lane error: journal, log, back off, pause on a full disk; a failed result
    /// also tells its M. Example: git index.lock held -> retried after 30 s.
    fn nmk_lane_failed(&mut self, index: usize, job: &LaneJob, error: &str) {
        let path = self.workspaces[index].path.clone();
        let (actor, change) = match job {
            LaneJob::Result(job) => (job.worker.clone(), Some(job.change_id.clone())),
            LaneJob::Land(change) => (
                crate::gui::nmk_model::GSDV_ACTOR.to_owned(),
                Some(change.clone()),
            ),
            LaneJob::Sync => (crate::gui::nmk_model::GSDV_ACTOR.to_owned(), None),
        };
        nmk_journal::record(
            &path,
            NmkEvent::MergeFailed,
            json!({"agent": actor, "change": change, "job": format!("{job:?}"), "error": error}),
        );
        log::warn!("NMK integration job {job:?} failed: {error}");
        self.nmk_views
            .entry(path.clone())
            .or_default()
            .lane_retry_at = Some(Instant::now() + RETRY_AFTER);
        self.pause_nmk_for_delivery_failure(&path, &actor, error);
        let LaneJob::Result(job) = job else {
            self.push_toast(format!("NMK integration: {error}"), theme::danger());
            return;
        };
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

    /// Install a rebuilt integration worktree. Waiting deliveries that got in route now;
    /// deliveries left out only because other pending ones overlap them wait; the rest went
    /// stale and go back to their K (`rejected` is the result just committed, which its caller
    /// handles). Example: the user edited src/a.rs in the shared checkout -> c4/k2 bounced.
    fn nmk_apply_synced(&mut self, index: usize, synced: Synced, rejected: Option<(&str, &str)>) {
        let path = self.workspaces[index].path.clone();
        let view = self.nmk_views.entry(path.clone()).or_default();
        view.integration_checked = true;
        nmk_journal::record(
            &path,
            NmkEvent::Integration,
            json!({"base": synced.integration.base, "head": synced.integration.head,
                "entries": synced.integration.entries.iter()
                    .map(|e| format!("{}/{}", e.change_id, e.worker)).collect::<Vec<_>>(),
                "conflicts": synced.conflicts.iter()
                    .map(|c| format!("{}/{}", c.change_id, c.worker)).collect::<Vec<_>>(),
                "waiting": synced.conflicts.iter().filter(|c| c.alone)
                    .map(|c| format!("{}/{}", c.change_id, c.worker)).collect::<Vec<_>>()}),
        );
        if let Some(seed) = synced.seed.filter(|seed| !seed.skipped.is_empty()) {
            log::warn!(
                "NMK integration build cache seeded without: {}",
                seed.skipped.join("; ")
            );
        }
        let state = &mut self.workspaces[index].nmk;
        state.integration = Some(synced.integration);
        // Waiting deliveries the rebuild let in: integrated now, routed below.
        let mut admitted = Vec::new();
        for (change_id, worker, files) in synced.applied {
            if let Some(change) = state.changes.get_mut(&change_id)
                && matches!(
                    change.merges.get(&worker),
                    Some(NmkMergeStatus::Waiting { .. })
                )
            {
                change
                    .merges
                    .insert(worker.clone(), NmkMergeStatus::Integrated { files });
                admitted.push((change_id, worker));
            }
        }
        self.mark_workspace_store_dirty();
        for conflict in synced.conflicts {
            if rejected == Some((conflict.change_id.as_str(), conflict.worker.as_str())) {
                continue;
            }
            let state = &mut self.workspaces[index].nmk;
            let in_review = state
                .changes
                .get(&conflict.change_id)
                .is_some_and(|change| {
                    change
                        .pending_review()
                        .is_some_and(|review| review.results.contains_key(&conflict.worker))
                });
            if conflict.alone && !in_review {
                // Only other pending deliveries are in the way: wait for their verdict.
                if let Some(change) = state.changes.get_mut(&conflict.change_id) {
                    change.merges.insert(
                        conflict.worker.clone(),
                        NmkMergeStatus::Waiting {
                            behind: conflict.behind.clone(),
                        },
                    );
                }
                continue;
            }
            let text = format!(
                "{} by {} no longer applies on the latest shared checkout plus the other deliveries awaiting a verdict, so gsdv took it out of the integration worktree:\n{}",
                conflict.change_id, conflict.worker, conflict.detail
            );
            self.nmk_bounce(
                index,
                &conflict.change_id,
                &conflict.worker,
                &text,
                &conflict.detail,
            );
        }
        for (change_id, worker) in admitted {
            nmk_journal::record(
                &path,
                NmkEvent::Merge,
                json!({"agent": worker, "change": change_id,
                    "outcome": MergeOutcome::Integrated.as_str(), "after": "waiting"}),
            );
            self.nmk_route_result(index, &change_id, &worker);
        }
    }

    /// Record a committed result: delivery, integration status, then the usual routing and
    /// the K's next queued assignment. A conflict with the shared checkout reopens the work for
    /// the same K; an overlap with other pending deliveries waits for their verdict.
    /// Example: c4/k2 integrated -> single-K review at N with the integration path.
    fn nmk_result_committed(
        &mut self,
        index: usize,
        job: &NmkMergeJob,
        out: LaneOutput,
        rejection: Option<Conflict>,
    ) {
        let path = self.workspaces[index].path.clone();
        let state = &mut self.workspaces[index].nmk;
        let current = nmk_scheduler::scope_current(state, &job.change_id, job.plan);
        let Some(committed) = out.committed else {
            return;
        };
        let (status, outcome) = match (&committed, rejection) {
            (Committed::Markers(detail) | Committed::Contested { detail, .. }, _) => (
                NmkMergeStatus::Conflict {
                    detail: detail.clone(),
                },
                MergeOutcome::Markers,
            ),
            (Committed::Done { files, .. }, _) if files.is_empty() => {
                (NmkMergeStatus::Empty, MergeOutcome::Empty)
            }
            (Committed::Done { .. }, Some(conflict)) if conflict.alone => (
                NmkMergeStatus::Waiting {
                    behind: conflict.behind,
                },
                MergeOutcome::Waiting,
            ),
            (Committed::Done { .. }, Some(conflict)) => (
                NmkMergeStatus::Conflict {
                    detail: conflict.detail,
                },
                MergeOutcome::Conflict,
            ),
            (Committed::Done { files, .. }, None) => (
                NmkMergeStatus::Integrated {
                    files: files.clone(),
                },
                MergeOutcome::Integrated,
            ),
        };
        nmk_journal::record(
            &path,
            NmkEvent::Merge,
            json!({"agent": job.worker, "change": job.change_id, "plan": job.plan,
                "outcome": outcome.as_str(), "files": match &status {
                    NmkMergeStatus::Integrated { files } => files.len(), _ => 0 },
                "behind": match &status {
                    NmkMergeStatus::Waiting { behind } => behind.clone(), _ => Vec::new() }}),
        );
        if !current {
            return;
        }
        let state = &mut self.workspaces[index].nmk;
        let change = state.changes.get_mut(&job.change_id).unwrap();
        if let Committed::Done { tree, head, .. } = &committed {
            change.deliveries.insert(
                job.worker.clone(),
                NmkDelivery {
                    plan: job.plan,
                    base: tree.base.clone(),
                    head: head.clone(),
                    conflict: false,
                },
            );
        }
        change.merges.insert(job.worker.clone(), status.clone());
        if let NmkMergeStatus::Waiting { behind } = &status {
            let others = if behind.is_empty() {
                "other deliveries awaiting a verdict".to_owned()
            } else {
                format!("{} (awaiting a verdict)", behind.join(", "))
            };
            let text = format!(
                "result {} plan {} by {} is committed. It changes what {others} also change, so gsdv keeps it out of the integration worktree until they are accepted or returned. Then it goes on to review, or back to {} if it no longer applies on the accepted state. Nothing to do now; your worktree keeps only this change.",
                job.change_id, job.plan, job.worker, job.worker
            );
            // M sees it as a CC in its next digest.
            state.log_note(
                crate::gui::nmk_model::GSDV_ACTOR,
                &job.worker,
                Some(&job.change_id),
                &text,
            );
            self.nmk_notify(
                index,
                &job.worker,
                None,
                MailEntry::new(Some((&job.change_id, job.plan)), text),
            );
            self.nmk_advance_queue(index, &job.worker);
            return;
        }
        if let NmkMergeStatus::Conflict { detail } = status {
            // Reopen the assignment: the same K resolves and reports again (still active).
            change.results.remove(&job.worker);
            change.evidence.remove(&job.worker);
            let why = match (&committed, outcome) {
                (Committed::Contested { .. }, _) => "Other changes' content was in your worktree",
                (_, MergeOutcome::Markers) => "Your worktree still has conflict markers",
                _ => {
                    "Your result does not apply on the latest shared checkout (accepted work only); gsdv merged it into your worktree"
                }
            };
            let text = format!(
                "merge conflict {} plan {}\n{why}:\n{detail}\nResolve what is listed, keep your change, then run `gsdv nmk result {} TEXT --plan {} --evidence CHECKLIST` again.",
                job.change_id, job.plan, job.change_id, job.plan
            );
            self.nmk_notify(
                index,
                &job.worker,
                None,
                MailEntry::new(Some((&job.change_id, job.plan)), text),
            );
            return;
        }
        self.nmk_route_result(index, &job.change_id, &job.worker);
        self.nmk_advance_queue(index, &job.worker);
    }

    /// Take a delivery out of review and back to its K, `text` saying why. A pending round
    /// becomes a return (N is told; single-K rounds go back to the same K); otherwise the
    /// result is reopened in the K's queue. Its tree later merges the latest shared snapshot.
    /// Example: c4/k2 after the user edited src/a.rs.
    pub(super) fn nmk_bounce(
        &mut self,
        index: usize,
        change_id: &str,
        worker: &str,
        text: &str,
        detail: &str,
    ) {
        let path = self.workspaces[index].path.clone();
        let state = &mut self.workspaces[index].nmk;
        let Some(change) = state.changes.get(change_id) else {
            return;
        };
        if change.accepted() {
            return;
        }
        let plan = change.plan_round();
        let source = change.source_n.clone();
        let in_review = change
            .pending_review()
            .is_some_and(|review| review.results.contains_key(worker));
        nmk_journal::record(
            &path,
            NmkEvent::Bounce,
            json!({"agent": worker, "change": change_id, "plan": plan, "review": in_review}),
        );
        if in_review {
            let feedback = format!(
                "{text}\ngsdv merges the latest shared checkout into the worktree: resolve any conflicts, keep the change and deliver again."
            );
            let Some(round) = state.withdraw_review(change_id, &feedback) else {
                return;
            };
            if let Some(change) = state.changes.get_mut(change_id) {
                change.merges.insert(
                    worker.to_owned(),
                    NmkMergeStatus::Conflict {
                        detail: detail.to_owned(),
                    },
                );
            }
            self.mark_nmk_topology_dirty(index);
            self.nmk_notify(
                index,
                &source,
                None,
                MailEntry::new(
                    None,
                    format!("delivery {change_id} round {round} withdrawn by gsdv\n{text}\nIt goes back to its K and comes back as a new round; there is nothing to accept now."),
                ),
            );
            self.nmk_after_return(
                index,
                change_id,
                round,
                &feedback,
                crate::gui::nmk_model::GSDV_ACTOR,
            );
            return;
        }
        state.reopen_conflict(change_id, worker, detail);
        // M sees it in its next digest (CC and ledger delta); the K gets it on activation.
        state.log_note(
            crate::gui::nmk_model::GSDV_ACTOR,
            worker,
            Some(change_id),
            text,
        );
        self.mark_nmk_topology_dirty(index);
        self.nmk_advance_queue(index, worker);
    }

    /// Finish a landing: the change is in the shared checkout (dependents are told), or it
    /// conflicted and its accepted round turns into a return. Example: c4 landed -> c9 unblocked.
    pub(super) fn nmk_landed(&mut self, index: usize, change_id: &str, landed: Landed) {
        let path = self.workspaces[index].path.clone();
        let state = &mut self.workspaces[index].nmk;
        let Some(change) = state.changes.get_mut(change_id) else {
            return;
        };
        match landed {
            Landed::Done(files) => {
                change.landing = false;
                let count: usize = files.iter().map(|(_, files)| files.len()).sum();
                for (worker, files) in files {
                    change
                        .merges
                        .insert(worker, NmkMergeStatus::Merged { files });
                }
                nmk_journal::record(
                    &path,
                    NmkEvent::Land,
                    json!({"change": change_id, "outcome": "merged", "files": count}),
                );
                self.mark_nmk_topology_dirty(index);
                self.notify_nmk_prerequisite_accepted(index, change_id);
            }
            Landed::Conflict(detail) => {
                let source = change.source_n.clone();
                let workers: Vec<String> = change
                    .reviews
                    .last()
                    .map(|review| review.results.keys().cloned().collect())
                    .unwrap_or_default();
                for worker in &workers {
                    change.merges.insert(
                        worker.clone(),
                        NmkMergeStatus::Conflict {
                            detail: detail.clone(),
                        },
                    );
                }
                let feedback = format!(
                    "Accepted, but gsdv could not write it into the shared directory: it changed in the same place since the delivery.\n{detail}\ngsdv merges the latest state into the worktree: resolve the conflicts, keep the change and deliver again."
                );
                let Some(round) = state.fail_landing(change_id, &feedback) else {
                    return;
                };
                nmk_journal::record(
                    &path,
                    NmkEvent::Land,
                    json!({"change": change_id, "outcome": "conflict", "round": round}),
                );
                self.mark_nmk_topology_dirty(index);
                self.nmk_notify(
                    index,
                    &source,
                    None,
                    MailEntry::new(
                        None,
                        format!("accepted {change_id} round {round} could not be written into the shared directory\n{detail}\nThe round counts as returned: if you ticked the step for it, untick it. It goes back to its K and comes back as a new round."),
                    ),
                );
                self.nmk_after_return(
                    index,
                    change_id,
                    round,
                    &feedback,
                    crate::gui::nmk_model::GSDV_ACTOR,
                );
            }
        }
    }
}
