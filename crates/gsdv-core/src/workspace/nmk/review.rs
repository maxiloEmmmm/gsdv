//! Who decides a delivered round. A development delivery whose every case was delivered with
//! `--cmd` passed on the candidate is gsdv's: it is accepted at once and lands. A development
//! change that touches only tests, or has an `--on` or `--note` case, goes to its M to read the
//! diff (mail, then `accept` / `return`). A smoke or research round waits for the N or main
//! dialogue that asked for it. The user is never asked to accept.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{Ledger, MailKind, MergeStatus};
use crate::nmk_model::NmkTaskKind;
use serde_json::json;

/// Who decides a pending development round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Decider {
    /// gsdv accepts it by itself.
    Gsdv,
    /// The change's M reads the diff, e.g. "k3：改动全在测试路径（tests/e2e/a.sh）".
    Manager(String),
}

/// Who decides the pending round of `change_id`, or why gsdv does not.
/// Example: c4 development, k2 delivered plan 1 with every case verified -> Ok(Gsdv); c25 whose
/// diff is all under tests/ -> Ok(Manager("k3：改动全在测试路径…")); c5 smoke -> Err.
pub(super) fn evidence(ledger: &Ledger, change_id: &str) -> Result<Decider, String> {
    let change = ledger.changes.get(change_id).ok_or("unknown change")?;
    if change.kind != NmkTaskKind::Development {
        return Err(format!("{} 变更没有验证结论", change.kind));
    }
    let review = change.pending_review().ok_or("没有待验收的交付")?;
    let plan = change.plan_round();
    if review.results.is_empty() {
        return Err("这一轮没有 K 交付".into());
    }
    let mut reviews = Vec::new();
    for k in review.results.keys() {
        let delivery = change
            .deliveries
            .get(k)
            .filter(|delivery| delivery.plan == plan)
            .ok_or_else(|| format!("{k} 没有这一轮的交付"))?;
        if delivery.conflict {
            return Err(format!("{k} 的交付有冲突"));
        }
        let verified = delivery
            .verified
            .as_ref()
            .ok_or_else(|| format!("{k} 的交付没有验证结论"))?;
        if let Some(why) = &verified.review {
            reviews.push(format!("{k}：{why}"));
        }
    }
    Ok(if reviews.is_empty() {
        Decider::Gsdv
    } else {
        Decider::Manager(reviews.join("；"))
    })
}

impl WorkspaceRuntime {
    /// A delivery is in (verified and merged into the trial worktree, or changing nothing): a
    /// development change opens its review round, which gsdv or its M decides; a smoke or
    /// research change waits for its M's `review`. Example: c4/k13 integrated -> round 1, auto
    /// accepted.
    pub(super) fn nmk_route_result(&mut self, index: usize, change_id: &str, k: &str) {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let Some(change) = ledger.changes.get(change_id) else {
            return;
        };
        let ready = change.kind == NmkTaskKind::Development
            && change
                .deliveries
                .get(k)
                .is_some_and(|delivery| delivery.verified.is_some())
            && !matches!(
                change.merges.get(k),
                Some(MergeStatus::Waiting { .. } | MergeStatus::Conflict { .. })
            );
        if !ready {
            return;
        }
        let summary = format!(
            "{k} delivered.\n{}",
            change.results.get(k).cloned().unwrap_or_default()
        );
        let now = crate::file_sink::now_ms();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let Ok(round) = ledger.open_review(change_id, &summary, now) else {
            return;
        };
        self.nmk_publish_review(index, change_id, round);
    }

    /// A round was opened (by gsdv for a development delivery, or by M's `review`): gsdv
    /// accepts it, hands it to the M to read the diff, or leaves it for the requester.
    /// Example: c4 round 1, every case `--cmd` passed -> accepted, queued to land.
    pub(super) fn nmk_publish_review(&mut self, index: usize, change_id: &str, round: u64) {
        let path = self.slots[index].data.path.clone();
        nmk_journal::record(
            &path,
            NmkEvent::Review,
            json!({"change": change_id, "round": round}),
        );
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        match evidence(ledger, change_id) {
            Ok(Decider::Gsdv) => {
                if self.nmk_verdict(index, change_id, round, None).is_ok() {
                    nmk_journal::record(
                        &path,
                        NmkEvent::AutoAccept,
                        json!({"change": change_id, "round": round}),
                    );
                }
            }
            Ok(Decider::Manager(why)) => self.nmk_manager_review(index, change_id, round, &why),
            Err(_) => {}
        }
    }

    /// Hand round `round` to the change's M to read its diff (`why`): the round records that
    /// the M decides it, and the M gets mail saying what to read and how to answer.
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
        let plan = change.plan_round();
        let trunk = change
            .base
            .as_ref()
            .map(|base| base.branch.clone())
            .unwrap_or_default();
        let branches: Vec<String> = change
            .deliveries
            .iter()
            .filter(|(_, delivery)| delivery.plan == plan)
            .map(|(k, delivery)| {
                format!(
                    "{k} 的 {}（{}）",
                    delivery.branch,
                    &delivery.head[..delivery.head.len().min(10)]
                )
            })
            .collect();
        if let Some(review) = change
            .reviews
            .last_mut()
            .filter(|review| review.round == round)
        {
            review.manager_review = Some(why.to_owned());
        }
        let text = format!(
            "[看 diff] {change_id} 第 {round} 轮所有 case 都交付了，但需要你读 diff 再合入：{why}。读 {} 相对 {trunk} 的改动（`git diff {trunk}...提交`），上面写了证据文件的一并读，对照 step 的要求判断它是否真的做到了：做到了 `gsdv nmk accept {change_id} {round}`，没做到 `gsdv nmk return {change_id} {round} \"原因\"`（原因原样转给 K）。",
            branches.join("、")
        );
        let _ = ledger.append_mail(&m, None, MailKind::Review, &text, now);
        nmk_journal::record(
            &path,
            NmkEvent::ManagerReview,
            json!({"change": change_id, "round": round, "m": m, "why": why}),
        );
    }

    /// Decide pending round `round`: accepted -> queued to land (a development change with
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
        if let Err(error) = ledger.append_mail(&m, Some(change_id), MailKind::Returned, &text, now)
        {
            log::warn!("NMK could not mail the return of {change_id}: {error}");
        }
    }
}
