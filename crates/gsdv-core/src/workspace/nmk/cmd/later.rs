//! A reply that waits for background work (a worktree, the git check of a `result`): the
//! command's handler takes it, the job's completion finishes it through the same reply exit
//! (journal row, unread line) as any other command.
use super::{Caller, Handled};
use crate::nmk_journal::NmkEvent;
use crate::nmk_socket::Reply;
use crate::workspace::nmk::WorkspaceRuntime;
use serde_json::json;
use std::path::{Path, PathBuf};

/// The open reply of one command, e.g. k13's `worktree c34` while its tree is rebuilt, or n1's
/// `spec edit` until the load that has its commit.
pub(in crate::workspace::nmk) struct Later {
    /// Workspace of the caller, so a closed workspace still gets an answer, e.g. "/w".
    path: PathBuf,
    /// Who sent it, as verified when it arrived; None for a plain agent's `gsdv spec` (no NMK
    /// identity, no unread line).
    caller: Option<Caller>,
    /// The plain agent's ID when `caller` is None, for the journal, e.g. "a2".
    agent: String,
    /// `--json` was given.
    json: bool,
    /// The verb as typed, for the journal, e.g. "worktree".
    verb: &'static str,
    /// Where the reply goes.
    reply: tokio::sync::oneshot::Sender<Reply>,
}

impl Later {
    /// Wrap a command's reply channel. Example: (/w, m1:k13, false, "worktree", sender).
    pub(super) fn new(
        path: PathBuf,
        caller: Caller,
        json: bool,
        verb: &'static str,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) -> Self {
        Self {
            path,
            agent: caller.agent.clone(),
            caller: Some(caller),
            json,
            verb,
            reply,
        }
    }

    /// The reply of a plain agent's `gsdv spec` write, e.g. (/w, "a2", false, "spec submit").
    pub(super) fn plain(
        path: PathBuf,
        agent: &str,
        json: bool,
        verb: &'static str,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) -> Self {
        Self {
            path,
            caller: None,
            agent: agent.to_owned(),
            json,
            verb,
            reply,
        }
    }

    /// The caller's name, e.g. "m1:k13"; a plain agent's ID, e.g. "a2".
    pub(in crate::workspace::nmk) fn by(&self) -> String {
        self.caller
            .as_ref()
            .map_or_else(|| self.agent.clone(), Caller::name)
    }

    /// The workspace of the call, e.g. "/w".
    pub(in crate::workspace::nmk) fn path(&self) -> &Path {
        &self.path
    }
}

impl WorkspaceRuntime {
    /// Answer a command now: journal row, then the reply exit. Example: m1 `inbox` -> its mail
    /// and the unread line.
    pub(super) fn nmk_answer(&mut self, later: Later, handled: Handled) {
        crate::nmk_journal::record(
            &later.path,
            NmkEvent::Cmd,
            json!({"agent": later.by(), "op": later.verb, "ok": handled.is_ok()}),
        );
        let reply = match &later.caller {
            Some(caller) => self.nmk_reply(caller, handled, later.json),
            None => super::plain_reply(handled, later.json),
        };
        let _ = later.reply.send(reply);
    }

    /// Finish a command whose reply waited for background work; the workspace may have closed
    /// or moved on the rail meanwhile. Example: k13's `worktree c34` -> "c34 的 worktree：…".
    pub(in crate::workspace::nmk) fn nmk_finish(&mut self, mut later: Later, handled: Handled) {
        match self.slot_index_by_path(&later.path) {
            Some(index) => {
                if let Some(caller) = later.caller.as_mut() {
                    caller.index = index;
                }
                self.nmk_answer(later, handled);
            }
            None => {
                let _ = later
                    .reply
                    .send(Err("workspace closed before completion".into()));
            }
        }
    }
}
