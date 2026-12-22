//! Program Status Protocol (OSC 7501, revision 0.4): what the program in a terminal says it is
//! doing. Codex and Claude Code both send it. This is the only reader: it takes the raw PTY bytes
//! and keeps the terminal's records (the program itself, and what it lists below itself, by id).
//! Spec: <https://www.superlogical.com/rex/docs/build/program-status>
use crate::data::WorkspaceActivity;
use memchr::memmem::Finder;
use std::sync::LazyLock;

/// How every report starts.
const INTRO: &[u8] = b"\x1b]7501;";
/// Longest whole sequence taken; a longer one is dropped.
const MAX_SEQUENCE: usize = 4096;
/// Most records kept; the one updated longest ago goes first.
const MAX_RECORDS: usize = 256;
/// Substring search for [`INTRO`], built once.
static FIND_INTRO: LazyLock<Finder<'static>> = LazyLock::new(|| Finder::new(INTRO));

/// What reading some bytes led to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusSignal {
    /// The program's state changed, e.g. Idle -> Busy.
    Activity(WorkspaceActivity),
    /// Whether something it lists below itself is at work changed, e.g. Claude's background agent
    /// started -> true.
    Children(bool),
    /// The program asked whether the protocol is supported: write this back to it.
    Reply(String),
}

/// A record's `state` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// At rest, waiting for the next instruction.
    Idle,
    /// Running.
    Working,
    /// Finished, the result not looked at yet.
    Done,
    /// Cannot go on until the user does something.
    Blocked,
    /// Failed and stopped.
    Error,
}

/// The reader of one terminal.
#[derive(Debug, Default)]
pub struct ProgramStatus {
    /// Bytes of a report not finished yet, from its ESC on; empty outside one.
    held: Vec<u8>,
    /// Records by id ("" is the program itself), the last updated one at the end.
    records: Vec<(String, State)>,
    /// The state last signalled; None before the first one.
    shown: Option<WorkspaceActivity>,
    /// The last signalled `Children`.
    children: bool,
}

impl ProgramStatus {
    /// Read the next PTY bytes; a report may be cut anywhere. Bytes without a report cost one
    /// substring search.
    /// Example: "…\x1b]7501;state=wor" then "king:app=codex\x1b\\" -> [], [Activity(Busy)].
    pub fn read(&mut self, bytes: &[u8]) -> Vec<StatusSignal> {
        let mut signals = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            if self.held.is_empty() {
                let rest = &bytes[at..];
                let Some(start) = FIND_INTRO.find(rest) else {
                    let cut = (1..INTRO.len())
                        .rev()
                        .find(|len| rest.ends_with(&INTRO[..*len]));
                    self.held.extend_from_slice(&INTRO[..cut.unwrap_or(0)]);
                    break;
                };
                self.held.extend_from_slice(INTRO);
                at += start + INTRO.len();
                continue;
            }
            let byte = bytes[at];
            if self.held.len() < INTRO.len() {
                if byte == INTRO[self.held.len()] {
                    self.held.push(byte);
                    at += 1;
                } else {
                    // Not a report after all; this byte may start one.
                    self.held.clear();
                }
                continue;
            }
            at += 1;
            let after_escape = self.held.last() == Some(&0x1b);
            match byte {
                b'\\' if after_escape => {
                    self.held.pop();
                    self.finish("\x1b\\", &mut signals);
                }
                // ESC and anything else ends the string: another sequence began.
                _ if after_escape => {
                    self.held.clear();
                    self.held.push(0x1b);
                    at -= 1;
                }
                0x07 => self.finish("\x07", &mut signals),
                // CAN and SUB abort a control string.
                0x18 | 0x1a => self.held.clear(),
                _ if self.held.len() >= MAX_SEQUENCE => self.held.clear(),
                _ => self.held.push(byte),
            }
        }
        signals
    }

    /// Apply the finished report in `held`, which `end` closed.
    /// Example: held "\x1b]7501;?" -> Reply("\x1b]7501;?:states=…").
    fn finish(&mut self, end: &str, signals: &mut Vec<StatusSignal>) {
        let held = std::mem::take(&mut self.held);
        let body = String::from_utf8_lossy(&held[INTRO.len()..]);
        if body == "?" {
            signals.push(StatusSignal::Reply(format!(
                "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth{end}"
            )));
            return;
        }
        if !self.apply(&body) {
            return;
        }
        let activity = self.activity();
        if self.shown != Some(activity) {
            self.shown = Some(activity);
            signals.push(StatusSignal::Activity(activity));
        }
        let children = self
            .records
            .iter()
            .any(|(id, state)| !id.is_empty() && *state == State::Working);
        if self.children != children {
            self.children = children;
            signals.push(StatusSignal::Children(children));
        }
    }

    /// Put one report's record in place; false when the report is ignored.
    /// Example: "state=blocked:kind=permission:id=startup/trust" -> record startup/trust Blocked;
    /// "state=napping" -> false.
    fn apply(&mut self, body: &str) -> bool {
        let value = |key: &str| {
            body.split(':')
                .filter_map(|pair| pair.split_once('='))
                .filter(|(name, _)| name.trim() == key)
                .map(|(_, value)| value.trim())
                .next_back()
        };
        let id = value("id").unwrap_or("");
        if !id.is_empty() && !valid_id(id) {
            return false;
        }
        let state = match value("state") {
            Some("idle") => State::Idle,
            Some("working") => State::Working,
            Some("done") => State::Done,
            Some("blocked") => State::Blocked,
            Some("error") => State::Error,
            Some("clear") => {
                self.records.retain(|(other, _)| !within(other, id));
                return true;
            }
            _ => return false,
        };
        self.records.retain(|(other, _)| other != id);
        if self.records.len() == MAX_RECORDS {
            self.records.remove(0);
        }
        self.records.push((id.to_owned(), state));
        true
    }

    /// The program's state from its records: blocked anywhere below it needs the user; else its
    /// own record says; without one it just runs.
    /// Example: {"": Working, "eu-west": Blocked} -> Waiting; {} -> Running.
    fn activity(&self) -> WorkspaceActivity {
        if self
            .records
            .iter()
            .any(|(_, state)| *state == State::Blocked)
        {
            return WorkspaceActivity::Waiting;
        }
        match self.records.iter().find(|(id, _)| id.is_empty()) {
            Some((_, State::Working)) => WorkspaceActivity::Busy,
            Some((_, State::Error)) => WorkspaceActivity::Error,
            Some(_) => WorkspaceActivity::Idle,
            None => WorkspaceActivity::Running,
        }
    }
}

/// Whether `id` is a record path of the spec. Example: "startup/trust" -> true; "a//b" -> false.
fn valid_id(id: &str) -> bool {
    id.len() <= 128
        && id.split('/').count() <= 8
        && id.split('/').all(|segment| {
            (1..=32).contains(&segment.len())
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_.+-".contains(&byte))
        })
}

/// Whether record `id` is `parent` or below it ("" is above all).
/// Example: ("build/test", "build") -> true; ("builder", "build") -> false.
fn within(id: &str, parent: &str) -> bool {
    parent.is_empty()
        || id
            .strip_prefix(parent)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[cfg(test)]
#[path = "program_status_test.rs"]
mod program_status_test;
