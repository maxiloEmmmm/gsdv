//! The cells of one tree paint, recorded so that a widened tree is painted again on top of the
//! center view (terminal, Markdown) after those are drawn.

use super::*;

/// One run of text in its colors.
struct Run {
    /// Cells it may use (clipped to them).
    rect: TuiRect,
    /// The text, e.g. "t001".
    text: String,
    /// Foreground.
    ink: (u8, u8, u8),
    /// Background.
    bg: (u8, u8, u8),
    /// Drawn bold.
    bold: bool,
    /// Painted with the busy-title color wave instead of `ink`.
    shimmer: bool,
}

/// Fills and text runs of the last tree paint, e.g. the selected row's background and its
/// title; [`Paint::paint`] draws them, as often as the frame needs.
#[derive(Default)]
pub(super) struct Paint {
    /// Background fills in order, e.g. (row cells, selected blue).
    fills: Vec<(TuiRect, (u8, u8, u8))>,
    /// Text runs in order, painted after the fills.
    runs: Vec<Run>,
    /// Shimmer clock of the paint.
    tick: usize,
}

impl Paint {
    /// Start a new paint at shimmer tick `tick`. Example: each frame's draw.
    pub(super) fn begin(&mut self, tick: usize) {
        self.fills.clear();
        self.runs.clear();
        self.tick = tick;
    }

    /// Fill cells with a background. Example: the selected row -> its whole width.
    pub(super) fn fill(&mut self, rect: TuiRect, bg: (u8, u8, u8)) {
        self.fills.push((rect, bg));
    }

    /// Record `text` from the left of `rect`, clipped to it; returns the cells it takes, like
    /// [`print`]. Example: ("中文", 10 cells) -> 4.
    pub(super) fn text(
        &mut self,
        rect: TuiRect,
        text: &str,
        ink: (u8, u8, u8),
        bg: (u8, u8, u8),
        bold: bool,
        shimmer: bool,
    ) -> u16 {
        if rect.width == 0 || rect.height == 0 {
            return 0;
        }
        let shown = clip_text_to(text, usize::from(rect.width));
        if shown.is_empty() {
            return 0;
        }
        let width = display_width(shown) as u16;
        self.runs.push(Run {
            rect: TuiRect::new(rect.x, rect.y, width, 1),
            text: shown.to_owned(),
            ink,
            bg,
            bold,
            shimmer,
        });
        width
    }

    /// Draw the recorded cells. Example: a widened tree over the N terminal.
    pub(super) fn paint(&self, frame: &mut [RenderLine]) {
        for (rect, bg) in &self.fills {
            termframe::frame::fill(frame, *rect, termframe::Style::new().bg(*bg));
        }
        for run in &self.runs {
            if run.shimmer {
                shimmer::active_title(frame, run.rect, &run.text, run.bg, run.bold, self.tick);
            } else {
                print(frame, run.rect, &run.text, run.ink, run.bg, run.bold);
            }
        }
    }
}
