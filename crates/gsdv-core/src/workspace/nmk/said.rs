//! What the user said to each N and main dialogue (the agents that write documents), from
//! gsdv's own record of the input (the one entry both frontends use, for Codex and Claude
//! alike): the characters of the lines the user submitted since that agent's previous spec
//! commit. The document change feed sets them against what the commit wrote
//! ([`crate::nmk_doc_change::Growth`]).
use super::*;
use crate::nmk_keys::{self, Key};
use crate::nmk_ledger::AgentRole;

/// One agent's record: the line being typed and the characters submitted since its last
/// spec commit, e.g. {line: "测试机换", chars: 38}.
#[derive(Debug, Default)]
pub struct Said {
    /// Bytes of the prompt line not submitted yet, e.g. "测试机换".
    line: Vec<u8>,
    /// Characters (whitespace not counted) of the lines submitted since the last spec commit.
    chars: u64,
}

impl Said {
    /// Apply one input: bytes extend the line, Erase drops its last character, Clear empties
    /// it, Enter submits it; a paste or quick reply is text (a quick reply also submits).
    /// Example: Keys("lab-b\r") -> chars += 5.
    fn note(&mut self, input: &NmkInput) {
        match input {
            NmkInput::Keys(bytes) => {
                for key in nmk_keys::keys(bytes) {
                    match key {
                        Key::Byte(byte) => self.line.push(byte),
                        Key::Erase => {
                            // Pop one whole UTF-8 character.
                            while let Some(byte) = self.line.pop() {
                                if byte & 0xc0 != 0x80 {
                                    break;
                                }
                            }
                        }
                        Key::Clear => self.line.clear(),
                        Key::Enter => self.submit(),
                        Key::Other => {}
                    }
                }
            }
            NmkInput::Paste(text) => self.line.extend_from_slice(text.as_bytes()),
            NmkInput::Reply(text) => {
                self.line.extend_from_slice(text.as_bytes());
                self.submit();
            }
            // gsdv's own words; the Enter after them submits what the user typed before.
            NmkInput::Pending { .. } => self.submit(),
        }
    }

    /// Count the line as said and start a new one. Example: "换 lab-b" -> chars += 6.
    fn submit(&mut self) {
        let line = String::from_utf8_lossy(&self.line);
        self.chars += crate::nmk_doc_change::chars(&line) as u64;
        self.line.clear();
    }
}

impl WorkspaceRuntime {
    /// Record user input addressed to agent `id` of `role` (called by the input entry); only
    /// an N or a main dialogue writes documents, so other roles are not counted.
    /// Example: the user types "测试机换 lab-b" + Enter to n1 -> 10 more.
    pub(super) fn nmk_note_said(
        &mut self,
        path: &Path,
        id: &str,
        role: AgentRole,
        input: &NmkInput,
    ) {
        if !matches!(role, AgentRole::N | AgentRole::Main) {
            return;
        }
        if let Some(view) = self.nmk_view_mut(path) {
            view.said.entry(id.to_owned()).or_default().note(input);
        }
    }

    /// The characters the user submitted to agent `id` since its previous spec commit,
    /// starting a new count (a spec commit of that agent takes it). Example: 38 after one
    /// sentence; 0 for a second commit in the same turn.
    pub(super) fn nmk_take_said(&mut self, path: &Path, id: &str) -> u64 {
        self.nmk_view_mut(path)
            .and_then(|view| view.said.get_mut(id))
            .map_or(0, |said| std::mem::take(&mut said.chars))
    }
}
