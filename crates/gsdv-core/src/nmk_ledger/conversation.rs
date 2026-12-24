//! The conversations of an agent and its K beyond the one it resumes: which one a launch takes
//! up, what is handed over when a new session replaces the recorded one (another CLI or Codex
//! provider), and where `gsdv nmk history` finds the former ones. The one writer of
//! [`Agent::former`], [`Agent::ks`] and [`Agent::former_ks`].
use super::{Agent, Ledger, LedgerError};
use crate::agent::AgentKind;
use serde::{Deserialize, Serialize};

/// Where one conversation is recorded, e.g. {Codex, "0199…"} for m1 or for a K's own thread;
/// a K inside a Claude M has no ID: {Claude, the M's session}, and its file is found by its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    /// The CLI that recorded it, e.g. Codex.
    pub cli: AgentKind,
    /// Codex thread or Claude session, e.g. "0199…".
    pub session: String,
}

/// The conversation an agent's next launch starts from, e.g. {{Codex, "0199…"}, Some("frank")}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    /// Where it is.
    pub at: Conversation,
    /// The provider it ran on ("" = the CLI default); None when a ledger does not say.
    pub provider: Option<String>,
}

impl Recorded {
    /// Whether a launch on `cli` and `provider` resumes it: the one place that decides. Codex
    /// refuses to resume a thread on another provider; Claude is taken to resume on any settings
    /// profile (not tested). Example: made on Codex / frank -> (Codex, "frank") true, (Codex,
    /// "work") and (Claude, "") false; made on Claude / a -> (Claude, "b") true.
    pub fn resumes_on(&self, cli: AgentKind, provider: &str) -> bool {
        let same_provider = || self.provider.as_deref().is_none_or(|made| made == provider);
        self.at.cli == cli && (cli == AgentKind::Claude || same_provider())
    }
}

impl Agent {
    /// The recorded conversation: the one on `cli`, else the one another CLI made; an agent has
    /// one, only an older ledger may hold one per CLI. Example: n1 {codex: "0199…"} asked for
    /// Claude -> its Codex one; never started -> None.
    pub fn recorded(&self, cli: AgentKind) -> Option<Recorded> {
        let (cli, session) = self
            .sessions
            .get_key_value(&cli)
            .or_else(|| self.sessions.first_key_value())?;
        Some(Recorded {
            at: Conversation {
                cli: *cli,
                session: session.clone(),
            },
            provider: self.session_providers.get(cli).cloned(),
        })
    }
}

impl Ledger {
    /// Record the session an agent's CLI reported and the provider it runs on ("" = the CLI
    /// default). When the recorded one could not be resumed there, it is handed over: it becomes
    /// the former conversation, and so does that of every K that had one since the last
    /// handover (the others keep their older one). Example: m1 {codex "a" on frank, k1 -> t1},
    /// then ("m1", Codex, "b", "work") -> former a, former k1 -> t1, recorded b; ("m1", Codex,
    /// "c", "work") (`/new` in the CLI) -> recorded c, former still a.
    pub fn record_session(
        &mut self,
        id: &str,
        cli: AgentKind,
        session: &str,
        provider: &str,
    ) -> Result<(), LedgerError> {
        let agent = self.agent_mut(id)?;
        if let Some(old) = agent.recorded(cli)
            && old.at.session != session
        {
            if old.resumes_on(cli, provider) {
                // `/new` in the CLI: this session was given nothing yet. (A launch of a new one
                // empties the list itself, before what it is given.)
                agent.told.clear();
            } else {
                agent.former = Some(old.at);
                let ks = std::mem::take(&mut agent.ks);
                agent.former_ks.extend(ks);
            }
        }
        agent.sessions = [(cli, session.to_owned())].into();
        agent.session_providers = [(cli, provider.to_owned())].into();
        Ok(())
    }

    /// Note where K `k` of M `m` talks now. Example: ("m1", "k13", {Codex, "01a2…"}) -> its next
    /// handover keeps thread 01a2…; "m9" -> Err(UnknownAgent).
    pub fn note_k(&mut self, m: &str, k: &str, at: Conversation) -> Result<(), LedgerError> {
        self.agent_mut(m)?.ks.insert(k.to_owned(), at);
        Ok(())
    }

    /// Forget every conversation of an agent and its K, so its next launch starts a new one and
    /// `history` has none. Example: n1 with {codex: "0199…"} and a former one -> neither; "n9" ->
    /// Err(UnknownAgent).
    pub fn forget_sessions(&mut self, id: &str) -> Result<(), LedgerError> {
        let agent = self.agent_mut(id)?;
        agent.sessions.clear();
        agent.session_providers.clear();
        agent.former = None;
        agent.ks.clear();
        agent.former_ks.clear();
        agent.told.clear();
        Ok(())
    }

    /// The agent to change. Example: "m1" -> Ok; "m9" -> Err(UnknownAgent).
    fn agent_mut(&mut self, id: &str) -> Result<&mut Agent, LedgerError> {
        self.agents
            .get_mut(id)
            .ok_or_else(|| LedgerError::UnknownAgent(id.to_owned()))
    }
}
