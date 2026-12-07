use crate::{
    ComponentTokens, IconColors, IconStyle, OfficialIcon, Size, Status, Theme, ThemeMetrics,
};
use egui::{Align, Color32, FontId, Frame, Id, Rect, Sense, TextureHandle, Ui, Vec2, vec2};

/// Outcome artwork shown above the result title.
#[derive(Clone, Copy, Debug)]
pub enum ResultStatus {
    /// A standard Ant feedback icon.
    Feedback(Status),
    /// The 403 illustration.
    Forbidden,
    /// The 404 illustration.
    NotFound,
    /// The 500 illustration.
    ServerError,
}

/// Typography and action margins for a Result component.
#[derive(Clone, Copy, Debug, Default)]
pub struct ResultTokens {
    /// Centered title font size in points.
    pub title_font_size: Option<f32>,
    /// Centered subtitle font size in points.
    pub subtitle_font_size: Option<f32>,
    /// Status glyph size in points. Exception illustrations use their own dimensions.
    pub icon_font_size: Option<f32>,
    /// Margins around the action area in points.
    pub extra_margin: Option<egui::Margin>,
}

impl ResultTokens {
    /// Merge fieldwise. Example: a local action margin inherits the provider's title size.
    pub(crate) fn merged(self, parent: Self) -> Self {
        Self {
            title_font_size: self.title_font_size.or(parent.title_font_size),
            subtitle_font_size: self.subtitle_font_size.or(parent.subtitle_font_size),
            icon_font_size: self.icon_font_size.or(parent.icon_font_size),
            extra_margin: self.extra_margin.or(parent.extra_margin),
        }
    }
}

/// Rendering options for a Result component.
#[derive(Clone, Copy)]
pub struct ResultOptions {
    /// Outcome and default illustration or icon.
    pub status: ResultStatus,
    /// Override the standard status glyph.
    pub icon: Option<OfficialIcon>,
    /// Suppress the icon or illustration entirely.
    pub hide_icon: bool,
    /// Component token overrides for this Result.
    pub tokens: ResultTokens,
    /// Local styling for Result's individual regions.
    pub style: ResultAppearance,
}

/// Native colors and frames for the semantic parts of a Result.
#[derive(Clone, Copy, Default)]
pub struct ResultAppearance {
    /// Replace the outer padding, fill and border.
    pub root: Option<Frame>,
    /// Use a dashed path for the root frame's stroke.
    pub dashed: bool,
    /// Override the title foreground.
    pub title_color: Option<Color32>,
    /// Draw the title in italic type.
    pub title_italic: bool,
    /// Override the subtitle foreground.
    pub subtitle_color: Option<Color32>,
    /// Override the icon color, including its opacity.
    pub icon_color: Option<Color32>,
    /// Frame containing the action row, inside its margin.
    pub extra: Frame,
    /// Replace the default padded details surface.
    pub body: Option<Frame>,
}

impl Default for ResultOptions {
    /// Use the info variant with the standard icon.
    fn default() -> Self {
        Self {
            status: ResultStatus::Feedback(Status::Info),
            icon: None,
            hide_icon: false,
            tokens: ResultTokens::default(),
            style: ResultAppearance::default(),
        }
    }
}

/// Show a status illustration, title, optional subtitle, actions and details.
/// Example: `ResultStatus::NotFound` paints the Ant 404 illustration.
pub fn result_with<R>(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    options: ResultOptions,
    actions: Option<impl FnOnce(&mut Ui) -> R>,
    content: Option<impl FnOnce(&mut Ui)>,
) -> Option<R> {
    let theme = Theme::current(ui);
    let tokens = options
        .tokens
        .merged(ComponentTokens::current(ui).result.unwrap_or_default());
    let body_font = ThemeMetrics::current(ui).font(Size::Middle);
    let body_size = body_font.size;
    // Ant derives Heading 3 from its base scale, then uses the same line-height ratio for overrides.
    let heading_size = ((body_size * 0.6_f32.exp()).floor() / 2.0).floor().max(1.0) * 2.0;
    let title_size = result_font_size(tokens.title_font_size, heading_size);
    let subtitle_size = result_font_size(tokens.subtitle_font_size, body_size);
    let icon_size = result_font_size(tokens.icon_font_size, heading_size * 3.0);
    let style = options.style;
    let mut outer = style
        .root
        .unwrap_or_else(|| Frame::new().inner_margin(egui::Margin::symmetric(32, 48)));
    let outline = outer.stroke;
    if style.dashed {
        outer.stroke.color = Color32::TRANSPARENT;
    }
    let rendered = outer.show(ui, |ui| {
        ui.set_min_width(ui.available_width().max(0.0));
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if !options.hide_icon {
                paint_result_art(ui, options, theme, icon_size);
                ui.add_space(24.0);
            }
            paint_result_text(
                ui,
                title,
                FontId::proportional(title_size),
                title_size * (heading_size + 8.0) / heading_size,
                style.title_color.unwrap_or(theme.text),
                style.title_italic,
            );
            if let Some(subtitle) = subtitle.filter(|text| !text.is_empty()) {
                ui.add_space(8.0);
                paint_result_text(
                    ui,
                    subtitle,
                    FontId {
                        size: subtitle_size,
                        ..body_font
                    },
                    subtitle_size * (body_size + 8.0) / body_size,
                    style
                        .subtitle_color
                        .unwrap_or_else(|| theme.tertiary_text()),
                    false,
                );
            }
            let result = actions.map(|actions| {
                let margin = tokens.extra_margin.unwrap_or(egui::Margin {
                    top: 24,
                    ..egui::Margin::ZERO
                });
                Frame::new()
                    .outer_margin(margin)
                    .show(ui, |ui| style.extra.show(ui, actions).inner)
                    .inner
            });
            if let Some(content) = content {
                ui.add_space(24.0);
                style
                    .body
                    .unwrap_or_else(|| {
                        Frame::new()
                            .fill(theme.hover_fill)
                            .inner_margin(egui::Margin::symmetric(40, 24))
                    })
                    .show(ui, |ui| {
                        ui.with_layout(egui::Layout::top_down(Align::Min), content);
                    });
            }
            result
        })
        .inner
    });
    if style.dashed && !outline.is_empty() {
        let rect = rendered.response.rect.shrink(outline.width / 2.0);
        let points = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
            rect.left_top(),
        ];
        ui.painter().extend(egui::Shape::dashed_line(
            &points,
            outline,
            outline.width * 2.0,
            outline.width,
        ));
    }
    rendered.inner
}

/// Resolve positive finite point sizes. Example: an unspecified title uses the heading size.
fn result_font_size(size: Option<f32>, fallback: f32) -> f32 {
    size.filter(|size| size.is_finite() && *size > 0.0)
        .unwrap_or(fallback)
}

/// Paint wrapped, centered text in Ant's line box. Example: a 24-point title uses 32-point lines.
fn paint_result_text(
    ui: &mut Ui,
    text: &str,
    font: FontId,
    line_height: f32,
    color: Color32,
    italic: bool,
) {
    let mut format = egui::text::TextFormat::simple(font, color);
    format.line_height = Some(line_height);
    format.italics = italic;
    let mut job = egui::text::LayoutJob::default();
    job.halign = Align::Center;
    job.wrap.max_width = ui.available_width().max(1.0);
    job.append(text, 0.0, format);
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), text));
    if ui.is_rect_visible(rect) {
        ui.painter().galley(rect.center_top(), galley, color);
    }
}

/// Paint the result graphic. Example: a smaller status icon keeps the original exception artwork size.
fn paint_result_art(ui: &mut Ui, options: ResultOptions, theme: Theme, icon_size: f32) {
    match options.status {
        ResultStatus::Feedback(status) => {
            let color = options
                .style
                .icon_color
                .unwrap_or_else(|| status.colors(theme).0);
            let glyph = options.icon.or_else(|| match status {
                Status::Info => OfficialIcon::find("exclamation-circle", IconStyle::Filled),
                Status::Warning => OfficialIcon::find("warning", IconStyle::Filled),
                _ => status.filled_icon(),
            });
            if let Some(glyph) = glyph {
                glyph.show_colored(
                    ui,
                    icon_size,
                    IconColors {
                        primary: color,
                        secondary: theme.surface,
                    },
                );
            }
        }
        status => {
            let (rect, _) = ui.allocate_exact_size(vec2(250.0, 295.0), Sense::hover());
            if let Some(texture) = result_texture(ui, status) {
                let aspect = texture.resolution_vec2();
                let available = rect.size();
                let size = aspect * (available.x / aspect.x).min(available.y / aspect.y);
                ui.painter().image(
                    texture.id(),
                    Rect::from_center_size(rect.center(), size),
                    Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(1.0)),
                    Color32::WHITE,
                );
            }
        }
    }
}

/// Rasterize and cache the bundled Ant exception illustration at the current scale.
fn result_texture(ui: &Ui, status: ResultStatus) -> Option<TextureHandle> {
    let (code, svg) = match status {
        ResultStatus::Forbidden => (403, include_str!("../../assets/result/403.svg")),
        ResultStatus::NotFound => (404, include_str!("../../assets/result/404.svg")),
        ResultStatus::ServerError => (500, include_str!("../../assets/result/500.svg")),
        ResultStatus::Feedback(_) => return None,
    };
    let height = (ui.ctx().pixels_per_point() * 295.0)
        .round()
        .clamp(1.0, 1200.0) as u32;
    let id = Id::unique(("Ant Result art", code, height));
    if let Some(texture) = ui.data(|data| data.get_temp::<TextureHandle>(id)) {
        return Some(texture);
    }
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).ok()?;
    let ratio = height as f32 / tree.size().height();
    let width = (tree.size().width() * ratio).round() as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(ratio, ratio),
        &mut pixmap.as_mut(),
    );
    let image =
        egui::ColorImage::from_rgba_premultiplied([width as usize, height as usize], pixmap.data());
    let texture = ui.ctx().load_texture(
        format!("Ant Result {code}"),
        image,
        egui::TextureOptions::LINEAR,
    );
    ui.data_mut(|data| data.insert_temp(id, texture.clone()));
    Some(texture)
}
