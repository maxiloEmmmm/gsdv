use egui::{
    Align, Color32, Context, FontId, Id, InnerResponse, LayerId, Mesh, Painter, Pos2, Rect, Shape,
    TextureId, Ui, Vec2, emath::Rot2, pos2, vec2,
};
use std::sync::Arc;

/// Typography and alignment inherited by each text line.
#[derive(Clone, Debug)]
pub struct WatermarkFont {
    /// Font family and size, including named faces registered by the host.
    pub font: FontId,
    /// Text ink.
    pub color: Color32,
    /// Use the italic face.
    pub italic: bool,
    /// Position the text relative to the center of its tile.
    pub align: Align,
}

impl Default for WatermarkFont {
    /// Use Ant's 16-point sans serif and 15% black ink.
    fn default() -> Self {
        Self {
            font: FontId::proportional(16.0),
            color: Color32::from_black_alpha(38),
            italic: false,
            align: Align::Center,
        }
    }
}

/// One text line and its optional typography.
#[derive(Clone, Copy, Debug)]
pub struct WatermarkLine<'a> {
    /// Text displayed in this line.
    pub text: &'a str,
    /// Override the tile's default font.
    pub font: Option<&'a WatermarkFont>,
}

/// Tile geometry and content shared by the repeating watermark.
#[derive(Clone, Debug)]
pub struct WatermarkOptions<'a> {
    /// Text lines used when no image is supplied.
    pub lines: &'a [WatermarkLine<'a>],
    /// Loaded image drawn instead of text. Use `None` while loading or on failure.
    pub image: Option<TextureId>,
    /// Width before rotation. Text uses its measured width and images use 120 points by default.
    pub width: Option<f32>,
    /// Height before rotation. Text uses its measured height and images use 64 points by default.
    pub height: Option<f32>,
    /// Clockwise angle, in degrees.
    pub rotate: f32,
    /// Horizontal and vertical gaps between rotated tiles.
    pub gap: Vec2,
    /// Offset from the top left before removing the default half gap.
    pub offset: Option<Vec2>,
    /// Default style shared by all lines.
    pub font: WatermarkFont,
    /// Explicit paint layer. By default, draw above the covered widgets in their current layer.
    pub layer: Option<LayerId>,
    /// Repeat the watermark inside Modal and Drawer descendants, as Ant does by default.
    pub inherit: bool,
}

impl Default for WatermarkOptions<'_> {
    /// Rotate the mark by -22 degrees with 100 points of spacing.
    fn default() -> Self {
        Self {
            lines: &[],
            image: None,
            width: None,
            height: None,
            rotate: -22.0,
            gap: Vec2::splat(100.0),
            offset: None,
            font: WatermarkFont::default(),
            layer: None,
            inherit: true,
        }
    }
}

/// Tile a text overlay without blocking pointer input. Example: `watermark(ui, "Internal", draw)`.
pub fn watermark<R>(
    ui: &mut Ui,
    text: &str,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    watermark_with(
        ui,
        WatermarkOptions {
            lines: &[WatermarkLine { text, font: None }],
            ..Default::default()
        },
        content,
    )
}

/// Render styled text or image tiles over content and preserve its response.
/// Example: an image with `width: Some(130.0)` repeats using tiles 130 points wide before rotation.
pub fn watermark_with<R>(
    ui: &mut Ui,
    options: WatermarkOptions<'_>,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let mark = Mark::prepare(ui, &options).map(Arc::new);
    let scope = options
        .inherit
        .then(|| MarkScope::enter(ui.ctx(), mark.clone()));
    let response = ui.scope(content);
    drop(scope);
    let content = response.response.rect;
    if let Some(mark) = mark.filter(|_| ui.is_rect_visible(content)) {
        let painter = options.layer.map_or_else(
            || ui.painter().clone(),
            |layer| ui.ctx().layer_painter(layer),
        );
        mark.paint(&painter.with_clip_rect(ui.clip_rect()), content);
    }
    response
}

/// Apply the nearest watermark clipped to the dialog panel. Example: the mask remains unmarked.
pub(crate) fn paint_inherited_watermark(ui: &Ui, panel: Rect) {
    if let Some(mark) = ui.data(|data| data.get_temp::<Arc<Mark>>(mark_scope_id())) {
        mark.paint(ui.painter(), panel);
    }
}

/// Give independently layered dialogs access to the enclosing watermark during painting.
struct MarkScope {
    /// Egui context whose data holds the active watermark.
    ctx: Context,
    /// Enclosing watermark to reinstate on exit.
    previous: Option<Arc<Mark>>,
}

impl MarkScope {
    /// Install a watermark during the draw call. Example: a nested scope supersedes its parent.
    fn enter(ctx: &Context, mark: Option<Arc<Mark>>) -> Self {
        let previous = ctx.data_mut(|data| {
            let id = mark_scope_id();
            let previous = data.get_temp(id);
            if let Some(mark) = mark {
                data.insert_temp(id, mark);
            } else {
                data.remove::<Arc<Mark>>(id);
            }
            previous
        });
        Self {
            ctx: ctx.clone(),
            previous,
        }
    }
}

impl Drop for MarkScope {
    /// Restore the surrounding scope, including when a content closure unwinds.
    fn drop(&mut self) {
        self.ctx.data_mut(|data| {
            let id = mark_scope_id();
            if let Some(previous) = self.previous.take() {
                data.insert_temp(id, previous);
            } else {
                data.remove::<Arc<Mark>>(id);
            }
        });
    }
}

/// Address the active watermark in the egui context. Example: a Drawer reads the same scope as its caller.
fn mark_scope_id() -> Id {
    Id::unique("egui-antd inherited watermark")
}

/// Measured watermark shared by its surface and any dialog panels within its scope.
struct Mark {
    /// Original dimensions of each tile.
    size: Vec2,
    /// Axis-aligned dimensions after applying the configured rotation.
    rotated_size: Vec2,
    /// Tile rotation in radians.
    angle: f32,
    /// Tile position relative to the covered rectangle.
    offset: Vec2,
    /// Distance between neighboring tile origins.
    step: Vec2,
    /// Texture supplied by the caller, if any.
    image: Option<TextureId>,
    /// Text layouts used when a texture is absent.
    lines: Vec<MarkLine>,
}

impl Mark {
    /// Measure once for all panels. Example: an unspecified image tile uses 120 × 64 points.
    fn prepare(ui: &Ui, options: &WatermarkOptions<'_>) -> Option<Self> {
        let gap = options.gap.max(Vec2::ZERO);
        let offset = options.offset.unwrap_or(gap * 0.5) - gap * 0.5;
        if !gap.is_finite() || !offset.is_finite() {
            return None;
        }
        let lines = if options.image.is_none() {
            layout_lines(ui, options.lines, &options.font)
        } else {
            Vec::new()
        };
        let measured = if options.image.is_some() {
            vec2(120.0, 64.0)
        } else {
            let last = lines.last()?;
            let width = lines
                .iter()
                .map(|line| line.galley.size().x)
                .fold(0.0, f32::max);
            vec2(width.ceil(), (last.top + last.galley.size().y).ceil())
        };
        let size = vec2(
            options.width.unwrap_or(measured.x),
            options.height.unwrap_or(measured.y),
        );
        if !size.is_finite() || size.min_elem() <= 0.0 {
            return None;
        }
        let angle = if options.rotate.is_finite() {
            options.rotate.rem_euclid(360.0).to_radians()
        } else {
            0.0
        };
        let rotation = Rot2::from_angle(angle);
        let rotated_size =
            (rotation * vec2(size.x, 0.0)).abs() + (rotation * vec2(0.0, size.y)).abs();
        let step = (rotated_size + gap).max(Vec2::splat(1.0));
        Some(Self {
            size,
            rotated_size,
            angle,
            offset,
            step,
            image: options.image,
            lines,
        })
    }

    /// Paint visible tiles without registering an input target. Example: the dialog close button stays clickable.
    fn paint(&self, painter: &Painter, content: Rect) {
        let bounds = Rect::from_min_max(content.min + self.offset.max(Vec2::ZERO), content.max)
            .intersect(painter.clip_rect());
        if !bounds.is_positive() || !bounds.is_finite() {
            return;
        }
        let painter = painter.with_clip_rect(bounds);
        let rotation = Rot2::from_angle(self.angle);
        // Anchor the repeat to the panel and only visit tiles that touch the clip.
        let origin = content.min + self.offset;
        let first_column =
            ((bounds.left() - origin.x - self.rotated_size.x) / self.step.x).ceil() as i64;
        let last_column = ((bounds.right() - origin.x) / self.step.x).floor() as i64;
        for column in first_column..=last_column {
            let x = origin.x + column as f32 * self.step.x;
            let y = origin.y + column.rem_euclid(2) as f32 * self.step.y * 0.5;
            let first_row = ((bounds.top() - y - self.rotated_size.y) / self.step.y).ceil() as i64;
            let last_row = ((bounds.bottom() - y) / self.step.y).floor() as i64;
            for row in first_row..=last_row {
                let center = pos2(x, y + row as f32 * self.step.y) + self.rotated_size * 0.5;
                paint_mark(
                    &painter,
                    center,
                    rotation,
                    self.angle,
                    self.size,
                    self.image,
                    &self.lines,
                );
            }
        }
    }
}

/// A measured text line inside a watermark tile.
struct MarkLine {
    /// Shaped text with its configured color and style.
    galley: std::sync::Arc<egui::Galley>,
    /// Position from the top edge before rotation.
    top: f32,
    /// Starting edge relative to center.
    align: Align,
}

/// Lay out each line at the supplied font size. Example: [16pt, 12pt] uses separate galleys.
fn layout_lines(ui: &Ui, lines: &[WatermarkLine<'_>], inherited: &WatermarkFont) -> Vec<MarkLine> {
    let mut top = 0.0;
    lines
        .iter()
        .map(|line| {
            let font = line.font.unwrap_or(inherited);
            let mut format = egui::text::TextFormat::simple(font.font.clone(), font.color);
            format.italics = font.italic;
            let mut job = egui::text::LayoutJob::default();
            job.append(line.text, 0.0, format);
            job.wrap.max_width = f32::INFINITY;
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
            let line = MarkLine {
                galley,
                top,
                align: font.align,
            };
            top += font.font.size + 3.0;
            line
        })
        .collect()
}

/// Draw one rotated mark with either a textured quad or the cached line galleys.
fn paint_mark(
    painter: &Painter,
    center: Pos2,
    rotation: Rot2,
    angle: f32,
    size: Vec2,
    image: Option<TextureId>,
    lines: &[MarkLine],
) {
    if let Some(texture) = image {
        let rect = Rect::from_center_size(Pos2::ZERO, size);
        let mut mesh = Mesh::with_texture(texture);
        mesh.add_rect_with_uv(
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        for vertex in &mut mesh.vertices {
            vertex.pos = center + rotation * vertex.pos.to_vec2();
        }
        painter.add(Shape::mesh(mesh));
        return;
    }
    for line in lines {
        let width = line.galley.size().x;
        let x = match line.align {
            Align::Min => 0.0,
            Align::Center => -width * 0.5,
            Align::Max => -width,
        };
        let origin = center + rotation * vec2(x, line.top - size.y * 0.5);
        painter.add(
            egui::epaint::TextShape::new(origin, line.galley.clone(), Color32::PLACEHOLDER)
                .with_angle(angle),
        );
    }
}
