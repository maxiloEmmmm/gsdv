//! Semantic styles for the parts of an Ant modal.
use egui::{Color32, CornerRadius, Frame, Margin, Painter, Stroke, Ui};

/// Appearance overrides for a modal. Example: use a padded header and a tinted footer.
#[derive(Clone, Copy, Debug, Default)]
pub struct ModalStyle {
    /// Insets between the outer border and all sections.
    pub padding: Option<Margin>,
    /// Outer panel radius in points.
    pub radius: Option<CornerRadius>,
    /// Outer panel border.
    pub border: Option<Stroke>,
    /// Insets around title and close affordance.
    pub header_padding: Option<Margin>,
    /// Insets around caller content.
    pub body_padding: Option<Margin>,
    /// Insets around actions.
    pub footer_padding: Option<Margin>,
    /// Fill behind the footer actions.
    pub footer_fill: Option<Color32>,
    /// Vertical mask colors, ordered top to bottom.
    pub mask_gradient: Option<[Color32; 2]>,
}

impl ModalStyle {
    /// Apply explicit overrides to the raised surface. Example: a ten-point inset reduces usable width by twenty.
    pub(super) fn container(self, frame: Frame) -> Frame {
        frame
            .inner_margin(self.padding.unwrap_or(Margin::symmetric(24, 20)))
            .stroke(self.border.unwrap_or(frame.stroke))
            .corner_radius(self.radius.unwrap_or(frame.corner_radius))
    }

    /// Lay out a customized section at the full panel width. Example: a footer fills the space behind both buttons.
    pub(super) fn section<R>(
        ui: &mut Ui,
        padding: Option<Margin>,
        fill: Option<Color32>,
        corners: CornerRadius,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        if padding.is_none() && fill.is_none() {
            return content(ui);
        }
        let frame = Frame::new()
            .inner_margin(padding.unwrap_or_default())
            .fill(fill.unwrap_or(Color32::TRANSPARENT))
            .corner_radius(corners);
        let width = ui.available_width();
        frame
            .show(ui, |ui| {
                ui.set_width((width - frame.total_margin().sum().x).max(0.0));
                content(ui)
            })
            .inner
    }

    /// Tint a modal viewport from top to bottom. Example: a transparent dark upper edge fades into a solid lower edge.
    pub(super) fn paint_gradient(painter: &Painter, colors: [Color32; 2], opacity: f32) {
        let r = painter.ctx().content_rect();
        let mut mesh = egui::Mesh::default();
        for (point, c) in [
            (r.left_top(), colors[0]),
            (r.right_top(), colors[0]),
            (r.right_bottom(), colors[1]),
            (r.left_bottom(), colors[1]),
        ] {
            mesh.colored_vertex(point, c.gamma_multiply(opacity));
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(mesh);
    }
}
