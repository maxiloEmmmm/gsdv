//! Acceptance is gsdv's when it is certain: a development delivery whose every current K passed
//! the Suite gate on this plan (every Suite case passed and every 实测 case reported passed by
//! `result --case`; the gate fails on any failed or missing case) is accepted at once and goes
//! through the usual landing. Anything else (smoke or research, a conflict, a delivery without a
//! gate) reaches the N's inbox, which accepts or returns it by itself. The user is never asked.
use super::*;
use crate::nmk_model::{NmkState, NmkTaskKind};
use serde_json::json;

/// Why the pending delivery of `change_id` is not gsdv's to accept, or Ok when it is.
/// Example: c4 development, k2 delivered plan 1 through a passed gate -> Ok(()); c5 smoke ->
/// Err("smoke 变更没有 Suite 证据"); c6 with k3's branch in conflict -> Err("k3 的交付有冲突").
pub(super) fn evidence(state: &NmkState, change_id: &str) -> Result<(), String> {
    let change = state.changes.get(change_id).ok_or("unknown change")?;
    if change.kind != NmkTaskKind::Development {
        return Err(format!("{} 变更没有 Suite 证据", change.kind));
    }
    if change.pending_review().is_none() {
        return Err("没有待验收的交付".into());
    }
    let plan = change.plan_round();
    let workers = change.current_workers();
    if workers.is_empty() {
        return Err("这一轮没有 K 交付".into());
    }
    for worker in workers {
        let delivery = change
            .deliveries
            .get(worker)
            .filter(|delivery| delivery.plan == plan)
            .ok_or_else(|| format!("{worker} 没有这一轮的交付"))?;
        if delivery.conflict {
            return Err(format!("{worker} 的交付有冲突"));
        }
        if delivery.tested_tree.is_none() {
            return Err(format!("{worker} 的交付没有通过的 Suite 门槛"));
        }
    }
    Ok(())
}

impl WorkspaceRuntime {
    /// Accept round `round` of `change_id` for its N when [`evidence`] holds: journal
    /// `auto_accept`, land it as an N's accept would, and leave the N one line in its news.
    /// Returns false (nothing done) when the evidence is not complete.
    /// Example: c4 round 1, all cases passed -> true; n-a reads 「c4 第 1 轮已自动验收…」.
    pub(super) fn nmk_auto_accept(&mut self, index: usize, change_id: &str, round: u64) -> bool {
        if evidence(&self.slots[index].data.nmk, change_id).is_err() {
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
}
