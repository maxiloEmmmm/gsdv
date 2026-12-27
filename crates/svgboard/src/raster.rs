//! Pixels of a board: one layer, or all of it.
use crate::affine::Rect;
use crate::scene::Scene;
use resvg::tiny_skia::{Pixmap, Transform};

/// Most pixels of one raster (16 million, 64 MB).
pub const MAX_PIXELS: u64 = 16 << 20;
/// Longest side of one raster in pixels; a graphics card may allow less.
pub const MAX_PIXEL_SIDE: u32 = 16_384;

/// Pixels of a layer and where they go. Example: a circle of radius 10 at (50, 50), scale 2 ->
/// {x: 79, y: 79, width: 42, height: 42}.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    /// Pixels from the board's left edge, negative when it begins outside.
    pub x: i32,
    /// Pixels from the board's upper edge.
    pub y: i32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Rows of red, green, blue, alpha; colours are multiplied by alpha.
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { x, y, .. } = self;
        write!(f, "Image {}×{} at ({x}, {y})", self.width, self.height)
    }
}

/// Why there are no pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RasterError {
    /// It would have more than [`MAX_PIXELS`], or a side longer than [`MAX_PIXEL_SIDE`].
    TooLarge {
        /// Width in pixels.
        width: u64,
        /// Height in pixels.
        height: u64,
    },
}

impl std::fmt::Display for RasterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self::TooLarge { width, height } = self;
        write!(f, "{width}×{height} pixels are too many to draw")
    }
}

impl std::error::Error for RasterError {}

impl Scene {
    /// Pixels of layer `index` where it stands, without its opacity, at `scale` pixels a unit; None when
    /// nothing of it can show. A layer larger than the board is cut to the board. Takes milliseconds:
    /// call it on a background thread. Example: (0, 2.0) of a 200×100 board with a full background ->
    /// 400×200 pixels at (0, 0).
    pub fn raster(&self, index: usize, scale: f32) -> Result<Option<Image>, RasterError> {
        let Some(layer) = self.layers.get(index) else {
            return Ok(None);
        };
        let board = Rect::of_corners(0.0, 0.0, self.width, self.height);
        let mut area = layer.bounds;
        if area.width * area.height > board.width * board.height {
            area = overlap(&area, &board);
        }
        let Some((x, y, width, height)) = pixels_of(&area, scale)? else {
            return Ok(None);
        };
        let Some(mut pixmap) = Pixmap::new(width, height) else {
            return Ok(None);
        };
        let shown = Transform::from_translate(-x as f32, -y as f32).pre_scale(scale, scale);
        for drawn in &layer.nodes {
            let Some(node) = self.node(&drawn.path) else {
                continue;
            };
            // The renderer puts a node's own corner at the origin; undo that.
            if let Some(corner) = node.abs_layer_bounding_box() {
                let at = shown.pre_concat(drawn.parent);
                let at = at.pre_translate(corner.x(), corner.y());
                resvg::render_node(node, at, &mut pixmap.as_mut());
            }
        }
        Ok(Some(Image {
            x,
            y,
            width,
            height,
            rgba: pixmap.take(),
        }))
    }

    /// Pixels of the whole board at rest, opacities applied. Example: a 200×100 board at 2.0 -> 400×200.
    pub fn raster_board(&self, scale: f32) -> Result<Option<Image>, RasterError> {
        let board = Rect::of_corners(0.0, 0.0, self.width, self.height);
        let (width, height) = (
            (board.width * scale).round().max(1.0),
            (board.height * scale).round().max(1.0),
        );
        check(width, height)?;
        let Some(mut pixmap) = Pixmap::new(width as u32, height as u32) else {
            return Ok(None);
        };
        let shown = Transform::from_scale(scale, scale);
        resvg::render(&self.tree, shown, &mut pixmap.as_mut());
        Ok(Some(Image {
            x: 0,
            y: 0,
            width: pixmap.width(),
            height: pixmap.height(),
            rgba: pixmap.take(),
        }))
    }
}

/// What two rectangles share, without area when they do not meet.
fn overlap(a: &Rect, b: &Rect) -> Rect {
    let (left, top) = (a.x.max(b.x), a.y.max(b.y));
    let right = (a.x + a.width).min(b.x + b.width).max(left);
    let bottom = (a.y + a.height).min(b.y + b.height).max(top);
    Rect::of_corners(left, top, right, bottom)
}

/// The whole pixels around an area, one more on each side for soft edges; None for no area at all.
/// Example: {40, 40, 20, 20} at 2 -> (79, 79, 42, 42).
fn pixels_of(area: &Rect, scale: f32) -> Result<Option<(i32, i32, u32, u32)>, RasterError> {
    let sound = [area.x, area.y, area.width, area.height, scale];
    if sound.iter().any(|n| !n.is_finite()) || (area.width <= 0.0 && area.height <= 0.0) {
        return Ok(None);
    }
    let left = (area.x * scale).floor() - 1.0;
    let top = (area.y * scale).floor() - 1.0;
    let width = ((area.x + area.width) * scale).ceil() + 1.0 - left;
    let height = ((area.y + area.height) * scale).ceil() + 1.0 - top;
    check(width, height)?;
    Ok(Some((left as i32, top as i32, width as u32, height as u32)))
}

/// Refuse a raster that is too large. Example: 5000×5000 -> Err; 4000×4000 -> Ok.
fn check(width: f32, height: f32) -> Result<(), RasterError> {
    let (width, height) = (width as u64, height as u64);
    let side = u64::from(MAX_PIXEL_SIDE);
    if width > side || height > side || width.saturating_mul(height) > MAX_PIXELS {
        return Err(RasterError::TooLarge { width, height });
    }
    Ok(())
}
