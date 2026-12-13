use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use egui::{
    Color32, ColorImage, Context, Id, Mesh, Pos2, Rect, Response, Sense, TextureHandle,
    TextureOptions, Ui, Vec2, emath::Rot2, mutex::Mutex,
};
use resvg::{tiny_skia, usvg};

use crate::{Theme, ThemeMetrics};

const OUTLINED: &str = include_str!("../assets/icons/outlined.tsv");
const FILLED: &str = include_str!("../assets/icons/filled.tsv");
const TWO_TONE: &str = include_str!("../assets/icons/twotone.tsv");
const MAX_CACHED_PIXELS: usize = 2 * 1024 * 1024;
const MAX_CACHED_TEXTURES: usize = 512;

/// Visual style of an official Ant Design icon.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum IconStyle {
    /// Outline artwork.
    #[default]
    Outlined,
    /// Filled artwork.
    Filled,
    /// Artwork with independently colored primary and secondary paths.
    TwoTone,
}

impl IconStyle {
    /// All styles shipped by the official catalog.
    pub const ALL: [Self; 3] = [Self::Outlined, Self::Filled, Self::TwoTone];

    /// Display name for selectors. Example: `IconStyle::TwoTone.label() → "Two Tone"`.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Outlined => "Outlined",
            Self::Filled => "Filled",
            Self::TwoTone => "Two Tone",
        }
    }
}

/// Color information for an official icon. Outline and Filled shapes use the primary color.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct IconColors {
    /// Foreground for the primary paths or the whole monochrome shape.
    pub primary: Color32,
    /// Foreground for secondary paths in Two Tone shapes.
    pub secondary: Color32,
}

impl IconColors {
    /// Paint a monochrome icon in one color; Two Tone secondary paths stay transparent.
    /// Example: `IconColors::solid(theme.text)` → `{ primary: theme.text, secondary: TRANSPARENT }`.
    pub const fn solid(primary: Color32) -> Self {
        Self {
            primary,
            secondary: Color32::TRANSPARENT,
        }
    }
}

/// Primary-only or explicit pair of colors for an Ant two-tone icon.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TwoToneColor {
    /// Derive the secondary color from the first shade of the primary palette.
    Primary(Color32),
    /// Use both supplied colors.
    Colors(IconColors),
}

impl TwoToneColor {
    /// Resolve the two SVG fills. Example: primary #1677ff produces secondary #e6f4ff.
    pub fn colors(self) -> IconColors {
        match self {
            Self::Primary(primary) => IconColors {
                primary,
                secondary: crate::palette::primary(primary, false).background,
            },
            Self::Colors(colors) => colors,
        }
    }
}

/// Rotation and color options for an official catalog icon.
#[derive(Clone, Copy, Debug, Default)]
pub struct IconOptions {
    /// Add one clockwise turn per second while theme motion is enabled.
    pub spin: bool,
    /// Clockwise rotation in degrees.
    pub rotate: f32,
    /// Local two-tone palette. When absent, use the palette for the egui context.
    pub two_tone_color: Option<TwoToneColor>,
}

/// Read the two-tone setting shared by every icon in an egui context.
/// Example: a new context returns the official primary blue, #1677ff.
pub fn get_two_tone_color(ctx: &Context) -> TwoToneColor {
    ctx.data(|data| data.get_temp(two_tone_id()))
        .unwrap_or(TwoToneColor::Primary(Color32::from_rgb(22, 119, 255)))
}

/// Set the default two-tone palette for an egui context.
/// Example: a primary of #eb2f96 gives local overrides a pink fallback.
pub fn set_two_tone_color(ctx: &Context, color: TwoToneColor) {
    if get_two_tone_color(ctx) != color {
        ctx.data_mut(|data| data.insert_temp(two_tone_id(), color));
        ctx.request_repaint();
    }
}

/// Identify the context's global two-tone setting.
fn two_tone_id() -> Id {
    Id::unique("egui-antd default two-tone colors")
}

/// Drawing and metadata for one icon in the official Ant Design catalog.
#[derive(Clone, Copy, Debug)]
pub struct OfficialIcon {
    /// SVG filename stem in the official catalog.
    name: &'static str,
    /// Catalog style that holds this drawing.
    style: IconStyle,
    /// Standalone SVG retaining official vector geometry and fill attributes.
    svg: &'static str,
}

impl OfficialIcon {
    /// Enumerate one style, sorted by official name. Example: `OfficialIcon::all(IconStyle::Filled)`.
    pub fn all(style: IconStyle) -> &'static [Self] {
        static OUTLINED_ICONS: OnceLock<Vec<OfficialIcon>> = OnceLock::new();
        static FILLED_ICONS: OnceLock<Vec<OfficialIcon>> = OnceLock::new();
        static TWO_TONE_ICONS: OnceLock<Vec<OfficialIcon>> = OnceLock::new();

        let (index, source) = match style {
            IconStyle::Outlined => (&OUTLINED_ICONS, OUTLINED),
            IconStyle::Filled => (&FILLED_ICONS, FILLED),
            IconStyle::TwoTone => (&TWO_TONE_ICONS, TWO_TONE),
        };
        index.get_or_init(|| {
            source
                .lines()
                .map(|row| {
                    let (name, svg) = row.split_once('\t').expect("packed Ant Design icon row");
                    Self { name, svg, style }
                })
                .collect()
        })
    }

    /// Find an icon by its official filename stem. Example: `OfficialIcon::find("search", IconStyle::Outlined)`.
    pub fn find(name: &str, style: IconStyle) -> Option<Self> {
        let icons = Self::all(style);
        icons
            .binary_search_by_key(&name, |icon| icon.name)
            .ok()
            .map(|index| icons[index])
    }

    /// Get the official SVG filename stem. Example: an outlined heart returns `"heart"`.
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// Get the variant. Example: the filled heart returns `IconStyle::Filled`.
    pub const fn style(self) -> IconStyle {
        self.style
    }

    /// Get the standalone official SVG. Example: parse an icon with another SVG renderer.
    pub const fn svg(self) -> &'static str {
        self.svg
    }

    /// Draw an icon at the current theme colors. Example: `icon.show(ui, 20.0)`.
    pub fn show(self, ui: &mut Ui, size: f32) -> Response {
        self.show_with(ui, size, IconOptions::default())
    }

    /// Draw an icon with optional spin, rotation and palette. Example: rotate an arrow by 90 degrees.
    pub fn show_with(self, ui: &mut Ui, size: f32, options: IconOptions) -> Response {
        let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        self.paint_with(ui, rect, options, response.id);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Image, ui.is_enabled(), self.name)
        });
        response
    }

    /// Paint within caller-owned bounds. Example: use the same id each frame for a spinning icon.
    pub fn paint_with(self, ui: &Ui, rect: Rect, options: IconOptions, id: Id) {
        let colors = if self.style == IconStyle::TwoTone {
            options
                .two_tone_color
                .unwrap_or_else(|| get_two_tone_color(ui.ctx()))
                .colors()
        } else {
            IconColors::solid(Theme::current(ui).text)
        };
        let mut angle = if options.rotate.is_finite() {
            options.rotate.rem_euclid(360.0).to_radians()
        } else {
            0.0
        };
        if (options.spin || self.name == "loading")
            && ThemeMetrics::current(ui).motion
            && rect.is_finite()
            && rect.is_positive()
            && ui.is_rect_visible(rect)
        {
            let ctx = ui.ctx();
            let now = ui.input(|input| input.time);
            let pass = ctx.cumulative_pass_nr();
            let start = ctx.data_mut(|data| {
                let state = data.get_temp_mut_or(id.with("icon spin"), (pass, now));
                if pass.saturating_sub(state.0) > 1 {
                    state.1 = now;
                }
                state.0 = pass;
                state.1
            });
            angle += (now - start).rem_euclid(1.0) as f32 * std::f32::consts::TAU;
            ctx.request_repaint();
        }
        self.paint_rotated(ui, rect, colors, angle);
    }

    /// Draw an icon with caller-provided colors. Example: pass a white foreground on dark panels.
    pub fn show_colored(self, ui: &mut Ui, size: f32, colors: IconColors) -> Response {
        let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        self.paint(ui, rect, colors);
        response
    }

    /// Draw an icon inside existing widget bounds. Example: paint inside an icon-only button.
    pub fn paint(self, ui: &Ui, rect: Rect, colors: IconColors) {
        self.paint_rotated(ui, rect, colors, 0.0);
    }

    /// Paint the icon in one color inside a `size`-point square centered on `center`.
    /// Example: `icon.paint_centered(ui, rect.center(), 14.0, theme.text)` fills a 14pt em box.
    pub fn paint_centered(self, ui: &Ui, center: Pos2, size: f32, color: Color32) {
        let rect = Rect::from_center_size(center, Vec2::splat(size));
        self.paint(ui, rect, IconColors::solid(color));
    }

    /// Rotate an icon about its center in radians. Example: a right chevron turns down at π/2.
    pub(crate) fn paint_rotated(self, ui: &Ui, rect: Rect, colors: IconColors, angle: f32) {
        if !rect.is_finite() || !rect.is_positive() || !ui.is_rect_visible(rect) {
            return;
        }
        let pixels = icon_pixels(ui, rect);
        let tones = (self.style == IconStyle::TwoTone).then_some(colors);
        let key = TextureKey {
            source: TextureSource::Official(self.name, self.style, tones),
            pixels,
        };
        if let Some(texture) =
            icon_texture(ui.ctx(), key, self.name, || self.rasterize(pixels, tones))
        {
            let tint = if tones.is_some() {
                Color32::WHITE
            } else {
                colors.primary
            };
            paint_texture(ui, rect, &texture, tint, angle);
        }
    }

    /// Rasterize the full SVG view box into a square with transparent padding as needed.
    fn rasterize(self, pixels: u16, tones: Option<IconColors>) -> Option<ColorImage> {
        let svg = if let Some(tones) = tones {
            std::borrow::Cow::Owned(
                self.svg
                    .replace("fill=\"#333\"", &fill(tones.primary))
                    .replace("fill=\"#E6E6E6\"", &fill(tones.secondary)),
            )
        } else {
            std::borrow::Cow::Borrowed(self.svg)
        };
        let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).ok()?;
        rasterize_icon(&tree, pixels, tones.is_none())
    }
}

/// An offline SVG symbol library indexed by ID. Example: load an IconFont sprite once at startup.
#[derive(Clone, Debug)]
pub struct IconSprite {
    /// The original rooted SVG, including definitions referenced by its symbols.
    svg: Arc<str>,
    /// Symbol IDs recognized by this resource.
    symbols: Arc<HashSet<String>>,
}

impl IconSprite {
    /// Index named symbols from a standalone SVG document. Example: a sprite with `id="cart"` can supply `cart`.
    pub fn from_svg(svg: &str) -> Result<Self, usvg::Error> {
        let document = usvg::roxmltree::Document::parse(svg)?;
        let root = document.root_element();
        if !root.has_tag_name("svg") {
            return Err(usvg::roxmltree::Error::NoRootNode.into());
        }
        let symbols = root
            .descendants()
            .filter(|node| node.has_tag_name("symbol"))
            .filter_map(|node| node.attribute("id"))
            .map(str::to_owned)
            .collect();
        Ok(Self {
            svg: Arc::from(&svg[root.range()]),
            symbols: Arc::new(symbols),
        })
    }
}

/// Parsed SVG artwork that can be drawn repeatedly across frames and contexts.
#[derive(Clone, Debug)]
pub struct CustomIcon {
    /// Identity shared by clones of this parsed resource.
    identity: u64,
    /// Resolved SVG artwork, including explicit fills and inherited currentColor.
    tree: Arc<usvg::Tree>,
}

impl CustomIcon {
    /// Select a symbol by ID and resolve it into reusable artwork.
    /// Example: `from_sprites(&[preferred, fallback], "cart", Color32::BLACK)` prefers the first sprite.
    /// The first definition of an ID wins within a sprite and across the supplied sprites.
    /// An unknown ID returns `Ok(None)`.
    pub fn from_sprites(
        sprites: &[IconSprite],
        symbol: &str,
        current_color: Color32,
    ) -> Result<Option<Self>, usvg::Error> {
        let Some(sprite) = sprites
            .iter()
            .find(|sprite| sprite.symbols.contains(symbol))
        else {
            return Ok(None);
        };
        let symbol = symbol
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;");
        // The definitions retain local gradients and referenced paths. A square use viewport
        // lets the symbol's viewBox preserve its shape independently of the hidden sprite size.
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 100 100" fill="currentColor"><defs>{}</defs><use xlink:href="#{}" width="100" height="100"/></svg>"##,
            sprite.svg, symbol
        );
        Self::from_svg(&svg, current_color).map(Some)
    }

    /// Parse standalone SVG artwork with an inherited foreground. Example: a hotpink currentColor heart.
    /// Hold the returned resource and draw it each frame. Embedded vector content is resolved locally.
    pub fn from_svg(svg: &str, current_color: Color32) -> Result<Self, usvg::Error> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);

        let options = usvg::Options {
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_data: Box::new(|_, _, _| None),
                resolve_string: Box::new(|_, _| None),
            },
            ..Default::default()
        };
        let document = usvg::roxmltree::Document::parse(svg)?;
        let root = document.root_element();
        let tree = if root.has_attribute("color") {
            usvg::Tree::from_xmltree(&document, &options)?
        } else {
            // Put the inherited color on the root so nested SVG colors and CSS can override it.
            let start = root.range().start + 1;
            let tag_end = svg[start..]
                .find(|character: char| {
                    character.is_ascii_whitespace() || matches!(character, '/' | '>')
                })
                .expect("the parsed SVG root has an opening tag")
                + start;
            let [r, g, b, a] = current_color.to_srgba_unmultiplied();
            let colored = format!(
                "{} color=\"#{r:02x}{g:02x}{b:02x}{a:02x}\"{}",
                &svg[..tag_end],
                &svg[tag_end..]
            );
            usvg::Tree::from_str(&colored, &options)?
        };
        Ok(Self {
            identity: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            tree: Arc::new(tree),
        })
    }

    /// Show an accessible image in a square measured in points. Example: show a 32-point Panda icon.
    pub fn show(&self, ui: &mut Ui, size: f32, label: &str) -> Response {
        let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        self.paint(ui, rect);
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, ui.is_enabled(), label));
        response
    }

    /// Paint an SVG centered in caller-owned bounds. Example: paint an icon in a 32-point control.
    pub fn paint(&self, ui: &Ui, rect: Rect) {
        if !rect.is_finite() || !rect.is_positive() || !ui.is_rect_visible(rect) {
            return;
        }
        let pixels = icon_pixels(ui, rect);
        let key = TextureKey {
            source: TextureSource::Custom(self.identity),
            pixels,
        };
        if let Some(texture) = icon_texture(ui.ctx(), key, "Ant custom icon", || {
            rasterize_icon(&self.tree, pixels, false)
        }) {
            paint_texture(ui, rect, &texture, Color32::WHITE, 0.0);
        }
    }
}

/// Convert logical bounds to the raster scale. Example: 32 points at 2× gives 64 pixels.
fn icon_pixels(ui: &Ui, rect: Rect) -> u16 {
    (rect.width().min(rect.height()) * ui.ctx().pixels_per_point())
        .ceil()
        .clamp(1.0, 512.0) as u16
}

/// Share context-local textures across frames. Example: painting one icon twice reuses its device-scale texture.
fn icon_texture(
    ctx: &Context,
    key: TextureKey,
    label: &str,
    rasterize: impl FnOnce() -> Option<ColorImage>,
) -> Option<TextureHandle> {
    let cache = ctx.data_mut(|data| {
        data.get_temp_mut_or_insert_with(Id::unique("egui-antd official icon textures"), || {
            Arc::new(Mutex::new(TextureCache::default()))
        })
        .clone()
    });
    let mut cache = cache.lock();
    if let Some(texture) = cache.textures.get(&key) {
        return Some(texture.clone());
    }
    let texture = ctx.load_texture(label, rasterize()?, TextureOptions::LINEAR);
    cache.insert(key, texture.clone());
    Some(texture)
}

/// Rasterize SVG geometry into a square. Example: a 2:1 SVG adds transparent padding above and below.
fn rasterize_icon(tree: &usvg::Tree, pixels: u16, alpha_mask: bool) -> Option<ColorImage> {
    let pixels = u32::from(pixels);
    let mut pixmap = tiny_skia::Pixmap::new(pixels, pixels)?;
    let width = tree.size().width();
    let height = tree.size().height();
    let side = pixels as f32;
    let scale = side / width.max(height);
    let transform = tiny_skia::Transform::from_row(
        scale,
        0.0,
        0.0,
        scale,
        (side - width * scale) * 0.5,
        (side - height * scale) * 0.5,
    );
    resvg::render(tree, transform, &mut pixmap.as_mut());
    if alpha_mask {
        // The texture can be recolored at draw time once it contains only its alpha mask.
        for pixel in pixmap.data_mut().chunks_exact_mut(4) {
            let alpha = pixel[3];
            pixel[..3].fill(alpha);
        }
    }
    Some(ColorImage::from_rgba_premultiplied(
        [pixels as usize; 2],
        pixmap.data(),
    ))
}

/// Paint a cached icon texture. Example: a clockwise turn only rotates the textured geometry.
fn paint_texture(ui: &Ui, rect: Rect, texture: &TextureHandle, tint: Color32, angle: f32) {
    let mut mesh = Mesh::with_texture(texture.id());
    let quad = Rect::from_center_size(rect.center(), Vec2::splat(rect.width().min(rect.height())));
    let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    mesh.add_rect_with_uv(quad, uv, tint);
    if angle != 0.0 {
        mesh.rotate(Rot2::from_angle(angle), rect.center());
    }
    ui.painter().add(mesh);
}

/// Convert a shape color to SVG fill and optional fill opacity. Example: opaque red emits `fill="#ff0000"`.
fn fill(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    if a == 255 {
        format!("fill=\"#{r:02x}{g:02x}{b:02x}\"")
    } else {
        format!(
            "fill=\"#{r:02x}{g:02x}{b:02x}\" fill-opacity=\"{}\"",
            f32::from(a) / 255.0
        )
    }
}

/// Texture identity accounts for output scale and any colors baked into the raster.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct TextureKey {
    /// Catalog entry or parsed custom artwork.
    source: TextureSource,
    /// Raster width and height in device pixels.
    pixels: u16,
}

/// Source and baked color configuration for a texture.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum TextureSource {
    /// Catalog filename, visual style and optional two-tone palette.
    Official(&'static str, IconStyle, Option<IconColors>),
    /// Identity of a parsed custom icon.
    Custom(u64),
}

/// Context-local texture cache with an allocation limit based on total raster area.
#[derive(Default)]
struct TextureCache {
    /// Cached icon textures.
    textures: HashMap<TextureKey, TextureHandle>,
    /// Insertion order used to release old textures when making room for new textures.
    order: VecDeque<TextureKey>,
    /// Total cached device pixels.
    pixels: usize,
}

impl TextureCache {
    /// Insert a texture and release old entries until the total fits the cache.
    fn insert(&mut self, key: TextureKey, texture: TextureHandle) {
        if self.textures.contains_key(&key) {
            return;
        }
        let cost = usize::from(key.pixels).pow(2);
        while self.pixels + cost > MAX_CACHED_PIXELS || self.textures.len() >= MAX_CACHED_TEXTURES {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.textures.remove(&oldest);
            self.pixels -= usize::from(oldest.pixels).pow(2);
        }
        self.pixels += cost;
        self.order.push_back(key);
        self.textures.insert(key, texture);
    }
}
