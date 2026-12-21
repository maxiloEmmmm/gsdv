//! Agents gsdv runs as processes: each NS's Main conversation, N and M. K are not agents here;
//! an M declares them ([`super::declaration`]).
use super::{Ledger, LedgerError, QState};
use crate::agent::AgentKind;
use crate::nmk_model::NmkAgentConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Role of an agent process, e.g. "n3" -> N.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRole {
    /// The NS's Main conversation: overall scheduling, proposals, the user's pending items.
    Main,
    /// Talks with the user about documents; submits requirements to its bound M.
    N,
    /// Assigns requirements and runs its K as subagents.
    M,
}

impl AgentRole {
    /// Every role in settings-table order: Main, N, M.
    pub const ALL: [Self; 3] = [Self::Main, Self::N, Self::M];

    /// Position in [`Self::ALL`] and in per-role settings arrays, e.g. N -> 1.
    pub fn index(self) -> usize {
        self as usize
    }

    /// Value of `GSDV_NMK_ROLE` and of `help ROLE`, e.g. Main -> "c", M -> "m".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Main => "c",
            Self::N => "n",
            Self::M => "m",
        }
    }

    /// This role's rules from the gsdv-wf-view skill, e.g. Main -> c.md.
    pub fn rules(self) -> &'static str {
        match self {
            Self::Main => include_str!("../../../../assets/skills/gsdv-wf-view/c.md"),
            Self::N => include_str!("../../../../assets/skills/gsdv-wf-view/n.md"),
            Self::M => include_str!("../../../../assets/skills/gsdv-wf-view/m.md"),
        }
    }

    /// Short label for replies, e.g. M -> "M", Main -> "Main".
    pub fn title(self) -> &'static str {
        match self {
            Self::Main => "Main",
            Self::N => "N",
            Self::M => "M",
        }
    }
}

/// One agent, keyed by its ID in [`Ledger::agents`], e.g. "m1" -> {ns: main, role: M}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    /// Its NS, e.g. "main".
    pub ns: String,
    /// Its role, e.g. M.
    pub role: AgentRole,
    /// User-visible name, e.g. "ui-entry".
    pub label: String,
    /// CLI the user chose for it; None uses the workspace default, e.g. Some(Codex).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<AgentKind>,
    /// Session per CLI, e.g. Codex -> "0199…" (resumed when the process comes back).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sessions: BTreeMap<AgentKind, String>,
    /// Model provider each session was created on ("" = CLI default), e.g. Codex -> "frank".
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub session_providers: BTreeMap<AgentKind, String>,
    /// Launch settings (models, providers, explicit stop).
    #[serde(default)]
    pub config: NmkAgentConfig,
    /// An M its NS's Main stopped (`m stop`); gsdv does not start it again by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stopped_by_main: bool,
}

/// The rules of a K (an M's subagent) from the gsdv-wf-view skill, e.g. what `--as k13 rules`
/// prints.
pub const K_RULES: &str = include_str!("../../../../assets/skills/gsdv-wf-view/k.md");

impl Agent {
    /// A fresh agent with no sessions, e.g. ("main", M, "m1") -> M of NS main.
    pub fn new(ns: &str, role: AgentRole, label: &str) -> Self {
        Self {
            ns: ns.to_owned(),
            role,
            label: label.to_owned(),
            provider: None,
            sessions: BTreeMap::new(),
            session_providers: BTreeMap::new(),
            config: NmkAgentConfig::default(),
            stopped_by_main: false,
        }
    }
}

impl Ledger {
    /// The agent with this ID and role, e.g. ("m1", M) -> Ok(&m1); ("n1", M) -> Err(WrongRole).
    pub fn agent_as(&self, id: &str, role: AgentRole) -> Result<&Agent, LedgerError> {
        let agent = self
            .agents
            .get(id)
            .ok_or_else(|| LedgerError::UnknownAgent(id.to_owned()))?;
        if agent.role != role {
            return Err(LedgerError::WrongRole {
                id: id.to_owned(),
                want: role,
            });
        }
        Ok(agent)
    }

    /// Create an N or M in an NS and return its ID. Example: ("main", M, "billing") -> "m1",
    /// then "m2"; role Main -> Err(MainAgentFixed) (it comes with its NS).
    pub fn add_agent(
        &mut self,
        ns: &str,
        role: AgentRole,
        label: &str,
    ) -> Result<String, LedgerError> {
        if !self.ns.contains_key(ns) {
            return Err(LedgerError::UnknownNs(ns.to_owned()));
        }
        super::require_text(label)?;
        let id = match role {
            AgentRole::Main => return Err(LedgerError::MainAgentFixed(super::main_agent_id(ns))),
            AgentRole::N => {
                self.serials.n += 1;
                format!("n{}", self.serials.n)
            }
            AgentRole::M => {
                self.serials.m += 1;
                format!("m{}", self.serials.m)
            }
        };
        self.agents.insert(id.clone(), Agent::new(ns, role, label));
        Ok(id)
    }

    /// Rename any agent, e.g. ("n1", "retry") -> label "retry".
    pub fn rename_agent(&mut self, id: &str, label: &str) -> Result<(), LedgerError> {
        super::require_text(label)?;
        let agent = self
            .agents
            .get_mut(id)
            .ok_or_else(|| LedgerError::UnknownAgent(id.to_owned()))?;
        agent.label = label.to_owned();
        Ok(())
    }

    /// Mark an M stopped (or started again) by its Main; gsdv does not start a stopped one by
    /// itself. Example: ("m1", true) -> m1 stays down after a restart; "n1" -> Err(WrongRole).
    pub fn set_stopped_by_main(&mut self, m: &str, stopped: bool) -> Result<(), LedgerError> {
        self.agent_as(m, AgentRole::M)?;
        if let Some(agent) = self.agents.get_mut(m) {
            agent.stopped_by_main = stopped;
        }
        Ok(())
    }

    /// Record the session an agent's CLI reported and the model provider it runs on ("" = the
    /// CLI default); true when anything changed. Example: ("m1", Codex, "0199…", "frank") on a
    /// new M -> true; the same again -> false; "m9" -> Err(UnknownAgent).
    pub fn record_session(
        &mut self,
        id: &str,
        kind: AgentKind,
        session: &str,
        provider: &str,
    ) -> Result<bool, LedgerError> {
        let agent = self
            .agents
            .get_mut(id)
            .ok_or_else(|| LedgerError::UnknownAgent(id.to_owned()))?;
        let same = agent.sessions.get(&kind).map(String::as_str) == Some(session)
            && agent.session_providers.get(&kind).map(String::as_str) == Some(provider);
        agent.sessions.insert(kind, session.to_owned());
        agent.session_providers.insert(kind, provider.to_owned());
        Ok(!same)
    }

    /// Remove an N or an idle M with everything that points at it (bindings; for an M also its
    /// document ownership and K declarations). Example: "n1" -> removed with n1 -> m1; "m1"
    /// with an open change -> Err(AgentBusy); "c-main" -> Err(MainAgentFixed).
    pub fn remove_agent(&mut self, id: &str) -> Result<(), LedgerError> {
        let agent = self
            .agents
            .get(id)
            .ok_or_else(|| LedgerError::UnknownAgent(id.to_owned()))?;
        match agent.role {
            AgentRole::Main => return Err(LedgerError::MainAgentFixed(id.to_owned())),
            AgentRole::N => self.bindings.retain(|binding| binding.n != id),
            AgentRole::M => {
                let open = self
                    .changes
                    .values()
                    .any(|change| change.m == id && change.is_open());
                let asking = self.questions.values().any(|question| {
                    question.state == QState::Pending && question.asker.m() == Some(id)
                });
                if open || asking {
                    return Err(LedgerError::AgentBusy(id.to_owned()));
                }
                self.bindings.retain(|binding| binding.m != id);
                self.doc_owner.retain(|_, m| m != id);
                self.declarations.remove(id);
            }
        }
        self.agents.remove(id);
        Ok(())
    }
}
