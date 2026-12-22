//! Read mail leaves the ledger: `ledger.json` is written whole on every save, so mail with no use
//! left moves to the journal in full (`log C` shows it there). Run after every `inbox`, the one
//! moment mail becomes read; a change that lands or is cancelled always gets one more mail, so
//! the `inbox` that reads that one also takes the change's earlier mail along.
use super::*;
use crate::nmk_journal::{self, NmkEvent};

impl WorkspaceRuntime {
    /// Move `m`'s read mail that has no use left ([`crate::nmk_ledger::Ledger::take_read_mail`])
    /// to the journal, one `mail` row each. Example: k13 read [已合入] on landed c34 of m1 ->
    /// c34's mail is gone from the ledger, `log c34` shows its full texts.
    pub(super) fn nmk_archive_mail(&mut self, index: usize, m: &str) {
        let path = self.slots[index].data.path.clone();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        for mail in ledger.take_read_mail(m) {
            nmk_journal::record(
                &path,
                NmkEvent::Mail,
                serde_json::json!({"agent": m, "change": mail.change, "seq": mail.seq,
                    "kind": mail.kind, "sent": mail.at, "text": mail.text}),
            );
        }
    }
}
