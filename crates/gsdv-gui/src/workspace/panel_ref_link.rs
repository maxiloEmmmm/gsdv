//! `panel:<uuid>` references in rendered Markdown: they look like links, and a click reaches the
//! view that knows which document it shows.
use eframe::egui::{Context, Id};
use gsdv_core::panel::refs;
use std::ops::Range;

/// Where the click of this frame waits for its document's view.
const CLICKED: &str = "markdown-panel-ref-clicked";

/// `text` cut at its references: each piece and whether it is one. Example: "see panel:0b8e…" ->
/// [(0..4, false), (4..46, true)].
pub(super) fn pieces(text: &str) -> Vec<(Range<usize>, bool)> {
    let mut pieces = Vec::new();
    let mut at = 0;
    for (start, uuid) in refs::find(text) {
        let end = start + refs::MARK.len() + uuid.len();
        if start > at {
            pieces.push((at..start, false));
        }
        pieces.push((start..end, true));
        at = end;
    }
    if at < text.len() || pieces.is_empty() {
        pieces.push((at..text.len(), false));
    }
    pieces
}

/// Note a click on the reference `link`, e.g. "panel:0b8e…".
pub(super) fn click(ctx: &Context, link: &str) {
    let clicked = (ctx.cumulative_pass_nr(), link.to_owned());
    ctx.data_mut(|data| data.insert_temp(Id::unique(CLICKED), clicked));
}

/// The UUID clicked in what this pass drew so far; once. Example: after a click -> Some("0b8e…").
pub(super) fn take(ctx: &Context) -> Option<String> {
    let id = Id::unique(CLICKED);
    let (pass, link) = ctx.data_mut(|data| data.remove_temp::<(u64, String)>(id))?;
    let uuid = refs::uuid_of(&link)?;
    (pass == ctx.cumulative_pass_nr()).then(|| uuid.to_owned())
}
