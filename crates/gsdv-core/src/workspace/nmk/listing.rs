//! Taking a row off tab N of an NS and putting it back, by the menu of the row or by `unlist` /
//! `relist` in a dialogue. What the ledger keeps is in [`crate::nmk_ledger::Ledger::unlist`]; here
//! its N stop, as when parked: put back, they go on in the same conversation.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{AgentRole, at_or_below};
use serde_json::json;

impl WorkspaceRuntime {
    /// Take `key` (a spec node with what is under it, or an N without a document) off the lists of
    /// NS `ns`, or (`on`) put it back; returns its name. The N of it that run are stopped, `by`
    /// excepted: that one is answering right now and is parked later like any other. Example: ("main",
    /// "shop#p1/t1", false, None) with n3 of it running -> "导出", n3 stopped; with c4 open on its step
    /// -> Err naming c4, nothing changed.
    pub(super) fn nmk_set_listed(
        &mut self,
        index: usize,
        ns: &str,
        key: &str,
        on: bool,
        by: Option<&str>,
    ) -> Result<String, String> {
        let (ledger, docs) = self.nmk_ledger_and_docs(index)?;
        let document = docs.iter().find(|doc| doc.spec_id == key);
        let name = match (document, ledger.agents.get(key)) {
            (Some(doc), _) => doc.title().to_owned(),
            (None, Some(_)) => format!("{key} · {}", ledger.label_of(key)),
            (None, None) => key.to_owned(),
        };
        let done = match on {
            true => ledger.relist(key, ns),
            false => ledger.unlist(key, ns, docs),
        };
        done.map_err(|error| format!("「{name}」{error}"))?;
        let stop: Vec<String> = ledger
            .agents
            .iter()
            .filter(|(id, agent)| {
                let gone = |node: &String| at_or_below(node, key);
                !on && agent.role == AgentRole::N
                    && agent.ns == ns
                    && by != Some(id.as_str())
                    && (*id == key || agent.node.as_ref().is_some_and(gone))
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in stop {
            self.nmk_stop_process(index, &id, "taken off the list");
        }
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Listed,
            json!({"ns": ns, "node": key, "listed": on, "by": by.unwrap_or("user")}),
        );
        self.mark_render_dirty();
        Ok(name)
    }
}
