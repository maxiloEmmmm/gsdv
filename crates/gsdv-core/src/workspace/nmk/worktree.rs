//! The worktree of each change: `<nmk dir>/worktrees/<change>` on branch `nmk/<ns>/<change>`
//! in the change's repository, built by gsdv (copy-on-write seeded) and returned or rebuilt
//! idempotently whenever an M declares the change or a K asks for it. Each request makes
//! exactly one attempt per change (journal `worktree_prepare`); a failed attempt holds the
//! change once with the reason and is never retried by gsdv itself.
//!
//! Git runs on the background runtime; the drain only records outcomes and answers.
use super::cmd::Later;
use super::*;
use crate::nmk_block::BlockedAction;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{LaneKey, Worktree};
use crate::nmk_worktree::{canonical, git};
use crate::{nmk_branch, nmk_trunk};
use serde_json::json;

/// One change's tree to return or build, gathered in the drain.
#[derive(Debug, Clone)]
pub struct TreeJob {
    /// The change, e.g. "c34".
    change: String,
    /// Its repository relative to the workspace ("" for the workspace's own), e.g. "svc/a".
    repo_rel: PathBuf,
    /// The same repository, absolute, e.g. /w/svc/a.
    repo: PathBuf,
    /// The workspace's NMK dir, e.g. ~/.gsdv/nmk/3f2a….
    dir: PathBuf,
    /// The lane its branch is cut from, e.g. (svc/a, main).
    lane: LaneKey,
    /// The change's branch, e.g. "nmk/main/c34".
    branch: String,
    /// The change never had a tree: a branch of that name is left from earlier work (another
    /// ledger) and is archived first.
    fresh: bool,
}

/// A tree that is there now, e.g. c34's, created just now and seeded.
#[derive(Debug)]
pub struct Built {
    /// The tree as the ledger keeps it.
    tree: Worktree,
    /// It was created (or re-created) by this attempt, not found in place.
    rebuilt: bool,
    /// What a new tree got from the shared checkout; None for a tree found in place.
    seed: Option<crate::nmk_seed::Seeded>,
    /// The work of a folder left from another repository was kept as wip in that repository.
    moved_foreign: Option<PathBuf>,
}

/// How the command that asked wants its answer.
#[derive(Debug, Clone)]
pub(super) enum TreeAsk {
    /// M's `declare kNN C…`: every change's tree, the declaration stands whatever happens.
    Declare(String),
    /// K's `worktree C`: the one tree.
    Worktree,
}

/// The outcome of one command's attempts, for the drain.
pub struct TreeDone {
    /// Workspace of the changes.
    pub(super) path: PathBuf,
    /// The reply of the command that asked.
    later: Later,
    /// How it is answered.
    ask: TreeAsk,
    /// One outcome per change, in the order asked.
    outcomes: Vec<(TreeJob, Result<Built, String>)>,
    /// Changes refused before any attempt (no lane yet), with the reason.
    refused: Vec<(String, String)>,
}

/// The repository whose worktree `tree` is, when it is not `repo`'s; None when it is.
/// Example: (/w/api, worktrees/c6 made from /w/web) -> Some(/w/web); from /w/api -> None.
async fn foreign_repo(repo: &Path, tree: &Path) -> anyhow::Result<Option<PathBuf>> {
    let common = |dir: PathBuf| async move {
        let out = git(
            &dir,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            &[],
        )
        .await?;
        anyhow::Ok(canonical(Path::new(&out)).await)
    };
    let (ours, theirs) = (
        common(repo.to_owned()).await?,
        common(tree.to_owned()).await?,
    );
    if ours == theirs {
        return Ok(None);
    }
    // A repository's common dir is its `.git`; the repository is the folder holding it.
    Ok(Some(
        theirs.parent().map_or(theirs.clone(), Path::to_path_buf),
    ))
}

/// Return or build the tree of one change, under the tree lock; refused while the repository
/// has no git identity. A folder already holding the
/// change's tree on its branch is returned as it is; one of this repository on another branch
/// keeps its work as wip and switches; a linked worktree of another repository keeps its work
/// as wip in that repository and is rebuilt here; an empty folder is rebuilt; anything else
/// (a file, a folder of other files, another repository's own checkout) is refused, never
/// deleted. A new tree is cut from the lane's head (the branch is made when missing) and
/// seeded copy-on-write. Example: c34's folder deleted by hand -> rebuilt from nmk/main/c34.
async fn ensure(job: &TreeJob) -> Result<Built, String> {
    // Work whose commits would fail does not begin.
    if let Some(problem) = crate::nmk_identity::problem(&job.repo).await {
        return Err(problem);
    }
    let fail = |error: anyhow::Error| format!("{error:#}");
    let _ops = nmk_branch::lock_trees().await;
    let path = Worktree::path_for(&job.dir, &job.change);
    let shown = path.display().to_string();
    // A stale registration of a deleted folder holds the branch and blocks `worktree add`.
    let _ = git(&job.repo, &["worktree", "prune"], &[]).await;
    let mut moved_foreign = None;
    match tokio::fs::symlink_metadata(&path).await {
        Ok(meta) if !meta.is_dir() => {
            return Err(format!(
                "{shown} exists and is not a folder; move it away, then ask again"
            ));
        }
        Ok(_) if path.join(".git").exists() => {
            match foreign_repo(&job.repo, &path).await.map_err(fail)? {
                Some(other) if path.join(".git").is_file() => {
                    // A linked worktree of another repository: its work stays as wip on its
                    // branch there, and the folder is rebuilt for this change.
                    nmk_branch::wip(&path).await.map_err(|error| {
                        format!("{shown} holds a worktree of {} whose work could not be kept as wip: {error:#}", other.display())
                    })?;
                    git(&other, &["worktree", "remove", "--force", &shown], &[])
                        .await
                        .map_err(fail)?;
                    let _ = tokio::fs::remove_dir_all(&path).await;
                    let _ = git(&other, &["worktree", "prune"], &[]).await;
                    moved_foreign = Some(other);
                }
                Some(other) => {
                    return Err(format!(
                        "{shown} holds the repository {} itself; move it away, then ask again",
                        other.display()
                    ));
                }
                None => {
                    let top = git(&path, &["rev-parse", "--show-toplevel"], &[])
                        .await
                        .map_err(fail)?;
                    if canonical(Path::new(&top)).await != canonical(&path).await {
                        return Err(format!(
                            "{shown} is inside {top}, not a worktree of its own; move it away, then ask again"
                        ));
                    }
                    let current = nmk_trunk::current_branch(&path).await.map_err(fail)?;
                    if current.as_deref() != Some(job.branch.as_str()) {
                        // Whatever it held stays on its own branch.
                        nmk_branch::wip(&path).await.map_err(fail)?;
                        let exists = nmk_trunk::branch_head(&job.repo, &job.branch)
                            .await
                            .map_err(fail)?
                            .is_some();
                        let args: Vec<&str> = if exists {
                            vec!["switch", "-q", &job.branch]
                        } else {
                            vec!["switch", "-q", "-c", &job.branch, &job.lane.branch]
                        };
                        git(&path, &args, &[]).await.map_err(fail)?;
                    }
                    return Ok(Built {
                        tree: tree_of(job, path),
                        rebuilt: false,
                        seed: None,
                        moved_foreign: None,
                    });
                }
            }
        }
        Ok(_) => {
            let empty = std::fs::read_dir(&path)
                .map(|mut entries| entries.next().is_none())
                .unwrap_or(false);
            if !empty {
                return Err(format!(
                    "{shown} holds files that are not a worktree of {}; move them away, then ask again",
                    job.repo.display()
                ));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{shown}: {error}")),
    }
    crate::nmk_target::ensure_local(&job.repo, &job.lane.branch)
        .await
        .map_err(|error| format!("{}: {error}", job.lane))?;
    let mut exists = nmk_trunk::branch_head(&job.repo, &job.branch)
        .await
        .map_err(fail)?
        .is_some();
    if exists && job.fresh {
        // Left from earlier work under the same name: kept as an archive tag, not reused.
        nmk_branch::archive(&job.repo, &job.branch, &job.change)
            .await
            .map_err(fail)?;
        exists = false;
    }
    if exists {
        let ours = canonical(&path).await;
        for holder in nmk_trunk::holders(&job.repo, &job.branch)
            .await
            .map_err(fail)?
        {
            if canonical(&holder).await != ours {
                return Err(format!(
                    "{} is checked out in {}; switch that checkout away from it, then ask again",
                    job.branch,
                    holder.display()
                ));
            }
        }
    }
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let args: Vec<&str> = if exists {
        vec!["worktree", "add", "-q", &shown, &job.branch]
    } else {
        vec![
            "worktree",
            "add",
            "-q",
            "-b",
            &job.branch,
            &shown,
            &job.lane.branch,
        ]
    };
    git(&job.repo, &args, &[]).await.map_err(fail)?;
    // A new tree gets the shared checkout's build state before the K builds in it.
    let seed = crate::nmk_seed::seed(&job.repo, &path).await;
    let mut tree = tree_of(job, path);
    tree.seeded = true;
    Ok(Built {
        tree,
        rebuilt: true,
        seed: Some(seed),
        moved_foreign,
    })
}

/// The ledger record of a change's tree at `path`, e.g. c34 -> {repo: "", path, cwd: path}.
fn tree_of(job: &TreeJob, path: PathBuf) -> Worktree {
    Worktree {
        repo: job.repo_rel.clone(),
        cwd: path.clone(),
        path,
        seeded: false,
    }
}

impl WorkspaceRuntime {
    /// One attempt per change at returning or building its tree, in the background; the
    /// command's reply waits for all of them. Example: m1 `declare k13 c34 c40` -> two
    /// attempts, then "c34 → <path>; c40 → <path>".
    pub(super) fn nmk_ensure_worktrees(
        &mut self,
        index: usize,
        changes: Vec<String>,
        later: Later,
        ask: TreeAsk,
    ) {
        let path = self.slots[index].data.path.clone();
        let by = later.by();
        let Some(dir) = crate::nmk_worktree::workspace_dir(&path) else {
            let out = super::cmd::refuse("the NMK store directory is unavailable");
            self.nmk_finish(later, Err(out));
            return;
        };
        let mut jobs = Vec::new();
        let mut refused = Vec::new();
        for change in changes {
            nmk_journal::record(
                &path,
                NmkEvent::WorktreePrepare,
                json!({"change": change, "by": by}),
            );
            match self.nmk_tree_job(index, &change, &dir) {
                Ok(job) => jobs.push(job),
                Err(reason) => refused.push((change, reason)),
            }
        }
        let sink = self.nmk_line_sink();
        crate::task::spawn_on(&self.background_runtime, async move {
            let mut outcomes = Vec::new();
            for job in jobs {
                let outcome = ensure(&job).await;
                outcomes.push((job, outcome));
            }
            sink(line::LineDone::Worktree(Box::new(TreeDone {
                path,
                later,
                ask,
                outcomes,
                refused,
            })));
        });
    }

    /// What one change's attempt needs: its repository and lane (the one its branch was cut
    /// from, else its node's target), its branch. Err when the workflow does not name them yet.
    /// Example: c34 on a step of the workspace repository, target main -> job on (., main).
    fn nmk_tree_job(&self, index: usize, change_id: &str, dir: &Path) -> Result<TreeJob, String> {
        let ledger = self.nmk_ledger(index)?;
        let change = ledger
            .changes
            .get(change_id)
            .ok_or_else(|| format!("no change {change_id}"))?;
        if !self.nmk_line_ready(index) {
            return Err(
                "gsdv has not loaded the workspace's documents yet; ask again in a moment".into(),
            );
        }
        let lane = match &change.base {
            Some(base) => base.clone(),
            None => {
                let node = self.nmk_spec_node(index, &change.node).ok_or_else(|| {
                    format!(
                        "{} of {change_id} is not in the loaded documents",
                        change.node
                    )
                })?;
                self.nmk_node_lane(index, node)?
            }
        };
        Ok(TreeJob {
            change: change_id.to_owned(),
            repo: self.nmk_repo_path(index, &lane.repo),
            repo_rel: lane.repo.clone(),
            dir: dir.to_owned(),
            branch: change.branch.clone(),
            fresh: change.base.is_none() && !ledger.worktrees.contains_key(change_id),
            lane,
        })
    }

    /// Record the attempts of one command and answer it: a tree that is there goes into the
    /// ledger (its lane becomes the change's) and lifts a worktree hold; a failure holds the
    /// change once with the reason. Example: c34 rebuilt -> "c34 的 worktree：<path>（重建）".
    pub(super) fn nmk_worktree_done(&mut self, done: TreeDone) {
        let TreeDone {
            path,
            later,
            ask,
            outcomes,
            refused,
        } = done;
        let Some(index) = self.slot_index_by_path(&path) else {
            self.nmk_finish(later, Err(super::cmd::refuse("workspace closed")));
            return;
        };
        let mut lines = Vec::new();
        let mut rows = Vec::new();
        let mut failed = Vec::new();
        for (change, reason) in refused {
            lines.push(format!("{change}：没有 worktree：{reason}"));
            rows.push(json!({"change": change, "error": reason}));
            failed.push(reason);
        }
        for (job, outcome) in outcomes {
            match outcome {
                Ok(built) => {
                    nmk_journal::record(
                        &path,
                        NmkEvent::WorktreeReady,
                        json!({"change": job.change, "path": built.tree.path,
                            "rebuilt": built.rebuilt, "seed": built.seed,
                            "foreign_kept_in": built.moved_foreign}),
                    );
                    let shown = built.tree.cwd.display().to_string();
                    let how = match (&built.moved_foreign, built.rebuilt) {
                        (Some(other), _) => format!(
                            "（原目录是 {} 的 worktree，那边的改动已作为 wip 提交在它自己的分支上；已为 {} 重建）",
                            other.display(),
                            job.change
                        ),
                        (None, true) => "（新建）".to_owned(),
                        (None, false) => String::new(),
                    };
                    lines.push(format!("{}：{shown}{how}，分支 {}", job.change, job.branch));
                    rows.push(json!({"change": job.change, "path": shown,
                        "branch": job.branch, "rebuilt": built.rebuilt}));
                    self.nmk_tree_installed(index, &job, built.tree);
                }
                Err(error) => {
                    nmk_journal::record(
                        &path,
                        NmkEvent::WorktreeFailed,
                        json!({"change": job.change, "error": error}),
                    );
                    self.nmk_tree_failed(index, &job.change, &error);
                    lines.push(format!("{}：worktree 失败：{error}", job.change));
                    rows.push(json!({"change": job.change, "error": error}));
                    failed.push(error);
                }
            }
        }
        let handled = match ask {
            TreeAsk::Declare(k) => {
                let head = format!("{k} 声明了：");
                Ok(super::cmd::Out {
                    text: format!("{head}\n{}", lines.join("\n")),
                    json: json!({"k": k, "worktrees": rows}),
                })
            }
            TreeAsk::Worktree => match failed.first() {
                Some(_) => Err(super::cmd::refuse(format!(
                    "{}\ngsdv tried once and holds the change with this reason; fix it, then run `worktree` again",
                    lines.join("\n")
                ))),
                None => Ok(super::cmd::Out {
                    text: format!(
                        "{}\n在这个目录里工作、提交；每条 gsdv 命令也在这里跑。",
                        lines.join("\n")
                    ),
                    json: rows.into_iter().next().unwrap_or_default(),
                }),
            },
        };
        self.nmk_finish(later, handled);
    }

    /// A change's tree is there: record it, fix the change's lane, lift a worktree hold.
    /// Example: c34 at <dir>/worktrees/c34 on (., main) -> ledger.worktrees[c34].
    fn nmk_tree_installed(&mut self, index: usize, job: &TreeJob, tree: Worktree) {
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        if let Some(change) = ledger.changes.get_mut(&job.change) {
            change.base.get_or_insert_with(|| job.lane.clone());
        }
        ledger.worktrees.insert(job.change.clone(), tree);
        self.nmk_unhold(index, &job.change, &BlockedAction::Worktree);
    }

    /// Hold a change whose tree failed, once (a repeat refreshes the reason); one that closed
    /// meanwhile needs none. Example: c34 -> Worktree "worktree: git worktree add …".
    fn nmk_tree_failed(&mut self, index: usize, change: &str, error: &str) {
        let open = self
            .nmk_ledger(index)
            .is_ok_and(|ledger| ledger.changes.get(change).is_some_and(|c| c.is_open()));
        if open {
            let reason = format!("worktree: {error}");
            self.nmk_hold(index, change, BlockedAction::Worktree, &reason);
        }
    }

    /// Remove the tree of every closed change, however it closed (landed, `cancel`, `spec drop`,
    /// its step deleted by a direct commit, also before a restart); after every event, once the
    /// documents are loaded. Example: c34 landed and c40 cancelled -> both trees go; nothing
    /// closed -> nothing written.
    pub(super) fn nmk_drop_closed_trees(&mut self, index: usize) {
        if !self.nmk_line_ready(index) {
            return;
        }
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let closed: Vec<String> = ledger
            .worktrees
            .keys()
            .filter(|id| ledger.changes.get(*id).is_none_or(|c| !c.is_open()))
            .cloned()
            .collect();
        for change in closed {
            self.nmk_remove_worktree(index, &change);
        }
    }

    /// Remove a closed change's tree in the background; its unfinished work is committed as
    /// wip on its branch first. Only then a landed change's branch is archived, so the archive
    /// tag holds that work too; when the work could not be committed, tree and branch stay.
    /// Example: c34 landed -> worktrees/c34 gone, tag nmk/archive/c34, branch gone.
    fn nmk_remove_worktree(&mut self, index: usize, change: &str) {
        let path = self.slots[index].data.path.clone();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let landed = ledger
            .changes
            .get(change)
            .filter(|record| record.landed_at.is_some())
            .map(|record| record.branch.clone());
        let Some(tree) = ledger.worktrees.remove(change) else {
            return;
        };
        let repo = self.nmk_repo_path(index, &tree.repo);
        let Some(dir) = crate::nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let change = change.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            if let Err(error) = crate::nmk_worktree::remove(&repo, &dir, &change).await {
                nmk_journal::record(
                    &path,
                    NmkEvent::WorktreeFailed,
                    json!({"change": change, "error": format!("{error:#}"), "kept": true}),
                );
                return;
            }
            let Some(branch) = landed else {
                return;
            };
            if let Err(error) = nmk_branch::archive(&repo, &branch, &change).await {
                log::warn!("NMK could not archive {branch}: {error:#}");
            }
            let now = crate::file_sink::now_ms() / 1000;
            if let Ok(removed) = nmk_branch::prune_archives(&repo, now).await
                && !removed.is_empty()
            {
                log::info!("NMK removed archive tags older than 7 days: {removed:?}");
            }
        });
    }
}
