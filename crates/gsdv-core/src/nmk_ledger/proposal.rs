//! A Main's proposals (new NS, new N, new M, bind, unbind) and stop confirmations: pending questions
//! that take effect only when the user confirms them as the NS's focus.
use super::{AgentRole, Asker, Binding, Ledger, LedgerError, QKind, QState, QuestionDraft};
use super::{main_agent_id, require_text};
use serde::{Deserialize, Serialize};

/// What a confirmed proposal does, e.g. Bind {n1, m2}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Proposal {
    /// Create an NS (with its Main conversation); proposed by NS Main's Main.
    NewNs {
        /// Its ID and name, e.g. "search".
        id: String,
    },
    /// Create an N in the NS.
    NewN {
        /// Its name, e.g. "ui-entry".
        label: String,
    },
    /// Create an M in the NS.
    NewM {
        /// Its name, e.g. "billing".
        label: String,
    },
    /// Bind an N to an M of the NS.
    Bind {
        /// The N, e.g. "n1".
        n: String,
        /// The M, e.g. "m2".
        m: String,
    },
    /// Remove an N–M binding.
    Unbind {
        /// The N, e.g. "n1".
        n: String,
        /// The M, e.g. "m1".
        m: String,
    },
}

impl Ledger {
    /// Check a proposal against the NS as it is now, e.g. Bind {n1, m3} with m3 of another NS
    /// -> Err(CrossNs); Unbind of no binding -> Err(NotBound).
    fn check_proposal(&self, ns: &str, proposal: &Proposal) -> Result<(), LedgerError> {
        match proposal {
            Proposal::NewNs { id } => self.check_new_ns(id),
            Proposal::NewN { label } | Proposal::NewM { label } => require_text(label),
            Proposal::Bind { n, m } => {
                self.check_pair(n, m)?;
                if self.agents.get(n.as_str()).is_some_and(|a| a.ns != ns) {
                    return Err(LedgerError::CrossNs {
                        n: n.clone(),
                        m: m.clone(),
                    });
                }
                Ok(())
            }
            Proposal::Unbind { n, m } => {
                let binding = Binding {
                    n: n.clone(),
                    m: m.clone(),
                };
                if !self.bindings.contains(&binding) {
                    return Err(LedgerError::NotBound {
                        n: n.clone(),
                        m: m.clone(),
                    });
                }
                Ok(())
            }
        }
    }

    /// NS `ns`'s Main proposes a change of its NS; it waits for the user. Example: ("main",
    /// NewM {billing}, "支付单独一个 M") -> "d3" pending, nothing created yet.
    pub fn propose(
        &mut self,
        ns: &str,
        proposal: Proposal,
        text: &str,
        at: u64,
    ) -> Result<String, LedgerError> {
        if !self.ns.contains_key(ns) {
            return Err(LedgerError::UnknownNs(ns.to_owned()));
        }
        self.check_proposal(ns, &proposal)?;
        let asker = Asker::Main {
            id: main_agent_id(ns),
        };
        let mut draft = QuestionDraft::ask(asker, None, text);
        draft.kind = QKind::Proposal { proposal };
        self.ask(draft, at)
    }

    /// Ask the user to confirm stopping an M that still has open changes. Example: ("m1",
    /// "c34 还在开发") -> "d4" in m1's NS, asked by its Main.
    pub fn ask_stop_m(&mut self, m: &str, text: &str, at: u64) -> Result<String, LedgerError> {
        let ns = self.agent_as(m, AgentRole::M)?.ns.clone();
        let asker = Asker::Main {
            id: main_agent_id(&ns),
        };
        let mut draft = QuestionDraft::ask(asker, None, text);
        draft.kind = QKind::ConfirmStopM { m: m.to_owned() };
        self.ask(draft, at)
    }

    /// The user confirms NS `ns`'s focus: the proposal takes effect (checked again) or the M
    /// is marked stopped by its Main. Returns the new agent's ID for NewN / NewM, the new NS's
    /// ID for NewNs. Example: ("main", "d3") for NewM {billing} -> Ok(Some("m2")); NewNs
    /// {search} -> Ok(Some("search")); a plain question ->
    /// Err(NotProposal); a failing check -> the error and d3 stays pending.
    pub fn confirm(&mut self, ns: &str, id: &str, at: u64) -> Result<Option<String>, LedgerError> {
        let kind = self.check_focus(ns, id)?.kind.clone();
        let created = match kind {
            QKind::Proposal { proposal } => {
                self.check_proposal(ns, &proposal)?;
                match proposal {
                    Proposal::NewNs { id } => {
                        self.add_ns(&id, &id)?;
                        Some(id)
                    }
                    Proposal::NewN { label } => Some(self.add_agent(ns, AgentRole::N, &label)?),
                    Proposal::NewM { label } => Some(self.add_agent(ns, AgentRole::M, &label)?),
                    Proposal::Bind { n, m } => {
                        self.bind(&n, &m)?;
                        None
                    }
                    Proposal::Unbind { n, m } => {
                        self.unbind(&n, &m)?;
                        None
                    }
                }
            }
            QKind::ConfirmStopM { m } => {
                self.set_stopped_by_main(&m, true)?;
                None
            }
            QKind::Ask | QKind::Route { .. } => {
                return Err(LedgerError::NotProposal(id.to_owned()));
            }
            QKind::Gate => return Err(LedgerError::GateOpen(id.to_owned())),
        };
        self.close_question(id, QState::Confirmed { at });
        Ok(created)
    }

    /// The user rejects NS `ns`'s focus; nothing takes effect. Example: ("main", "d3", "先不拆")
    /// -> d3 closed, no M created; a plain question -> Err(NotProposal).
    pub fn reject(&mut self, ns: &str, id: &str, reason: &str, at: u64) -> Result<(), LedgerError> {
        require_text(reason)?;
        let question = self.check_focus(ns, id)?;
        if question.kind == QKind::Gate {
            return Err(LedgerError::GateOpen(id.to_owned()));
        }
        if !matches!(
            question.kind,
            QKind::Proposal { .. } | QKind::ConfirmStopM { .. }
        ) {
            return Err(LedgerError::NotProposal(id.to_owned()));
        }
        self.close_question(
            id,
            QState::Rejected {
                reason: reason.to_owned(),
                at,
            },
        );
        Ok(())
    }
}
