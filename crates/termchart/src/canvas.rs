//! 子像素画布：图元先画到比格子更细的像素网格上，再按格合成为字形和颜色。
//!
//! 每个像素记录一个"颜料"（颜色、优先级、图元）。合成时每格只能有一个前景色和一个背景色，
//! 冲突按优先级解决，同优先级取像素多的、再取后画的（参考 tui-chart 的优先级规则与
//! chafa 的两色量化）。
//!
//! 半透明颜料（`alpha < 255`）：画在已有像素上时与它混合（"over" 运算，结果记成新颜料）；
//! 合成时再与格子里已有的颜色（下层图元或背景色）混合。什么都不知道时（透明终端背景）
//! 退化为弱化属性（DIM）。

use crate::color::Rgb;
use crate::raster::{Cell, NO_ELEMENT, Raster, Style, attr};
use std::collections::HashMap;

/// 子像素分辨率。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Resolution {
    /// 每格 1 个像素，用背景色填充（热力图、整格色块）。
    Cell,
    /// 每格上下 2 像素，可两色（`▀▄`）。
    HalfBlock,
    /// 每格 2×2，两色（`▘▝▖▗` 等）。
    Quadrant,
    /// 每格 2×3，两色（Unicode 13，需要字体支持）。
    Sextant,
    /// 每格 2×4 点，一个前景色（`⠁`…`⣿`）。
    #[default]
    Braille,
    /// 每格纵向 8 级（`▁`…`█`），柱的端部。
    EighthsV,
    /// 每格横向 8 级（`▏`…`█`），条的端部。
    EighthsH,
}

impl Resolution {
    /// 每格的子像素列数、行数。
    pub fn sub(self) -> (u32, u32) {
        match self {
            Resolution::Cell => (1, 1),
            Resolution::HalfBlock => (1, 2),
            Resolution::Quadrant => (2, 2),
            Resolution::Sextant => (2, 3),
            Resolution::Braille => (2, 4),
            Resolution::EighthsV => (1, 8),
            Resolution::EighthsH => (8, 1),
        }
    }

    /// 由名字解析（spec 里的 `terminal.resolution`）。
    pub fn parse(name: &str) -> Option<Resolution> {
        Some(match name {
            "cell" => Resolution::Cell,
            "halfblock" | "half" => Resolution::HalfBlock,
            "quadrant" => Resolution::Quadrant,
            "sextant" => Resolution::Sextant,
            "braille" => Resolution::Braille,
            "eighths" | "eighthsV" => Resolution::EighthsV,
            "eighthsH" => Resolution::EighthsH,
            _ => return None,
        })
    }
}

/// 一种颜料。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paint {
    /// 颜色。
    pub color: Rgb,
    /// 优先级：越大越在上层。
    pub priority: u16,
    /// 图元 id（命中测试用），没有时为 [`NO_ELEMENT`]。
    pub element: u32,
    /// 不透明度（255 为不透明）。
    pub alpha: u8,
    /// 区域填充（而不是描边）：盖满一格的多色格子里，填充色作背景、描边画成点。
    pub fill: bool,
    /// 图案纹理（盲文格里图案底色总是作背景、图案的点总是作前景，见 [`Canvas::set_shader`]）。
    pub pattern: bool,
}

impl Paint {
    /// 不透明颜料。
    pub fn opaque(color: Rgb, priority: u16, element: u32) -> Paint {
        Paint {
            color,
            priority,
            element,
            alpha: 255,
            fill: false,
            pattern: false,
        }
    }

    /// 由 0..=1 的不透明度生成。
    pub fn with_opacity(mut self, opacity: f64) -> Paint {
        self.alpha = alpha_u8(opacity);
        self
    }
}

/// 0..=1 的不透明度 → 0..=255（NaN 视为不透明）。
pub fn alpha_u8(opacity: f64) -> u8 {
    if opacity.is_nan() {
        255
    } else {
        (opacity.clamp(0.0, 1.0) * 255.0).round() as u8
    }
}

use crate::raster::dim_bg;

/// "over" 合成：`top` 盖在 `bottom` 上（直通 alpha）。
fn over(top: Rgb, ta: u8, bottom: Rgb, ba: u8) -> (Rgb, u8) {
    let (a, b) = (f64::from(ta) / 255.0, f64::from(ba) / 255.0);
    let out = a + b * (1.0 - a);
    if out <= 0.0 {
        return (top, 0);
    }
    let mix = |t: u8, u: u8| {
        ((f64::from(t) * a + f64::from(u) * b * (1.0 - a)) / out)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    (
        Rgb(
            mix(top.0, bottom.0),
            mix(top.1, bottom.1),
            mix(top.2, bottom.2),
        ),
        (out * 255.0).round() as u8,
    )
}

/// 格子里已经能看到的颜色（下层图元或背景），见 [`Cell::visible`]。
pub fn backdrop(cell: &Cell) -> Option<Rgb> {
    cell.visible()
}

/// 着色器：按位置给每个子像素一种颜色（渐变、图案）。参数是采样点的格坐标（浮点），
/// 返回颜色、不透明度（乘到当前颜料上）与是否是前景（图案的点、线：按描边合成，
/// 盖满的盲文格里画成点，图案底色作背景）；`None` 表示该像素不画（图案的空白处）。
pub type ShadeFn = std::sync::Arc<dyn Fn(f64, f64) -> Option<(Rgb, f64, bool)> + Send + Sync>;

/// 当前着色器。
#[derive(Clone)]
struct Shader {
    f: ShadeFn,
    /// 按格采样（每格取格中心一次）而不是逐子像素。
    per_cell: bool,
    /// 基础颜料（优先级、图元、不透明度）。
    base: Paint,
    /// （颜色, 不透明度, 填充）→ 颜料下标 + 1。
    cache: HashMap<(Rgb, u8, bool), u32>,
}

impl std::fmt::Debug for Shader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shader")
            .field("per_cell", &self.per_cell)
            .finish()
    }
}

/// 线段端点都在画布外扩这么多像素以内时直接走 Bresenham（不裁剪，结果与裁剪前逐像素一致）。
const LINE_MARGIN: f64 = 4096.0;

/// Liang–Barsky：把线段裁到矩形 `(x0, y0, x1, y1)` 里，完全在外面时返回 `None`。
fn clip_segment(
    (ax, ay): (f64, f64),
    (bx, by): (f64, f64),
    (x0, y0, x1, y1): (f64, f64, f64, f64),
) -> Option<((f64, f64), (f64, f64))> {
    let (dx, dy) = (bx - ax, by - ay);
    if !(dx.is_finite() && dy.is_finite()) {
        return None;
    }
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [(-dx, ax - x0), (dx, x1 - ax), (-dy, ay - y0), (dy, y1 - ay)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    (t0 <= t1).then_some(((ax + t0 * dx, ay + t0 * dy), (ax + t1 * dx, ay + t1 * dy)))
}

/// 子像素画布，覆盖一块整格矩形。
#[derive(Debug, Clone, Default)]
pub struct Canvas {
    resolution: Resolution,
    cols: u32,
    rows: u32,
    sx: u32,
    sy: u32,
    /// 每像素的颜料下标 + 1，0 表示空。
    pixels: Vec<u32>,
    paints: Vec<Paint>,
    /// 当前颜料（画图元前设置）。
    current: u32,
    /// 当前颜料不透明（快速路径）。
    current_opaque: bool,
    /// 每个颜料最上层的原始颜料（混合产物指向盖上去的那个半透明颜料，原始颜料指向自己）。
    source: Vec<u32>,
    /// （下层，上层）→ 混合产物。
    blends: HashMap<(u32, u32), u32>,
    /// 有半透明颜料。
    translucent: bool,
    /// 着色器（渐变、图案）；设置普通颜料时清除。
    shader: Option<Shader>,
    /// 手绘抖动（rough 渲染器的 `roughness`，子像素）：线段画成抖动的折线，填充区域补一圈抖动的轮廓。
    rough: f64,
    /// 画过的像素范围 `(x0, y0, x1, y1)`（右、下开区间；空时 x0 > x1）：`reset` 只清这块，
    /// 合成只扫这块覆盖的格。
    dirty: (u32, u32, u32, u32),
}

impl Canvas {
    /// 覆盖 `cols × rows` 格。
    pub fn new(resolution: Resolution, cols: u32, rows: u32) -> Canvas {
        let mut canvas = Canvas::default();
        canvas.reset(resolution, cols, rows);
        canvas
    }

    /// 重置，复用内存。
    pub fn reset(&mut self, resolution: Resolution, cols: u32, rows: u32) {
        let (sx, sy) = resolution.sub();
        let len = (cols * sx * rows * sy) as usize;
        let same = self.cols == cols && self.rows == rows && self.sx == sx && self.sy == sy;
        if same && self.pixels.len() == len {
            // 同样大小：只清上次画过的行（复用的画布每组图元前都要重置，整块清零太浪费）。
            let (_, y0, _, y1) = self.dirty;
            if y0 < y1 {
                let w = (cols * sx) as usize;
                self.pixels[y0 as usize * w..y1 as usize * w].fill(0);
            }
        } else {
            self.pixels.clear();
            self.pixels.resize(len, 0);
        }
        self.dirty = (u32::MAX, u32::MAX, 0, 0);
        self.resolution = resolution;
        self.cols = cols;
        self.rows = rows;
        self.sx = sx;
        self.sy = sy;
        self.paints.clear();
        self.current = 0;
        self.current_opaque = true;
        self.source.clear();
        self.blends.clear();
        self.translucent = false;
        self.shader = None;
        self.rough = 0.0;
    }

    /// 手绘抖动幅度（子像素，0 关闭）：rough.js 的 `roughness`。之后画的线段沿法向按确定的噪声
    /// 偏移（同一条线每帧一样），填充的多边形 / 矩形外面补一圈抖动的轮廓。
    pub fn set_rough(&mut self, amplitude: f64) {
        self.rough = amplitude.max(0.0);
    }

    /// 分辨率。
    pub fn resolution(&self) -> Resolution {
        self.resolution
    }

    /// 像素宽、高。
    pub fn pixel_size(&self) -> (u32, u32) {
        (self.cols * self.sx, self.rows * self.sy)
    }

    /// 每格子像素数。
    pub fn sub(&self) -> (u32, u32) {
        (self.sx, self.sy)
    }

    /// 设置后续绘制用的颜料。
    pub fn set_paint(&mut self, paint: Paint) {
        self.shader = None;
        self.push_paint(paint);
    }

    fn push_paint(&mut self, paint: Paint) {
        if paint.alpha == 0 {
            // 完全透明：不画。
            self.current = 0;
            return;
        }
        if self.paints.last() != Some(&paint)
            || self.source.last() != Some(&(self.paints.len() as u32))
        {
            self.paints.push(paint);
            self.source.push(self.paints.len() as u32);
        }
        self.current = self.paints.len() as u32;
        self.current_opaque = paint.alpha == 255;
        self.translucent |= !self.current_opaque;
    }

    /// 后续像素是区域填充还是描边（[`Paint::fill`]）。
    pub fn set_fill(&mut self, fill: bool) {
        if let Some(sh) = &mut self.shader {
            sh.base.fill = fill;
            return;
        }
        if self.current == 0 {
            return;
        }
        let paint = self.paints[self.current as usize - 1];
        if paint.fill != fill {
            self.push_paint(Paint { fill, ..paint });
        }
    }

    /// 设置着色器：后续像素的颜色由 `f` 按位置给出（渐变、图案），优先级、图元、不透明度取 `base`。
    /// `per_cell` 为真时每格只在格中心采样一次（盲文、八分块一格只能有一个前景色）。
    pub fn set_shader(&mut self, base: Paint, f: ShadeFn, per_cell: bool) {
        self.set_paint(base);
        if self.current == 0 {
            return;
        }
        self.shader = Some(Shader {
            f,
            per_cell,
            base,
            cache: HashMap::new(),
        });
    }

    /// 以填充模式画，画完恢复当前颜料。
    fn filling(&mut self, draw: impl FnOnce(&mut Canvas)) {
        let (current, opaque) = (self.current, self.current_opaque);
        let shader_fill = self.shader.as_ref().map(|s| s.base.fill);
        self.set_fill(true);
        draw(self);
        (self.current, self.current_opaque) = (current, opaque);
        if let (Some(sh), Some(fill)) = (&mut self.shader, shader_fill) {
            sh.base.fill = fill;
        }
    }

    /// 着色器在像素 `(x, y)` 给出的颜料（下标 + 1，0 为不画）与是否不透明。
    fn shade(&mut self, x: i64, y: i64) -> (u32, bool) {
        let (sx, sy) = (f64::from(self.sx), f64::from(self.sy));
        let Some(sh) = &self.shader else {
            return (self.current, self.current_opaque);
        };
        let (fx, fy) = if sh.per_cell {
            ((x as f64 / sx).floor() + 0.5, (y as f64 / sy).floor() + 0.5)
        } else {
            ((x as f64 + 0.5) / sx, (y as f64 + 0.5) / sy)
        };
        let Some((color, alpha, foreground)) = (sh.f)(fx, fy) else {
            return (0, true);
        };
        let alpha = alpha_u8(f64::from(sh.base.alpha) / 255.0 * alpha);
        if alpha == 0 {
            return (0, true);
        }
        let fill = sh.base.fill && !foreground;
        if let Some(&id) = sh.cache.get(&(color, alpha, fill)) {
            return (id, alpha == 255);
        }
        let paint = Paint {
            color,
            alpha,
            fill,
            ..sh.base
        };
        self.paints.push(paint);
        self.source.push(self.paints.len() as u32);
        let id = self.paints.len() as u32;
        self.translucent |= alpha < 255;
        if let Some(sh) = &mut self.shader {
            sh.cache.insert((color, alpha, fill), id);
        }
        (id, alpha == 255)
    }

    /// 画一个像素（像素坐标）。
    pub fn plot(&mut self, x: i64, y: i64) {
        let (w, h) = self.pixel_size();
        if self.current == 0 || x < 0 || y < 0 || x >= i64::from(w) || y >= i64::from(h) {
            return;
        }
        let i = y as usize * w as usize + x as usize;
        let (ux, uy) = (x as u32, y as u32);
        let d = &mut self.dirty;
        (d.0, d.1, d.2, d.3) = (d.0.min(ux), d.1.min(uy), d.2.max(ux + 1), d.3.max(uy + 1));
        let (cur, opaque) = if self.shader.is_some() {
            self.shade(x, y)
        } else {
            (self.current, self.current_opaque)
        };
        if cur == 0 {
            return;
        }
        let old = self.pixels[i];
        if old == 0 {
            self.pixels[i] = cur;
            return;
        }
        if old == cur
            || self.paints[old as usize - 1].priority > self.paints[cur as usize - 1].priority
        {
            return;
        }
        if opaque {
            self.pixels[i] = cur;
        } else if self.source[old as usize - 1] != cur {
            // 半透明盖在已有像素上：混合（同一颜料重复画同一像素不再叠加）。
            self.pixels[i] = self.blend(old, cur);
        }
    }

    /// 半透明颜料 `top` 盖在 `under` 上的混合产物（缓存）。
    fn blend(&mut self, under: u32, top: u32) -> u32 {
        if let Some(&p) = self.blends.get(&(under, top)) {
            return p;
        }
        let (u, t) = (
            self.paints[under as usize - 1],
            self.paints[top as usize - 1],
        );
        let (color, alpha) = over(t.color, t.alpha, u.color, u.alpha);
        self.paints.push(Paint { color, alpha, ..t });
        self.source.push(top);
        let id = self.paints.len() as u32;
        self.blends.insert((under, top), id);
        id
    }

    /// 格坐标（浮点）→ 像素坐标。
    pub fn to_pixel(&self, x: f64, y: f64) -> (f64, f64) {
        (x * f64::from(self.sx), y * f64::from(self.sy))
    }

    /// 画线段（格坐标）。
    pub fn line(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let (ax, ay) = self.to_pixel(x0, y0);
        let (bx, by) = self.to_pixel(x1, y1);
        if !(ax.is_finite() && ay.is_finite() && bx.is_finite() && by.is_finite()) {
            return;
        }
        if self.rough > 0.0 {
            self.rough_line((ax, ay), (bx, by));
            return;
        }
        self.line_px(ax, ay, bx, by);
    }

    /// 抖动的线段（像素坐标）：每隔约 6 个子像素一个节点，节点沿法向偏移 ±`rough`（按端点取的确定噪声），
    /// 节点之间直线相连。
    fn rough_line(&mut self, (ax, ay): (f64, f64), (bx, by): (f64, f64)) {
        let len = (bx - ax).hypot(by - ay);
        let n = ((len / 6.0).ceil() as usize).clamp(1, 4096);
        let (nx, ny) = if len > 0.0 {
            (-(by - ay) / len, (bx - ax) / len)
        } else {
            (0.0, 0.0)
        };
        let seed = (ax * 12.9898 + ay * 78.233 + bx * 37.719 + by * 4.581).sin() * 43758.5453;
        let noise = |i: usize| {
            if i == 0 || i == n {
                // 端点也稍微偏一点，但相邻线段共用的端点要接得上：用端点本身的坐标取噪声。
                return 0.0;
            }
            let v = ((seed + i as f64 * 7.13).sin() * 9973.17).fract();
            v * 2.0 - 1.0
        };
        let amp = self.rough;
        let at = |i: usize| {
            let t = i as f64 / n as f64;
            let o = noise(i) * amp;
            (ax + (bx - ax) * t + nx * o, ay + (by - ay) * t + ny * o)
        };
        let mut prev = at(0);
        for i in 1..=n {
            let next = at(i);
            self.line_px(prev.0, prev.1, next.0, next.1);
            prev = next;
        }
    }

    /// 画线段（像素坐标，Bresenham）。端点远在画布外时先按 Liang–Barsky 裁到画布外扩一圈的
    /// 矩形里：spec 里的 `1e300` 不会走上亿步，整数差也不会溢出。
    fn line_px(&mut self, ax: f64, ay: f64, bx: f64, by: f64) {
        let (w, h) = self.pixel_size();
        let (w, h) = (f64::from(w), f64::from(h));
        let inside = |x: f64, y: f64| {
            (-LINE_MARGIN..=w + LINE_MARGIN).contains(&x)
                && (-LINE_MARGIN..=h + LINE_MARGIN).contains(&y)
        };
        let (ax, ay, bx, by) = if inside(ax, ay) && inside(bx, by) {
            (ax, ay, bx, by)
        } else {
            let m = LINE_MARGIN / 2.0;
            match clip_segment((ax, ay), (bx, by), (-m, -m, w + m, h + m)) {
                Some(((ax, ay), (bx, by))) => (ax, ay, bx, by),
                None => return,
            }
        };
        // 像素中心在 +0.5：取 floor。
        let (mut x, mut y) = (ax.floor() as i64, ay.floor() as i64);
        let (ex, ey) = (bx.floor() as i64, by.floor() as i64);
        let dx = (ex - x).abs();
        let dy = -(ey - y).abs();
        let (stx, sty) = (if x < ex { 1 } else { -1 }, if y < ey { 1 } else { -1 });
        let mut err = dx + dy;
        let limit = (dx - dy + 2) as usize;
        for _ in 0..limit.min(1 << 20) {
            self.plot(x, y);
            if x == ex && y == ey {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += stx;
            }
            if e2 <= dx {
                err += dx;
                y += sty;
            }
        }
    }

    /// 画折线（格坐标）。
    pub fn polyline(&mut self, points: &[(f64, f64)]) {
        if points.len() == 1 {
            let (x, y) = self.to_pixel(points[0].0, points[0].1);
            self.plot(x.floor() as i64, y.floor() as i64);
        }
        for pair in points.windows(2) {
            self.line(pair[0].0, pair[0].1, pair[1].0, pair[1].1);
        }
    }

    /// 以填充模式画折线（格坐标）：给很细的填充区域补一条中线，保证连续。
    pub fn fill_polyline(&mut self, points: &[(f64, f64)]) {
        self.filling(|c| c.polyline(points));
    }

    /// 填充轴对齐矩形（格坐标，半开区间按像素中心判定）。
    pub fn fill_rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let (ax, ay) = self.to_pixel(x0.min(x1), y0.min(y1));
        let (bx, by) = self.to_pixel(x0.max(x1), y0.max(y1));
        // 每条边各自取整（x.5 一律进位，容差吸收浮点误差）：相邻矩形共用的边两侧取到同一个像素，
        // 既不重叠也不留缝。
        let edge = |v: f64| (v + 0.5 + 1e-7).floor() as i64;
        // 先裁到画布：spec 里 `y: 1e300` 的矩形不能逐像素空转。
        let (w, h) = self.pixel_size();
        let (px0, px1) = (edge(ax).clamp(0, w.into()), edge(bx).clamp(0, w.into()));
        let (py0, py1) = (edge(ay).clamp(0, h.into()), edge(by).clamp(0, h.into()));
        self.filling(|c| {
            for y in py0..py1 {
                for x in px0..px1 {
                    c.plot(x, y);
                }
            }
        });
        if self.rough > 0.0 {
            let (l, t, r, b) = (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1));
            self.rough_outline(&[(l, t), (r, t), (r, b), (l, b)]);
        }
    }

    /// 填充多边形（格坐标），偶奇规则，按像素中心判定。
    pub fn fill_polygon(&mut self, points: &[(f64, f64)]) {
        if points.len() < 3 {
            self.polyline(points);
            return;
        }
        self.filling(|c| c.fill_polygon_pixels(points));
        self.rough_outline(points);
    }

    /// 手绘模式下给填充区域补一圈抖动的轮廓（用基础颜料，不用图案着色器）。
    fn rough_outline(&mut self, points: &[(f64, f64)]) {
        if self.rough <= 0.0 || points.len() < 2 {
            return;
        }
        let saved = (self.shader.take(), self.current, self.current_opaque);
        if let Some(sh) = &saved.0 {
            self.push_paint(Paint {
                fill: false,
                pattern: false,
                ..sh.base
            });
        }
        let mut ring = points.to_vec();
        ring.extend(points.first());
        self.polyline(&ring);
        (self.shader, self.current, self.current_opaque) = saved;
    }

    fn fill_polygon_pixels(&mut self, points: &[(f64, f64)]) {
        let pts: Vec<(f64, f64)> = points.iter().map(|&(x, y)| self.to_pixel(x, y)).collect();
        let (h, w) = (self.pixel_size().1 as i64, self.pixel_size().0 as i64);
        let min_y = pts
            .iter()
            .map(|p| p.1)
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as i64;
        let max_y = (pts
            .iter()
            .map(|p| p.1)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil() as i64)
            .min(h);
        let mut xs: Vec<f64> = Vec::new();
        for y in min_y..max_y {
            let cy = y as f64 + 0.5;
            xs.clear();
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                if (a.1 <= cy && b.1 > cy) || (b.1 <= cy && a.1 > cy) {
                    xs.push(a.0 + (cy - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
            xs.sort_by(f64::total_cmp);
            for pair in xs.chunks(2) {
                if let [l, r] = pair {
                    let start = (l - 0.5).ceil().max(0.0) as i64;
                    let end = ((r - 0.5).floor() as i64).min(w - 1);
                    for x in start..=end {
                        self.plot(x, y);
                    }
                }
            }
        }
    }

    /// 合成到画布：`(x, y)` 是本画布左上角在 `raster` 中的格坐标。
    pub fn composite(&self, raster: &mut Raster, x: i32, y: i32) {
        self.composite_clip(raster, x, y, (0, 0, self.cols as i32, self.rows as i32));
    }

    /// 合成，只写入 `clip`（本画布格坐标：x0, y0, x1, y1，半开）范围内的格。
    pub fn composite_clip(&self, raster: &mut Raster, x: i32, y: i32, clip: (i32, i32, i32, i32)) {
        let n = (self.sx * self.sy) as usize;
        let mut slots: Vec<u32> = Vec::with_capacity(n);
        let mut local_slots: Vec<u32> = Vec::with_capacity(n);
        let mut local: Vec<Paint> = Vec::with_capacity(n);
        let mut dim: Vec<Rgb> = Vec::with_capacity(n);
        // 只扫画过的范围覆盖的格。
        let (dx0, dy0, dx1, dy1) = self.dirty;
        let (dc0, dr0) = (dx0 / self.sx.max(1), dy0 / self.sy.max(1));
        let (dc1, dr1) = (dx1.div_ceil(self.sx.max(1)), dy1.div_ceil(self.sy.max(1)));
        let (cx0, cy0) = (
            (clip.0.max(0) as u32).max(dc0),
            (clip.1.max(0) as u32).max(dr0),
        );
        let (cx1, cy1) = (
            (clip.2.clamp(0, self.cols as i32) as u32).min(dc1),
            (clip.3.clamp(0, self.rows as i32) as u32).min(dr1),
        );
        for row in cy0..cy1 {
            for col in cx0..cx1 {
                slots.clear();
                let mut any = false;
                for sy in 0..self.sy {
                    for sx in 0..self.sx {
                        let px = col * self.sx + sx;
                        let py = row * self.sy + sy;
                        let p = self.pixels[(py * self.cols * self.sx + px) as usize];
                        any |= p != 0;
                        slots.push(p);
                    }
                }
                if !any {
                    continue;
                }
                let (cx, cy) = (x + col as i32, y + row as i32);
                let Some(below) = raster.cell_mut(cx, cy).map(|c| *c) else {
                    continue;
                };
                // 下层是盲文（线、大散点）时只取它的背景：新画的子像素图形与盲文点各占一格的一部分，
                // 把密集的盲文当成整块前景色作底，会在新图形的点缝里露出一块下层颜色（K 线的影线在
                // 实体后面变成灰色方块）。字形、文字压上去时才按整块算（`Raster::put`）。
                let under = if is_line_glyph(below.ch) {
                    below.bg
                } else {
                    backdrop(&below)
                };
                let out = if self.translucent
                    && slots
                        .iter()
                        .any(|&p| p != 0 && self.paints[p as usize - 1].alpha < 255)
                {
                    self.resolve(&slots, under, &mut local_slots, &mut local, &mut dim);
                    // 半透明颜料盖满整格、下面是线或文字：保留下层字形，前景、背景一起染色
                    // （下层的线仍然看得见，而不是被半透明填充擦掉）。
                    let full = slots.iter().all(|&p| {
                        p != 0 && {
                            let paint = &self.paints[p as usize - 1];
                            paint.alpha < 255 && paint.fill
                        }
                    });
                    // 背景未知时，网格线（没有图元、线条字形）上的半透明填充按"盖在空格上"画：
                    // 染色的格只能用半亮度背景近似，旁边的填充格用弱化前景，两者在终端里亮度不同，
                    // 填充会被网格线切成一条条（或一块块）。背景已知时两边都按同一背景混合，保留网格线。
                    let grid_below = below.bg.is_none()
                        && is_line_glyph(below.ch)
                        && u16::try_from(cx)
                            .ok()
                            .zip(u16::try_from(cy).ok())
                            .is_none_or(|(hx, hy)| raster.hit(hx, hy).is_none());
                    if full
                        && !grid_below
                        && !matches!(below.ch, ' ' | '█' | crate::raster::CONTINUATION)
                        && unicode_width::UnicodeWidthChar::width(below.ch) == Some(1)
                        && let Some(tinted) = tint(&below, &slots, &self.paints)
                    {
                        Some(tinted)
                    } else {
                        compose(self.resolution, &local_slots, &local, under).map(|mut c| {
                            unknown_translucent(&mut c, &dim);
                            c
                        })
                    }
                } else {
                    compose(self.resolution, &slots, &self.paints, under)
                };
                let Some(out) = out else { continue };
                raster.put(cx, cy, out.ch, out.style);
                // 合成结果的背景已经按下层算过（`under`）；不要让 `put` 再按下层"看起来的颜色"补背景
                // （密集的盲文线在新画的盲文点缝里露成一块）。
                if let Some(cell) = raster.cell_mut(cx, cy) {
                    cell.bg = out.style.bg;
                }
                if out.element != NO_ELEMENT {
                    raster.set_hit(cx, cy, out.element);
                }
            }
        }
    }

    /// 把一格里的半透明颜料与下层颜色混合成不透明颜料（重编号到 `local`）。
    /// 下层未知时保留原色，记入 `dim`（输出时加弱化属性）。
    fn resolve(
        &self,
        slots: &[u32],
        under: Option<Rgb>,
        local_slots: &mut Vec<u32>,
        local: &mut Vec<Paint>,
        dim: &mut Vec<Rgb>,
    ) {
        local_slots.clear();
        local.clear();
        dim.clear();
        let mut ids: [u32; 8] = [0; 8];
        // 哪些 local 颜料是"背景未知的半透明"（位掩码）。
        let mut dimmed = 0u32;
        for &p in slots {
            if p == 0 {
                local_slots.push(0);
                continue;
            }
            if let Some(j) = ids[..local.len()].iter().position(|&q| q == p) {
                local_slots.push(j as u32 + 1);
                continue;
            }
            let mut paint = self.paints[p as usize - 1];
            if paint.alpha < 255 {
                match under {
                    Some(u) => paint.color = u.lerp(paint.color, f64::from(paint.alpha) / 255.0),
                    None => {
                        // 背景未知：弱化属性 + 按透明度褪色（见 `Rgb::unknown_backdrop`）。
                        let (c, dimmed_paint) =
                            paint.color.unknown_backdrop(f64::from(paint.alpha) / 255.0);
                        paint.color = c;
                        if dimmed_paint {
                            dim.push(c);
                            dimmed |= 1 << local.len().min(31);
                        }
                    }
                }
                paint.alpha = 255;
            }
            if local.len() < ids.len() {
                ids[local.len()] = p;
            }
            local.push(paint);
            local_slots.push(local.len() as u32);
        }
        // 背景未知时同色的半透明与不透明颜料（图案：半透明底色上画同色的点）合成时会按颜色
        // 并成一种，图案就看不见了。半透明的那种改动最低位，让它们分开（半透明的作背景时按半亮度画）。
        if dimmed != 0 {
            let solid = |i: usize| i >= 32 || dimmed & (1 << i) == 0;
            let opaque: Vec<Rgb> = (0..local.len())
                .filter(|&i| solid(i))
                .map(|i| local[i].color)
                .collect();
            for i in 0..local.len() {
                if solid(i) || !local[i].pattern {
                    continue;
                }
                let c = local[i].color;
                if opaque.contains(&c) {
                    local[i].color = Rgb(c.0, c.1, c.2 ^ 1);
                }
            }
            dim.clear();
            dim.extend(
                (0..local.len())
                    .filter(|&i| !solid(i))
                    .map(|i| local[i].color),
            );
        }
    }
}

/// 线条字形（盲文、制表符）：网格线、坐标轴线所用的字形。
fn is_line_glyph(ch: char) -> bool {
    matches!(ch, '\u{2800}'..='\u{28ff}' | '\u{2500}'..='\u{257f}')
}

/// 半透明颜料盖满一格时给下层字形染色：前景、背景都按 "over" 混合。
fn tint(below: &Cell, slots: &[u32], paints: &[Paint]) -> Option<Composed> {
    let ranks = ranked(slots, paints);
    let &(top, _) = ranks.first()?;
    let paint = paints[top as usize - 1];
    let t = f64::from(paint.alpha) / 255.0;
    let bg = match below.bg {
        Some(b) => b.lerp(paint.color, t),
        None => match paint.color.unknown_backdrop(t) {
            (c, true) => dim_bg(c),
            (c, false) => c,
        },
    };
    Some(Composed {
        ch: below.ch,
        style: Style {
            fg: below.fg.map(|f| f.lerp(paint.color, t)),
            bg: Some(bg),
            attrs: below.attrs,
        },
        element: paint.element,
    })
}

/// 一格的合成结果。
struct Composed {
    ch: char,
    style: Style,
    element: u32,
}

/// 统计格内颜料：按（优先级，像素数，绘制顺序）排序，返回颜料下标 + 1 与像素数。
fn ranked(slots: &[u32], paints: &[Paint]) -> Vec<(u32, u32)> {
    let mut counts: Vec<(u32, u32)> = Vec::with_capacity(4);
    for &p in slots.iter().filter(|&&p| p != 0) {
        let color = paints[p as usize - 1].color;
        match counts
            .iter_mut()
            .find(|(q, _)| paints[*q as usize - 1].color == color)
        {
            Some(entry) => {
                entry.1 += 1;
                // 同色取后画的颜料（命中测试取最上层）。
                entry.0 = entry.0.max(p);
            }
            None => counts.push((p, 1)),
        }
    }
    counts.sort_by(|a, b| {
        let (pa, pb) = (&paints[a.0 as usize - 1], &paints[b.0 as usize - 1]);
        pb.priority
            .cmp(&pa.priority)
            .then(b.1.cmp(&a.1))
            .then(b.0.cmp(&a.0))
    });
    counts
}

fn compose(
    resolution: Resolution,
    slots: &[u32],
    paints: &[Paint],
    under: Option<Rgb>,
) -> Option<Composed> {
    let ranks = ranked(slots, paints);
    let &(top, _) = ranks.first()?;
    let top_paint = paints[top as usize - 1];
    let color_of = |p: u32| (p != 0).then(|| paints[p as usize - 1].color);
    let element = top_paint.element;
    let fg = |ch: char, bg: Option<Rgb>| Composed {
        ch,
        style: Style {
            fg: Some(top_paint.color),
            bg,
            attrs: 0,
        },
        element,
    };
    Some(match resolution {
        // 整格：前景、背景都设成该色。彩色终端里是实心色块，纯文本 / 单色下仍能看到 `█`；
        // 叠在上面的文字保留这个背景色。
        Resolution::Cell => Composed {
            ch: '█',
            style: Style {
                fg: Some(top_paint.color),
                bg: Some(top_paint.color),
                attrs: 0,
            },
            element,
        },
        Resolution::Braille => {
            const BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
            // 盖满一格的多种颜色（例如填充上画了描边）：像素最多的颜色作背景，其余像素按优先级
            // 最高的颜色画成点，否则描边或填充会有一个整格消失。
            if ranks.len() > 1 && slots.iter().all(|&p| p != 0) {
                // 背景取像素最多的填充色（填充上的描边、图案的点都画成前景点，哪怕点比底色多）；
                // 全是描边（密集折线）时保持原样（整格点阵）。
                // 图案：底色（填充）总是背景，哪怕图案的点比底色多。其余按像素最多的颜色。
                let pattern = ranks.iter().any(|r| paints[r.0 as usize - 1].pattern);
                let Some(&(major, _)) = ranks
                    .iter()
                    .filter(|r| !pattern || paints[r.0 as usize - 1].fill)
                    .max_by_key(|r| (r.1, std::cmp::Reverse(r.0)))
                else {
                    return Some(fg(char::from_u32(0x28ff)?, under));
                };
                if !paints[major as usize - 1].fill {
                    return Some(fg(char::from_u32(0x28ff)?, under));
                }
                let major_color = paints[major as usize - 1].color;
                let &(minor, _) = ranks.iter().find(|r| r.0 != major)?;
                let minor_paint = paints[minor as usize - 1];
                let mut mask = 0u8;
                for (i, &p) in slots.iter().enumerate() {
                    if paints[p as usize - 1].color != major_color {
                        mask |= BITS[i / 2][i % 2];
                    }
                }
                return Some(Composed {
                    ch: char::from_u32(0x2800 + u32::from(mask))?,
                    style: Style {
                        fg: Some(minor_paint.color),
                        bg: Some(major_color),
                        attrs: 0,
                    },
                    element: top_paint.element,
                });
            }
            // 图案底色盖满整格：实心块（`⣿` 的点之间有缝，和旁边"背景色 + 点"的格子深浅不一）。
            if ranks.len() == 1
                && top_paint.fill
                && top_paint.pattern
                && slots.iter().all(|&p| p != 0)
            {
                return Some(fg('█', under));
            }
            let mut mask = 0u8;
            for (i, &p) in slots.iter().enumerate() {
                if p != 0 {
                    mask |= BITS[i / 2][i % 2];
                }
            }
            fg(char::from_u32(0x2800 + u32::from(mask))?, under)
        }
        Resolution::HalfBlock => {
            let (t, b) = (color_of(slots[0]), color_of(slots[1]));
            match (t, b) {
                (Some(t), Some(b)) if t == b => Composed {
                    ch: '█',
                    style: Style {
                        fg: Some(t),
                        bg: under,
                        attrs: 0,
                    },
                    element,
                },
                (Some(t), Some(b)) => Composed {
                    ch: '▀',
                    style: Style {
                        fg: Some(t),
                        bg: Some(b),
                        attrs: 0,
                    },
                    element,
                },
                (Some(t), None) => Composed {
                    ch: '▀',
                    style: Style {
                        fg: Some(t),
                        bg: under,
                        attrs: 0,
                    },
                    element,
                },
                (None, Some(b)) => Composed {
                    ch: '▄',
                    style: Style {
                        fg: Some(b),
                        bg: under,
                        attrs: 0,
                    },
                    element,
                },
                (None, None) => return None,
            }
        }
        Resolution::Quadrant | Resolution::Sextant => {
            let (a_color, b_color) = two_colors(&ranks, slots, paints);
            let mut mask = 0u32;
            for (i, &p) in slots.iter().enumerate() {
                if color_of(p) == Some(a_color) {
                    mask |= 1 << i;
                }
            }
            let full = (1u32 << slots.len()) - 1;
            let ch = if resolution == Resolution::Quadrant {
                quadrant_char(mask)
            } else {
                sextant_char(mask)
            };
            if mask == full {
                Composed {
                    ch: '█',
                    style: Style {
                        fg: Some(a_color),
                        bg: under,
                        attrs: 0,
                    },
                    element,
                }
            } else {
                Composed {
                    ch,
                    style: Style {
                        fg: Some(a_color),
                        bg: b_color.or(under),
                        attrs: 0,
                    },
                    element,
                }
            }
        }
        Resolution::EighthsV | Resolution::EighthsH => {
            eighths(resolution, slots, paints, under, element)?
        }
    })
}

/// 两色量化：返回主色和副色（副色为 `None` 表示空像素多于其他颜色）。
fn two_colors(ranks: &[(u32, u32)], slots: &[u32], paints: &[Paint]) -> (Rgb, Option<Rgb>) {
    let a = paints[ranks[0].0 as usize - 1].color;
    let empty = slots.iter().filter(|&&p| p == 0).count() as u32;
    let second = ranks
        .get(1)
        .filter(|r| r.1 >= empty)
        .map(|r| paints[r.0 as usize - 1].color);
    (a, second)
}

/// 背景未知时一格里的半透明颜色（`dim`，见 `Canvas::resolve`）怎么画：前景用弱化属性（终端按真实
/// 背景淡化，深浅色终端都对）；背景色没有弱化属性，只能按假定的深色底近似（[`dim_bg`]），在浅色终端上
/// 是一块深色。所以尽量不把半透明颜色放到背景：
/// - 前景、背景都是半透明（两种半透明颜色各占一部分）：整格画占多数的那一种（弱化前景），否则"弱化
///   前景"和"近似背景"深浅不同，填充出一道道横纹；
/// - 只有背景半透明、块字形有互补字形（`▀`↔`▄`、四分块、六分块）：换成互补字形，半透明的作前景；
/// - 其余（盲文点）：背景按近似画，前景也按同一近似，同一格里深浅一致。
fn unknown_translucent(c: &mut Composed, dim: &[Rgb]) {
    let fg_dim = c.style.fg.is_some_and(|f| dim.contains(&f));
    let bg_dim = c.style.bg.is_some_and(|b| dim.contains(&b));
    // 盲文点留着（点太少，画成整格会把点吞掉）。
    let coverage = crate::raster::block_coverage(c.ch).filter(|_| !is_line_glyph(c.ch));
    match (fg_dim, bg_dim, coverage) {
        (false, false, _) => {}
        (true, true, Some(cov)) => {
            if cov < 0.5 {
                c.style.fg = c.style.bg;
            }
            c.ch = '█';
            c.style.bg = None;
            c.style.attrs |= attr::DIM;
        }
        (false, true, Some(_)) if complement(c.ch).is_some() => {
            c.ch = complement(c.ch).unwrap_or(c.ch);
            std::mem::swap(&mut c.style.fg, &mut c.style.bg);
            c.style.attrs |= attr::DIM;
        }
        (true, false, _) => c.style.attrs |= attr::DIM,
        (fg_dim, _, _) => {
            c.style.bg = c.style.bg.map(dim_bg);
            if fg_dim {
                c.style.fg = c.style.fg.map(dim_bg);
            }
        }
    }
}

/// 块字形的互补字形（前景、背景对调后画出同一图形）。
fn complement(ch: char) -> Option<char> {
    const QUAD: [char; 16] = [
        ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
    ];
    if let Some(m) = QUAD
        .iter()
        .position(|&q| q == ch)
        .filter(|&m| m != 0 && m != 15)
    {
        return Some(QUAD[15 - m]);
    }
    if ('\u{1fb00}'..='\u{1fb3b}').contains(&ch) {
        let mut m = ch as u32 - 0x1fb00 + 1;
        if m >= 21 {
            m += 1;
        }
        if m >= 42 {
            m += 1;
        }
        return Some(sextant_char(63 ^ m));
    }
    None
}

fn quadrant_char(mask: u32) -> char {
    // 位：0 左上、1 右上、2 左下、3 右下。
    const CHARS: [char; 16] = [
        ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
    ];
    CHARS[(mask & 15) as usize]
}

pub(crate) fn sextant_char(mask: u32) -> char {
    // 位：0 (0,0) 1 (1,0) 2 (0,1) 3 (1,1) 4 (0,2) 5 (1,2)。U+1FB00 起按掩码 1..=62 排列，跳过 21（▌）和 42（▐）。
    match mask & 63 {
        0 => ' ',
        21 => '▌',
        42 => '▐',
        63 => '█',
        m => {
            let skip = u32::from(m > 21) + u32::from(m > 42);
            char::from_u32(0x1FB00 + m - 1 - skip).unwrap_or('?')
        }
    }
}

/// 八分块：一端连续的一段颜色 + 另一侧颜色。
fn eighths(
    resolution: Resolution,
    slots: &[u32],
    paints: &[Paint],
    under: Option<Rgb>,
    element: u32,
) -> Option<Composed> {
    const LOWER: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    const LEFT: [char; 9] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];
    let color_of = |p: u32| (p != 0).then(|| paints[p as usize - 1].color);
    // 统一成"从起始端数"的序列：纵向起始端是底部，横向起始端是左侧。
    let seq: Vec<Option<Rgb>> = match resolution {
        Resolution::EighthsV => slots.iter().rev().map(|&p| color_of(p)).collect(),
        _ => slots.iter().map(|&p| color_of(p)).collect(),
    };
    let glyphs = if resolution == Resolution::EighthsV {
        &LOWER
    } else {
        &LEFT
    };
    let start = seq[0];
    let run = seq.iter().take_while(|&&c| c == start).count();
    let rest = seq[run..].iter().flatten().copied().next();
    let n = seq.len();
    let style = |fg: Option<Rgb>, bg: Option<Rgb>, attrs: u8| Style { fg, bg, attrs };
    Some(match (start, rest) {
        (Some(a), None) if run == n => Composed {
            ch: '█',
            style: style(Some(a), under, 0),
            element,
        },
        (Some(a), rest) => Composed {
            ch: glyphs[run],
            style: style(Some(a), rest.or(under), 0),
            element,
        },
        (None, Some(b)) => {
            // 起始端空，另一端有颜色：用"起始端字形 + 反显"让另一端显示颜色。
            let tail = seq.iter().rev().take_while(|&&c| c == Some(b)).count();
            let head = n - tail;
            match under {
                Some(bg) => Composed {
                    ch: glyphs[head],
                    style: style(Some(bg), Some(b), 0),
                    element,
                },
                None => Composed {
                    ch: glyphs[head],
                    style: style(Some(b), None, attr::REVERSE),
                    element,
                },
            }
        }
        (None, None) => return None,
    })
}

#[cfg(test)]
#[path = "canvas_test.rs"]
mod tests;
