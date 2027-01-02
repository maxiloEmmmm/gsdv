//! Who decides a delivered round: the M of the change, which reads the code (mail, then `accept` /
//! `return`). Tests that passed do not decide it, since the K wrote them too. The user is never
//! asked to accept.
use super::lane::News;
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{MailKind, ReviewStatus};
use crate::nmk_verify::Ran;
use serde_json::json;

impl WorkspaceRuntime {
    /// A delivery is in (verified and merged into the trial worktree, or changing nothing): its
    /// review round opens for its M, told of the `news` of the target since its tests. Example: c4
    /// integrated -> round 1, mail to m1.
    pub(super) fn nmk_route_result(&mut self, index: usize, change_id: &str, news: Option<News>) {
        let now = crate::file_sink::now_ms();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        if let Ok(round) = ledger.open_review(change_id, now) {
            if let Some(news) = &news {
                ledger.show_candidate(change_id, &news.tree);
            }
            self.nmk_publish_review(index, change_id, round, news);
        }
    }

    /// Hand round `round` to the change's M: the mail says which commit to read, how each case was
    /// verified and what came of it, how to answer, and which round this one takes the place of.
    /// Example: c25 round 1 -> m1: "[看代码] c25 第 1 轮 … `gsdv nmk accept c25 1` 或 `gsdv nmk
    /// return c25 1 原因`".
    fn nmk_publish_review(
        &mut self,
        index: usize,
        change_id: &str,
        round: u64,
        news: Option<News>,
    ) {
        let path = self.slots[index].data.path.clone();
        let now = crate::file_sink::now_ms();
        nmk_journal::record(
            &path,
            NmkEvent::Review,
            json!({"change": change_id, "round": round}),
        );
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
        let (why, cases) = match change.current() {
            None => (String::new(), String::new()),
            Some(delivery) => (
                delivery.verified.review.clone().unwrap_or_default(),
                delivery
                    .verified
                    .cases
                    .iter()
                    .map(|(case, proof)| format!("\n- case {case} {}", proof.words()))
                    .collect(),
            ),
        };
        let Some(review) = change
            .reviews
            .last_mut()
            .filter(|review| review.round == round)
        else {
            return;
        };
        review.manager_review = Some(why.clone());
        let head = review.short_head();
        let mind = if why.is_empty() {
            String::new()
        } else {
            format!("注意：{why}。")
        };
        let moved = news.map_or_else(String::new, |news| {
            format!(
                "它测过以后 {trunk} 又进了别的代码，{}：会不会影响它由你判断。",
                news.words()
            )
        });
        let text = format!(
            "[看代码] {change_id} 第 {round} 轮{before}交付了，读过代码再合入。{mind}读 {branch} 的提交 {head} 相对 {trunk} 的改动（`git diff {trunk}...{head}`），对照 step 的要求判断：代码真的做到了没有；--run 的测试是 K 自己写的，用 gsdv 跑过，看它是不是真的在测那条 case；「可能变慢」的看数字；--ui、--note 的看 K 说的和证据站不站得住，不是 UI 的不该用 --ui。{moved}做到了 `gsdv nmk accept {change_id} {round}`，直接合入；要先在最新的 {trunk} 上跑过再合入，就在后面加 `--run 测试 [--machine any]`，可以几个，别的变更的测试也行。没做到 `gsdv nmk return {change_id} {round} \"原因\"`（原因原样转给 K）。{cases}"
        );
        let _ = ledger.append_mail(&m, None, MailKind::Review, &text, now);
        nmk_journal::record(
            &path,
            NmkEvent::ManagerReview,
            json!({"change": change_id, "round": round, "m": m, "why": why}),
        );
    }

    /// Decide pending round `round`: accepted with the tests to pass first -> queued to land (one
    /// with nothing to squash lands as its step's check-off); returned with feedback -> the K is
    /// told on the change. Example: (c4, 1, Ok([])) -> landing; (c4, 1, Err("缺表头")) -> mail on c4.
    pub(super) fn nmk_verdict(
        &mut self,
        index: usize,
        change_id: &str,
        round: u64,
        decision: Result<Vec<Ran>, &str>,
    ) -> Result<(), String> {
        let path = self.slots[index].data.path.clone();
        let ledger = self.nmk_ledger_mut(index)?;
        ledger.decide_review(change_id, round, decision.as_ref().err().copied())?;
        let m = ledger
            .changes
            .get(change_id)
            .map(|change| change.m.clone())
            .unwrap_or_default();
        nmk_journal::record(
            &path,
            NmkEvent::Verdict,
            json!({"change": change_id, "round": round, "accepted": decision.is_ok()}),
        );
        match decision {
            Ok(tests) => {
                self.nmk_go_on(index, change_id, tests);
                self.nmk_queue_land(index, change_id);
            }
            Err(feedback) => {
                // The change leaves the trial worktree; its branch stays.
                self.nmk_run_merge(index);
                self.nmk_after_return(index, change_id, round, feedback, &m);
            }
        }
        Ok(())
    }

    /// Tell the K of a returned round what to change, as Returned mail on the change: it reads
    /// it, its M sees one wake line. `origin` is who returned it (the M, or gsdv).
    /// Example: (c1, 2, "缺表头", "m1") -> "[退回] c1 第 2 轮被 m1 读代码后退回：缺表头 …".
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
            format!("被 {origin} 读代码后退回")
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
