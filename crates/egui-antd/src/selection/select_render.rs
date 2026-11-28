use egui::{Align2, Color32, CornerRadius, FontId, Painter, Rect, Stroke, Ui, pos2};

use crate::{IconColors, OfficialIcon};

use super::OptionItem;

/// Overrides for selector parts. Example: set `popup_border` for an outlined popup.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct SelectStyles {
    /// Corner radius of the field.
    pub field_radius: Option<CornerRadius>,
    /// Font size in the selected text and search field, in points.
    pub input_font_size: Option<f32>,
    /// Foreground for the prefix glyph or text.
    pub prefix_color: Option<Color32>,
    /// Foreground for the suffix glyph or text.
    pub suffix_color: Option<Color32>,
    /// Stroke for the popup surface.
    pub popup_border: Option<Stroke>,
    /// Foreground for enabled options in the popup.
    pub option_color: Option<Color32>,
}

/// Source option and state for a custom Select dropdown row.
#[derive(Clone, Copy, Debug)]
pub struct SelectOptionRender<'a> {
    /// Index in the caller's option slice.
    pub index: usize,
    /// Index in the filtered list.
    pub row: usize,
    /// Option label and enabled flag supplied by the caller.
    pub option: OptionItem<'a>,
    /// Whether the current row accepts selection.
    pub enabled: bool,
    /// Whether this option is selected.
    pub selected: bool,
    /// Whether keyboard navigation highlights this option.
    pub active: bool,
}

/// Selected value and the source option for a custom field label or tag.
#[derive(Clone, Copy, Debug)]
pub struct SelectLabelRender<'a> {
    /// Selected index in the caller's option slice.
    pub index: usize,
    /// Option label and enabled flag supplied by the caller.
    pub option: OptionItem<'a>,
    /// Whether the tag has a working remove button.
    pub removable: bool,
}

/// Paint the content of a virtualized Select option.
pub type SelectOptionPainter<'a> = &'a dyn Fn(&Painter, Rect, SelectOptionRender<'_>);

/// Paint a selected label or the content of a Select tag.
pub type SelectLabelPainter<'a> = &'a dyn Fn(&Painter, Rect, SelectLabelRender<'_>);

/// Lay out the popup around its virtualized options. Example: call `list(ui)` before a footer.
pub type SelectPopupRenderer<'a> = &'a dyn Fn(&mut Ui, &mut dyn FnMut(&mut Ui));

/// Decoration beside a Select value. Example: `SelectAffix::Text("User")`.
#[derive(Clone, Copy)]
pub enum SelectAffix<'a> {
    /// Plain text measured in the field's typeface.
    Text(&'a str),
    /// An icon from the crate's Ant Design catalog.
    Icon(OfficialIcon),
}

impl SelectAffix<'_> {
    /// Measure natural width. Example: an icon uses one em of its font.
    pub(super) fn width(self, ui: &Ui, font: &FontId) -> f32 {
        match self {
            Self::Text(text) => {
                ui.painter()
                    .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
                    .size()
                    .x
            }
            Self::Icon(_) => font.size,
        }
    }

    /// Paint a measured adornment. Example: a 14-point square draws the icon at 14 points.
    pub(super) fn paint(self, ui: &Ui, rect: Rect, font: FontId, color: Color32) {
        match self {
            Self::Text(text) => {
                ui.painter().with_clip_rect(rect).text(
                    pos2(rect.left(), rect.center().y),
                    Align2::LEFT_CENTER,
                    text,
                    font,
                    color,
                );
            }
            Self::Icon(icon) => icon.paint(
                ui,
                rect,
                IconColors {
                    primary: color,
                    secondary: Color32::TRANSPARENT,
                },
            ),
        }
    }
}
