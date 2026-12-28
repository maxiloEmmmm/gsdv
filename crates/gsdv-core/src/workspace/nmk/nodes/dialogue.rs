//! What is typed into one agent's dialogue, in order. The user's own keys go on as soon as the CLI
//! reads keys, also into a dialog it shows before its prompt. A line gsdv submits (a quick reply,
//! the file of 待确认 items) waits until the CLI is at its prompt: a CLI that resumes a long session
//! reads keys seconds before that, and text and Enter arriving together there are both taken as text.
//! Then its text is written, Enter only once the terminal shows it, and the turn it begins is
//! looked for: without one Enter goes once more, then the user is told.
//!
//! At its prompt is what the CLI says itself: bracketed paste is on and it reports a state
//! (OSC 7501), which Claude does only after it read the terminal's answer from its input; Codex
//! reports from its first frame, so its composer must be drawn too. [`SILENT`] covers a CLI that
//! says nothing.
use super::NmkInput;
use crate::data::WorkspaceActivity;
use crate::nmk_keys::{self, Key};
use crate::workspace::terminal_host::WorkspaceTerminalHost;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How long a CLI that reads keys but never says it is at its prompt keeps lines waiting, e.g. an
/// old CLI without OSC 7501.
const SILENT: Duration = Duration::from_secs(10);
/// How long the terminal may take to show a line's text before Enter goes anyway, e.g. a long
/// reply the CLI folds into "[Pasted text #1]".
const UNSHOWN: Duration = Duration::from_secs(1);
/// How long after Enter a turn may take to begin before the line counts as not submitted.
const NO_TURN: Duration = Duration::from_secs(3);
/// Characters of a line's end looked for on the screen, e.g. "say/n9-d63.md".
const TAIL: usize = 24;

/// A line on its way: written, then submitted.
struct Line {
    /// Its end without white space, as looked for on the screen, e.g. "…/say/n9-d63.md".
    tail: String,
    /// How often the screen had `tail` before it was written, e.g. 0.
    before: usize,
    /// The 待确认 items it brings, e.g. ["d63"]; empty for a quick reply.
    ids: Vec<String>,
    /// Whether a turn has to follow: not for a command of the CLI ("/clear").
    turn: bool,
    /// The user has text in the prompt beside it: Enter is not repeated.
    draft: bool,
    /// Where it stands.
    stage: Stage,
    /// When it came to `stage`.
    since: Instant,
}

/// The stages of a [`Line`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Its text is written, Enter is not.
    Written,
    /// Enter went out, `again` for the second time.
    Entered { again: bool },
}

/// What came of a look at the dialogue.
#[derive(Default)]
pub(super) struct Progress {
    /// The 待确认 items its session has now, e.g. ["d63"].
    pub(super) told: Vec<String>,
    /// The end of a line that began no turn, e.g. "…/say/n9-d63.md".
    pub(super) stuck: Option<String>,
    /// Input went out: the next turn has something to work on.
    pub(super) wrote: bool,
}

/// The input of one agent process and where it stands. Example: started 2 s ago, a quick reply held.
pub(super) struct Dialogue {
    /// Input the process has not got yet, oldest first.
    held: VecDeque<NmkInput>,
    /// The line being typed.
    line: Option<Line>,
    /// 待确认 items named by the prompt it was launched with, until it took that.
    launched_with: Vec<String>,
    /// Since when the CLI reads keys; None before.
    reads: Option<Instant>,
    /// It was at its prompt once.
    open: bool,
    /// The user typed text they have not submitted.
    draft: bool,
    /// A look at it is on its way ([`super::RuntimeEvent::DialogueDue`]).
    pub(super) looking: bool,
}

impl Dialogue {
    /// The dialogue of a process about to start, whose first prompt names the items `launched_with`.
    /// Example: ["d1"] -> d1 is told once the process took the prompt.
    pub(super) fn new(launched_with: Vec<String>) -> Self {
        Self {
            held: VecDeque::new(),
            line: None,
            launched_with,
            reads: None,
            open: false,
            draft: false,
            looking: false,
        }
    }

    /// Add one input at the end. Example: Reply("继续") -> held until the CLI is at its prompt.
    pub(super) fn push(&mut self, input: NmkInput) {
        self.held.push_back(input);
    }

    /// Whether nothing is on its way. Example: a reply waiting for its turn -> false.
    pub(super) fn idle(&self) -> bool {
        self.held.is_empty() && self.line.is_none()
    }

    /// The process took its launch prompt (its first turn began or its session registered): the items
    /// it named, once. Example: ["d1"] -> ["d1"], then [].
    pub(super) fn took_launch(&mut self) -> Vec<String> {
        std::mem::take(&mut self.launched_with)
    }

    /// Move the input on as far as the terminal is. An exited process drops it.
    /// Example: Reply("继续") while Claude resumes -> nothing; at its prompt -> the text; shown ->
    /// Enter; its turn began -> idle.
    pub(super) fn advance(&mut self, host: &mut WorkspaceTerminalHost) -> Progress {
        let mut progress = Progress::default();
        if host.has_exited() {
            self.held.clear();
            self.line = None;
            return progress;
        }
        if self.idle() || !host.input_ready() {
            return progress;
        }
        self.reads.get_or_insert_with(Instant::now);
        loop {
            if self.line.is_some() {
                self.pass_keys(host, &mut progress);
                if !self.line_done(host, &mut progress) {
                    return progress;
                }
                continue;
            }
            match self.held.front() {
                None => return progress,
                Some(NmkInput::Reply(text)) if text.is_empty() => {
                    self.held.pop_front();
                    host.submit_current_input();
                    self.draft = false;
                    progress.wrote = true;
                }
                Some(NmkInput::Keys(_) | NmkInput::Paste(_)) => {
                    let input = self.held.pop_front();
                    self.write_users(input, host, &mut progress);
                }
                Some(NmkInput::Reply(_) | NmkInput::Pending { .. }) => {
                    if !self.takes_line(host) {
                        self.pass_keys(host, &mut progress);
                        return progress;
                    }
                    self.write_line(host, &mut progress);
                }
            }
        }
    }

    /// Whether the line in front can be typed now: the CLI is at its prompt, and gsdv's own line
    /// not into a question the CLI has open. Example: Codex still loading its thread -> false.
    fn takes_line(&mut self, host: &WorkspaceTerminalHost) -> bool {
        let activity = host.activity();
        let waiting = activity == WorkspaceActivity::Waiting;
        if !self.open {
            let says = !matches!(
                activity,
                WorkspaceActivity::Running | WorkspaceActivity::Unknown
            );
            let ready = says && host.bracketed_paste() && host.ready_for_remote_input();
            let silent = self.reads.is_some_and(|at| at.elapsed() >= SILENT);
            self.open = !waiting && (ready || silent && host.bracketed_paste());
            // Not even bracketed paste: no such CLI is known, but nothing waits for ever.
            self.open |= !waiting && self.reads.is_some_and(|at| at.elapsed() >= 2 * SILENT);
        }
        let own = matches!(self.held.front(), Some(NmkInput::Pending { .. }));
        self.open && !(own && waiting)
    }

    /// Write the text of the line in front. Example: Pending{"Read this first: …", ["d1"]} -> pasted.
    fn write_line(&mut self, host: &mut WorkspaceTerminalHost, progress: &mut Progress) {
        let (text, ids) = match self.held.pop_front() {
            Some(NmkInput::Reply(text)) => (text, Vec::new()),
            Some(NmkInput::Pending { line, ids }) => (line, ids),
            _ => return,
        };
        let solid: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
        let tail: String = solid[solid.len().saturating_sub(TAIL)..].iter().collect();
        self.line = Some(Line {
            before: shown(host, &tail),
            tail,
            ids,
            turn: !text.trim_start().starts_with(['/', '!']),
            draft: self.draft,
            stage: Stage::Written,
            since: Instant::now(),
        });
        host.paste_text(&text);
        progress.wrote = true;
    }

    /// Take the line one step on; true when it is done with. Example: written and shown -> Enter,
    /// false; a turn began -> true and its items told; none after two Enters -> true and `stuck`.
    fn line_done(&mut self, host: &mut WorkspaceTerminalHost, progress: &mut Progress) -> bool {
        let Some(line) = self.line.as_mut() else {
            return true;
        };
        let activity = host.activity();
        let elapsed = line.since.elapsed();
        let done = match line.stage {
            Stage::Written => {
                if shown(host, &line.tail) <= line.before && elapsed < UNSHOWN {
                    return false;
                }
                host.submit_current_input();
                self.draft = false;
                line.stage = Stage::Entered { again: false };
                line.since = Instant::now();
                // In a turn the CLI queues it, and one that reports nothing cannot be asked.
                !line.turn || activity.in_turn() || activity == WorkspaceActivity::Running
            }
            Stage::Entered { .. } if activity.in_turn() => true,
            Stage::Entered { .. } if elapsed < NO_TURN => return false,
            Stage::Entered { again } => {
                if again || line.draft || shown(host, &line.tail) == 0 {
                    progress.stuck = Some(line.tail.clone());
                    self.line = None;
                    return true;
                }
                host.submit_current_input();
                line.stage = Stage::Entered { again: true };
                line.since = Instant::now();
                return false;
            }
        };
        if done && let Some(line) = self.line.take() {
            progress.told.extend(line.ids);
        }
        done
    }

    /// The agent began a turn: a submitted line is what began it, also when the turn is over before
    /// the next look. Example: Enter sent, Busy -> its items are told.
    pub(super) fn turn_began(&mut self) -> Vec<String> {
        let mut told = self.took_launch();
        let entered = self
            .line
            .take_if(|line| matches!(line.stage, Stage::Entered { .. }));
        told.extend(entered.into_iter().flat_map(|line| line.ids));
        told
    }

    /// Write the user's keys and pastes past a waiting line, but not between its text and its Enter.
    /// Someone typing after the Enter sees the dialogue: the line is theirs. Example: a login dialog
    /// before the prompt, a reply held -> the keys answer the dialog.
    fn pass_keys(&mut self, host: &mut WorkspaceTerminalHost, progress: &mut Progress) {
        if self
            .line
            .as_ref()
            .is_some_and(|line| line.stage == Stage::Written)
        {
            return;
        }
        let (users, rest) = std::mem::take(&mut self.held)
            .into_iter()
            .partition::<VecDeque<_>, _>(|input| {
                matches!(input, NmkInput::Keys(_) | NmkInput::Paste(_))
            });
        self.held = rest;
        for input in users {
            if typed(&input)
                && let Some(line) = self.line.take()
            {
                progress.told.extend(line.ids);
            }
            self.write_users(Some(input), host, progress);
        }
    }

    /// Write keys or a paste of the user. Example: Keys("hi") -> written, a draft; "\r" -> none left.
    fn write_users(
        &mut self,
        input: Option<NmkInput>,
        host: &mut WorkspaceTerminalHost,
        progress: &mut Progress,
    ) {
        match input {
            Some(NmkInput::Keys(bytes)) => {
                for key in nmk_keys::keys(&bytes) {
                    match key {
                        Key::Byte(_) => self.draft = true,
                        Key::Enter | Key::Clear => self.draft = false,
                        Key::Erase | Key::Other => {}
                    }
                }
                host.write_bytes(&bytes);
            }
            Some(NmkInput::Paste(text)) => {
                self.draft = true;
                host.paste_text(&text);
            }
            _ => return,
        }
        progress.wrote = true;
    }
}

/// Whether the user's input changes the prompt. Example: "a", Enter, a paste -> true; an arrow or the
/// mouse wheel -> false.
fn typed(input: &NmkInput) -> bool {
    match input {
        NmkInput::Keys(bytes) => nmk_keys::keys(bytes)
            .iter()
            .any(|key| !matches!(key, Key::Other)),
        _ => true,
    }
}

/// How often the screen has `tail`, white space (and so line breaks) left out. Example: "Read this
/// first: …/n9-\nd63.md" and "/n9-d63.md" -> 1.
fn shown(host: &WorkspaceTerminalHost, tail: &str) -> usize {
    host.visible_solid_text().matches(tail).count()
}
