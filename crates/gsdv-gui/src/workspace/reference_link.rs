//! Links in rendered text, see [`markdoc::refs`]: what gsdv opens itself (`panel:<uuid>`,
//! `docs/x.md`) reaches the view that knows which document it shows; a web address opens in the
//! browser.
use eframe::egui::{Context, Id, OpenUrl};

/// Where the click of this frame waits for its document's view.
const CLICKED: &str = "markdown-reference-clicked";

/// Whether a click on the link does anything. Example: "docs/x.md", "https://a.b" -> true; "#top" ->
/// false.
pub(super) fn opens(link: &str) -> bool {
    markdoc::refs::opens(link) || markdoc::refs::is_web(link)
}

/// Follow a click on `link`: "https://a.b" -> the browser; "docs/x.md" -> noted for its view.
pub(super) fn click(ctx: &Context, link: &str) {
    if markdoc::refs::is_web(link) {
        return ctx.open_url(OpenUrl::new_tab(link));
    }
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
