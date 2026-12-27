//! Drawing boards (```` ```svg ````) for the web page. The page gets the normalized document that
//! `svgboard` writes, in which nothing runs and nothing leads outside, never the source; and, when a
//! board changes, the way every layer goes from the version it has to the new one. It parses nothing.
//!
//! One [`BoardFeed`] belongs to one panel socket: it knows which version that page has.
use super::remote_nmk::{NmkPanelBlock, NmkPanels};
use crate::board::{self, Place};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use svgboard::{Scene, Side, Step, StepKind, Transition};

/// The page's text colour, for `currentColor` (styles.css `.nmk-panel__text`).
const PAGE_TEXT: [u8; 3] = [0xdf, 0xe3, 0xe8];

/// Pieces a layer's way is cut into; the page goes straight between them.
const PIECES: usize = 12;

/// The next version number, one count for all pages, so that a page never takes a version of an
/// earlier connection for one of this.
static NEXT_VERSION: AtomicU64 = AtomicU64::new(1);

/// A board as the page gets it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageBoard {
    /// This drawing's number, e.g. 7. The page keeps what it has while it stays the same.
    pub version: u64,
    /// The document to put into the page; None when this page has got it already, or in an error.
    pub svg: Option<String>,
    /// Why there is no drawing, with the line in its source.
    pub error: Option<String>,
    /// What of it does not show, e.g. "line 4: <foreignObject> is not drawn".
    pub notes: Vec<String>,
    /// It is drawn for white paper, not for the page's own background.
    pub paper: bool,
    /// The way from the version before.
    pub change: Option<PageChange>,
}

/// How a board comes out of the version before.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageChange {
    /// That version.
    pub from: u64,
    /// How long it takes.
    pub duration_ms: u32,
    /// The layers, the lowest first.
    pub steps: Vec<PageStep>,
}

/// One layer's way, see [`Step`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageStep {
    /// Which version's document it is taken from.
    pub side: Side,
    /// Its `data-layer` there.
    pub index: usize,
    /// For one that was there before: its `data-layer` in the old document.
    pub before: Option<usize>,
    /// It comes up over the layer it replaces, which carries what is seen when a change is caught
    /// half way.
    pub over: bool,
    /// The point that moves straight.
    pub pivot: (f32, f32),
    /// Moments: how far, the transform's six numbers, the opacity.
    pub frames: Vec<[f32; 8]>,
}

impl PageStep {
    /// A step in the page's form. Example: a ball that moves -> 13 frames; one that stays -> 2.
    fn of(step: &Step) -> Self {
        let pieces = if step.from == step.to { 1 } else { PIECES };
        let frames = step.frames(pieces).into_iter().map(|frame| {
            let t = frame.transform;
            [frame.at, t.a, t.b, t.c, t.d, t.e, t.f, frame.opacity]
        });
        Self {
            side: step.side,
            index: step.index,
            before: step.before,
            over: step.kind == StepKind::Appear,
            pivot: step.pivot,
            frames: frames.collect(),
        }
    }
}

/// What one page has of a board.
#[derive(Debug)]
struct Sent {
    /// The fence as it was written.
    written: (String, String),
    /// The drawing; None when it had an error.
    scene: Option<Arc<Scene>>,
    /// What was sent, without the document.
    board: PageBoard,
}

/// The boards of one page.
#[derive(Debug, Default)]
pub struct BoardFeed {
    /// By panel and number in it, e.g. "report/0".
    sent: BTreeMap<String, Sent>,
}

impl BoardFeed {
    /// Put the boards of `panels` in the form for this page. Parses what is new: background only.
    /// Example: a board not seen yet -> its document; the same again -> only its version; another
    /// drawing in its place -> the new document and the way there.
    pub fn fill(&mut self, panels: &mut NmkPanels, workspace: &Path) {
        let mut before = std::mem::take(&mut self.sent);
        for panel in &mut panels.panels {
            let mut number = 0;
            for block in &mut panel.blocks {
                let NmkPanelBlock::Drawing { info, source } = block else {
                    continue;
                };
                let key = format!("{}/{number}", panel.id);
                number += 1;
                let written = (std::mem::take(info), std::mem::take(source));
                let (board, sent) = match before.remove(&key) {
                    Some(sent) if sent.written == written => (sent.board.clone(), sent),
                    last => next(written, last, workspace),
                };
                *block = NmkPanelBlock::Board { board };
                self.sent.insert(key, sent);
            }
        }
    }
}

/// A new version of a board. Example: (a ball at 20, the same at 180) -> the document, one step.
fn next(written: (String, String), last: Option<Sent>, workspace: &Path) -> (PageBoard, Sent) {
    let version = NEXT_VERSION.fetch_add(1, Ordering::Relaxed);
    let place = Place {
        document: None,
        workspace: Some(workspace.to_owned()),
    };
    let (source, _) = board::source_of(&written.1, &written.0, &place);
    let scene =
        source.and_then(|source| board::read(&source, &written.0, &place, PAGE_TEXT).result);
    let mut board = PageBoard {
        version,
        svg: None,
        error: None,
        notes: Vec::new(),
        paper: false,
        change: None,
    };
    let scene = match scene {
        Ok(scene) => Arc::new(scene),
        Err(error) => {
            board.error = Some(error.to_string());
            let sent = Sent {
                written,
                scene: None,
                board: board.clone(),
            };
            return (board, sent);
        }
    };
    board.notes.clone_from(&scene.notes);
    board.paper = !scene.follows_theme;
    let sent = Sent {
        written,
        scene: Some(scene.clone()),
        board: board.clone(),
    };
    board.svg = Some(scene.to_svg(&format!("board{version}-")));
    if let Some(last) = &last
        && let Some(old) = &last.scene
    {
        board.change = Some(change(last.board.version, &svgboard::diff(old, &scene)));
    }
    (board, sent)
}

/// The way from version `from` in the page's form.
fn change(from: u64, transition: &Transition) -> PageChange {
    PageChange {
        from,
        duration_ms: svgboard::play::DURATION_MS,
        steps: transition.steps.iter().map(PageStep::of).collect(),
    }
}

#[cfg(test)]
#[path = "remote_board_test.rs"]
mod tests;
