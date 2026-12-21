//! `gsdv nmk` requests in the drain: who the caller is (token, `--as`, Codex thread), the store
//! pause, routing to the caller's role (`common` for the read-only commands, then `main`, `n`,
//! `m`, `k`; `doc` for the document commands the main dialogue and N share, `plain` for a plain
//! agent's `gsdv spec`), and the one reply exit, which ends every reply to an M or a K with its
//! unread line. A reply may be sent later ([`Responder`]), e.g. a spec write after the load
//! that has its commit.
mod common;
mod doc;
mod k;
mod m;
mod main;
mod n;
mod plain;

use super::*;
use crate::nmk_cli::Command;
use crate::nmk_journal::NmkEvent;
use crate::nmk_ledger::AgentRole;
use crate::nmk_socket::{Reply, Request};
use serde_json::{Value, json};

/// Who sent a command, as gsdv verified it, e.g. {m1, M, NS main, k: Some("k13")} for
/// `gsdv nmk --as k13 …` run inside m1.
#[derive(Debug, Clone)]
pub(in crate::workspace::nmk) struct Caller {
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
pub(in crate::workspace::nmk) struct Out {
    /// What the agent reads, e.g. "你是 m1（M · billing · NS Main）".
    pub text: String,
    /// The same for tests, e.g. {"agent": "m1"}.
    pub json: Value,
}

/// A handled command: Ok, or refused with the reason (text and JSON).
pub(in crate::workspace::nmk) type Handled = Result<Out, Out>;

/// Where one command's reply goes, held while the command finishes off the drain, e.g. n1's
/// `spec edit` until the load that has its commit. Sent once through
/// [`WorkspaceRuntime::nmk_respond`].
pub(in crate::workspace::nmk) struct Responder {
    /// The workspace of the call, e.g. /w (its rail position may change meanwhile).
    workspace: PathBuf,
    /// The caller as verified when the command arrived; None for a plain agent.
    caller: Option<Caller>,
    /// The verb, for the journal, e.g. "spec edit".
    verb: &'static str,
    /// `--json`: reply with JSON.
    json: bool,
    /// The waiting CLI call.
    tx: tokio::sync::oneshot::Sender<crate::nmk_socket::Reply>,
}

impl Responder {
    /// The workspace of the call, e.g. /w.
    pub(in crate::workspace::nmk) fn workspace(&self) -> &Path {
        &self.workspace
    }
}

/// A refusal whose JSON is `{"error": text}`. Example: "c9 belongs to m2" -> {text, {"error":
/// "c9 belongs to m2"}}.
pub(in crate::workspace::nmk) fn refuse(text: impl Into<String>) -> Out {
    let text = text.into();
    Out {
        json: json!({ "error": text }),
        text,
    }
}

/// The refusal of a command this build does not carry out yet.
/// Example: Inbox -> "`inbox` is not implemented in this build …", {"error": "not implemented
/// in this build", "command": "inbox"}.
pub(super) fn not_implemented(command: &Command) -> Out {
    let verb = command.verb();
    Out {
        text: format!(
            "`{verb}` is not implemented in this build: NMK v2 is being rebuilt and this command comes in a later phase"
        ),
        json: json!({"error": "not implemented in this build", "command": verb}),
    }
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
    /// Handle one `gsdv nmk` request; its reply goes to `tx` now or, for a command that
    /// finishes off the drain, later. Example: m1's `--as k13 whoami` -> "你是 m1:k13 …\n未读
    /// 0 条（`gsdv nmk --as k13 inbox`）"; n1's `spec edit` -> after the load with its commit.
    pub(super) fn nmk_request(
        &mut self,
        request: Request,
        tx: tokio::sync::oneshot::Sender<crate::nmk_socket::Reply>,
    ) {
        let json = request.json;
        if request.command.is_signal() {
            self.nmk_hook(request);
            let _ = tx.send(Ok(Value::Object(Default::default())));
            return;
        }
        let mut responder = Responder {
            workspace: request.workspace.clone(),
            caller: None,
            verb: request.command.verb(),
            json,
            tx,
        };
        if matches!(
            request.command,
            Command::PlainAddStep { .. } | Command::PlainSubmit { .. }
        ) {
            return plain::handle(self, request, responder);
        }
        let caller = match self.nmk_caller(&request) {
            Ok(caller) => caller,
            Err(error) => return self.nmk_respond(responder, Err(refuse(error))),
        };
        responder.caller = Some(caller.clone());
        let command = request.command;
        // For the M's process: a write command feeds its spin breaker; its own `inbox` ends
        // the nudge in flight.
        if !command.reads_only() {
            self.nmk_spin_command(
                caller.index,
                &caller.agent,
                fingerprint(&command, &caller.k),
            );
        }
        let reads_inbox =
            caller.role == AgentRole::M && caller.k.is_none() && matches!(command, Command::Inbox);
        let paused = self.workspace_store_paused.borrow().clone();
        let handled = match paused {
            Some(reason) if !command.reads_only() => Err(refuse(format!(
                "NMK is paused: the workspace store could not be saved ({reason}); only read commands run until a save succeeds"
            ))),
            _ if common::owns(&command) => common::handle(self, &caller, command),
            _ if caller.k.is_some() => k::handle(self, &caller, command),
            _ => match caller.role {
                AgentRole::Main => return main::handle(self, &caller, command, responder),
                AgentRole::N => return n::handle(self, &caller, command, responder),
                AgentRole::M => m::handle(self, &caller, command),
            },
        };
        if reads_inbox && handled.is_ok() {
            self.nmk_inbox_read(caller.index, &caller.agent);
        }
        self.nmk_respond(responder, handled);
    }

    /// The one reply exit: journal the command and send its reply (with the unread line of
    /// an M or a K). Example: (n1's spec edit, Ok(out)) -> journal `cmd` {n1, "spec edit",
    /// ok}, the text to the CLI.
    pub(in crate::workspace::nmk) fn nmk_respond(&self, responder: Responder, handled: Handled) {
        let Responder {
            workspace,
            caller,
            verb,
            json,
            tx,
        } = responder;
        let name = caller
            .as_ref()
            .map_or_else(|| "agent".to_owned(), Caller::name);
        crate::nmk_journal::record(
            &workspace,
            NmkEvent::Cmd,
            json!({"agent": name, "op": verb, "ok": handled.is_ok()}),
        );
        let reply = match caller {
            // The workspace may have moved on the rail meanwhile.
            Some(mut caller) => match self.slot_index_by_path(&workspace) {
                Some(index) => {
                    caller.index = index;
                    self.nmk_reply(&caller, handled, json)
                }
                None => plain_reply(handled, json),
            },
            None => plain_reply(handled, json),
        };
        let _ = tx.send(reply);
    }

    /// Who sent a request: a live process with its token, an agent of the ledger; `--as` only
    /// from an M; a Codex command from another thread than the process's own only with
    /// `--as`. The first Codex thread seen registers the process's session.
    /// Example: n1 with `--as k1` -> Err("--as is for a K inside its M …").
    fn nmk_caller(&mut self, request: &Request) -> Result<Caller, String> {
        let index = self
            .slot_index_by_path(&request.workspace)
            .ok_or("Unknown workspace")?;
        let live = self
            .nmk_view(&request.workspace)
            .and_then(|view| view.live.get(&request.agent_id))
            .filter(|live| live.token == request.token)
            .ok_or("Invalid agent capability")?;
        let (kind, session) = (live.kind, live.session.clone());
        let agent = self
            .nmk_ledger(index)?
            .agents
            .get(&request.agent_id)
            .ok_or_else(|| {
                format!(
                    "{} is no longer in this workspace's ledger",
                    request.agent_id
                )
            })?;
        let (role, ns) = (agent.role, agent.ns.clone());
        if let Some(k) = &request.as_k {
            if role != AgentRole::M {
                return Err(format!(
                    "--as is for a K inside its M; {} is {} and runs commands without it",
                    request.agent_id,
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
                None => self.nmk_register_session(index, &request.agent_id, thread, "thread")?,
                Some(own) if own != thread => {
                    return Err(format!(
                        "this command ran in Codex thread {thread}, not in {}'s own thread {own}: a K inside an M runs every command with --as kNN",
                        request.agent_id
                    ));
                }
                Some(_) => {}
            }
        }
        Ok(Caller {
            index,
            agent: request.agent_id.clone(),
            role,
            ns,
            k: request.as_k.clone(),
        })
    }

    /// A provider hook signal of a live process; one with a stale token is ignored.
    /// Example: SessionStart of m1 -> its session recorded; Claude Stop -> m1 idle.
    fn nmk_hook(&mut self, request: Request) {
        let Some(index) = self.slot_index_by_path(&request.workspace) else {
            return;
        };
        let Some(kind) = self
            .nmk_view(&request.workspace)
            .and_then(|view| view.live.get(&request.agent_id))
            .filter(|live| live.token == request.token)
            .map(|live| live.kind)
        else {
            return;
        };
        match request.command {
            Command::RegisterSession {
                kind: reported,
                session_id,
                inbox,
            } if reported == kind => {
                // Claude's inbox socket is where its nudges go.
                if let Some(live) = self
                    .nmk_view_mut(&request.workspace)
                    .and_then(|view| view.live.get_mut(&request.agent_id))
                    && kind == AgentKind::Claude
                    && inbox.is_some()
                {
                    live.inbox = inbox;
                }
                if let Err(error) =
                    self.nmk_register_session(index, &request.agent_id, &session_id, "hook")
                {
                    log::warn!("{}: session not recorded: {error}", request.agent_id);
                }
                // Its address is known now: a nudge that waited for it can go.
                self.nmk_nudge(index, &request.agent_id);
            }
            Command::ClaudeActivity { busy } if kind == AgentKind::Claude => {
                self.nmk_set_busy(&request.workspace, &request.agent_id, busy);
            }
            _ => {}
        }
    }

    /// The reply of a caller: a reply to an M or a K (`--as`) ends with its unread line,
    /// counted from the ledger; `--json` carries it as `unread`. Example: m1 with 2 unread ->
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

/// A reply without an unread line (a plain agent, or a workspace closed meanwhile), e.g.
/// (Ok(out), false) -> Ok(text).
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
