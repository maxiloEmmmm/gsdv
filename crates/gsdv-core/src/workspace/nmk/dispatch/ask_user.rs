//! `gsdv nmk ask-user`: only Ns talk with the user. An N's question is its own; an M's or K's
//! is relayed to the intent's N, which asks the user in its conversation and answers it, and
//! the answer (or its withdrawal) goes back to the asker as a message.
use super::*;
use crate::nmk_block::BlockedAction;
use crate::nmk_model::NmkRole;

impl WorkspaceRuntime {
    /// Register a question for the user, journal it, hand a relayed one to its N (started when
    /// it is not running) and tell the asker what comes next.
    /// Example: k1 on c1 asks "端口用哪个？" -> d4 answered by n-i-e2e, which reads 「[待你问用户]
    /// d4 来自 k1（c1）：端口用哪个？…」; k1's reply {"decision_id":"d4","next":"已交给 n-i-e2e …"}.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn nmk_ask_user(
        &mut self,
        index: usize,
        actor: &str,
        change: Option<&str>,
        question: &str,
        options: Vec<String>,
        recommend: Option<String>,
        detail: Option<String>,
    ) -> Reply {
        let (id, created) = self.slots[index]
            .data
            .nmk
            .ask_user(actor, change, question, options, recommend, detail)?;
        if !created {
            return Ok(json!({"decision_id": id, "duplicate": true}));
        }
        let decision = &self.slots[index].data.nmk.decisions[&id];
        let answerer = decision.answerer.clone();
        let change_id = decision.change_id.clone();
        crate::nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::AskUser,
            json!({"agent": actor, "decision": id, "question": question,
                "detail": decision.detail.is_some(), "answerer": answerer}),
        );
        self.mark_nmk_topology_dirty(index);
        if answerer == actor {
            return Ok(json!({"decision_id": id,
                "next": format!("已进入用户的待确认。用户在你的对话里回答后照做，再 `answer {id} 结论`。")}));
        }
        // The N reads it now, or from its startup backlog when gsdv starts it for it.
        self.notify_nmk_decision(index, actor, &id);
        let wait = match NmkRole::of(actor) {
            Some(NmkRole::K) => format!("depend {id}"),
            // An M holds its own work: `depend` is a K's.
            _ if change_id.is_empty() => format!("block CHANGE 原因 --wait {id}"),
            _ => format!("block {change_id} 原因 --wait {id}"),
        };
        Ok(json!({"decision_id": id, "answerer": answerer,
            "next": format!("已交给 {answerer} 去问用户；答复会作为消息回到你，要等就 {wait} 后结束本轮")}))
    }

    /// Tell the M or K that asked a relayed question how it was settled (`text`, e.g. "d4
    /// 用户答复：8080"), unless a hold waiting for it already carries the outcome to that agent
    /// ([`Self::nmk_hold_carries`]), so it never arrives twice.
    /// Example: d4 asked by k1 answered, k1 not waiting for it -> k1 reads "d4 用户答复：8080";
    /// k1 `depend d4` -> nothing here, its release note has the answer.
    pub(super) fn nmk_tell_asker(&mut self, index: usize, decision_id: &str, text: String) {
        let Some(decision) = self.slots[index].data.nmk.decisions.get(decision_id) else {
            return;
        };
        if !decision.relayed() {
            return;
        }
        let asker = decision.asked_by().to_owned();
        let from = decision.answerer.clone();
        if self.nmk_hold_carries(index, &asker, decision_id) {
            return;
        }
        self.nmk_notify(index, &asker, Some(&from), MailEntry::new(None, text));
    }

    /// Whether a hold that waits for `decision_id` tells `agent` its outcome when it is
    /// released: the agent's own held work, or (for an M) a K's work on one of its changes.
    /// Example: k1 `depend d4` -> ("k1", "d4") true and ("m1", "d4") true for c1's M m1;
    /// nothing waits for d4 -> false.
    fn nmk_hold_carries(&self, index: usize, agent: &str, decision_id: &str) -> bool {
        let target = WaitTarget::Decision(decision_id.to_owned());
        self.slots[index].data.nmk.changes.values().any(|change| {
            change.blocks.iter().any(|block| {
                block.waits_for.contains(&target)
                    && match &block.action {
                        BlockedAction::Work { agent: held } => {
                            held == agent
                                || (NmkRole::of(held) == Some(NmkRole::K)
                                    && change.manager == agent)
                        }
                        _ => false,
                    }
            })
        })
    }
}
