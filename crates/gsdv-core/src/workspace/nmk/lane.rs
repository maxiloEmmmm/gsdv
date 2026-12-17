//! The merge lanes, driven from the UI drain (G8=a: one lane per (repository, target branch)):
//! squash an accepted change into its target branch and advance it with every checkout of it,
//! check landed steps off on their repository's spec branch, and rebuild each lane's trial
//! worktree when what it should hold changed. One job per lane at a time, lanes in parallel,
//! all in the background.
//!
//! Priority inside a lane: landings, then deferred check-offs, then a rebuild. The ledger says
//! what each trial worktree should hold; the lane converges on it (level-driven), so a verdict,
//! an amend, a result or a restart only has to ask the lanes to run. A landing that cannot go
//! on becomes a block item and waits for the user's continue; the changes behind it go first.
//! A landing whose prerequisites (`前置`, design 2.6) are not done is held the same way and
//! redone whenever the reference graph is loaded again (G4=b).
use super::*;
use crate::nmk_block::BlockedAction;
use crate::nmk_integration::{self, Entry, Synced};
use crate::nmk_journal::NmkEvent;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{GSDV_ACTOR, LaneKey, NmkIntegrated, NmkMergeStatus, NmkState};
use crate::nmk_startup::StartupStep;
use crate::nmk_trunk::{Advanced, Squashed};
use crate::nmk_verify::{NmkVerified, NmkVerifyRun, NmkVerifyState, Purpose};
use crate::{nmk_branch, nmk_git, nmk_journal, nmk_scheduler, nmk_spec, nmk_trunk, nmk_worktree};
use serde_json::json;

/// Pause after a failed lane job before that lane's next try, e.g. git refused a write.
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// Start of a landing block item's reason when prerequisites are not done; such items are
/// redone each time the graph is loaded again (G4=b).
pub const PREREQ_PREFIX: &str = "前置未完成：";

/// What a landing came to, written as the `land` row's `outcome`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LandOutcome {
    /// Squashed into the target branch (or nothing left to add).
    Landed,
    /// It no longer merges into the target branch; the round turns into a return.
    Conflict,
    /// A deferred check-off went in (or is no longer needed).
    Checked,
    /// A deferred check-off still waits for its document.
    CheckWaits,
}

/// One unit of lane work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaneJob {
    /// Squash an accepted change into the lane's branch, e.g. "c4".
    Land(String),
    /// Check off steps on this lane, which is their repository's spec branch, e.g. ["c4"].
    Tick(Vec<String>),
    /// Bring the lane's trial worktree in line with the ledger and the branch.
    Sync,
}

/// What squashing an accepted change into its target branch came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Landed {
    /// In the branch: the squash commit (None when it added nothing) on `old`, and its paths.
    Done {
        /// Branch head before.
        old: String,
        /// The new branch head (squash, or squash plus check-off).
        commit: Option<String>,
        /// Paths it changes, e.g. ["src/a.rs"].
        files: Vec<String>,
        /// The check-off still has to go in: the lane is not the spec branch, or the step
        /// document had uncommitted edits (G2).
        tick_pending: bool,
        /// The check-off went in with the squash (the spec branch moved).
        ticked: bool,
    },
    /// It no longer merges into the branch, e.g. "conflicts in src/a.rs".
    Conflict(String),
    /// The candidate differs from the one the `--cmd` cases passed on in paths they may read:
    /// run them first.
    NeedsCheck,
    /// Uncommitted edits in a checkout of the branch (the repository directory or another
    /// worktree, e.g. /w/.worktrees/svc-main) touch these paths; held until continued.
    Blocked(PathBuf, Vec<String>),
    /// The branch moved under the job (the user committed); retried on the new head.
    Moved,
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
    /// Branch head the job saw last, e.g. after its own squash commit.
    head: Option<String>,
}

/// Outcome of one lane job, or git's error.
pub(super) type LaneDone = Result<LaneOutput, String>;

/// The step a development change checks off and tests, located for git.
#[derive(Debug, Clone)]
pub(super) struct StepSpec {
    /// Step document relative to its repository root, e.g. "gsdv-spec/ps/p/t001.task-a.md".
    document: String,
    /// Step ID inside it, e.g. "marjie".
    step: String,
}

/// Inputs of one landing, gathered in the drain.
#[derive(Debug, Clone)]
struct LandInput {
    /// Change being landed, e.g. "c84" (names its archive tags).
    change: String,
    /// Delivered heads of the accepted round, e.g. [3f2a].
    heads: Vec<String>,
    /// Branches archived once it landed, e.g. ["nmk/c4"].
    branches: Vec<String>,
    /// Squash commit subject, e.g. "c84 marjie: Batch download".
    message: String,
    /// Development only: the step tested and checked off.
    spec: Option<StepSpec>,
    /// Repositories holding the change's spec snapshot refs, dropped once it landed (O-66),
    /// e.g. [/w/core/orbit-api].
    snapshots: Vec<PathBuf>,
    /// The lane's branch is the repository's spec branch: the check-off goes in with the
    /// squash; otherwise it follows on the spec branch's own lane.
    tick_here: bool,
    /// The landing deliveries have `--cmd` cases: they must have passed on this candidate tree
    /// (Some(None) when they did not pass on one common tree); None without any.
    tested_tree: Option<Option<String>>,
}

/// Deliveries a lane's trial worktree should hold, in its current order then newcomers by
/// change: current-plan branches checked (queued), merged or waiting, of changes not yet
/// accepted whose branch was cut from this lane. Example: c4/k2 integrated, c6/k3 returned -> [c4/k2].
fn integration_entries(state: &NmkState, key: &LaneKey) -> Vec<Entry> {
    let order: Vec<(&str, &str)> = state
        .lane(key)
        .and_then(|lane| lane.trial.as_ref())
        .iter()
        .flat_map(|trial| trial.entries.iter())
        .map(|entry| (entry.change_id.as_str(), entry.worker.as_str()))
        .collect();
    let mut entries: Vec<(usize, u64, Entry)> = Vec::new();
    for (id, change) in &state.changes {
        if !change.open() || change.base.as_ref() != Some(key) {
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

/// The deliveries one change's accepted round lands: the last review's integrated ones. Their
/// heads are squashed, their `--cmd` cases run again on a landing candidate that differs from
/// the tree they passed on.
/// Example: c4 round 2, k2 integrated and k5 empty -> [(k2, delivery nmk/c4 at 3f2a)].
pub(super) fn landing_deliveries<'a>(
    state: &'a NmkState,
    change_id: &str,
) -> Vec<(&'a String, &'a crate::nmk_model::NmkDelivery)> {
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
        .filter_map(|worker| change.deliveries.get_key_value(worker))
        .collect()
}

/// Whether a `--cmd` case may read a changed path: anything but another step's document.
/// Example: ("gsdv-spec/t002.md", own "gsdv-spec/t001.md") -> false.
fn check_relevant(path: &str, own_document: &str) -> bool {
    !path.starts_with(nmk_branch::SPEC_PREFIX) || path == own_document
}

/// The step document of `base` with the step checked off, as a commit on `base`; None when
/// the step has no cases, is checked already, or the document cannot be read there.
/// Example: (7c0d9e1, "gsdv-spec/t.md", "marjie") -> Some(commit "spec(marjie): 验收通过").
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

/// Squash a change's branch heads into one commit on the lane's branch, put the step's
/// check-off on top when the branch is the spec branch, and advance the branch in one step
/// (with every checkout of it); on success the change's branches are archived. A development
/// change with `--cmd` cases whose candidate differs from the tree they passed on, in paths they
/// may read, asks for them to run first; `--on` evidence is bound to the deployed build and is
/// never run again. When only the step document is in the way, the code lands alone and the
/// check-off waits (G2). A change with no heads (every delivery changed nothing) squashes
/// nothing and only checks off. Example: c84 on main 1b42a4e -> commit 7c0d9e1 + check-off;
/// c4 with an empty delivery -> check-off only.
async fn land(repo: &Path, branch: &str, input: &LandInput) -> Result<Landed, anyhow::Error> {
    let Some(old) = nmk_trunk::branch_head(repo, branch).await? else {
        anyhow::bail!("target branch {branch} is gone");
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
    // Nothing new for the branch (e.g. a repeat after a restart): only the check-off is left.
    let base = if files.is_empty() {
        old.clone()
    } else {
        squash
    };
    let mut document = None;
    let mut tip = None;
    if let Some(spec) = &input.spec {
        if !files.is_empty()
            && let Some(tested) = &input.tested_tree
        {
            let tree = nmk_git::git(repo, &["rev-parse", &format!("{base}^{{tree}}")], &[]).await?;
            let need = match tested {
                None => true,
                Some(tested) if tested == &tree => false,
                Some(tested) => nmk_trunk::changed_paths(repo, tested, &tree)
                    .await?
                    .iter()
                    .any(|path| check_relevant(path, &spec.document)),
            };
            if need {
                return Ok(Landed::NeedsCheck);
            }
        }
        if input.tick_here {
            tip = tick_commit(repo, &base, &spec.document, &spec.step).await;
            document = Some(spec.document.clone());
        }
    }
    let target = tip.clone().unwrap_or_else(|| base.clone());
    // Off the spec branch the check-off always follows on the spec branch's lane.
    let mut tick_pending = input.spec.is_some() && !input.tick_here;
    let mut head = target.clone();
    if target != old {
        match nmk_trunk::advance(repo, branch, &old, &target).await? {
            Advanced::Done => {}
            Advanced::Overlap { checkout, paths } => {
                let document_only =
                    tip.is_some() && paths.iter().all(|path| Some(path) == document.as_ref());
                if !document_only {
                    return Ok(Landed::Blocked(checkout, paths));
                }
                tick_pending = true;
                tip = None;
                head = base.clone();
                if base != old {
                    match nmk_trunk::advance(repo, branch, &old, &base).await? {
                        Advanced::Done => {}
                        Advanced::Overlap { checkout, paths } => {
                            return Ok(Landed::Blocked(checkout, paths));
                        }
                        Advanced::Moved(_) => return Ok(Landed::Moved),
                    }
                }
            }
            Advanced::Moved(_) => return Ok(Landed::Moved),
        }
    }
    for archived in &input.branches {
        if let Err(error) = nmk_branch::archive(repo, archived, &input.change).await {
            log::warn!("NMK could not archive {archived}: {error:#}");
        }
    }
    // The change is in its branch: its plan snapshots need no keeping any more (O-66).
    for snapshot in &input.snapshots {
        if let Err(error) = crate::nmk_snapshot_ref::drop_change(snapshot, &input.change).await {
            log::warn!(
                "NMK could not drop the spec snapshot refs of {} in {}: {error:#}",
                input.change,
                snapshot.display()
            );
        }
    }
    let now = crate::file_sink::now_ms() / 1000;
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
        ticked: tip.is_some(),
    })
}

/// Commit a deferred check-off on the spec branch head; true when it is in (or no longer
/// needed), false while the document still has uncommitted edits in a checkout of the spec
/// branch (the repository directory or another worktree) or the branch moved.
/// Example: marjie's document committed by the user -> "spec(marjie): 验收通过" on main.
async fn tick_later(repo: &Path, spec_branch: &str, spec: &StepSpec) -> anyhow::Result<bool> {
    let Some(old) = nmk_trunk::branch_head(repo, spec_branch).await? else {
        anyhow::bail!("spec branch {spec_branch} is gone");
    };
    let Some(new) = tick_commit(repo, &old, &spec.document, &spec.step).await else {
        return Ok(true);
    };
    Ok(nmk_trunk::advance(repo, spec_branch, &old, &new).await? == Advanced::Done)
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
impl WorkspaceRuntime {
    /// Queue an accepted change for its target branch when its round has merged branches or
    /// it is a development change, whose step the landing checks off even with nothing to
    /// squash; false when there is neither (a smoke or research change).
    /// Example: c4 accepted -> queued; c4 development whose delivery changed nothing -> queued
    /// (lands as a check-off only); c5 smoke -> false.
    pub(super) fn nmk_queue_land(&mut self, index: usize, change_id: &str) -> bool {
        let path = self.slots[index].data.path.clone();
        let tick = self.nmk_step_spec(index, change_id).is_some();
        let state = &mut self.slots[index].data.nmk;
        if landing_deliveries(state, change_id).is_empty() && !tick {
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
    /// the step is not in the workflow. Example: c84 -> ("gsdv-spec/…/t001.md", marjie).
    fn nmk_step_spec(&self, index: usize, change_id: &str) -> Option<StepSpec> {
        let change = self.slots[index].data.nmk.changes.get(change_id)?;
        if change.kind != crate::nmk_model::NmkTaskKind::Development {
            return None;
        }
        let target = change.target();
        let node = self.nmk_requirement(index, target)?;
        Some(StepSpec {
            document: node.repo_document.to_str()?.to_owned(),
            step: target.rsplit('-').next().unwrap_or(target).to_owned(),
        })
    }

    /// Everything a landing needs from the ledger, e.g. c84 -> heads, branches, step, tree.
    fn nmk_land_input(&self, index: usize, change_id: &str, tick_here: bool) -> LandInput {
        let state = &self.slots[index].data.nmk;
        let change = state.changes.get(change_id);
        let landing = landing_deliveries(state, change_id);
        // Only `--cmd` cases are run again. The squash was checked when every landing delivery
        // with such cases carries the same tree: one delivery's gate, or a landing run over all
        // of them; several gates always run again.
        let checked: Vec<&NmkVerified> = landing
            .iter()
            .filter_map(|(_, delivery)| delivery.verified.as_ref())
            .filter(|verified| !verified.commands().is_empty())
            .collect();
        let tested_tree = (!checked.is_empty()).then(|| {
            checked
                .first()
                .and_then(|first| first.tree.clone())
                .filter(|tree| checked.iter().all(|v| v.tree.as_ref() == Some(tree)))
        });
        LandInput {
            change: change_id.to_owned(),
            heads: landing
                .iter()
                .map(|(_, delivery)| delivery.head.clone())
                .collect(),
            branches: change
                .map(|c| c.branches.values().cloned().collect())
                .unwrap_or_default(),
            message: self.nmk_squash_message(index, change_id),
            spec: self.nmk_step_spec(index, change_id),
            snapshots: self.nmk_snapshot_repos(index, change_id),
            tick_here,
            tested_tree,
        }
    }

    /// Lane a change's check-off goes to: its repository's spec branch; None while that is
    /// unknown. Example: c91 in svc/a (spec branch main) -> svc/a · main.
    fn nmk_tick_lane(&self, index: usize, change_id: &str) -> Option<LaneKey> {
        let change = self.slots[index].data.nmk.changes.get(change_id)?;
        let repo = self.nmk_change_repo(index, change)?;
        let branch = self.nmk_spec_branch(index, repo).ok()?;
        Some(LaneKey::new(repo.to_path_buf(), branch))
    }

    /// Why a development change may not land yet: prerequisites (`前置`) of its step, or of a
    /// node above it, that are not done (design 2.6); None when it may land.
    /// Example: c91 waits for zettos-build#c77e01 -> "前置未完成：zettos-build#…（zettos-task#a1b2/c3d4 [1]）".
    fn nmk_prereq_reason(&self, index: usize, change_id: &str) -> Option<String> {
        let change = self.slots[index].data.nmk.changes.get(change_id)?;
        let node = self.nmk_requirement(index, change.target())?;
        if node.kind != data::WorkflowAgentTargetKind::Step {
            return None;
        }
        let facts = self.nmk_facts(index);
        let graph = &facts.graph;
        let at = graph.find(&node.spec_id)?;
        let pending: Vec<String> = graph
            .waits(at)
            .iter()
            .filter(|wait| !graph.done(wait.from))
            .map(|wait| {
                format!(
                    "{}（{} [{}]）",
                    graph.nodes[wait.from].id, graph.nodes[wait.doc].id, wait.no
                )
            })
            .collect();
        (!pending.is_empty()).then(|| format!("{PREREQ_PREFIX}{}", pending.join("，")))
    }

    /// The graph was loaded again (a part may have been checked off): redo every landing held
    /// for prerequisites once (G4=b; event-driven, never polled). One still waiting refreshes
    /// its item quietly. Example: zettos-build#c77e01 checked -> c91 lands.
    pub(super) fn nmk_retry_prerequisites(&mut self, index: usize) {
        let state = &self.slots[index].data.nmk;
        let held: Vec<u64> = state
            .changes
            .values()
            .flat_map(|change| change.blocks.iter())
            .filter(|block| {
                // One that still waits for changes or decisions is continued only by its waits.
                block.action == BlockedAction::Land
                    && block.reason.starts_with(PREREQ_PREFIX)
                    && !block.waiting(state)
            })
            .map(|block| block.id)
            .collect();
        if held.is_empty() {
            return;
        }
        let view = self.slots[index].nmk.get_or_insert_default();
        view.continuing.extend(held);
        self.nmk_run_merge(index);
    }

    /// Whether a lane's trial worktree differs from what the ledger wants, sits on an old
    /// branch head, should be removed (nothing awaits a verdict, G9=a) or was not checked since
    /// gsdv started. Example: c6 returned while merged -> true.
    fn nmk_trial_stale(&self, index: usize, key: &LaneKey) -> bool {
        let state = &self.slots[index].data.nmk;
        let wanted: Vec<NmkIntegrated> = integration_entries(state, key)
            .iter()
            .map(Entry::key)
            .collect();
        let lane = state.lane(key);
        let trial = lane.and_then(|lane| lane.trial.as_ref());
        let held = trial.map(nmk_integration::tried).unwrap_or_default();
        let moved = match (trial, lane) {
            (Some(trial), Some(lane)) => !lane.head.is_empty() && trial.base != lane.head,
            _ => false,
        };
        let checked = self
            .nmk_view(&self.slots[index].data.path)
            .is_some_and(|view| view.trials_checked.contains(key));
        wanted != held
            || (wanted.is_empty() && trial.is_some())
            || (moved && !wanted.is_empty())
            || (!checked && (trial.is_some() || !wanted.is_empty()))
    }

    /// Lanes that may have work: landings, deferred check-offs, deliveries awaiting a verdict
    /// and lanes with a trial worktree. Example: c4 accepted on (., main) -> {(., main)}.
    fn nmk_lane_keys(&self, index: usize) -> BTreeSet<LaneKey> {
        let state = &self.slots[index].data.nmk;
        let mut keys: BTreeSet<LaneKey> = state
            .lanes
            .iter()
            .filter(|lane| lane.trial.is_some())
            .map(|lane| lane.key.clone())
            .collect();
        for (id, change) in &state.changes {
            if let Some(base) = &change.base
                && (state.landing(id) || change.open())
            {
                keys.insert(base.clone());
            }
            if change.tick_pending
                && let Some(key) = self.nmk_tick_lane(index, id)
            {
                keys.insert(key);
            }
        }
        keys
    }

    /// The next job of one lane: its first landing in acceptance order (held changes are
    /// skipped, a change whose landing `--cmd` run runs is waited for: strict FIFO per lane, G3; a
    /// change with prerequisites not done is held), else its deferred check-offs when allowed,
    /// else a rebuild when its trial worktree is stale.
    /// Example: [c4 held, c6 in its landing run, c9] -> None for landings; [c4 held, c9] -> Land(c9).
    fn nmk_lane_job(&mut self, index: usize, key: &LaneKey, ticks: bool) -> Option<LaneJob> {
        let path = self.slots[index].data.path.clone();
        let continuing = self
            .nmk_view(&path)
            .map(|view| view.continuing.clone())
            .unwrap_or_default();
        let queue: Vec<String> = {
            let state = &self.slots[index].data.nmk;
            state
                .land_queue
                .iter()
                .filter(|id| {
                    state
                        .changes
                        .get(*id)
                        .is_some_and(|change| change.base.as_ref() == Some(key))
                })
                .cloned()
                .collect()
        };
        for id in queue {
            let state = &self.slots[index].data.nmk;
            let change = &state.changes[&id];
            // A spent wait (all its targets done) is a redo in progress, also after a restart.
            let held = change.blocks.iter().any(|block| {
                matches!(block.action, BlockedAction::Land)
                    && !continuing.contains(&block.id)
                    && !block.spent(state)
            });
            if held {
                continue;
            }
            if change.verify.is_some() {
                break;
            }
            if let Some(reason) = self.nmk_prereq_reason(index, &id) {
                self.nmk_hold(index, &id, BlockedAction::Land, &reason);
                continue;
            }
            return Some(LaneJob::Land(id));
        }
        if ticks {
            let state = &self.slots[index].data.nmk;
            let due: Vec<String> = state
                .changes
                .iter()
                .filter(|(_, change)| change.tick_pending)
                .map(|(id, _)| id.clone())
                .filter(|id| self.nmk_tick_lane(index, id).as_ref() == Some(key))
                .collect();
            if !due.is_empty() {
                return Some(LaneJob::Tick(due));
            }
        }
        self.nmk_trial_stale(index, key).then_some(LaneJob::Sync)
    }

    /// Start the next job of every idle lane: a landing, else a deferred check-off the last
    /// trigger allows, else a rebuild when the trial worktree is stale. Waits for the git check
    /// and the first workflow load (the graph decides prerequisites and targets).
    /// Example: c4 accepted -> squash + check-off + advance + rebuild on (., main).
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
        if !self.nmk_facts(index).loaded {
            // The workflow load reruns this when it installs the graph.
            return;
        }
        let ticks = self.nmk_view(&path).is_some_and(|view| view.tick_retry);
        let mut ticked = false;
        for key in self.nmk_lane_keys(index) {
            let idle = self.nmk_view(&path).is_none_or(|view| {
                !view.merging.contains(&key)
                    && view
                        .lane_retry_at
                        .get(&key)
                        .is_none_or(|at| Instant::now() >= *at)
            });
            if !idle {
                continue;
            }
            let Some(job) = self.nmk_lane_job(index, &key, ticks) else {
                continue;
            };
            ticked |= matches!(job, LaneJob::Tick(_));
            self.nmk_spawn_lane(index, key, job);
        }
        if ticked {
            // One try per trigger; the next landing, continue, N turn or start allows another.
            self.slots[index].nmk.get_or_insert_default().tick_retry = false;
        }
    }

    /// Run one lane job in the background: land, check off, then bring the lane's trial
    /// worktree up to date (or remove it when nothing awaits a verdict).
    /// Example: (svc/a · main, Land(c4)) -> squash on main, trial rebuilt.
    fn nmk_spawn_lane(&mut self, index: usize, key: LaneKey, job: LaneJob) {
        let path = self.slots[index].data.path.clone();
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let repo = self.nmk_repo_path(index, &key.repo);
        let tick_here = self.nmk_spec_branch(index, &key.repo).ok().as_deref() == Some(&key.branch);
        let trial_path =
            nmk_integration::root(&dir, &self.nmk_repo_key(index, &key.repo), &key.branch);
        let state = &self.slots[index].data.nmk;
        let entries = integration_entries(state, &key);
        let current = state.lane(&key).and_then(|lane| lane.trial.clone());
        let last_head = state
            .lane(&key)
            .map(|lane| lane.head.clone())
            .unwrap_or_default();
        let input = match &job {
            LaneJob::Land(change) => Some(self.nmk_land_input(index, change, tick_here)),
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
        view.merging.insert(key.clone());
        let tx = self.app_event_tx.clone();
        // Until a lane's first pass after a start, its work shows in the status area.
        let startup = (!view.trials_checked.contains(&key)).then(|| {
            let step = if matches!(job, LaneJob::Land(_)) {
                StartupStep::Landing
            } else {
                StartupStep::Integration
            };
            super::git_check::startup_progress(tx.clone(), path.clone(), step)
        });
        if let Some(report) = &startup {
            let item = match &job {
                LaneJob::Land(change) => change.clone(),
                _ => key.to_string(),
            };
            report(0, 0, &item);
        }
        let lane = job.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let quiet = |_: usize, _: usize, _: &str| {};
            let progress: nmk_integration::Progress<'_> = match &startup {
                Some(report) => report,
                None => &quiet,
            };
            let result: Result<LaneOutput, anyhow::Error> = async {
                let mut out = LaneOutput::default();
                if let Some(input) = &input {
                    let landed = land(&repo, &key.branch, input).await?;
                    let done = matches!(landed, Landed::Done { .. });
                    out.landed = Some(landed);
                    if !done {
                        return Ok(out);
                    }
                }
                for (change, spec) in &specs {
                    let done = tick_later(&repo, &key.branch, spec).await?;
                    out.ticked.push((change.clone(), done));
                }
                let head = nmk_trunk::branch_head(&repo, &key.branch).await?;
                let head = match head {
                    Some(head) => head,
                    None if entries.is_empty() => last_head,
                    None => anyhow::bail!("target branch {} is gone", key.branch),
                };
                out.head = Some(head.clone()).filter(|head| !head.is_empty());
                let synced = nmk_integration::sync(
                    &repo,
                    &trial_path,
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
            (tx)(RuntimeEvent::Merged(path, key, lane, result));
        });
    }

    /// Directory name of a repository in gsdv-owned folders, e.g. svc/a -> "a-1f2e3d4c".
    pub(super) fn nmk_repo_key(&self, index: usize, repo: &Path) -> String {
        let name = self
            .nmk_repo_path(index, repo)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        crate::workspace_repos::repo_key(&name, repo)
    }

    /// Apply a lane outcome, e.g. a landing done -> the change is in its branch and its
    /// dependents are told; a rebuild -> waiting deliveries that got in go to review.
    pub(super) fn nmk_merged(&mut self, path: &Path, key: LaneKey, job: LaneJob, result: LaneDone) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        let view = self.slots[index].nmk.get_or_insert_default();
        view.merging.remove(&key);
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
                // 合入、勾选与同步都改仓库目录：gsdv 自己写完立即检查可见文件。
                (self.present)(Presentation::CheckFiles(path.to_path_buf()));
                let view = self.slots[index].nmk.get_or_insert_default();
                view.lane_retry_at.remove(&key);
                view.lane_error = None;
                if let LaneJob::Land(change) = &job
                    && let Some(landed) = out.landed.take()
                {
                    self.nmk_landed(index, change, landed);
                }
                let mut spec_moved = false;
                for (change, done) in std::mem::take(&mut out.ticked) {
                    let outcome = if done {
                        LandOutcome::Checked
                    } else {
                        LandOutcome::CheckWaits
                    };
                    nmk_journal::record(
                        path,
                        NmkEvent::Land,
                        json!({"change": change, "outcome": outcome.as_str(), "lane": key.to_string()}),
                    );
                    if done
                        && let Some(change) = self.slots[index].data.nmk.changes.get_mut(&change)
                    {
                        change.tick_pending = false;
                        spec_moved = true;
                        self.mark_workspace_store_dirty();
                    }
                }
                if spec_moved {
                    // A step was checked off: the spec checkout and the graph follow (G4=b).
                    (self.present)(Presentation::Refresh(path.to_owned()));
                }
                if let Some(head) = out.head.take() {
                    let lane = self.slots[index].data.nmk.lane_mut(&key);
                    if lane.head != head {
                        lane.head = head;
                        self.mark_workspace_store_dirty();
                    }
                }
                if let Some(synced) = out.synced.take() {
                    self.nmk_apply_synced(index, &key, synced);
                }
            }
            Err(error) => self.nmk_lane_failed(index, &key, &job, &error),
        }
        self.nmk_run_merge(index);
        // The K may be free now, and a queued K can take its slot.
        self.nmk_drain_worktree_queue(index);
    }

    /// Record a lane error: journal, log, back off that lane, pause on a full disk.
    /// Example: git index.lock held -> that lane retried after 30 s.
    fn nmk_lane_failed(&mut self, index: usize, key: &LaneKey, job: &LaneJob, error: &str) {
        let path = self.slots[index].data.path.clone();
        let change = match job {
            LaneJob::Land(change) => Some(change.clone()),
            LaneJob::Tick(_) | LaneJob::Sync => None,
        };
        nmk_journal::record(
            &path,
            NmkEvent::MergeFailed,
            json!({"agent": GSDV_ACTOR, "change": change, "lane": key.to_string(),
                "job": format!("{job:?}"), "error": error}),
        );
        log::warn!("NMK lane {key} job {job:?} failed: {error}");
        self.slots[index]
            .nmk
            .get_or_insert_default()
            .lane_retry_at
            .insert(key.clone(), Instant::now() + RETRY_AFTER);
        if error.starts_with("NMK checkout rollback failed") {
            let manager = self.nmk_pause_manager(index, None);
            self.pause_nmk_environment(index, &manager, GSDV_ACTOR, error, None);
        } else {
            self.pause_nmk_for_delivery_failure(&path, GSDV_ACTOR, error);
        }
        // A retry that fails the same way every 30 s is not news; a new error is.
        let view = self.slots[index].nmk.get_or_insert_default();
        if view.lane_error.as_deref() != Some(error) {
            view.lane_error = Some(error.to_owned());
            self.push_toast(format!("NMK lane {key}: {error}"), ToastLevel::Error);
        }
    }

    /// Install a lane's rebuilt trial worktree (or its removal). Checked or waiting
    /// deliveries that got in route now; deliveries left out only because other pending ones
    /// overlap them wait; the rest no longer merge into the branch and go back to their K.
    /// Example: the user committed on main where c4 also writes -> c4/k2 bounced.
    fn nmk_apply_synced(&mut self, index: usize, key: &LaneKey, synced: Synced) {
        let path = self.slots[index].data.path.clone();
        let view = self.slots[index].nmk.get_or_insert_default();
        view.trials_checked.insert(key.clone());
        nmk_journal::record(
            &path,
            NmkEvent::Integration,
            json!({"lane": key.to_string(),
                "base": synced.integration.as_ref().map(|trial| &trial.base),
                "head": synced.integration.as_ref().map(|trial| &trial.head),
                "entries": synced.integration.iter().flat_map(|trial| trial.entries.iter())
                    .map(|e| format!("{}/{}", e.change_id, e.worker)).collect::<Vec<_>>(),
                "conflicts": synced.conflicts.iter()
                    .map(|c| format!("{}/{}", c.change_id, c.worker)).collect::<Vec<_>>(),
                "waiting": synced.conflicts.iter().filter(|c| c.alone)
                    .map(|c| format!("{}/{}", c.change_id, c.worker)).collect::<Vec<_>>(),
                "spec_taken": synced.spec_taken}),
        );
        let state = &mut self.slots[index].data.nmk;
        state.lane_mut(key).trial = synced.integration;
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
                "{} by {} no longer merges into its target branch {} plus the other deliveries awaiting a verdict, so gsdv took it out of the trial worktree: {}",
                conflict.change_id, conflict.worker, key.branch, conflict.detail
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
        if !change.open() && !state.landing(change_id) {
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
                "{text}\ngsdv merges the target branch into your branch: resolve any conflicts, commit, keep the change and deliver again."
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

    /// Finish a landing: the change is in its target branch, its `--cmd` cases run first, it is
    /// held (a block item, until the user continues), or it no longer merges and its accepted
    /// round turns into a return. Example: c4 landed -> its landing item is gone.
    pub(super) fn nmk_landed(&mut self, index: usize, change_id: &str, landed: Landed) {
        let path = self.slots[index].data.path.clone();
        let key = self.slots[index]
            .data
            .nmk
            .changes
            .get(change_id)
            .and_then(|change| change.base.clone())
            .unwrap_or_default();
        match landed {
            Landed::Done {
                old,
                commit,
                files,
                tick_pending,
                ticked,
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
                change.landed_range = commit.as_ref().map(|commit| crate::nmk_patch::Range {
                    from: old.clone(),
                    to: commit.clone(),
                });
                change.tick_pending = tick_pending;
                // Consecutive failures count until the change is in the trunk (G5).
                change.verify_failures.clear();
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
                    state.lane_mut(&key).head = commit.clone();
                    nmk_journal::record(
                        &path,
                        NmkEvent::TrunkAdvance,
                        json!({"change": change_id, "old": old, "new": commit,
                            "branch": key.branch, "repo": key.repo, "lane": key.to_string()}),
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
                // Holds that wait for this change (`depend`) are continued once now (O-25).
                self.nmk_release_dependents(index, change_id);
                // Its K's uses of test machines are over; a maintainer may be free now.
                self.nmk_env_settle(index);
                if ticked {
                    // The step was checked off with the squash: the spec checkout and the
                    // graph follow, and landings waiting for it are redone (G4=b).
                    (self.present)(Presentation::Refresh(path.clone()));
                }
            }
            Landed::NeedsCheck => {
                let state = &self.slots[index].data.nmk;
                let Some(change) = state.changes.get(change_id) else {
                    return;
                };
                let plan = change.plan_round();
                // The run takes its heads and commands from the landing deliveries when it
                // starts (nmk_verify_dispatch); the first one names it.
                let Some((worker, delivery)) =
                    landing_deliveries(state, change_id).into_iter().next()
                else {
                    return;
                };
                let run = NmkVerifyRun {
                    purpose: Purpose::Land,
                    worker: worker.clone(),
                    plan,
                    head: delivery.head.clone(),
                    branch: String::new(),
                    text: String::new(),
                    empty: false,
                    verified: NmkVerified::default(),
                    state: NmkVerifyState::Queued,
                    attempt: 0,
                    errors: 0,
                };
                // A continued landing keeps its item through the run: the one redo is the
                // whole landing, so a refusal after it refreshes the same item.
                self.nmk_verify_queue(index, change_id, run);
            }
            Landed::Blocked(checkout, paths) => {
                let reason = format!(
                    "uncommitted edits in {} (checked out on {}) touch {}. Commit or revert them, then continue.",
                    checkout.display(),
                    key.branch,
                    nmk_branch::sample(&paths)
                );
                self.nmk_hold(index, change_id, BlockedAction::Land, &reason);
            }
            Landed::Moved => {}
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
                    "Accepted, but gsdv could not squash it into {}: it changed in the same place since the delivery.\n{detail}\ngsdv merges {} into your branch: resolve the conflicts, commit, keep the change and deliver again.",
                    key.branch, key.branch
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
                        format!("accepted {change_id} round {round} could not be squashed into {}\n{detail}\nThe round counts as returned. It goes back to its K and comes back as a new round.", key.branch),
                    ),
                );
                self.nmk_after_return(index, change_id, round, &feedback, GSDV_ACTOR);
            }
        }
    }
}
