//! The merge lanes (one per (repository, target branch)): squash an accepted change into its
//! target branch and advance it with every checkout of it, check landed steps off on their
//! repository's spec branch, and rebuild each lane's trial worktree when what it should hold
//! changed. One job per lane at a time, lanes in parallel, all in the background.
//!
//! Priority inside a lane: landings, then deferred check-offs, then a rebuild. The ledger says
//! what each trial worktree should hold; the lane converges on it, so a verdict, a result or a
//! restart only has to ask the lanes to run. A landing that cannot go on is held until its M
//! continues it; the changes behind it go first. A landing whose prerequisites (`前置`) are not
//! done is held the same way and tried again whenever the documents are loaded again.
use super::*;
use crate::nmk_block::{BlockedAction, Blocks};
use crate::nmk_integration::{self, Entry, Synced};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{Delivery, Integrated, LaneKey, Ledger, MailKind, MergeStatus};
use crate::nmk_trunk::{Advanced, Squashed};
use crate::nmk_verify::{NmkVerified, NmkVerifyRun, NmkVerifyState, Purpose};
use crate::{nmk_branch, nmk_git, nmk_spec, nmk_trunk, nmk_worktree};
use serde_json::json;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// Pause after a failed lane job before that lane's next try, e.g. git refused a write.
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// Start of a landing hold's reason when prerequisites are not done; such holds are tried
/// again each time the documents are loaded.
pub const PREREQ_PREFIX: &str = "前置未完成：";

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
        /// document had uncommitted edits.
        tick_pending: bool,
        /// The check-off went in with the squash (the spec branch moved).
        ticked: bool,
    },
    /// It no longer merges into the branch, e.g. "conflicts in src/a.rs".
    Conflict(String),
    /// The candidate differs from the one the `--cmd` cases passed on in paths they may read:
    /// run them first.
    NeedsCheck,
    /// Uncommitted edits in a checkout of the branch touch these paths; held until continued.
    Blocked(PathBuf, Vec<String>),
    /// The branch moved under the job (the user committed); tried again on the new head.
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
pub type LaneDone = Result<LaneOutput, String>;

/// The step a development change checks off and tests, located for git.
#[derive(Debug, Clone)]
struct StepSpec {
    /// Step document relative to its repository root, e.g. "gsdv-spec/ps/p/t001.task-a.md".
    document: String,
    /// Step ID inside it, e.g. "marjie".
    step: String,
}

/// Inputs of one landing, gathered in the drain.
#[derive(Debug, Clone)]
struct LandInput {
    /// Change being landed, e.g. "c84" (names its archive tag).
    change: String,
    /// Delivered heads of the accepted round, e.g. [3f2a].
    heads: Vec<String>,
    /// Branches archived once it landed, e.g. ["nmk/main/c84"].
    branches: Vec<String>,
    /// Squash commit subject, e.g. "c84 marjie: Batch download".
    message: String,
    /// Development only: the step tested and checked off.
    spec: Option<StepSpec>,
    /// Repositories holding the change's spec snapshot refs, dropped once it landed.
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
/// accepted whose branch was cut from this lane. Example: c4/k2 integrated, c6/k3 returned ->
/// [c4/k2].
fn integration_entries(ledger: &Ledger, key: &LaneKey) -> Vec<Entry> {
    let order: Vec<(&str, &str)> = ledger
        .lane(key)
        .and_then(|lane| lane.trial.as_ref())
        .iter()
        .flat_map(|trial| trial.entries.iter())
        .map(|entry| (entry.change_id.as_str(), entry.k.as_str()))
        .collect();
    let mut entries: Vec<(usize, u64, Entry)> = Vec::new();
    for (id, change) in &ledger.changes {
        if !change.is_open() || change.accepted() || change.base.as_ref() != Some(key) {
            continue;
        }
        for (k, status) in &change.merges {
            let Some(delivery) = change.deliveries.get(k) else {
                continue;
            };
            if !matches!(
                status,
                MergeStatus::Queued | MergeStatus::Integrated { .. } | MergeStatus::Waiting { .. }
            ) || delivery.plan != change.plan_round()
            {
                continue;
            }
            let position = order
                .iter()
                .position(|(c, w)| c == id && w == k)
                .unwrap_or(usize::MAX);
            entries.push((
                position,
                serial(id),
                Entry {
                    change_id: id.clone(),
                    k: k.clone(),
                    plan: delivery.plan,
                    head: delivery.head.clone(),
                },
            ));
        }
    }
    entries.sort_by(|a, b| (a.0, a.1, &a.2.k).cmp(&(b.0, b.1, &b.2.k)));
    entries.into_iter().map(|(_, _, entry)| entry).collect()
}

/// Numeric part of a change ID for ordering, e.g. "c12" -> 12.
fn serial(id: &str) -> u64 {
    id.trim_start_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .unwrap_or(0)
}

/// The deliveries one change's accepted round lands: the last round's integrated ones. Their
/// heads are squashed, their `--cmd` cases run again on a landing candidate that differs from
/// the tree they passed on. Example: c4 round 2, k2 integrated -> [(k2, delivery at 3f2a)].
pub(super) fn landing_deliveries<'a>(
    ledger: &'a Ledger,
    change_id: &str,
) -> Vec<(&'a String, &'a Delivery)> {
    let Some(change) = ledger.changes.get(change_id) else {
        return Vec::new();
    };
    let Some(review) = change.reviews.last() else {
        return Vec::new();
    };
    review
        .results
        .keys()
        .filter(|k| matches!(change.merges.get(*k), Some(MergeStatus::Integrated { .. })))
        .filter_map(|k| change.deliveries.get_key_value(k))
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
/// (with every checkout of it); on success the change's branch is archived. A development
/// change with `--cmd` cases whose candidate differs from the tree they passed on, in paths they
/// may read, asks for them to run first. When only the step document is in the way, the code
/// lands alone and the check-off waits. A change with no heads (its delivery changed nothing)
/// squashes nothing and only checks off. Example: c84 on main 1b42a4e -> commit 7c0d9e1 +
/// check-off; c4 with an empty delivery -> check-off only.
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
    // The change is in its branch: its plan snapshots need no keeping any more.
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
/// needed), false while the document has uncommitted edits in a checkout or the branch moved.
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

impl WorkspaceRuntime {
    /// Queue an accepted change for its target branch when its round has merged branches or
    /// it is a development change, whose step the landing checks off even with nothing to
    /// squash; false when there is neither. Example: c4 accepted -> queued; c5 smoke -> false.
    pub(super) fn nmk_queue_land(&mut self, index: usize, change_id: &str) -> bool {
        let path = self.slots[index].data.path.clone();
        let tick = self.nmk_step_spec(index, change_id).is_some();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return false;
        };
        if landing_deliveries(ledger, change_id).is_empty() && !tick {
            // Nothing goes into a branch: the change is done here.
            if let Some(change) = ledger.changes.get_mut(change_id) {
                change.landed_at = Some(crate::file_sink::now_ms());
            }
            nmk_journal::record(
                &path,
                NmkEvent::Land,
                json!({"change": change_id, "outcome": "nothing_to_land"}),
            );
            self.nmk_remove_worktree(index, change_id);
            return false;
        }
        if !ledger.landing(change_id) {
            ledger.land_queue.push_back(change_id.to_owned());
        }
        nmk_journal::record(
            &path,
            NmkEvent::Land,
            json!({"change": change_id, "outcome": "queued", "queue": ledger.land_queue}),
        );
        self.nmk_run_merge(index);
        true
    }

    /// Commit subject of a change's squash, e.g. "c84 marjie: Batch download".
    fn nmk_squash_message(&self, index: usize, change_id: &str) -> String {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return change_id.to_owned();
        };
        let Some(change) = ledger.changes.get(change_id) else {
            return change_id.to_owned();
        };
        let label = self
            .nmk_spec_node(index, &change.node)
            .map(|node| node.label.clone())
            .unwrap_or_else(|| change.text.clone());
        let step = change.node.rsplit('/').next().unwrap_or_default();
        let title = label.lines().next().unwrap_or_default();
        format!("{change_id} {step}: {title}")
    }

    /// The step a development change tests and checks off; None for other kinds or when the
    /// step is not in the documents. Example: c84 -> ("gsdv-spec/…/t001.md", marjie).
    fn nmk_step_spec(&self, index: usize, change_id: &str) -> Option<StepSpec> {
        let change = self.nmk_ledger(index).ok()?.changes.get(change_id)?;
        if change.kind != crate::nmk_model::NmkTaskKind::Development {
            return None;
        }
        let node = self.nmk_spec_node(index, &change.node)?;
        if node.kind != crate::data::WorkflowAgentTargetKind::Step {
            return None;
        }
        Some(StepSpec {
            document: node.repo_document.to_str()?.to_owned(),
            step: change.node.rsplit('/').next()?.to_owned(),
        })
    }

    /// Repositories holding the snapshot refs of a change, as absolute paths.
    /// Example: c36 of the workspace repository -> [/w].
    fn nmk_snapshot_repos(&self, index: usize, change_id: &str) -> Vec<PathBuf> {
        let Some(change) = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.changes.get(change_id))
        else {
            return Vec::new();
        };
        let mut repos: Vec<PathBuf> = Vec::new();
        for spec in change.plan_specs.values() {
            for repo in std::iter::once(&spec.repo)
                .chain(spec.references.iter().map(|reference| &reference.repo))
            {
                let path = self.nmk_repo_path(index, repo);
                if !repos.contains(&path) {
                    repos.push(path);
                }
            }
        }
        repos
    }

    /// Everything a landing needs from the ledger, e.g. c84 -> heads, branch, step, tree.
    fn nmk_land_input(&self, index: usize, change_id: &str, tick_here: bool) -> LandInput {
        let ledger = self.nmk_ledger(index).ok();
        let landing = ledger
            .map(|ledger| landing_deliveries(ledger, change_id))
            .unwrap_or_default();
        // Only `--cmd` cases are run again. The squash was checked when every landing delivery
        // with such cases carries the same tree.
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
            branches: ledger
                .and_then(|ledger| ledger.changes.get(change_id))
                .map(|change| vec![change.branch.clone()])
                .unwrap_or_default(),
            message: self.nmk_squash_message(index, change_id),
            spec: self.nmk_step_spec(index, change_id),
            snapshots: self.nmk_snapshot_repos(index, change_id),
            tick_here,
            tested_tree,
        }
    }

    /// Lane a change's check-off goes to: its repository's spec branch; None while unknown.
    /// Example: c91 in svc/a (spec branch main) -> svc/a · main.
    fn nmk_tick_lane(&self, index: usize, change_id: &str) -> Option<LaneKey> {
        let change = self.nmk_ledger(index).ok()?.changes.get(change_id)?;
        let repo = self.nmk_change_repo(index, change)?;
        let branch = self.nmk_spec_branch(index, &repo).ok()?;
        Some(LaneKey::new(repo, branch))
    }

    /// Why a development change may not land yet: prerequisites (`前置`) of its step, or of a
    /// node above it, that are not done; None when it may land.
    /// Example: c91 waits for zettos-build#c77e01 -> "前置未完成：zettos-build#…（… [1]）".
    fn nmk_prereq_reason(&self, index: usize, change_id: &str) -> Option<String> {
        let change = self.nmk_ledger(index).ok()?.changes.get(change_id)?;
        let node = self.nmk_spec_node(index, &change.node)?;
        if node.kind != crate::data::WorkflowAgentTargetKind::Step {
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

    /// The documents were loaded again (a part may have been checked off): every landing held
    /// for prerequisites is tried once more. Example: zettos-build#c77e01 checked -> c91 lands.
    pub(super) fn nmk_retry_prerequisites(&mut self, index: usize) {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let held: Vec<String> = ledger
            .changes
            .iter()
            .filter(|(_, change)| {
                change.blocks.iter().any(|block| {
                    block.action == BlockedAction::Land
                        && block.waits_for.is_empty()
                        && block.reason.starts_with(PREREQ_PREFIX)
                })
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in held {
            self.nmk_unhold(index, &id, &BlockedAction::Land);
        }
    }

    /// Whether a lane's trial worktree differs from what the ledger wants, sits on an old
    /// branch head, should be removed (nothing awaits a verdict) or was not checked since gsdv
    /// started. Example: c6 returned while merged -> true.
    fn nmk_trial_stale(&self, index: usize, key: &LaneKey) -> bool {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return false;
        };
        let wanted: Vec<Integrated> = integration_entries(ledger, key)
            .iter()
            .map(Entry::key)
            .collect();
        let lane = ledger.lane(key);
        let trial = lane.and_then(|lane| lane.trial.as_ref());
        let held = trial.map(nmk_integration::tried).unwrap_or_default();
        let moved = match (trial, lane) {
            (Some(trial), Some(lane)) => !lane.head.is_empty() && trial.base != lane.head,
            _ => false,
        };
        let checked = self.slots[index]
            .nmk
            .as_ref()
            .is_some_and(|view| view.line.trials_checked.contains(key));
        wanted != held
            || (wanted.is_empty() && trial.is_some())
            || (moved && !wanted.is_empty())
            || (!checked && (trial.is_some() || !wanted.is_empty()))
    }

    /// Lanes that may have work: landings, deferred check-offs, deliveries awaiting a verdict
    /// and lanes with a trial worktree. Example: c4 accepted on (., main) -> {(., main)}.
    fn nmk_lane_keys(&self, index: usize) -> BTreeSet<LaneKey> {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return BTreeSet::new();
        };
        let mut keys: BTreeSet<LaneKey> = ledger
            .lanes
            .iter()
            .filter(|lane| lane.trial.is_some())
            .map(|lane| lane.key.clone())
            .collect();
        for (id, change) in &ledger.changes {
            if let Some(base) = &change.base
                && (ledger.landing(id) || change.is_open())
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
    /// skipped, a change whose landing `--cmd` run runs is waited for: strict FIFO per lane; a
    /// change with prerequisites not done is held), else its deferred check-offs when allowed,
    /// else a rebuild when its trial worktree is stale.
    /// Example: [c4 held, c6 in its landing run, c9] -> None for landings.
    fn nmk_lane_job(&mut self, index: usize, key: &LaneKey, ticks: bool) -> Option<LaneJob> {
        let queue: Vec<String> = {
            let ledger = self.nmk_ledger(index).ok()?;
            ledger
                .land_queue
                .iter()
                .filter(|id| {
                    ledger
                        .changes
                        .get(*id)
                        .is_some_and(|change| change.base.as_ref() == Some(key))
                })
                .cloned()
                .collect()
        };
        for id in queue {
            let ledger = self.nmk_ledger(index).ok()?;
            let change = &ledger.changes[&id];
            let held = change.blocks.held(&BlockedAction::Land).is_some();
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
            let ledger = self.nmk_ledger(index).ok()?;
            let due: Vec<String> = ledger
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

    /// Start the next job of every idle lane. Waits for the engine and the first documents
    /// load (the graph decides prerequisites and targets) and does nothing while NMK is paused.
    /// Example: c4 accepted -> squash + check-off + advance + rebuild on (., main).
    pub(super) fn nmk_run_merge(&mut self, index: usize) {
        if !self.nmk_line_ready(index) {
            return;
        }
        if self
            .nmk_ledger(index)
            .map_or(true, |ledger| ledger.environment_pause.is_some())
        {
            // Nothing writes to disk while paused (the disk guard may be why).
            return;
        }
        let ticks = self.nmk_line(index).tick_retry;
        let mut ticked = false;
        for key in self.nmk_lane_keys(index) {
            let line = self.nmk_line(index);
            let idle = !line.merging.contains(&key)
                && line
                    .lane_retry_at
                    .get(&key)
                    .is_none_or(|at| Instant::now() >= *at);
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
            // One try per trigger; the next landing, continue or load allows another.
            self.nmk_line(index).tick_retry = false;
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
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let entries = integration_entries(ledger, &key);
        let current = ledger.lane(&key).and_then(|lane| lane.trial.clone());
        let last_head = ledger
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
        self.nmk_line(index).merging.insert(key.clone());
        let sink = self.nmk_line_sink();
        let lane = job.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let quiet = |_: usize, _: usize, _: &str| {};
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
                    &quiet,
                )
                .await?;
                out.synced = Some(synced);
                Ok(out)
            }
            .await;
            let result = result.map_err(|error| format!("{error:#}"));
            sink(line::LineDone::Lane(path, key, lane, result));
        });
    }

    /// Apply a lane outcome, e.g. a landing done -> the change is in its branch and mail on it
    /// says so; a rebuild -> deliveries that got in go to review.
    pub(super) fn nmk_merged(&mut self, path: &Path, key: LaneKey, job: LaneJob, result: LaneDone) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        self.nmk_line(index).merging.remove(&key);
        match result {
            Ok(mut out) => {
                let line = self.nmk_line(index);
                line.lane_retry_at.remove(&key);
                line.lane_error = None;
                if let LaneJob::Land(change) = &job
                    && let Some(landed) = out.landed.take()
                {
                    self.nmk_landed(index, change, landed);
                }
                let mut spec_moved = false;
                for (change, done) in std::mem::take(&mut out.ticked) {
                    let outcome = if done { "checked" } else { "check_waits" };
                    nmk_journal::record(
                        path,
                        NmkEvent::Land,
                        json!({"change": change, "outcome": outcome, "lane": key.to_string()}),
                    );
                    if done
                        && let Ok(ledger) = self.nmk_ledger_mut(index)
                        && let Some(change) = ledger.changes.get_mut(&change)
                    {
                        change.tick_pending = false;
                        spec_moved = true;
                    }
                }
                if spec_moved {
                    // A step was checked off: the spec checkout and the graph follow.
                    (self.present)(Presentation::Refresh(path.to_owned()));
                }
                if let Some(head) = out.head.take()
                    && self
                        .nmk_ledger(index)
                        .ok()
                        .and_then(|ledger| ledger.lane(&key))
                        .is_none_or(|lane| lane.head != head)
                    && let Ok(ledger) = self.nmk_ledger_mut(index)
                {
                    ledger.lane_mut(&key).head = head;
                }
                if let Some(synced) = out.synced.take() {
                    self.nmk_apply_synced(index, &key, synced);
                }
            }
            Err(error) => self.nmk_lane_failed(index, &key, &job, &error),
        }
        self.nmk_run_merge(index);
    }

    /// Record a lane error: journal, log, back off that lane (a timer runs the lanes again),
    /// pause NMK when a checkout could not be rolled back. Example: index.lock held -> that
    /// lane tried again after 30 s.
    fn nmk_lane_failed(&mut self, index: usize, key: &LaneKey, job: &LaneJob, error: &str) {
        let path = self.slots[index].data.path.clone();
        let change = match job {
            LaneJob::Land(change) => Some(change.clone()),
            LaneJob::Tick(_) | LaneJob::Sync => None,
        };
        nmk_journal::record(
            &path,
            NmkEvent::MergeFailed,
            json!({"change": change, "lane": key.to_string(), "job": format!("{job:?}"),
                "error": error}),
        );
        log::warn!("NMK lane {key} job {job:?} failed: {error}");
        self.nmk_line(index)
            .lane_retry_at
            .insert(key.clone(), Instant::now() + RETRY_AFTER);
        let sink = self.nmk_line_sink();
        let retry = path.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            tokio::time::sleep(RETRY_AFTER).await;
            sink(line::LineDone::Retry(retry));
        });
        if error.starts_with("NMK checkout rollback failed")
            && let Ok(ledger) = self.nmk_ledger_mut(index)
        {
            ledger
                .environment_pause
                .get_or_insert(crate::nmk_ledger::EnvironmentPause {
                    reported_by: "gsdv".into(),
                    reason: error.to_owned(),
                    at: crate::file_sink::now_ms(),
                    stopped: Vec::new(),
                });
        }
        // A retry that fails the same way every 30 s is not news; a new error is.
        let line = self.nmk_line(index);
        if line.lane_error.as_deref() != Some(error) {
            line.lane_error = Some(error.to_owned());
            self.push_toast(format!("NMK lane {key}: {error}"), ToastLevel::Error);
        }
    }

    /// Install a lane's rebuilt trial worktree (or its removal). Deliveries that got in route
    /// now; deliveries left out only because other pending ones overlap them wait; the rest no
    /// longer merge into the branch and go back to their K.
    /// Example: the user committed on main where c4 also writes -> c4/k2 bounced.
    fn nmk_apply_synced(&mut self, index: usize, key: &LaneKey, synced: Synced) {
        let path = self.slots[index].data.path.clone();
        self.nmk_line(index).trials_checked.insert(key.clone());
        nmk_journal::record(
            &path,
            NmkEvent::Integration,
            json!({"lane": key.to_string(),
                "base": synced.integration.as_ref().map(|trial| &trial.base),
                "head": synced.integration.as_ref().map(|trial| &trial.head),
                "entries": synced.integration.iter().flat_map(|trial| trial.entries.iter())
                    .map(|e| format!("{}/{}", e.change_id, e.k)).collect::<Vec<_>>(),
                "conflicts": synced.conflicts.iter()
                    .map(|c| format!("{}/{}", c.change_id, c.k)).collect::<Vec<_>>(),
                "waiting": synced.conflicts.iter().filter(|c| c.alone)
                    .map(|c| format!("{}/{}", c.change_id, c.k)).collect::<Vec<_>>(),
                "spec_taken": synced.spec_taken}),
        );
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        ledger.lane_mut(key).trial = synced.integration;
        // Deliveries the rebuild let in for the first time: merged now, routed below.
        let mut admitted = Vec::new();
        for (change_id, k, files) in synced.applied {
            let Some(change) = ledger.changes.get_mut(&change_id) else {
                continue;
            };
            let fresh = matches!(
                change.merges.get(&k),
                Some(MergeStatus::Queued | MergeStatus::Waiting { .. })
            );
            change
                .merges
                .insert(k.clone(), MergeStatus::Integrated { files });
            if fresh {
                admitted.push((change_id, k));
            }
        }
        for conflict in synced.conflicts {
            let Ok(ledger) = self.nmk_ledger_mut(index) else {
                return;
            };
            let Some(change) = ledger.changes.get_mut(&conflict.change_id) else {
                continue;
            };
            let in_review = change
                .pending_review()
                .is_some_and(|review| review.results.contains_key(&conflict.k));
            if conflict.alone && !in_review {
                // Only other pending deliveries are in the way: wait for their verdict.
                change.merges.insert(
                    conflict.k.clone(),
                    MergeStatus::Waiting {
                        behind: conflict.behind.clone(),
                    },
                );
                continue;
            }
            let text = format!(
                "{} by {} no longer merges into its target branch {} plus the other deliveries awaiting a verdict, so gsdv took it out of the trial worktree: {}",
                conflict.change_id, conflict.k, key.branch, conflict.detail
            );
            self.nmk_bounce(
                index,
                &conflict.change_id,
                &conflict.k,
                &text,
                &conflict.detail,
            );
        }
        for (change_id, k) in admitted {
            nmk_journal::record(
                &path,
                NmkEvent::Merge,
                json!({"agent": k, "change": change_id, "outcome": "integrated"}),
            );
            self.nmk_route_result(index, &change_id, &k);
        }
    }

    /// Take a delivery out of review and back to its K, `text` saying why: a pending round
    /// becomes a return, otherwise the result is reopened; either way the K reads Conflict
    /// mail on the change. Example: c4/k2 after the user committed over src/a.rs.
    pub(super) fn nmk_bounce(
        &mut self,
        index: usize,
        change_id: &str,
        k: &str,
        text: &str,
        detail: &str,
    ) {
        let path = self.slots[index].data.path.clone();
        let now = crate::file_sink::now_ms();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let Some(change) = ledger.changes.get(change_id) else {
            return;
        };
        if !change.is_open() {
            return;
        }
        let plan = change.plan_round();
        let m = change.m.clone();
        let in_review = change
            .pending_review()
            .is_some_and(|review| review.results.contains_key(k));
        nmk_journal::record(
            &path,
            NmkEvent::Merge,
            json!({"agent": k, "change": change_id, "plan": plan, "outcome": "bounced",
                "review": in_review}),
        );
        if ledger.landing(change_id) {
            self.nmk_landed(index, change_id, Landed::Conflict(detail.to_owned()));
            return;
        }
        if in_review {
            let feedback = format!(
                "{text}\nMerge the target branch into your branch, resolve any conflicts, commit, keep the change and deliver again."
            );
            let Some(round) = ledger.withdraw_review(change_id, &feedback) else {
                return;
            };
            if let Some(change) = ledger.changes.get_mut(change_id) {
                change.merges.insert(
                    k.to_owned(),
                    MergeStatus::Conflict {
                        detail: detail.to_owned(),
                    },
                );
            }
            self.nmk_after_return(index, change_id, round, &feedback, "gsdv");
            return;
        }
        ledger.reopen_conflict(change_id, k, detail);
        let mail = format!(
            "[冲突] {text}\n在 {change_id} 的 worktree 里合入目标分支、解决冲突、提交，再 result。"
        );
        let _ = ledger.append_mail(&m, Some(change_id), MailKind::Conflict, &mail, now);
    }

    /// Finish a landing: the change is in its target branch (Landed mail on it, its tree
    /// removed), its `--cmd` cases run first, it is held until its M continues it, or it no
    /// longer merges and its accepted round turns into a return. Example: c4 landed -> its
    /// landing hold is gone.
    pub(super) fn nmk_landed(&mut self, index: usize, change_id: &str, landed: Landed) {
        let path = self.slots[index].data.path.clone();
        let now = crate::file_sink::now_ms();
        let key = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.changes.get(change_id))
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
                self.nmk_line(index).tick_retry = true;
                let Ok(ledger) = self.nmk_ledger_mut(index) else {
                    return;
                };
                ledger.land_queue.retain(|id| id != change_id);
                let Some(change) = ledger.changes.get_mut(change_id) else {
                    return;
                };
                change.landed_at = Some(now);
                change.tick_pending = tick_pending;
                // Consecutive failures count until the change is in the trunk.
                change.verify_failures.clear();
                let ks: Vec<String> = change
                    .reviews
                    .last()
                    .map(|review| review.results.keys().cloned().collect())
                    .unwrap_or_default();
                for k in ks {
                    if matches!(change.merges.get(&k), Some(MergeStatus::Integrated { .. })) {
                        change.merges.insert(
                            k,
                            MergeStatus::Landed {
                                files: files.clone(),
                            },
                        );
                    }
                }
                let m = change.m.clone();
                if let Some(commit) = &commit {
                    ledger.lane_mut(&key).head = commit.clone();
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
                    json!({"change": change_id, "outcome": "landed", "commit": commit,
                        "files": files.len(), "tick_pending": tick_pending}),
                );
                let text = format!(
                    "[已合入] {change_id} 已合入 {}（{} 个文件{}）。这个变更结束了。",
                    key.branch,
                    files.len(),
                    if ticked { "，step 已勾选" } else { "" }
                );
                let _ = ledger.append_mail(&m, Some(change_id), MailKind::Landed, &text, now);
                self.nmk_remove_worktree(index, change_id);
                if ticked {
                    // The step was checked off with the squash: the spec checkout follows.
                    (self.present)(Presentation::Refresh(path.clone()));
                }
            }
            Landed::NeedsCheck => {
                let Ok(ledger) = self.nmk_ledger(index) else {
                    return;
                };
                let Some(change) = ledger.changes.get(change_id) else {
                    return;
                };
                let plan = change.plan_round();
                // The run takes its heads and commands from the landing deliveries when it
                // starts; the first one names it.
                let Some((k, delivery)) = landing_deliveries(ledger, change_id).into_iter().next()
                else {
                    return;
                };
                let run = NmkVerifyRun {
                    purpose: Purpose::Land,
                    worker: k.clone(),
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
                self.nmk_verify_queue(index, change_id, run);
            }
            Landed::Blocked(checkout, paths) => {
                let reason = format!(
                    "uncommitted edits in {} (checked out on {}) touch {}. Commit or revert them, then `continue {change_id}`.",
                    checkout.display(),
                    key.branch,
                    nmk_branch::sample(&paths)
                );
                self.nmk_hold(index, change_id, BlockedAction::Land, &reason);
            }
            Landed::Moved => {}
            Landed::Conflict(detail) => {
                self.nmk_unhold(index, change_id, &BlockedAction::Land);
                let Ok(ledger) = self.nmk_ledger_mut(index) else {
                    return;
                };
                let Some(change) = ledger.changes.get_mut(change_id) else {
                    return;
                };
                let ks: Vec<String> = change
                    .reviews
                    .last()
                    .map(|review| review.results.keys().cloned().collect())
                    .unwrap_or_default();
                for k in &ks {
                    change.merges.insert(
                        k.clone(),
                        MergeStatus::Conflict {
                            detail: detail.clone(),
                        },
                    );
                }
                let feedback = format!(
                    "Accepted, but gsdv could not squash it into {}: it changed in the same place since the delivery.\n{detail}\nMerge {} into your branch, resolve the conflicts, commit, keep the change and deliver again.",
                    key.branch, key.branch
                );
                let Some(round) = ledger.fail_landing(change_id, &feedback) else {
                    return;
                };
                nmk_journal::record(
                    &path,
                    NmkEvent::Land,
                    json!({"change": change_id, "outcome": "conflict", "round": round}),
                );
                self.nmk_after_return(index, change_id, round, &feedback, "gsdv");
            }
        }
    }
}
