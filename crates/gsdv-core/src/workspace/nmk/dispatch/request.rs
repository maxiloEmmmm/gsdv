//! `gsdv nmk request NODE TEXT`: an N whose step needs a change in a document it does not own
//! (usually the project or task contract above it) asks that document's N instead of writing
//! it (O-14, single owner). The request is a decision of the owner N, delivered at once or in
//! its first digest once opened; the owner settles it with the user, edits and `notify`s, then
//! `answer`s, and the answer goes back to the requester (also when it was offline).
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_model::{NmkRole, WORKSPACE_N};
use serde_json::json;

impl<D: Default> WorkspaceRuntime<D> {
    /// Record and deliver a document change request, e.g. the N of step mbliyd
    /// `request orbit-api#cmyr '契约的接口表加 DELETE /api/favorites/{id}'` -> d21 for the project
    /// N; the same request twice -> {"duplicate": true}.
    pub(in crate::workspace::nmk) fn nmk_request(
        &mut self,
        index: usize,
        actor: &str,
        node: &str,
        text: &str,
    ) -> Reply {
        if NmkRole::of(actor) != Some(NmkRole::N) || actor == WORKSPACE_N {
            return Err("only a node's N may request a change to another document".into());
        }
        let target = self.nmk_node_target(index, node)?;
        if target == actor {
            return Err("this is your own node: change it with `spec edit`".into());
        }
        if target == WORKSPACE_N {
            return Err(
                "the workspace N has no document: name the node whose document should change"
                    .into(),
            );
        }
        let (id, created) = self.slots[index].data.nmk.request(actor, &target, text)?;
        if !created {
            return Ok(json!({"decision_id": id, "source_n": target, "duplicate": true}));
        }
        let running = self.nmk_host_running(index, &target);
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Request,
            json!({"agent": actor, "node": target, "decision": id, "running": running,
                "text": text.trim()}),
        );
        let mut reply = self.notify_nmk_decision(index, actor, &id);
        reply["running"] = json!(running);
        reply["next"] = json!(
            "已作为对方 N 的待确认项；对方和用户确认、改好文档后答复会回到你这里。结束本轮，不要自己改它的文档。"
        );
        Ok(reply)
    }
}
