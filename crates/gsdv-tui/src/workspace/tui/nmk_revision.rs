//! The revision of a clicked 文档变更 row in the center of the TUI NMK view: read-only Markdown
//! with inserted text green and deleted text red and struck, opened at the first change. The
//! runtime owns what shows ([`Revision`]); only the scroll position is this pane's own.
use super::nmk_side::BG;
use super::render::tui_markdown_palette;
use super::*;
use gsdv_core::nmk_doc_diff::Revision;

/// Header and unchanged lines shown above the first change without scrolling, so the reason
/// stays in view; a longer lead is scrolled past, e.g. 12.
const SHORT_HEAD: usize = 12;

/// The painted revision and where it is scrolled to, e.g. row 17 at line 30.
#[derive(Default)]
pub(super) struct RevisionPane {
    /// What `text` was made from: the revision's stamp and the language.
    made: Option<((u64, u8), AppLanguage)>,
    /// The Markdown shown.
    text: String,
    /// Wrapped lines per width.
    cache: termframe::markdown::MarkdownCache,
    /// First shown line; [`Self::draw`] clamps it.
    scroll: usize,
    /// Where it was painted; empty while no revision shows.
    pub rect: TuiRect,
}

impl RevisionPane {
    /// Paint `revision` into `rect`; a text not shown before opens at its first change.
    /// Example: row 17 with 40 unchanged lines above the change -> the change's paragraph on
    /// the first line; with 3 -> the reason on the first line. Returns the references to click.
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        rect: TuiRect,
        revision: &Revision,
        language: AppLanguage,
    ) -> Vec<termframe::markdown::LinkArea> {
        self.rect = rect;
        if rect.is_empty() {
            return Vec::new();
        }
        let made = Some((revision.stamp(), language));
        if self.made != made {
            self.made = made;
            let text = revision.text(language);
            let above = self.cache.lines(&text.head, rect.width).len();
            self.scroll = if text.changes.is_empty() || above <= SHORT_HEAD {
                0
            } else {
                above
            };
            self.text = text.head + &text.changes;
        }
        termframe::frame::fill(
            frame,
            rect,
            termframe::Style::new().bg(termframe::Rgb(BG.0, BG.1, BG.2)),
        );
        termframe::markdown::draw(
            frame,
            &mut self.cache,
            &self.text,
            rect,
            &mut self.scroll,
            &tui_markdown_palette().to_termframe(),
        )
    }

    /// Scroll by lines, e.g. the wheel's 3 or -3.
    pub(super) fn scroll_by(&mut self, delta: isize) {
        self.scroll = self.scroll.saturating_add_signed(delta);
    }

    /// Scroll with the keyboard. Example: PageDown in a 30-row pane -> 29 lines down.
    pub(super) fn key(&mut self, code: KeyCode) {
        let page = isize::from(self.rect.height.max(2) as i16 - 1);
        match code {
            KeyCode::Up => self.scroll_by(-1),
            KeyCode::Down => self.scroll_by(1),
            KeyCode::PageUp => self.scroll_by(-page),
            KeyCode::PageDown => self.scroll_by(page),
            KeyCode::Home => self.scroll = 0,
            KeyCode::End => self.scroll = usize::MAX,
            _ => {}
        }
    }
}
