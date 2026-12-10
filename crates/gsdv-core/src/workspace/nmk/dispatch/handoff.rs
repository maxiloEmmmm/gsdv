//! `gsdv nmk handoff NODE TEXT`: the workspace N hands a node it created to that node's N
//! (2.12). The note waits in the ledger until delivered: at once when the N runs, else as one
//! item of its first digest; the tree marks the node 「交接」 meanwhile.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_model::{NmkHandoff, WORKSPACE_N};

impl<D: Default> WorkspaceRuntime<D> {
    /// Record and deliver one handoff, e.g. n-ws `handoff zettos-task#a1b2/c3d4 '背景…'` ->
    /// {"node":"n-…-c3d4","delivered":"now"}; the same note twice -> {"duplicate":true}.
    pub(in crate::workspace::nmk) fn nmk_handoff(
        &mut self,
        index: usize,
        actor: &str,
        node: &str,
        text: &str,
    ) -> Reply {
        if actor != WORKSPACE_N {
            return Err("handoff is for the workspace N only".into());
        }
        let text = text.trim();
        if text.is_empty() {
            return Err("handoff needs the note for the next N".into());
        }
        let target = self.nmk_node_target(index, node)?;
        if target == WORKSPACE_N {
            return Err("hand a node over to its own N, not to the workspace N".into());
        }
        let spec_id = self
            .nmk_requirement(index, &target)
            .map(|node| node.spec_id.clone())
            .unwrap_or_default();
        let created = self.slots[index].data.nmk.ws_owns(&spec_id);
        let handoff = NmkHandoff {
            from: actor.to_owned(),
            text: text.to_owned(),
            at: crate::file_sink::now_ms(),
            created,
        };
        let entry = crate::nmk_digest::handoff_entry(&handoff);
        let state = &mut self.slots[index].data.nmk;
        let waiting = state.handoffs.get(&target).is_some_and(|list| {
            list.iter()
                .any(|old| crate::nmk_digest::handoff_entry(old).hash == entry.hash)
        });
        if waiting || state.was_delivered(&target, entry.hash) {
            return Ok(json!({"node": target, "duplicate": true}));
        }
        state
            .handoffs
            .entry(target.clone())
            .or_default()
            .push(handoff);
        // Handing a node over ends the workspace N's ownership of it (G14=b).
        state.ws_created.remove(&spec_id);
        let running = self.nmk_host_running(index, &target);
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Handoff,
            json!({"agent": actor, "node": target, "running": running, "text": text}),
        );
        if running {
            self.nmk_notify(index, &target, Some(actor), entry);
        }
        self.mark_nmk_topology_dirty(index);
        Ok(json!({"node": target,
            "delivered": if running { "now" } else { "when the user opens that N" }}))
    }

    /// Withdraw the workspace N's handoffs to a node that its N has not received yet (single
    /// controller: the sender; a delivered one is the N's to handle), e.g. the user already
    /// made the change -> {"node":"n-…","withdrawn":2}.
    pub(in crate::workspace::nmk) fn nmk_handoff_withdraw(
        &mut self,
        index: usize,
        actor: &str,
        node: &str,
    ) -> Reply {
        if actor != WORKSPACE_N {
            return Err("handoff is for the workspace N only".into());
        }
        let target = self.nmk_node_target(index, node)?;
        let hashes: Vec<u64> = self.slots[index]
            .data
            .nmk
            .handoffs
            .remove(&target)
            .unwrap_or_default()
            .iter()
            .map(|handoff| crate::nmk_digest::handoff_entry(handoff).hash)
            .collect();
        let withdrawn = hashes.len();
        if withdrawn > 0 {
            nmk_journal::record(
                &self.slots[index].data.path,
                NmkEvent::Handoff,
                json!({"agent": actor, "node": target, "withdrawn": withdrawn}),
            );
            // A queued, not yet delivered copy goes too.
            let path = self.slots[index].data.path.clone();
            if let Some(mailbox) = self
                .nmk_view_mut(&path)
                .and_then(|view| view.mailboxes.get_mut(&target))
            {
                mailbox.remove(&hashes);
            }
            self.mark_workspace_store_dirty();
            self.mark_nmk_topology_dirty(index);
        }
        Ok(json!({"node": target, "withdrawn": withdrawn}))
    }
}
