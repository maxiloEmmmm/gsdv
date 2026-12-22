//! Who decides a delivered round. A delivery whose every case was delivered with `--cmd` passed
//! on the candidate is gsdv's: it is accepted at once and lands. One that touches only tests, or
//! has an `--on` or `--note` case, goes to its M to read the diff (mail, then `accept` /
//! `return`). The user is never asked to accept.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{MailKind, ReviewStatus};
use serde_json::json;

impl WorkspaceRuntime {
    /// A delivery is in (verified and merged into the trial worktree, or changing nothing): its
    /// review round opens, which gsdv or its M decides. Example: c4 integrated -> round 1, auto
    /// accepted.
    pub(super) fn nmk_route_result(&mut self, index: usize, change_id: &str) {
        let now = crate::file_sink::now_ms();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        if let Ok(round) = ledger.open_review(change_id, now) {
            self.nmk_publish_review(index, change_id, round);
        }
    }

    /// A round was opened: gsdv accepts it or hands it to the M to read the diff.
    /// Example: c4 round 1, every case `--cmd` passed -> accepted, queued to land.
    fn nmk_publish_review(&mut self, index: usize, change_id: &str, round: u64) {
        let path = self.slots[index].data.path.clone();
        nmk_journal::record(
            &path,
            NmkEvent::Review,
            json!({"change": change_id, "round": round}),
        );
        let why = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.changes.get(change_id)?.current())
            .and_then(|delivery| delivery.verified.review.clone());
        if let Some(why) = why {
            self.nmk_manager_review(index, change_id, round, &why);
        } else if self.nmk_verdict(index, change_id, round, None).is_ok() {
            nmk_journal::record(
                &path,
                NmkEvent::AutoAccept,
                json!({"change": change_id, "round": round}),
            );
        }
    }

    /// Hand round `round` to the change's M to read its diff (`why`): the round records that
    /// the M decides it, and the M gets mail saying which commit to read, how to answer, and
    /// which round this one takes the place of.
    /// Example: c25 round 1, only tests changed -> m1: "[看 diff] c25 第 1 轮 … `gsdv nmk accept
    /// c25 1` 或 `gsdv nmk return c25 1 原因`".
    fn nmk_manager_review(&mut self, index: usize, change_id: &str, round: u64, why: &str) {
        let path = self.slots[index].data.path.clone();
        let now = crate::file_sink::now_ms();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let Some(change) = ledger.changes.get_mut(change_id) else {
            return;
        };
        let m = change.m.clone();
        let branch = change.branch.clone();
        let trunk = change
            .base
            .as_ref()
            .map(|base| base.branch.clone())
            .unwrap_or_default();
        let before = change
            .reviews
            .iter()
            .rev()
            .nth(1)
            .filter(|review| {
                review.status == ReviewStatus::Superseded && review.manager_review.is_some()
            })
            .map(|review| format!("（第 {} 轮作废，不用再读）", review.round))
            .unwrap_or_default();
        let Some(review) = change
            .reviews
            .last_mut()
            .filter(|review| review.round == round)
        else {
            return;
        };
        review.manager_review = Some(why.to_owned());
        let head = review.short_head();
        let text = format!(
            "[看 diff] {change_id} 第 {round} 轮{before}所有 case 都交付了，但需要你读 diff 再合入：{why}。读 {branch} 的提交 {head} 相对 {trunk} 的改动（`git diff {trunk}...{head}`），上面写了证据文件的一并读，对照 step 的要求判断它是否真的做到了：做到了 `gsdv nmk accept {change_id} {round}`，没做到 `gsdv nmk return {change_id} {round} \"原因\"`（原因原样转给 K）。"
        );
        let _ = ledger.append_mail(&m, None, MailKind::Review, &text, now);
        nmk_journal::record(
            &path,
            NmkEvent::ManagerReview,
            json!({"change": change_id, "round": round, "m": m, "why": why}),
        );
    }

    /// Decide pending round `round`: accepted -> queued to land (one with
    /// nothing to squash lands as its step's check-off); returned -> the K is told on the
    /// change. Example: (c4, 1, None) -> landing; (c4, 1, Some("缺表头")) -> mail on c4.
    pub(super) fn nmk_verdict(
        &mut self,
        index: usize,
        change_id: &str,
        round: u64,
        feedback: Option<&str>,
    ) -> Result<(), String> {
        let path = self.slots[index].data.path.clone();
        let ledger = self.nmk_ledger_mut(index)?;
        ledger.decide_review(change_id, round, feedback)?;
        let m = ledger
            .changes
            .get(change_id)
            .map(|change| change.m.clone())
            .unwrap_or_default();
        nmk_journal::record(
            &path,
            NmkEvent::Verdict,
            json!({"change": change_id, "round": round, "accepted": feedback.is_none()}),
        );
        match feedback {
            None => {
                self.nmk_queue_land(index, change_id);
            }
            Some(feedback) => {
                // The change leaves the trial worktree; its branch stays.
                self.nmk_run_merge(index);
                self.nmk_after_return(index, change_id, round, feedback, &m);
            }
        }
        Ok(())
    }

    /// Tell the K of a returned round what to change, as Returned mail on the change: it reads
    /// it, its M sees one wake line. `origin` is who returned it (the M, or gsdv).
    /// Example: (c1, 2, "缺表头", "m1") -> "[退回] c1 第 2 轮被 m1 读 diff 后退回：缺表头 …".
    pub(super) fn nmk_after_return(
        &mut self,
        index: usize,
        change_id: &str,
        round: u64,
        feedback: &str,
        origin: &str,
    ) {
        let now = crate::file_sink::now_ms();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let Some(change) = ledger.changes.get(change_id) else {
            return;
        };
        let (m, plan, trunk) = (
            change.m.clone(),
            change.plan_round(),
            change
                .base
                .as_ref()
                .map(|base| base.branch.clone())
                .unwrap_or_default(),
        );
        let by = if origin == "gsdv" {
            "被 gsdv 退回".to_owned()
        } else {
            format!("被 {origin} 读 diff 后退回")
        };
        let text = format!(
            "[退回] {change_id} 第 {round} 轮{by}，现在是 plan {plan}：\n{feedback}\n在这个变更的 worktree 里接着改（需要时先 `git merge {trunk}`），提交后再 result。"
        );
        match ledger.append_mail(&m, Some(change_id), MailKind::Returned, &text, now) {
            Ok(seq) if origin == m => ledger.own_mail(seq),
            Ok(_) => {}
            Err(error) => log::warn!("NMK could not mail the return of {change_id}: {error}"),
        }
    }
}
