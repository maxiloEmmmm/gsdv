//! Who decides a delivered round. A development delivery whose every current K delivered every
//! case verified (verification v2: `--cmd` passed on the candidate, `--on` bound to a deployed
//! build holding the change) is gsdv's: it is accepted at once and lands. Two kinds go to the
//! change's M to read the diff first: a development change that touches only tests, and one
//! with a `--note` case; M answers `accept` or `return`. Anything else (smoke or research, a
//! conflict) reaches the N's inbox. The user is never asked to accept.
use super::*;
use crate::nmk_model::{NmkState, NmkTaskKind};
use serde_json::json;

/// Who decides a pending development delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Decider {
    /// gsdv accepts it by itself.
    Gsdv,
    /// The change's M reads the diff, e.g. "k3：改动全在测试路径（tests/e2e/a.sh）".
    Manager(String),
}

/// Who decides the pending delivery of `change_id`, or why it goes to its N.
/// Example: c4 development, k2 delivered plan 1 with every case verified -> Ok(Gsdv); c25 whose
/// diff is all under tests/ -> Ok(Manager("k3：改动全在测试路径…")); c5 smoke -> Err("smoke 变更没有
/// 验证结论"); c6 with k3's branch in conflict -> Err("k3 的交付有冲突").
pub(super) fn evidence(state: &NmkState, change_id: &str) -> Result<Decider, String> {
    let change = state.changes.get(change_id).ok_or("unknown change")?;
    if change.kind != NmkTaskKind::Development {
        return Err(format!("{} 变更没有验证结论", change.kind));
    }
    if change.pending_review().is_none() {
        return Err("没有待验收的交付".into());
    }
    let plan = change.plan_round();
    let workers = change.current_workers();
    if workers.is_empty() {
        return Err("这一轮没有 K 交付".into());
    }
    let mut reviews = Vec::new();
    for worker in workers {
        let delivery = change
            .deliveries
            .get(worker)
            .filter(|delivery| delivery.plan == plan)
            .ok_or_else(|| format!("{worker} 没有这一轮的交付"))?;
        if delivery.conflict {
            return Err(format!("{worker} 的交付有冲突"));
        }
        let verified = delivery
            .verified
            .as_ref()
            .ok_or_else(|| format!("{worker} 的交付没有验证结论"))?;
        if let Some(why) = &verified.review {
            reviews.push(format!("{worker}：{why}"));
        }
    }
    Ok(if reviews.is_empty() {
        Decider::Gsdv
    } else {
        Decider::Manager(reviews.join("；"))
    })
}

impl WorkspaceRuntime {
    /// Accept round `round` of `change_id` for its N when gsdv decides it ([`evidence`]):
    /// journal `auto_accept`, land it as an N's accept would, and leave the N one line in its
    /// news. Returns false (nothing done) otherwise.
    /// Example: c4 round 1, all cases verified -> true; n-a reads 「c4 第 1 轮已自动验收…」.
    pub(super) fn nmk_auto_accept(&mut self, index: usize, change_id: &str, round: u64) -> bool {
        if evidence(&self.slots[index].data.nmk, change_id) != Ok(Decider::Gsdv) {
            return false;
        }
        let source = self.slots[index].data.nmk.changes[change_id]
            .source_n
            .clone();
        let lane = self.nmk_lane_of(index, change_id);
        let remote = lane
            .as_ref()
            .and_then(|lane| self.nmk_remote_hint(index, lane));
        if let Err(error) = self.resolve_nmk_review(index, &source, change_id, round, None) {
            log::warn!("NMK could not auto-accept {change_id} round {round}: {error}");
            return false;
        }
        if let Some(lane) = lane {
            self.nmk_fetch_lane(index, &lane);
        }
        crate::nmk_journal::record(
            &self.slots[index].data.path,
            crate::nmk_journal::NmkEvent::AutoAccept,
            json!({"change": change_id, "round": round, "n": source}),
        );
        let mut note = format!(
            "[自动验收] {change_id} 第 {round} 轮：每条 case 都有通过的证据，gsdv 已验收并进入合入，不需要你处理。"
        );
        if let Some(hint) = remote {
            note.push_str(&format!("（{hint}）"));
        }
        self.slots[index]
            .data
            .nmk
            .news
            .entry(source.clone())
            .or_default()
            .push(note.clone());
        self.nmk_notify(
            index,
            &source,
            None,
            crate::nmk_mailbox::MailEntry::new(None, note),
        );
        self.mark_workspace_store_dirty();
        true
    }

    /// Hand round `round` to the change's M to read its diff (`why`): the round records that M
    /// decides it, M is told what to look at and how to answer. Journaled `manager_review`.
    /// Example: c25 round 1, only tests/e2e changed -> m1 hears "[看 diff] c25 第 1 轮 …
    /// `gsdv nmk accept c25 1` 或 `gsdv nmk return c25 1 原因`".
    pub(super) fn nmk_manager_review(
        &mut self,
        index: usize,
        change_id: &str,
        round: u64,
        why: &str,
    ) {
        let state = &mut self.slots[index].data.nmk;
        let Some(change) = state.changes.get_mut(change_id) else {
            return;
        };
        let manager = change.manager.clone();
        let plan = change.plan_round();
        let branches: Vec<String> = change
            .deliveries
            .iter()
            .filter(|(_, delivery)| delivery.plan == plan)
            .map(|(worker, delivery)| {
                format!(
                    "{worker} 的 {}（{}）",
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
        crate::nmk_journal::record(
            &self.slots[index].data.path,
            crate::nmk_journal::NmkEvent::ManagerReview,
            json!({"change": change_id, "round": round, "manager": manager, "why": why}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        let text = format!(
            "[看 diff] {change_id} 第 {round} 轮所有 case 都交付了，但需要你读 diff 再合入：{why}。读 {} 相对目标分支的改动（`git diff 目标分支...提交`），对照 step 的要求判断它是否真的做到了：做到了 `gsdv nmk accept {change_id} {round}`，没做到 `gsdv nmk return {change_id} {round} \"原因\"`（原因原样转给 K）。",
            branches.join("、")
        );
        self.nmk_notify(
            index,
            &manager,
            None,
            crate::nmk_mailbox::MailEntry::new(Some((change_id, plan)), text),
        );
    }
}
