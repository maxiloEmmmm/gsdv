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
use crate::nmk_block::{BlockedAction, Blocks, PREREQ_PREFIX};
use crate::nmk_integration::{self, Entry, Synced};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{Delivery, Integrated, LaneKey, Ledger, MailKind, MergeStatus};
use crate::nmk_trunk::{Advanced, Squashed};
use crate::nmk_verify::{NmkVerifyRun, NmkVerifyState, Purpose, Ran};
use crate::{nmk_branch, nmk_git, nmk_spec, nmk_trunk, nmk_worktree};
use serde_json::json;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// Pause after a failed lane job before that lane's next try, e.g. git refused a write.
const RETRY_AFTER: Duration = Duration::from_secs(30);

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
    /// The branch got code nobody judged together with this change: its M says whether it lands.
    News(News),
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
    /// What the branch got since the tests of each delivery waiting for the trial worktree.
    news: Vec<(String, News)>,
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
    /// Change being landed, e.g. "c84".
    change: String,
    /// The accepted commit; None when the delivery changes nothing: only the check-off goes in.
    head: Option<String>,
    /// Squash commit subject, e.g. "c84 marjie: Batch download".
    message: String,
    /// The step tested and checked off; None when the loaded documents do not have it.
    spec: Option<StepSpec>,
    /// Repositories holding the change's spec snapshot refs, dropped once it landed.
    snapshots: Vec<PathBuf>,
    /// The lane's branch is the repository's spec branch: the check-off goes in with the
    /// squash; otherwise it follows on the spec branch's own lane.
    tick_here: bool,
    /// The code it may land as without a word of its M; None: it has no tests, nobody is asked.
    judged: Option<String>,
}

/// Deliveries a lane's trial worktree should hold, in its current order then newcomers by
/// change: those in play and changing something, of changes not yet accepted whose branch was
/// cut from this lane. Example: c4 integrated, c6 returned -> [c4].
fn integration_entries(ledger: &Ledger, key: &LaneKey) -> Vec<Entry> {
    let order: Vec<&str> = ledger
        .lane(key)
        .and_then(|lane| lane.trial.as_ref())
        .iter()
        .flat_map(|trial| trial.entries.iter())
        .map(|entry| entry.change_id.as_str())
        .collect();
    let mut entries: Vec<(usize, u64, Entry)> = ledger
        .changes
        .iter()
        .filter(|(_, change)| change.is_open() && !change.accepted())
        .filter(|(_, change)| change.base.as_ref() == Some(key))
        .filter_map(|(id, change)| {
            let delivery = change
                .current()
                .filter(|delivery| delivery.merge != MergeStatus::Empty)?;
            let position = order.iter().position(|c| c == id).unwrap_or(usize::MAX);
            let entry = Entry {
                change_id: id.clone(),
                plan: delivery.plan,
                head: delivery.head.clone(),
            };
            Some((position, crate::nmk_read::serial(id), entry))
        })
        .collect();
    entries.sort_by_key(|(position, serial, _)| (*position, *serial));
    entries.into_iter().map(|(_, _, entry)| entry).collect()
}

/// Whether a delivery of this lane still waits for the trial worktree to take it, also when the
/// worktree already holds that commit (delivered again with other proofs).
/// Example: c4 delivered again at the same 3f2a -> true, until the next rebuild lets it in.
fn trial_owed(ledger: &Ledger, key: &LaneKey) -> bool {
    ledger.changes.values().any(|change| {
        change.is_open()
            && change.base.as_ref() == Some(key)
            && change
                .current()
                .is_some_and(|delivery| delivery.merge == MergeStatus::Queued)
    })
}

/// The delivery a trial rebuild's result is about, when it still awaits its verdict: a change
/// delivered again, amended, cancelled or accepted meanwhile is none of the rebuild's business
/// any more. Example: (c4 at 3f2a) while c4 is delivered at 9c1d now -> None.
fn awaiting<'a>(ledger: &'a mut Ledger, entry: &Integrated) -> Option<&'a mut Delivery> {
    let change = ledger.changes.get_mut(&entry.change_id)?;
    let awaits = change.is_open()
        && !change.accepted()
        && change.current().is_some_and(|now| now.head == entry.head);
    change.delivery.as_mut().filter(|_| awaits)
}

/// Code a target branch got since a change was tested, or since its M last let it go on.
/// Example: {9c03…, [src/a.rs, src/b.rs], [c4 k2m9aa: 归档]}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    /// The change squashed onto the target as it is now: what would land.
    pub tree: String,
    /// What differs from the code known so far; never empty.
    files: Vec<String>,
    /// Subjects of the commits that brought it, newest first, at most [`COMMITS_TOLD`].
    commits: Vec<String>,
}

/// Commits named in what an M is told of its target branch.
const COMMITS_TOLD: usize = 5;

impl News {
    /// In words, e.g. "动了 src/a.rs 等 3 个文件（c4 k2m9aa: 归档；c7 …）".
    pub fn words(&self) -> String {
        let files = nmk_branch::sample(&self.files);
        match self.commits.as_slice() {
            [] => format!("动了 {files}"),
            commits => format!("动了 {files}（{}）", commits.join("；")),
        }
    }
}

/// What the target at `old` brought into `candidate` (the delivered `head` squashed onto it) that
/// the tree `judged` does not have; requirement documents are no code. None: nothing.
/// Example: c4 landed src/b.rs after c5's tests passed -> {[src/b.rs], [c4 …]}.
async fn news(
    repo: &Path,
    old: &str,
    head: &str,
    candidate: &str,
    judged: &str,
) -> anyhow::Result<Option<News>> {
    let tree = format!("{candidate}^{{tree}}");
    let tree = nmk_git::git(repo, &["rev-parse", &tree], &[]).await?;
    let mut files = nmk_trunk::changed_paths(repo, judged, &tree).await?;
    files.retain(|path| !path.starts_with("gsdv-spec/"));
    if files.is_empty() {
        return Ok(None);
    }
    let base = nmk_git::git(repo, &["merge-base", old, head], &[]).await?;
    let range = format!("{base}..{old}");
    let count = format!("-n{COMMITS_TOLD}");
    let mut args = vec!["log", "--format=%s", &count, &range, "--"];
    args.extend(files.iter().take(PATHS_ASKED).map(String::as_str));
    let commits = nmk_git::git(repo, &args, &[]).await?;
    Ok(Some(News {
        tree,
        files,
        commits: commits.lines().map(str::to_owned).collect(),
    }))
}

/// Paths `git log` is asked about at once, so that its command line stays short.
const PATHS_ASKED: usize = 200;

/// A delivery waiting for the trial worktree whose tests passed, e.g. c5 at 9f1e2a on 4be1….
struct Tested {
    /// The change.
    change: String,
    /// Its delivered head.
    head: String,
    /// The tree its tests passed on.
    tree: String,
}

/// The [`News`] of each of `tested` on the target at `old`; one that does not merge has none.
/// Example: c5 tested before c4 landed src/b.rs -> [(c5, src/b.rs)].
async fn all_news(
    repo: &Path,
    old: &str,
    tested: &[Tested],
) -> anyhow::Result<Vec<(String, News)>> {
    let mut all = Vec::new();
    for one in tested {
        let candidate = nmk_trunk::squash_commit(repo, old, &one.head, "NMK candidate").await?;
        let Squashed::Commit(candidate, _) = candidate else {
            continue;
        };
        if let Some(news) = news(repo, old, &one.head, &candidate, &one.tree).await? {
            all.push((one.change.clone(), news));
        }
    }
    Ok(all)
}

/// The step document of `base` with the step checked off, as a commit on `base`; None when
/// the step is checked already or not in the document. Example: (7c0d9e1, "gsdv-spec/t.md",
/// "marjie") -> Some(commit "spec(marjie): 验收通过").
async fn tick_commit(repo: &Path, base: &str, spec: &StepSpec) -> anyhow::Result<Option<String>> {
    let StepSpec { document, step } = spec;
    let raw = nmk_git::git_raw(repo, &["show", &format!("{base}:{document}")], &[]).await?;
    let Some(next) = nmk_spec::tick(&String::from_utf8(raw)?, step) else {
        return Ok(None);
    };
    let message = format!("spec({step}): 验收通过");
    let commit =
        nmk_trunk::commit_document(repo, base, Path::new(document), next.into_bytes(), &message)
            .await?;
    Ok(Some(commit))
}

/// Squash a change's accepted commit into one commit on the lane's branch, put the step's
/// check-off on top when the branch is the spec branch, and advance the branch in one step
/// (with every checkout of it). A change with tests whose candidate has other code than its M
/// knows of waits for the M. When only the step
/// document is in the way, the code lands alone and the check-off waits. A delivery that changed
/// nothing squashes nothing and only checks off. Example: c84 on main 1b42a4e -> commit
/// 7c0d9e1 + check-off; c4 with an empty delivery -> check-off only.
async fn land(repo: &Path, branch: &str, input: &LandInput) -> Result<Landed, anyhow::Error> {
    let Some(old) = nmk_trunk::branch_head(repo, branch).await? else {
        anyhow::bail!("target branch {branch} is gone");
    };
    let (squash, files) = match &input.head {
        None => (old.clone(), Vec::new()),
        Some(head) => match nmk_trunk::squash_commit(repo, &old, head, &input.message).await? {
            Squashed::Conflict(files) => {
                return Ok(Landed::Conflict(format!(
                    "conflicts in {}",
                    files.join(", ")
                )));
            }
            Squashed::Commit(commit, files) => (commit, files),
        },
    };
    // Nothing new for the branch (e.g. a repeat after a restart): only the check-off is left.
    let base = if files.is_empty() {
        old.clone()
    } else {
        squash
    };
    if let (false, Some(head), Some(judged)) = (files.is_empty(), &input.head, &input.judged)
        && let Some(news) = news(repo, &old, head, &base, judged).await?
    {
        return Ok(Landed::News(news));
    }
    let mut document = None;
    let mut tip = None;
    // Off the spec branch the check-off always follows on the spec branch's lane.
    // One the documents do not have now (another spec branch) stays owed until they do.
    let mut tick_pending = input.spec.is_none() || !input.tick_here;
    if let Some(spec) = input.spec.as_ref().filter(|_| input.tick_here) {
        document = Some(spec.document.clone());
        match tick_commit(repo, &base, spec).await {
            Ok(commit) => tip = commit,
            Err(error) => {
                log::warn!("NMK owes the check-off of {}: {error:#}", spec.step);
                tick_pending = true;
            }
        }
    }
    let target = tip.clone().unwrap_or_else(|| base.clone());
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
    let Some(new) = tick_commit(repo, &old, spec).await? else {
        return Ok(true);
    };
    Ok(nmk_trunk::advance(repo, spec_branch, &old, &new).await? == Advanced::Done)
}

impl WorkspaceRuntime {
    /// Queue an accepted change for its target branch; one with nothing to squash lands as its
    /// step's check-off. Example: c4 accepted -> queued, journal `land` {"outcome":"queued"}.
    pub(super) fn nmk_queue_land(&mut self, index: usize, change_id: &str) {
        let path = self.slots[index].data.path.clone();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        if !ledger.landing(change_id) {
            ledger.land_queue.push_back(change_id.to_owned());
        }
        nmk_journal::record(
            &path,
            NmkEvent::Land,
            json!({"change": change_id, "outcome": "queued", "queue": ledger.land_queue}),
        );
        self.nmk_run_merge(index);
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

    /// The step a change tests and checks off; None when it is not in the documents. Example: c84 -> ("gsdv-spec/…/t001.md", marjie).
    fn nmk_step_spec(&self, index: usize, change_id: &str) -> Option<StepSpec> {
        let change = self.nmk_ledger(index).ok()?.changes.get(change_id)?;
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

    /// Everything a landing needs from the ledger; None when its accepted round has no delivery
    /// to land. Example: c84 -> head, step, tested tree.
    fn nmk_land_input(&self, index: usize, change_id: &str, tick_here: bool) -> Option<LandInput> {
        let change = self.nmk_ledger(index).ok()?.changes.get(change_id)?;
        let delivery = change.landing().ok()?;
        Some(LandInput {
            change: change_id.to_owned(),
            head: (delivery.merge != MergeStatus::Empty).then(|| delivery.head.clone()),
            message: self.nmk_squash_message(index, change_id),
            spec: self.nmk_step_spec(index, change_id),
            snapshots: self.nmk_snapshot_repos(index, change_id),
            tick_here,
            judged: delivery.verified.tree.clone(),
        })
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
    /// node above it, or steps its joint acceptance waits for, that are not done; None when it may land.
    /// Example: c91 waits for shop-build#c77e01 -> "前置未完成：shop-build#…（… [1]）".
    pub(super) fn nmk_prereq_reason(&self, index: usize, change_id: &str) -> Option<String> {
        let change = self.nmk_ledger(index).ok()?.changes.get(change_id)?;
        let node = self.nmk_spec_node(index, &change.node)?;
        if node.kind != crate::data::WorkflowAgentTargetKind::Step {
            return None;
        }
        let facts = self.nmk_facts(index);
        let graph = &facts.graph;
        let at = graph.find(&node.spec_id)?;
        // A part taken up again after this change was delivered.
        let joint = self.nmk_joint_left(index, change_id).into_iter();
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
            .chain(joint.map(|step| format!("{step}（联合验收）")))
            .collect();
        (!pending.is_empty()).then(|| format!("{PREREQ_PREFIX}{}", pending.join("，")))
    }

    /// The documents were loaded again (a part may have been checked off): every landing held
    /// for prerequisites is tried once more. Example: shop-build#c77e01 checked -> c91 lands.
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
            || trial_owed(ledger, key)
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

    /// The next job of one lane: its first landing in acceptance order (held changes and
    /// those of an inactive document are skipped, a joint acceptance whose parts landed again since is
    /// sent back, a change whose tests run before landing is waited for, unless they wait for a machine; a
    /// change with prerequisites not done is held), else the check-offs it owes unless they
    /// failed a moment ago, else a rebuild when its trial worktree is stale.
    /// Example: [c4 held, c6 in its landing run, c9] -> None for landings.
    fn nmk_lane_job(&mut self, index: usize, key: &LaneKey) -> Option<LaneJob> {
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
        // Ms still to say whether a change of theirs lands as the target is now.
        let mut deciding = BTreeSet::new();
        for id in queue {
            let ledger = self.nmk_ledger(index).ok()?;
            let change = &ledger.changes[&id];
            let block = change.blocks.held(&BlockedAction::Land);
            if change.judged() && block.is_some_and(|block| block.waits_for.is_empty()) {
                deciding.insert(change.m.clone());
            }
            if block.is_some() || !ledger.active(&change.node) {
                continue;
            }
            // One question at a time: landing this one would make that M's answer stale, and the
            // M would be asked about this one as well. 25 accepted changes -> 24 questions.
            let asks = change
                .current()
                .is_some_and(|delivery| delivery.verified.tree.is_some());
            if asks && change.verify.is_none() && deciding.contains(&change.m) {
                continue;
            }
            if change.verify.is_some() {
                if self.nmk_verify_waits(index, &id) {
                    continue;
                }
                break;
            }
            // Never checked off as if it were in: its M has to see to it.
            if let Err(reason) = change.landing().map(drop) {
                self.nmk_land_held(index, &id, &reason);
                continue;
            }
            if let Some(reason) = self.nmk_prereq_reason(index, &id) {
                self.nmk_hold(index, &id, BlockedAction::Land, &reason);
                continue;
            }
            // It was tried with parts that are not the ones it would land next to.
            if self.nmk_return_joint(index, &id) {
                continue;
            }
            // What its M wants to pass first, now that it is next: on the target as it lands on.
            if self.nmk_run_asked(index, &id) {
                break;
            }
            return Some(LaneJob::Land(id));
        }
        let tick = self
            .nmk_line(index)
            .tick_retry_at
            .get(key)
            .is_none_or(|at| Instant::now() >= *at);
        if tick {
            let ledger = self.nmk_ledger(index).ok()?;
            let due: Vec<String> = ledger
                .changes
                .iter()
                .filter(|(_, change)| change.tick_pending)
                .map(|(id, _)| id.clone())
                .filter(|id| self.nmk_tick_lane(index, id).as_ref() == Some(key))
                // A step the documents lost for now stays owed.
                .filter(|id| self.nmk_step_spec(index, id).is_some())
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
        for key in self.nmk_lane_keys(index) {
            let line = self.nmk_line(index);
            let idle = !line.merging.contains_key(&key)
                && line
                    .lane_retry_at
                    .get(&key)
                    .is_none_or(|at| Instant::now() >= *at);
            if !idle {
                continue;
            }
            if let Some(job) = self.nmk_lane_job(index, &key) {
                self.nmk_spawn_lane(index, key, job);
            }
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
        // An owed delivery wants its outcome, also when nothing in the worktree changes.
        let current = ledger
            .lane(&key)
            .and_then(|lane| lane.trial.clone())
            .filter(|_| !trial_owed(ledger, &key));
        let last_head = ledger
            .lane(&key)
            .map(|lane| lane.head.clone())
            .unwrap_or_default();
        let input = match &job {
            LaneJob::Land(change) => match self.nmk_land_input(index, change, tick_here) {
                Some(input) => Some(input),
                None => return,
            },
            _ => None,
        };
        let specs: Vec<(String, StepSpec)> = match &job {
            LaneJob::Tick(changes) => changes
                .iter()
                .filter_map(|change| Some((change.clone(), self.nmk_step_spec(index, change)?)))
                .collect(),
            _ => Vec::new(),
        };
        self.nmk_line(index)
            .merging
            .insert(key.clone(), job.clone());
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let tested: Vec<Tested> = entries
            .iter()
            .filter_map(|entry| {
                let delivery = ledger.changes.get(&entry.change_id)?.current()?;
                let waits = matches!(
                    delivery.merge,
                    MergeStatus::Queued | MergeStatus::Waiting { .. }
                );
                Some(Tested {
                    change: entry.change_id.clone(),
                    head: entry.head.clone(),
                    tree: delivery.verified.tree.clone().filter(|_| waits)?,
                })
            })
            .collect();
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
                    let done = tick_later(&repo, &key.branch, spec).await;
                    let done = done.unwrap_or_else(|error| {
                        log::warn!("NMK owes the check-off of {change}: {error:#}");
                        false
                    });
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
                out.news = all_news(&repo, &head, &tested).await?;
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
                    let mut told = true;
                    if !done {
                        // Journaled once per wait, not every 30 s.
                        let retry = Instant::now() + RETRY_AFTER;
                        let waits = &mut self.nmk_line(index).tick_retry_at;
                        told = waits.insert(key.clone(), retry).is_none();
                        self.nmk_lanes_later(path);
                    }
                    if told {
                        let outcome = if done { "checked" } else { "check_waits" };
                        nmk_journal::record(
                            path,
                            NmkEvent::Land,
                            json!({"change": change, "outcome": outcome, "lane": key.to_string()}),
                        );
                    }
                    if done
                        && let Ok(ledger) = self.nmk_ledger_mut(index)
                        && let Some(change) = ledger.changes.get_mut(&change)
                    {
                        change.tick_pending = false;
                        self.nmk_line(index).tick_retry_at.remove(&key);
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
                    self.nmk_apply_synced(index, &key, synced, out.news);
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
        self.nmk_lanes_later(&path);
        if error.starts_with("NMK checkout rollback failed")
            && let Ok(ledger) = self.nmk_ledger_mut(index)
        {
            ledger
                .environment_pause
                .get_or_insert(crate::nmk_ledger::EnvironmentPause {
                    reported_by: "gsdv".into(),
                    reason: error.to_owned(),
                    at: crate::file_sink::now_ms(),
                });
        }
        // A retry that fails the same way every 30 s is not news; a new error is.
        let line = self.nmk_line(index);
        if line.lane_error.as_deref() != Some(error) {
            line.lane_error = Some(error.to_owned());
            self.push_toast(format!("NMK lane {key}: {error}"), ToastLevel::Error);
        }
    }

    /// Run the workspace's lanes again after [`RETRY_AFTER`], e.g. for a check-off that did not
    /// go in while the user edits the document.
    fn nmk_lanes_later(&self, path: &Path) {
        let sink = self.nmk_line_sink();
        let path = path.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            tokio::time::sleep(RETRY_AFTER).await;
            sink(line::LineDone::Retry(path));
        });
    }

    /// Install a lane's rebuilt trial worktree (or its removal). It says nothing of a change
    /// that moved on meanwhile (delivered again, amended, cancelled). Deliveries that got in route
    /// now; deliveries left out only because other pending ones overlap them wait; the rest no
    /// longer merge into the branch and go back to their K.
    /// Example: the user committed on main where c4 also writes -> c4 bounced.
    fn nmk_apply_synced(
        &mut self,
        index: usize,
        key: &LaneKey,
        synced: Synced,
        mut news: Vec<(String, News)>,
    ) {
        let path = self.slots[index].data.path.clone();
        self.nmk_line(index).trials_checked.insert(key.clone());
        nmk_journal::record(
            &path,
            NmkEvent::Integration,
            json!({"lane": key.to_string(),
                "base": synced.integration.as_ref().map(|trial| &trial.base),
                "head": synced.integration.as_ref().map(|trial| &trial.head),
                "entries": synced.integration.iter().flat_map(|trial| trial.entries.iter())
                    .map(|e| &e.change_id).collect::<Vec<_>>(),
                "conflicts": synced.conflicts.iter()
                    .map(|c| &c.entry.change_id).collect::<Vec<_>>(),
                "waiting": synced.conflicts.iter().filter(|c| c.alone)
                    .map(|c| &c.entry.change_id).collect::<Vec<_>>(),
                "spec_taken": synced.spec_taken}),
        );
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        ledger.lane_mut(key).trial = synced.integration;
        // Deliveries the rebuild let in for the first time: merged now, routed below.
        let mut admitted = Vec::new();
        for (entry, files) in synced.applied {
            let Some(delivery) = awaiting(ledger, &entry) else {
                continue;
            };
            if matches!(
                delivery.merge,
                MergeStatus::Queued | MergeStatus::Waiting { .. }
            ) {
                admitted.push(entry.change_id);
            }
            delivery.merge = MergeStatus::Integrated { files };
        }
        for conflict in synced.conflicts {
            let Ok(ledger) = self.nmk_ledger_mut(index) else {
                return;
            };
            let Some(delivery) = awaiting(ledger, &conflict.entry) else {
                continue;
            };
            if conflict.alone && !matches!(delivery.merge, MergeStatus::Integrated { .. }) {
                // Only other pending deliveries are in the way: wait for their verdict.
                delivery.merge = MergeStatus::Waiting {
                    behind: conflict.behind,
                };
                continue;
            }
            self.nmk_bounce(index, &conflict.entry.change_id, key, &conflict.detail);
        }
        for change_id in admitted {
            nmk_journal::record(
                &path,
                NmkEvent::Merge,
                json!({"change": change_id, "outcome": "integrated"}),
            );
            let at = news.iter().position(|(change, _)| *change == change_id);
            let news = at.map(|at| news.swap_remove(at).1);
            self.nmk_route_result(index, &change_id, news);
        }
    }

    /// Take a delivery awaiting its verdict back to its K: it no longer merges into the branch
    /// of `key`. A pending round becomes a return, otherwise the K reads Conflict mail on the
    /// change. Example: c4 after the user committed over src/a.rs.
    fn nmk_bounce(&mut self, index: usize, change_id: &str, key: &LaneKey, detail: &str) {
        let path = self.slots[index].data.path.clone();
        let now = crate::file_sink::now_ms();
        let text = format!(
            "{change_id} no longer merges into its target branch {} plus the other deliveries awaiting a verdict, so gsdv took it out of the trial worktree: {detail}",
            key.branch
        );
        let feedback = format!(
            "{text}\nMerge the target branch into your branch, resolve any conflicts, commit, keep the change and deliver again."
        );
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let merge = MergeStatus::Conflict {
            detail: detail.to_owned(),
        };
        let returned = ledger.return_round(change_id, &feedback, merge);
        nmk_journal::record(
            &path,
            NmkEvent::Merge,
            json!({"change": change_id, "outcome": "bounced", "round": returned}),
        );
        if let Some(round) = returned {
            self.nmk_after_return(index, change_id, round, &feedback, "gsdv");
        } else if let Some(m) = ledger.changes.get(change_id).map(|change| change.m.clone()) {
            let mail = format!(
                "[冲突] {text}\n在 {change_id} 的 worktree 里合入目标分支、解决冲突、提交，再 result。"
            );
            let _ = ledger.append_mail(&m, Some(change_id), MailKind::Conflict, &mail, now);
        }
    }

    /// Hold a landing that cannot go on until the change's M continues it, and mail the M: told
    /// once per try, not on a refreshed reason. Example: uncommitted edits touch src/a.rs ->
    /// c84 held, m1 reads [合入受阻].
    fn nmk_land_held(&mut self, index: usize, change_id: &str, reason: &str) {
        if self.nmk_hold(index, change_id, BlockedAction::Land, reason)
            && let Ok(ledger) = self.nmk_ledger_mut(index)
            && let Some(m) = ledger.changes.get(change_id).map(|change| change.m.clone())
        {
            let text = format!(
                "{change_id} 已验收，但合不进去：{reason}\n只有用户能处理的就 `ask` 用户。"
            );
            let now = crate::file_sink::now_ms();
            let _ = ledger.append_mail(&m, None, MailKind::LandHeld, &text, now);
        }
    }

    /// Hold the landing of an accepted change for its M's word on `tree`, the candidate as it is
    /// now; `why` opens the mail. Its `continue` lands it, or runs tests first.
    /// Example: main got src/b.rs -> c5 held, m1 reads [合入受阻].
    pub(super) fn nmk_ask_m(&mut self, index: usize, change_id: &str, tree: &str, why: &str) {
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        ledger.show_candidate(change_id, tree);
        let Some(change) = ledger.changes.get(change_id) else {
            return;
        };
        let m = change.m.clone();
        let text = format!(
            "{why}\n要不要再跑测试由你定：不用就 `gsdv nmk continue {change_id}`，直接合入；要就 `gsdv nmk continue {change_id} --run 测试 [--machine any]`，可以几个，别的变更的测试也行，过了自动合入，没过退回给 K。"
        );
        let now = crate::file_sink::now_ms();
        let _ = ledger.append_mail(&m, None, MailKind::LandHeld, &text, now);
        let reason = why.lines().next().unwrap_or_default();
        self.nmk_hold(index, change_id, BlockedAction::Land, reason);
    }

    /// An accepted change goes on to land: as what its M was told of, or once the `tests` it named
    /// passed, which run when its turn comes. The caller runs the lanes.
    /// Example: (c5, [tasks on lab1]) -> c5 lands after them.
    pub(super) fn nmk_go_on(&mut self, index: usize, change_id: &str, tests: Vec<Ran>) {
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let Some(delivery) = ledger
            .changes
            .get_mut(change_id)
            .and_then(|change| change.delivery.as_mut())
        else {
            return;
        };
        if tests.is_empty() {
            delivery.verified.go_on();
        } else {
            delivery.verified.ask(tests);
        }
    }

    /// Start the run of the tests an accepted change has to pass before it lands; false when none
    /// is left. Example: c5 with tasks on lab1 asked and c4 just landed -> tasks run on main with c4.
    fn nmk_run_asked(&mut self, index: usize, change_id: &str) -> bool {
        let delivery = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.changes.get(change_id))
            .and_then(|change| change.landing().ok())
            .filter(|delivery| !delivery.verified.runs().is_empty());
        let Some(delivery) = delivery else {
            return false;
        };
        let run = NmkVerifyRun {
            purpose: Purpose::Land,
            plan: delivery.plan,
            head: delivery.head.clone(),
            text: delivery.text.clone(),
            empty: delivery.merge == MergeStatus::Empty,
            verified: delivery.verified.clone(),
            state: NmkVerifyState::Queued,
            attempt: 0,
            errors: 0,
        };
        self.nmk_verify_queue(index, change_id, run);
        true
    }

    /// Finish a landing: the change is in its target branch (Landed mail on it), its M is asked
    /// about what the branch got meanwhile, it is held until its M (mailed) continues it, or it no longer merges and
    /// its accepted round turns into a return. A change cancelled while it was squashed (its step
    /// was deleted) landed all the same once it is in; otherwise nothing is left to do for it.
    /// Example: c4 landed -> its landing hold is gone.
    pub(super) fn nmk_landed(&mut self, index: usize, change_id: &str, landed: Landed) {
        let path = self.slots[index].data.path.clone();
        let now = crate::file_sink::now_ms();
        let key = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.changes.get(change_id))
            .and_then(|change| change.base.clone())
            .unwrap_or_default();
        let open = self
            .nmk_ledger(index)
            .is_ok_and(|ledger| ledger.changes.get(change_id).is_some_and(|c| c.is_open()));
        if !open && !matches!(landed, Landed::Done { .. }) {
            return;
        }
        match landed {
            Landed::Done {
                old,
                commit,
                files,
                tick_pending,
                ticked,
            } => {
                self.nmk_unhold(index, change_id, &BlockedAction::Land);
                // A landing is one of the moments an owed check-off is tried again.
                self.nmk_line(index).tick_retry_at.clear();
                let Ok(ledger) = self.nmk_ledger_mut(index) else {
                    return;
                };
                ledger.land_queue.retain(|id| id != change_id);
                let Some(change) = ledger.changes.get_mut(change_id) else {
                    return;
                };
                let cancelled = change.cancelled.take().is_some();
                change.landed_at = Some(now);
                change.tick_pending = tick_pending;
                // Consecutive failures count until the change is in the trunk.
                change.verify_failures.clear();
                change.blocks.clear();
                if let Some(delivery) = &mut change.delivery {
                    delivery.merge = MergeStatus::Landed {
                        files: files.clone(),
                    };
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
                    "[已合入] {change_id} 已合入 {}（{} 个文件{}）{}。这个变更结束了。",
                    key.branch,
                    files.len(),
                    if ticked { "，step 已勾选" } else { "" },
                    if cancelled {
                        "：取消时它正在合入，改动已经在目标分支上"
                    } else {
                        ""
                    }
                );
                let _ = ledger.append_mail(&m, Some(change_id), MailKind::Landed, &text, now);
                if ticked {
                    // The step was checked off with the squash: the spec checkout follows.
                    (self.present)(Presentation::Refresh(path.clone()));
                }
            }
            Landed::News(news) => {
                let why = format!(
                    "{change_id} 已验收，还没合入：{} 又进了别的代码，{}。",
                    key.branch,
                    news.words()
                );
                self.nmk_ask_m(index, change_id, &news.tree, &why);
            }
            Landed::Blocked(checkout, paths) => {
                // What the user has to do comes first: the overview shows as much as fits.
                let reason = format!(
                    "提交或还原 {}（{} 里没提交的改动挡住合入 {}），然后 `continue {change_id}`",
                    nmk_branch::sample(&paths),
                    checkout.display(),
                    key.branch,
                );
                self.nmk_land_held(index, change_id, &reason);
            }
            Landed::Moved => {}
            Landed::Conflict(detail) => {
                self.nmk_unhold(index, change_id, &BlockedAction::Land);
                let Ok(ledger) = self.nmk_ledger_mut(index) else {
                    return;
                };
                let feedback = format!(
                    "Accepted, but gsdv could not squash it into {}: it changed in the same place since the delivery.\n{detail}\nMerge {} into your branch, resolve the conflicts, commit, keep the change and deliver again.",
                    key.branch, key.branch
                );
                let merge = MergeStatus::Conflict { detail };
                let Some(round) = ledger.return_round(change_id, &feedback, merge) else {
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
