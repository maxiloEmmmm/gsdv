//! N–M bindings and document ownership: the two records that decide which M a document
//! change or a request goes to ([`super::routing`]).
use super::{AgentRole, Ledger, LedgerError, QState};
use serde::{Deserialize, Serialize};

/// One N–M binding, e.g. {n: "n1", m: "m1"}: n1's documents default to m1.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Binding {
    /// The N, e.g. "n1".
    pub n: String,
    /// The M, e.g. "m1".
    pub m: String,
}

impl Ledger {
    /// Check that `n` is an N and `m` an M of the same NS, e.g. ("n1", "m1") in main -> Ok;
    /// ("n1", "m3") of another NS -> Err(CrossNs).
    pub(super) fn check_pair(&self, n: &str, m: &str) -> Result<(), LedgerError> {
        let n_ns = &self.agent_as(n, AgentRole::N)?.ns;
        let m_ns = &self.agent_as(m, AgentRole::M)?.ns;
        if n_ns != m_ns {
            return Err(LedgerError::CrossNs {
                n: n.to_owned(),
                m: m.to_owned(),
            });
        }
        Ok(())
    }

    /// Bind an N to an M of its NS; binding twice is a no-op. Example: ("n1", "m1") -> n1 -> m1.
    pub fn bind(&mut self, n: &str, m: &str) -> Result<(), LedgerError> {
        self.check_pair(n, m)?;
        self.bindings.insert(Binding {
            n: n.to_owned(),
            m: m.to_owned(),
        });
        Ok(())
    }

    /// Remove a binding, e.g. ("n1", "m1") -> gone; an absent one -> Err(NotBound).
    pub fn unbind(&mut self, n: &str, m: &str) -> Result<(), LedgerError> {
        let binding = Binding {
            n: n.to_owned(),
            m: m.to_owned(),
        };
        if !self.bindings.remove(&binding) {
            return Err(LedgerError::NotBound {
                n: n.to_owned(),
                m: m.to_owned(),
            });
        }
        Ok(())
    }

    /// The M an N is bound to, in ID order: its bindings, and for the N of a document the M of its
    /// NS that owns the document. Example: "n1" bound to m1 and m2 -> ["m1", "m2"]; "n3" of
    /// shop#p1/t1, which m2 owns -> ["m2"].
    pub fn bound_ms(&self, n: &str) -> Vec<&str> {
        let mut ms: Vec<&str> = self
            .bindings
            .iter()
            .filter(|binding| binding.n == n)
            .map(|binding| binding.m.as_str())
            .collect();
        let agent = self.agents.get(n);
        ms.extend(
            agent
                .and_then(|agent| self.owner_of(agent.node.as_deref()?))
                .filter(|m| self.agents.get(*m).map(|m| &m.ns) == agent.map(|n| &n.ns)),
        );
        ms.sort_by_key(|m| super::serial_of(m));
        ms.dedup();
        ms
    }

    /// Give a spec node and the nodes under it to an M, the one way a node gets its M: the pending
    /// "which M" items on them are answered with it, and which NS wrote the documents no longer
    /// matters. It is listed again. Returns the items it answered. Example: ("shop#p1", "m2") with d7 pending on
    /// shop#p1/t1 -> its steps' document changes go to m2, ["d7"].
    pub fn assign(&mut self, node: &str, m: &str, at: u64) -> Result<Vec<String>, LedgerError> {
        super::require_text(node)?;
        self.agent_as(m, AgentRole::M)?;
        self.doc_owner.insert(node.to_owned(), m.to_owned());
        for (_, seen) in self
            .doc_seen
            .iter_mut()
            .filter(|(id, _)| super::at_or_below(id, node))
        {
            seen.ns = None;
        }
        let answered: Vec<String> = self
            .which_m_items()
            .filter(|(_, asked)| super::at_or_below(asked, node))
            .map(|(id, _)| id.to_owned())
            .collect();
        for id in &answered {
            let answer = m.to_owned();
            self.close_question(id, QState::Answered { answer, at });
        }
        self.list_again(node, true, None);
        Ok(answered)
    }

    /// The M owning a node: its own assignment, else its nearest assigned ancestor (node IDs
    /// nest by '/', a project under its repository by '#'). Example: {"shop#p1/t1": m2} and
    /// "shop#p1/t1/a1b2c3" -> Some("m2"); {"shop": m1} and "shop#p1" -> Some("m1").
    pub fn owner_of(&self, node: &str) -> Option<&str> {
        self.owner_entry(node).map(|(_, m)| m)
    }

    /// Where a node's owner is assigned: (assigned node, M), the node's own assignment or its
    /// nearest assigned ancestor's ([`Ledger::owner_of`]). Example: {"shop#p1": m2} and
    /// "shop#p1/t1" -> Some(("shop#p1", "m2")); nothing assigned above it -> None. An M that went
    /// with its NS owns nothing until that comes back.
    pub fn owner_entry(&self, node: &str) -> Option<(&str, &str)> {
        let mut key = node;
        loop {
            if let Some((assigned, m)) = self.doc_owner.get_key_value(key)
                && self.agents.contains_key(m)
            {
                return Some((assigned, m));
            }
            key = &key[..key.rfind('/').or_else(|| key.rfind('#'))?];
        }
    }
}
