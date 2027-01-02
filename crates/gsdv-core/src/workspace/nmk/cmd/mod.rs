//! `gsdv nmk` requests in the drain: who the caller is (its process, `--as`, Codex thread), the store
//! pause, routing to the caller's role (`common` for the read-only commands, then `main`, `n`,
//! `m`, `k`; `doc` for the document commands and `hand` for handing documents to an M, which the main
//! dialogue and N share, `plain` for a plain
//! agent's `gsdv spec`, `queue` for the test machines), and the one reply exit, which ends every reply to an M or a K with its
//! unread line.
mod answer;
mod common;
mod doc;
mod hand;
mod joint;
mod k;
mod later;
mod listing;
mod look;
mod m;
mod main;
mod n;
mod plain;
mod queue;

pub(super) use common::ReadDone;
pub use common::Texts;
pub(super) use later::Later;
pub use look::{Look, What};

use super::*;
use crate::nmk_cli::Command;
use crate::nmk_ledger::{AgentRole, Conversation, Ledger};
use crate::nmk_socket::{NOT_NMK, Reply, Request};
use crate::process_ancestry::ProcId;
use serde_json::{Value, json};

/// Who sent a command, as gsdv verified it, e.g. {m1, M, NS main, k: Some("k13")} for
/// `gsdv nmk --as k13 …` run inside m1.
#[derive(Clone)]
pub(super) struct Caller {
    /// Rail position of its workspace.
    pub index: usize,
    /// The agent process that ran it, e.g. "m1".
    pub agent: String,
    /// That agent's role.
    pub role: AgentRole,
    /// Its NS, e.g. "main".
    pub ns: String,
    /// The K inside the M (`--as`), e.g. Some("k13").
    pub k: Option<String>,
}

impl Caller {
    /// The name replies and the journal use, e.g. "m1" or "m1:k13".
    pub fn name(&self) -> String {
        match &self.k {
            Some(k) => format!("{}:{k}", self.agent),
            None => self.agent.clone(),
        }
    }
}

/// A command's answer before the unread line: compact text, and the same as JSON for
/// `--json`. Example: {text: "你是 m1 …", json: {"agent": "m1", …}}.
pub(super) struct Out {
    /// What the agent reads, e.g. "你是 m1（M · billing · NS Main）".
    pub text: String,
    /// The same for tests, e.g. {"agent": "m1"}.
    pub json: Value,
}

/// A handled command: Ok, or refused with the reason (text and JSON).
pub(super) type Handled = Result<Out, Out>;

/// A refusal whose JSON is `{"error": text}`. Example: "c9 belongs to m2" -> {text, {"error":
/// "c9 belongs to m2"}}.
pub(super) fn refuse(text: impl Into<String>) -> Out {
    let text = text.into();
    Out {
        json: json!({ "error": text }),
        text,
    }
}

/// A ledger refusal as a command refusal, e.g. NotYours -> "d150 is answered by n3".
fn ledger_error(error: crate::nmk_ledger::LedgerError) -> Out {
    refuse(error.to_string())
}

/// The refusal of a command another role runs. Example: (Inbox, "n1 (N)") -> "`inbox` is not
/// a command of n1 (N); `gsdv nmk help` lists who runs what".
pub(super) fn not_yours(command: &Command, caller: &Caller) -> Out {
    let who = match &caller.k {
        Some(_) => "K".to_owned(),
        None => caller.role.title().to_owned(),
    };
    refuse(format!(
        "`{}` is not a command of {} ({who}); `gsdv nmk help` lists who runs what",
        command.verb(),
        caller.name()
    ))
}

/// The whole command and its K hashed, for the spin breaker: the same command again is nothing
/// new. Example: (Declare {k13, [c34]}, None) twice -> the same number; with Some("k13") -> another.
fn fingerprint(command: &Command, k: &Option<String>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    serde_json::to_string(command)
        .unwrap_or_default()
        .hash(&mut hasher);
    k.hash(&mut hasher);
    hasher.finish()
}

impl WorkspaceRuntime {
    /// Handle one `gsdv nmk` request and send its reply; an M or K command waiting for
    /// background work keeps the reply and answers later ([`Later`]). Afterwards every hold
    /// whose waits are all done is released. Example: m1's `--as k13 whoami` -> "你是 m1:k13
    /// …\n未读 0 条（`gsdv nmk --as k13 inbox`）".
    pub(super) fn nmk_request(
        &mut self,
        mut request: Request,
        peer: Vec<ProcId>,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        let json = request.json;
        if let Some(agent) = request.plain.take() {
            return plain::handle(self, agent, request.command, json, reply);
        }
        let agent = self.nmk_agent_of(&peer);
        if agent.is_none() && self.nmk_opening() {
            return self.nmk_wait_for_caller(request, peer, reply);
        }
        if request.command.is_signal() {
            if let Some((index, id)) = agent {
                self.nmk_hook(index, &id, request.command);
            }
            // The hook process only waits for the look at its ancestors (`nmk_socket::serve`).
            let _ = reply.send(Ok(Value::Object(Default::default())));
            return;
        }
        let caller = agent
            .ok_or_else(|| NOT_NMK.to_owned())
            .and_then(|(index, id)| self.nmk_caller(index, id, &request));
        let caller = match caller {
            Ok(caller) => caller,
            Err(error) => {
                let out = refuse(error);
                let _ = reply.send(Err(if json { out.json.to_string() } else { out.text }));
                return;
            }
        };
        let command = request.command;
        let verb = command.verb();
        // For the M's process: any command ends its quiet time, its own `inbox` what the last
        // nudge told; a write command feeds its spin breaker.
        let fingerprint = (!command.reads_only()).then(|| fingerprint(&command, &caller.k));
        let reads_inbox =
            caller.role == AgentRole::M && caller.k.is_none() && matches!(command, Command::Inbox);
        let path = self.slots[caller.index].data.path.clone();
        let changes = command.changes().into_iter().map(str::to_owned).collect();
        let mut later = Some(Later::new(path, caller.clone(), json, verb, changes, reply));
        let paused = self.workspace_store_paused.borrow().clone();
        let handled = match paused {
            Some(reason) if !command.reads_only() => Err(refuse(format!(
                "NMK is paused: the workspace store could not be saved ({reason}); only read commands run until a save succeeds"
            ))),
            _ if common::owns(&command) => common::handle(self, &caller, command, &mut later),
            _ if caller.k.is_some() => k::handle(self, &caller, command, &mut later),
            _ => match caller.role {
                AgentRole::Main => main::handle(self, &caller, command, &mut later),
                AgentRole::N => n::handle(self, &caller, command, &mut later),
                AgentRole::M => m::handle(self, &caller, command, &mut later),
            },
        };
        let ok = handled.is_ok();
        if let Some(fingerprint) = fingerprint {
            self.nmk_spin_command(caller.index, &caller.agent, fingerprint);
        }
        self.nmk_nudge_command(caller.index, &caller.agent, reads_inbox && ok);
        // A handler that took the reply answers once its background work is done.
        if let Some(later) = later {
            self.nmk_answer(later, handled);
        }
        self.nmk_release_waits(caller.index);
    }

    /// The caller of a request from below agent `id`'s process: an agent of the ledger; `--as`
    /// only from an M; a Codex command from another thread than the process's own only with
    /// `--as`. The first Codex thread seen registers the process's session; so does the session
    /// a Claude command carries, with its inbox socket, when no SessionStart did (a nested
    /// `claude` with a session of its own never replaces a registered one).
    /// Example: n1 with `--as k1` -> Err("--as is for a K inside its M …").
    fn nmk_caller(
        &mut self,
        index: usize,
        id: String,
        request: &Request,
    ) -> Result<Caller, String> {
        let live = self.slots[index]
            .nmk
            .as_ref()
            .and_then(|view| view.live.get(&id))
            .ok_or(NOT_NMK)?;
        let (kind, session) = (live.kind, live.session.clone());
        let agent = self
            .nmk_ledger(index)?
            .agents
            .get(&id)
            .ok_or_else(|| format!("{id} is no longer in this workspace's ledger"))?;
        let (role, ns) = (agent.role, agent.ns.clone());
        if let Some(k) = &request.as_k {
            if role != AgentRole::M {
                return Err(format!(
                    "--as is for a K inside its M; {id} is {} and runs commands without it",
                    role.title()
                ));
            }
            if !crate::nmk_ledger::is_k_label(k) {
                return Err(format!("bad K name {k:?}: use k and digits, e.g. k13"));
            }
        }
        if let (AgentKind::Codex, Some(thread), None) =
            (kind, request.codex_thread.as_deref(), &request.as_k)
        {
            match session {
                None => self.nmk_register_session(index, &id, thread, "thread")?,
                Some(own) if own != thread => {
                    return Err(format!(
                        "this command ran in Codex thread {thread}, not in {id}'s own thread {own}: a K inside an M runs every command with --as kNN"
                    ));
                }
                Some(_) => {}
            }
        }
        if let (AgentKind::Claude, Some(reported), None) =
            (kind, request.claude_session.as_deref(), &request.as_k)
        {
            if session.is_none() {
                self.nmk_register_session(index, &id, reported, "command")?;
            }
            if let Some(live) = self.slots[index]
                .nmk
                .as_mut()
                .and_then(|view| view.live.get_mut(&id))
                .filter(|live| live.session.as_deref() == Some(reported))
                && live.inbox.is_none()
            {
                live.inbox = request.claude_inbox.clone();
            }
        }
        if let Some(k) = &request.as_k {
            self.nmk_note_k(index, &id, k, request.codex_thread.as_deref());
        }
        Ok(Caller {
            index,
            agent: id,
            role,
            ns,
            k: request.as_k.clone(),
        })
    }

    /// Note where K `k` of M `id` talks, once per conversation: its own Codex thread, which its
    /// command carries, or the session of the Claude M it runs in. Nothing before the M's own
    /// session is known, or for a Codex command from the M's thread. Example: k13's first `inbox`
    /// in thread 01a2… -> the ledger has k13 at 01a2…; its next command -> no change.
    fn nmk_note_k(&mut self, index: usize, id: &str, k: &str, thread: Option<&str>) {
        let Some(live) = self.slots[index]
            .nmk
            .as_ref()
            .and_then(|view| view.live.get(id))
        else {
            return;
        };
        let own = live.session.as_deref();
        let session = match live.kind {
            AgentKind::Codex => thread.filter(|thread| own.is_some_and(|own| own != *thread)),
            AgentKind::Claude => own,
        };
        let Some(session) = session else {
            return;
        };
        let at = Conversation {
            cli: live.kind,
            session: session.to_owned(),
        };
        let known = |ledger: &Ledger| ledger.agents.get(id)?.ks.get(k).cloned();
        if self.nmk_ledger(index).ok().and_then(known).as_ref() == Some(&at) {
            return;
        }
        let noted = self
            .nmk_ledger_mut(index)
            .and_then(|ledger| ledger.note_k(id, k, at).map_err(|error| error.to_string()));
        if let Err(error) = noted {
            log::warn!("{id}: where {k} talks was not recorded: {error}");
        }
    }

    /// A provider hook signal from below agent `id`'s process.
    /// Example: SessionStart of m1 -> its session recorded.
    fn nmk_hook(&mut self, index: usize, id: &str, command: Command) {
        let Some(live) = self.slots[index]
            .nmk
            .as_mut()
            .and_then(|view| view.live.get_mut(id))
        else {
            return;
        };
        let kind = live.kind;
        match command {
            Command::RegisterSession {
                kind: reported,
                session_id,
                inbox,
            } if reported == kind => {
                // Claude's inbox socket is where its nudges go.
                if kind == AgentKind::Claude && inbox.is_some() {
                    live.inbox = inbox;
                }
                if let Err(error) = self.nmk_register_session(index, id, &session_id, "hook") {
                    log::warn!("{id}: session not recorded: {error}");
                }
            }
            _ => {}
        }
    }

    /// The one reply exit: a reply to an M or a K (`--as`) ends with its unread line, counted
    /// from the ledger; `--json` carries it as `unread`. Example: m1 with 2 unread ->
    /// "…\n未读 2 条（`gsdv nmk inbox`）"; n1 -> the text alone.
    fn nmk_reply(&self, caller: &Caller, handled: Handled, json: bool) -> Reply {
        let unread = match (caller.role, &caller.k) {
            (AgentRole::M, k) => self.nmk_ledger(caller.index).ok().map(|ledger| match k {
                Some(k) => (
                    ledger.unread_k(&caller.agent, k),
                    format!("gsdv nmk --as {k} inbox"),
                ),
                None => (ledger.unread_m(&caller.agent), "gsdv nmk inbox".to_owned()),
            }),
            _ => None,
        };
        let finish = |mut out: Out| {
            if let Some((count, command)) = &unread {
                out.text = format!("{}\n未读 {count} 条（`{command}`）", out.text);
                if let Value::Object(map) = &mut out.json {
                    map.insert("unread".into(), json!(count));
                }
            }
            if json {
                out.json
            } else {
                Value::String(out.text)
            }
        };
        match handled {
            Ok(out) => Ok(finish(out)),
            Err(out) => Err(match finish(out) {
                Value::String(text) => text,
                value => value.to_string(),
            }),
        }
    }
}

/// A reply without an unread line (a plain agent's), e.g. (Ok(out), false) -> Ok(text).
fn plain_reply(handled: Handled, json: bool) -> Reply {
    let value = |out: Out| {
        if json {
            out.json
        } else {
            Value::String(out.text)
        }
    };
    match handled {
        Ok(out) => Ok(value(out)),
        Err(out) => Err(match value(out) {
            Value::String(text) => text,
            other => other.to_string(),
        }),
    }
}
