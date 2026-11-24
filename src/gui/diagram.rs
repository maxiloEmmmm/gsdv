//! GUI 里的 mermaid 图：termdiagram 几何 IR → egui 矢量图形。
//!
//! - 度量：[`EguiMetrics`] 用 egui 的字形测量（与预览正文同一字族），间距与形状内边距沿用
//!   `termdiagram::metrics::PixelMetrics`（`grid = false`，1 单位 = 1pt）。
//! - 布局（解析 + 分层 + 走线）在后台线程做：Markdown 在后台解析时调用 [`layout_source`]，
//!   结果放进 Markdown 块（见 `markdown_diagram`）。布局与宽度、主题无关（GUI 按宽度整体缩放），
//!   按（源码、字体）缓存，只改其他段落时不重排。
//! - 绘制：[`paint`] 把图元转成 egui 形状（真实的菱形、圆柱、六边形……；正交边带圆角与箭头；
//!   子图框；序列图的生命线、激活条、便签、片段），颜色随主题，`style` / `classDef` 的颜色照用。
//!   边的端点在布局后裁到节点真实轮廓上（`termdiagram::outline::clip_edges`）。
//!   绘制只读布局结果，只画与裁剪区相交的图元。

use crate::gui::theme::{self, ThemeMode};
use eframe::egui::{
    self, Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, epaint::Mesh, pos2,
    text::LayoutJob, vec2,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use termdiagram::geom::{
    self as g, Align, FontSize, Geometry, LineKind, Marker, Prim, Role, ShapeKind,
};
use termdiagram::metrics::{Metrics, NodeBox, PixelMetrics, Size, Spacing};
use termdiagram::style::Rgb;
use termdiagram::text::Label;

/// 正文字号（pt）。mermaid 默认 16px；预览正文是 15pt，图里略小一点更像插图。
pub(crate) const FONT_PX: f64 = 14.0;
/// 缩小适配宽度的下限：字号不小于 10pt，再窄就横向滚动。
pub(crate) const MIN_SCALE: f32 = 10.0 / FONT_PX as f32;
/// flowchart 标签自动折行宽度（mermaid 的 `wrappingWidth` 默认 200px）。
const WRAP_WIDTH: f64 = 200.0;

/// 解析 / 布局错误（带块内行列与改法建议）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiagramError {
    /// 块内行号（从 1 开始；0 表示没有位置）。
    pub line: usize,
    /// 列号（从 1 开始）。
    pub col: usize,
    /// 原因。
    pub message: String,
    /// 改法建议。
    pub hint: Option<String>,
}

impl DiagramError {
    pub(crate) fn from_termdiagram(error: &termdiagram::diag::Error) -> Self {
        let d = error.diagnostic();
        Self {
            line: d.line,
            col: d.col,
            message: d.message.clone(),
            hint: d.hint.clone(),
        }
    }

    /// 错误框正文：`line 3:5 · 原因` 与下一行的 `hint: …`。
    ///
    /// 示例：`line 2:9 · unclosed "["` + `hint: close it with "]"`。
    pub(crate) fn text(&self) -> String {
        let mut out = if self.line > 0 {
            format!("line {}:{} · {}", self.line, self.col, self.message)
        } else {
            self.message.clone()
        };
        if let Some(hint) = &self.hint {
            out.push_str("\nhint: ");
            out.push_str(hint);
        }
        out
    }
}

/// 排好的图（单位 pt，缩放 1 时的尺寸）。
#[derive(Debug)]
pub(crate) struct DiagramLayout {
    /// 几何（边端点已裁到真实轮廓）。
    pub geom: Geometry,
}

impl DiagramLayout {
    /// 自然尺寸（pt）。
    pub(crate) fn size(&self) -> egui::Vec2 {
        vec2(self.geom.width as f32, self.geom.height as f32)
    }
}

/// 布局结果。
pub(crate) type DiagramResult = Result<Arc<DiagramLayout>, DiagramError>;

/// 用 egui 字形测量的度量。没有 egui 上下文（测试、无字体）时退回 `PixelMetrics` 的估算。
pub(crate) struct EguiMetrics<'a> {
    ctx: Option<&'a egui::Context>,
    base: PixelMetrics,
    body: FontFamily,
    strong: FontFamily,
    cache: RefCell<HashMap<(String, u8, bool), f64>>,
}

/// 字号档位 → pt。绘制与测量共用。
pub(crate) fn font_px(size: FontSize) -> f32 {
    let em = FONT_PX as f32;
    match size {
        FontSize::Normal => em,
        FontSize::Small => em * 0.86,
        FontSize::Title => em * 1.3,
    }
}

/// 预览正文字族（没装运行时字体时退回 Proportional）。
fn families(ctx: Option<&egui::Context>) -> (FontFamily, FontFamily) {
    let Some(ctx) = ctx else {
        return (FontFamily::Proportional, FontFamily::Proportional);
    };
    ctx.fonts(|fonts| {
        let has = |family: &FontFamily| fonts.definitions().families.contains_key(family);
        let body = theme::markdown_body_font_family();
        let strong = theme::markdown_strong_font_family();
        let body = if has(&body) {
            body
        } else {
            FontFamily::Proportional
        };
        let strong = if has(&strong) { strong } else { body.clone() };
        (body, strong)
    })
}

impl<'a> EguiMetrics<'a> {
    /// 按 egui 上下文的字体构造（可在后台线程调用：只在测量时短暂锁字体）。
    pub(crate) fn new(ctx: Option<&'a egui::Context>) -> Self {
        let (body, strong) = families(ctx);
        Self {
            ctx,
            base: PixelMetrics::new(FONT_PX),
            body,
            strong,
            cache: RefCell::new(HashMap::new()),
        }
    }

    fn measure(&self, text: &str, size: FontSize, bold: bool) -> f64 {
        let Some(ctx) = self.ctx else {
            return self.base.text_width(text, g::Font { size, bold });
        };
        let key = (text.to_string(), size as u8, bold);
        if let Some(width) = self.cache.borrow().get(&key) {
            return *width;
        }
        let family = if bold {
            self.strong.clone()
        } else {
            self.body.clone()
        };
        let font = FontId::new(font_px(size), family);
        let width = ctx.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(text.to_string(), font, Color32::WHITE)
                .size()
                .x
        }) as f64;
        // 字形测量与绘制同源；留半个像素的余量，避免舍入让最后一个字挤出节点。
        let width = width + 0.5;
        self.cache.borrow_mut().insert(key, width);
        width
    }
}

impl Metrics for EguiMetrics<'_> {
    fn text_width(&self, text: &str, font: g::Font) -> f64 {
        self.measure(text, font.size, font.bold)
    }

    fn line_height(&self, font: g::Font) -> f64 {
        self.base.line_height(font)
    }

    fn spacing(&self) -> &Spacing {
        self.base.spacing()
    }

    fn node_box(&self, shape: g::NodeShape, text: Size) -> NodeBox {
        self.base.node_box(shape, text)
    }
}

/// 字体摘要：同一份源码在不同字体下的布局不同（运行时换字体后不复用旧布局）。
fn fonts_key(ctx: Option<&egui::Context>) -> u64 {
    let Some(ctx) = ctx else {
        return 0;
    };
    let metrics = EguiMetrics::new(Some(ctx));
    let w = metrics.measure("Mermaid 图 Wg", FontSize::Normal, false)
        + 1000.0 * metrics.measure("Mermaid 图 Wg", FontSize::Normal, true);
    w.to_bits()
}

/// 解析并布局（只在后台线程调用；结果按（源码、字体）缓存）。
///
/// 示例：`flowchart LR\nA-->B` -> 两个节点一条边；`flowchart LR\nA[x` -> 带行列的错误。
pub(crate) fn layout_source(source: &str, ctx: Option<&egui::Context>) -> DiagramResult {
    let key = (
        xxhash_rust::xxh3::xxh3_64(source.as_bytes()),
        fonts_key(ctx),
    );
    if let Some(hit) = cache_get(key) {
        return hit;
    }
    let result = layout_uncached(source, ctx);
    cache_put(key, result.clone());
    result
}

fn layout_uncached(source: &str, ctx: Option<&egui::Context>) -> DiagramResult {
    let parsed =
        termdiagram::parse(source).map_err(|error| DiagramError::from_termdiagram(&error))?;
    let metrics = EguiMetrics::new(ctx);
    let options = termdiagram::LayoutOptions {
        max_label_width: matches!(parsed.diagram, termdiagram::Diagram::Flowchart(_))
            .then_some(WRAP_WIDTH),
        ..termdiagram::LayoutOptions::default()
    };
    let mut geom = termdiagram::layout(&parsed, &metrics, &options)
        .map_err(|error| DiagramError::from_termdiagram(&error))?;
    termdiagram::outline::clip_edges(&mut geom);
    Ok(Arc::new(DiagramLayout { geom }))
}

/// 最近用过的布局（键：源码哈希、字体摘要）。
const CACHE_CAPACITY: usize = 64;

type CacheEntry = ((u64, u64), DiagramResult);

fn cache() -> &'static Mutex<Vec<CacheEntry>> {
    static CACHE: OnceLock<Mutex<Vec<CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn cache_get(key: (u64, u64)) -> Option<DiagramResult> {
    let mut cache = cache().lock().ok()?;
    let index = cache.iter().position(|(k, _)| *k == key)?;
    let entry = cache.remove(index);
    let result = entry.1.clone();
    cache.push(entry);
    Some(result)
}

fn cache_put(key: (u64, u64), result: DiagramResult) {
    if let Ok(mut cache) = cache().lock() {
        cache.retain(|(k, _)| *k != key);
        if cache.len() >= CACHE_CAPACITY {
            let _ = cache.remove(0);
        }
        cache.push((key, result));
    }
}

/// 布局缓存里是否有这份源码（测试用）。
#[cfg(test)]
pub(crate) fn is_cached(source: &str, ctx: Option<&egui::Context>) -> bool {
    let key = (
        xxhash_rust::xxh3::xxh3_64(source.as_bytes()),
        fonts_key(ctx),
    );
    cache()
        .lock()
        .is_ok_and(|cache| cache.iter().any(|(k, _)| *k == key))
}

// ---------------------------------------------------------------------------------------------
// 绘制
// ---------------------------------------------------------------------------------------------

/// 图的配色（由主题派生）。
#[derive(Debug, Clone, Copy)]
pub(crate) struct DiagramPalette {
    pub bg: Color32,
    pub text: Color32,
    pub node_fill: Color32,
    pub node_stroke: Color32,
    pub edge: Color32,
    pub cluster_fill: Color32,
    pub cluster_stroke: Color32,
    pub label_bg: Color32,
    pub lifeline: Color32,
    pub message: Color32,
    pub note_fill: Color32,
    pub note_stroke: Color32,
    pub activation_fill: Color32,
    pub activation_stroke: Color32,
    pub fragment: Color32,
    pub fragment_tab: Color32,
    pub group_fill: Color32,
    pub block_fill: Color32,
    pub badge: Color32,
    pub badge_text: Color32,
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (f32::from(x) * (1.0 - t) + f32::from(y) * t).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

/// 主题配色：白 / 深色表面，`#2563EB` 主色，浅边框（docs/design）。
pub(crate) fn palette(mode: ThemeMode) -> DiagramPalette {
    let bg = theme::bg_for(mode);
    let text = theme::markdown_text_for(mode);
    let muted = theme::muted_for(mode);
    let primary = theme::primary_for(mode);
    let dark = mode == ThemeMode::Dark;
    let amber = Color32::from_rgb(0xEA, 0xB3, 0x08);
    let violet = Color32::from_rgb(0x8B, 0x5C, 0xF6);
    DiagramPalette {
        bg,
        text,
        node_fill: mix(bg, primary, if dark { 0.16 } else { 0.07 }),
        node_stroke: mix(primary, bg, if dark { 0.1 } else { 0.2 }),
        edge: mix(muted, text, if dark { 0.15 } else { 0.25 }),
        cluster_fill: mix(bg, muted, if dark { 0.08 } else { 0.05 }),
        cluster_stroke: mix(bg, muted, if dark { 0.45 } else { 0.35 }),
        label_bg: bg,
        lifeline: mix(bg, muted, 0.6),
        message: mix(text, muted, 0.25),
        note_fill: mix(bg, amber, if dark { 0.16 } else { 0.14 }),
        note_stroke: mix(bg, amber, if dark { 0.6 } else { 0.7 }),
        activation_fill: mix(bg, muted, if dark { 0.25 } else { 0.14 }),
        activation_stroke: mix(bg, muted, 0.7),
        fragment: mix(bg, violet, if dark { 0.75 } else { 0.8 }),
        fragment_tab: mix(bg, violet, if dark { 0.2 } else { 0.1 }),
        group_fill: mix(bg, muted, if dark { 0.06 } else { 0.04 }),
        block_fill: mix(bg, primary, if dark { 0.08 } else { 0.05 }),
        badge: primary,
        badge_text: Color32::WHITE,
    }
}

fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

/// 屏幕变换：图坐标 → 屏幕坐标。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Transform {
    /// 图原点在屏幕上的位置。
    pub origin: Pos2,
    /// 缩放（1 = 1pt / 单位）。
    pub scale: f32,
}

impl Transform {
    fn pt(&self, p: g::Point) -> Pos2 {
        pos2(
            self.origin.x + p.x as f32 * self.scale,
            self.origin.y + p.y as f32 * self.scale,
        )
    }

    fn rect(&self, r: g::Rect) -> Rect {
        Rect::from_min_size(
            self.pt(g::Point::new(r.x, r.y)),
            vec2(r.w as f32 * self.scale, r.h as f32 * self.scale),
        )
    }
}

/// 把图画到 `painter` 上。只画与 `painter` 裁剪区相交的图元。
///
/// 适用场景：Markdown 预览 / Live Panel 里的 mermaid 块。
pub(crate) fn paint(painter: &Painter, layout: &DiagramLayout, tf: Transform, mode: ThemeMode) {
    let shapes = shapes(painter, layout, tf, mode);
    painter.extend(shapes);
}

/// 生成全部 egui 形状（测试直接检查结果）。
pub(crate) fn shapes(
    painter: &Painter,
    layout: &DiagramLayout,
    tf: Transform,
    mode: ThemeMode,
) -> Vec<Shape> {
    let pal = palette(mode);
    let clip = painter.clip_rect().expand(4.0);
    let mut out = Vec::new();
    let cluster_fills: HashMap<usize, Color32> = layout
        .geom
        .prims
        .iter()
        .filter_map(|prim| match prim {
            Prim::Shape {
                kind: ShapeKind::Cluster,
                role: Role::Cluster(c),
                paint,
                ..
            } if !paint.no_fill => Some((*c, paint.fill.map(rgb).unwrap_or(pal.cluster_fill))),
            _ => None,
        })
        .collect();
    let badges: Vec<g::Rect> = layout
        .geom
        .prims
        .iter()
        .filter_map(|prim| match prim {
            Prim::Shape {
                rect,
                kind: ShapeKind::NumberBadge,
                ..
            } => Some(*rect),
            _ => None,
        })
        .collect();
    let (body, strong) = families(Some(painter.ctx()));
    let fonts = TextFonts { body, strong };
    for prim in &layout.geom.prims {
        match prim {
            Prim::Shape {
                rect,
                kind,
                paint,
                role,
            } => {
                let r = tf.rect(*rect);
                if !clip.intersects(r.expand(4.0)) {
                    continue;
                }
                shape_prim(&mut out, r, *kind, paint, *role, tf.scale, &pal);
            }
            Prim::Path {
                points,
                stroke,
                start,
                end,
                role,
            } => {
                if stroke.kind == LineKind::Invisible || points.len() < 2 {
                    continue;
                }
                let pts: Vec<Pos2> = points.iter().map(|p| tf.pt(*p)).collect();
                let bbox = Rect::from_points(&pts).expand(12.0 * tf.scale);
                if !clip.intersects(bbox) {
                    continue;
                }
                path_prim(&mut out, pts, stroke, *start, *end, *role, tf.scale, &pal);
            }
            Prim::Text {
                rect,
                label,
                align,
                font,
                color,
                background,
                role,
            } => {
                let r = tf.rect(*rect);
                if !clip.intersects(r.expand(8.0)) {
                    continue;
                }
                let badge = badges.contains(rect);
                let color = if badge {
                    pal.badge_text
                } else {
                    color.map(rgb).unwrap_or(pal.text)
                };
                let tab = matches!(role, Role::Fragment(_))
                    && label
                        .lines
                        .first()
                        .is_some_and(|l| l.iter().any(|s| s.bold));
                let back = if *background {
                    Some(pal.label_bg)
                } else if tab {
                    Some(pal.fragment_tab)
                } else if let Role::Cluster(c) = role {
                    // 子图标题盖住穿过它的边（边从标题下面过）。
                    Some(cluster_fills.get(c).copied().unwrap_or(pal.cluster_fill))
                } else {
                    None
                };
                text_prim(
                    &mut out,
                    painter,
                    &fonts,
                    TextArgs {
                        rect: r,
                        label,
                        align: *align,
                        font: *font,
                        color,
                        back,
                        scale: tf.scale,
                    },
                );
            }
        }
    }
    out
}

fn stroke_width(paint: &g::Paint, base: f32, scale: f32) -> f32 {
    paint.stroke_width.unwrap_or(base) * scale.max(0.6)
}

#[allow(clippy::too_many_arguments)]
fn shape_prim(
    out: &mut Vec<Shape>,
    r: Rect,
    kind: ShapeKind,
    paint: &g::Paint,
    role: Role,
    scale: f32,
    pal: &DiagramPalette,
) {
    let fill_or = |default: Color32| {
        if paint.no_fill {
            Color32::TRANSPARENT
        } else {
            paint.fill.map(rgb).unwrap_or(default)
        }
    };
    let radius = |pt: f32| egui::CornerRadius::same((pt * scale).round().clamp(0.0, 255.0) as u8);
    match kind {
        ShapeKind::Node(shape) => {
            let fill = fill_or(pal.node_fill);
            let stroke = Stroke::new(
                stroke_width(paint, 1.2, scale),
                paint.stroke.map(rgb).unwrap_or(pal.node_stroke),
            );
            let rect = to_grect(r);
            let outline = termdiagram::outline::node_outline(shape, rect);
            draw_outline(out, &outline, fill, stroke, paint.dashed);
            let _ = role;
        }
        ShapeKind::Cluster => {
            out.push(Shape::rect_filled(
                r,
                radius(6.0),
                fill_or(pal.cluster_fill),
            ));
            let stroke = Stroke::new(
                stroke_width(paint, 1.0, scale),
                paint.stroke.map(rgb).unwrap_or(pal.cluster_stroke),
            );
            if paint.dashed {
                dashed_closed(out, &rect_points(r), stroke, scale);
            } else {
                out.push(Shape::rect_stroke(
                    r,
                    radius(6.0),
                    stroke,
                    egui::StrokeKind::Inside,
                ));
            }
        }
        ShapeKind::Note => {
            out.push(Shape::rect_filled(r, radius(2.0), fill_or(pal.note_fill)));
            out.push(Shape::rect_stroke(
                r,
                radius(2.0),
                Stroke::new(
                    stroke_width(paint, 1.0, scale),
                    paint.stroke.map(rgb).unwrap_or(pal.note_stroke),
                ),
                egui::StrokeKind::Inside,
            ));
        }
        ShapeKind::Activation => {
            out.push(Shape::rect_filled(r, 0.0, fill_or(pal.activation_fill)));
            out.push(Shape::rect_stroke(
                r,
                0.0,
                Stroke::new(1.0 * scale.max(0.6), pal.activation_stroke),
                egui::StrokeKind::Inside,
            ));
        }
        ShapeKind::Fragment => {
            out.push(Shape::rect_stroke(
                r,
                radius(3.0),
                Stroke::new(1.0 * scale.max(0.6), pal.fragment),
                egui::StrokeKind::Inside,
            ));
        }
        ShapeKind::Group => {
            let fill = paint
                .fill
                .map(|c| rgb(c).gamma_multiply(0.35))
                .unwrap_or(pal.group_fill);
            out.push(Shape::rect_filled(r, radius(4.0), fill));
            out.push(Shape::rect_stroke(
                r,
                radius(4.0),
                Stroke::new(1.0 * scale.max(0.6), pal.cluster_stroke),
                egui::StrokeKind::Inside,
            ));
        }
        ShapeKind::Block => {
            let fill = paint
                .fill
                .map(|c| mix(pal.bg, rgb(c), 0.45))
                .unwrap_or(pal.block_fill);
            out.push(Shape::rect_filled(r, radius(2.0), fill));
        }
        ShapeKind::NumberBadge => {
            let d = r.width().max(r.height()).max(14.0 * scale);
            out.push(Shape::circle_filled(r.center(), d / 2.0, pal.badge));
        }
        ShapeKind::Actor | ShapeKind::Boundary | ShapeKind::Control | ShapeKind::Entity => {
            figure(out, r, kind, scale, pal);
        }
    }
}

fn to_grect(r: Rect) -> g::Rect {
    g::Rect::new(
        f64::from(r.min.x),
        f64::from(r.min.y),
        f64::from(r.width()),
        f64::from(r.height()),
    )
}

fn rect_points(r: Rect) -> Vec<Pos2> {
    vec![
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
}

fn gp(p: g::Point) -> Pos2 {
    pos2(p.x as f32, p.y as f32)
}

/// 画形状轮廓：后面的叠层 → 主轮廓 → 前面的多边形 → 装饰线。
fn draw_outline(
    out: &mut Vec<Shape>,
    o: &termdiagram::outline::Outline,
    fill: Color32,
    stroke: Stroke,
    dashed: bool,
) {
    if o.hidden {
        for line in &o.lines {
            out.push(Shape::line(line.iter().map(|p| gp(*p)).collect(), stroke));
        }
        return;
    }
    let fill = if o.solid { stroke.color } else { fill };
    let polygon = |out: &mut Vec<Shape>, poly: &[g::Point], fill: Color32| {
        let pts: Vec<Pos2> = poly.iter().map(|p| gp(*p)).collect();
        fill_polygon(out, &pts, fill);
        if dashed {
            dashed_closed(out, &pts, stroke, 1.0);
        } else {
            out.push(Shape::closed_line(pts, stroke));
        }
    };
    let behind = o.behind.min(o.polys.len().saturating_sub(1));
    for poly in o.polys.iter().skip(1).take(behind).rev() {
        polygon(out, poly, fill);
    }
    if let Some(main) = o.polys.first() {
        polygon(out, main, fill);
    }
    for poly in o.polys.iter().skip(1 + behind) {
        // 前面的多边形（终点圆的实心内圆、沙漏的下半）。
        let inner_fill = if o.front_solid { stroke.color } else { fill };
        polygon(out, poly, inner_fill);
    }
    for line in &o.lines {
        out.push(Shape::line(line.iter().map(|p| gp(*p)).collect(), stroke));
    }
}

fn dashed_closed(out: &mut Vec<Shape>, pts: &[Pos2], stroke: Stroke, scale: f32) {
    let mut closed = pts.to_vec();
    if let Some(first) = pts.first() {
        closed.push(*first);
    }
    out.extend(Shape::dashed_line(
        &closed,
        stroke,
        5.0 * scale.max(0.6),
        3.0 * scale.max(0.6),
    ));
}

/// 填充多边形：凸多边形交给 egui（带抗锯齿），凹多边形用耳切法三角化（边由描边盖住）。
pub(crate) fn fill_polygon(out: &mut Vec<Shape>, pts: &[Pos2], color: Color32) {
    if color == Color32::TRANSPARENT || pts.len() < 3 {
        return;
    }
    if is_convex(pts) {
        out.push(Shape::convex_polygon(pts.to_vec(), color, Stroke::NONE));
        return;
    }
    let mut mesh = Mesh::default();
    for p in pts {
        mesh.colored_vertex(*p, color);
    }
    for [a, b, c] in triangulate(pts) {
        mesh.add_triangle(a as u32, b as u32, c as u32);
    }
    out.push(Shape::mesh(mesh));
}

fn cross(o: Pos2, a: Pos2, b: Pos2) -> f32 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

fn is_convex(pts: &[Pos2]) -> bool {
    let n = pts.len();
    let mut sign = 0.0_f32;
    for i in 0..n {
        let c = cross(pts[i], pts[(i + 1) % n], pts[(i + 2) % n]);
        if c.abs() < 1e-4 {
            continue;
        }
        if sign == 0.0 {
            sign = c.signum();
        } else if c.signum() != sign {
            return false;
        }
    }
    true
}

/// 耳切法三角化简单多边形（顶点下标）。退化时剩下的部分按扇形补齐。
pub(crate) fn triangulate(pts: &[Pos2]) -> Vec<[usize; 3]> {
    let n = pts.len();
    let mut out = Vec::new();
    if n < 3 {
        return out;
    }
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    let orient = area.signum();
    let mut idx: Vec<usize> = (0..n).collect();
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for k in 0..m {
            let (ia, ib, ic) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if cross(a, b, c) * orient <= 1e-6 {
                continue;
            }
            let inside = idx.iter().any(|&j| {
                if j == ia || j == ib || j == ic {
                    return false;
                }
                let q = pts[j];
                let s1 = cross(a, b, q) * orient;
                let s2 = cross(b, c, q) * orient;
                let s3 = cross(c, a, q) * orient;
                s1 > 0.0 && s2 > 0.0 && s3 > 0.0
            });
            if inside {
                continue;
            }
            out.push([ia, ib, ic]);
            idx.remove(k);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    for k in 1..idx.len().saturating_sub(1) {
        out.push([idx[0], idx[k], idx[k + 1]]);
    }
    out
}

/// 序列图参与者的小图形：actor（小人）、boundary、control、entity。
fn figure(out: &mut Vec<Shape>, r: Rect, kind: ShapeKind, scale: f32, pal: &DiagramPalette) {
    let stroke = Stroke::new(1.3 * scale.max(0.6), pal.node_stroke);
    let c = r.center();
    let s = r.width().min(r.height());
    match kind {
        ShapeKind::Actor => {
            let head = s * 0.16;
            let top = r.top() + s * 0.05;
            let head_c = pos2(c.x, top + head);
            out.push(Shape::circle_filled(head_c, head, pal.node_fill));
            out.push(Shape::circle_stroke(head_c, head, stroke));
            let neck = top + 2.0 * head;
            let hip = neck + s * 0.36;
            out.push(Shape::line_segment(
                [pos2(c.x, neck), pos2(c.x, hip)],
                stroke,
            ));
            let arm_y = neck + s * 0.12;
            out.push(Shape::line_segment(
                [pos2(c.x - s * 0.26, arm_y), pos2(c.x + s * 0.26, arm_y)],
                stroke,
            ));
            let foot = (hip + s * 0.3).min(r.bottom());
            out.push(Shape::line_segment(
                [pos2(c.x, hip), pos2(c.x - s * 0.22, foot)],
                stroke,
            ));
            out.push(Shape::line_segment(
                [pos2(c.x, hip), pos2(c.x + s * 0.22, foot)],
                stroke,
            ));
        }
        _ => {
            let rad = s * 0.32;
            let cc = pos2(
                c.x + if kind == ShapeKind::Boundary {
                    s * 0.1
                } else {
                    0.0
                },
                c.y,
            );
            out.push(Shape::circle_filled(cc, rad, pal.node_fill));
            out.push(Shape::circle_stroke(cc, rad, stroke));
            match kind {
                ShapeKind::Boundary => {
                    let x = cc.x - rad - s * 0.18;
                    out.push(Shape::line_segment(
                        [pos2(x, c.y - rad), pos2(x, c.y + rad)],
                        stroke,
                    ));
                    out.push(Shape::line_segment(
                        [pos2(x, c.y), pos2(cc.x - rad, c.y)],
                        stroke,
                    ));
                }
                ShapeKind::Control => {
                    let tip = pos2(cc.x + s * 0.06, cc.y - rad);
                    out.push(Shape::line_segment(
                        [tip, pos2(tip.x - s * 0.12, tip.y - s * 0.08)],
                        stroke,
                    ));
                    out.push(Shape::line_segment(
                        [tip, pos2(tip.x - s * 0.12, tip.y + s * 0.08)],
                        stroke,
                    ));
                }
                _ => {
                    let y = cc.y + rad + s * 0.08;
                    out.push(Shape::line_segment(
                        [pos2(cc.x - rad, y), pos2(cc.x + rad, y)],
                        stroke,
                    ));
                }
            }
        }
    }
}

/// 正交折线的拐角画成小圆角。
pub(crate) fn round_corners(pts: &[Pos2], radius: f32) -> Vec<Pos2> {
    if pts.len() < 3 || radius <= 0.0 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    for i in 1..pts.len() - 1 {
        let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
        let (d1, d2) = ((b - a).length(), (c - b).length());
        let r = radius.min(d1 / 2.0).min(d2 / 2.0);
        if r < 0.5 {
            out.push(b);
            continue;
        }
        let p1 = b + (a - b).normalized() * r;
        let p2 = b + (c - b).normalized() * r;
        // 二次贝塞尔近似圆弧。
        for k in 0..=6 {
            let t = k as f32 / 6.0;
            let q = p1.to_vec2() * (1.0 - t) * (1.0 - t)
                + b.to_vec2() * 2.0 * t * (1.0 - t)
                + p2.to_vec2() * t * t;
            out.push(q.to_pos2());
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}

#[allow(clippy::too_many_arguments)]
fn path_prim(
    out: &mut Vec<Shape>,
    mut pts: Vec<Pos2>,
    stroke: &g::Stroke,
    start: Marker,
    end: Marker,
    role: Role,
    scale: f32,
    pal: &DiagramPalette,
) {
    let base = match role {
        Role::Lifeline(_) => pal.lifeline,
        Role::Message(_) => pal.message,
        Role::Fragment(_) => pal.fragment,
        _ => pal.edge,
    };
    let color = stroke.color.map(rgb).unwrap_or(base);
    let default_width = match (stroke.kind, role) {
        (LineKind::Thick, _) => 2.6,
        (_, Role::Lifeline(_)) => 1.0,
        _ => 1.3,
    };
    let width = stroke.width.unwrap_or(default_width) * scale.max(0.6);
    let line = Stroke::new(width, color);
    let arrow = (7.0 + width * 1.2) * scale.max(0.7);
    // 箭头尖在端点上：线收短到箭头底边，免得线头从尖上冒出来。
    let mut heads = Vec::new();
    for (marker, at_end) in [(end, true), (start, false)] {
        if marker == Marker::None {
            continue;
        }
        let n = pts.len();
        let (tip, prev) = if at_end {
            (pts[n - 1], pts[n - 2])
        } else {
            (pts[0], pts[1])
        };
        let dir = (tip - prev).normalized();
        if !dir.is_finite() || dir == egui::Vec2::ZERO {
            continue;
        }
        let back = match marker {
            Marker::Arrow => arrow * 0.85,
            Marker::Circle => arrow * 0.7,
            Marker::Cross | Marker::OpenArrow | Marker::None => 0.0,
        };
        let seg = (tip - prev).length();
        let cut = back.min(seg * 0.9);
        let moved = tip - dir * cut;
        if at_end {
            pts[n - 1] = moved;
        } else {
            pts[0] = moved;
        }
        heads.push((marker, tip, dir));
    }
    let routed = if matches!(role, Role::Edge(_)) {
        round_corners(&pts, 6.0 * scale)
    } else {
        pts
    };
    match stroke.kind {
        LineKind::Dotted => out.extend(Shape::dashed_line(
            &routed,
            line,
            if matches!(role, Role::Edge(_)) {
                3.0
            } else {
                4.0
            } * scale.max(0.6),
            3.0 * scale.max(0.6),
        )),
        _ => out.push(Shape::line(routed, line)),
    }
    for (marker, tip, dir) in heads {
        marker_shape(out, marker, tip, dir, arrow, line);
    }
}

fn marker_shape(
    out: &mut Vec<Shape>,
    marker: Marker,
    tip: Pos2,
    dir: egui::Vec2,
    size: f32,
    line: Stroke,
) {
    let normal = vec2(-dir.y, dir.x);
    match marker {
        Marker::Arrow => {
            let base = tip - dir * size;
            out.push(Shape::convex_polygon(
                vec![
                    tip,
                    base + normal * size * 0.42,
                    base - normal * size * 0.42,
                ],
                line.color,
                Stroke::NONE,
            ));
        }
        Marker::OpenArrow => {
            let base = tip - dir * size;
            out.push(Shape::line(
                vec![
                    base + normal * size * 0.42,
                    tip,
                    base - normal * size * 0.42,
                ],
                line,
            ));
        }
        Marker::Cross => {
            let c = tip - dir * size * 0.45;
            let k = size * 0.38;
            let a = (dir + normal) * k * std::f32::consts::FRAC_1_SQRT_2;
            let b = (dir - normal) * k * std::f32::consts::FRAC_1_SQRT_2;
            out.push(Shape::line_segment([c - a, c + a], line));
            out.push(Shape::line_segment([c - b, c + b], line));
        }
        Marker::Circle => {
            let r = size * 0.35;
            out.push(Shape::circle_filled(tip - dir * r, r, line.color));
        }
        Marker::None => {}
    }
}

struct TextFonts {
    body: FontFamily,
    strong: FontFamily,
}

struct TextArgs<'a> {
    rect: Rect,
    label: &'a Label,
    align: Align,
    font: g::Font,
    color: Color32,
    back: Option<Color32>,
    scale: f32,
}

fn text_prim(out: &mut Vec<Shape>, painter: &Painter, fonts: &TextFonts, a: TextArgs<'_>) {
    let size = font_px(a.font.size) * a.scale;
    if size < 1.0 || a.label.lines.is_empty() {
        return;
    }
    let line_h = PixelMetrics::new(FONT_PX).line_height(a.font) as f32 * a.scale;
    let galleys: Vec<Arc<egui::Galley>> = a
        .label
        .lines
        .iter()
        .map(|line| {
            let mut job = LayoutJob::default();
            for span in line {
                let bold = a.font.bold || span.bold;
                let family = if bold {
                    fonts.strong.clone()
                } else {
                    fonts.body.clone()
                };
                job.append(
                    &span.text,
                    0.0,
                    egui::TextFormat {
                        font_id: FontId::new(size, family),
                        color: a.color,
                        italics: span.italic,
                        background: if span.code {
                            a.color.gamma_multiply(0.12)
                        } else {
                            Color32::TRANSPARENT
                        },
                        ..Default::default()
                    },
                );
            }
            job.wrap.max_width = f32::INFINITY;
            painter.layout_job(job)
        })
        .collect();
    let total = line_h * galleys.len() as f32;
    let top = a.rect.center().y - total / 2.0;
    let mut placed = Vec::with_capacity(galleys.len());
    let mut bounds = Rect::NOTHING;
    for (i, galley) in galleys.into_iter().enumerate() {
        let gs = galley.size();
        let x = match a.align {
            Align::Left => a.rect.left(),
            Align::Center => a.rect.center().x - gs.x / 2.0,
            Align::Right => a.rect.right() - gs.x,
        };
        let y = top + i as f32 * line_h + (line_h - gs.y) / 2.0;
        let pos = pos2(x, y);
        bounds = bounds.union(Rect::from_min_size(pos, gs));
        placed.push((pos, galley));
    }
    if let Some(back) = a.back
        && bounds.is_positive()
    {
        out.push(Shape::rect_filled(
            bounds.expand2(vec2(4.0, 1.5) * a.scale),
            egui::CornerRadius::same((3.0 * a.scale).round() as u8),
            back,
        ));
    }
    for (pos, galley) in placed {
        out.push(Shape::galley(pos, galley, a.color));
    }
}

#[cfg(test)]
#[path = "diagram_test.rs"]
mod tests;
