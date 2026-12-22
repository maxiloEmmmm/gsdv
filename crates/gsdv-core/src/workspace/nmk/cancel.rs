//! `gsdv nmk cancel C REASON` (the main dialogue or an N of the change's NS): the change is
//! closed for good, its branch and commits kept; its pending questions are withdrawn and its M
//! (and the K declared on it) read why on the change ([`crate::nmk_ledger::Ledger::cancel_change`]).
use super::cmd::{Caller, Handled, Out, refuse};
use super::*;
use serde_json::json;

impl WorkspaceRuntime {
    /// Cancel change `change` for `caller`. Example: n1 cancels c22 of its NS with k3 on it and
    /// d5 pending -> "已取消 c22 …"; c22 of another NS -> refused.
    pub(super) fn nmk_cancel(&mut self, caller: &Caller, change: &str, reason: &str) -> Handled {
        let ledger = self.nmk_ledger(caller.index).map_err(refuse)?;
        let ns = &ledger
            .changes
            .get(change)
            .ok_or_else(|| refuse(format!("no change {change}")))?
            .ns;
        if *ns != caller.ns {
            return Err(refuse(format!(
                "{change} belongs to NS {ns}; only its NS's main dialogue or N cancel it"
            )));
        }
        let node = ledger.changes[change].node.clone();
        let unticked = self
            .nmk_spec_node(caller.index, &node)
            .is_some_and(|step| !step.completed);
        let at = crate::file_sink::now_ms();
        let done = self
            .nmk_ledger_mut(caller.index)
            .map_err(refuse)?
            .cancel_change(change, &caller.agent, reason.trim(), at)
            .map_err(|error| refuse(error.to_string()))?;
        let mut text = format!(
            "已取消 {change}：分支和提交保留，step 不勾选，文档不变；{} 已收到信",
            done.m
        );
        if !done.withdrawn.is_empty() {
            text.push_str(&format!("；撤回了它的问题 {}", done.withdrawn.join("、")));
        }
        text.push_str("。要换个做法，改文档，M 会收到文档变更。");
        if unticked {
            text.push_str(&format!(
                "\n{node} 还没勾选，文档里没勾的都要做，它会再派出去。确实不做，现在就改文档：`gsdv nmk spec drop {node}`，或改写它。"
            ));
        }
        Ok(Out {
            text,
            json: json!({"change": change, "m": done.m, "k": done.k,
                "withdrawn": done.withdrawn, "mail": done.seq}),
        })
    }
}
