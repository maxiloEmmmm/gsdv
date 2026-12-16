//! `gsdv nmk handoff NODE TEXT`: the workspace N hands a node to that node's N (2.12), and the
//! N that created a node (a task N's new step, O-65) hands it over before it is handed over or
//! submitted on. The note is an item awaiting the user in that N
//! ([`crate::nmk_replies::awaiting_user`]): delivered once (at once when the N runs, else in
//! the first digest of a prepare start or of the user's open), it stays in the ledger, the
//! reply list and the tree's 「交接」 mark until the user's `done` there settles it
//! ([`WorkspaceRuntime::nmk_handoffs_settled`]).
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_model::{NmkHandoff, WORKSPACE_N};

/// Why a handoff is refused to an N that may not send it (O-65).
const HANDOFF_SENDERS: &str = "handoff is for the workspace N, and for the N that created the node until it is handed over or a change is submitted on it; to ask another N to change its document use `request`";

impl WorkspaceRuntime {
    /// Record and deliver one handoff, e.g. n-ws `handoff zettos-task#a1b2/c3d4 '背景…'` ->
    /// {"node":"n-…-c3d4","path":"zettos-task / upload / retry","delivered":"now"}; the gy4g task N handing its new step 085292 ->
    /// the same; the same note twice -> {"duplicate":true}.
    pub(in crate::workspace::nmk) fn nmk_handoff(
        &mut self,
        index: usize,
        actor: &str,
        node: &str,
        text: &str,
    ) -> Reply {
        let text = text.trim();
        let target = self.nmk_handoff_target(index, actor, node, text, &[])?;
        // The node's graph ID and readable path, so the workspace N can name it to the user,
        // e.g. ("webapp#k7p2/m4q9", "webapp / 协同改造 / …").
        let (spec_id, path) = self
            .nmk_requirement(index, &target)
            .map(|node| (node.spec_id.clone(), node.path.clone()))
            .unwrap_or_default();
        let created = self.slots[index].data.nmk.creator(&spec_id) == Some(actor);
        let handoff = NmkHandoff {
            id: crate::nmk_model::handoff_id(),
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
        // Handing a node over ends its creator's ownership of it (G14=b, O-65).
        state.created.remove(&spec_id);
        let running = self.nmk_host_running(index, &target);
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Handoff,
            json!({"agent": actor, "node": target, "running": running, "text": text}),
        );
        // A running N reads it now; one not running is started to prepare from its backlog.
        self.nmk_notify(index, &target, Some(actor), entry);
        self.mark_nmk_topology_dirty(index);
        Ok(json!({"node": target, "path": path,
            "delivered": if running { "now" } else { "when gsdv prepares that N or the user opens it" }}))
    }

    /// The N a handoff of `actor` goes to, with the command's checks: a note, a node with its
    /// own N other than the sender, and a sender that may hand it over (the workspace N, or
    /// the N that created it and still owns it). Also the check of an unattended N's handoff
    /// draft, which may name a node its own queued drafts will create (`planned`: created by
    /// it, so it may hand it over). Example: n-ws, "zettos-task#a1b2/c3d4" -> Ok("n-…-c3d4"); a
    /// task N naming a step it did not create -> Err; n-ws naming the step its add-step draft
    /// creates -> Ok(that step's future N ID).
    pub(in crate::workspace::nmk) fn nmk_handoff_target(
        &self,
        index: usize,
        actor: &str,
        node: &str,
        text: &str,
        planned: &[crate::nmk_model::NmkRequirement],
    ) -> Result<String, String> {
        if text.trim().is_empty() {
            return Err("handoff needs the note for the next N".into());
        }
        if let Some(mine) = crate::nmk_draft::planned_named(planned, node) {
            return Ok(mine.id.clone());
        }
        let target = self.nmk_node_target(index, node)?;
        if target == WORKSPACE_N {
            return Err("hand a node over to its own N, not to the workspace N".into());
        }
        if target == actor {
            return Err("hand a node over to its own N, not to yourself".into());
        }
        let spec_id = self
            .nmk_requirement(index, &target)
            .map(|node| node.spec_id.clone())
            .unwrap_or_default();
        // The workspace N hands over any node; another N only one it created and still owns.
        if actor != WORKSPACE_N && self.slots[index].data.nmk.creator(&spec_id) != Some(actor) {
            return Err(HANDOFF_SENDERS.into());
        }
        Ok(target)
    }

    /// Withdraw the caller's own handoffs to a node that its N has not received yet (single
    /// controller: the sender; a delivered one is the N's and its user's to handle), e.g. the
    /// user already made the change -> {"node":"n-…","withdrawn":2}.
    pub(in crate::workspace::nmk) fn nmk_handoff_withdraw(
        &mut self,
        index: usize,
        actor: &str,
        node: &str,
    ) -> Reply {
        let target = self.nmk_node_target(index, node)?;
        let state = &mut self.slots[index].data.nmk;
        let list = state.handoffs.remove(&target).unwrap_or_default();
        let (mine, others): (Vec<_>, Vec<_>) = list.into_iter().partition(|handoff| {
            handoff.from == actor
                && !state.was_delivered(&target, crate::nmk_digest::handoff_entry(handoff).hash)
        });
        if !others.is_empty() {
            state.handoffs.insert(target.clone(), others);
        }
        if mine.is_empty() && actor != WORKSPACE_N {
            return Err(format!("you have no undelivered handoff to {target}"));
        }
        let hashes: Vec<u64> = mine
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

    /// The user's `done` in N `actor` settles the handoffs to it that were listed at the Enter
    /// (`ids`): they leave the ledger, the reply list and the tree's mark; one line each for
    /// the `done` receipt. Example: [7313] -> ["已确认 交接 导出按钮：背景…"].
    pub(in crate::workspace::nmk) fn nmk_handoffs_settled(
        &mut self,
        index: usize,
        actor: &str,
        ids: &[u64],
    ) -> Vec<String> {
        let state = &self.slots[index].data.nmk;
        let nodes = self.nmk_requirements(index);
        let lines: Vec<String> = state
            .handoffs
            .get(actor)
            .into_iter()
            .flatten()
            .filter(|handoff| ids.contains(&handoff.id))
            .map(|handoff| {
                let item = crate::nmk_replies::AwaitingItem::Handoff(actor, handoff);
                let line = item.description(crate::data::AppLanguage::Chinese, state, nodes);
                format!("已确认 {line}")
            })
            .collect();
        if lines.is_empty() {
            return lines;
        }
        let state = &mut self.slots[index].data.nmk;
        if let Some(list) = state.handoffs.get_mut(actor) {
            list.retain(|handoff| !ids.contains(&handoff.id));
            if list.is_empty() {
                state.handoffs.remove(actor);
            }
        }
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Handoff,
            json!({"agent": actor, "node": actor, "settled": lines.len()}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        lines
    }
}
