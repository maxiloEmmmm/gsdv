//! The user creates, renames or removes an NS, or renames an agent: by a right click in a front end or
//! by `ns|n|m new|rename` and `ns remove` in a main dialogue. What it means is the ledger's
//! (`nmk_ledger/{ns,name,removed_ns}.rs`); here the processes and the center follow it.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{NewNs, main_agent_id};
use crate::nmk_view::{Center, Named};
use serde_json::json;

impl WorkspaceRuntime {
    /// Create an NS with the name `label` and, if it is free, the ID `id`; one removed before under
    /// that name or ID is back instead. `by` is who did it. Example: ("search", "", "user") -> NS
    /// "search" called so, with c-search.
    pub(super) fn nmk_new_ns(
        &mut self,
        index: usize,
        (id, label): (&str, &str),
        by: &str,
    ) -> Result<NewNs, String> {
        let id = id.trim();
        let label = if label.trim().is_empty() { id } else { label };
        let at = crate::file_sink::now_ms();
        let new = self
            .nmk_ledger_mut(index)?
            .add_ns(id, label, at)
            .map_err(|error| error.to_string())?;
        self.nmk_note_ns(index, json!({"ns": new.id, "created": !new.back, "by": by}));
        Ok(new)
    }

    /// Call `of` `name`; returns the name as kept. Only the name changes: nothing restarts, and who
    /// runs reads the new one with its next command. Example: (Agent("m1"), " billing ", "user") ->
    /// "billing" on m1's row at once; n3 of a document -> Err.
    pub(super) fn nmk_rename(
        &mut self,
        index: usize,
        of: &Named,
        name: &str,
        by: &str,
    ) -> Result<String, String> {
        let ledger = self.nmk_ledger_mut(index)?;
        let name = match of {
            Named::Ns(ns) => ledger.rename_ns(ns, name),
            Named::Agent(id) => ledger.rename_agent(id, name),
        };
        let name = name.map_err(|error| error.to_string())?;
        let (Named::Ns(id) | Named::Agent(id)) = of;
        self.nmk_note_ns(index, json!({"renamed": id, "name": name, "by": by}));
        Ok(name)
    }

    /// Remove NS `ns`: its agents stop, and a center that showed one of them, or nothing while the NS
    /// was the chosen one, shows the main dialogue of the oldest NS left. Refused, nothing changed, while something stands in the way
    /// ([`crate::nmk_ledger::Ledger::keeps_ns`]) or the documents are not read yet. Returns its name.
    /// Example: ("main", "user") next to ops -> "Main"; c-main and m1 end, c-ops shows.
    pub(super) fn nmk_remove_ns(
        &mut self,
        index: usize,
        ns: &str,
        by: &str,
    ) -> Result<String, String> {
        let loaded = |view: &WorkspaceNodes| view.facts.loaded;
        if !self.slots[index].nmk.as_ref().is_some_and(loaded) {
            return Err("文档还没读完，等一下再移除".to_owned());
        }
        let at = crate::file_sink::now_ms();
        let slot = &self.slots[index];
        let chosen = slot.data.nmk_settings.place.ns == ns;
        let center = slot.nmk.as_ref().map(|view| view.center.clone());
        let (ledger, docs) = self.nmk_ledger_and_docs(index)?;
        let name = ledger.ns_label(ns).to_owned();
        let agents = ledger
            .remove_ns(ns, docs, at)
            .map_err(|why| format!("「{name}」不能移除：{why}"))?;
        let next = main_agent_id(ledger.oldest_ns());
        self.nmk_drop_starts_of(index, &agents);
        for id in &agents {
            self.nmk_stop_process(index, id, "its NS was removed");
        }
        let left = match center.unwrap_or_default() {
            Center::Agent(id) => agents.contains(&id),
            Center::Empty => chosen,
            Center::Doc(_) | Center::Revision(_) | Center::Overview => false,
        };
        if left {
            self.nmk_show(index, Center::Agent(next));
        }
        self.nmk_note_ns(
            index,
            json!({"removed": ns, "name": name, "agents": agents, "by": by}),
        );
        Ok(name)
    }

    /// The journal's row of one of these, and the views follow. Example: {"renamed": "m1", …}.
    fn nmk_note_ns(&mut self, index: usize, fields: serde_json::Value) {
        nmk_journal::record(&self.slots[index].data.path, NmkEvent::Ns, fields);
        self.mark_render_dirty();
    }
}
