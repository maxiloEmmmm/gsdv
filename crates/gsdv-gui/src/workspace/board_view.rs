//! What the app keeps of the drawing boards (```` ```svg ````) of a document or a panel's text, across
//! frames and new versions of the text; it belongs to its `MarkdownCharts`:
//!
//! - where each board is looked at (zoom, place): changed only by `MarkdownChartCommand::BoardView`;
//! - what is on the screen of it ([`Shown`]): the version, and the way there from the one before. The
//!   drawing path keeps it, as with the animations of diagrams; it starts no work.
//!
//! A board is the same one as before when its fence is unchanged, or when it stands in the place of a
//! rewritten one (`markdoc::fence::pair_blocks`); then it keeps its view and moves to the new version.
use crate::workspace::markdown_board::{BoardBlock, BoardRef, collect_boards};
use crate::workspace::markdown_preview::MarkdownBlock;
use eguidiagram::view::Browse;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use svgboard::play::{DURATION_MS, Play, ease};

/// A board on the screen.
#[derive(Debug)]
pub(crate) struct Shown {
    /// The layers to draw.
    pub play: Play<BoardRef>,
    /// When the present change began; None at rest.
    begun: Option<Instant>,
}

impl Shown {
    /// A board shown for the first time: it stands there at once.
    pub(crate) fn new(board: BoardRef) -> Self {
        Self {
            play: Play::still(board),
            begun: None,
        }
    }

    /// How far the present change is, 0 to 1; 1 at rest.
    pub(crate) fn at(&self, now: Instant) -> f32 {
        self.begun.map_or(1.0, |begun| {
            let whole = Duration::from_millis(DURATION_MS.into());
            ease(now.saturating_duration_since(begun).as_secs_f32() / whole.as_secs_f32())
        })
    }

    /// Go to `board` from where everything is now; nothing when it is shown already. Example: the ball
    /// of the new version stands further right -> it moves there.
    pub(crate) fn go(&mut self, board: &BoardRef, now: Instant) {
        if self.play.shown().is(board) {
            return;
        }
        let next = self.play.change(board.clone(), self.at(now));
        if next.moves() {
            self.play = next;
            self.begun = Some(now);
        } else {
            *self = Self::new(board.clone());
        }
    }

    /// End a change whose time is over, so that the old version is let go. Whether it still moves.
    pub(crate) fn settle(&mut self, now: Instant) -> bool {
        if self.begun.is_some() && self.at(now) >= 1.0 {
            *self = Self::new(self.play.shown().clone());
        }
        self.begun.is_some()
    }
}

/// The boards of one text.
#[derive(Debug, Default)]
pub(crate) struct BoardViews {
    /// Their fence IDs in the order of the text.
    order: Vec<(u64, ())>,
    /// Where each is looked at; none before it was moved.
    browse: HashMap<u64, Browse>,
    /// What is on the screen of each; none before it was drawn.
    shown: HashMap<u64, Shown>,
}

impl BoardViews {
    /// Follow a newly parsed text. Example: [a, b] with b rewritten -> b' has b's view and what is
    /// shown of b. Returns whether the boards changed.
    pub(crate) fn sync(&mut self, blocks: &[MarkdownBlock]) -> bool {
        let mut found: Vec<&BoardBlock> = Vec::new();
        collect_boards(blocks, &mut found);
        let order: Vec<(u64, ())> = found.iter().map(|block| (block.id, ())).collect();
        if order == self.order {
            return false;
        }
        for (new, old) in markdoc::fence::pair_blocks(&self.order, &order) {
            if let Some(browse) = self.browse.remove(&old) {
                self.browse.insert(new, browse);
            }
            if let Some(shown) = self.shown.remove(&old) {
                self.shown.insert(new, shown);
            }
        }
        self.browse.retain(|id, _| order.contains(&(*id, ())));
        self.shown.retain(|id, _| order.contains(&(*id, ())));
        self.order = order;
        true
    }

    /// Whether the text has this board.
    pub(crate) fn contains(&self, id: u64) -> bool {
        self.order.contains(&(id, ()))
    }

    /// Where the board is looked at. Example: a new one -> the start, fitted to the width.
    pub(crate) fn browse(&self, id: u64) -> Browse {
        self.browse.get(&id).copied().unwrap_or_default()
    }

    /// The user moved or zoomed the board. Returns whether its height may have changed. Example: only
    /// moved -> false.
    pub(crate) fn set_browse(&mut self, id: u64, browse: Browse) -> bool {
        if !self.contains(id) {
            return false;
        }
        let scale = |one: Option<&Browse>| one.and_then(|one| one.view).map(|view| view.scale);
        let before = scale(self.browse.get(&id));
        let after = scale(Some(&browse));
        self.browse.insert(id, browse);
        before != after
    }

    /// Take what is on the screen of the board, to draw it; [`Self::put_shown`] gives it back.
    pub(crate) fn take_shown(&mut self, id: u64) -> Option<Shown> {
        self.shown.remove(&id)
    }

    /// See [`Self::take_shown`].
    pub(crate) fn put_shown(&mut self, id: u64, shown: Option<Shown>) {
        if let Some(shown) = shown {
            self.shown.insert(id, shown);
        }
    }
}
