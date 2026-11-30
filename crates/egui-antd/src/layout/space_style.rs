use egui::{Color32, CornerRadius, Frame, IdSalt, Margin, Response, Shape, Stroke, Ui};

use super::{FlexOptions, space_with};

/// Visual treatment of one Space wrapper. Example: an item may have a four-point inset.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpacePartStyle {
    /// Optional stable identity for widgets rendered inside the wrapper.
    pub id_salt: Option<IdSalt>,
    /// Fill behind the wrapper contents.
    pub fill: Color32,
    /// Border reserving space around the wrapper.
    pub border: Stroke,
    /// Draw short runs separated by gaps.
    pub dashed_border: bool,
    /// Outer corner rounding for a solid border and its background.
    pub radius: CornerRadius,
    /// Padding inside the border.
    pub padding: Margin,
}

/// Styles for the three semantic parts of a Space. Example: an outlined root and tinted items.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpaceStyles {
    /// Outer Space wrapper.
    pub root: SpacePartStyle,
    /// Wrapper around each child.
    pub item: SpacePartStyle,
    /// Wrapper around each separator.
    pub separator: SpacePartStyle,
}

impl SpaceStyles {
    /// Draw a styled Space using styles resolved from its current options.
    /// Example: a vertical row uses a different background in the root style resolver.
    pub fn show(
        ui: &mut Ui,
        count: usize,
        options: FlexOptions,
        resolve: impl FnOnce(FlexOptions) -> Self,
        separator: Option<&mut dyn FnMut(&mut Ui)>,
        mut item: impl FnMut(usize, &mut Ui),
    ) -> Response {
        let styles = resolve(options);
        wrapper(ui, styles.root, |ui| {
            let mut separator = separator.map(|draw| {
                move |ui: &mut Ui| {
                    wrapper(ui, styles.separator, &mut *draw);
                }
            });
            space_with(
                ui,
                count,
                options,
                separator
                    .as_mut()
                    .map(|draw| draw as &mut dyn FnMut(&mut Ui)),
                |index, ui| {
                    wrapper(ui, styles.item, |ui| item(index, ui));
                },
            );
        })
    }
}

/// Paint the wrapper behind its content. Example: a dashed border reserves the same space as a solid stroke.
fn wrapper(ui: &mut Ui, style: SpacePartStyle, content: impl FnOnce(&mut Ui)) -> Response {
    let background = style.dashed_border.then(|| ui.painter().add(Shape::Noop));
    let border = if style.dashed_border {
        Stroke::new(style.border.width, Color32::TRANSPARENT)
    } else {
        style.border
    };
    let frame = Frame::new()
        .inner_margin(style.padding)
        .corner_radius(style.radius)
        .stroke(border)
        .fill(style.fill);
    let draw = |ui: &mut Ui| frame.show(ui, content).response;
    let response = if let Some(salt) = style.id_salt {
        ui.push_id(salt, draw).inner
    } else {
        draw(ui)
    };
    if let Some(background) = background {
        let rect = response.rect.shrink(style.border.width / 2.0);
        let points = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
            rect.left_top(),
        ];
        ui.painter().set(
            background,
            Shape::Vec(Shape::dashed_line(&points, style.border, 6.0, 4.0)),
        );
    }
    response
}
