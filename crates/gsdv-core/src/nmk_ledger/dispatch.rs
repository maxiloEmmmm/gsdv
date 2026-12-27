//! Who dispatched a document's work: the N or main dialogue the user agreed it with and that sent it to
//! an M, the latest one when several did. The questions about the work go back to it
//! ([`Ledger::answerer`]). An `activate` or `assign` dispatches a document with everything under it;
//! a spec write to an active document dispatches that document alone. What the user does in a menu or
//! by a direct commit, and what gsdv writes itself, dispatches nothing.
use super::{AgentRole, Ledger, at_or_below, doc_parent};
use crate::nmk_model::NmkRequirement;
use serde::{Deserialize, Serialize};

/// One dispatch, e.g. {by: "n9", at: 1798346102441}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dispatch {
    /// The N or main dialogue, e.g. "n9".
    pub by: String,
    /// Unix milliseconds.
    pub at: u64,
}

/// The latest dispatches of one document, e.g. a task n9 activated and n1 wrote to since ->
/// {all: n9, own: n1}.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dispatched {
    /// Of it with everything under it (`activate`, `assign`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub all: Option<Dispatch>,
    /// Of it alone (a spec write).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own: Option<Dispatch>,
}

/// How far a dispatch reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The document and everything under it, also what comes later.
    All,
    /// The document alone.
    Own,
}

impl Ledger {
    /// Agent `by` dispatched `node` at `at`, the one writer of [`Ledger::dispatched`]. Anyone but an
    /// N or a main dialogue dispatches nothing. Example: ("shop#p1/t1", "n9", All) -> n9 for the task and
    /// its steps, whoever had one of them before; ("shop#p1/t1/a1", "n1", Own) later -> n1 for a1;
    /// by "git" -> nothing.
    pub fn dispatch(&mut self, node: &str, by: &str, reach: Reach, at: u64) {
        let talks = |role| matches!(role, AgentRole::N | AgentRole::Main);
        if !self.agents.get(by).is_some_and(|agent| talks(agent.role)) {
            return;
        }
        let by = by.to_owned();
        if reach == Reach::All {
            self.dispatched.retain(|id, _| !at_or_below(id, node));
        }
        let one = self.dispatched.entry(node.to_owned()).or_default();
        match reach {
            Reach::All => one.all = Some(Dispatch { by, at }),
            Reach::Own => one.own = Some(Dispatch { by, at }),
        }
    }

    /// Who dispatched `node` last: itself, or everything under a document above it. An agent that is
    /// gone, or whose document is gone from `docs` (None: not loaded), does not count. Example: n9 the
    /// task, then n1 its step a1 -> "n1" for a1, "n9" for a2 and the task.
    pub fn dispatcher(&self, node: &str, docs: Option<&[NmkRequirement]>) -> Option<&str> {
        let mut last: Option<&Dispatch> = None;
        let mut at = Some(node);
        while let Some(id) = at {
            if let Some(one) = self.dispatched.get(id) {
                let own = one.own.as_ref().filter(|_| id == node);
                for each in own.into_iter().chain(&one.all) {
                    let later = last.is_none_or(|last| each.at > last.at);
                    if later && self.still_there(&each.by, docs) {
                        last = Some(each);
                    }
                }
            }
            at = doc_parent(id);
        }
        last.map(|one| one.by.as_str())
    }

    /// Whether agent `id` can still talk: it exists, and so does the document it is the N of.
    /// Example: n9 of shop, shop in `docs` -> true; n9 removed -> false.
    pub(super) fn still_there(&self, id: &str, docs: Option<&[NmkRequirement]>) -> bool {
        let listed = |id: &str| docs.is_none_or(|docs| docs.iter().any(|doc| doc.spec_id == id));
        let agent = self.agents.get(id);
        agent.is_some_and(|agent| agent.node.as_deref().is_none_or(listed))
    }
}
