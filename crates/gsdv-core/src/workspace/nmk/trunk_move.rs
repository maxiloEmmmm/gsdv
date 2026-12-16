//! The user moved a target branch NMK writes to (O-64 / O-66, G12=b: pull and push are the
//! user's). A spec load notices it, one judgment for both: the head it saw before is no longer
//! on the branch (rewritten, e.g. `git pull --rebase` gave N's spec commits new IDs), and / or
//! the branch has new content outside `gsdv-spec/` (a pull brought a teammate's commits).
//! gsdv does not undo or chase it; it records the fact and tells who it concerns:
//! - rewritten: each K still developing on that lane merges the branch into its own before
//!   delivering (its plan snapshot stays readable through the keep-alive refs); a K whose
//!   delivery is in only gets a quiet note that nothing is needed (O-69: merges take the
//!   trunk's documents when old copies of them conflict);
//! - new content under a trial worktree built on the old head: the N of each delivery waiting
//!   for a verdict there, and the lane's trial is rebuilt on the new head (one rebuild check,
//!   the lane job's own; a delivery that no longer merges goes back to its K as before).
//!
//! The spec checkout already follows the new head (the load synced it), and the lane's remote
//! is fetched again so a pull clears the 「落后」 hint.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::LaneKey;
use crate::nmk_runs::Purpose;
use crate::workflow_load::SpecMove;
use serde_json::json;

impl WorkspaceRuntime {
    /// Apply the branch moves one load found. No polling: this runs once per installed load.
    /// Example: orbit-api main rewritten while k2 develops c39 -> `trunk_rewritten {…,
    /// "told": ["k2"]}` and k2 reads 「[目标分支被改写] …」; the user pulled a teammate's commit
    /// while c37 waits for a verdict -> `trunk_moved {…, "told": ["n-…-ed94ad"]}`, the trial is
    /// rebuilt and that N reads 「[目标分支已变化] …需要重新试用」.
    pub fn nmk_spec_moved(&mut self, path: &Path, moves: &[SpecMove]) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        for moved in moves {
            let lane = LaneKey::new(moved.repo.clone(), moved.branch.clone());
            if moved.rewritten {
                self.nmk_tell_rewritten(index, path, &lane, moved);
            }
            if moved.code {
                self.nmk_tell_retry(index, path, &lane, moved);
            }
            // The local branch moved: the 「落后」 hint may be stale (a pull cleared it).
            self.nmk_fetch_lane(index, &lane);
        }
    }

    /// The rewritten half (O-66 / O-69): journal and tell each K on the lane. One still
    /// developing merges the branch before `result`; one whose delivery is in (its gate, the
    /// verdict, or the landing) needs to do nothing and gets a note that does not wake it: gsdv
    /// takes the trunk's documents when old copies of them conflict, and only a code conflict
    /// sends the delivery back.
    /// Example: c39 / k2 developing on orbit-api main -> k2 told to `git merge main` before
    /// `result`; c40 / k2 awaiting the verdict -> 「…c40 的交付照常等待验收…」 with k2's next digest.
    fn nmk_tell_rewritten(&mut self, index: usize, path: &Path, lane: &LaneKey, moved: &SpecMove) {
        let state = &self.slots[index].data.nmk;
        let affected: Vec<(String, String, u64, String, Stage)> = state
            .changes
            .iter()
            .filter(|(_, change)| {
                change.base.as_ref() == Some(lane)
                    && change.landed_at.is_none()
                    && change.cancelled.is_none()
            })
            .flat_map(|(id, change)| {
                let plan = change.plan_round();
                change.workers.iter().filter_map(move |worker| {
                    let in_gate = change.suite.as_ref().is_some_and(|run| {
                        run.purpose == Purpose::Gate && run.worker == *worker && run.plan == plan
                    });
                    let open = change.worker_has_open_assignment(worker);
                    let delivered = change.results.contains_key(worker)
                        && change
                            .dispatch_rounds
                            .get(worker)
                            .copied()
                            .unwrap_or_default()
                            == plan;
                    let stage = match (open, in_gate) {
                        (true, false) => Stage::Developing,
                        (true, true) => Stage::Delivered,
                        (false, _) if delivered => Stage::Delivered,
                        (false, _) => return None,
                    };
                    let branch = change.branches.get(worker).cloned().unwrap_or_default();
                    Some((id.clone(), worker.clone(), plan, branch, stage))
                })
            })
            .collect();
        let repo = self.nmk_repo_path(index, &moved.repo);
        let named = |stage: Stage| {
            affected
                .iter()
                .filter(|(_, _, _, _, at)| *at == stage)
                .map(|(_, worker, _, _, _)| worker.clone())
                .collect::<Vec<_>>()
        };
        nmk_journal::record(
            path,
            NmkEvent::TrunkRewritten,
            json!({"repo": moved.repo, "branch": moved.branch, "old": moved.old,
                "new": moved.new, "told": named(Stage::Developing),
                "delivered": named(Stage::Delivered)}),
        );
        for (change, worker, plan, branch, stage) in affected {
            let entry = match stage {
                Stage::Developing => MailEntry::new(
                    Some((&change, plan)),
                    rewrite_note(&repo, moved, &change, &branch),
                ),
                // Nothing to do: read with the K's next message, dropped once the plan moves on.
                Stage::Delivered => MailEntry {
                    wake: false,
                    ..MailEntry::new(Some((&change, plan)), delivered_note(&repo, moved, &change))
                },
            };
            self.nmk_notify(index, &worker, None, entry);
        }
    }

    /// The new-content half (O-64): when the lane's trial worktree was built on another head,
    /// tell the N of each delivery waiting for a verdict there to have it tried again, and let
    /// the lane check its trial once more (the rebuild itself is the lane job's).
    /// Example: user pulled 99bf407 into main while c37 waits in ed94ad's review -> ed94ad's N
    /// reads 「[目标分支已变化] …」, the trial is rebuilt on the new main.
    fn nmk_tell_retry(&mut self, index: usize, path: &Path, lane: &LaneKey, moved: &SpecMove) {
        let state = &self.slots[index].data.nmk;
        let stale = state
            .lane(lane)
            .and_then(|row| row.trial.as_ref())
            .is_some_and(|trial| trial.base != moved.new);
        if !stale {
            return;
        }
        let waiting: Vec<(String, String, u64)> = state
            .changes
            .iter()
            .filter(|(_, change)| change.base.as_ref() == Some(lane))
            .filter_map(|(id, change)| {
                let review = change.pending_review()?;
                Some((id.clone(), change.source_n.clone(), review.round))
            })
            .collect();
        nmk_journal::record(
            path,
            NmkEvent::TrunkMoved,
            json!({"repo": moved.repo, "branch": moved.branch, "old": moved.old,
                "new": moved.new, "rewritten": moved.rewritten,
                "told": waiting.iter().map(|(_, n, _)| n).collect::<Vec<_>>()}),
        );
        for (change, source, round) in waiting {
            let text = retry_note(moved, &change, round);
            let plan = self.slots[index]
                .data
                .nmk
                .changes
                .get(&change)
                .map(|record| record.plan_round())
                .unwrap_or_default();
            self.nmk_notify(
                index,
                &source,
                None,
                MailEntry::new(Some((&change, plan)), text),
            );
        }
        if let Some(view) = self.slots[index].nmk.as_mut() {
            view.trials_checked.remove(lane);
        }
        self.nmk_run_merge(index);
    }
}

/// Where a K's work on a rewritten lane stands, which decides what it is told (O-66 / O-69).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Open assignment, no delivery in its gate: it merges the branch before `result`.
    Developing,
    /// Its delivery is in (gate, verdict or landing): nothing to do.
    Delivered,
}

/// What a K whose delivery is in is told when its lane was rewritten (O-69): nothing to do.
/// Example: (orbit-api, main 7374385 -> 928198a, c40) -> 「[目标分支被改写] …c40 的交付照常等待验收，
/// 你不需要做什么…」.
fn delivered_note(repo: &Path, moved: &SpecMove, change: &str) -> String {
    let target = &moved.branch;
    format!(
        "[目标分支被改写] {} 的 {target} 历史被改写（例如用户 `git pull --rebase`）：gsdv 之前看到的 {} 已不在 {target} 上，现在是 {}。{change} 的交付照常等待验收，你不需要做什么：gsdv 把它并进试用目录和合入 {target} 时，gsdv-spec/ 下的冲突取 {target} 的版本（规格文件取目标分支版本，K 不改需求文档）；只有代码冲突才会撤回这一轮、派回给你。",
        repo.display(),
        short(&moved.old),
        short(&moved.new),
    )
}

/// The first characters of a commit ID for a message, e.g. "2fec66c1d0e2…" -> "2fec66c1d0e2".
fn short(sha: &str) -> String {
    sha.chars().take(12).collect()
}

/// What a K developing on a rewritten branch is told (O-66).
/// Example: (orbit-api, main 2fec66c -> 5415228, c39, nmk/main-task-priority) -> 「[目标分支被改写]
/// /w/core/orbit-api 的 main 历史被改写…先 `git merge main`…再交付…」.
fn rewrite_note(repo: &Path, moved: &SpecMove, change: &str, branch: &str) -> String {
    let target = &moved.branch;
    format!(
        "[目标分支被改写] {} 的 {target} 历史被改写（例如用户 `git pull --rebase`）：gsdv 之前看到的 {} 已不在 {target} 上，现在是 {}。{change} 的分支 {branch} 可能切自改写前的历史：先在你的 worktree 里 `git merge {target}`（不要 rebase；冲突时 gsdv-spec/ 下的文件取 {target} 的版本），提交后再交付。plan 的规格快照照旧可读（gsdv 用自己的引用保住了快照提交）。",
        repo.display(),
        short(&moved.old),
        short(&moved.new),
    )
}

/// What the N of a delivery waiting for a verdict is told when its target branch got new
/// content (O-64). Example: (main 8fb6073 -> 28157c2, c37 round 1) -> 「[目标分支已变化] 本地 main
/// 已变化…c37 第 1 轮需要重新试用…」.
fn retry_note(moved: &SpecMove, change: &str, round: u64) -> String {
    let target = &moved.branch;
    let how = if moved.rewritten {
        "历史被改写"
    } else {
        "有了新提交（例如 pull 进了别人的改动）"
    };
    format!(
        "[目标分支已变化] 本地 {target} {how}：{} -> {}。{change} 第 {round} 轮交付的试用目录还基于旧的 {target}，需要重新试用：gsdv 正按新的 {target} 重建试用目录，重建完告诉用户重新试用；合不进新的 {target} 时 gsdv 会撤回这一轮、派回 K，那时不用验收。",
        short(&moved.old),
        short(&moved.new),
    )
}
