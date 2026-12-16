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

    /// The prompt edits this input makes. Example: Reply("done") -> d,o,n,e,Enter.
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

/// User input a node holds until it takes it, e.g. Enter pressed while Codex runs its startup
/// `nmk connect` turn.
pub(super) struct HeldInput {
    /// What reaches the terminal.
    input: NmkInput,
    /// The user's own typing; false for the erasure of a `done` gsdv took itself (O-35).
    typed: bool,
}

/// Backspace as the provider CLIs read it (DEL), used to erase a line gsdv took over.
const ERASE: u8 = 0x7f;

/// Keyboard bytes without their final submit key, e.g. `b"done\r"` -> `b"done"`,
/// `b"\x1b[13u"` -> `b""` (kitty Enter).
fn without_submit(bytes: &[u8]) -> &[u8] {
    match bytes.last() {
        Some(b'\r' | b'\n') => &bytes[..bytes.len() - 1],
        Some(b'u') => bytes
            .iter()
            .rposition(|byte| *byte == 0x1b)
            .map_or(bytes, |at| &bytes[..at]),
        _ => bytes,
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
    /// drops it. A typed Enter counts here, where it reaches the provider: idle, it opens a user
    /// turn; during a turn the provider queues it for the next one.
    /// Example: "hi" typed and Enter pressed during `nmk connect` -> "hi" written at once, Enter
    /// at the end of that turn, and the turn it opens is the user's.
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
                .position(|held| held.input.keys().contains(&Key::Enter))
                .unwrap_or(self.input.len())
        };
        for HeldInput { input, typed } in self.input.drain(..ready) {
            if typed {
                // New human input, not a provider replay, and not a quiet work turn (O-29).
                self.turns_without_input = 0;
                self.user_typed = true;
                if input.keys().contains(&Key::Enter) {
                    if self.busy {
                        self.queued_enter_at = Some(Instant::now());
                        self.queued_enter_wall = Some(chrono::Utc::now());
                    } else {
                        self.user_enter_at = Some(Instant::now());
                    }
                }
            }
            input.write(host);
        }
    }
}

impl WorkspaceRuntime {
    /// Observe and deliver user input in arrival order, e.g. a paste followed by Enter
    /// reaches the same provider, and `done` + Enter confirms N's pending items: gsdv takes
    /// that line itself, busy or not, and erases it from the prompt instead of submitting it
    /// (O-35). Any line sent makes an N attended, e.g. "看看" + Enter -> its spec edits commit.
    /// The node holds the input until it takes it ([`LiveNode::release_input`]).
    pub(in crate::workspace::nmk) fn nmk_input(
        &mut self,
        path: &Path,
        id: &str,
        kind: AgentKind,
        input: NmkInput,
    ) {
        if !self
            .nmk_view(path)
            .and_then(|v| v.live.get(id))
            .is_some_and(|n| n.kind == kind)
        {
            return;
        }
        let keys = input.keys();
        let taken = self.nmk_observe_draft_keys(path, id, kind, &keys);
        // A `done` gsdv runs itself: the typed characters are erased, nothing is submitted.
        let held = match (taken, input) {
            (Some(erase), NmkInput::Keys(bytes)) => {
                let mut kept = without_submit(&bytes).to_vec();
                kept.extend(std::iter::repeat_n(ERASE, erase));
                Some(HeldInput {
                    input: NmkInput::Keys(kept),
                    typed: false,
                })
            }
            (Some(_), NmkInput::Reply(_)) => None,
            (_, input) => Some(HeldInput {
                input,
                typed: taken.is_none(),
            }),
        };
        // The user sent this N a line (a message, a quick reply, `done`): its turns act for the
        // user from now on. Keys without Enter (typing, scrolling, Esc) send nothing yet.
        if keys.contains(&Key::Enter)
            && let Some(index) = self.slot_index_by_path(path)
        {
            self.nmk_attend(index, id);
        }
        if let Some(live) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
        {
            live.input.extend(held);
            live.release_input();
        }
        if taken.is_some() {
            self.nmk_confirm_drafts(path, id, None, super::super::draft::CONFIRM_WORD);
        }
    }
}
