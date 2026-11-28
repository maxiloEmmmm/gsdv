use crate::Theme;
use egui::{Color32, Frame, InnerResponse, Rect, Shape, Stroke, Ui, epaint::Shadow};

/// Draw a bordered white surface. Example: `surface(ui, |ui| typography(ui, TextKind::Body, "Details"))`.
pub(crate) fn surface<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    themed_surface_frame(&Theme::current(ui)).show(ui, content)
}

/// Construct a standard frame with the current palette. Example: `themed_surface_frame(&theme)`.
pub(crate) fn themed_surface_frame(theme: &Theme) -> Frame {
    Frame::new()
        .fill(theme.surface)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(8)
        .inner_margin(12)
}

/// Draw a popup frame over the three Ant Design shadow layers.
/// Example: a DatePicker panel uses an 8-point corner radius and no internal margin.
pub(crate) fn popup_surface<R>(ui: &mut Ui, frame: Frame, content: impl FnOnce(&mut Ui) -> R) -> R {
    shadowed_surface(ui, frame, POPUP_SHADOW, content).inner
}

/// A vertical offset, blur radius, signed spread, and light-theme alpha per shadow layer.
type SurfaceShadow = [([i8; 2], u8, f32, u8); 3];

/// Ant's raised box shadow, ordered from the layer furthest behind the surface.
pub(crate) const POPUP_SHADOW: SurfaceShadow = [
    ([0, 9], 28, 8.0, 13),
    ([0, 3], 6, -4.0, 31),
    ([0, 6], 16, 0.0, 20),
];

/// Ant's lighter box shadow, used for collapsed Message placeholders.
pub(crate) const MESSAGE_PLACEHOLDER_SHADOW: SurfaceShadow = [
    ([0, 2], 4, 0.0, 8),
    ([0, 1], 6, -1.0, 8),
    ([0, 1], 2, 0.0, 13),
];

/// Rotate Ant's raised shadow toward the exposed edge. Example: `[1, 0]` lights the right edge.
pub(crate) fn drawer_shadow(direction: [i8; 2]) -> SurfaceShadow {
    POPUP_SHADOW.map(|([_, offset], blur, spread, alpha)| {
        (
            [direction[0] * offset, direction[1] * offset],
            blur,
            spread,
            alpha,
        )
    })
}

/// Paint a self-drawn surface and return its bounds with the content result.
/// Example: `shadowed_surface(ui, frame, POPUP_SHADOW, content)` retains the message hit area.
pub(crate) fn shadowed_surface<R>(
    ui: &mut Ui,
    frame: Frame,
    layers: SurfaceShadow,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let background = ui.painter().add(Shape::Noop);
    let mut prepared = frame.shadow(Shadow::NONE).begin(ui);
    let inner = content(&mut prepared.content_ui);
    let rect = frame.widget_rect(prepared.content_ui.min_rect());
    ui.painter().set(
        background,
        surface_shadow(rect, frame.corner_radius, Theme::current(ui), layers),
    );
    InnerResponse::new(inner, prepared.end(ui))
}

/// Build the shadows behind a rounded rectangle using the active Ant palette.
/// Example: `surface_shadow(rect, 8.into(), dark_theme, POPUP_SHADOW)` paints a subtle white glow.
pub(crate) fn surface_shadow(
    rect: Rect,
    radius: egui::CornerRadius,
    theme: Theme,
    layers: SurfaceShadow,
) -> Shape {
    let dark = theme.is_dark();
    // A negative spread shrinks the caster before blurring. The epaint shadow spread is unsigned.
    let shadows = layers
        .into_iter()
        .filter(|&(_, _, spread, _)| rect.shrink((-spread).max(0.0)).is_positive())
        .map(|(offset, blur, spread, alpha)| {
            let (caster, corners) = if spread < 0.0 {
                (
                    rect.shrink(-spread),
                    radius - egui::CornerRadius::same((-spread) as u8),
                )
            } else {
                (rect, radius)
            };
            Shape::from(
                Shadow {
                    offset,
                    blur,
                    spread: spread.max(0.0) as u8,
                    color: if dark {
                        Color32::from_white_alpha((alpha + 2) / 5)
                    } else {
                        Color32::from_black_alpha(alpha)
                    },
                }
                .as_shape(caster, corners),
            )
        })
        .collect();
    Shape::Vec(shadows)
}
