//! Locate transaction boundaries in the operating system's ordered IME events.

use egui::{Event, ImeEvent};

/// The final candidate state for a frame, e.g. a commit may be followed by a new preedit.
#[derive(Default, Eq, PartialEq)]
pub(super) enum Candidate {
    /// No event changed the candidate in this frame.
    #[default]
    Unchanged,
    /// The native selection currently covers the visible preedit string.
    Editing,
    /// The candidate was accepted or dismissed.
    Closed,
}

/// Describes which part of the native buffer is committed, e.g. `Commit(中), Preedit(wen)`.
#[derive(Default)]
pub(super) struct ImeFrame {
    /// True when a nonempty candidate was accepted at any point during the frame.
    pub committed: bool,
    /// The status of the most recent candidate at the end of the native event batch.
    pub candidate: Candidate,
}

impl ImeFrame {
    /// Scans ordered backend input, e.g. `Commit(你), Preedit(hao)` reports commit + editing.
    pub fn from_events(events: &[Event]) -> Self {
        let mut frame = Self::default();
        for event in events {
            match event {
                Event::Ime(ImeEvent::Preedit { text, .. } | ImeEvent::Commit(text))
                    if text.is_empty() =>
                {
                    frame.candidate = Candidate::Closed;
                }
                Event::Ime(ImeEvent::Preedit { text, .. }) if text != "\n" && text != "\r" => {
                    frame.candidate = Candidate::Editing;
                }
                Event::Ime(ImeEvent::Commit(text)) if text != "\n" && text != "\r" => {
                    frame.committed = true;
                    frame.candidate = Candidate::Closed;
                }
                #[allow(deprecated)]
                Event::Ime(ImeEvent::Disabled) => frame.candidate = Candidate::Closed,
                _ => {}
            }
        }
        frame
    }
}

/// Temporarily filters a matching `Text` echo immediately adjacent to its IME commit.
/// Example: `Commit(中), Text(中), Text(!)` becomes `Commit(中), Text(!)` for this editor only.
pub(super) fn without_commit_echo(events: &[Event]) -> Option<Vec<Event>> {
    let mut echoes = Vec::new();
    let mut index = 0;
    while let Some([first, second]) = events.get(index..).and_then(|rest| rest.first_chunk::<2>()) {
        match (first, second) {
            (Event::Ime(ImeEvent::Commit(commit)), Event::Text(text)) if commit == text => {
                echoes.push(index + 1);
            }
            (Event::Text(text), Event::Ime(ImeEvent::Commit(commit))) if commit == text => {
                echoes.push(index);
            }
            _ => {
                index += 1;
                continue;
            }
        }
        // Each commit explains at most one echo. A second equal Text may be genuine input.
        index += 2;
    }
    if echoes.is_empty() {
        return None;
    }
    let mut echoes = echoes.into_iter().peekable();
    Some(
        events
            .iter()
            .enumerate()
            .filter_map(|(i, event)| {
                if echoes.next_if_eq(&i).is_some() {
                    None
                } else {
                    Some(event.clone())
                }
            })
            .collect(),
    )
}
