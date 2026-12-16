//! The NMK kind words in the terminal: the one place that maps a kind (问题 / 阻塞 / 待验收 /
//! 待发出 / 交接) to its ink, and draws a line whose kind word alone takes that ink. The NMK
//! view is dark, so the inks are the dark palette's tokens.

use super::*;
use gsdv_core::nmk_replies::{AwaitingKind, KindText};
use gsdv_core::workspace::palette::DARK;

/// Ink of a kind word: holds alert, questions primary, reviews green, handoffs amber, drafts
/// violet. Example: AwaitingKind::Hold -> (251, 113, 133); AwaitingKind::Draft -> (167, 139, 250).
pub(super) fn ink(kind: AwaitingKind) -> (u8, u8, u8) {
    let token = match kind {
        AwaitingKind::Hold => DARK.danger,
        AwaitingKind::Decision => DARK.primary,
        AwaitingKind::Review => DARK.success,
        AwaitingKind::Handoff => DARK.warning,
        AwaitingKind::Draft => DARK.accent,
    };
    (token.r(), token.g(), token.b())
}

/// Draw `line` on the first row of `area`, clipped to its width: the kind word in its kind's
/// ink, the text around it in `rest`. Example: ("阻塞", "  c84 …") in MUTED -> "阻塞" rose,
/// "  c84 …" muted.
pub(super) fn draw_line(
    frame: &mut [RenderLine],
    area: TuiRect,
    line: &KindText,
    rest: (u8, u8, u8),
    bg: (u8, u8, u8),
    bold: bool,
) {
    let mut x = area.x;
    for (text, fg) in [
        (&line.before, rest),
        (&line.word, ink(line.kind)),
        (&line.after, rest),
    ] {
        let room = usize::from(area.right().saturating_sub(x));
        if area.is_empty() || room == 0 {
            return;
        }
        let shown = termframe::text::clip_text_to(text, room);
        styled_overlay_text(frame, area.y, x, shown, fg, bg, bold);
        // A cut segment ends the line, so nothing follows a dropped wide character.
        if shown.len() < text.len() {
            return;
        }
        x += termframe::text::display_width(shown) as u16;
    }
}
