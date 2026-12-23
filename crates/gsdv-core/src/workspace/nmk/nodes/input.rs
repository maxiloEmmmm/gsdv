//! The single entry for user input to NMK terminals: both frontends queue
//! `RuntimeEvent::Input`; the agent holds it until its CLI reads keys itself
//! ([`LiveNode::release_input`]).
use super::*;

/// User input addressed to one NMK agent's terminal.
#[derive(Debug, Clone)]
pub enum NmkInput {
    /// Bytes produced by the frontend's native key encoder, e.g. `b"done\r"`.
    Keys(Vec<u8>),
    /// Literal paste text, encoded later with the child's terminal mode.
    Paste(String),
    /// A quick reply: paste the text, then submit it, e.g. "继续".
    Reply(String),
    /// A clicked 待确认 item's text: pasted and submitted like a reply, but a later click
    /// replaces it while it is still held, e.g. "Read this first: /…/say/d155.md".
    Pending(String),
}

impl NmkInput {
    /// Write the input to a live PTY. Example: Reply("ok") -> paste "ok" + Enter.
    fn write(self, host: &mut WorkspaceTerminalHost) {
        match self {
            Self::Keys(bytes) => host.write_bytes(&bytes),
            Self::Paste(text) => host.paste_text(&text),
            Self::Reply(text) | Self::Pending(text) => {
                host.paste_text(&text);
                host.submit_current_input();
            }
        }
    }
}

impl LiveNode {
    /// Hand held input to the terminal in arrival order once the CLI reads keys itself (it
    /// left canonical mode); an exited process drops it. Example: "hi" + Enter typed while the
    /// PTY opens -> both written once the CLI is up.
    pub(super) fn release_input(&mut self) {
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
        for input in self.input.drain(..) {
            input.write(host);
        }
        // The user's input feeds the next turn: that turn is not a spin.
        self.turns.input();
    }
}

impl WorkspaceRuntime {
    /// Deliver user input in arrival order, e.g. a paste followed by Enter reaches the same
    /// process. The agent holds the input until it takes it ([`LiveNode::release_input`]); of
    /// the 待确认 clicks held meanwhile only the last stays (docs/nmk-v2.md §6).
    /// Example: held [Pending d1, "hi"], then Pending d2 -> ["hi", Pending d2].
    pub(in crate::workspace::nmk) fn nmk_input(
        &mut self,
        path: &Path,
        id: &str,
        kind: AgentKind,
        input: NmkInput,
    ) {
        // gsdv's record of what the user said to an N or a main dialogue (the feed's 原话).
        if let Some(role) = self
            .nmk_view(path)
            .and_then(|view| view.live.get(id))
            .filter(|live| live.kind == kind)
            .map(|live| live.role)
        {
            self.nmk_note_said(path, id, role, &input);
        }
        if let Some(live) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
            .filter(|live| live.kind == kind)
        {
            // Typing counts as use: an N or main dialogue being typed into is not idle.
            live.active_at = std::time::Instant::now();
            if matches!(input, NmkInput::Pending(_)) {
                live.input
                    .retain(|held| !matches!(held, NmkInput::Pending(_)));
            }
            live.input.push(input);
            live.release_input();
        }
    }
}
