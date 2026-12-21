//! NS: the logical areas of a workspace, each with one Main conversation. The default NS
//! "main" (label Main) always exists.
use super::{Agent, AgentRole, Ledger, LedgerError, QState};
use serde::{Deserialize, Serialize};

/// ID of the default NS, which always exists, e.g. its Main conversation is "c-main".
pub const MAIN_NS: &str = "main";
/// Label of the default NS.
pub const MAIN_NS_LABEL: &str = "Main";

/// One NS, keyed by its ID in [`Ledger::ns`], e.g. "download" -> {label: "download"}.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ns {
    /// User-visible name, e.g. "Main".
    pub label: String,
    /// The question the user clicked last in this NS, the only one its Main may answer, e.g.
    /// Some("d155"). Written only by `question.rs` (focus, answer, withdraw).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
}

/// The Main conversation agent of an NS, e.g. "main" -> "c-main", "search" -> "c-search".
pub fn main_agent_id(ns: &str) -> String {
    format!("c-{ns}")
}

/// Whether an NS ID is usable in branch names, e.g. "dark-mode" -> true, "Dark Mode" -> false.
fn valid_ns_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Ledger {
    /// Make sure the default NS and every NS's Main conversation exist; run after every load.
    /// Example: a ledger.json without "main" -> "main" (Main) and "c-main" added.
    pub fn ensure_main(&mut self) {
        self.ns.entry(MAIN_NS.to_owned()).or_insert_with(|| Ns {
            label: MAIN_NS_LABEL.to_owned(),
            focus: None,
        });
        for (id, ns) in &self.ns {
            self.agents
                .entry(main_agent_id(id))
                .or_insert_with(|| Agent::new(id, AgentRole::Main, &ns.label));
        }
    }

    /// Check that `id` names a new NS, e.g. "search" -> Ok; "main" -> Err(NsExists); "Bad
    /// Name" -> Err(BadNsId).
    pub(super) fn check_new_ns(&self, id: &str) -> Result<(), LedgerError> {
        if !valid_ns_id(id) {
            return Err(LedgerError::BadNsId(id.to_owned()));
        }
        if self.ns.contains_key(id) {
            return Err(LedgerError::NsExists(id.to_owned()));
        }
        Ok(())
    }

    /// Create an NS and its Main conversation. Example: ("search", "Search") -> NS "search",
    /// agent "c-search"; an existing ID -> Err(NsExists).
    pub fn add_ns(&mut self, id: &str, label: &str) -> Result<(), LedgerError> {
        self.check_new_ns(id)?;
        super::require_text(label)?;
        self.ns.insert(
            id.to_owned(),
            Ns {
                label: label.to_owned(),
                focus: None,
            },
        );
        self.agents
            .insert(main_agent_id(id), Agent::new(id, AgentRole::Main, label));
        Ok(())
    }

    /// Rename an NS, e.g. ("search", "Find") -> label "Find"; the Main NS may be renamed too.
    pub fn rename_ns(&mut self, id: &str, label: &str) -> Result<(), LedgerError> {
        super::require_text(label)?;
        let ns = self
            .ns
            .get_mut(id)
            .ok_or_else(|| LedgerError::UnknownNs(id.to_owned()))?;
        ns.label = label.to_owned();
        Ok(())
    }

    /// Remove an empty NS and its Main conversation. Example: "search" with no N, M, open
    /// change or pending question -> removed; "main" -> Err(MainNsFixed).
    pub fn remove_ns(&mut self, id: &str) -> Result<(), LedgerError> {
        if id == MAIN_NS {
            return Err(LedgerError::MainNsFixed);
        }
        if !self.ns.contains_key(id) {
            return Err(LedgerError::UnknownNs(id.to_owned()));
        }
        let has_agents = self
            .agents
            .values()
            .any(|agent| agent.ns == id && agent.role != AgentRole::Main);
        let has_changes = self
            .changes
            .values()
            .any(|change| change.ns == id && change.is_open());
        let has_questions = self
            .questions
            .values()
            .any(|question| question.ns == id && question.state == QState::Pending);
        if has_agents || has_changes || has_questions {
            return Err(LedgerError::NsNotEmpty(id.to_owned()));
        }
        self.ns.remove(id);
        self.agents.remove(&main_agent_id(id));
        Ok(())
    }
}
