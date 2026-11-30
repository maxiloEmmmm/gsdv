use egui::{Color32, Response, Role, Sense, Ui, WidgetInfo};

use crate::{GridBreakpoint, TextKind, display::typography_format, tooltip};

/// Visibility rule indexed by the original data columns.
pub struct TableColumnDisplay<'a> {
    /// Zero-based data column index. Example: `1` identifies the second data column.
    pub column: usize,
    /// Show when any listed breakpoint matches. An empty list hides the column.
    pub responsive: &'a [GridBreakpoint],
}

/// Draw a shared plain-text cell. Example: Center places a short value at the middle of its column.
pub(super) fn table_cell_text(
    ui: &mut Ui,
    text: &str,
    width: f32,
    align: egui::Align,
    ellipsis: bool,
    kind: TextKind,
) {
    let width = width.max(1.0);
    let mut job = egui::text::LayoutJob {
        wrap: if ellipsis {
            egui::text::TextWrapping::truncate_at_width(width)
        } else {
            egui::text::TextWrapping::wrap_at_width(width)
        },
        break_on_newline: !ellipsis,
        ..Default::default()
    };
    job.append(text, 0.0, typography_format(ui, kind));
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, galley.size().y), Sense::hover());
    let offset = (width - galley.size().x).max(0.0) * align.to_factor();
    response.widget_info(|| WidgetInfo::labeled(Role::Label, ui.is_enabled(), text));
    let elided = galley.elided;
    ui.painter().galley(
        rect.min + egui::vec2(offset, 0.0),
        galley,
        Color32::PLACEHOLDER,
    );
    if elided {
        tooltip(response, text);
    }
}

/// Determine which data columns are visible at the current window width.
/// Example: `Md` also matches when the active breakpoint is `Lg`.
pub(super) fn visible_columns(
    ui: &Ui,
    displays: &[TableColumnDisplay<'_>],
    columns: usize,
) -> Vec<bool> {
    if displays.is_empty() {
        return Vec::new();
    }
    let width = ui.ctx().viewport_rect().width();
    let active = GridBreakpoint::at_width(width) as u8;
    let mut visible = vec![true; columns];
    for display in displays {
        if let Some(slot) = visible.get_mut(display.column) {
            *slot = display.responsive.iter().any(|breakpoint| {
                if *breakpoint == GridBreakpoint::Xs {
                    width <= 575.0
                } else {
                    active >= *breakpoint as u8
                }
            });
        }
    }
    visible
}

/// Return a column's visibility. Example: an empty mask leaves every column visible.
pub(super) fn column_visible(visible: &[bool], column: usize) -> bool {
    visible.get(column).copied().unwrap_or(true)
}

/// Draw a single-line table cell that ends with an ellipsis when it runs out of room.
///
/// Example: a 90-point content width can show "New York…" and reveal the full address on hover.
/// The available cell width remains an upper bound and the full label stays accessible.
pub fn table_cell_ellipsis(
    ui: &mut Ui,
    text: impl AsRef<str>,
    width: f32,
    show_title: bool,
) -> Response {
    table_ellipsis_text(ui, text.as_ref(), width, show_title, TextKind::Body)
}

/// Draw a bold clipped heading. Example: a 90-point heading becomes "Long Col…".
pub fn table_header_ellipsis(ui: &mut Ui, text: &str, width: f32) -> Response {
    let response = table_ellipsis_text(ui, text, width, false, TextKind::Strong);
    response.widget_info(|| WidgetInfo::labeled(Role::ColumnHeader, ui.is_enabled(), text));
    response
}

/// Render bounded text with a reusable accessible label. Example: 90 points clips a long address.
fn table_ellipsis_text(
    ui: &mut Ui,
    text: &str,
    width: f32,
    show_title: bool,
    kind: TextKind,
) -> Response {
    let width = width.min(ui.available_width()).max(1.0);
    let mut job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping::truncate_at_width(width),
        break_on_newline: false,
        ..Default::default()
    };
    job.append(text, 0.0, typography_format(ui, kind));
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let elided = galley.elided;
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, ui.is_enabled(), text));
    ui.painter().galley(rect.min, galley, Color32::PLACEHOLDER);
    if show_title && elided {
        return tooltip(response, text);
    }
    response
}
