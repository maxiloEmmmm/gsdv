//! Generic block items in the runtime: produce or refresh one, drop it when its action
//! succeeds, and redo the held action once when the user continues (a click on [Continue]
//! or `done` in the change's N). gsdv continues one by itself only on an event the block is
//! structurally tied to: the change a `depend` names landed, a prerequisite of the change's
//! part completed (Land and Suite holds, G4=b / O-16). M's free-text `block` stays manual.
use super::*;
use crate::nmk_block::{BlockedAction, Blocks};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::NmkRole;
use serde_json::json;

impl<D: Default> WorkspaceRuntime<D> {
    /// Hold `action` of a change with a reason, or refresh the reason of its item; a new
    /// item tells the change's N. Returns true when it is new.
    /// Example: c84 landing refused by src/a.rs -> item in the N's pending list.
    pub(super) fn nmk_hold(
        &mut self,
        index: usize,
        change_id: &str,
        action: BlockedAction,
        reason: &str,
    ) -> bool {
        let path = self.slots[index].data.path.clone();
        let Some(change) = self.slots[index].data.nmk.changes.get_mut(change_id) else {
            return false;
        };
        let fresh = change
            .blocks
            .hold(action.clone(), reason, crate::file_sink::now_ms());
        let source = change.source_n.clone();
        let (label, id) = change
            .blocks
            .held(&action)
            .map(|block| (block.label(change_id), block.id))
            .unwrap_or_default();
        // A continued action that is held again has had its one try.
        if let Some(view) = self.nmk_view_mut(&path) {
            view.continuing.remove(&id);
        }
        nmk_journal::record(
            &path,
            NmkEvent::Block,
            json!({"change": change_id, "action": action, "reason": reason, "new": fresh}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        if fresh {
            self.nmk_notify(
                index,
                &source,
                None,
                MailEntry::new(
                    None,
                    format!(
                        "{label}\nIt is in your pending list. Tell the user; once they dealt with it they click [Continue] there or type done here, and gsdv tries it once more."
                    ),
                ),
            );
        }
        fresh
    }

    /// Drop the item of an action that went through; true when there was one.
    /// Example: c84 landed -> its landing item disappears.
    pub(super) fn nmk_unhold(
        &mut self,
        index: usize,
        change_id: &str,
        action: &BlockedAction,
    ) -> bool {
        let path = self.slots[index].data.path.clone();
        let Some(change) = self.slots[index].data.nmk.changes.get_mut(change_id) else {
            return false;
        };
        let Some(id) = change.blocks.held(action).map(|block| block.id) else {
            return false;
        };
        change.blocks.release(action);
        if let Some(view) = self.nmk_view_mut(&path) {
            view.continuing.remove(&id);
        }
        nmk_journal::record(
            &path,
            NmkEvent::Unblock,
            json!({"change": change_id, "action": action}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        true
    }

    /// The user continues one item: its action is redone once. Landing and Suite items stay
    /// until that try finishes (refreshed when still held, gone when it went through); M's
    /// hold on work is released, since gsdv cannot tell what it waited for.
    /// Example: c84 landing item continued -> the lane tries c84 again.
    pub(super) fn nmk_continue(
        &mut self,
        index: usize,
        change_id: &str,
        id: u64,
    ) -> Result<String, String> {
        self.nmk_redo(index, change_id, id, None)
    }

    /// Redo a held action once: `auto` is None for the user's [Continue] / `done` (journal
    /// `continue`), or the event gsdv continued it on (journal `auto_continue`).
    /// Example: (c8, 7313, Some("c7 landed")) -> k3 hears "gsdv released the hold on c8 …".
    fn nmk_redo(
        &mut self,
        index: usize,
        change_id: &str,
        id: u64,
        auto: Option<&str>,
    ) -> Result<String, String> {
        let path = self.slots[index].data.path.clone();
        let change = self.slots[index]
            .data
            .nmk
            .changes
            .get(change_id)
            .ok_or("Unknown change")?;
        let block = change
            .blocks
            .iter()
            .find(|block| block.id == id)
            .cloned()
            .ok_or("This block item is gone")?;
        let label = block.label(change_id);
        let plan = change.plan_round();
        let manager = change.manager.clone();
        match auto {
            None => nmk_journal::record(
                &path,
                NmkEvent::Continue,
                json!({"change": change_id, "action": block.action}),
            ),
            Some(why) => nmk_journal::record(
                &path,
                NmkEvent::AutoContinue,
                json!({"change": change_id, "action": block.action, "block": id, "why": why}),
            ),
        }
        // A continue is one of the moments the shared checkout is looked at (the user may have
        // committed or switched back) and a deferred check-off is tried.
        self.slots[index].nmk.get_or_insert_default().tick_retry = true;
        self.nmk_probe_repos(index);
        match &block.action {
            BlockedAction::Land => {
                self.slots[index]
                    .nmk
                    .get_or_insert_default()
                    .continuing
                    .insert(id);
                self.nmk_run_merge(index);
            }
            BlockedAction::Suite => {
                self.slots[index]
                    .nmk
                    .get_or_insert_default()
                    .continuing
                    .insert(id);
                self.nmk_suite_dispatch(index, change_id);
            }
            BlockedAction::Ready { agent } => {
                // Redo the launch once; the new generation's connect check holds it again if
                // it still does not connect.
                self.nmk_unhold(index, change_id, &block.action);
                let agent = agent.clone();
                self.stop_nmk_node(index, &agent);
                self.launch_nmk_node(index, &agent, true)?;
            }
            BlockedAction::Work { agent } => {
                self.nmk_unhold(index, change_id, &block.action);
                let reason = block.reason.lines().next().unwrap_or_default();
                let text = match auto {
                    None => format!(
                        "The user released the hold on {change_id} ({reason}). Continue the work."
                    ),
                    Some(why) => format!(
                        "gsdv released the hold on {change_id} ({reason}): {why}. Continue the work."
                    ),
                };
                self.nmk_notify(
                    index,
                    agent,
                    None,
                    MailEntry::new(Some((change_id, plan)), text.clone()),
                );
                if NmkRole::of(agent) == Some(NmkRole::K) {
                    if agent != &manager {
                        self.nmk_notify(index, &manager, None, MailEntry::new(None, text));
                    }
                    // The held K was not resumed; it starts (or takes the change) now.
                    self.nmk_advance_queue(index, agent);
                    self.nmk_resume_workers(index);
                }
            }
        }
        self.mark_nmk_topology_dirty(index);
        Ok(label)
    }

    /// Continue holds once by gsdv itself, on an event that may have removed their cause:
    /// `held` lists (change, block ID). Journaled as `auto_continue` with the event.
    /// Example: c7 landed -> [("c8", 7313)] continues k3's `depend c7` hold.
    pub(super) fn nmk_auto_continue(&mut self, index: usize, held: Vec<(String, u64)>, why: &str) {
        for (change, id) in held {
            if let Err(error) = self.nmk_redo(index, &change, id, Some(why)) {
                log::warn!("auto continue {change}: {error}");
            }
        }
    }

    /// A change landed: continue once every hold that waits for it (`depend FIX`, O-25).
    /// Example: c7 landed on common main -> k3's "k3 waits for the fix c7" on c8 is released.
    pub(super) fn nmk_release_dependents(&mut self, index: usize, landed: &str) {
        let held: Vec<(String, u64)> = self.slots[index]
            .data
            .nmk
            .changes
            .iter()
            .flat_map(|(id, change)| {
                change
                    .blocks
                    .iter()
                    .filter(|block| block.waits_for.as_deref() == Some(landed))
                    .map(move |block| (id.clone(), block.id))
            })
            .collect();
        self.nmk_auto_continue(index, held, &format!("{landed} landed"));
    }

    /// Continue the item the user clicked, e.g. [Continue] on "c84 合入被挡".
    pub(super) fn nmk_continue_clicked(&mut self, path: &Path, change_id: &str, id: u64) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        if self.slots[index].data.nmk.environment_pause.is_some()
            || *self.workspace_store_paused.borrow()
        {
            self.push_toast(
                "NMK is paused; resume it before continuing",
                ToastLevel::Warning,
            );
            return;
        }
        if let Err(error) = self.nmk_continue(index, change_id, id) {
            self.push_toast(error, ToastLevel::Warning);
        }
        self.mark_render_dirty();
    }
}
