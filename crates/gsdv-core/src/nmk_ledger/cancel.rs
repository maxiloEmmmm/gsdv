//! Cancelling a change for good: its branch and history stay; what it delivered, its landing
//! slot, holds and pending questions go, and its M reads why on the change (so does the K
//! declared on it; the M redeclares that K when it likes).
use super::{Ledger, LedgerError, MailKind, QState, require_text};

/// What a cancellation took with it, e.g. {withdrawn: ["d5"], k: Some("k13"), seq: 9}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cancelled {
    /// The change's M, e.g. "m1".
    pub m: String,
    /// Its pending questions, now withdrawn, e.g. ["d5"].
    pub withdrawn: Vec<String>,
    /// The K that was declared on it, e.g. Some("k13").
    pub k: Option<String>,
    /// The mail telling its M (and K), e.g. 9.
    pub seq: u64,
}

impl Ledger {
    /// Cancel an open change: closed from now on, its pending questions withdrawn (their
    /// askers read it in the one mail on the change to its M), its run of tests, pending round,
    /// delivery and holds gone, out of the land queue.
    /// Example: ("c34", "n1", "不做了", at) with k13 on it and d5 pending -> {m1, [d5], k13,
    /// seq}; a landed change -> Err(ChangeClosed).
    pub fn cancel_change(
        &mut self,
        id: &str,
        by: &str,
        reason: &str,
        at: u64,
    ) -> Result<Cancelled, LedgerError> {
        require_text(reason)?;
        let change = self
            .changes
            .get(id)
            .ok_or_else(|| LedgerError::UnknownChange(id.to_owned()))?;
        if !change.is_open() {
            return Err(LedgerError::ChangeClosed(id.to_owned()));
        }
        let m = change.m.clone();
        let k = self.change_k(id).map(str::to_owned);
        let withdrawn: Vec<String> = self
            .questions
            .iter()
            .filter(|(_, q)| q.state == QState::Pending && q.change.as_deref() == Some(id))
            .map(|(qid, _)| qid.clone())
            .collect();
        for qid in &withdrawn {
            self.close_question(
                qid,
                QState::Withdrawn {
                    reason: format!("{id} 已取消：{reason}"),
                    by: by.to_owned(),
                    at,
                },
            );
        }
        let mut text = format!(
            "{id} 已由 {by} 取消：{reason}。不要再为它派工、result 或 ask；它的分支和提交保留。"
        );
        if !withdrawn.is_empty() {
            text.push_str(&format!("\n撤回了它的问题：{}", withdrawn.join("、")));
        }
        // The mail hangs on the change, so its K reads it before the declaration goes.
        let seq = self.append_mail(&m, Some(id), MailKind::Cancelled, &text, at)?;
        if let Some(change) = self.changes.get_mut(id) {
            change.withdraw();
            change.blocks.clear();
            change.cancelled = Some(crate::nmk_cancel::NmkCancel {
                reason: reason.to_owned(),
                at,
                by: by.to_owned(),
            });
        }
        self.land_queue.retain(|queued| queued != id);
        Ok(Cancelled {
            m,
            withdrawn,
            k,
            seq,
        })
    }
}
