//! A read-only command asked over HTTP (`GET /nmk/…`), answered as the agent it is asked for would
//! see it, but nobody is the caller: no journal row, no read limit, no mail marked read, and the
//! nudges of the M go on as if nothing was asked.
use super::*;
use crate::nmk_ledger::main_agent_id;

/// What to look at, e.g. {what: Command(Changes {…})} for `/nmk/changes`, {agent: Some("m1"), what:
/// Command(Inbox)} for `/nmk/inbox?agent=m1`.
#[derive(Debug, Clone)]
pub struct Look {
    /// The NS whose main dialogue looks; None for the one the desktop shows. Example: Some("main").
    pub ns: Option<String>,
    /// The agent whose own things are asked for (its mail, its K, its former conversation) instead
    /// of that main dialogue, e.g. Some("m1").
    pub agent: Option<String>,
    /// The K of that M, e.g. Some("k13").
    pub k: Option<String>,
    /// What is asked.
    pub what: What,
}

/// A command, or what none gives.
#[derive(Debug, Clone)]
pub enum What {
    /// A command; one that writes is refused.
    Command(Command),
    /// The texts of documents.
    Texts(Texts),
}

impl WorkspaceRuntime {
    /// Answer `look` in the workspace at `index` with the JSON of `--json`. Example: `change c30`,
    /// finished and moved to its file -> c30 in full once the file is read.
    pub fn nmk_look(
        &mut self,
        index: usize,
        look: Look,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        let caller = match self.nmk_looker(index, &look) {
            Ok(caller) => caller,
            Err(error) => {
                let _ = reply.send(plain_reply(Err(refuse(error)), true));
                return;
            }
        };
        let path = self.slots[index].data.path.clone();
        let verb = match &look.what {
            What::Command(command) => command.verb(),
            What::Texts(_) => "doc",
        };
        let mut later = Some(Later::look(path, caller.clone(), verb, reply));
        let command = match look.what {
            What::Command(command) => command,
            What::Texts(ask) => {
                let handled = common::texts(self, &caller, ask, &mut later);
                if let Some(later) = later {
                    self.nmk_answer(later, handled);
                }
                return;
            }
        };
        let handled = match command {
            Command::Inbox => match (caller.role, &caller.k) {
                (AgentRole::M, k) => {
                    self.nmk_ledger(index)
                        .map_err(refuse)
                        .and_then(|ledger| match k {
                            Some(k) => k::inbox_look(ledger, &caller, k),
                            None => m::inbox_look(ledger, &caller),
                        })
                }
                _ => Err(refuse("only an M and its K have mail: ?agent=m1")),
            },
            Command::Declarations if caller.role == AgentRole::M => m::declarations(self, &caller),
            Command::Declarations => Err(refuse("only an M declares K: ?agent=m1")),
            command if common::owns(&command) => common::run(self, &caller, command, &mut later),
            command => Err(refuse(format!("`{}` is not a read", command.verb()))),
        };
        if let Some(later) = later {
            self.nmk_answer(later, handled);
        }
    }

    /// Whose eyes a look has: the agent it names, else the main dialogue of its NS. Example: {} ->
    /// c-main; {agent: "m1", k: "k13"} -> m1:k13; {ns: "gone"} -> Err.
    fn nmk_looker(&self, index: usize, look: &Look) -> Result<Caller, String> {
        let ledger = self.nmk_ledger(index)?;
        let shown = self.slots[index].data.nmk_settings.place.ns.as_str();
        let shown = Some(shown).filter(|ns| ledger.ns.contains_key(*ns));
        let ns = look.ns.as_deref().or(shown);
        let ns = ns.unwrap_or_else(|| ledger.oldest_ns());
        if !ledger.ns.contains_key(ns) {
            let all: Vec<&str> = ledger.ns.keys().map(String::as_str).collect();
            return Err(format!("no NS {ns:?}; there are {}", all.join(", ")));
        }
        let id = look.agent.clone().unwrap_or_else(|| main_agent_id(ns));
        let agent = ledger
            .agents
            .get(&id)
            .ok_or_else(|| format!("no agent {id:?} in this workspace"))?;
        if look.k.is_some() && agent.role != AgentRole::M {
            return Err(format!("{id} has no K: ?agent=m1&as=k13"));
        }
        Ok(Caller {
            index,
            role: agent.role,
            ns: agent.ns.clone(),
            agent: id,
            k: look.k.clone(),
        })
    }
}
