mod border_beam;
mod watermark;
use crate::backdrop;
pub use border_beam::*;
pub use watermark::*;

use crate::{
    Button, ButtonColor, ButtonVariant, IconColors, IconPlacement, IconStyle, OfficialIcon, Theme,
    ThemeMetrics,
};
use egui::{
    Align2, Color32, Id, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, emath::Rot2, pos2, vec2,
};

/// Built-in outline icons for common actions and statuses.
#[derive(Clone, Copy, Debug)]
pub enum Icon {
    /// Addition.
    Plus,
    /// Dismissal.
    Close,
    /// Confirmation.
    Check,
    /// Search.
    Search,
    /// Information.
    Info,
    /// Warning.
    Warning,
}

/// Paint an icon in a square. Example: `icon(ui, Icon::Search, 16.0, theme.text)`.
pub fn icon(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> Response {
    let size = size.max(1.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let point = |x, y| rect.min + vec2(x * size, y * size);
    let painter = ui.painter();
    let stroke = Stroke::new((size / 12.0).max(1.0), color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([point(a.0, a.1), point(b.0, b.1)], stroke)
    };
    match icon {
        Icon::Plus => {
            line((0.2, 0.5), (0.8, 0.5));
            line((0.5, 0.2), (0.5, 0.8));
        }
        Icon::Close => {
            line((0.25, 0.25), (0.75, 0.75));
            line((0.75, 0.25), (0.25, 0.75));
        }
        Icon::Check => {
            line((0.18, 0.51), (0.41, 0.73));
            line((0.41, 0.73), (0.82, 0.27));
        }
        Icon::Search => {
            painter.circle_stroke(point(0.42, 0.42), size * 0.26, stroke);
            line((0.61, 0.61), (0.83, 0.83));
        }
        Icon::Info | Icon::Warning => {
            painter.circle_stroke(rect.center(), size * 0.39, stroke);
            let glyph = if matches!(icon, Icon::Info) { "i" } else { "!" };
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                glyph,
                egui::FontId::proportional(size * 0.58),
                color,
            );
        }
    }
    response
}

/// Display a loaded texture with a click-to-open preview. Example: `image(ui, id, texture, size, "Landscape", &mut preview)`.
pub fn image(
    ui: &mut Ui,
    id: Id,
    texture: egui::TextureId,
    size: Vec2,
    label: &str,
    preview: &mut bool,
) -> Response {
    image_with(
        ui,
        id,
        ImagePreviewItem {
            texture,
            size,
            label,
        },
        preview,
        ImageOptions::default(),
    )
}

/// Settings for the thumbnail and its fullscreen preview.
#[derive(Clone, Copy, Debug)]
pub struct ImageOptions {
    /// Allow the thumbnail to open the preview.
    pub preview: bool,
    /// Draw the preview cover when hovering or focusing the thumbnail.
    pub cover: bool,
    /// Texture substituted in the preview.
    pub preview_texture: Option<egui::TextureId>,
    /// Settings for the fullscreen preview.
    pub viewer: ImageViewerOptions,
}

impl Default for ImageOptions {
    /// Enable the standard thumbnail cover and viewer.
    fn default() -> Self {
        Self {
            preview: true,
            cover: true,
            preview_texture: None,
            viewer: ImageViewerOptions::default(),
        }
    }
}

/// Controls for preview zoom, movement, and the mask.
#[derive(Clone, Copy, Debug)]
pub struct ImageViewerOptions {
    /// Draw a mask behind the image.
    pub mask: bool,
    /// Close the viewer when the mask is clicked.
    pub mask_closable: bool,
    /// Allow pointer wheel zoom.
    pub wheel: bool,
    /// Allow image dragging.
    pub movable: bool,
    /// Minimum allowed scale.
    pub min_scale: f32,
    /// Maximum allowed scale.
    pub max_scale: f32,
    /// Added scale in each zoom action. Example: 0.5 scales by 1.5.
    pub scale_step: f32,
}

/// Geometry, active image and limits available to a custom preview toolbar.
#[derive(Clone, Copy, Debug)]
pub struct ImageToolbarInfo<'a> {
    /// Texture and accessible label of the image currently in the viewer.
    pub image: ImagePreviewItem<'a>,
    /// Image transform before the toolbar applies its next command.
    pub transform: ImagePreviewTransform,
    /// Active index, starting at zero.
    pub current: usize,
    /// Number of preview images.
    pub total: usize,
    /// Smallest allowed scale.
    pub min_scale: f32,
    /// Largest allowed scale.
    pub max_scale: f32,
}

/// Commands that a custom Image toolbar can send to the preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageToolbarAction {
    /// Mirror horizontally.
    FlipX,
    /// Mirror vertically.
    FlipY,
    /// Turn counterclockwise.
    RotateLeft,
    /// Turn clockwise.
    RotateRight,
    /// Increase zoom by one step.
    ZoomIn,
    /// Decrease zoom by one step.
    ZoomOut,
    /// Restore the centered, untransformed image.
    Reset,
    /// Move to an image in the group by index.
    Show(usize),
    /// Dismiss the preview.
    Close,
}

/// Location of the thumbnail's hover and keyboard focus cover.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageCoverPlacement {
    /// Cover the full thumbnail.
    #[default]
    Center,
    /// Show a strip along the top edge.
    Top,
    /// Show a strip along the bottom edge.
    Bottom,
}

/// Layout and custom content for an Image cover.
#[derive(Clone, Copy)]
pub struct ImageCover<'a> {
    /// Location of the cover within the thumbnail.
    pub placement: ImageCoverPlacement,
    /// Height of a top or bottom strip in points.
    pub height: f32,
    /// Paint decorative content within the cover rectangle. Omitting this shows Ant's Preview label.
    pub render: Option<&'a dyn Fn(&mut Ui, Rect)>,
}

impl Default for ImageCover<'_> {
    /// Cover the whole thumbnail and use Ant's default preview content.
    fn default() -> Self {
        Self {
            placement: ImageCoverPlacement::Center,
            height: 22.0,
            render: None,
        }
    }
}

/// Optional rendering extensions for a single image or a group.
#[derive(Default)]
pub struct ImagePreviewPresentation<'a> {
    /// Draw a 4-point blurred snapshot of the viewport behind the mask while the preview is open.
    pub blur_mask: bool,
    /// Paint in the toolbar area and return an optional command. A closure returning `None` may draw nothing.
    pub toolbar: Option<&'a mut ImageToolbarRenderer<'a>>,
    /// Customize the placement and content of thumbnail covers.
    pub cover: ImageCover<'a>,
    /// Decorate the outer thumbnail bounds with padding and a border.
    pub thumbnail: ImageThumbnailStyle,
    /// Replace the fullscreen texture with host-rendered content.
    pub render_image: Option<&'a mut ImagePreviewRenderer<'a>>,
}

/// Appearance of a loaded Image thumbnail's outer frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct ImageThumbnailStyle {
    /// Spacing around the image before the outer border.
    pub padding: u8,
    /// Outer border thickness and color.
    pub border: Stroke,
    /// Outer frame radius in points.
    pub radius: u8,
    /// Radius of the image itself, independent of its outer frame.
    pub image_radius: u8,
}

/// Paint custom content at the preview's size. Example: draw host video controls in the allocated bounds.
pub type ImagePreviewRenderer<'a> = dyn FnMut(&mut Ui, Rect, ImageToolbarInfo<'_>) + 'a;

/// Custom Image toolbar content. Example: a reset button returns `ImageToolbarAction::Reset`.
pub type ImageToolbarRenderer<'a> =
    dyn FnMut(&mut Ui, ImageToolbarInfo<'_>) -> Option<ImageToolbarAction> + 'a;

/// Geometry reported after an Image preview interaction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImagePreviewTransform {
    /// Position relative to the viewport center.
    pub offset: Vec2,
    /// Rotation clockwise in degrees.
    pub rotation: i32,
    /// Scale relative to the fitted image.
    pub scale: f32,
    /// Whether the image is mirrored horizontally.
    pub flip_x: bool,
    /// Whether the image is mirrored vertically.
    pub flip_y: bool,
}

impl Default for ImagePreviewTransform {
    /// Use the original centered image without rotation or mirroring.
    fn default() -> Self {
        Self {
            offset: Vec2::ZERO,
            rotation: 0,
            scale: 1.0,
            flip_x: false,
            flip_y: false,
        }
    }
}

/// User actions that change the preview geometry or its current image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageTransformAction {
    /// Move the image by dragging.
    Move,
    /// Enlarge or shrink the image with the mouse wheel.
    Wheel,
    /// Toggle scale using a double click.
    DoubleClick,
    /// Enlarge the image via the toolbar.
    ZoomIn,
    /// Shrink the image via the toolbar.
    ZoomOut,
    /// Rotate a quarter turn counterclockwise.
    RotateLeft,
    /// Rotate a quarter turn clockwise.
    RotateRight,
    /// Mirror horizontally.
    FlipX,
    /// Mirror vertically.
    FlipY,
    /// Return a dragged image to its permitted travel range.
    DragRebound,
    /// Reset the geometry for the preceding group image.
    Previous,
    /// Reset the geometry for the following group image.
    Next,
    /// Reset the geometry when closing the viewer.
    Close,
    /// Reset the geometry from the toolbar.
    Reset,
}

/// Current geometry paired with the action that changed it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageTransformEvent {
    /// Action applied to the image.
    pub action: ImageTransformAction,
    /// Geometry after application.
    pub transform: ImagePreviewTransform,
}

/// Retrieve the preview's transform events once after rendering it.
/// Example: use the same id that was passed to `image_with` or `image_preview_group_with`.
pub fn take_image_transform_events(ctx: &egui::Context, id: Id) -> Vec<ImageTransformEvent> {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        data.remove_temp::<(u64, Vec<ImageTransformEvent>)>(id.with("image-transform-events"))
    })
    .filter(|(rendered_frame, _)| *rendered_frame == frame)
    .map(|(_, events)| events)
    .unwrap_or_default()
}

impl Default for ImageViewerOptions {
    /// Use the standard dismissible mask and a 1–50 scale range.
    fn default() -> Self {
        Self {
            mask: true,
            mask_closable: true,
            wheel: true,
            movable: true,
            min_scale: 1.0,
            max_scale: 50.0,
            scale_step: 0.5,
        }
    }
}

impl ImageViewerOptions {
    /// Resolve finite zoom parameters. Example: a reversed maximum is raised to the minimum.
    fn normalized(mut self) -> Self {
        let valid_scale = |scale: f32, fallback: f32| {
            if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                fallback
            }
        };
        self.min_scale = valid_scale(self.min_scale, 1.0);
        self.max_scale = valid_scale(self.max_scale, 50.0).max(self.min_scale);
        self.scale_step = valid_scale(self.scale_step, 0.5);
        self
    }
}

/// Display a loaded thumbnail and manage the configured preview.
pub fn image_with(
    ui: &mut Ui,
    id: Id,
    item: ImagePreviewItem<'_>,
    preview: &mut bool,
    options: ImageOptions,
) -> Response {
    image_presented(
        ui,
        id,
        item,
        preview,
        options,
        ImagePreviewPresentation::default(),
    )
}

/// Configure preview presentation. Example: choose a blurred mask and a toolbar containing Reset.
pub fn image_presented(
    ui: &mut Ui,
    id: Id,
    item: ImagePreviewItem<'_>,
    preview: &mut bool,
    options: ImageOptions,
    presentation: ImagePreviewPresentation<'_>,
) -> Response {
    let old = *preview;
    if !options.preview {
        *preview = false;
    }
    let mut response = image_thumbnail(
        ui,
        id.with("thumbnail"),
        item,
        options.preview,
        (options.cover && !*preview).then_some(presentation.cover),
        presentation.thumbnail,
    );
    let rect = response.rect;
    if response.clicked() {
        *preview = true;
    }
    let was_open = *preview;
    configured_image_preview(
        ui,
        id,
        ImagePreviewItem {
            texture: options.preview_texture.unwrap_or(item.texture),
            ..item
        },
        response.interact_pointer_pos().unwrap_or(rect.center()),
        preview,
        options.viewer,
        presentation,
    );
    if was_open && !*preview {
        response.request_focus();
    }
    if old != *preview {
        response.mark_changed();
    }
    response
}

/// Current loading state of the image source.
#[derive(Clone, Copy, Debug)]
pub enum ImageSource {
    /// Display a loaded texture.
    Loaded(egui::TextureId),
    /// Display a placeholder until the caller supplies a texture.
    Loading(Option<f32>),
    /// Display a fallback image or the accessible alternative text.
    Failed,
}

/// Content dimensions and fallback for an asynchronously loaded image.
#[derive(Clone, Copy, Debug)]
pub struct ImageContent<'a> {
    /// Current source or loading state.
    pub source: ImageSource,
    /// Texture displayed when loading fails.
    pub fallback: Option<egui::TextureId>,
    /// Placeholder texture displayed before the primary texture is available.
    pub placeholder: Option<egui::TextureId>,
    /// Bounds in points.
    pub size: Vec2,
    /// Accessible image description.
    pub label: &'a str,
}

/// Display a caller-owned image source and its loading or failure state.
/// Example: failed with a fallback texture shows the fallback until the source changes.
pub fn image_content(
    ui: &mut Ui,
    id: Id,
    content: ImageContent<'_>,
    preview: &mut bool,
    options: ImageOptions,
) -> Response {
    image_content_presented(
        ui,
        id,
        content,
        preview,
        options,
        ImagePreviewPresentation::default(),
    )
}

/// Apply the configured preview presentation to loaded and fallback textures.
pub fn image_content_presented(
    ui: &mut Ui,
    id: Id,
    content: ImageContent<'_>,
    preview: &mut bool,
    options: ImageOptions,
    presentation: ImagePreviewPresentation<'_>,
) -> Response {
    if let Some(texture) = match content.source {
        ImageSource::Loaded(texture) => Some(texture),
        ImageSource::Failed => content.fallback,
        ImageSource::Loading(_) => None,
    } {
        return image_presented(
            ui,
            id,
            ImagePreviewItem {
                texture,
                size: content.size,
                label: content.label,
            },
            preview,
            options,
            presentation,
        );
    }
    let was_open = *preview;
    *preview = false;
    backdrop::clear(ui.ctx(), id);
    ui.data_mut(|data| data.remove::<ImageTransform>(id.with("image-transform")));
    ui.ctx()
        .animate_bool_with_time(id.with("appear"), false, 0.0);
    let (rect, mut response) = ui.allocate_exact_size(content.size.max(Vec2::ZERO), Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Image, ui.is_enabled(), content.label)
    });
    if was_open {
        response.mark_changed();
    }
    if !rect.is_positive() || !ui.is_rect_visible(rect) {
        return response;
    }
    let theme = Theme::current(ui);
    match content.source {
        ImageSource::Loading(progress) => {
            if let Some(texture) = content.placeholder {
                paint_image(ui, texture, rect);
            }
            paint_image_progress(ui, rect, progress, content.placeholder.is_some(), theme);
        }
        ImageSource::Failed => {
            ui.painter().rect_filled(rect, 0, theme.disabled_fill);
            if let Some(icon) = OfficialIcon::find("picture", IconStyle::Outlined) {
                let size = rect.size().min_elem().min(24.0);
                icon.paint(
                    ui,
                    Rect::from_center_size(rect.center() - vec2(0.0, 8.0), Vec2::splat(size)),
                    IconColors {
                        primary: theme.muted,
                        secondary: theme.muted,
                    },
                );
            }
            ui.painter().with_clip_rect(rect).text(
                rect.center() + vec2(0.0, 12.0),
                Align2::CENTER_CENTER,
                content.label,
                ThemeMetrics::current(ui).font(crate::Size::Middle),
                theme.text,
            );
        }
        ImageSource::Loaded(_) => {}
    }
    response
}

/// Paint Image's watercolor loading surface and optional percentage. Example: 0.6 -> 60%.
fn paint_image_progress(
    ui: &Ui,
    rect: Rect,
    progress: Option<f32>,
    has_placeholder: bool,
    theme: Theme,
) {
    let metrics = ThemeMetrics::current(ui);
    let time = if metrics.motion {
        ui.ctx().request_repaint();
        ui.input(|input| (input.time.rem_euclid(8.0) * std::f64::consts::TAU / 8.0) as f32)
    } else {
        0.0
    };
    let painter = ui.painter().with_clip_rect(rect);
    if !has_placeholder {
        // Smoothly blend the ink clouds across the thumbnail at a fixed mesh density.
        let ink = [
            (vec2(0.25, 0.3), Color32::from_rgb(100, 180, 255)),
            (vec2(0.75, 0.45), Color32::from_rgb(180, 140, 255)),
            (vec2(0.50, 0.70), Color32::from_rgb(100, 220, 220)),
            (vec2(0.60, 0.20), Color32::from_rgb(255, 150, 200)),
            (vec2(0.20, 0.75), Color32::from_rgb(160, 190, 255)),
        ];
        const CELLS: u32 = 8;
        let mut mesh = egui::Mesh::default();
        for y in 0..=CELLS {
            for x in 0..=CELLS {
                let coordinate = vec2(x as f32 / CELLS as f32, y as f32 / CELLS as f32);
                let mut color = theme.surface;
                for (index, (center, ink)) in ink.iter().enumerate() {
                    let angle = time + index as f32 * 2.4;
                    let center = *center + Vec2::angled(angle) * 0.12;
                    let influence = (-(coordinate - center).length_sq() / 0.26).exp() * 0.11;
                    color = color.lerp_to_gamma(*ink, influence);
                }
                mesh.colored_vertex(rect.min + rect.size() * coordinate, color);
                if x > 0 && y > 0 {
                    let corner = y * (CELLS + 1) + x;
                    mesh.add_triangle(corner - CELLS - 2, corner - CELLS - 1, corner);
                    mesh.add_triangle(corner - CELLS - 2, corner, corner - 1);
                }
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }
    let Some(progress) = progress.filter(|value| value.is_finite()) else {
        return;
    };
    let progress = progress.clamp(0.0, 1.0);
    let width = (rect.width() - 48.0).max(0.0);
    let rail = Rect::from_center_size(rect.center() - vec2(0.0, 8.0), vec2(width, 6.0));
    painter.rect_filled(rail, 2, Color32::from_white_alpha(128));
    let filled = Rect::from_min_size(rail.min, vec2(width * progress, 6.0));
    if filled.is_positive() {
        let left_color = Color32::from_rgba_unmultiplied(120, 170, 255, 217);
        let right_color = Color32::from_rgba_unmultiplied(160, 150, 245, 217);
        let mut track = egui::Mesh::default();
        for (point, color) in [
            (filled.left_top(), left_color),
            (filled.right_top(), right_color),
            (filled.right_bottom(), right_color),
            (filled.left_bottom(), left_color),
        ] {
            track.colored_vertex(point, color);
        }
        track.add_triangle(0, 1, 2);
        track.add_triangle(0, 2, 3);
        painter.add(egui::Shape::mesh(track));
    }
    painter.text(
        rect.center() + vec2(0.0, 10.0),
        Align2::CENTER_CENTER,
        format!("{:.0}%", progress * 100.0),
        metrics.font(crate::Size::Middle),
        theme.secondary_text(),
    );
}

/// A thumbnail and its matching preview in an Ant Design Image group.
#[derive(Clone, Copy, Debug)]
pub struct ImagePreviewItem<'a> {
    /// Loaded texture shared by the thumbnail and the lightbox.
    pub texture: egui::TextureId,
    /// Thumbnail dimensions in points.
    pub size: Vec2,
    /// Accessible name for the image and its thumbnail.
    pub label: &'a str,
}

/// Display and interaction options shared by a thumbnail group.
#[derive(Clone, Copy, Debug)]
pub struct ImageGroupOptions<'a> {
    /// Whether the group can display its full-window preview.
    pub preview: bool,
    /// Draw the hover and keyboard-focus cover on eligible thumbnails.
    pub cover: bool,
    /// Substitute preview textures by matching thumbnail index.
    pub preview_textures: &'a [Option<egui::TextureId>],
    /// Apply zoom, drag, wheel and mask settings to the whole group.
    pub viewer: ImageViewerOptions,
}

impl Default for ImageGroupOptions<'_> {
    /// Use default thumbnail covers and viewer settings.
    fn default() -> Self {
        Self {
            preview: true,
            cover: true,
            preview_textures: &[],
            viewer: ImageViewerOptions::default(),
        }
    }
}

/// Lay out thumbnails and show a controlled preview. Example: setting `Some(1)` opens the second image.
pub fn image_preview_group(
    ui: &mut Ui,
    id: Id,
    items: &[ImagePreviewItem<'_>],
    current: &mut Option<usize>,
) -> Response {
    image_preview_group_with(ui, id, items, current, ImageGroupOptions::default())
}

/// Open a controlled group with shared preview options. Example: `preview: false` makes all images passive.
pub fn image_preview_group_with(
    ui: &mut Ui,
    id: Id,
    items: &[ImagePreviewItem<'_>],
    current: &mut Option<usize>,
    options: ImageGroupOptions<'_>,
) -> Response {
    image_preview_group_presented(
        ui,
        id,
        items,
        current,
        options,
        ImagePreviewPresentation::default(),
    )
}

/// Render a group with a custom toolbar or a blurred mask. Example: a toolbar can show image two with `Show(1)`.
pub fn image_preview_group_presented(
    ui: &mut Ui,
    id: Id,
    items: &[ImagePreviewItem<'_>],
    current: &mut Option<usize>,
    options: ImageGroupOptions<'_>,
    presentation: ImagePreviewPresentation<'_>,
) -> Response {
    let before = *current;
    *current = before.filter(|index| options.preview && *index < items.len());
    let focus_id = id.with("trigger");
    let restore_id = id.with("restore-trigger");
    let thumbnails = ui
        .push_id(id, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut opening = None;
                for (index, item) in items.iter().copied().enumerate() {
                    let thumbnail = ui
                        .push_id(index, |ui| {
                            image_thumbnail(
                                ui,
                                id.with(index).with("thumbnail"),
                                item,
                                options.preview,
                                (options.cover && current.is_none()).then_some(presentation.cover),
                                presentation.thumbnail,
                            )
                        })
                        .inner;
                    if thumbnail.clicked() {
                        *current = Some(index);
                        opening = Some(
                            thumbnail
                                .interact_pointer_pos()
                                .unwrap_or(thumbnail.rect.center()),
                        );
                        ui.data_mut(|data| data.insert_temp(focus_id, Some(thumbnail.id)));
                    }
                }
                opening
            })
        })
        .inner;
    let mut response = thumbnails.response;
    if ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
        && let Some(trigger) = ui
            .data_mut(|data| data.remove_temp::<Option<Id>>(restore_id))
            .flatten()
    {
        ui.memory_mut(|memory| memory.request_focus(trigger));
    }
    let transform_id = id.with("image-transform");
    let item_id = id.with("image-current");
    if let Some(index) = *current
        && let Some(item) = items.get(index).copied()
    {
        let item = ImagePreviewItem {
            texture: options
                .preview_textures
                .get(index)
                .copied()
                .flatten()
                .unwrap_or(item.texture),
            ..item
        };
        let previous = ui.data(|data| data.get_temp::<(usize, egui::TextureId)>(item_id));
        let mut transform = ui
            .data(|data| data.get_temp::<ImageTransform>(transform_id))
            .unwrap_or_else(|| ImageTransform {
                origin: thumbnails.inner.unwrap_or(response.rect.center()),
                ..Default::default()
            });
        // A controlled index can change directly, including when a texture is replaced.
        if previous.is_some_and(|previous| previous != (index, item.texture)) {
            transform = ImageTransform {
                focused: transform.focused,
                origin: transform.origin,
                ..Default::default()
            };
        }
        let (closed, offset) = image_preview(
            ui,
            id,
            item,
            Some((index, items.len())),
            &mut transform,
            options.viewer,
            presentation,
        );
        if closed {
            *current = None;
            if let Some(trigger) = ui
                .data_mut(|data| data.remove_temp::<Option<Id>>(focus_id))
                .flatten()
            {
                // The modal continues blocking the thumbnails on the closing frame.
                ui.data_mut(|data| data.insert_temp(restore_id, Some(trigger)));
                ui.ctx().request_repaint();
            }
        } else {
            *current = index
                .checked_add_signed(offset)
                .filter(|index| *index < items.len())
                .or(Some(index));
            ui.data_mut(|data| {
                data.insert_temp(transform_id, transform);
                data.insert_temp(item_id, (index, item.texture));
            });
            if *current != Some(index) {
                ui.ctx().request_repaint();
            }
        }
    } else {
        *current = None;
        ui.ctx()
            .animate_bool_with_time(id.with("appear"), false, 0.0);
    }
    if current.is_none() {
        backdrop::clear(ui.ctx(), id);
        ui.data_mut(|data| {
            data.remove::<ImageTransform>(transform_id);
            data.remove::<(usize, egui::TextureId)>(item_id);
            data.remove::<Option<Id>>(focus_id);
        });
    }
    if *current != before {
        response.mark_changed();
    }
    response
}

/// Paint a clickable thumbnail. Example: hovering shows the Ant Image cover.
fn image_thumbnail(
    ui: &mut Ui,
    id: Id,
    item: ImagePreviewItem<'_>,
    can_preview: bool,
    cover: Option<ImageCover<'_>>,
    style: ImageThumbnailStyle,
) -> Response {
    let padding = f32::from(style.padding) + style.border.width.max(0.0);
    let (_, outer) = ui.allocate_space(item.size.max(Vec2::ZERO) + Vec2::splat(padding * 2.0));
    let rect = outer.shrink(padding);
    ui.painter()
        .rect_stroke(outer, style.radius, style.border, egui::StrokeKind::Inside);
    // Covers add a child Ui only while painted. Keep the thumbnail's focus ID
    // stable when a preceding item's cover appears or disappears.
    let response = ui.interact(
        rect,
        id,
        if can_preview {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = if can_preview {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let role = if can_preview {
        egui::Role::Button
    } else {
        egui::Role::Image
    };
    response.widget_info(|| egui::WidgetInfo::labeled(role, ui.is_enabled(), item.label));
    if style.image_radius == 0 {
        paint_image(ui, item.texture, rect);
    } else {
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        ui.painter().add(
            egui::epaint::RectShape::filled(rect, style.image_radius, Color32::WHITE)
                .with_texture(item.texture, uv),
        );
    }
    if can_preview && ui.is_enabled() && ui.is_rect_visible(rect) {
        let keyboard_focus = image_thumbnail_keyboard_focus(ui, &response);
        if let Some(cover) = cover {
            let duration = if ThemeMetrics::current(ui).motion {
                0.3
            } else {
                0.0
            };
            let opacity = ui.ctx().animate_bool_with_time(
                response.id.with("cover opacity"),
                response.hovered() || keyboard_focus,
                duration,
            );
            if opacity > 0.0 {
                paint_image_cover(ui, response.id, rect, cover, opacity);
            }
        }
        if keyboard_focus && ThemeMetrics::current(ui).focus_outline {
            ui.painter().rect_stroke(
                rect.expand(1.0),
                0,
                Stroke::new(3.0, Theme::current(ui).primary.background_active),
                egui::StrokeKind::Outside,
            );
        }
    }
    response
}

/// Preserve the keyboard focus treatment without showing it for pointer-acquired focus.
fn image_thumbnail_keyboard_focus(ui: &Ui, response: &Response) -> bool {
    if !response.has_focus() {
        return false;
    }
    let id = response.id.with("cover keyboard focus");
    if response.gained_focus()
        || response.is_pointer_button_down_on()
        || response.clicked_by(egui::PointerButton::Primary)
    {
        let keyboard = !response.is_pointer_button_down_on()
            && !response.clicked_by(egui::PointerButton::Primary);
        ui.data_mut(|data| data.insert_temp(id, keyboard));
        keyboard
    } else {
        ui.data(|data| data.get_temp(id)).unwrap_or_default()
    }
}

/// Paint a cover within the thumbnail, including the image's 30% black backdrop.
fn paint_image_cover(ui: &mut Ui, id: Id, thumbnail: Rect, cover: ImageCover<'_>, opacity: f32) {
    let height = if cover.height.is_finite() {
        cover.height
    } else {
        22.0
    };
    let height = height.clamp(0.0, thumbnail.height());
    let bounds = match cover.placement {
        ImageCoverPlacement::Center => thumbnail,
        ImageCoverPlacement::Top => {
            Rect::from_min_size(thumbnail.min, vec2(thumbnail.width(), height))
        }
        ImageCoverPlacement::Bottom => Rect::from_min_size(
            pos2(thumbnail.left(), thumbnail.bottom() - height),
            vec2(thumbnail.width(), height),
        ),
    };
    if !bounds.is_positive() {
        return;
    }
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id.with("preview cover"))
            .max_rect(bounds)
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    child.set_clip_rect(ui.clip_rect().intersect(bounds));
    child.multiply_opacity(opacity);
    child
        .painter()
        .rect_filled(bounds, 0.0, Color32::from_black_alpha(77));
    if let Some(render) = cover.render {
        render(&mut child, bounds);
    } else {
        let painter = child.painter();
        let galley = painter.layout_no_wrap(
            "Preview".to_owned(),
            ThemeMetrics::current(&child).font(crate::Size::Middle),
            Color32::WHITE,
        );
        let icon_center = bounds.center() - vec2((galley.size().x + 8.0) * 0.5, 0.0);
        preview_icon(&child, "eye", icon_center, 14.0, Color32::WHITE, false);
        painter.galley(
            icon_center + vec2(15.0, -galley.size().y * 0.5),
            galley,
            Color32::WHITE,
        );
    }
}

/// Show a full-window preview for a loaded texture. Example: an Upload image uses its own thumbnail origin.
pub(crate) fn loaded_image_preview(
    ui: &Ui,
    id: Id,
    texture: egui::TextureId,
    size: Vec2,
    label: &str,
    origin: Pos2,
    open: &mut bool,
) {
    configured_image_preview(
        ui,
        id,
        ImagePreviewItem {
            texture,
            size,
            label,
        },
        origin,
        open,
        ImageViewerOptions::default(),
        ImagePreviewPresentation::default(),
    );
}

/// Manage the view state until the configured preview is dismissed.
fn configured_image_preview(
    ui: &Ui,
    id: Id,
    item: ImagePreviewItem<'_>,
    origin: Pos2,
    open: &mut bool,
    options: ImageViewerOptions,
    presentation: ImagePreviewPresentation<'_>,
) {
    let state_id = id.with("image-transform");
    if *open {
        let mut state = ui
            .data(|data| data.get_temp::<ImageTransform>(state_id))
            .unwrap_or_else(|| ImageTransform {
                origin,
                ..Default::default()
            });
        if image_preview(ui, id, item, None, &mut state, options, presentation).0 {
            *open = false;
            ui.data_mut(|data| data.remove::<ImageTransform>(state_id));
        } else {
            ui.data_mut(|data| data.insert_temp(state_id, state));
        }
    } else {
        backdrop::clear(ui.ctx(), id);
        ui.data_mut(|data| data.remove::<ImageTransform>(state_id));
        ui.ctx()
            .animate_bool_with_time(id.with("appear"), false, 0.0);
    }
}

/// Preview geometry owned by one open image. A fresh preview starts at its intrinsic size.
#[derive(Clone)]
struct ImageTransform {
    /// Current zoom between 1× and 50×.
    zoom: f32,
    /// Image offset from the viewport center.
    offset: Vec2,
    /// Clockwise 90-degree turns, normalized with Euclidean remainder.
    turns: i32,
    /// Mirror across the vertical screen axis.
    flip_x: bool,
    /// Mirror across the horizontal screen axis.
    flip_y: bool,
    /// Pointer or thumbnail center used by the entrance motion.
    origin: Pos2,
    /// Whether focus has entered the dialog since opening.
    focused: bool,
}

impl Default for ImageTransform {
    /// Start centered and untransformed. Example: default zoom is 1×.
    fn default() -> Self {
        Self {
            zoom: 1.0,
            offset: Vec2::ZERO,
            turns: 0,
            flip_x: false,
            flip_y: false,
            origin: Pos2::ZERO,
            focused: false,
        }
    }
}

impl ImageTransform {
    /// Expose transform values without the viewer's layout state. Example: one turn is 90 degrees.
    fn snapshot(&self) -> ImagePreviewTransform {
        ImagePreviewTransform {
            offset: self.offset,
            rotation: self.turns * 90,
            scale: self.zoom,
            flip_x: self.flip_x,
            flip_y: self.flip_y,
        }
    }

    /// Zoom around a screen point. Example: centered zoom keeps the image centered.
    fn zoom_at(&mut self, multiplier: f32, pivot: Pos2, center: Pos2, options: ImageViewerOptions) {
        let next = (self.zoom * multiplier).clamp(options.min_scale, options.max_scale);
        self.offset = if next == 1.0 && multiplier < 1.0 {
            Vec2::ZERO
        } else {
            let ratio = next / self.zoom;
            self.offset * ratio + (pivot - center) * (1.0 - ratio)
        };
        self.zoom = next;
    }

    /// Return a released image to its reachable area. Example: a small image returns to the center.
    fn rebound(&mut self, viewport: Rect, image_size: Vec2) {
        let available = viewport.size();
        if image_size.x <= available.x && image_size.y <= available.y {
            self.offset = Vec2::ZERO;
        } else {
            let limit = (image_size - available).abs() * 0.5;
            self.offset = self.offset.clamp(-limit, limit);
        }
    }

    /// Return the visible rectangle dimensions after rotating by a quarter turn.
    fn rotated_size(&self, size: Vec2) -> Vec2 {
        if self.turns % 2 == 0 {
            size
        } else {
            vec2(size.y, size.x)
        }
    }
}

/// Render and operate a full-window preview. Example: click outside the image to dismiss it.
fn image_preview(
    ui: &Ui,
    id: Id,
    item: ImagePreviewItem<'_>,
    group: Option<(usize, usize)>,
    state: &mut ImageTransform,
    options: ImageViewerOptions,
    mut presentation: ImagePreviewPresentation<'_>,
) -> (bool, isize) {
    let options = options.normalized();
    state.zoom = state.zoom.clamp(options.min_scale, options.max_scale);
    let ctx = ui.ctx();
    let viewport = ctx.content_rect();
    let footer_shift = if presentation.toolbar.is_some() {
        12.0
    } else {
        0.0
    };
    let backdrop = backdrop::begin(ctx, id, options.mask && presentation.blur_mask);
    let area = egui::Area::new(id)
        .kind(egui::UiKind::Modal)
        .order(egui::Order::Foreground)
        .fixed_pos(viewport.min)
        .default_size(viewport.size())
        .sense(Sense::hover())
        .fade_in(false)
        .accessible_name(item.label);
    let layer = area.layer();
    crate::stacking::register(
        ctx,
        layer,
        Some(ui.layer_id()),
        crate::stacking::PopupType::ImagePreview,
    );
    let duration = if ThemeMetrics::current(ui).motion {
        0.3
    } else {
        0.0
    };
    let motion = ctx.animate_bool_with_time(id.with("appear"), true, duration);
    let mut events = Vec::new();
    // Use the modal's interaction layer to block the host UI, while the mask and image
    // use their own hit regions inside the viewport. The framework frame stays transparent.
    let modal = egui::Modal::new(id)
        .area(area)
        .frame(egui::Frame::NONE)
        .backdrop_color(Color32::TRANSPARENT)
        .show(ctx, |ui| {
            crate::stacking::scoped_parent(ctx, layer, || {
                ui.set_min_size(viewport.size());
                ui.set_clip_rect(viewport);
                // Capture the underlying frame with the preview's paint hidden, while still blocking clicks.
                if backdrop.capturing {
                    ui.set_opacity(0.0);
                }
                if options.mask {
                    backdrop.paint(ui.painter(), ctx.viewport_rect(), motion);
                    ui.painter().rect_filled(
                        viewport,
                        0,
                        Color32::from_black_alpha((115.0 * motion).round() as u8),
                    );
                }
                let mask = ui.interact(viewport, id.with("mask"), Sense::click());
                let center = viewport.center();
                let size = ctx
                    .tex_manager()
                    .read()
                    .meta(item.texture)
                    .map_or(item.size, |meta| {
                        vec2(meta.resolution[0] as f32, meta.resolution[1] as f32)
                    })
                    .max(Vec2::splat(1.0));
                let fit = (viewport.width() / size.x)
                    .min(viewport.height() * 0.7 / size.y)
                    .min(1.0);
                let fitted = size * fit;
                let hits = Rect::from_center_size(
                    center + state.offset,
                    state.rotated_size(fitted) * state.zoom,
                )
                .intersect(viewport);
                let picture = ui.interact(
                    hits,
                    id.with("picture"),
                    if options.movable {
                        Sense::click_and_drag()
                    } else {
                        Sense::click()
                    },
                );
                let picture = if options.movable {
                    picture.on_hover_and_drag_cursor(egui::CursorIcon::Grab)
                } else {
                    picture
                };
                if picture.dragged() {
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                picture
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, item.label));
                let wheel = if options.wheel && picture.hovered() {
                    ui.input(|input| {
                        input.events.iter().find_map(|event| match event {
                            egui::Event::MouseWheel { unit, delta, .. }
                                if delta.y.is_finite() && delta.y != 0.0 =>
                            {
                                let point_scale = match unit {
                                    egui::MouseWheelUnit::Point => 1.0,
                                    egui::MouseWheelUnit::Line => 40.0,
                                    egui::MouseWheelUnit::Page => viewport.height(),
                                };
                                Some(delta.y * point_scale)
                            }
                            _ => None,
                        })
                    })
                    .unwrap_or_default()
                } else {
                    0.0
                };
                if wheel != 0.0 {
                    let pivot = picture.hover_pos().unwrap_or(center);
                    let ratio = 1.0 + options.scale_step * (wheel.abs() / 100.0).min(1.0);
                    state.zoom_at(ratio.powf(wheel.signum()), pivot, center, options);
                    events.push(ImageTransformEvent {
                        action: ImageTransformAction::Wheel,
                        transform: state.snapshot(),
                    });
                }
                if picture.double_clicked() {
                    let pivot = picture.interact_pointer_pos().unwrap_or(center);
                    if state.zoom == 1.0 {
                        state.zoom_at(1.0 + options.scale_step, pivot, center, options);
                    } else {
                        state.zoom = 1.0_f32.clamp(options.min_scale, options.max_scale);
                        state.offset = Vec2::ZERO;
                    }
                    events.push(ImageTransformEvent {
                        action: ImageTransformAction::DoubleClick,
                        transform: state.snapshot(),
                    });
                }
                if options.movable && picture.dragged() {
                    let delta = picture.drag_delta();
                    if delta != Vec2::ZERO {
                        state.offset += delta;
                        events.push(ImageTransformEvent {
                            action: ImageTransformAction::Move,
                            transform: state.snapshot(),
                        });
                    }
                }
                if options.movable && picture.drag_stopped_by(egui::PointerButton::Primary) {
                    let offset = state.offset;
                    state.rebound(viewport, state.rotated_size(fitted) * state.zoom);
                    if offset != state.offset {
                        events.push(ImageTransformEvent {
                            action: ImageTransformAction::DragRebound,
                            transform: state.snapshot(),
                        });
                    }
                }
                let settled = center + state.offset;
                let image_center = state.origin.lerp(settled, motion);
                let image_rect = Rect::from_center_size(image_center, fitted * state.zoom * motion);
                if let Some(render) = &mut presentation.render_image {
                    let (current, total) = group.unwrap_or((0, 1));
                    render(
                        ui,
                        image_rect,
                        ImageToolbarInfo {
                            image: item,
                            transform: state.snapshot(),
                            current,
                            total,
                            min_scale: options.min_scale,
                            max_scale: options.max_scale,
                        },
                    );
                } else {
                    paint_preview_image(ui, item.texture, image_rect, state, motion);
                }

                let close_rect = Rect::from_min_size(
                    viewport.right_top() + vec2(-54.0, 12.0),
                    Vec2::splat(42.0),
                );
                let close = preview_button(
                    ui,
                    id.with("close"),
                    close_rect,
                    "Close",
                    "close",
                    true,
                    false,
                );
                if !state.focused && !ui.is_sizing_pass() {
                    picture.request_focus();
                    state.focused = true;
                }
                let (toolbar_action, custom_close, custom_offset) = image_preview_actions(
                    ui,
                    id.with("actions"),
                    viewport,
                    item,
                    group,
                    state,
                    options,
                    presentation.toolbar,
                );
                if let Some(action) = toolbar_action {
                    events.push(ImageTransformEvent {
                        action,
                        transform: state.snapshot(),
                    });
                }
                let offset = group.map_or(0, |(index, count)| {
                    preview_group_navigation(ui, id, viewport, index, count, footer_shift)
                });
                (
                    close.clicked() || custom_close || (options.mask_closable && mask.clicked()),
                    custom_offset.unwrap_or(offset),
                )
            })
        });
    let (closed, offset) = modal.inner;
    let escape = modal.is_top_modal
        && !modal.any_popup_open
        && ctx.input(|input| input.key_pressed(egui::Key::Escape));
    if closed || escape {
        backdrop::clear(ctx, id);
        ctx.animate_bool_with_time(id.with("appear"), false, 0.0);
        events.push(ImageTransformEvent {
            action: ImageTransformAction::Close,
            transform: ImagePreviewTransform::default(),
        });
        publish_image_transform_events(ctx, id, events);
        return (true, 0);
    }
    let offset = if offset == 0
        && modal.is_top_modal
        && let Some((index, count)) = group
    {
        ctx.input_mut(|input| {
            if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) && index > 0 {
                -1
            } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)
                && index + 1 < count
            {
                1
            } else {
                0
            }
        })
    } else {
        offset
    };
    if offset != 0 {
        events.push(ImageTransformEvent {
            action: if offset < 0 {
                ImageTransformAction::Previous
            } else {
                ImageTransformAction::Next
            },
            transform: ImagePreviewTransform::default(),
        });
    }
    publish_image_transform_events(ctx, id, events);
    (false, offset)
}

/// Retain the events from the latest visible frame until the caller reads them.
fn publish_image_transform_events(ctx: &egui::Context, id: Id, events: Vec<ImageTransformEvent>) {
    if events.is_empty() {
        return;
    }
    let event_id = id.with("image-transform-events");
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| data.insert_temp(event_id, (frame, events)));
}

/// Paint group navigation and report a click offset. Example: the first item disables Previous.
fn preview_group_navigation(
    ui: &Ui,
    id: Id,
    viewport: Rect,
    index: usize,
    count: usize,
    footer_shift: f32,
) -> isize {
    let color = Color32::from_white_alpha(166);
    let font = ThemeMetrics::current(ui).font(crate::Size::Middle);
    let message = format!("{} / {count}", index + 1);
    let progress = pos2(
        viewport.center().x,
        viewport.bottom() - 101.0 + footer_shift,
    );
    let bounds = ui
        .painter()
        .text(progress, Align2::CENTER_CENTER, &message, font, color);
    ui.interact(bounds, id.with("position"), Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &message));
    if count < 2 {
        return 0;
    }
    let previous = Rect::from_center_size(
        pos2(viewport.left() + 33.0, viewport.center().y),
        Vec2::splat(42.0),
    );
    let next = previous.translate(vec2((viewport.width() - 66.0).max(0.0), 0.0));
    let previous = preview_button(
        ui,
        id.with("previous"),
        previous,
        "Previous image",
        "left",
        index > 0,
        false,
    );
    let next = preview_button(
        ui,
        id.with("next"),
        next,
        "Next image",
        "right",
        index + 1 < count,
        false,
    );
    if previous.clicked() {
        -1
    } else if next.clicked() {
        1
    } else {
        0
    }
}

/// Draw the default or custom toolbar, then apply its command to the preview.
fn image_preview_actions(
    ui: &mut Ui,
    id: Id,
    viewport: Rect,
    item: ImagePreviewItem<'_>,
    group: Option<(usize, usize)>,
    state: &mut ImageTransform,
    options: ImageViewerOptions,
    renderer: Option<&mut ImageToolbarRenderer<'_>>,
) -> (Option<ImageTransformAction>, bool, Option<isize>) {
    let toolbar = Rect::from_center_size(
        pos2(viewport.center().x, viewport.bottom() - 53.0),
        vec2(360.0_f32.min(viewport.width()), 42.0),
    );
    let command = if let Some(renderer) = renderer {
        let (current, total) = group.unwrap_or((0, 1));
        let width = (viewport.width() - 16.0).max(0.0);
        let bounds = Rect::from_min_max(
            pos2(viewport.center().x - width * 0.5, toolbar.top() + 10.0),
            pos2(viewport.center().x + width * 0.5, toolbar.bottom() + 10.0),
        );
        let mut toolbar = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id)
                .max_rect(bounds)
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        toolbar.set_clip_rect(viewport);
        renderer(
            &mut toolbar,
            ImageToolbarInfo {
                image: item,
                transform: state.snapshot(),
                current,
                total,
                min_scale: options.min_scale,
                max_scale: options.max_scale,
            },
        )
    } else {
        preview_toolbar(ui, id, toolbar, state.zoom, options)
    };
    let action = match command {
        Some(ImageToolbarAction::FlipX) => {
            state.flip_x = !state.flip_x;
            ImageTransformAction::FlipX
        }
        Some(ImageToolbarAction::FlipY) => {
            state.flip_y = !state.flip_y;
            ImageTransformAction::FlipY
        }
        Some(ImageToolbarAction::RotateLeft) => {
            state.turns = (state.turns - 1).rem_euclid(4);
            ImageTransformAction::RotateLeft
        }
        Some(ImageToolbarAction::RotateRight) => {
            state.turns = (state.turns + 1).rem_euclid(4);
            ImageTransformAction::RotateRight
        }
        Some(ImageToolbarAction::ZoomIn) if state.zoom < options.max_scale => {
            state.zoom_at(
                1.0 + options.scale_step,
                viewport.center(),
                viewport.center(),
                options,
            );
            ImageTransformAction::ZoomIn
        }
        Some(ImageToolbarAction::ZoomOut) if state.zoom > options.min_scale => {
            state.zoom_at(
                1.0 / (1.0 + options.scale_step),
                viewport.center(),
                viewport.center(),
                options,
            );
            ImageTransformAction::ZoomOut
        }
        Some(ImageToolbarAction::Reset) => {
            *state = ImageTransform {
                zoom: 1.0_f32.clamp(options.min_scale, options.max_scale),
                origin: state.origin,
                focused: state.focused,
                ..Default::default()
            };
            ImageTransformAction::Reset
        }
        Some(ImageToolbarAction::Close) => return (None, true, None),
        Some(ImageToolbarAction::Show(target)) => {
            let offset = group
                .filter(|(index, count)| target < *count && target != *index)
                .map(|(index, _)| target as isize - index as isize);
            return (None, false, offset);
        }
        _ => return (None, false, None),
    };
    (Some(action), false, None)
}

/// Draw the six stock controls. Example: the final button emits ZoomIn.
fn preview_toolbar(
    ui: &Ui,
    id: Id,
    toolbar: Rect,
    zoom: f32,
    options: ImageViewerOptions,
) -> Option<ImageToolbarAction> {
    ui.painter()
        .rect_filled(toolbar, 21, Color32::from_black_alpha(26));
    let step = ((toolbar.width() - 36.0).max(0.0) / 6.0).min(54.0);
    let mut selected = None;
    for (index, (label, icon, turned, enabled, action)) in [
        (
            "Flip vertical",
            "swap",
            true,
            true,
            ImageToolbarAction::FlipY,
        ),
        (
            "Flip horizontal",
            "swap",
            false,
            true,
            ImageToolbarAction::FlipX,
        ),
        (
            "Rotate left",
            "rotate-left",
            false,
            true,
            ImageToolbarAction::RotateLeft,
        ),
        (
            "Rotate right",
            "rotate-right",
            false,
            true,
            ImageToolbarAction::RotateRight,
        ),
        (
            "Zoom out",
            "zoom-out",
            false,
            zoom > options.min_scale,
            ImageToolbarAction::ZoomOut,
        ),
        (
            "Zoom in",
            "zoom-in",
            false,
            zoom < options.max_scale,
            ImageToolbarAction::ZoomIn,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let bounds = Rect::from_center_size(
            toolbar.center() + vec2(step * (index as f32 - 2.5), 0.0),
            vec2(step.min(42.0), 42.0),
        );
        if preview_button(ui, id.with(index), bounds, label, icon, enabled, turned).clicked() {
            selected = Some(action);
        }
    }
    selected
}

/// Paint a focusable preview action. Example: disabled Zoom out uses 25% white.
fn preview_button(
    ui: &Ui,
    id: Id,
    rect: Rect,
    label: &str,
    icon: &str,
    enabled: bool,
    turned: bool,
) -> Response {
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let circular = matches!(icon, "close" | "left" | "right");
    if circular && enabled {
        ui.painter().circle_filled(
            rect.center(),
            21.0,
            Color32::from_black_alpha(if response.hovered() { 51 } else { 26 }),
        );
    }
    if enabled && response.has_focus() && ThemeMetrics::current(ui).focus_outline {
        ui.painter().rect_stroke(
            rect,
            6,
            Stroke::new(2.0, Theme::current(ui).primary.border_hover),
            egui::StrokeKind::Outside,
        );
    }
    let color = Color32::from_white_alpha(if !enabled {
        64
    } else if circular {
        255
    } else if response.hovered() {
        217
    } else {
        166
    });
    preview_icon(ui, icon, rect.center(), 18.0, color, turned);
    response.on_hover_cursor(if enabled {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::NotAllowed
    })
}

/// Paint official preview artwork. Example: rotate Swap for the vertical flip control.
fn preview_icon(ui: &Ui, name: &str, center: Pos2, size: f32, color: Color32, turned: bool) {
    let Some(icon) = OfficialIcon::find(name, IconStyle::Outlined) else {
        return;
    };
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    let colors = IconColors {
        primary: color,
        secondary: Color32::TRANSPARENT,
    };
    if !turned {
        icon.paint(ui, rect, colors);
        return;
    }
    let layer = ui.layer_id();
    let index = ui
        .ctx()
        .graphics_mut(|graphics| graphics.entry(layer).next_idx());
    icon.paint(ui, rect, colors);
    // Ant's vertical flip uses the same Swap glyph turned by one quarter.
    ui.ctx().graphics_mut(|graphics| {
        graphics.entry(layer).mutate_shape(index, |entry| {
            if let egui::Shape::Mesh(mesh) = &mut entry.shape {
                std::sync::Arc::make_mut(mesh)
                    .rotate(Rot2::from_angle(std::f32::consts::FRAC_PI_2), center);
            }
        })
    });
}

/// Paint the preview texture with screen-axis flips after rotation.
fn paint_preview_image(
    ui: &Ui,
    texture: egui::TextureId,
    rect: Rect,
    state: &ImageTransform,
    opacity: f32,
) {
    let mut mesh = egui::Mesh::with_texture(texture);
    mesh.add_rect_with_uv(
        rect,
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        Color32::from_white_alpha((opacity * 255.0).round() as u8),
    );
    let center = rect.center();
    mesh.rotate(
        Rot2::from_angle(state.turns as f32 * std::f32::consts::FRAC_PI_2),
        center,
    );
    for vertex in &mut mesh.vertices {
        if state.flip_x {
            vertex.pos.x = 2.0 * center.x - vertex.pos.x;
        }
        if state.flip_y {
            vertex.pos.y = 2.0 * center.y - vertex.pos.y;
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Paint a whole texture within native egui coordinates.
fn paint_image(ui: &Ui, texture: egui::TextureId, bounds: Rect) {
    ui.painter().image(
        texture,
        bounds,
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

/// QRCode availability displayed over the encoded pattern.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum QrCodeStatus {
    /// Display the pattern normally.
    #[default]
    Active,
    /// Display a spinner while waiting for a code.
    Loading,
    /// Display an expired message and optionally offer refresh.
    Expired,
    /// Confirm the code has been scanned.
    Scanned,
}

/// Set the colors and status of a QRCode. Example: borderless codes have no added padding.
#[derive(Clone, Copy, Debug)]
pub struct QrCodeOptions {
    /// Whether to paint the rounded outline and 12-point inset.
    pub bordered: bool,
    /// Override the pattern color, otherwise use the current theme text color.
    pub color: Option<Color32>,
    /// Override the panel background, otherwise use the current theme surface.
    pub background: Option<Color32>,
    /// Override the outline, including its width and color.
    pub border: Option<Stroke>,
    /// Override the panel's corner radius in points.
    pub radius: Option<u8>,
    /// Override the inset between the border and the encoded pattern.
    pub padding: Option<f32>,
    /// Extra blank modules on each edge.
    pub margin_modules: u8,
    /// Loaded image painted over the center. Takes precedence over an icon.
    pub logo: Option<QrCodeLogo>,
    /// Status shown above the pattern.
    pub status: QrCodeStatus,
    /// Show a refresh action in the expired state.
    pub refresh: bool,
}

impl Default for QrCodeOptions {
    /// Draw a standard active QRCode. Example: the default panel has a border.
    fn default() -> Self {
        Self {
            bordered: true,
            color: None,
            background: None,
            border: None,
            radius: None,
            padding: None,
            margin_modules: 0,
            logo: None,
            status: QrCodeStatus::Active,
            refresh: false,
        }
    }
}

/// A host-loaded logo for the center of a QRCode.
#[derive(Clone, Copy, Debug)]
pub struct QrCodeLogo {
    /// Texture containing the logo artwork.
    pub texture: egui::TextureId,
    /// Requested width and height in points.
    pub size: f32,
}

/// A centered QRCode mark and its requested size.
#[derive(Clone, Copy, Debug)]
pub struct QrCodeIcon {
    /// The official Ant Design artwork painted over the center.
    pub icon: OfficialIcon,
    /// Target image height and width in points.
    pub size: f32,
    /// Optional override of the QRCode's foreground color.
    pub color: Option<Color32>,
}

/// Encode a payload once and render its QRCode in Ant Design's panel.
#[derive(Clone)]
pub struct QrCode {
    /// Side length in modules before the quiet zone.
    width: usize,
    /// Modules stored in row-major order.
    dots: Vec<qrcode::Color>,
    /// Function modules reserved by the QR standard.
    functional: Vec<bool>,
    /// Error correction level used by the encoder.
    correction: QrCodeCorrection,
}

impl QrCode {
    /// Encode bytes. Example: `QrCode::new(b"https://ant.design")`.
    pub fn new(value: &[u8]) -> Result<Self, qrcode::types::QrError> {
        Self::with_boosted_error_correction(value, QrCodeCorrection::M)
    }

    /// Choose a correction strength. Example: `QrCode::with_error_correction(b"Sample", QrCodeCorrection::H)`.
    pub fn with_error_correction(
        value: &[u8],
        correction: QrCodeCorrection,
    ) -> Result<Self, qrcode::types::QrError> {
        qrcode::QrCode::with_error_correction_level(value, correction).map(Self::from_encoded)
    }

    /// Increase correction within the smallest QR version that accepts the requested minimum.
    /// Example: encoding `b"Test"` at M uses H in the same 21-module matrix.
    pub fn with_boosted_error_correction(
        value: &[u8],
        minimum: QrCodeCorrection,
    ) -> Result<Self, qrcode::types::QrError> {
        let code = qrcode::QrCode::with_error_correction_level(value, minimum)?;
        // A larger version would make the modules smaller when the display size stays fixed.
        let boosted = [
            QrCodeCorrection::H,
            QrCodeCorrection::Q,
            QrCodeCorrection::M,
        ]
        .into_iter()
        .take_while(|&candidate| candidate > minimum)
        .find_map(|candidate| qrcode::QrCode::with_version(value, code.version(), candidate).ok());
        Ok(Self::from_encoded(boosted.unwrap_or(code)))
    }

    /// Report the encoded level after any boost. Example: a short payload can return H.
    pub fn error_correction(&self) -> QrCodeCorrection {
        self.correction
    }

    /// Export a scannable vector symbol. Example: a four-module quiet zone surrounds a QR code in a document.
    pub fn to_svg(&self, margin_modules: u8) -> String {
        use std::fmt::Write as _;

        let margin = usize::from(margin_modules);
        let side = self.width + margin * 2;
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="0 0 {side} {side}" shape-rendering="crispEdges"><path fill="white" d="M0 0h{side}v{side}H0z"/><path d=""#,
        );
        self.dark_runs(|x, y, length| {
            write!(svg, "M{} {}h{length}v1h-{length}z", x + margin, y + margin).unwrap();
        });
        svg.push_str("\"/></svg>");
        svg
    }

    /// Export a pixel-aligned PNG. Example: four pixels per module yields a sharp print asset.
    pub fn to_png(&self, margin_modules: u8, pixels_per_module: u16) -> Option<Vec<u8>> {
        let side = ((self.width as u32) + u32::from(margin_modules) * 2)
            .checked_mul(u32::from(pixels_per_module))?;
        if !(1..=4096).contains(&side) {
            return None;
        }
        let mut pixmap = resvg::tiny_skia::Pixmap::new(side, side)?;
        pixmap.fill(resvg::tiny_skia::Color::WHITE);
        let margin = usize::from(margin_modules);
        let scale = f32::from(pixels_per_module);
        let paint = resvg::tiny_skia::Paint {
            anti_alias: false,
            ..Default::default()
        };
        self.dark_runs(|x, y, length| {
            let rect = resvg::tiny_skia::Rect::from_xywh(
                (x + margin) as f32 * scale,
                (y + margin) as f32 * scale,
                length as f32 * scale,
                scale,
            )
            .expect("a run spans at least one pixel");
            pixmap.fill_rect(rect, &paint, resvg::tiny_skia::Transform::identity(), None);
        });
        pixmap.encode_png().ok()
    }

    /// Prepare an encoded matrix for repeated drawing. Example: version 1 stores 441 modules.
    fn from_encoded(code: qrcode::QrCode) -> Self {
        let width = code.width();
        let correction = code.error_correction_level();
        let functional = (0..width * width)
            .map(|index| code.is_functional(index % width, index / width))
            .collect();
        Self {
            width,
            dots: code.to_colors(),
            functional,
            correction,
        }
    }

    /// Draw a square QR code. Example: `code.show(ui, 150.0)`.
    pub fn show(&self, ui: &mut Ui, size: f32) -> Response {
        self.show_with(ui, size, QrCodeOptions::default())
    }

    /// Draw a controlled QRCode. Example: the response changes when the expired panel requests refresh.
    pub fn show_with(&self, ui: &mut Ui, size: f32, options: QrCodeOptions) -> Response {
        self.show_with_icon(ui, size, options, None)
    }

    /// Draw a QRCode with an optional center mark. Example: choose H correction for a visible mark.
    pub fn show_with_icon(
        &self,
        ui: &mut Ui,
        size: f32,
        options: QrCodeOptions,
        icon: Option<QrCodeIcon>,
    ) -> Response {
        self.show_presented(ui, size, options, icon, qr_status)
    }

    /// Render custom content over a loading, expired or scanned code.
    /// Example: return `true` from a retry button to mark the QRCode response changed.
    pub fn show_with_status(
        &self,
        ui: &mut Ui,
        size: f32,
        options: QrCodeOptions,
        icon: Option<QrCodeIcon>,
        render: impl FnOnce(&mut Ui, QrCodeStatus) -> bool,
    ) -> Response {
        let layout_id = ui.next_auto_id().with(("QR status", options.status as u8));
        self.show_presented(ui, size, options, icon, |ui, rect, options| {
            // Measure the caller's layout once per frame and recenter it when its height changes.
            let measured: f32 = ui.data(|data| data.get_temp(layout_id)).unwrap_or(0.0);
            let top = rect.top() + (rect.height() - measured).max(0.0) / 2.0;
            let bounds = Rect::from_min_max(pos2(rect.left(), top), rect.max);
            let mut overlay = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(layout_id)
                    .max_rect(bounds)
                    .layout(egui::Layout::top_down(egui::Align::Center)),
            );
            overlay.set_clip_rect(ui.clip_rect().intersect(rect));
            let changed = render(&mut overlay, options.status);
            let height = overlay.min_rect().height();
            if measured != height {
                ui.data_mut(|data| data.insert_temp(layout_id, height));
                ui.request_repaint();
            }
            changed
        })
    }

    /// Share the code, center mark and status cover. Example: active codes bypass the status renderer.
    fn show_presented(
        &self,
        ui: &mut Ui,
        size: f32,
        options: QrCodeOptions,
        icon: Option<QrCodeIcon>,
        render_status: impl FnOnce(&mut Ui, Rect, QrCodeOptions) -> bool,
    ) -> Response {
        let size = if size.is_finite() {
            size.max(0.0)
        } else {
            160.0
        };
        let theme = Theme::current(ui);
        let (rect, mut response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "QR code"));
        if ui.is_rect_visible(rect) && rect.is_positive() {
            let radius = options
                .radius
                .unwrap_or(if options.bordered { 8 } else { 0 });
            let stroke = options.border.unwrap_or_else(|| {
                if options.bordered {
                    Stroke::new(
                        1.0,
                        Color32::from_gray(if theme.is_dark() { 48 } else { 240 }),
                    )
                } else {
                    Stroke::NONE
                }
            });
            let padding = options
                .padding
                .filter(|value| value.is_finite())
                .unwrap_or(if options.bordered { 12.0 } else { 0.0 });
            let inset = (padding.max(0.0) + stroke.width.max(0.0)).min(size * 0.5);
            ui.painter().rect(
                rect,
                radius,
                options.background.unwrap_or(theme.surface),
                stroke,
                egui::StrokeKind::Inside,
            );
            let modules = rect.shrink(inset);
            let color = options.color.unwrap_or(theme.text);
            let margin = usize::from(options.margin_modules);
            let pixels_per_point = ui.ctx().pixels_per_point();
            let scale = modules.width() / (self.width + 2 * margin) as f32;
            let mark = options
                .logo
                .map(|logo| logo.size)
                .or(icon.map(|icon| icon.size))
                .and_then(|size| self.mark_modules(size, scale, pixels_per_point));
            self.paint_modules(ui, modules, margin, color, mark);
            if let Some((start, end, size)) = mark {
                let start = (start + margin) as f32 * scale;
                let end = ((end + margin) as f32 * scale).max(start);
                let center = modules.min + Vec2::splat((start + end) * 0.5);
                let bounds = Rect::from_center_size(center, Vec2::splat(size.min(end - start)));
                if let Some(logo) = options.logo {
                    paint_image(ui, logo.texture, bounds);
                } else if let Some(icon) = icon {
                    icon.icon.paint(
                        ui,
                        bounds,
                        IconColors {
                            primary: icon.color.unwrap_or(color),
                            secondary: options.background.unwrap_or(theme.surface),
                        },
                    );
                }
            }
            let cover = rect.shrink(stroke.width);
            if options.status != QrCodeStatus::Active && cover.is_positive() {
                ui.painter().rect_filled(
                    cover,
                    radius.saturating_sub(stroke.width.max(0.0).round() as u8),
                    theme.surface.gamma_multiply(0.96),
                );
                if render_status(ui, cover, options) {
                    response.mark_changed();
                }
            }
        }
        response
    }

    /// Find the largest centered mark that avoids the symbol's function modules.
    fn mark_modules(
        &self,
        size: f32,
        scale: f32,
        pixels_per_point: f32,
    ) -> Option<(usize, usize, f32)> {
        if self.correction != QrCodeCorrection::H
            || !size.is_finite()
            || size <= 0.0
            || scale * pixels_per_point < 1.0
        {
            return None;
        }
        // Preserve finder, timing, and alignment patterns. Subtract one module from the
        // mark for a quiet edge while bounding the excavation for high correction.
        let requested = ((size / scale).ceil() as usize).saturating_add(2);
        let mut count = requested.min(self.width / 3).max(1);
        while count >= 3 {
            let start = (self.width - count) / 2;
            let end = start + count;
            let safe =
                (start..end).all(|y| (start..end).all(|x| !self.functional[y * self.width + x]));
            if safe {
                return Some((start, end, ((count - 1) as f32 * scale).min(size)));
            }
            count -= 1;
        }
        None
    }

    /// Paint aligned runs of dark modules. Example: adjacent dark cells share the same rectangle.
    fn paint_modules(
        &self,
        ui: &Ui,
        rect: Rect,
        margin: usize,
        color: Color32,
        mark: Option<(usize, usize, f32)>,
    ) {
        let pixels_per_point = ui.ctx().pixels_per_point();
        let scale = rect.width() / (self.width + 2 * margin) as f32;
        // Avoid painting a compromised code when the requested bounds cannot fit even one
        // device pixel per module. Rounded edges prevent seams at fractional zoom.
        if scale * pixels_per_point < 1.0 {
            return;
        }
        let position = |x: usize, y: usize| {
            let norm = rect.min + vec2((x + margin) as f32, (y + margin) as f32) * scale;
            ((norm.to_vec2() * pixels_per_point).round() / pixels_per_point).to_pos2()
        };
        let draw = |x, y, end| {
            ui.painter().rect_filled(
                Rect::from_min_max(position(x, y), position(end, y + 1)),
                0,
                color,
            );
        };
        self.dark_runs(|x, y, length| {
            let end = x + length;
            // Skip covered modules so a translucent background stays clear behind the logo.
            if let Some((start, stop, _)) = mark
                .filter(|(start, stop, _)| y >= *start && y < *stop && x < *stop && end > *start)
            {
                if x < start {
                    draw(x, y, start);
                }
                if end > stop {
                    draw(stop, y, end);
                }
            } else {
                draw(x, y, end);
            }
        });
    }

    /// Visit contiguous dark runs shared by display and export. Example: three dark cells yield one run.
    fn dark_runs(&self, mut draw: impl FnMut(usize, usize, usize)) {
        for (y, row) in self.dots.chunks_exact(self.width).enumerate() {
            let mut x = 0;
            while x < self.width {
                let Some(start) = row[x..].iter().position(|dot| *dot == qrcode::Color::Dark)
                else {
                    break;
                };
                let start = x + start;
                x = row[start..]
                    .iter()
                    .position(|dot| *dot == qrcode::Color::Light)
                    .map_or(self.width, |light| start + light);
                draw(start, y, x - start);
            }
        }
    }
}

pub use qrcode::EcLevel as QrCodeCorrection;

/// Paint a QRCode status layer. Example: an expired code can invoke Refresh.
fn qr_status(ui: &mut Ui, rect: Rect, options: QrCodeOptions) -> bool {
    let size = vec2(
        rect.width(),
        if options.refresh && options.status == QrCodeStatus::Expired {
            54.0
        } else {
            22.0
        },
    );
    let bounds = Rect::from_center_size(rect.center(), size);
    let mut overlay = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bounds)
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    overlay.set_clip_rect(ui.clip_rect().intersect(rect));
    overlay.spacing_mut().item_spacing.y = 0.0;
    match options.status {
        QrCodeStatus::Active => false,
        QrCodeStatus::Loading => {
            crate::spin(&mut overlay, "").accessible_name("Loading QR code");
            false
        }
        QrCodeStatus::Scanned => {
            crate::typography(&mut overlay, crate::TextKind::Body, "Scanned");
            false
        }
        QrCodeStatus::Expired => {
            crate::typography(&mut overlay, crate::TextKind::Body, "QR code expired");
            if !options.refresh {
                return false;
            }
            let mut refresh = Button::new("Refresh")
                .color(ButtonColor::Primary)
                .variant(ButtonVariant::Link);
            if let Some(icon) = OfficialIcon::find("reload", IconStyle::Outlined) {
                refresh = refresh.icon(icon, IconPlacement::Start);
            }
            overlay.add(refresh).clicked()
        }
    }
}
