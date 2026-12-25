//! References gsdv opens itself in rendered Markdown (`panel:<uuid>`, `docs/x.md`, see
//! [`markdoc::refs`]): they look like links, and a click reaches the view that knows which document
//! it shows.
use eframe::egui::{Context, Id};

/// Where the click of this frame waits for its document's view.
const CLICKED: &str = "markdown-reference-clicked";

/// Note a click on the reference `link`, e.g. "docs/x.md".
pub(super) fn click(ctx: &Context, link: &str) {
    let clicked = (ctx.cumulative_pass_nr(), link.to_owned());
    ctx.data_mut(|data| data.insert_temp(Id::unique(CLICKED), clicked));
}

/// The reference clicked in what this pass drew so far; once. Example: after a click ->
/// Some("docs/x.md").
pub(super) fn take(ctx: &Context) -> Option<String> {
    let id = Id::unique(CLICKED);
    let (pass, link) = ctx.data_mut(|data| data.remove_temp::<(u64, String)>(id))?;
    (pass == ctx.cumulative_pass_nr()).then_some(link)
}
