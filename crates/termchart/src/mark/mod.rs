//! Mark：把通道值变成几何（G2 `src/mark`），并把图元光栅化（G2 `src/shape` 的终端版）。

mod annot;
mod basic;
mod cloud;
mod component;
mod field;
mod gauge;
mod more;
pub(crate) mod special;
pub mod svgpath;

pub(crate) use basic::wrap_text;
pub use basic::{Area, Interval, Line, LineXY, Point, PointPositions, Rect, Text, cell_edge};
pub(crate) use cloud::attach_image_masks;
pub use component::is_component;
mod hierarchy;
mod relation;

pub use field::{heatmap_gradient, heatmap_gradient_at};
pub use hierarchy::{Pack, PackCircle, Partition, Sunburst, TreeMark, Treemap};
pub use more::{Boxplot, Cell, Link, Polygon, Vector};
pub use relation::{Chord, ForceGraph, Sankey, ribbon_polygon};

use crate::canvas::{Canvas, Paint, Resolution};
use crate::color::Rgb;
use crate::coord::{CoordKind, Coordinate};
use crate::data::Value;
use crate::model::{Element, Geom, MarkState};
use crate::opts::Opt;
use crate::raster::Style;
use crate::scale::{Kind, Scale};
use crate::theme::Theme;
use std::collections::HashMap;
use std::sync::Arc;

/// 通道声明（G2 `Mark.props.channels`）。
#[derive(Debug, Clone)]
pub struct ChannelDesc {
    /// 名字。
    pub name: &'static str,
    /// 默认比例尺类型。
    pub scale: Option<Kind>,
    /// 必需。
    pub required: bool,
    /// 独立：同前缀的通道不合并（例如 position1、position2）。
    pub independent: bool,
}

impl ChannelDesc {
    /// 普通通道。
    pub const fn new(name: &'static str) -> Self {
        ChannelDesc {
            name,
            scale: None,
            required: false,
            independent: false,
        }
    }

    /// 指定比例尺类型。
    pub const fn scale(mut self, kind: Kind) -> Self {
        self.scale = Some(kind);
        self
    }

    /// 必需。
    pub const fn required(mut self) -> Self {
        self.required = true;
        self
    }

    /// 独立（同前缀的通道各自一个比例尺）。
    pub const fn independent(mut self) -> Self {
        self.independent = true;
        self
    }
}

/// tooltip 的默认形式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TooltipMode {
    /// 标题为 x，项为 y（柱、线、面积）。
    OneD,
    /// 项为 x、y（散点）。
    TwoD,
    /// 不显示。
    None,
}

/// mark 的静态属性。
#[derive(Debug, Clone)]
pub struct MarkProps {
    /// 通道。
    pub channels: Vec<ChannelDesc>,
    /// 推断前变换（G2 `preInference`）。
    pub pre: Vec<&'static str>,
    /// 推断后变换（G2 `postInference`）。
    pub post: Vec<&'static str>,
    /// 默认形状。
    pub default_shape: &'static str,
    /// tooltip 形式。
    pub tooltip: TooltipMode,
    /// 数据标签默认位置。
    pub label_position: &'static str,
}

/// 计算几何时可用的上下文。
pub struct GeomCtx<'a> {
    /// mark 状态。
    pub state: &'a MarkState,
    /// 每个通道映射后的数值（长度 = 数据行数，不在 index 中的行为 NaN）。
    pub values: &'a HashMap<Arc<str>, Vec<f64>>,
    /// 每个通道的比例尺。
    pub scales: &'a HashMap<Arc<str>, &'a Scale>,
    /// 坐标系。
    pub coord: &'a Coordinate,
    /// 坐标系类型。
    pub kind: CoordKind,
    /// 像素后端（eguichart）：坐标系单位是 px、不做整格对齐；终端后端为 `false`。
    pub pixel: bool,
    /// 像素后端：每个坐标系单位对应的物理像素数（egui 的 ppp；终端与默认为 1）。
    /// 折线 / 面积的 M4 降采样按物理像素列分桶（1 物理像素宽的桶上 M4 光栅化无误差）。
    pub pixel_ratio: f64,
}

impl GeomCtx<'_> {
    /// 像素后端 M4 降采样的列数：物理像素列 = 坐标宽 × [`GeomCtx::pixel_ratio`]。
    pub fn pixel_columns(&self) -> usize {
        let ratio = if self.pixel_ratio.is_finite() && self.pixel_ratio > 0.0 {
            self.pixel_ratio
        } else {
            1.0
        };
        ((self.coord.width.max(1.0) * ratio) as usize).max(1)
    }

    /// 通道映射值。
    pub fn v(&self, name: &str) -> Option<&[f64]> {
        self.values.get(name).map(Vec::as_slice)
    }

    /// 通道比例尺。
    pub fn scale(&self, name: &str) -> Option<&Scale> {
        self.scales.get(name).copied()
    }

    /// 带比例尺的带宽（非带比例尺为 0）。
    pub fn bandwidth(&self, name: &str) -> f64 {
        self.scale(name).map_or(0.0, Scale::bandwidth)
    }

    /// 起点在 `pos` 的带的带宽（带宽按权重分配的 flex 带比例尺各不相同）。
    pub fn bandwidth_at(&self, name: &str, pos: f64) -> f64 {
        self.scale(name).map_or(0.0, |s| {
            if s.flex_bands().is_some() {
                s.bandwidth_at(pos)
            } else {
                s.bandwidth()
            }
        })
    }

    /// 按 series（没有则 color）分组，保持首次出现顺序。
    pub fn series_groups(&self) -> Vec<Vec<u32>> {
        let state = self.state;
        // `style.gradient`（G2 MaybeGradient）：颜色只给点着色，不分系列。
        let gradient = !matches!(
            state.opts.at("style.gradient"),
            Opt::Null | Opt::Bool(false)
        );
        let key_channel = state
            .channel("series")
            .or_else(|| (!gradient).then(|| state.channel("color")).flatten());
        let Some(channel) = key_channel else {
            return if state.index.is_empty() {
                Vec::new()
            } else {
                vec![state.index.clone()]
            };
        };
        let mut order: Vec<Arc<str>> = Vec::new();
        let mut groups: HashMap<Arc<str>, Vec<u32>> = HashMap::new();
        for &row in &state.index {
            let key = channel.column.get(row as usize).to_key();
            groups
                .entry(key.clone())
                .or_insert_with(|| {
                    order.push(key);
                    Vec::new()
                })
                .push(row);
        }
        order
            .into_iter()
            .filter_map(|k| groups.remove(&k))
            .collect()
    }

    /// 读取 mark 的 style 选项。
    pub fn style(&self, key: &str) -> &Opt {
        self.state.opts.at("style").get(key)
    }
}

/// 交互状态对颜色的调整（非激活淡出、悬停提亮），按顺序向目标色插值。
/// 纹理（渐变、图案）的每种颜色都按它变换。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tint {
    steps: [(Rgb, f64); 2],
    len: u8,
    /// 半透明颜色压暗成不透明（背景未知时的图案底色）。
    pub flatten: bool,
}

impl Tint {
    /// 追加一步：向 `target` 插值 `t`。
    pub fn push(&mut self, target: Rgb, t: f64) {
        if usize::from(self.len) < self.steps.len() {
            self.steps[usize::from(self.len)] = (target, t);
            self.len += 1;
        }
    }

    /// 变换一种颜色。
    pub fn apply(&self, mut color: Rgb) -> Rgb {
        for &(target, t) in &self.steps[..usize::from(self.len)] {
            color = color.lerp(target, t);
        }
        color
    }
}

/// 光栅化上下文。
pub struct DrawCtx<'a> {
    /// 子像素画布（覆盖整个画布）。
    pub canvas: &'a mut Canvas,
    /// 延后写入画布的字形（在子像素合成之后）。
    pub glyphs: &'a mut Vec<(i32, i32, char, Style, u32)>,
    /// 坐标系。
    pub coord: &'a Coordinate,
    /// 坐标系类型。
    pub kind: CoordKind,
    /// 主题。
    pub theme: &'a Theme,
    /// 字形、文字用的图元颜色（已应用状态与透明度）。
    pub color: Rgb,
    /// 子像素画布用的颜色（已应用状态，未混合透明度：合成时与下层颜色混合）。
    pub fill: Rgb,
    /// 图元不透明度（0..=1）。
    pub opacity: f64,
    /// 额外属性。
    pub attrs: u8,
    /// 优先级。
    pub priority: u16,
    /// mark 选项。
    pub opts: &'a Opt,
    /// 交互状态的颜色调整（纹理用）。
    pub tint: Tint,
    /// 图片（image mark）。
    pub images: Option<&'a crate::image::ImageStore>,
    /// 本次绘制产生的图片放置（适配器用图片协议画原图）。
    pub placements: &'a mut Vec<crate::image::ImagePlacement>,
    /// 合成之后的格级效果（放大文字、竖排文字）。
    pub effects: &'a mut crate::shape::Effects,
    /// 视图的文字区（格，x, y, w, h，见 [`crate::model::ViewPlan::text_area`]）：
    /// 锚点在区内的 text mark 收进这里，不压住坐标轴标签。
    pub text_area: (i32, i32, i32, i32),
    /// 当前图元逐行求值的 style 覆盖值（[`Element::style`]），优先于 `opts.style`。
    pub row_style: Option<&'a Opt>,
}

impl DrawCtx<'_> {
    /// 自定义图形的绘制目标（G 图形树，见 [`crate::shape`]）。
    pub fn painter(&mut self, element: &Element) -> crate::shape::Painter<'_> {
        crate::shape::Painter {
            canvas: self.canvas,
            glyphs: self.glyphs,
            effects: self.effects,
            theme: self.theme,
            priority: self.priority,
            element: element.id,
            opacity: self.opacity,
            tint: self.tint,
            color: self.fill,
            images: self.images,
        }
    }

    /// 画一棵 G 图形树：JSON 写的树坐标相对 `anchor`（格），闭包返回的树是画布 px（`from_fn`）。
    pub fn draw_tree(&mut self, element: &Element, tree: &Opt, anchor: (f64, f64), from_fn: bool) {
        let frame = crate::shape::PxFrame::screen(self.coord.aspect);
        let m = if from_fn {
            crate::shape::Affine::default()
        } else {
            let (ax, ay) = frame.unmap(anchor);
            crate::shape::Affine::translate(ax, ay)
        };
        self.painter(element).draw(tree, frame, m);
    }

    /// 自定义图形闭包的参数：坐标换算成画布 px（横 8px 一格，纵 `8 / 宽高比` px 一行）。
    pub fn shape_args(&self, part: &'static str, element: &Element) -> crate::shape::ShapeArgs {
        let frame = crate::shape::PxFrame::screen(self.coord.aspect);
        let px = |p: (f64, f64)| frame.unmap(p);
        let ((cx, cy), r) = self.coord.center();
        let points: Vec<(f64, f64)> = element
            .norm
            .iter()
            .map(|&p| px(self.coord.map(p)))
            .collect();
        let (x, y) = if points.is_empty() {
            px((
                (element.bbox.0 + element.bbox.2) / 2.0,
                (element.bbox.1 + element.bbox.3) / 2.0,
            ))
        } else {
            let n = points.len() as f64;
            (
                points.iter().map(|p| p.0).sum::<f64>() / n,
                points.iter().map(|p| p.1).sum::<f64>() / n,
            )
        };
        let (bx0, by0) = px((element.bbox.0, element.bbox.1));
        let (bx1, by1) = px((element.bbox.2, element.bbox.3));
        crate::shape::ShapeArgs {
            part,
            x,
            y,
            points,
            center: px((cx, cy)),
            radius: r / frame.scale.0,
            index: element.index as usize,
            color: self.fill,
            bounds: (bx0, by0, bx1 - bx0, by1 - by0),
            cell_px: (1.0 / frame.scale.0, 1.0 / frame.scale.1),
            style: self.opts.get("style").clone(),
            ..Default::default()
        }
    }

    /// 设置图元颜料；图元有纹理（渐变、图案）时按位置着色。
    pub fn paint(&mut self, element: &Element) {
        let base = Paint::opaque(self.fill, self.priority, element.id).with_opacity(self.opacity);
        // 图片图案（`p(a)url`）在这里取到图片；还没提供时按普通颜色画。
        let texture = element
            .texture
            .as_ref()
            .and_then(|t| crate::texture::Texture::with_images(t, self.images));
        match &texture {
            Some(texture) => {
                // 半透明且背景未知时，一格里的两种颜色分别用"弱化前景"和"半亮度背景"近似，
                // 亮度不一样，渐变会出横纹：按格采样，整格一种颜色。
                let translucent = self.opacity < 0.999 || texture.translucent();
                let per_cell = texture.per_cell(self.canvas.resolution())
                    || (translucent && self.theme.background.is_none() && !texture.is_pattern());
                let mut tint = self.tint;
                // 背景未知时，图案的半透明底色在整格底色（半亮度近似）和整格点阵（弱化前景）两种
                // 合成里亮度不同，整块图案明暗不一：直接按深色背景压暗成不透明色。
                tint.flatten = texture.is_pattern() && self.theme.background.is_none();
                let shade = texture_shader(texture, element.bbox, tint, self.canvas.sub());
                let base = Paint {
                    pattern: texture.is_pattern(),
                    ..base
                };
                self.canvas.set_shader(base, shade, per_cell);
            }
            None => self.canvas.set_paint(base),
        }
    }

    /// 写一个字形（合成后）。
    pub fn glyph(&mut self, x: i32, y: i32, ch: char, element: &Element) {
        // 正好落在绘图区右边 / 下边界上的点（定义域最大值、y 最小值）属于最后一格，
        // 否则 floor 之后会落到绘图区外（坐标轴那一行）被裁掉。
        let (right, bottom) = (
            (self.coord.x + self.coord.width).round() as i32,
            (self.coord.y + self.coord.height).round() as i32,
        );
        let x = if x == right && self.coord.width >= 1.0 {
            x - 1
        } else {
            x
        };
        let y = if y == bottom && self.coord.height >= 1.0 {
            y - 1
        } else {
            y
        };
        // 与子像素图形一样裁剪到绘图区（`clip: false` 关闭）：视口（slider、缩放）之外的点不画到坐标轴上。
        let left = self.coord.x.floor() as i32;
        let top = self.coord.y.floor() as i32;
        if self.opts.get("clip").bool() != Some(false)
            && !self.kind.polar
            && (x < left || x >= right || y < top || y >= bottom)
        {
            return;
        }
        let style = Style {
            fg: Some(self.color),
            bg: None,
            attrs: self.attrs,
        };
        self.glyphs.push((x, y, ch, style, element.id));
    }

    /// 写文字（合成后）。
    pub fn text(&mut self, x: i32, y: i32, text: &str, style: Style, element: &Element) {
        let mut cx = x;
        for ch in text.chars() {
            let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as i32;
            if w == 0 {
                continue;
            }
            self.glyphs.push((cx, y, ch, style, element.id));
            cx += w;
        }
    }

    /// 写渐变 / 图案着色的文字：每个字按它在 `bbox`（文字块，格坐标）里的位置取色。
    pub fn text_textured(
        &mut self,
        (x, y): (i32, i32),
        text: &str,
        style: Style,
        element: &Element,
        texture: &Arc<crate::texture::Texture>,
        bbox: (f64, f64, f64, f64),
    ) {
        let shade = texture_shader(texture, bbox, self.tint, (1, 1));
        let mut cx = x;
        for ch in text.chars() {
            let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as i32;
            if w == 0 {
                continue;
            }
            let fg = shade(f64::from(cx) + f64::from(w) / 2.0, f64::from(y) + 0.5)
                .map_or(style.fg.unwrap_or(self.color), |(c, a, _)| {
                    self.theme.apply_opacity(c, a * self.opacity).0
                });
            self.glyphs.push((
                cx,
                y,
                ch,
                Style {
                    fg: Some(fg),
                    ..style
                },
                element.id,
            ));
            cx += w;
        }
    }

    /// 当前图元的 style 选项：逐行求值的覆盖值优先，其次 mark 的 `style`。
    /// 例：`style: {dy: {expr: "d.dy"}}`，这一行 `dy = -14` -> `style("dy")` 为 `-14`。
    pub fn style(&self, key: &str) -> &Opt {
        match self.row_style.map(|s| s.get(key)) {
            Some(v) if !v.is_null() => v,
            _ => self.opts.at("style").get(key),
        }
    }

    /// 当前图元完整的 style（mark 的 `style` 合并逐行求值的覆盖值），给整体读取 style 的绘制用。
    /// 例：`{size: 8, fill: {expr: "d.c"}}`，这一行 `c = "red"` -> `{size: 8, fill: "red"}`。
    pub fn style_all(&self) -> Opt {
        let mut style = self.opts.get("style").clone();
        if let Some(row) = self.row_style {
            style.merge(row);
        }
        style
    }
}

/// 区域图元（多边形、矩形）的 `style.stroke` 在终端里怎么画。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outline {
    /// 没有描边（没写、线宽 0、与填充同色）。
    None,
    /// G2 示例按白色页面写的白色 / 与背景同色描边：视觉上是相邻图元之间的缝。深色终端上画成
    /// 白线是一张网，所以留缝（图形向内收一点）。
    Gap,
    /// 有颜色的描边：画一圈轮廓。
    Line(crate::canvas::Paint),
}

/// 看 `style.stroke` / `lineWidth` / `strokeOpacity` 决定区域图元的描边（见 [`Outline`]）。
pub fn area_outline(ctx: &DrawCtx<'_>, element: &Element) -> Outline {
    let Some(stroke) = ctx.style("stroke").str().and_then(Rgb::parse) else {
        return Outline::None;
    };
    if stroke == ctx.fill || ctx.style("lineWidth").num() == Some(0.0) {
        return Outline::None;
    }
    let page = match ctx.theme.background {
        Some(bg) => stroke.distance2(bg) < 24 * 24 || stroke.luminance() > 0.85,
        None => stroke.luminance() > 0.85,
    };
    if page {
        return Outline::Gap;
    }
    let opacity = ctx
        .style("strokeOpacity")
        .num()
        .or_else(|| ctx.style("opacity").num())
        .unwrap_or(1.0);
    Outline::Line(Paint::opaque(stroke, ctx.priority, element.id).with_opacity(opacity))
}

/// 多边形每个顶点朝重心收 `px` 个子像素（`sub` 是每格子像素数）。图形不到 4 个子像素宽 / 高时
/// 不收（收完就没了）。
pub fn shrink_polygon(poly: &[(f64, f64)], sub: (u32, u32), px: f64) -> Vec<(f64, f64)> {
    let (sx, sy) = (f64::from(sub.0), f64::from(sub.1));
    if poly.len() < 3 {
        return poly.to_vec();
    }
    let n = poly.len() as f64;
    let (cx, cy) = (
        poly.iter().map(|p| p.0).sum::<f64>() / n * sx,
        poly.iter().map(|p| p.1).sum::<f64>() / n * sy,
    );
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for p in poly {
        x0 = x0.min(p.0 * sx);
        x1 = x1.max(p.0 * sx);
        y0 = y0.min(p.1 * sy);
        y1 = y1.max(p.1 * sy);
    }
    if x1 - x0 < 4.0 || y1 - y0 < 4.0 {
        return poly.to_vec();
    }
    poly.iter()
        .map(|&(x, y)| {
            let (px_, py_) = (x * sx, y * sy);
            let (dx, dy) = (cx - px_, cy - py_);
            let d = dx.hypot(dy);
            if d < 1e-9 {
                return (x, y);
            }
            let k = px.min(d);
            ((px_ + dx / d * k) / sx, (py_ + dy / d * k) / sy)
        })
        .collect()
}

/// 纹理着色函数：格坐标 → 颜色。`bbox` 为图元包围盒（格），`sub` 为每格子像素数。
pub fn texture_shader(
    texture: &Arc<crate::texture::Texture>,
    bbox: (f64, f64, f64, f64),
    tint: Tint,
    sub: (u32, u32),
) -> crate::canvas::ShadeFn {
    use crate::texture::CELL_PX;
    let texture = texture.clone();
    let px = |x: f64, y: f64| (x * CELL_PX.0, y * CELL_PX.1);
    let (a, b) = (px(bbox.0, bbox.1), px(bbox.2, bbox.3));
    let bbox = (a.0, a.1, b.0, b.1);
    let pixel = (
        CELL_PX.0 / f64::from(sub.0.max(1)),
        CELL_PX.1 / f64::from(sub.1.max(1)),
    );
    Arc::new(move |x, y| {
        let (x, y) = px(x, y);
        let s = texture.sample(x, y, bbox, pixel)?;
        let color = tint.apply(s.color);
        if tint.flatten && !s.foreground && s.alpha < 1.0 {
            return Some((color.lerp(Rgb(0, 0, 0), (1.0 - s.alpha) * 0.75), 1.0, false));
        }
        Some((color, s.alpha, s.foreground))
    })
}

/// Mark 接口。
pub trait Mark: Send + Sync {
    /// 静态属性。
    fn props(&self) -> MarkProps;

    /// 复合 mark：展开成多个子 mark（G2 composite mark）。返回空表示不是复合 mark。
    fn expand(&self, _mark: &Opt) -> Vec<Opt> {
        Vec::new()
    }

    /// 计算几何（归一化坐标）。
    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>);

    /// 默认分辨率。
    fn resolution(&self, kind: CoordKind, shape: &str) -> Resolution;

    /// 按 mark 选项（`style` 等）选分辨率；默认同 [`Mark::resolution`]。
    fn resolution_with(&self, kind: CoordKind, shape: &str, _opts: &Opt) -> Resolution {
        self.resolution(kind, shape)
    }

    /// 按整个 mark 的几何（已映射的图元）调整终端绘制：改选分辨率（`fixed` 为真时分辨率由
    /// spec 指定，不改）、调整子像素画不出的细节。同一 mark 的图元用同一种分辨率，否则相邻图元
    /// 分在两张画布里合成会出缝。
    fn fit(&self, _elements: &mut [Element], _coord: &Coordinate, _kind: CoordKind, _fixed: bool) {}

    /// 光栅化一个图元。
    fn draw(&self, element: &Element, ctx: &mut DrawCtx<'_>);
}

/// 闭包定义的复合 mark（[`Registry::register_composite`]）。
struct CompositeFn(Box<dyn Fn(&Opt) -> Vec<Opt> + Send + Sync>);

impl Mark for CompositeFn {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: Vec::new(),
            pre: Vec::new(),
            post: Vec::new(),
            default_shape: "rect",
            tooltip: TooltipMode::None,
            label_position: "inside",
        }
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        // G2 `useLibrary`：函数收到的选项不含 `type`。
        let mut options = mark.clone();
        if options.as_obj().is_some() {
            options.obj_mut().remove("type");
        }
        (self.0)(&options)
    }

    fn geometry(&self, _ctx: &GeomCtx<'_>, _out: &mut Vec<Geom>) {}

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Quadrant
    }

    fn draw(&self, _element: &Element, _ctx: &mut DrawCtx<'_>) {}
}

/// 注册表：按名字查找 mark。
#[derive(Clone)]
pub struct Registry {
    marks: HashMap<Arc<str>, Arc<dyn Mark>>,
}

impl Default for Registry {
    fn default() -> Self {
        let mut r = Registry {
            marks: HashMap::new(),
        };
        r.register("interval", Interval);
        r.register("line", Line);
        r.register("area", Area);
        r.register("point", Point);
        r.register("text", Text);
        r.register("lineX", LineXY { vertical: true });
        r.register("lineY", LineXY { vertical: false });
        r.register(
            "rect",
            Rect {
                kind: basic::RectKind::Rect,
            },
        );
        r.register(
            "range",
            Rect {
                kind: basic::RectKind::Range,
            },
        );
        r.register(
            "rangeX",
            Rect {
                kind: basic::RectKind::RangeX,
            },
        );
        r.register(
            "rangeY",
            Rect {
                kind: basic::RectKind::RangeY,
            },
        );
        r.register("cell", Cell);
        r.register("link", Link);
        r.register("vector", Vector);
        r.register("polygon", Polygon);
        r.register("box", Boxplot { composite: false });
        r.register("boxplot", Boxplot { composite: true });
        more::register_composites(&mut r);
        component::register(&mut r);
        special::register(&mut r);
        // 层级与关系布局（复合 mark）。
        r.register("treemap", Treemap);
        r.register("pack", Pack);
        r.register("packCircle", PackCircle);
        r.register("partition", Partition);
        r.register("sunburst", Sunburst);
        r.register("tree", TreeMark);
        r.register("sankey", Sankey);
        r.register("chord", Chord);
        r.register("forceGraph", ForceGraph);
        crate::geo::register(&mut r);
        crate::three::register(&mut r);
        r
    }
}

impl Registry {
    /// 注册（覆盖同名）。
    pub fn register(&mut self, name: &str, mark: impl Mark + 'static) {
        self.marks.insert(Arc::from(name), Arc::new(mark));
    }

    /// 查找。
    pub fn get(&self, name: &str) -> Option<Arc<dyn Mark>> {
        self.marks.get(name).cloned()
    }

    /// 是否是 mark。
    pub fn has(&self, name: &str) -> bool {
        self.marks.contains_key(name)
    }

    /// 注册高阶 mark（G2 HOM：`type` 写成返回 spec 的函数）：`f` 收到这个 mark 的选项（不含 `type`），返回展开后的
    /// 一个或多个 mark（它们的 `type` 可以又是高阶 mark）。子 mark 没写 `data` 时继承它的数据。
    pub fn register_composite(
        &mut self,
        name: &str,
        f: impl Fn(&Opt) -> Vec<Opt> + Send + Sync + 'static,
    ) {
        self.register(name, CompositeFn(Box::new(f)));
    }

    /// 全部名字。
    pub fn names(&self) -> Vec<Arc<str>> {
        let mut names: Vec<Arc<str>> = self.marks.keys().cloned().collect();
        names.sort();
        names
    }
}

/// 点形状 → 字形。
pub fn point_glyph(shape: &str) -> char {
    match shape {
        "hollow" | "hollowPoint" | "hollowCircle" | "circle" => '○',
        "square" => '■',
        "hollowSquare" => '□',
        "diamond" => '◆',
        "hollowDiamond" => '◇',
        "triangle" => '▲',
        "hollowTriangle" => '△',
        "triangleDown" => '▼',
        "hollowTriangleDown" => '▽',
        "cross" => '×',
        "plus" => '+',
        "hexagon" => '⬢',
        "hollowHexagon" => '⬡',
        "bowtie" => '⋈',
        "hyphen" => '-',
        "line" | "tick" => '|',
        "dot" => '·',
        _ => '●',
    }
}

/// 按半径（px）挑字形：不足一格的点按大小分三档（G2 size 通道常见的 1–10px 能看出差别），
/// 没有小号字形的形状不变。
pub fn point_glyph_sized(shape: &str, radius_px: f64) -> char {
    let tier = if radius_px < 1.5 {
        0
    } else if radius_px < 2.5 {
        1
    } else {
        2
    };
    let normal = point_glyph(shape);
    match (normal, tier) {
        ('●', 0) => '·',
        ('●', 1) => '•',
        ('○', 0 | 1) => '◦',
        ('■', 0 | 1) => '▪',
        ('□', 0 | 1) => '▫',
        _ => normal,
    }
}

/// 恰好落在绘图区下边界 / 右边界上的点（例如 y 轴最小值、x 轴最大值）往里收一点：
/// 格坐标 `bottom` 向下取整是坐标轴那一行，会被裁掉或被轴线盖住。
pub fn onto_plot(coord: &Coordinate, (x, y): (f64, f64)) -> (f64, f64) {
    const EPS: f64 = 1e-6;
    let (right, bottom) = (coord.x + coord.width, coord.y + coord.height);
    (
        if (x - right).abs() < EPS {
            right - EPS
        } else {
            x
        },
        if (y - bottom).abs() < EPS {
            bottom - EPS
        } else {
            y
        },
    )
}

/// 某格是否在绘图区内（裁剪用）。
pub fn in_plot(coord: &Coordinate, x: f64, y: f64) -> bool {
    x >= coord.x - 1e-6
        && y >= coord.y - 1e-6
        && x <= coord.x + coord.width + 1e-6
        && y <= coord.y + coord.height + 1e-6
}

/// 读取 px 单位的偏移并换算为格（约 8px 一格宽、16px 一行）。
pub fn px_to_cells(o: &Opt, key: &str, per_cell: f64) -> f64 {
    o.get(key).num().map_or(0.0, |v| (v / per_cell).round())
}

/// 值是否为数值空（NaN）。
pub fn defined(v: f64) -> bool {
    !v.is_nan()
}

/// 把值转换为文本（text mark 与标签）。
pub fn value_text(v: &Value) -> String {
    v.to_string()
}
