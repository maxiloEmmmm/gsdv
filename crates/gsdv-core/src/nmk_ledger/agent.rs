//! Agents gsdv runs as processes: each NS's Main conversation, N and M. K are not agents here;
//! an M declares them ([`super::declaration`]).
use super::{Conversation, Ledger, LedgerError};
use crate::agent::AgentKind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The rules of one role from assets/nmk-rules: common.md, then the role's file.
/// Example: role_rules!("k") -> "# NMK · 所有角色 … # K …".
macro_rules! role_rules {
    ($role:literal) => {
        concat!(
            include_str!("../../../../assets/nmk-rules/common.md"),
            "\n",
            include_str!(concat!("../../../../assets/nmk-rules/", $role, ".md"))
        )
    };
}

/// Role of an agent process, e.g. "n3" -> N.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRole {
    /// The NS's Main conversation: overall scheduling, its N and M, the user's pending items.
    Main,
    /// Talks with the user about documents; submits requirements to its bound M.
    N,
    /// Assigns requirements and runs its K as subagents.
    M,
}

impl AgentRole {
    /// The role letter, as in `help ROLE`, e.g. Main -> "c", M -> "m".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Main => "c",
            Self::N => "n",
            Self::M => "m",
        }
    }

    /// This role's rules: those every role shares, then its own, e.g. Main -> common.md + c.md.
    pub fn rules(self) -> &'static str {
        match self {
            Self::Main => role_rules!("c"),
            Self::N => role_rules!("n"),
            Self::M => role_rules!("m"),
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
    /// User-visible name, e.g. "ui-entry"; that of a document's N is the document's title. Empty for
    /// a Main conversation, which is called as its NS: read it through [`Ledger::label_of`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// The document an N talks about (repository, project or task), at most one N each, e.g.
    /// Some("shop#p1/t1"); None for one created by name, and for other roles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    /// The session to resume, by the CLI that made it, e.g. Codex -> "0199…": one entry, only an
    /// older ledger may hold one per CLI. Written by `conversation.rs`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sessions: BTreeMap<AgentKind, String>,
    /// The provider that session runs on ("" = CLI default), e.g. Codex -> "acme". Written by
    /// `conversation.rs`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub session_providers: BTreeMap<AgentKind, String>,
    /// The conversation a new session replaced when its CLI or provider changed, e.g. {Codex,
    /// "0198…"}: what `gsdv nmk history` prints. Written by `conversation.rs`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub former: Option<Conversation>,
    /// Where each K of an M talks in the present session, noted from its commands, e.g. "k13" ->
    /// {Codex, "01a2…"}. Written by `conversation.rs`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ks: BTreeMap<String, Conversation>,
    /// Where each K last talked before a new session replaced its M's, e.g. "k13" -> {Claude,
    /// "5d1c…"}: what `--as k13 history` prints. Written by `conversation.rs`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub former_ks: BTreeMap<String, Conversation>,
    /// The pending items its present session was given (`workspace/nmk/pending.rs`), e.g. ["d1"].
    /// Written by `question.rs`, emptied with the session (`conversation.rs`, a launch).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub told: BTreeSet<String>,
    /// An M its NS's Main (`m stop`) or the user stopped; gsdv does not start it again by
    /// itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stopped_by_main: bool,
}

/// The rules of a K (an M's subagent), shared part included, e.g. what `--as k13 rules` prints.
pub const K_RULES: &str = role_rules!("k");

impl Agent {
    /// A fresh agent with no sessions, e.g. ("main", M, "m1") -> M of NS main.
    pub fn new(ns: &str, role: AgentRole, label: &str) -> Self {
        Self {
            ns: ns.to_owned(),
            role,
            label: label.to_owned(),
            node: None,
            sessions: BTreeMap::new(),
            session_providers: BTreeMap::new(),
            former: None,
            ks: BTreeMap::new(),
            former_ks: BTreeMap::new(),
            told: BTreeSet::new(),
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
        let label = super::name::clean(label)?;
        self.new_agent(ns, role, &label)
    }

    /// The N or M itself, whatever its label: a document's title may be longer than a name.
    fn new_agent(&mut self, ns: &str, role: AgentRole, label: &str) -> Result<String, LedgerError> {
        if !self.ns.contains_key(ns) {
            return Err(LedgerError::UnknownNs(ns.to_owned()));
        }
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

    /// The N of a document, e.g. "shop#p1/t1" -> Some("n3"); none opened yet -> None.
    pub fn n_of(&self, node: &str) -> Option<&str> {
        self.agents
            .iter()
            .find(|(_, agent)| agent.node.as_deref() == Some(node))
            .map(|(id, _)| id.as_str())
    }

    /// The N of a document, created when it has none: in the document's NS, else (it belongs to
    /// none yet) in `ns`, where the user opened it and which claims it with that. Example:
    /// ("shop#p1/t1", "导出", "search") written by c-main -> "n3" of NS main; again, from any NS ->
    /// "n3"; claimed by nobody -> "n3" of search, the document search's.
    pub fn open_n_of(&mut self, node: &str, title: &str, ns: &str) -> Result<String, LedgerError> {
        if let Some(id) = self.n_of(node) {
            return Ok(id.to_owned());
        }
        let ns = self.ns_home(node).unwrap_or(ns).to_owned();
        super::require_text(title)?;
        let id = self.new_agent(&ns, AgentRole::N, title)?;
        self.claim(node, &ns);
        if let Some(agent) = self.agents.get_mut(&id) {
            agent.node = Some(node.to_owned());
        }
        Ok(id)
    }

    /// Name each document's N after its document again. Example: n3 of shop#p1/t1, renamed to
    /// 「导出 CSV」 -> label "导出 CSV".
    pub fn follow_titles(&mut self, titles: &BTreeMap<String, String>) {
        for (id, title) in titles {
            if let Some(agent) = self.agents.get_mut(id) {
                agent.label.clone_from(title);
            }
        }
    }

    /// Mark an M stopped (or started again) by its Main or the user; gsdv does not start a stopped one by
    /// itself. Example: ("m1", true) -> m1 stays down after a restart; "n1" -> Err(WrongRole).
    pub fn set_stopped_by_main(&mut self, m: &str, stopped: bool) -> Result<(), LedgerError> {
        self.agent_as(m, AgentRole::M)?;
        if let Some(agent) = self.agents.get_mut(m) {
            agent.stopped_by_main = stopped;
        }
        Ok(())
    }

    /// The M that should run: not stopped by its main dialogue, with an open change of an active
    /// document or unread mail. Example: m1 {c34 open}, m2 stopped with c35 open, m3 without work -> ["m1"].
    pub fn ms_with_work(&self) -> Vec<&str> {
        self.agents
            .iter()
            .filter(|(_, agent)| agent.role == AgentRole::M && !agent.stopped_by_main)
            .map(|(id, _)| id.as_str())
            .filter(|id| {
                self.unread_m(id) > 0
                    || self.changes.values().any(|change| {
                        change.m == *id && change.is_open() && self.active(&change.node)
                    })
            })
            .collect()
    }
}
