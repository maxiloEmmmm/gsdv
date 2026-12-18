//! Carrying an older ledger's Suite runs into the next step they now have
//! ([`crate::nmk_legacy_suite`]), once at the git start: a K delivers again with a note (its
//! mail brings it back, with a tree, the normal way), its M hears it in one line, an accepted
//! change lands again. Nothing is left waiting on a mechanism that no longer exists.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_legacy_suite::{self, NextStep};
use crate::nmk_mailbox::MailEntry;
use serde_json::json;

impl WorkspaceRuntime {
    /// Turn every old Suite run of workspace `index` into its next step, journaled.
    /// Example: c8 with k9's held gate on plan 4 -> k9 gets 「验收方式已更新：…重新 result…」, m1
    /// one line, journal `suite_dropped` {"change":"c8","agent":"k9","next":"redeliver"}.
    pub(super) fn nmk_upgrade_suite(&mut self, index: usize) {
        let taken = nmk_legacy_suite::take(&mut self.slots[index].data.nmk);
        if taken.is_empty() {
            return;
        }
        let path = self.slots[index].data.path.clone();
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        for (change, run, next) in taken {
            nmk_journal::record(
                &path,
                NmkEvent::SuiteDropped,
                json!({"change": change, "agent": run.worker, "plan": run.plan,
                    "purpose": run.purpose, "next": next.name()}),
            );
            match next {
                NextStep::Redeliver {
                    worker,
                    plan,
                    manager,
                } => {
                    let note = nmk_legacy_suite::worker_note(&change, plan);
                    self.nmk_notify(
                        index,
                        &worker,
                        None,
                        MailEntry::new(Some((&change, plan)), note),
                    );
                    self.nmk_mention(
                        index,
                        &manager,
                        nmk_legacy_suite::manager_line(&change, &worker, plan),
                    );
                }
                NextStep::Land => {
                    self.nmk_queue_land(index, &change);
                }
                NextStep::Nothing => {}
            }
        }
    }
}
