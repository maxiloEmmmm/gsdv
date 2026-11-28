use crate::{ComponentTokens, IconColors, OfficialIcon, Size, Theme, ThemeMetrics};
use egui::{Color32, Rect, Response, Sense, Ui, Vec2, pos2, vec2};

/// Corner treatment for a button or avatar placeholder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkeletonShape {
    /// Use the element's standard corners.
    #[default]
    Default,
    /// Use the same width and height with fully rounded corners.
    Circle,
    /// Keep the element's standard width and use fully rounded ends.
    Round,
    /// Use sharp corners with the element's standard width.
    Square,
}

/// Content replaced by a standalone Skeleton element.
#[derive(Clone, Copy)]
pub enum SkeletonElement {
    /// A button, with button-specific width and corners.
    Button(SkeletonShape),
    /// An avatar, with equal width and height.
    Avatar(SkeletonShape),
    /// An input, with a width five times its height.
    Input,
    /// An image with the default illustration glyph.
    Image,
    /// An empty block or a block containing an Ant icon.
    Node(Option<OfficialIcon>),
}

/// Options shared by standalone loading placeholders.
#[derive(Clone, Copy, Debug, Default)]
pub struct SkeletonElementOptions {
    /// Height of button, avatar and input controls.
    pub size: Size,
    /// Animate a gradient across the surface when theme motion is enabled.
    pub active: bool,
    /// Fill the width of the parent for a button or an input.
    pub block: bool,
    /// Explicit element width in points.
    pub width: Option<f32>,
    /// Explicit element height in points.
    pub height: Option<f32>,
}

/// A placeholder width expressed in points or relative to its column.
#[derive(Clone, Copy, Debug)]
pub enum SkeletonWidth {
    /// Absolute distance in points.
    Points(f32),
    /// Proportion from zero to one.
    Fraction(f32),
}

impl SkeletonWidth {
    /// Convert the width to a usable distance. Example: 38% of 100 points becomes 38 points.
    fn resolve(self, available: f32) -> f32 {
        let width = match self {
            Self::Points(width) => width,
            Self::Fraction(fraction) => available * fraction,
        };
        if width.is_finite() {
            width.clamp(0.0, available)
        } else {
            available
        }
    }
}

/// Optional avatar shown next to the title and paragraph in a composite Skeleton.
#[derive(Clone, Copy, Debug)]
pub struct SkeletonAvatar {
    /// Rounded or square silhouette.
    pub shape: SkeletonShape,
    /// Avatar dimensions.
    pub size: Size,
}

impl Default for SkeletonAvatar {
    /// Start with Ant's large circular avatar. Example: 40 points at the default density.
    fn default() -> Self {
        Self {
            shape: SkeletonShape::Circle,
            size: Size::Large,
        }
    }
}

/// Options for a composite avatar, title and paragraph placeholder.
#[derive(Clone, Copy, Debug)]
pub struct SkeletonOptions<'a> {
    /// Animate each placeholder when theme motion is enabled.
    pub active: bool,
    /// Show the avatar with the specified dimensions and silhouette.
    pub avatar: Option<SkeletonAvatar>,
    /// Show the title bar.
    pub title: bool,
    /// Override the default title width.
    pub title_width: Option<SkeletonWidth>,
    /// Show paragraph rows.
    pub paragraph: bool,
    /// Explicit paragraph row count.
    pub rows: Option<usize>,
    /// Widths for individual rows, starting from the first.
    pub paragraph_widths: &'a [SkeletonWidth],
    /// Override the last paragraph width.
    pub last_width: Option<SkeletonWidth>,
    /// Draw fully rounded title and paragraph bars.
    pub round: bool,
    /// Local overrides for the composite skeleton's design tokens.
    pub tokens: SkeletonTokens,
    /// Local paints for the avatar, title and paragraph.
    pub appearance: SkeletonAppearance,
}

/// Semantic appearance of individual Skeleton regions.
#[derive(Clone, Copy, Debug, Default)]
pub struct SkeletonAppearance {
    /// Optional outline on the avatar.
    pub avatar_border: egui::Stroke,
    /// Optional outline on the title bar.
    pub title_border: egui::Stroke,
    /// Override the title radius independently of the paragraph.
    pub title_radius: Option<u8>,
    /// Optional fill tint for the title and its animation.
    pub title_fill: Option<Color32>,
    /// Optional fill tint for the paragraph and its animation.
    pub paragraph_fill: Option<Color32>,
}

/// Design tokens for a composite Skeleton. Omitted values follow the active theme.
#[derive(Clone, Copy, Debug, Default)]
pub struct SkeletonTokens {
    /// Resting fill and the base color of the moving gradient.
    pub gradient_from_color: Option<Color32>,
    /// Highlight at the peak of the moving gradient.
    pub gradient_to_color: Option<Color32>,
    /// Height of the title block in points.
    pub title_height: Option<f32>,
    /// Radius of title and paragraph blocks when `round` is disabled.
    pub block_radius: Option<u8>,
    /// Gap between the title and paragraph when an avatar is present.
    pub paragraph_margin_top: Option<f32>,
    /// Height of each paragraph block in points.
    pub paragraph_line_height: Option<f32>,
}

impl SkeletonTokens {
    /// Fill unset overrides from the enclosing scope. Example: a local radius retains the inherited fill.
    pub(crate) fn with_inherited(self, inherited: Self) -> Self {
        Self {
            gradient_from_color: self.gradient_from_color.or(inherited.gradient_from_color),
            gradient_to_color: self.gradient_to_color.or(inherited.gradient_to_color),
            title_height: self.title_height.or(inherited.title_height),
            block_radius: self.block_radius.or(inherited.block_radius),
            paragraph_margin_top: self.paragraph_margin_top.or(inherited.paragraph_margin_top),
            paragraph_line_height: self
                .paragraph_line_height
                .or(inherited.paragraph_line_height),
        }
    }
}

impl Default for SkeletonOptions<'_> {
    /// Enable title and paragraph with automatic proportions. Example: a plain body has three rows.
    fn default() -> Self {
        Self {
            active: false,
            avatar: None,
            title: true,
            title_width: None,
            paragraph: true,
            rows: None,
            paragraph_widths: &[],
            last_width: None,
            round: false,
            tokens: SkeletonTokens::default(),
            appearance: SkeletonAppearance::default(),
        }
    }
}

/// Show a compact group of paragraph rows. Example: `skeleton(ui, 3)`.
pub fn skeleton(ui: &mut Ui, lines: usize) {
    let tokens = ComponentTokens::current(ui).skeleton.unwrap_or_default();
    let paint = SkeletonPaint::new(ui, false, tokens);
    let height = skeleton_dimension(tokens.paragraph_line_height, 16.0);
    let radius = tokens.block_radius.unwrap_or(4);
    for index in 0..lines {
        let width = ui.available_width().min(360.0) * if index + 1 == lines { 0.64 } else { 1.0 };
        draw_block(ui, &paint, vec2(width, height), radius);
    }
}

/// Draw a title and paragraph with an optional avatar. Example: `skeleton_with(ui, SkeletonOptions::default())`.
pub fn skeleton_with(ui: &mut Ui, options: SkeletonOptions<'_>) -> Response {
    let tokens = options
        .tokens
        .with_inherited(ComponentTokens::current(ui).skeleton.unwrap_or_default());
    let paint = SkeletonPaint::new(ui, options.active, tokens);
    let metrics = ThemeMetrics::current(ui);
    let height = metrics.height(Size::Middle) / 2.0;
    let title_height = skeleton_dimension(tokens.title_height, height);
    let paragraph_height = skeleton_dimension(tokens.paragraph_line_height, height);
    let radius = if options.round {
        100
    } else {
        tokens
            .block_radius
            .unwrap_or_else(|| metrics.radius(Size::Small).nw)
    };
    let has_avatar = options.avatar.is_some();
    let appearance = options.appearance;
    let local_paint = |ui: &Ui, fill: Color32| {
        SkeletonPaint::new(
            ui,
            options.active,
            SkeletonTokens {
                gradient_from_color: Some(fill),
                ..tokens
            },
        )
    };
    let title_paint = appearance.title_fill.map(|fill| local_paint(ui, fill));
    let paragraph_paint = appearance.paragraph_fill.map(|fill| local_paint(ui, fill));
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = height;
        if let Some(avatar) = options.avatar {
            let side = metrics.height(avatar.size);
            let radius = element_radius(avatar.shape, side, 0);
            let avatar = draw_block(ui, &paint, Vec2::splat(side), radius);
            if !appearance.avatar_border.is_empty() {
                ui.painter().rect_stroke(
                    avatar.rect,
                    radius,
                    appearance.avatar_border,
                    egui::StrokeKind::Inside,
                );
            }
        }
        ui.vertical(|ui| {
            // The paragraph gaps are explicit Ant tokens, independent of egui's inherited spacing.
            ui.spacing_mut().item_spacing.y = 0.0;
            let width = finite_width(ui);
            let rows = if options.paragraph {
                options
                    .rows
                    .unwrap_or(if !has_avatar && options.title { 3 } else { 2 })
            } else {
                0
            };
            if options.title {
                if has_avatar {
                    ui.add_space(12.0);
                }
                let title_width =
                    options
                        .title_width
                        .unwrap_or(SkeletonWidth::Fraction(if rows == 0 {
                            1.0
                        } else if has_avatar {
                            0.50
                        } else {
                            0.38
                        }));
                let title_radius = appearance.title_radius.unwrap_or(radius);
                let title = draw_block(
                    ui,
                    title_paint.as_ref().unwrap_or(&paint),
                    vec2(title_width.resolve(width), title_height),
                    title_radius,
                );
                if !appearance.title_border.is_empty() {
                    ui.painter().rect_stroke(
                        title.rect,
                        title_radius,
                        appearance.title_border,
                        egui::StrokeKind::Inside,
                    );
                }
                if rows > 0 {
                    ui.add_space(if has_avatar {
                        skeleton_dimension(tokens.paragraph_margin_top, 28.0)
                    } else {
                        metrics.height(Size::Small)
                    });
                }
            }
            for row in 0..rows {
                let last = row + 1 == rows;
                let width_setting =
                    options
                        .paragraph_widths
                        .get(row)
                        .copied()
                        .unwrap_or_else(|| {
                            if last {
                                options.last_width.unwrap_or(SkeletonWidth::Fraction(
                                    if !has_avatar || !options.title || rows >= 3 {
                                        0.61
                                    } else {
                                        1.0
                                    },
                                ))
                            } else {
                                SkeletonWidth::Fraction(1.0)
                            }
                        });
                draw_block(
                    ui,
                    paragraph_paint.as_ref().unwrap_or(&paint),
                    vec2(width_setting.resolve(width), paragraph_height),
                    radius,
                );
                if !last {
                    ui.add_space(height);
                }
            }
        });
    })
    .response
}

/// Resolve a nonnegative point dimension. Example: a missing override uses the theme value.
fn skeleton_dimension(value: Option<f32>, fallback: f32) -> f32 {
    value
        .filter(|value| value.is_finite())
        .unwrap_or(fallback)
        .max(0.0)
}

/// Replace caller content while it is loading. Example: at rest the content closure returns `Some(value)`.
pub fn skeleton_loading<R>(
    ui: &mut Ui,
    loading: bool,
    options: SkeletonOptions<'_>,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    skeleton_loading_with(
        ui,
        loading,
        |ui| {
            skeleton_with(ui, options);
        },
        content,
    )
}

/// Swap any caller-drawn placeholder for its loaded content. Example: show three chart bars while loading.
pub fn skeleton_loading_with<R>(
    ui: &mut Ui,
    loading: bool,
    placeholder: impl FnOnce(&mut Ui),
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    if loading {
        placeholder(ui);
        None
    } else {
        Some(content(ui))
    }
}

/// Draw a noninteractive element placeholder. Example: an input uses a 160×32 point box at medium size.
pub fn skeleton_element(
    ui: &mut Ui,
    element: SkeletonElement,
    options: SkeletonElementOptions,
) -> Response {
    let metrics = ThemeMetrics::current(ui);
    let height = metrics.height(options.size);
    let small_radius = metrics.radius(Size::Small).nw;
    let (default_size, radius) = match element {
        SkeletonElement::Avatar(shape) => (Vec2::splat(height), element_radius(shape, height, 0)),
        SkeletonElement::Button(shape) => (
            vec2(
                if shape == SkeletonShape::Circle {
                    height
                } else {
                    height * 2.0
                },
                height,
            ),
            element_radius(shape, height, small_radius),
        ),
        SkeletonElement::Input => (vec2(height * 5.0, height), small_radius),
        SkeletonElement::Image | SkeletonElement::Node(_) => (
            Vec2::splat(metrics.height(Size::Middle) * 3.0),
            small_radius,
        ),
    };
    // Ant's circle class keeps its square dimensions even inside a block wrapper.
    let default_width = if options.block
        && matches!(
            element,
            SkeletonElement::Input
                | SkeletonElement::Button(
                    SkeletonShape::Default | SkeletonShape::Round | SkeletonShape::Square
                )
        ) {
        finite_width(ui)
    } else {
        default_size.x
    };
    let width = options
        .width
        .filter(|width| width.is_finite())
        .unwrap_or(default_width)
        .max(0.0);
    let height = options
        .height
        .filter(|height| height.is_finite())
        .unwrap_or(default_size.y)
        .max(0.0);
    let tokens = ComponentTokens::current(ui).skeleton.unwrap_or_default();
    let paint = SkeletonPaint::new(ui, options.active, tokens);
    let response = draw_block(ui, &paint, vec2(width, height), radius);
    let rect = response.rect;
    let icon_color = Color32::from_gray(191);
    if rect.is_positive() && ui.is_rect_visible(rect) {
        match element {
            SkeletonElement::Image => {
                draw_image_icon(ui, rect, icon_color, metrics.height(Size::Middle) * 1.5)
            }
            SkeletonElement::Node(Some(icon)) => {
                let side = rect.size().min_elem().min(metrics.height(Size::Large));
                icon.paint(
                    ui,
                    Rect::from_center_size(rect.center(), Vec2::splat(side)),
                    IconColors {
                        primary: icon_color,
                        secondary: icon_color,
                    },
                );
            }
            _ => {}
        }
    }
    response
}

/// Draw a Skeleton.Node with caller-painted contents. Example: center a chart glyph inside the node.
pub fn skeleton_node(
    ui: &mut Ui,
    options: SkeletonElementOptions,
    paint_content: impl FnOnce(&egui::Painter, Rect),
) -> Response {
    let response = skeleton_element(ui, SkeletonElement::Node(None), options);
    if response.rect.is_positive() && ui.is_rect_visible(response.rect) {
        let painter = ui.painter().with_clip_rect(response.rect);
        paint_content(&painter, response.rect);
    }
    response
}

/// Resolve rounded and square corner treatments for a placeholder.
fn element_radius(shape: SkeletonShape, height: f32, default: u8) -> u8 {
    match shape {
        SkeletonShape::Default => default,
        SkeletonShape::Circle | SkeletonShape::Round => (height / 2.0).ceil() as u8,
        SkeletonShape::Square => 0,
    }
}

/// Get the current width, using the intrinsic width when the parent is unconstrained.
fn finite_width(ui: &Ui) -> f32 {
    let width = ui.available_width();
    if width.is_finite() {
        width.max(0.0)
    } else {
        360.0
    }
}

/// Static fill and, when active, the animated slice of the Ant gradient.
struct SkeletonPaint {
    /// Neutral fill under the static placeholder.
    base: Color32,
    /// Cached gradient texture and its horizontal starting coordinate.
    gradient: Option<(egui::TextureHandle, f32)>,
}

impl SkeletonPaint {
    /// Resolve paint state from the theme and style motion setting. Example: disabled motion uses only the neutral fill.
    fn new(ui: &Ui, active: bool, tokens: SkeletonTokens) -> Self {
        let dark = Theme::current(ui).is_dark();
        let (base, peak) = if dark {
            (Color32::from_white_alpha(31), Color32::from_white_alpha(46))
        } else {
            (Color32::from_black_alpha(15), Color32::from_black_alpha(38))
        };
        let base = tokens.gradient_from_color.unwrap_or(base);
        let peak = tokens.gradient_to_color.unwrap_or(peak);
        let gradient = (active && ThemeMetrics::current(ui).motion).then(|| {
            let time = ui.input(|input| input.time);
            let id = ui.next_auto_id().with("skeleton animation");
            let frame = ui.ctx().cumulative_frame_nr();
            let started = ui.data_mut(|data| {
                // An absent skeleton restarts at the first gradient frame when it reappears.
                let state = data.get_temp_mut_or(id, (frame, time));
                if frame.saturating_sub(state.0) > 1 {
                    state.1 = time;
                }
                state.0 = frame;
                state.1
            });
            let phase = ((time - started).max(0.0) / 1.4).fract() as f32;
            let phase = crate::overlays::css_bezier(phase, 0.25, 0.1, 0.25, 1.0);
            (gradient_texture(ui, base, peak), 0.75 * (1.0 - phase))
        });
        Self { base, gradient }
    }
}

/// Cache the sampled 25%→37%→63% Ant gradient by its two colors.
fn gradient_texture(ui: &Ui, base: Color32, peak: Color32) -> egui::TextureHandle {
    let id = egui::Id::unique(("Ant Skeleton gradient", base, peak));
    if let Some(texture) = ui.data(|data| data.get_temp::<egui::TextureHandle>(id)) {
        return texture;
    }
    let pixels = (0..256)
        .map(|index| {
            let position = index as f32 / 255.0;
            let blend = ((position - 0.25) / 0.12)
                .min((0.63 - position) / 0.26)
                .clamp(0.0, 1.0);
            base.lerp_to_gamma(peak, blend)
        })
        .collect();
    let texture = ui.ctx().load_texture(
        "Ant Skeleton gradient",
        egui::ColorImage::new([256, 1], pixels),
        egui::TextureOptions::LINEAR,
    );
    ui.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

/// Allocate a placeholder and paint its surface with clipped rounded corners.
fn draw_block(ui: &mut Ui, paint: &SkeletonPaint, size: Vec2, radius: u8) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    if rect.is_positive() && ui.is_rect_visible(rect) {
        if let Some((texture, start)) = &paint.gradient {
            let uv = Rect::from_min_max(pos2(*start, 0.0), pos2(*start + 0.25, 1.0));
            ui.painter().add(
                egui::epaint::RectShape::filled(rect, radius, Color32::WHITE)
                    .with_texture(texture.id(), uv),
            );
            ui.ctx().request_repaint();
        } else {
            ui.painter().rect_filled(rect, radius, paint.base);
        }
    }
    response
}

/// Paint the picture frame, sun and mountain silhouette for an image placeholder.
fn draw_image_icon(ui: &Ui, rect: Rect, color: Color32, size: f32) {
    let side = rect.size().min_elem().min(size);
    let frame = Rect::from_center_size(rect.center(), vec2(side, side * 0.8));
    let stroke = side * 0.066;
    let painter = ui.painter();
    painter.rect_stroke(
        frame,
        stroke,
        egui::Stroke::new(stroke, color),
        egui::StrokeKind::Inside,
    );
    let point = |x: f32, y: f32| frame.min + frame.size() * vec2(x, y);
    painter.circle_filled(point(0.232, 0.291), side * 0.1, color);
    let mut mountain = egui::Mesh::default();
    for vertex in [
        point(0.133, 0.831),
        point(0.300, 0.500),
        point(0.383, 0.604),
        point(0.650, 0.271),
        point(0.867, 0.541),
        point(0.867, 0.833),
        point(0.133, 0.833),
    ] {
        mountain.colored_vertex(vertex, color);
    }
    for [a, b, c] in [[0, 1, 2], [0, 2, 6], [2, 3, 4], [2, 4, 5], [2, 5, 6]] {
        mountain.add_triangle(a, b, c);
    }
    painter.add(egui::Shape::mesh(mountain));
}
