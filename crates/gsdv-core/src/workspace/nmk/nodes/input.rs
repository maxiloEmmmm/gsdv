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
    /// gsdv's line naming the file with the agent's 待确认 items: pasted and submitted like a reply.
    Pending {
        /// E.g. "Read this first: /…/say/n3-d1-d4.md".
        line: String,
        /// The items in it, e.g. ["d1", "d4"].
        ids: Vec<String>,
    },
}

impl NmkInput {
    /// Write the input to a live PTY. Example: Reply("ok") -> paste "ok" + Enter.
    fn write(self, host: &mut WorkspaceTerminalHost) {
        match self {
            Self::Keys(bytes) => host.write_bytes(&bytes),
            Self::Paste(text) => host.paste_text(&text),
            Self::Reply(text) | Self::Pending { line: text, .. } => {
                host.paste_text(&text);
                host.submit_current_input();
            }
        }
    }
}

impl LiveNode {
    /// Hand held input to the terminal in arrival order once the CLI reads keys itself (it
    /// left canonical mode); an exited process drops it. Example: "hi" + Enter typed while the
    /// PTY opens -> both written once the CLI is up. Returns the 待确认 items it now has.
    #[must_use]
    pub(super) fn release_input(&mut self) -> Vec<String> {
        let mut told = Vec::new();
        let Some(host) = self.host.as_mut() else {
            return told;
        };
        if host.has_exited() {
            self.input.clear();
            return told;
        }
        if self.input.is_empty() || !host.input_ready() {
            return told;
        }
        for input in self.input.drain(..) {
            if let NmkInput::Pending { ids, .. } = &input {
                told.extend(ids.iter().cloned());
            }
            input.write(host);
        }
        // The user's input feeds the next turn: that turn is not a spin.
        self.turns.input();
        told
    }
}

impl WorkspaceRuntime {
    /// Deliver user input in arrival order, e.g. a paste followed by Enter reaches the same
    /// process. The agent holds the input until it takes it ([`LiveNode::release_input`]).
    /// Example: "hi" while the CLI starts, then Enter -> both written once it reads keys.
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
        let Some(live) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
            .filter(|live| live.kind == kind)
        else {
            return;
        };
        // Typing counts as use: an N or main dialogue being typed into is not idle.
        live.active_at = std::time::Instant::now();
        live.input.push(input);
        let told = live.release_input();
        self.nmk_note_told(path, id, told);
    }

    /// Agent `id`'s dialogue was given these 待确认 items: its session has them from now on.
    /// Example: ("n3", ["d1", "d4"]) -> opening n3 again brings neither.
    pub(super) fn nmk_note_told(&mut self, path: &Path, id: &str, told: Vec<String>) {
        if told.is_empty() {
            return;
        }
        if let Some(index) = self.slot_index_by_path(path)
            && let Ok(ledger) = self.nmk_ledger_mut(index)
        {
            ledger.note_told(id, told);
        }
    }
}
