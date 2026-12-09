//! The merge lane, driven from the UI drain: squash an accepted change into the trunk and
//! advance the shared checkout (one change at a time, in acceptance order), and rebuild the
//! trial worktree when what it should hold changed. One job at a time, in the background.
//!
//! Priority: landings, then a deferred check-off, then a rebuild. The ledger says what the
//! trial worktree should hold; the lane converges on it (level-driven), so a verdict, an
//! amend, a result or a restart only has to ask the lane to run. A landing that cannot go on
//! becomes a block item and waits for the user's continue; the changes behind it go first.
use super::*;
use crate::nmk_block::BlockedAction;
use crate::nmk_integration::{self, Entry, Synced};
use crate::nmk_journal::NmkEvent;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{GSDV_ACTOR, NmkIntegrated, NmkMergeStatus, NmkState};
use crate::nmk_runs::Purpose;
use crate::nmk_startup::StartupStep;
use crate::nmk_suite_run::{NmkSuiteRun, NmkSuiteState};
use crate::nmk_trunk::{Advanced, Squashed};
use crate::{nmk_branch, nmk_git, nmk_journal, nmk_scheduler, nmk_spec, nmk_trunk, nmk_worktree};
use serde_json::json;

/// Pause after a failed lane job before the next try, e.g. git refused a write.
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// Folder of the requirement documents inside a workspace.
const SPEC_DIR: &str = "gsdv-spec";

/// What a landing came to, written as the `land` row's `outcome`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LandOutcome {
    /// Squashed into the trunk (or nothing left to add).
    Landed,
    /// It no longer merges into the trunk; the round turns into a return.
    Conflict,
    /// A deferred check-off went in (or is no longer needed).
    Checked,
    /// A deferred check-off still waits for its document.
    CheckWaits,
}

/// One unit of lane work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaneJob {
    /// Squash an accepted change into the trunk, e.g. "c4".
    Land(String),
    /// Check off steps whose landing had to leave their document alone, e.g. ["c4"].
    Tick(Vec<String>),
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
        /// The new trunk head (squash, or squash plus check-off).
        commit: Option<String>,
        /// Paths it changes, e.g. ["src/a.rs"].
        files: Vec<String>,
        /// The step document had uncommitted edits, so its check-off waits (G2).
        tick_pending: bool,
    },
    /// It no longer merges into the trunk, e.g. "conflicts in src/a.rs".
    Conflict(String),
    /// The candidate differs from the tested one in paths the Suite may read: run it first.
    NeedsSuite,
    /// Uncommitted edits in the shared checkout touch these paths; held until continued.
    Blocked(Vec<String>),
    /// The trunk moved under the job (the user committed); retried on the new head.
    Moved,
    /// The shared checkout is on another branch now; held until continued.
    Switched(Option<String>),
}

/// What a lane job produced; each part is present when the job got that far.
#[derive(Debug, Default)]
pub struct LaneOutput {
    /// Landing outcome.
    landed: Option<Landed>,
    /// Deferred check-offs tried: (change, done), e.g. [("c6", false)].
    ticked: Vec<(String, bool)>,
    /// Trial rebuild outcome.
    synced: Option<Synced>,
    /// Trunk head the job saw last, e.g. after its own squash commit.
    trunk_head: Option<String>,
}

/// Outcome of one lane job, or git's error.
pub(super) type LaneDone = Result<LaneOutput, String>;

/// The step a development change checks off and tests, located for git.
#[derive(Debug, Clone)]
pub(super) struct StepSpec {
    /// Workspace holding `gsdv-spec/`.
    workspace: PathBuf,
    /// Step document relative to the workspace, e.g. "gsdv-spec/p/t001.task-a.md".
    document: PathBuf,
    /// Step ID inside it, e.g. "marjie".
    step: String,
}

impl StepSpec {
    /// The document relative to the repository root, e.g. "ws/gsdv-spec/t.md".
    fn document_in(&self, repo: &Path) -> anyhow::Result<String> {
        let path = self.workspace.strip_prefix(repo)?.join(&self.document);
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow::anyhow!("document path is not UTF-8"))
    }

    /// The requirement folder relative to the repository root, e.g. "ws/gsdv-spec/".
    fn spec_dir_in(&self, repo: &Path) -> anyhow::Result<String> {
        let path = self.workspace.strip_prefix(repo)?.join(SPEC_DIR);
        let path = path
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("document path is not UTF-8"))?;
        Ok(format!("{path}/"))
    }
}

/// Inputs of one landing, gathered in the drain.
#[derive(Debug, Clone)]
struct LandInput {
    /// Delivered heads of the accepted round, e.g. [3f2a].
    heads: Vec<String>,
    /// Branches archived once it landed, e.g. ["nmk/c4"].
    branches: Vec<String>,
    /// Squash commit subject, e.g. "c84 marjie: Batch download".
    message: String,
    /// Development only: the step tested and checked off.
    spec: Option<StepSpec>,
    /// Tree of the last passing candidate, when the round has exactly one delivery.
    tested_tree: Option<String>,
}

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
pub(super) fn landing_heads(state: &NmkState, change_id: &str) -> Vec<String> {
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

/// The next landing in acceptance order: held changes (a block item the user did not
/// continue) are skipped, a change whose landing Suite runs is waited for (strict FIFO, G3).
/// Example: [c4 held, c6 in its Suite, c9] -> None; [c4 held, c9] -> c9.
fn next_landing(state: &NmkState, continuing: &BTreeSet<u64>) -> Option<String> {
    for id in &state.land_queue {
        let Some(change) = state.changes.get(id) else {
            continue;
        };
        let held = change.blocks.iter().any(|block| {
            matches!(block.action, BlockedAction::Land | BlockedAction::Suite)
                && !continuing.contains(&block.id)
        });
        if held {
            continue;
        }
        if change.suite.is_some() {
            return None;
        }
        return Some(id.clone());
    }
    None
}

/// Whether the Suite may read a changed path: anything but another step's document.
/// Example: ("ws/gsdv-spec/t002.md", own "ws/gsdv-spec/t001.md", "ws/gsdv-spec/") -> false.
fn suite_relevant(path: &str, own_document: &str, spec_dir: &str) -> bool {
    !path.starts_with(spec_dir) || path == own_document
}

/// The step document of `base` with the step checked off, as a commit on `base`; None when
/// the step has no cases, is checked already, or the document cannot be read there.
/// Example: (7c0d9e1, "ws/gsdv-spec/t.md", "marjie") -> Some(commit "spec(marjie): 验收通过").
async fn tick_commit(repo: &Path, base: &str, document: &str, step: &str) -> Option<String> {
    let commit = async {
        let raw = nmk_git::git_raw(repo, &["show", &format!("{base}:{document}")], &[]).await?;
        let text = String::from_utf8(raw)?;
        if nmk_spec::cases(&text, step)?.is_empty() {
            return Ok(None);
        }
        let Some(next) = nmk_spec::tick(&text, step) else {
            return Ok(None);
        };
        let message = format!("spec({step}): 验收通过");
        let new = nmk_trunk::commit_document(
            repo,
            base,
            Path::new(document),
            next.into_bytes(),
            &message,
        )
        .await?;
        Ok::<_, anyhow::Error>(Some(new))
    }
    .await;
    commit.unwrap_or_else(|error| {
        log::warn!("NMK could not check off {step} in {document}: {error:#}");
        None
    })
}

/// Squash a change's branch heads into one commit on the trunk, put the step's check-off on
/// top, and advance the trunk and the shared checkout to it in one step; on success the
/// change's branches are archived. A development change whose candidate differs from the
/// tested one in paths the Suite may read asks for its Suite first. When only the step
/// document is in the way, the code lands alone and the check-off waits (G2).
/// Example: c84 on main 1b42a4e -> commit 7c0d9e1 "c84 marjie: Batch download" + check-off.
async fn land(repo: &Path, trunk: &str, input: &LandInput) -> Result<Landed, anyhow::Error> {
    let current = nmk_trunk::current_branch(repo).await?;
    if current.as_deref() != Some(trunk) {
        return Ok(Landed::Switched(current));
    }
    let Some(old) = nmk_trunk::branch_head(repo, trunk).await? else {
        anyhow::bail!("trunk branch {trunk} is gone");
    };
    let (squash, files) =
        match nmk_trunk::squash_commit(repo, &old, &input.heads, &input.message).await? {
            Squashed::Conflict(files) => {
                return Ok(Landed::Conflict(format!(
                    "conflicts in {}",
                    files.join(", ")
                )));
            }
            Squashed::Commit(commit, files) => (commit, files),
        };
    // Nothing new for the trunk (e.g. a repeat after a restart): only the check-off is left.
    let base = if files.is_empty() {
        old.clone()
    } else {
        squash
    };
    let mut document = None;
    let mut tip = None;
    if let Some(spec) = &input.spec {
        let own = spec.document_in(repo)?;
        if !files.is_empty() {
            let tree = nmk_git::git(repo, &["rev-parse", &format!("{base}^{{tree}}")], &[]).await?;
            let need = match &input.tested_tree {
                None => true,
                Some(tested) if tested == &tree => false,
                Some(tested) => {
                    let spec_dir = spec.spec_dir_in(repo)?;
                    nmk_trunk::changed_paths(repo, tested, &tree)
                        .await?
                        .iter()
                        .any(|path| suite_relevant(path, &own, &spec_dir))
                }
            };
            if need {
                return Ok(Landed::NeedsSuite);
            }
        }
        tip = tick_commit(repo, &base, &own, &spec.step).await;
        document = Some(own);
    }
    let target = tip.clone().unwrap_or_else(|| base.clone());
    let mut tick_pending = false;
    let mut head = target.clone();
    if target != old {
        match nmk_trunk::advance(repo, trunk, &old, &target).await? {
            Advanced::Done => {}
            Advanced::Overlap(paths) => {
                let document_only =
                    tip.is_some() && paths.iter().all(|path| Some(path) == document.as_ref());
                if !document_only {
                    return Ok(Landed::Blocked(paths));
                }
                tick_pending = true;
                head = base.clone();
                if base != old {
                    match nmk_trunk::advance(repo, trunk, &old, &base).await? {
                        Advanced::Done => {}
                        Advanced::Overlap(paths) => return Ok(Landed::Blocked(paths)),
                        Advanced::Moved(_) => return Ok(Landed::Moved),
                        Advanced::Held(path) => {
                            return Ok(Landed::Switched(Some(path.display().to_string())));
                        }
                    }
                }
            }
            Advanced::Moved(_) => return Ok(Landed::Moved),
            Advanced::Held(path) => {
                return Ok(Landed::Switched(Some(path.display().to_string())));
            }
        }
    }
    for branch in &input.branches {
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
    Ok(Landed::Done {
        old: old.clone(),
        commit: (head != old).then_some(head),
        files,
        tick_pending,
    })
}

/// Commit a deferred check-off on the trunk head; true when it is in (or no longer needed),
/// false while the document still has uncommitted edits or the checkout left the trunk.
/// Example: marjie's document committed by the user -> "spec(marjie): 验收通过" on main.
async fn tick_later(repo: &Path, trunk: &str, spec: &StepSpec) -> anyhow::Result<bool> {
    if nmk_trunk::current_branch(repo).await?.as_deref() != Some(trunk) {
        return Ok(false);
    }
    let Some(old) = nmk_trunk::branch_head(repo, trunk).await? else {
        anyhow::bail!("trunk branch {trunk} is gone");
    };
    let document = spec.document_in(repo)?;
    let Some(new) = tick_commit(repo, &old, &document, &spec.step).await else {
        return Ok(true);
    };
    Ok(nmk_trunk::advance(repo, trunk, &old, &new).await? == Advanced::Done)
}

impl LandOutcome {
    /// Journal value, e.g. Landed -> "landed".
    fn as_str(self) -> &'static str {
        match self {
            Self::Landed => "landed",
            Self::Conflict => "conflict",
            Self::Checked => "checked",
            Self::CheckWaits => "check_waits",
        }
    }
}
impl<D: Default> WorkspaceRuntime<D> {
    /// Queue an accepted change for the trunk when its round has merged branches; false when
    /// there is nothing to squash (no branch changed anything). Example: c4 accepted -> queued.
    pub(super) fn nmk_queue_land(&mut self, index: usize, change_id: &str) -> bool {
        let path = self.slots[index].data.path.clone();
        let state = &mut self.slots[index].data.nmk;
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
        let state = &self.slots[index].data.nmk;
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

    /// The step a development change tests and checks off; None for other kinds or when
    /// the step is not in the workflow. Example: c84 -> (ws, "gsdv-spec/…/t001.md", marjie).
    fn nmk_step_spec(&self, index: usize, change_id: &str) -> Option<StepSpec> {
        let change = self.slots[index].data.nmk.changes.get(change_id)?;
        if change.kind != crate::nmk_model::NmkTaskKind::Development {
            return None;
        }
        let target = change.target();
        let node = self
            .nmk_requirements(index)
            .iter()
            .find(|node| node.id == target)?;
        Some(StepSpec {
            workspace: self.slots[index].data.path.clone(),
            document: node.document.clone(),
            step: target.rsplit('-').next().unwrap_or(target).to_owned(),
        })
    }

    /// Everything a landing needs from the ledger, e.g. c84 -> heads, branches, step, tree.
    fn nmk_land_input(&self, index: usize, change_id: &str) -> LandInput {
        let state = &self.slots[index].data.nmk;
        let change = state.changes.get(change_id);
        let tested: Vec<Option<String>> = change
            .map(|change| {
                change
                    .deliveries
                    .values()
                    .filter(|delivery| delivery.plan == change.plan_round() && !delivery.conflict)
                    .map(|delivery| delivery.tested_tree.clone())
                    .collect()
            })
            .unwrap_or_default();
        LandInput {
            heads: landing_heads(state, change_id),
            branches: change
                .map(|c| c.branches.values().cloned().collect())
                .unwrap_or_default(),
            message: self.nmk_squash_message(index, change_id),
            spec: self.nmk_step_spec(index, change_id),
            // One delivery is one tested candidate; several Ks (older stores) always re-run.
            tested_tree: match tested.as_slice() {
                [one] => one.clone(),
                _ => None,
            },
        }
    }

    /// Whether the trial worktree differs from what the ledger wants, sits on an old trunk
    /// head, or was not checked since gsdv started. Example: c6 returned while merged -> true.
    fn nmk_integration_stale(&self, index: usize) -> bool {
        let state = &self.slots[index].data.nmk;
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
            .nmk_view(&self.slots[index].data.path)
            .is_some_and(|view| view.integration_checked);
        wanted != held
            || (moved && !wanted.is_empty())
            || (!checked && (state.integration.is_some() || !wanted.is_empty()))
    }

    /// Start the next lane job if none is running: a landing, else a deferred check-off the
    /// last trigger allows, else a rebuild when the trial worktree is stale.
    /// Example: c4 accepted -> squash + check-off + advance + rebuild.
    pub(super) fn nmk_run_merge(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        if self.slots[index].data.nmk.environment_pause.is_some() {
            // Nothing writes to disk while paused (the disk guard may be why).
            return;
        }
        if !self.nmk_git_ready(index) {
            // The git check reruns this when it is done.
            return;
        }
        if self.nmk_view(&path).is_some_and(|view| {
            view.merging || view.lane_retry_at.is_some_and(|at| Instant::now() < at)
        }) {
            return;
        }
        let slot = &mut self.slots[index];
        let Some(trunk) = slot.data.nmk.trunk.clone() else {
            return;
        };
        let (state, view) = (&slot.data.nmk, &*slot.nmk.get_or_insert_default());
        let ticks: Vec<String> = if view.tick_retry {
            state
                .changes
                .iter()
                .filter(|(_, change)| change.tick_pending)
                .map(|(id, _)| id.clone())
                .collect()
        } else {
            Vec::new()
        };
        let job = if let Some(change) = next_landing(state, &view.continuing) {
            LaneJob::Land(change)
        } else if !ticks.is_empty() {
            LaneJob::Tick(ticks)
        } else if self.nmk_integration_stale(index) {
            LaneJob::Sync
        } else {
            return;
        };
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let state = &self.slots[index].data.nmk;
        let entries = integration_entries(state);
        let current = state.integration.clone();
        let input = match &job {
            LaneJob::Land(change) => Some(self.nmk_land_input(index, change)),
            _ => None,
        };
        let specs: Vec<(String, StepSpec)> = match &job {
            LaneJob::Tick(changes) => changes
                .iter()
                .filter_map(|change| Some((change.clone(), self.nmk_step_spec(index, change)?)))
                .collect(),
            _ => Vec::new(),
        };
        let view = self.slots[index].nmk.get_or_insert_default();
        view.merging = true;
        if matches!(job, LaneJob::Tick(_)) {
            // One try per trigger; the next landing, continue, N turn or start allows another.
            view.tick_retry = false;
        }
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
                _ => String::new(),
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
                if let Some(input) = &input {
                    let landed = land(&repo, &trunk.branch, input).await?;
                    let done = matches!(landed, Landed::Done { .. });
                    out.landed = Some(landed);
                    if !done {
                        return Ok(out);
                    }
                }
                for (change, spec) in &specs {
                    let done = tick_later(&repo, &trunk.branch, spec).await?;
                    out.ticked.push((change.clone(), done));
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
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        let view = self.slots[index].nmk.get_or_insert_default();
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
                self.slots[index].nmk.get_or_insert_default().lane_retry_at = None;
                self.slots[index].nmk.get_or_insert_default().lane_error = None;
                if let LaneJob::Land(change) = &job
                    && let Some(landed) = out.landed.take()
                {
                    self.nmk_landed(index, change, landed);
                }
                for (change, done) in std::mem::take(&mut out.ticked) {
                    let outcome = if done {
                        LandOutcome::Checked
                    } else {
                        LandOutcome::CheckWaits
                    };
                    nmk_journal::record(
                        path,
                        NmkEvent::Land,
                        json!({"change": change, "outcome": outcome.as_str()}),
                    );
                    if done
                        && let Some(change) = self.slots[index].data.nmk.changes.get_mut(&change)
                    {
                        change.tick_pending = false;
                        self.mark_workspace_store_dirty();
                    }
                }
                if let Some(head) = out.trunk_head.take()
                    && let Some(trunk) = self.slots[index].data.nmk.trunk.as_mut()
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
        let path = self.slots[index].data.path.clone();
        let change = match job {
            LaneJob::Land(change) => Some(change.clone()),
            LaneJob::Tick(_) | LaneJob::Sync => None,
        };
        nmk_journal::record(
            &path,
            NmkEvent::MergeFailed,
            json!({"agent": GSDV_ACTOR, "change": change, "job": format!("{job:?}"), "error": error}),
        );
        log::warn!("NMK lane job {job:?} failed: {error}");
        self.slots[index].nmk.get_or_insert_default().lane_retry_at =
            Some(Instant::now() + RETRY_AFTER);
        if error.starts_with("NMK checkout rollback failed") {
            let manager = self.nmk_pause_manager(index);
            self.pause_nmk_environment(index, &manager, GSDV_ACTOR, error, None);
        } else {
            self.pause_nmk_for_delivery_failure(&path, GSDV_ACTOR, error);
        }
        // A retry that fails the same way every 30 s is not news; a new error is.
        let view = self.slots[index].nmk.get_or_insert_default();
        if view.lane_error.as_deref() != Some(error) {
            view.lane_error = Some(error.to_owned());
            self.push_toast(format!("NMK lane: {error}"), ToastLevel::Error);
        }
    }

    /// Install a rebuilt trial worktree. Checked or waiting deliveries that got in route now;
    /// deliveries left out only because other pending ones overlap them wait; the rest no
    /// longer merge into the trunk and go back to their K.
    /// Example: the user committed on the trunk where c4 also writes -> c4/k2 bounced.
    fn nmk_apply_synced(&mut self, index: usize, synced: Synced) {
        let path = self.slots[index].data.path.clone();
        let view = self.slots[index].nmk.get_or_insert_default();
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
        let state = &mut self.slots[index].data.nmk;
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
            let state = &mut self.slots[index].data.nmk;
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
        let state = &mut self.slots[index].data.nmk;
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
        let path = self.slots[index].data.path.clone();
        let state = &mut self.slots[index].data.nmk;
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

    /// Finish a landing: the change is in the trunk, its Suite has to run first, it is held
    /// (a block item, until the user continues), or it no longer merges and its accepted
    /// round turns into a return. Example: c4 landed -> its landing item is gone.
    pub(super) fn nmk_landed(&mut self, index: usize, change_id: &str, landed: Landed) {
        let path = self.slots[index].data.path.clone();
        match landed {
            Landed::Done {
                old,
                commit,
                files,
                tick_pending,
            } => {
                self.nmk_unhold(index, change_id, &BlockedAction::Land);
                // A landing is one of the moments a deferred check-off is tried.
                self.slots[index].nmk.get_or_insert_default().tick_retry = true;
                let state = &mut self.slots[index].data.nmk;
                state.land_queue.retain(|id| id != change_id);
                let Some(change) = state.changes.get_mut(change_id) else {
                    return;
                };
                change.landed_at = Some(crate::file_sink::now_ms());
                change.tick_pending = tick_pending;
                // Consecutive Suite failures count until the change is in the trunk (G5).
                change.suite_failures.clear();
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
                        "commit": commit, "files": files.len(), "tick_pending": tick_pending}),
                );
                self.mark_workspace_store_dirty();
                self.mark_nmk_topology_dirty(index);
            }
            Landed::NeedsSuite => {
                let state = &self.slots[index].data.nmk;
                let Some(change) = state.changes.get(change_id) else {
                    return;
                };
                let plan = change.plan_round();
                let Some((worker, delivery)) = change
                    .deliveries
                    .iter()
                    .find(|(_, delivery)| delivery.plan == plan && !delivery.conflict)
                else {
                    return;
                };
                let run = NmkSuiteRun {
                    purpose: Purpose::Land,
                    worker: worker.clone(),
                    plan,
                    head: delivery.head.clone(),
                    branch: String::new(),
                    text: String::new(),
                    empty: false,
                    state: NmkSuiteState::Queued,
                    attempt: 0,
                };
                // A continued landing keeps its item through the Suite: the one redo is the
                // whole landing, so a refusal after it refreshes the same item.
                self.nmk_suite_queue(index, change_id, run);
            }
            Landed::Blocked(paths) => {
                let reason = format!(
                    "uncommitted edits in the shared directory touch {}. Commit or revert them, then continue.",
                    nmk_branch::sample(&paths)
                );
                self.nmk_hold(index, change_id, BlockedAction::Land, &reason);
            }
            Landed::Moved => {}
            Landed::Switched(now) => {
                let trunk = self.slots[index]
                    .data
                    .nmk
                    .trunk
                    .as_ref()
                    .map(|t| t.branch.clone())
                    .unwrap_or_default();
                let now = now.unwrap_or_else(|| "a detached HEAD".to_owned());
                let reason = format!(
                    "the shared directory is on {now}, not on the trunk {trunk}. Switch back to {trunk}, then continue."
                );
                self.nmk_hold(index, change_id, BlockedAction::Land, &reason);
            }
            Landed::Conflict(detail) => {
                self.nmk_unhold(index, change_id, &BlockedAction::Land);
                let state = &mut self.slots[index].data.nmk;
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
