//! The single entry for user input to NMK terminals: both frontends queue
//! `RuntimeEvent::Input`, and the drain observes it before writing to the PTY.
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
    pub(super) fn write(self, host: &mut WorkspaceTerminalHost) {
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

impl WorkspaceRuntime {
    /// Observe and deliver user input in arrival order, e.g. a paste followed by Enter
    /// reaches the same provider, and `done` + Enter confirms N's pending items: gsdv takes
    /// that line itself, busy or not, and erases it from the prompt instead of submitting it
    /// (O-35). Any line sent makes an N attended, e.g. "看看" + Enter -> its spec edits commit.
    pub(in crate::workspace::nmk) fn nmk_input(
        &mut self,
        path: &Path,
        id: &str,
        kind: AgentKind,
        input: NmkInput,
    ) {
        let Some(busy) = self
            .nmk_view(path)
            .and_then(|v| v.live.get(id))
            .filter(|n| n.kind == kind)
            .map(|n| n.busy)
        else {
            return;
        };
        let keys = input.keys();
        let taken = self.nmk_observe_draft_keys(path, id, kind, &keys);
        let entered = taken.is_none() && keys.contains(&Key::Enter);
        // A `done` gsdv runs itself: the typed characters are erased, nothing is submitted.
        let input = match (taken, input) {
            (Some(erase), NmkInput::Keys(bytes)) => {
                let mut kept = without_submit(&bytes).to_vec();
                kept.extend(std::iter::repeat_n(ERASE, erase));
                Some(NmkInput::Keys(kept))
            }
            (Some(_), NmkInput::Reply(_)) => None,
            (_, input) => Some(input),
        };
        // The user sent this N a line (a message, a quick reply, `done`): its turns act for the
        // user from now on. Keys without Enter (typing, scrolling, Esc) send nothing yet.
        if keys.contains(&Key::Enter)
            && let Some(index) = self.slot_index_by_path(path)
        {
            self.nmk_attend(index, id);
        }
        let Some(live) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
        else {
            return;
        };
        // Enter while a turn runs (gsdv's `nmk connect`, a digest) is queued by the provider
        // and opens the next turn; that turn counts as the user's once it starts.
        if entered && !busy {
            live.user_enter_at = Some(Instant::now());
        } else if entered {
            live.queued_enter_at = Some(Instant::now());
            live.queued_enter_wall = Some(chrono::Utc::now());
        }
        if let Some(input) = input {
            if let Some(host) = &mut live.host {
                if !host.has_exited() {
                    input.write(host)
                }
            } else {
                live.input.push(input)
            }
        }
        if taken.is_some() {
            self.nmk_confirm_drafts(path, id, None, super::super::draft::CONFIRM_WORD);
            return;
        }
        // A human turn is new input, not a provider replay.
        self.nmk_user_input(path, id);
    }
}
