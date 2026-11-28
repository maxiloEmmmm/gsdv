use egui::{Color32, FontFamily, Frame, Margin, Response, Sense, Stroke, Ui, WidgetInfo};

use crate::{
    TextKind, Theme,
    display::{paint_text_format, typography_format},
};

/// Block treatments for technical and editorial text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TypographyBlock {
    /// An inset quotation with a leading rule.
    Quote,
    /// Preformatted text with a neutral background and preserved line breaks.
    Preformatted,
}

/// Paint one wrapped line flow with multiple treatments. Example: ordinary text followed by a strong phrase.
pub fn typography_inline(ui: &mut Ui, spans: &[(TextKind, &str)]) -> Response {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = ui.available_width().max(1.0);
    for &(kind, text) in spans {
        let mut format = typography_format(ui, kind);
        if matches!(kind, TextKind::Code | TextKind::Keyboard) {
            format.background = Color32::from_rgba_unmultiplied(150, 150, 150, 26);
        }
        job.append(text, 0.0, format);
    }
    let label = job.text.clone();
    let galley = ui.painter().layout_job(job);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, Color32::PLACEHOLDER);
    response
        .widget_info(|| WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), label.as_str()));
    response
}

/// Paint a wrapped quotation or preformatted block. Example: `"a\nb"` renders as two lines.
pub fn typography_block(ui: &mut Ui, block: TypographyBlock, text: &str) -> Response {
    let mut format = typography_format(ui, TextKind::Body);
    let border = Color32::from_rgba_unmultiplied(100, 100, 100, 51);
    let frame = match block {
        TypographyBlock::Quote => {
            format.color = Theme::current(ui).text.gamma_multiply(0.85);
            Frame::new().inner_margin(Margin {
                left: 12,
                ..Margin::ZERO
            })
        }
        TypographyBlock::Preformatted => {
            format.font_id.family = FontFamily::Monospace;
            Frame::new()
                .inner_margin(Margin::symmetric(8, 6))
                .corner_radius(3)
                .fill(Color32::from_rgba_unmultiplied(150, 150, 150, 26))
                .stroke(Stroke::new(1.0, border))
        }
    };
    let response = frame
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            paint_text_format(ui, text, format);
        })
        .response;
    if block == TypographyBlock::Quote {
        let rect = response.rect;
        ui.painter()
            .vline(rect.left() + 2.0, rect.y_range(), Stroke::new(4.0, border));
    }
    response
}
