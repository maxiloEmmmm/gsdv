//! Quick-reply chips under agent terminals and the palette that edits them.
//!
//! The list is `runtime_settings.agent_quick_replies`, the same one the GUI right-click menu
//! shows. A click types the reply and Enter through the pane's normal input path.

use super::*;

/// Chip and separator ink: the TUI's muted text. Example: "ok · next" in slate grey.
const CHIP_TEXT: (u8, u8, u8) = (151, 166, 184);
/// Strip background: the terminal surface under the pane.
const STRIP_BACKGROUND: (u8, u8, u8) = (11, 16, 22);
/// Text between two chips. Example: "ok" + SEPARATOR + "next".
const SEPARATOR: &str = " · ";
/// Display width of `SEPARATOR`.
const SEPARATOR_WIDTH: u16 = 3;

/// One painted chip and the reply it types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Chip {
    /// Clickable label cells, e.g. x=6 width=4 for "next".
    pub(super) rect: TuiRect,
    /// Reply typed into the agent before Enter, e.g. "next".
    pub(super) text: String,
}

/// Split the bottom row of a terminal area off as the chip strip. A one-row area keeps it
/// for the terminal, so the PTY always has at least one row.
///
/// Example: (0, 2, 80, 10) -> body (0, 2, 80, 9) + strip (0, 11, 80, 1);
/// (0, 2, 80, 1) -> body unchanged + empty strip.
pub(super) fn split(area: TuiRect) -> (TuiRect, TuiRect) {
    if area.height < 2 {
        return (area, TuiRect::new(area.x, area.y, area.width, 0));
    }
    (
        TuiRect::new(area.x, area.y, area.width, area.height - 1),
        TuiRect::new(area.x, area.bottom() - 1, area.width, 1),
    )
}

/// Paint `ok · next · …` from the strip's left edge and return the chips drawn. A chip that
/// does not fit ends the row; an empty list leaves the strip blank.
///
/// Example: width 12, ["ok", "next", "markItDone"] -> " ok · next", chips ok and next.
pub(super) fn draw(frame: &mut [RenderLine], strip: TuiRect, replies: &[String]) -> Vec<Chip> {
    let mut chips = Vec::new();
    if strip.is_empty() {
        return chips;
    }
    termframe::frame::fill(frame, strip, termframe::Style::new().bg(STRIP_BACKGROUND));
    let end = strip.right();
    let mut x = strip.x.saturating_add(1);
    for reply in replies {
        let gap = if chips.is_empty() { 0 } else { SEPARATOR_WIDTH };
        let width = u16::try_from(termframe::text::display_width(reply)).unwrap_or(u16::MAX);
        let start = x.saturating_add(gap);
        if width == 0 || start.saturating_add(width) > end {
            break;
        }
        if gap > 0 {
            styled_overlay_text(
                frame,
                strip.y,
                x,
                SEPARATOR,
                CHIP_TEXT,
                STRIP_BACKGROUND,
                false,
            );
        }
        styled_overlay_text(
            frame,
            strip.y,
            start,
            reply,
            CHIP_TEXT,
            STRIP_BACKGROUND,
            false,
        );
        chips.push(Chip {
            rect: TuiRect::new(start, strip.y, width, 1),
            text: reply.clone(),
        });
        x = start + width;
    }
    chips
}

/// Palette entries that edit the list: `× reply` removes that reply (presets too), the last
/// entry opens a one-field form that adds one.
///
/// Example: ["ok"] -> ["× ok" -> `RemoveQuickReply("ok")`, "Add quick reply…" -> form].
pub(super) fn settings_items(app: &WorkspaceApp) -> Vec<MenuItem> {
    let tr = |key| i18n::text(app.ctl.app_language, key);
    let mut items: Vec<MenuItem> = app
        .ctl
        .runtime_settings
        .agent_quick_replies
        .iter()
        .map(|reply| MenuItem {
            label: format!("× {reply}"),
            action: Some(MenuAction::Queue(TuiAppAction::RemoveQuickReply(
                reply.clone(),
            ))),
        })
        .collect();
    items.push(MenuItem {
        label: format!("{}…", tr("Add quick reply")),
        action: Some(MenuAction::Form(FormDialog {
            title: tr("Add quick reply").to_owned(),
            fields: vec![FormField::Text {
                label: tr("Quick reply").to_owned(),
                value: String::new(),
            }],
            active: 0,
            submit: FormSubmit::AddQuickReply,
            error: None,
        })),
    });
    items
}
