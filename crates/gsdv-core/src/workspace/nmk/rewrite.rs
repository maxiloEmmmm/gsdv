//! The user rewrote a target branch NMK lands on (O-66: `git pull --rebase`, reset, amend; pull
//! and push are the user's). A load notices it ([`crate::workflow_load::SpecRewrite`]); gsdv
//! does not undo or chase it, it records the fact and mails every open change cut from that
//! lane: a change still in its K's hands merges the new target before delivering; a change
//! whose delivery is in (verifying, awaiting its verdict, landing) keeps going and is not
//! retracted, its K only learns to merge first next time. The mail hangs on the change, so the
//! K declared there reads it and its M sees the wake summary.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{LaneKey, MailKind};
use crate::nmk_progress::ChangeState;
use crate::workflow_load::SpecRewrite;
use serde_json::json;

/// Where an open change on a rewritten lane stands, which decides what its K is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Its K works on it (or will): merge the new target before `result`.
    Developing,
    /// Its delivery is in gsdv's hands (verifying, accepting, landing): nothing to do now.
    Delivered,
}

impl WorkspaceRuntime {
    /// Apply the rewrites one installed load found: journal each and mail the open changes on
    /// its lane. No polling: this runs once per load. Example: main rewritten while k7 develops
    /// c7 and c8 awaits its verdict -> `trunk_rewritten {…, "merge": ["c7"], "delivered":
    /// ["c8"]}`, c7's mail says `git merge main`, c8's that its delivery goes on.
    pub fn nmk_spec_rewritten(&mut self, path: &Path, rewrites: &[SpecRewrite]) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        for rewrite in rewrites {
            self.nmk_tell_rewritten(index, path, rewrite);
        }
    }

    /// One rewritten lane: the open changes cut from it, by stage, each mailed on itself.
    /// Example: (".", main 1b42 -> 7c0d) with c7 developing -> c7 gets 「[目标分支被改写] …先
    /// `git merge main`…」.
    fn nmk_tell_rewritten(&mut self, index: usize, path: &Path, rewrite: &SpecRewrite) {
        let lane = LaneKey::new(rewrite.repo.clone(), rewrite.branch.clone());
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        // (change, its M, its branch, stage) of every open change cut from the lane.
        let affected: Vec<(String, String, String, Stage)> = ledger
            .changes
            .iter()
            .filter(|(_, change)| change.is_open() && change.base.as_ref() == Some(&lane))
            .map(|(id, change)| {
                let stage = match crate::nmk_read::flight(ledger, id, change).state {
                    ChangeState::Verifying | ChangeState::Accepting | ChangeState::Landing => {
                        Stage::Delivered
                    }
                    _ => Stage::Developing,
                };
                (id.clone(), change.m.clone(), change.branch.clone(), stage)
            })
            .collect();
        let named = |stage: Stage| {
            affected
                .iter()
                .filter(|(_, _, _, at)| *at == stage)
                .map(|(id, _, _, _)| id.clone())
                .collect::<Vec<_>>()
        };
        nmk_journal::record(
            path,
            NmkEvent::TrunkRewritten,
            json!({"repo": rewrite.repo, "branch": rewrite.branch, "old": rewrite.old,
                "new": rewrite.new, "merge": named(Stage::Developing),
                "delivered": named(Stage::Delivered)}),
        );
        if affected.is_empty() {
            return;
        }
        let repo = self.nmk_repo_path(index, &rewrite.repo);
        let at = crate::file_sink::now_ms();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        for (change, m, branch, stage) in affected {
            let text = match stage {
                Stage::Developing => developing_note(&repo, rewrite, &change, &branch),
                Stage::Delivered => delivered_note(&repo, rewrite, &change),
            };
            if let Err(error) =
                ledger.append_mail(&m, Some(&change), MailKind::TargetRewritten, &text, at)
            {
                log::warn!("NMK could not mail {change} about the rewritten target: {error}");
            }
        }
    }
}

/// The first characters of a commit ID for a mail, e.g. "2fec66c1d0e2…" -> "2fec66c1d0e2".
fn short(sha: &str) -> &str {
    sha.get(..12).unwrap_or(sha)
}

/// The first sentence both notes share: what moved where.
/// Example: (/w, main 2fec66c -> 5415228) -> "[目标分支被改写] /w 的 main 历史被改写（例如用户
/// `git pull --rebase`）：gsdv 之前看到的 2fec66c… 已不在 main 上，现在是 5415228…。".
fn moved(repo: &Path, rewrite: &SpecRewrite) -> String {
    let target = &rewrite.branch;
    format!(
        "[目标分支被改写] {} 的 {target} 历史被改写（例如用户 `git pull --rebase`）：gsdv 之前看到的 {} 已不在 {target} 上，现在是 {}。",
        repo.display(),
        short(&rewrite.old),
        short(&rewrite.new),
    )
}

/// What the K of a change still in development is told: merge the new target first.
/// Example: (/w, main, c7, nmk/main/c7) -> 「…c7 的分支 nmk/main/c7 可能切自改写前的历史：先在它的
/// worktree 里 `git merge main`…提交后再交付…」.
fn developing_note(repo: &Path, rewrite: &SpecRewrite, change: &str, branch: &str) -> String {
    let target = &rewrite.branch;
    format!(
        "{}{change} 的分支 {branch} 可能切自改写前的历史：先在它的 worktree 里 `git merge {target}`（不要 rebase；冲突时 gsdv-spec/ 下的文件取 {target} 的版本），提交后再交付。文档快照照旧可读（gsdv 用自己的引用保住了快照提交）。",
        moved(repo, rewrite)
    )
}

/// What the K of a change whose delivery is in is told: it goes on, nothing to do now.
/// Example: (/w, main, c8) -> 「…c8 的交付照常进行，不会撤回，你现在不需要做什么…」.
fn delivered_note(repo: &Path, rewrite: &SpecRewrite, change: &str) -> String {
    let target = &rewrite.branch;
    format!(
        "{}{change} 的交付照常进行（验证、验收、合入），不会撤回，你现在不需要做什么：gsdv-spec/ 下的冲突取 {target} 的版本，只有代码冲突才会退回给你（冲突信）。之后这个变更再交付前，先在它的 worktree 里 `git merge {target}`。",
        moved(repo, rewrite)
    )
}
