//! The drawing board of a text (```` ```svg ````): whatever an LLM draws, in place of a figure.
//!
//! - Reading (background): `markdown_preview::parse` finds the fence, [`read_boards`] reads its source,
//!   `file=` and pictures and parses it (`gsdv_core::board`, `svgboard`) together with the diagrams of the
//!   text. A board that is written as before keeps its [`Board`], so its pixels are not made again.
//! - Pixels: one texture for each layer, made on the blocking pool (`math_raster`, the cache it shares with
//!   formulas and TikZ). The drawing path only asks for them, at the scale and pixel ratio it shows.
//! - Drawing: a quad for each layer, moved, turned and faded by the graphics card. A new version is taken
//!   up when its textures are there: until then the old one stays, then the layers go over
//!   ([`board_view`](crate::workspace::board_view)).
//! - Looking: the pan and zoom of the diagrams (`eguidiagram::view`); a hint under the pointer, a click on
//!   a link opens it, elsewhere the board over the whole screen.
use crate::workspace::board_view::Shown;
use crate::workspace::figure_block::PAPER;
use crate::workspace::markdown_chart::{self, ChartRenderContext, MarkdownChartCommand};
use crate::workspace::markdown_diagram::{AnimVisibility, fade_cut_sides, view_options};
use crate::workspace::markdown_preview::{
    MarkdownBlock, for_each_block, for_each_block_mut, render_code_block,
};
use crate::workspace::math_raster::{
    self, MAX_PICTURE_PIXELS, MathRasters, Raster, RasterItem, RasterKey, RasterLayer,
    RasterParams, RasterRequest,
};
use crate::workspace::{figure_click, reference_link, theme};
use eframe::egui::{
    self, Color32, CursorIcon, Mesh, Painter, Pos2, Rect, RichText, Role, Sense, Shape, Ui,
    UiBuilder, WidgetInfo, epaint::FontColorTransferFunction, pos2, vec2,
};
use eguidiagram::paint::Transform;
use eguidiagram::view::Content;
use gsdv_core::board::{self, Place};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use svgboard::Scene;
use termchart::source::Dep;
use vizshape::geom::Geometry;

/// Time to the next frame of a moving board.
const FRAME: Duration = Duration::from_millis(16);

/// A parsed board. Example: a sketch of 800×400 units -> {id: 41, scene, …}.
#[derive(Debug)]
pub(crate) struct Board {
    /// Whose textures are whose in the cache.
    pub id: u64,
    /// The drawing.
    pub scene: Scene,
    /// Its size, in the form the pan and zoom works on.
    frame: Geometry,
    /// Square units all layers cover together.
    area: f32,
    /// The longest side of a layer, in units.
    longest: f32,
}

impl Board {
    /// A drawing with its textures' key.
    fn new(scene: Scene) -> Self {
        let whole = scene.width * scene.height;
        let layers = scene.layers.iter().map(|layer| &layer.bounds);
        let area = layers
            .clone()
            .map(|area| (area.width * area.height).min(whole))
            .sum();
        let longest = layers
            .map(|area| area.width.max(area.height))
            .fold(scene.width.max(scene.height), f32::max);
        Self {
            id: math_raster::next_item_id(),
            frame: Geometry {
                width: scene.width.into(),
                height: scene.height.into(),
                ..Geometry::default()
            },
            area,
            longest,
            scene,
        }
    }

    /// The scale its pixels are made at to be shown at `scale` points a unit: less where that would be
    /// more pixels than fit. Example: 800×400 at 1, 2 pixels a point -> as asked; at 40 -> about 3.2.
    fn params(&self, scale: f32, ppp: f32, max_side: usize) -> RasterParams {
        let most = (MAX_PICTURE_PIXELS as f32 * 0.9 / self.area.max(1.0)).sqrt();
        let longest = (max_side as f32 - 4.0) / self.longest.max(1.0);
        let px = (scale * ppp).min(most).min(longest).max(0.01);
        RasterParams {
            scale: px / ppp,
            ppp,
            transfer: FontColorTransferFunction::Off,
        }
    }

    /// Make the textures of all layers. Example: three layers at 2 pixels a unit -> three textures.
    pub(crate) fn rasterize(&self, params: RasterParams, ctx: &egui::Context) -> Raster {
        let mut layers = Vec::with_capacity(self.scene.layers.len());
        for index in 0..self.scene.layers.len() {
            let image = match self.scene.raster(index, params.scale * params.ppp) {
                Ok(Some(image)) => image,
                Ok(None) => continue,
                Err(svgboard::RasterError::TooLarge { width, height }) => {
                    return Raster::TooLarge {
                        pixels: width.saturating_mul(height),
                    };
                }
            };
            let size = [image.width as usize, image.height as usize];
            layers.push(RasterLayer {
                index,
                texture: ctx.load_texture(
                    format!("board-{}-{index}", self.id),
                    egui::ColorImage::from_rgba_premultiplied(size, &image.rgba),
                    egui::TextureOptions::LINEAR,
                ),
                follows_text: false,
                offset_px: [image.x, image.y],
                size_px: [image.width, image.height],
            });
        }
        Raster::Ready {
            layers,
            missing_glyphs: 0,
            unsupported: Vec::new(),
        }
    }
}

/// A board as the transitions hold it.
#[derive(Debug, Clone)]
pub(crate) struct BoardRef(pub Arc<Board>);

impl AsRef<Scene> for BoardRef {
    fn as_ref(&self) -> &Scene {
        &self.0.scene
    }
}

impl BoardRef {
    /// Whether both are the same reading of a board.
    pub(crate) fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// A board in a text.
#[derive(Clone, Debug)]
pub(crate) struct BoardBlock {
    /// The fence's ID, as for charts and diagrams.
    pub id: u64,
    /// The fence's info string, e.g. "svg file=plan.svg".
    pub info: Arc<str>,
    /// What is in the fence.
    pub source: Arc<str>,
    /// The drawing, or why there is none; None before [`read_boards`].
    pub board: Option<Result<Arc<Board>, Arc<str>>>,
    /// Files it was read from: when one changes the text is parsed again.
    pub deps: Vec<Dep>,
}

impl PartialEq for BoardBlock {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.info == other.info
            && self.source == other.source
            && self.deps == other.deps
            && match (&self.board, &other.board) {
                (None, None) => true,
                (Some(Ok(a)), Some(Ok(b))) => Arc::ptr_eq(a, b),
                (Some(Err(a)), Some(Err(b))) => a == b,
                _ => false,
            }
    }
}

impl Eq for BoardBlock {}

impl BoardBlock {
    /// A fence as found in the text, not read yet.
    pub(crate) fn new(id: u64, info: &str, source: String) -> Self {
        Self {
            id,
            info: Arc::from(info.trim()),
            source: Arc::from(source),
            board: None,
            deps: Vec::new(),
        }
    }
}

/// The boards of a text in its order, also those in lists, quotes and columns.
pub(crate) fn collect_boards<'a>(blocks: &'a [MarkdownBlock], out: &mut Vec<&'a BoardBlock>) {
    for_each_block(blocks, &mut |block| {
        if let MarkdownBlock::Board(board) = block {
            out.push(board);
        }
    });
}

/// Read and parse the boards of a text. Background only. `dark`: the page is dark, which is the colour
/// `currentColor` stands for.
pub(crate) fn read_boards(blocks: &mut [MarkdownBlock], place: &Place, dark: bool) {
    let mode = match dark {
        true => theme::ThemeMode::Dark,
        false => theme::ThemeMode::Light,
    };
    let color = theme::text_for(mode);
    for_each_block_mut(blocks, &mut |block| {
        if let MarkdownBlock::Board(board) = block {
            let (source, mut deps) = board::source_of(&board.source, &board.info, place);
            let read = source.map_err(|error| Arc::from(error.message));
            board.board = Some(read.and_then(|source| {
                let color = [color.r(), color.g(), color.b()];
                let (result, read) = read_board(&source, &board.info, place, color);
                deps.extend(read);
                result
            }));
            board.deps = deps;
        }
    });
}

/// A board read before that is still shown somewhere.
struct Known {
    /// What it was read from ([`key_of`]).
    key: u64,
    /// The reading.
    board: Weak<Board>,
    /// Its pictures as they were.
    deps: Vec<Dep>,
}

/// The boards that are shown: written as before, they are not parsed again.
static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());

/// What a reading depends on. `color` only for a board that draws with the page's text colour.
fn key_of(source: &str, info: &str, place: &Place, color: Option<[u8; 3]>) -> u64 {
    let mut hasher = DefaultHasher::new();
    let folder = place.document.as_ref().and_then(|one| one.file.parent());
    (source, info, folder, &place.workspace, color).hash(&mut hasher);
    hasher.finish()
}

/// Parse a board, or find it among those shown. Example: the text around it was edited -> the same
/// [`Board`]; a picture in it was saved anew -> a new one.
fn read_board(
    source: &str,
    info: &str,
    place: &Place,
    color: [u8; 3],
) -> (Result<Arc<Board>, Arc<str>>, Vec<Dep>) {
    let keys = [
        key_of(source, info, place, None),
        key_of(source, info, place, Some(color)),
    ];
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let found = known()
        .iter()
        .filter(|one| keys.contains(&one.key))
        .find_map(|one| Some((one.board.upgrade()?, one.deps.clone())));
    if let Some((board, deps)) = found
        && !termchart::source::deps_changed(&deps)
    {
        return (Ok(board), deps);
    }
    let read = board::read(source, info, place, color);
    let board = match read.result {
        Ok(scene) => Arc::new(Board::new(scene)),
        Err(error) => return (Err(Arc::from(error.to_string())), read.deps),
    };
    let mut all = known();
    all.retain(|one| one.board.strong_count() > 0);
    all.push(Known {
        key: keys[usize::from(board.scene.follows_theme)],
        board: Arc::downgrade(&board),
        deps: read.deps.clone(),
    });
    (Ok(board), read.deps)
}

/// The textures of the drawing path: read from the app's cache, missing ones noted.
pub(crate) struct BoardRasters<'a> {
    /// The app's cache.
    cache: &'a MathRasters,
    /// The present pass, noted as the last use.
    pass: u64,
    /// Longest side of a texture.
    max_side: usize,
    /// What is missing.
    requests: Vec<RasterRequest>,
}

impl<'a> BoardRasters<'a> {
    /// For one pass over a text.
    pub(crate) fn new(cache: &'a MathRasters, ctx: &egui::Context) -> Self {
        Self {
            cache,
            pass: ctx.cumulative_pass_nr(),
            max_side: ctx.input(|input| input.max_texture_side),
            requests: Vec::new(),
        }
    }

    /// The missing textures, to be sent as `AppEvent::MathRaster`.
    pub(crate) fn into_requests(self) -> Vec<RasterRequest> {
        self.requests
    }

    /// The layers of `board` and the scale they were made at: those for `scale`, else the last ones made;
    /// None before there are any. `ask` for those that are missing, one set at a time, so that zooming
    /// does not pile up work.
    fn layers(
        &mut self,
        board: &Arc<Board>,
        scale: f32,
        ppp: f32,
        ask: bool,
    ) -> Option<(&'a [RasterLayer], RasterParams)> {
        let params = board.params(scale, ppp, self.max_side);
        let key = RasterKey::new(board.id, params);
        let cache = self.cache;
        match cache.get(&key, self.pass) {
            Some(Raster::Ready { layers, .. }) => return Some((layers, params)),
            Some(Raster::TooLarge { .. } | Raster::Failed) => {}
            None if ask && cache.wants(&key) && !cache.busy(board.id) => {
                self.requests.push(RasterRequest {
                    key,
                    params,
                    item: RasterItem::Board(board.clone()),
                });
            }
            None => {}
        }
        cache.stale(board.id, self.pass)
    }
}

/// A board in the pan and zoom of the diagrams.
struct Drawing<'a, 'r> {
    /// The version of the text.
    board: &'a BoardRef,
    /// What is on the screen of it.
    shown: &'a mut Option<Shown>,
    /// Where the textures come from.
    rasters: &'a mut BoardRasters<'r>,
    /// The present time.
    now: Instant,
    /// Points a unit in the window, which the textures are made for; set by drawing.
    scale: f32,
    /// Whether it still moves; set by drawing.
    moves: bool,
}

impl Drawing<'_, '_> {
    /// Draw with the board's corner at `origin`, `scale` points a unit.
    fn draw(&mut self, painter: &Painter, origin: Pos2, scale: f32, alpha: f32) {
        let ppp = painter.pixels_per_point();
        let Some(shown) = self.shown.as_ref() else {
            return;
        };
        let snap = |x: f32| (x * ppp).round() / ppp;
        let origin = pos2(snap(origin.x), snap(origin.y));
        let at = shown.at(self.now);
        for sprite in shown.play.sprites() {
            let frame = sprite.at(at);
            let opacity = frame.opacity * alpha;
            let board = &sprite.of.0;
            let ask = !sprite.of.is(self.board);
            let layers = self.rasters.layers(board, self.scale, ppp, ask);
            let Some((layers, params)) = layers.filter(|_| opacity > 0.002) else {
                continue;
            };
            let Ok(found) = layers.binary_search_by_key(&sprite.step.index, |one| one.index) else {
                continue;
            };
            let layer = &layers[found];
            let units = 1.0 / (params.scale * params.ppp);
            let corner = |x: u32, y: u32| {
                let x = (layer.offset_px[0] as f32 + x as f32) * units;
                let y = (layer.offset_px[1] as f32 + y as f32) * units;
                let (x, y) = frame.transform.apply(x, y);
                origin + vec2(x, y) * scale
            };
            let [width, height] = layer.size_px;
            let corners = [
                (corner(0, 0), pos2(0.0, 0.0)),
                (corner(width, 0), pos2(1.0, 0.0)),
                (corner(width, height), pos2(1.0, 1.0)),
                (corner(0, height), pos2(0.0, 1.0)),
            ];
            if !Rect::from_points(&corners.map(|one| one.0)).intersects(painter.clip_rect()) {
                continue;
            }
            let tint = Color32::from_white_alpha((opacity * 255.0).round() as u8);
            let mut mesh = Mesh::with_texture(layer.texture.id());
            for (pos, uv) in corners {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos,
                    uv,
                    color: tint,
                });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(Shape::mesh(mesh));
        }
    }
}

impl Content for Drawing<'_, '_> {
    /// Take up the text's version once its pixels are there, then draw this moment.
    fn paint(&mut self, painter: &Painter, tf: Transform) {
        self.scale = tf.scale;
        let board = &self.board.0;
        let ppp = painter.pixels_per_point();
        if !board.scene.follows_theme {
            let size = vec2(board.scene.width, board.scene.height) * tf.scale;
            let pad = eguidiagram::view::Options::default().pad * tf.scale;
            painter.rect_filled(
                Rect::from_min_size(tf.origin, size).expand(pad),
                egui::CornerRadius::same(theme::RADIUS_SM),
                PAPER,
            );
        }
        if self.rasters.layers(board, tf.scale, ppp, true).is_some() {
            match self.shown {
                Some(shown) => shown.go(self.board, self.now),
                None => *self.shown = Some(Shown::new(self.board.clone())),
            }
        }
        self.moves = self
            .shown
            .as_mut()
            .is_some_and(|shown| shown.settle(self.now));
        self.draw(painter, tf.origin, tf.scale, 1.0);
    }

    /// The board itself in the corner's small picture.
    fn minimap(
        &mut self,
        painter: &Painter,
        thumb: Rect,
        origin: Pos2,
        k: f32,
        alpha: f32,
    ) -> bool {
        let painter = painter.with_clip_rect(thumb.intersect(painter.clip_rect()));
        if !self.board.0.scene.follows_theme {
            painter.rect_filled(thumb, 0.0, PAPER.gamma_multiply(alpha));
        }
        let layers = self.shown.is_some();
        self.draw(&painter, origin, k, alpha);
        layers
    }
}

/// Draw a board of a text. Its height depends only on the drawing, where it is looked at, the width and
/// the height on the screen ([`FigureSpace`](crate::workspace::markdown_diagram::FigureSpace)).
/// Without the state of a text (`charts`) it is shown as its source.
pub(crate) fn render_board(
    ui: &mut Ui,
    block: &BoardBlock,
    width: f32,
    mode: theme::ThemeMode,
    charts: Option<&mut ChartRenderContext<'_>>,
) {
    let source = |ui: &mut Ui| render_code_block(ui, Some("svg"), &block.source, width, mode);
    match (&block.board, charts) {
        (Some(Ok(board)), Some(charts)) => {
            browse(ui, block, &BoardRef(board.clone()), width, mode, charts);
            if charts.full().is_none() && !board.scene.notes.is_empty() {
                notes(ui, &board.scene.notes);
            }
        }
        (Some(Err(message)), _) => {
            let title = match termchart::source::fence_attrs(&block.info).file {
                Some(file) => format!("svg error · {file}"),
                None => "svg error".to_owned(),
            };
            markdown_chart::render_error_box(ui, &title, message, width, mode);
            if !block.source.trim().is_empty() {
                ui.add_space(6.0);
                source(ui);
            }
        }
        _ => source(ui),
    }
}

/// One small line about what the board leaves out; the pointer on it shows each. Example: "ⓘ 2 parts
/// are not drawn".
fn notes(ui: &mut Ui, notes: &[String]) {
    let words = match notes.len() {
        1 => "ⓘ 1 part is not drawn".to_owned(),
        count => format!("ⓘ {count} parts are not drawn"),
    };
    let line = ui.label(RichText::new(words).small().weak());
    egui_antd::hint_with(line, &notes.join("\n"), None, |ui| {
        for note in notes.iter().take(12) {
            ui.label(RichText::new(note).small());
        }
    });
}

/// The board in its window: moved, zoomed, pointed at, clicked.
fn browse(
    ui: &mut Ui,
    block: &BoardBlock,
    board: &BoardRef,
    width: f32,
    mode: theme::ThemeMode,
    charts: &mut ChartRenderContext<'_>,
) {
    let id = block.id;
    let frame = &board.0.frame;
    let style = charts.diagram_style(mode);
    let before = charts.boards_mut().browse(id);
    let shown_now = AnimVisibility::of(ui.input(|input| input.focused)).visible();
    let options = view_options(shown_now, charts.space());
    let height = eguidiagram::view::height(frame, &style, &before, &options, width);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let mut after = before;
    let mut child = ui.new_child(UiBuilder::new().id_salt(("board", id)).max_rect(rect));
    let focus = markdown_chart::response_focus(ui);
    let mut shown = charts.boards_mut().take_shown(id);
    let mut moves = false;
    let response = charts.with_board_rasters(|rasters| {
        let mut drawing = Drawing {
            board,
            shown: &mut shown,
            rasters,
            now: Instant::now(),
            scale: 1.0,
            moves: false,
        };
        let response = eguidiagram::view::show_with(
            &mut child,
            frame,
            &style,
            &mut after,
            &options,
            &mut drawing,
        );
        moves = drawing.moves;
        response
    });
    charts.boards_mut().put_shown(id, shown);
    let Some(response) = response else {
        return;
    };
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, label(&board.0.scene)));
    if charts.full().is_none() {
        fade_cut_sides(ui, rect, &after, style.palette.bg);
    }
    if moves && shown_now {
        charts.wake_at(Some(Instant::now() + FRAME));
    }
    let hit = response.hover_pos().and_then(|pointer| {
        let at = pointer - rect.min;
        let (x, y) = after.view?.to_content((at.x.into(), at.y.into()));
        let pad = f64::from(options.pad);
        board.0.scene.hit((x - pad) as f32, (y - pad) as f32)
    });
    let link = hit
        .and_then(|hit| hit.link)
        .filter(|link| reference_link::opens(link));
    let clicked = response.clicked()
        && response.has_focus() == (focus == Some(response.id))
        && before.view == after.view;
    if let Some(link) = link.filter(|_| clicked) {
        reference_link::click(ui.ctx(), link);
    } else if clicked && charts.full().is_none() {
        figure_click::note_fence(ui.ctx(), &block.info, &block.source);
    } else if after != before {
        charts.push_command(id, MarkdownChartCommand::BoardView(after));
    }
    charts.track_focus(id, response.has_focus());
    let title = hit.and_then(|hit| hit.title);
    if title.is_none() && link.is_none() {
        return;
    }
    let response = match link {
        Some(_) => response.on_hover_cursor(CursorIcon::PointingHand),
        None => response,
    };
    let at = response.hover_pos();
    egui_antd::hint_with(response, "", at, |ui| {
        if let Some(title) = title {
            ui.label(title);
        }
        if let Some(link) = link {
            ui.label(RichText::new(link).small().weak());
        }
    });
}

/// What a board says to those who do not see it: its title, else its first words. Example:
/// "Drawing: Upload flow".
fn label(scene: &Scene) -> String {
    let words = scene.layers.iter().flat_map(|layer| layer.text.lines());
    let words: Vec<&str> = words.take(12).collect();
    match (&scene.title, words.is_empty()) {
        (Some(title), _) => format!("Drawing: {title}"),
        (None, false) => format!("Drawing: {}", words.join(", ")),
        (None, true) => "Drawing".to_owned(),
    }
}

#[cfg(test)]
#[path = "markdown_board_test.rs"]
mod tests;
