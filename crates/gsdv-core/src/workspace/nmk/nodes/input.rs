//! The single entry for user input to NMK terminals: both frontends queue
//! `RuntimeEvent::Input`, and the drain observes it before handing it to the node, which holds
//! it until the provider takes it ([`LiveNode::release_input`]).
use super::*;
use crate::nmk_keys::{self, Key};

/// User input addressed to one NMK node's terminal.
#[derive(Debug, Clone)]
pub enum NmkInput {
    /// Bytes produced by the frontend's native key encoder, e.g. `b"done\r"`.
    Keys(Vec<u8>),
    /// Literal paste text, encoded later with the child's terminal mode.
    Paste(String),
    /// A quick reply: paste the text, then submit it, e.g. "继续".
    Reply(String),
}

impl NmkInput {
    /// Write the input to a live PTY. Example: Reply("ok") -> paste "ok" + Enter.
    fn write(self, host: &mut WorkspaceTerminalHost) {
        match self {
            Self::Keys(bytes) => host.write_bytes(&bytes),
            Self::Paste(text) => host.paste_text(&text),
            Self::Reply(text) => {
                host.paste_text(&text);
                host.submit_current_input();
            }
        }
    }

    /// The prompt edits this input makes. Example: Reply("ok") -> o,k,Enter.
    fn keys(&self) -> Vec<Key> {
        match self {
            Self::Keys(bytes) => nmk_keys::keys(bytes),
            Self::Paste(text) => text.bytes().map(nmk_keys::pasted).collect(),
            Self::Reply(text) => {
                let mut keys: Vec<Key> = text.bytes().map(nmk_keys::pasted).collect();
                keys.push(Key::Enter);
                keys
            }
        }
    }
}

impl LiveNode {
    /// Whether a submit goes to the provider now as a turn of its own. Codex runs its startup
    /// `nmk connect` as a shell turn that never calls the model, and a line submitted while
    /// that turn runs can be folded into it and get no reply; so a Codex node takes a submit
    /// once that turn is over, or once it is stalled before connecting (likely a dialog the
    /// user has to answer). Example: Codex while "You ran nmk connect" runs -> false; Claude ->
    /// true.
    fn takes_submit(&self) -> bool {
        match self.kind {
            AgentKind::Claude => true,
            AgentKind::Codex => self.startup_turn_ended || self.stalled,
        }
    }

    /// Hand held input to the terminal in arrival order: nothing until the CLI reads keys
    /// itself (it left canonical mode), then everything up to the first submit it does not
    /// take yet, so typing still shows in the prompt while the submit waits. An exited process
    /// drops it. Input that reaches the provider is the user's: the turn about it is not a quiet
    /// work turn (O-29). Example: "hi" typed and Enter pressed during `nmk connect` -> "hi"
    /// written at once, Enter at the end of that turn.
    pub(super) fn release_input(&mut self) {
        let takes_submit = self.takes_submit();
        let Some(host) = self.host.as_mut() else {
            return;
        };
        if host.has_exited() {
            self.input.clear();
            return;
        }
        if self.input.is_empty() || !host.input_ready() {
            return;
        }
        let ready = if takes_submit {
            self.input.len()
        } else {
            self.input
                .iter()
                .position(|held| held.keys().contains(&Key::Enter))
                .unwrap_or(self.input.len())
        };
        for input in self.input.drain(..ready) {
            // New human input, not a provider replay, and not a quiet work turn (O-29).
            self.turn_loop.input();
            self.user_typed = true;
            input.write(host);
        }
    }
}

impl WorkspaceRuntime {
    /// Deliver user input in arrival order, e.g. a paste followed by Enter reaches the same
    /// provider. The node holds the input until it takes it ([`LiveNode::release_input`]).
    pub(in crate::workspace::nmk) fn nmk_input(
        &mut self,
        path: &Path,
        id: &str,
        kind: AgentKind,
        input: NmkInput,
    ) {
        // gsdv's record of what the user said to an N (the feed's 原话), the same for every
        // provider.
        if self
            .nmk_view(path)
            .and_then(|view| view.live.get(id))
            .is_some_and(|live| live.kind == kind)
        {
            self.nmk_note_said(path, id, &input);
        }
        if let Some(live) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
            .filter(|live| live.kind == kind)
        {
            live.input.push(input);
            live.release_input();
        }
    }
}
