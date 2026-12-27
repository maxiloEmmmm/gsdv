//! A click on a figure in a text or panel shows it over the whole screen. Every block notes the click
//! where it draws the figure; the app picks it up once per pass, as the document's file is only known
//! there. What a click does inside a figure (legend, selecting, folding, copying) it does over there.
use eframe::egui::{Context, Id};
use gsdv_core::panel::host::PanelUiCommand;

/// Where the click of this pass waits for the app.
const CLICKED: &str = "figure-clicked";

/// Note what was clicked, e.g. ShowFigure(mermaid block).
pub(super) fn note(ctx: &Context, command: PanelUiCommand) {
    let clicked = (ctx.cumulative_pass_nr(), command);
    ctx.data_mut(|data| data.insert_temp(Id::unique(CLICKED), Some(clicked)));
}

/// Note a click on a picture. Example: "/w/a.png" -> ShowFigure of that file.
pub(super) fn note_image(ctx: &Context, path: &std::path::Path) {
    let figure = gsdv_core::panel::figure::Figure::of_image(path);
    note(ctx, PanelUiCommand::ShowFigure(figure));
}

/// Note a click on a fenced block. Example: ("tikz", "\\draw …") -> ShowFigure.
pub(super) fn note_fence(ctx: &Context, info: &str, source: &str) {
    note(
        ctx,
        PanelUiCommand::ShowFigure(gsdv_core::panel::figure::Figure {
            info: info.to_owned(),
            source: source.to_owned(),
            document: None,
        }),
    );
}

/// What was clicked in this pass; once.
pub(super) fn take(ctx: &Context) -> Option<PanelUiCommand> {
    let id = Id::unique(CLICKED);
    let (pass, command) =
        ctx.data_mut(|data| data.remove_temp::<Option<(u64, PanelUiCommand)>>(id))??;
    (pass == ctx.cumulative_pass_nr() && !ctx.will_discard()).then_some(command)
}
