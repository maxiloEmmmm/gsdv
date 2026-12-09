//! The merge lane, driven from the UI drain: squash an accepted change into the trunk and
//! advance the shared checkout (one change at a time, in acceptance order), and rebuild the
//! trial worktree when what it should hold changed. One job at a time, in the background.
//!
//! Priority: landings, then a rebuild. The ledger says what the trial worktree should hold;
//! the lane converges on it (level-driven), so a verdict, an amend, a result or a restart
//! only has to ask the lane to run.
use super::*;
use crate::nmk_integration::{self, Entry, Synced};
use crate::nmk_journal::NmkEvent;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{GSDV_ACTOR, NmkIntegrated, NmkMergeStatus, NmkState};
use crate::nmk_startup::StartupStep;
use crate::nmk_trunk::{Advanced, Squashed};
use crate::{nmk_branch, nmk_journal, nmk_scheduler, nmk_trunk, nmk_worktree};
use serde_json::json;

/// Pause after a failed lane job before the next try, e.g. git refused a write.
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// Pause before retrying a landing that waits for the user's uncommitted edits.
const BLOCKED_RETRY: Duration = Duration::from_secs(2);

/// What a landing came to, written as the `land` row's `outcome`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LandOutcome {
    /// Squashed into the trunk (or nothing left to add).
    Landed,
    /// It no longer merges into the trunk; the round turns into a return.
    Conflict,
}

/// One unit of lane work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaneJob {
    /// Squash an accepted change into the trunk, e.g. "c4".
    Land(String),
    /// Bring the trial worktree in line with the ledger and the trunk.
    Sync,
}

/// What squashing an accepted change into the trunk came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Landed {
    /// In the trunk: the squash commit (None when it added nothing) on `old`, and its paths.
    Done {
        /// Trunk head before.
        old: String,
        /// The squash commit, now the trunk head.
        commit: Option<String>,
        /// Paths it changes, e.g. ["src/a.rs"].
        files: Vec<String>,
    },
    /// It no longer merges into the trunk, e.g. "conflicts in src/a.rs".
    Conflict(String),
    /// The re-run against the landing candidate failed.
    SuiteFailed(String),
    /// The Suite did not produce valid evidence after retry.
    SuiteInvalid(String),
    /// Uncommitted edits in the shared checkout touch these paths; retried later.
    Blocked(Vec<String>),
    /// The trunk moved under the job (the user committed); retried on the new head.
    Moved,
    /// The shared checkout is on another branch now.
    Switched(Option<String>),
}

/// What a lane job produced; each part is present when the job got that far.
#[derive(Debug, Default)]
pub struct LaneOutput {
    /// Landing outcome.
    landed: Option<Landed>,
    /// Trial rebuild outcome.
    synced: Option<Synced>,
    /// Trunk head the job saw last, e.g. after its own squash commit.
    trunk_head: Option<String>,
}

/// Outcome of one lane job, or git's error.
pub(super) type LaneDone = Result<LaneOutput, String>;

/// Deliveries the trial worktree should hold, in its current order then newcomers by change:
/// current-plan branches checked (queued), merged or waiting, of changes not yet accepted.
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
            if !matches!(
                status,
                NmkMergeStatus::Queued
                    | NmkMergeStatus::Integrated { .. }
                    | NmkMergeStatus::Waiting { .. }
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
                    head: delivery.head.clone(),
                },
            ));
        }
    }
    entries.sort_by(|a, b| (a.0, a.1, &a.2.worker).cmp(&(b.0, b.1, &b.2.worker)));
    entries.into_iter().map(|(_, _, entry)| entry).collect()
}

/// Branch heads of one change's accepted round, e.g. c4 round 2 -> [nmk/c4 at 3f2a].
fn landing_heads(state: &NmkState, change_id: &str) -> Vec<String> {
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
        .filter_map(|worker| Some(change.deliveries.get(worker)?.head.clone()))
        .collect()
}

/// Squash a change's branch heads into one commit on the trunk and advance the trunk and the
/// shared checkout to it; on success the change's branches are archived.
/// Example: c84 on main 1b42a4e -> commit 7c0d9e1 "c84 marjie: Batch download", main moved.
async fn land(
    repo: &Path,
    trunk: &str,
    heads: &[String],
    branches: &[String],
    message: &str,
    gate: Option<&(Option<String>, crate::nmk_runs::Job)>,
    events: &EventSink,
) -> Result<Landed, anyhow::Error> {
    let current = nmk_trunk::current_branch(repo).await?;
    if current.as_deref() != Some(trunk) {
        return Ok(Landed::Switched(current));
    }
    let Some(old) = nmk_trunk::branch_head(repo, trunk).await? else {
        anyhow::bail!("trunk branch {trunk} is gone");
    };
    let (commit, files) = match nmk_trunk::squash_commit(repo, &old, heads, message).await? {
        Squashed::Conflict(files) => {
            return Ok(Landed::Conflict(format!(
                "conflicts in {}",
                files.join(", ")
            )));
        }
        Squashed::Commit(commit, files) => (commit, files),
    };
    if let Some((tested_trunk, job)) = gate
        && tested_trunk.as_ref().is_some_and(|tested| tested != &old)
    {
        events(RuntimeEvent::LandingRecheck(
            job.workspace.clone(),
            Some(job.change.clone()),
        ));
        let outcome = crate::nmk_runs::execute(repo, &commit, job, &Default::default()).await;
        events(RuntimeEvent::LandingRecheck(job.workspace.clone(), None));
        let finished = outcome?;
        use crate::nmk_qa::Verdict;
        match finished.report.verdict {
            Verdict::Passed => {}
            Verdict::Failed | Verdict::Missing => {
                return Ok(Landed::SuiteFailed(finished.summary()));
            }
            Verdict::Invalid => return Ok(Landed::SuiteInvalid(finished.summary())),
        }
    }
    let commit = if files.is_empty() {
        // Everything is in the trunk already (e.g. a repeat after a restart).
        None
    } else {
        match nmk_trunk::advance(repo, trunk, &old, &commit).await? {
            Advanced::Done => Some(commit),
            Advanced::Overlap(paths) => return Ok(Landed::Blocked(paths)),
            Advanced::Moved(_) => return Ok(Landed::Moved),
            Advanced::Switched(now) => return Ok(Landed::Switched(now)),
        }
    };
    if let Some((Some(_), job)) = gate {
        let accepted = commit.as_deref().unwrap_or(&old);
        match tick_after_landing(repo, trunk, accepted, job).await {
            Ok(Some(checked)) => {
                log::info!("NMK step {} checked at {checked}", job.step);
            }
            Ok(None) => {}
            Err(error) => {
                log::warn!(
                    "NMK landed {}, but could not check {}: {error:#}",
                    job.change,
                    job.step
                );
            }
        }
    }
    for branch in branches {
        if let Err(error) = nmk_branch::archive(repo, branch).await {
            log::warn!("NMK could not archive {branch}: {error:#}");
        }
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    if let Ok(removed) = nmk_branch::prune_archives(repo, now).await
        && !removed.is_empty()
    {
        log::info!("NMK removed archive tags older than 7 days: {removed:?}");
    }
    Ok(Landed::Done { old, commit, files })
}

/// Check off the requirement in a second commit once its passing candidate lands.
async fn tick_after_landing(
    repo: &Path,
    trunk: &str,
    accepted: &str,
    job: &crate::nmk_runs::Job,
) -> anyhow::Result<Option<String>> {
    use crate::{nmk_git, nmk_spec};
    let document = job.workspace.strip_prefix(repo)?.join(&job.document);
    let name = document
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("document path is not UTF-8"))?;
    let text = String::from_utf8(
        nmk_git::git_raw(repo, &["show", &format!("{accepted}:{name}")], &[]).await?,
    )?;
    if nmk_spec::cases(&text, &job.step)?.is_empty() {
        return Ok(None);
    }
    let Some(next) = nmk_spec::tick(&text, &job.step) else {
        return Ok(None);
    };
    let message = format!("spec({}): 验收通过", job.step);
    let new =
        nmk_trunk::commit_document(repo, accepted, &document, next.into_bytes(), &message).await?;
    match nmk_trunk::advance(repo, trunk, accepted, &new).await? {
        Advanced::Done => Ok(Some(new)),
        Advanced::Moved(_) => anyhow::bail!("the trunk moved after acceptance"),
        Advanced::Overlap(paths) => anyhow::bail!("uncommitted edits touch {}", paths.join(", ")),
        Advanced::Switched(_) => anyhow::bail!("the shared checkout switched branches"),
    }
}
impl LandOutcome {
    /// Journal value, e.g. Landed -> "landed".
    fn as_str(self) -> &'static str {
        match self {
            Self::Landed => "landed",
            Self::Conflict => "conflict",
        }
    }
}
impl WorkspaceRuntime {
    /// Queue an accepted change for the trunk when its round has merged branches; false when
    /// there is nothing to squash (no branch changed anything). Example: c4 accepted -> queued.
    pub(super) fn nmk_queue_land(&mut self, index: usize, change_id: &str) -> bool {
        let path = self.workspaces[index].path.clone();
        let state = &mut self.workspaces[index].nmk;
        if landing_heads(state, change_id).is_empty() {
            return false;
        }
        if !state.landing(change_id) {
            state.land_queue.push_back(change_id.to_owned());
        }
        nmk_journal::record(
            &path,
            NmkEvent::Landing,
            json!({"change": change_id, "queue": state.land_queue}),
        );
        self.mark_workspace_store_dirty();
        self.nmk_run_merge(index);
        true
    }

    /// Commit subject of a change's squash, e.g. "c84 marjie: Batch download" (D1).
    fn nmk_squash_message(&self, index: usize, change_id: &str) -> String {
        let state = &self.workspaces[index].nmk;
        let source = state
            .changes
            .get(change_id)
            .map(|change| change.target().to_owned())
            .unwrap_or_default();
        let node = source.rsplit('-').next().unwrap_or_default().to_owned();
        let label = self
            .nmk_requirements(index)
            .iter()
            .find(|n| n.id == source)
            .map(|n| n.label.clone())
            .or_else(|| state.changes.get(change_id).map(|c| c.text.clone()))
            .unwrap_or_default();
        let title = label.lines().next().unwrap_or_default();
        format!("{change_id} {node}: {title}")
    }

    /// Whether the trial worktree differs from what the ledger wants, sits on an old trunk
    /// head, or was not checked since gsdv started. Example: c6 returned while merged -> true.
    fn nmk_integration_stale(&self, index: usize) -> bool {
        let state = &self.workspaces[index].nmk;
        let wanted: Vec<NmkIntegrated> =
            integration_entries(state).iter().map(Entry::key).collect();
        let held = state
            .integration
            .as_ref()
            .map(nmk_integration::tried)
            .unwrap_or_default();
        let moved = match (&state.integration, &state.trunk) {
            (Some(integration), Some(trunk)) => integration.base != trunk.head,
            _ => false,
        };
        let checked = self
            .nmk_views
            .get(&self.workspaces[index].path)
            .is_some_and(|view| view.integration_checked);
        wanted != held
            || (moved && !wanted.is_empty())
            || (!checked && (state.integration.is_some() || !wanted.is_empty()))
    }

    /// Start the next lane job if none is running: a landing, else a rebuild when the trial
    /// worktree is stale. Example: c4 accepted -> squash + advance + rebuild.
    pub(super) fn nmk_run_merge(&mut self, index: usize) {
        let path = self.workspaces[index].path.clone();
        if self.workspaces[index].nmk.environment_pause.is_some() {
            // Nothing writes to disk while paused (the disk guard may be why).
            return;
        }
        if !self.nmk_git_ready(index) {
            // The git check reruns this when it is done.
            return;
        }
        if self.nmk_views.get(&path).is_some_and(|view| {
            view.merging || view.lane_retry_at.is_some_and(|at| Instant::now() < at)
        }) {
            return;
        }
        let state = &self.workspaces[index].nmk;
        let Some(trunk) = state.trunk.clone() else {
            return;
        };
        let job = if let Some(change) = state.land_queue.front() {
            if state
                .changes
                .get(change)
                .is_some_and(|change| change.land_waiting_for_qa)
            {
                return;
            }
            LaneJob::Land(change.clone())
        } else if self.nmk_integration_stale(index) {
            LaneJob::Sync
        } else {
            return;
        };
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let entries = integration_entries(state);
        let current = state.integration.clone();
        let (heads, branches, message) = match &job {
            LaneJob::Land(change) => (
                landing_heads(state, change),
                state
                    .changes
                    .get(change)
                    .map(|c| c.branches.values().cloned().collect::<Vec<_>>())
                    .unwrap_or_default(),
                self.nmk_squash_message(index, change),
            ),
            LaneJob::Sync => (Vec::new(), Vec::new(), String::new()),
        };
        let gate = if let LaneJob::Land(change_id) = &job {
            state.changes.get(change_id).and_then(|change| {
                if change.kind != crate::nmk_model::NmkTaskKind::Development {
                    return None;
                }
                let target = change.target();
                let node = self
                    .nmk_requirements(index)
                    .iter()
                    .find(|node| node.id == target)?;
                let tested_trunk = change
                    .deliveries
                    .values()
                    .filter(|delivery| delivery.plan == change.plan_round() && !delivery.conflict)
                    .filter_map(|delivery| delivery.gate_trunk.clone())
                    .next();
                // A v1 acceptance may still be in the queue after upgrade.
                Some((
                    tested_trunk,
                    crate::nmk_runs::Job {
                        workspace: path.clone(),
                        document: node.document.clone(),
                        step: target.rsplit('-').next().unwrap_or(target).to_owned(),
                        change: change_id.clone(),
                        purpose: crate::nmk_runs::Purpose::Land,
                    },
                ))
            })
        } else {
            None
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
            super::migrate::startup_progress(tx.clone(), path.clone(), step)
        });
        if let Some(report) = &startup {
            let item = match &job {
                LaneJob::Land(change) => change.clone(),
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
                if let LaneJob::Land(_) = &lane {
                    let landed = land(
                        &repo,
                        &trunk.branch,
                        &heads,
                        &branches,
                        &message,
                        gate.as_ref(),
                        &tx,
                    )
                    .await?;
                    let done = matches!(landed, Landed::Done { .. });
                    out.landed = Some(landed);
                    if !done {
                        return Ok(out);
                    }
                }
                let head = nmk_trunk::branch_head(&repo, &trunk.branch)
                    .await?
                    .unwrap_or(trunk.head.clone());
                out.trunk_head = Some(head.clone());
                let synced = nmk_integration::sync(
                    &repo,
                    &dir,
                    &path,
                    &head,
                    current.as_ref(),
                    &entries,
                    progress,
                )
                .await?;
                out.synced = Some(synced);
                Ok(out)
            }
            .await;
            let result = result.map_err(|error| format!("{error:#}"));
            (tx)(RuntimeEvent::Merged(path, lane, result));
        });
    }

    /// Apply a lane outcome, e.g. a landing done -> the change is in the trunk and its
    /// dependents are told; a rebuild -> waiting deliveries that got in go to review.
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
        self.mark_nmk_topology_dirty(index);
        match result {
            Ok(mut out) => {
                if !matches!(out.landed, Some(Landed::Blocked(_))) {
                    self.nmk_views
                        .entry(path.to_owned())
                        .or_default()
                        .lane_retry_at = None;
                }
                if let LaneJob::Land(change) = &job
                    && let Some(landed) = out.landed.take()
                {
                    self.nmk_landed(index, change, landed);
                }
                if let Some(head) = out.trunk_head.take()
                    && let Some(trunk) = self.workspaces[index].nmk.trunk.as_mut()
                    && trunk.head != head
                {
                    trunk.head = head;
                    self.mark_workspace_store_dirty();
                }
                if let Some(synced) = out.synced.take() {
                    self.nmk_apply_synced(index, synced);
                }
            }
            Err(error) => self.nmk_lane_failed(index, &job, &error),
        }
        self.nmk_run_merge(index);
        // The K may be free now, and a queued K can take its slot.
        self.nmk_drain_worktree_queue(index);
    }

    /// Record a lane error: journal, log, back off, pause on a full disk.
    /// Example: git index.lock held -> retried after 30 s.
    fn nmk_lane_failed(&mut self, index: usize, job: &LaneJob, error: &str) {
        let path = self.workspaces[index].path.clone();
        let change = match job {
            LaneJob::Land(change) => Some(change.clone()),
            LaneJob::Sync => None,
        };
        nmk_journal::record(
            &path,
            NmkEvent::MergeFailed,
            json!({"agent": GSDV_ACTOR, "change": change, "job": format!("{job:?}"), "error": error}),
        );
        log::warn!("NMK lane job {job:?} failed: {error}");
        self.nmk_views
            .entry(path.clone())
            .or_default()
            .lane_retry_at = Some(Instant::now() + RETRY_AFTER);
        if error.starts_with("NMK checkout rollback failed") {
            let manager = self.nmk_pause_manager(index);
            self.pause_nmk_environment(index, &manager, GSDV_ACTOR, error, None);
        } else {
            self.pause_nmk_for_delivery_failure(&path, GSDV_ACTOR, error);
        }
        self.push_toast(format!("NMK lane: {error}"), ToastLevel::Error);
    }

    /// Install a rebuilt trial worktree. Checked or waiting deliveries that got in route now;
    /// deliveries left out only because other pending ones overlap them wait; the rest no
    /// longer merge into the trunk and go back to their K.
    /// Example: the user committed on the trunk where c4 also writes -> c4/k2 bounced.
    fn nmk_apply_synced(&mut self, index: usize, synced: Synced) {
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
        let state = &mut self.workspaces[index].nmk;
        state.integration = Some(synced.integration);
        // Deliveries the rebuild let in for the first time: merged now, routed below.
        let mut admitted = Vec::new();
        for (change_id, worker, files) in synced.applied {
            let Some(change) = state.changes.get_mut(&change_id) else {
                continue;
            };
            let fresh = matches!(
                change.merges.get(&worker),
                Some(NmkMergeStatus::Queued | NmkMergeStatus::Waiting { .. })
            );
            let after_waiting = matches!(
                change.merges.get(&worker),
                Some(NmkMergeStatus::Waiting { .. })
            );
            change
                .merges
                .insert(worker.clone(), NmkMergeStatus::Integrated { files });
            if fresh {
                admitted.push((change_id, worker, after_waiting));
            }
        }
        self.mark_workspace_store_dirty();
        for conflict in synced.conflicts {
            let state = &mut self.workspaces[index].nmk;
            let Some(change) = state.changes.get_mut(&conflict.change_id) else {
                continue;
            };
            let in_review = change
                .pending_review()
                .is_some_and(|review| review.results.contains_key(&conflict.worker));
            if conflict.alone && !in_review {
                // Only other pending deliveries are in the way: wait for their verdict.
                let newly = !matches!(
                    change.merges.get(&conflict.worker),
                    Some(NmkMergeStatus::Waiting { .. })
                );
                change.merges.insert(
                    conflict.worker.clone(),
                    NmkMergeStatus::Waiting {
                        behind: conflict.behind.clone(),
                    },
                );
                if newly {
                    self.nmk_tell_waiting(
                        index,
                        &conflict.change_id,
                        &conflict.worker,
                        &conflict.behind,
                    );
                }
                continue;
            }
            let text = format!(
                "{} by {} no longer merges into the trunk plus the other deliveries awaiting a verdict, so gsdv took it out of the trial worktree: {}",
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
        for (change_id, worker, after_waiting) in admitted {
            nmk_journal::record(
                &path,
                NmkEvent::Merge,
                json!({"agent": worker, "change": change_id, "outcome": "integrated",
                    "after": if after_waiting { "waiting" } else { "queued" }}),
            );
            self.nmk_route_result(index, &change_id, &worker);
        }
    }

    /// Tell a K (and M, as a CC) that its delivered branch waits for other pending
    /// deliveries, e.g. c72 behind c71.
    fn nmk_tell_waiting(&mut self, index: usize, change_id: &str, worker: &str, behind: &[String]) {
        let state = &mut self.workspaces[index].nmk;
        let plan = state
            .changes
            .get(change_id)
            .map(|c| c.plan_round())
            .unwrap_or_default();
        let others = if behind.is_empty() {
            "other deliveries awaiting a verdict".to_owned()
        } else {
            format!("{} (awaiting a verdict)", behind.join(", "))
        };
        let text = format!(
            "result {change_id} plan {plan} by {worker} is checked. It changes what {others} also change, so gsdv keeps it out of the trial worktree until they are accepted or returned. Then it goes on to review, or back to {worker} if it no longer merges into the trunk. Nothing to do now; your branch holds only this change."
        );
        state.log_note(GSDV_ACTOR, worker, Some(change_id), &text);
        self.nmk_notify(
            index,
            worker,
            None,
            MailEntry::new(Some((change_id, plan)), text),
        );
    }

    /// Take a delivery out of review and back to its K, `text` saying why. A pending round
    /// becomes a return (N is told; single-K rounds go back to the same K); otherwise the
    /// result is reopened in the K's queue. Its tree later merges the trunk.
    /// Example: c4/k2 after the user committed over src/a.rs.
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
        if change.accepted() && !state.landing(change_id) {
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
        if state.landing(change_id) {
            self.nmk_landed(index, change_id, Landed::Conflict(detail.to_owned()));
            return;
        }
        if in_review {
            let feedback = format!(
                "{text}\ngsdv merges the trunk into your branch: resolve any conflicts, commit, keep the change and deliver again."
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
            self.nmk_after_return(index, change_id, round, &feedback, GSDV_ACTOR);
            return;
        }
        state.reopen_conflict(change_id, worker, detail);
        // M sees it in its next digest (CC and ledger delta); the K gets it on activation.
        state.log_note(GSDV_ACTOR, worker, Some(change_id), text);
        self.mark_nmk_topology_dirty(index);
        self.nmk_advance_queue(index, worker);
    }

    /// Finish a landing: the change is in the trunk (dependents are told), waits for the
    /// user's uncommitted edits, or no longer merges and its accepted round turns into a
    /// return. Example: c4 landed -> c9 unblocked.
    pub(super) fn nmk_landed(&mut self, index: usize, change_id: &str, landed: Landed) {
        let path = self.workspaces[index].path.clone();
        match landed {
            Landed::Done { old, commit, files } => {
                let state = &mut self.workspaces[index].nmk;
                state.land_queue.retain(|id| id != change_id);
                let Some(change) = state.changes.get_mut(change_id) else {
                    return;
                };
                change.blocked_paths.clear();
                change.landed_at = Some(crate::file_sink::now_ms());
                let workers: Vec<String> = change
                    .reviews
                    .last()
                    .map(|review| review.results.keys().cloned().collect())
                    .unwrap_or_default();
                for worker in workers {
                    if matches!(
                        change.merges.get(&worker),
                        Some(NmkMergeStatus::Integrated { .. })
                    ) {
                        change.merges.insert(
                            worker,
                            NmkMergeStatus::Landed {
                                files: files.clone(),
                            },
                        );
                    }
                }
                if let Some(commit) = &commit {
                    if let Some(trunk) = state.trunk.as_mut() {
                        trunk.head = commit.clone();
                    }
                    nmk_journal::record(
                        &path,
                        NmkEvent::TrunkAdvance,
                        json!({"change": change_id, "old": old, "new": commit,
                            "branch": state.trunk.as_ref().map(|t| t.branch.clone())}),
                    );
                }
                nmk_journal::record(
                    &path,
                    NmkEvent::Land,
                    json!({"change": change_id, "outcome": LandOutcome::Landed.as_str(),
                        "commit": commit, "files": files.len()}),
                );
                self.mark_nmk_topology_dirty(index);
                self.notify_nmk_prerequisite_accepted(index, change_id);
            }
            Landed::Blocked(paths) => {
                self.nmk_views
                    .entry(path.clone())
                    .or_default()
                    .lane_retry_at = Some(Instant::now() + BLOCKED_RETRY);
                let state = &mut self.workspaces[index].nmk;
                let Some(change) = state.changes.get_mut(change_id) else {
                    return;
                };
                if change.blocked_paths == paths {
                    return;
                }
                change.blocked_paths = paths.clone();
                let source = change.source_n.clone();
                nmk_journal::record(
                    &path,
                    NmkEvent::LandBlocked,
                    json!({"change": change_id, "paths": paths}),
                );
                self.mark_nmk_topology_dirty(index);
                self.nmk_notify(
                    index,
                    &source,
                    None,
                    MailEntry::new(
                        None,
                        format!(
                            "accepted {change_id} waits: uncommitted edits in the shared directory touch {}. Ask the user how to handle those edits and register that question with `gsdv nmk ask-n {change_id} QUESTION`. After the user replies, clear it with `gsdv nmk answer DECISION TEXT`. Once the overlap is resolved, gsdv puts {change_id} into the trunk by itself.",
                            nmk_branch::sample(&paths)
                        ),
                    ),
                );
            }
            Landed::Moved => {}
            Landed::Switched(now) => {
                let trunk = self.workspaces[index]
                    .nmk
                    .trunk
                    .as_ref()
                    .map(|t| t.branch.clone())
                    .unwrap_or_default();
                self.nmk_trunk_switched(index, &trunk, now.as_deref());
            }
            Landed::SuiteInvalid(summary) => {
                let Some(change) = self.workspaces[index].nmk.changes.get_mut(change_id) else {
                    return;
                };
                change.land_waiting_for_qa = true;
                let manager = change.manager.clone();
                let workers: Vec<_> = change
                    .reviews
                    .last()
                    .into_iter()
                    .flat_map(|review| review.results.keys())
                    .cloned()
                    .collect();
                let plan = change.plan_round();
                self.mark_nmk_topology_dirty(index);
                let message = format!(
                    "{change_id} is waiting for a valid landing Suite. Run `gsdv nmk run {change_id} --plan {plan}` after resolving the environment issue.\n{summary}"
                );
                for recipient in std::iter::once(manager).chain(workers) {
                    self.nmk_notify(
                        index,
                        &recipient,
                        None,
                        MailEntry::new(None, message.clone()),
                    );
                }
            }
            Landed::SuiteFailed(summary) => {
                self.nmk_suite_failed(index, change_id, &summary);
                let feedback = format!("Suite failed on the landing candidate.\n{summary}");
                if let Some(round) = self.workspaces[index]
                    .nmk
                    .fail_landing(change_id, &feedback)
                {
                    self.mark_nmk_topology_dirty(index);
                    self.nmk_after_return(index, change_id, round, &feedback, GSDV_ACTOR);
                }
            }
            Landed::Conflict(detail) => {
                let state = &mut self.workspaces[index].nmk;
                let Some(change) = state.changes.get_mut(change_id) else {
                    return;
                };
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
                    "Accepted, but gsdv could not squash it into the trunk: the trunk changed in the same place since the delivery.\n{detail}\ngsdv merges the trunk into your branch: resolve the conflicts, commit, keep the change and deliver again."
                );
                let Some(round) = state.fail_landing(change_id, &feedback) else {
                    return;
                };
                nmk_journal::record(
                    &path,
                    NmkEvent::Land,
                    json!({"change": change_id, "outcome": LandOutcome::Conflict.as_str(),
                        "round": round}),
                );
                self.mark_nmk_topology_dirty(index);
                self.nmk_notify(
                    index,
                    &source,
                    None,
                    MailEntry::new(
                        None,
                        format!("accepted {change_id} round {round} could not be squashed into the trunk\n{detail}\nThe round counts as returned. It goes back to its K and comes back as a new round."),
                    ),
                );
                self.nmk_after_return(index, change_id, round, &feedback, GSDV_ACTOR);
            }
        }
    }
}
