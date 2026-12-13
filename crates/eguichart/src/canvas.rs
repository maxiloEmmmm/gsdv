//! 批量绘制：几何直接细分进同一个 `Mesh`（一次绘制调用），文字穿插时才切批，保持 z 序。
//!
//! epaint 的多边形填充按扇形三角化，只对凸多边形正确；面积、扇环、凹多边形用耳切法三角化，
//! 再沿边加 1px 的羽化边（与 epaint 的抗锯齿做法一致）。

use crate::text::{Fonts, TextMetrics};
use egui::epaint::{
    CircleShape, CornerRadius, Mesh, PathShape, RectShape, Stroke, StrokeKind, TessellationOptions,
    Tessellator, TextShape,
};
use egui::{Color32, Pos2, Rect, Shape, Vec2, pos2, vec2};
use std::sync::Arc;

/// 线端（G2 `lineCap`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    /// 平头。
    Butt,
    /// 圆头。
    Round,
    /// 方头。
    Square,
}

/// 线型。
#[derive(Debug, Clone, PartialEq)]
pub struct LineStyle {
    /// 宽度。
    pub width: f32,
    /// 颜色。
    pub color: Color32,
    /// 虚线（实、空交替，px）。
    pub dash: Vec<f32>,
    /// 线端。
    pub cap: Cap,
}

impl LineStyle {
    /// 实线。
    pub fn solid(width: f32, color: Color32) -> LineStyle {
        LineStyle {
            width,
            color,
            dash: Vec::new(),
            cap: Cap::Butt,
        }
    }
}

/// 渐变（颜料串由 termchart 解析，[`crate::style::parse_paint`]；坐标相对图元包围盒，G 的语义）。
#[derive(Debug, Clone, PartialEq)]
pub enum Gradient {
    /// 线性：方向角（度，0 为从左到右）与色标。
    Linear(f32, Vec<(f32, Color32)>),
    /// 径向：圆心（包围盒比例）、半径（px；`None` 到包围盒最远的角，G 的默认）与色标。
    Radial(Pos2, Option<f32>, Vec<(f32, Color32)>),
}

/// 包围盒四角到 `c` 的最远距离（径向渐变的默认半径，G `farthest-corner`）。
///
/// 例：`farthest_corner(0..100 × 0..50, (50, 25)) ≈ 55.9`。
pub fn farthest_corner(bbox: Rect, c: Pos2) -> f32 {
    [
        bbox.left_top(),
        bbox.right_top(),
        bbox.left_bottom(),
        bbox.right_bottom(),
    ]
    .iter()
    .map(|q| (*q - c).length())
    .fold(0.0, f32::max)
}

impl Gradient {
    /// 色标处插值。例：`[(0, 透明), (1, 蓝 α 0.6)]` 在 0.5 → 蓝 α 0.3（不发灰）。
    pub fn at(stops: &[(f32, Color32)], t: f32) -> Color32 {
        if stops.is_empty() {
            return Color32::TRANSPARENT;
        }
        if t <= stops[0].0 {
            return stops[0].1;
        }
        for w in stops.windows(2) {
            if t <= w[1].0 {
                let span = (w[1].0 - w[0].0).max(1e-6);
                return lerp_stop(w[0].1, w[1].1, (t - w[0].0) / span);
            }
        }
        stops[stops.len() - 1].1
    }

    /// 在包围盒 `bbox` 内某点的颜色。
    pub fn color(&self, bbox: Rect, p: Pos2) -> Color32 {
        match self {
            Gradient::Linear(deg, stops) => {
                let (s, c) = deg.to_radians().sin_cos();
                let dir = vec2(c, s);
                // 投影到方向上，按包围盒在该方向的范围归一化。
                let corners = [
                    bbox.left_top(),
                    bbox.right_top(),
                    bbox.left_bottom(),
                    bbox.right_bottom(),
                ];
                let proj: Vec<f32> = corners.iter().map(|q| q.to_vec2().dot(dir)).collect();
                let (lo, hi) = proj
                    .iter()
                    .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
                let t = (p.to_vec2().dot(dir) - lo) / (hi - lo).max(1e-6);
                Gradient::at(stops, t)
            }
            Gradient::Radial(center, r, stops) => {
                let c = pos2(
                    bbox.min.x + center.x * bbox.width(),
                    bbox.min.y + center.y * bbox.height(),
                );
                let radius = r.unwrap_or_else(|| farthest_corner(bbox, c));
                if radius <= 1e-6 {
                    // 退化（与 termchart 相同）：取末端色。
                    return Gradient::at(stops, 1.0);
                }
                Gradient::at(stops, (p - c).length() / radius)
            }
        }
    }
}

/// 每段 alpha 不同的色标之间补的细分数（[`unmultiplied_stops`]）。
const STOP_SUBDIV: usize = 16;

/// 未预乘的色标（位置、sRGB、不透明度 0..=1）→ [`Gradient`] 的预乘 `Color32` 色标，保留 canvas / SVG 的语义：
/// 颜色与不透明度在**未预乘**分量上线性插值（HTML canvas 规范 "without premultiplying the alpha"）。
///
/// 为什么要细分：`Color32` 是预乘的，`rgba(255,255,255,0)` 存下来只剩 (0, 0, 0, 0)，白色丢了；以前在未预乘分量上
/// 往不透明的蓝插值时这一端被当成透明的**黑**，中间是半透明的暗蓝，画出来发灰（G2 示例 `labelExceedAdjustBoundsMain`
/// 的"透明白 → 蓝"面积）。未预乘插值换成预乘后是 t 的二次曲线，所以两端 alpha 不同的一段在这里按精确公式补
/// [`STOP_SUBDIV`] - 1 个中间色标（之间按预乘线性插值，误差 < 0.2 / 255）；alpha 相同的段两种插值相同，不补
/// （以前的渐变逐字节不变）。
///
/// 例：`[(0, 白, 0), (1, (105,168,255), 0.61)]` → 17 个色标，0.5 处 (180,211,255) α 0.305（不再是暗蓝）。
pub fn unmultiplied_stops(raw: &[(f32, [u8; 3], f64)]) -> Vec<(f32, Color32)> {
    let color = |rgb: [u8; 3], a: f64| {
        // 与 `theme::rgba` 相同的取整（f64），alpha 相同的色标与以前逐字节相同。
        let a = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
        Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], a)
    };
    let mut out = Vec::with_capacity(raw.len());
    for (i, &(t, rgb, a)) in raw.iter().enumerate() {
        if i > 0 {
            let (t0, rgb0, a0) = raw[i - 1];
            if color(rgb0, a0).a() != color(rgb, a).a() && t > t0 {
                for k in 1..STOP_SUBDIV {
                    let f = k as f32 / STOP_SUBDIV as f32;
                    let l = |x: u8, y: u8| {
                        (f32::from(x) + (f32::from(y) - f32::from(x)) * f).round() as u8
                    };
                    let c = [l(rgb0[0], rgb[0]), l(rgb0[1], rgb[1]), l(rgb0[2], rgb[2])];
                    out.push((t0 + (t - t0) * f, color(c, a0 + (a - a0) * f64::from(f))));
                }
            }
        }
        out.push((t, color(rgb, a)));
    }
    out
}

/// 两个色标之间插值。两端 alpha 不同时在预乘空间插值：[`unmultiplied_stops`] 已把这种段细分成按精确公式取的
/// 色标，细分点之间预乘插值误差最小；而透明色标（预乘后 RGB 全 0）按未预乘插值会被当成黑色。两端 alpha 相同
/// 时两种插值在实数上相同，仍走 [`lerp_color`]（取整与以前逐字节相同）。
/// 例：`lerp_stop(透明, 蓝 α 0.6, 0.5)` → 蓝 α 0.3；alpha 相同 → 与 `lerp_color` 相同。
fn lerp_stop(a: Color32, b: Color32, t: f32) -> Color32 {
    if a.a() == b.a() {
        return lerp_color(a, b, t);
    }
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    let (a, b) = (a.to_array(), b.to_array());
    Color32::from_rgba_premultiplied(l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2]), l(a[3], b[3]))
}

/// 两色插值（未预乘的分量上插值）。
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let (a, b) = (a.to_srgba_unmultiplied(), b.to_srgba_unmultiplied());
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2]), l(a[3], b[3]))
}

/// 绘制输出：（裁剪区域，形状）。
pub type Output = Vec<(Rect, Shape)>;

/// 批量画布：CPU 路径的 [`Sink`](crate::scene::Sink)（细分成 egui `Mesh` / `Shape`）。
pub struct TessSink<'a> {
    /// 字体。
    pub fonts: &'a dyn Fonts,
    /// 文字框度量。
    pub metrics: TextMetrics,
    tess: Tessellator,
    mesh: Mesh,
    out: Output,
    clip: Rect,
    feather: f32,
    /// 整体不透明度（动画、淡入）。
    pub alpha: f32,
    /// 宿主提供的图片（image mark、图形树的 image 节点、图例图片标记）。
    pub images: Option<&'a termchart::image::ImageStore>,
    /// 有图片还在后台解码（这一帧的输出不能缓存）。
    pub pending_images: bool,
    /// 还缺的图片地址（宿主读取后 `provide_image`）。
    pub missing_images: Vec<String>,
    /// 多行文字的行距（G `lineHeight`）；`None` 用字体行高。
    pub line_height: Option<f32>,
    /// 每逻辑像素的物理像素数。
    ppp: f32,
    /// 输出里引用的纹理（像素场、超大图的光栅）：输出被画完之前要一直持有。
    pub textures: Vec<egui::TextureHandle>,
    /// 超大图光栅的范围（[`TessSink::enable_raster`]；`None` 时不限）。
    raster_area: Option<Rect>,
    /// 网格超过预算后，之后的几何都画进这里（文字、图片仍是形状）。
    raster: Option<crate::raster::CpuRaster>,
    /// `out` 里网格的字节数。
    out_bytes: usize,
}

/// 网格的字节数（顶点 + 索引）。
fn mesh_bytes(m: &Mesh) -> usize {
    m.vertices.len() * std::mem::size_of::<egui::epaint::Vertex>() + m.indices.len() * 4
}

/// 光栅模式下当前批次的上限：超过就先画进光栅（内存有界）。
const RASTER_CHUNK_BYTES: usize = 8 << 20;

impl<'a> TessSink<'a> {
    /// 新画布。
    pub fn new(
        fonts: &'a dyn Fonts,
        metrics: TextMetrics,
        pixels_per_point: f32,
        clip: Rect,
    ) -> Self {
        let options = TessellationOptions::default();
        TessSink {
            fonts,
            metrics,
            tess: Tessellator::new(pixels_per_point, options, [1, 1], Vec::new()),
            mesh: Mesh::default(),
            out: Vec::new(),
            clip,
            feather: 1.0 / pixels_per_point,
            alpha: 1.0,
            images: None,
            pending_images: false,
            missing_images: Vec::new(),
            line_height: None,
            ppp: pixels_per_point,
            textures: Vec::new(),
            raster_area: None,
            raster: None,
            out_bytes: 0,
        }
    }

    /// CPU 路径的超大图：输出的网格超过 [`crate::build::CPU_MESH_BUDGET_BYTES`] 时，已有的和之后的几何都在
    /// 这里（后台线程）光栅化成一张 `area`（图表局部逻辑像素）大小的图片，文字、图片仍是矢量形状。
    /// 没有这一步时 egui-wgpu 一帧的网格 buffer 会超过设备上限。
    pub fn enable_raster(&mut self, area: Rect) {
        self.raster_area = Some(area);
    }

    /// 结束光栅（[`TessSink::enable_raster`] 之后、取 [`TessSink::textures`] 之前调用）：把光栅图片放进输出。
    pub fn end_raster(&mut self) {
        self.flush();
        let Some(r) = self.raster.take() else {
            return;
        };
        let (slot, area) = (r.slot, r.area);
        if let Some(tex) = self.fonts.texture("eguichart-raster", r.finish()) {
            let shape = crate::field::image_shape(tex.id(), area, Color32::WHITE);
            self.out.insert(slot.min(self.out.len()), (area, shape));
            self.textures.push(tex);
        }
    }

    /// 光栅模式下当前批次太大时先画掉（几何操作开始前调用）。
    fn grow(&mut self) {
        if self.raster_area.is_some() && mesh_bytes(&self.mesh) > RASTER_CHUNK_BYTES {
            self.flush();
        }
    }

    /// 输出的网格超出预算：开始光栅，把已有的无纹理网格画进去。
    fn start_raster(&mut self) {
        let Some(area) = self.raster_area else {
            return;
        };
        if self.raster.is_some() || self.out_bytes <= crate::build::CPU_MESH_BUDGET_BYTES {
            return;
        }
        let mut r = crate::raster::CpuRaster::new(area, self.ppp, 0);
        let mut slot = None;
        let mut kept = Vec::with_capacity(self.out.len());
        for (clip, shape) in std::mem::take(&mut self.out) {
            match shape {
                Shape::Mesh(m) if crate::raster::plain_mesh(&m) => {
                    slot.get_or_insert(kept.len());
                    r.draw(&m, clip);
                }
                shape => kept.push((clip, shape)),
            }
        }
        r.slot = slot.unwrap_or(kept.len());
        self.out = kept;
        self.out_bytes = 0;
        self.raster = Some(r);
    }

    /// 在 `line_height` 行距下执行 `f`（G 文字的 `lineHeight` 样式），之后恢复。
    pub fn with_line_height<R>(&mut self, lh: Option<f64>, f: impl FnOnce(&mut Self) -> R) -> R {
        let prev = self.line_height;
        if let Some(lh) = lh.filter(|v| *v > 0.0) {
            self.line_height = Some(lh as f32);
        }
        let out = f(self);
        self.line_height = prev;
        out
    }

    /// 结束，返回输出。
    pub fn finish(mut self) -> Output {
        self.end_raster();
        self.out
    }

    /// 取走目前的输出（先把当前批次放进去）；之后继续画。
    pub fn take_output(&mut self) -> Output {
        self.flush();
        std::mem::take(&mut self.out)
    }

    /// 把当前批次放进输出。
    pub fn flush(&mut self) {
        if !self.mesh.is_empty() {
            let mesh = std::mem::take(&mut self.mesh);
            if let Some(r) = &mut self.raster {
                r.draw(&mesh, self.clip);
                return;
            }
            self.out_bytes += mesh_bytes(&mesh);
            self.out.push((self.clip, Shape::Mesh(Arc::new(mesh))));
            self.start_raster();
        }
    }

    /// 当前裁剪区域。
    pub fn clip(&self) -> Rect {
        self.clip
    }

    /// 换裁剪区域。
    pub fn set_clip(&mut self, clip: Rect) {
        if clip != self.clip {
            self.flush();
            self.clip = clip;
        }
    }

    /// 画一张图片到四边形（左上、右上、右下、左下）。图片还没就绪时记下（解码中 / 缺图），返回是否画了。
    pub fn image(&mut self, src: &str, quad: [Pos2; 4], opacity: f32) -> bool {
        match image_mesh(
            self.fonts,
            self.images,
            self.alpha,
            src,
            quad,
            opacity,
            &mut self.pending_images,
            &mut self.missing_images,
        ) {
            Some(shape) => {
                self.shape(shape);
                true
            }
            None => false,
        }
    }

    /// 图片的像素宽高（就绪时）。
    pub fn image_size(&mut self, src: &str) -> Option<[usize; 2]> {
        image_size(self.fonts, self.images, src)
    }

    /// 并入一块已细分的网格（与前后的几何同一批次）。
    pub fn append_mesh(&mut self, mesh: &Mesh) {
        self.grow();
        if !mesh.is_empty() {
            self.mesh.append_ref(mesh);
        }
    }

    /// 直接加一个形状（保持顺序）。
    pub fn shape(&mut self, shape: Shape) {
        self.flush();
        self.out.push((self.clip, shape));
    }

    fn a(&self, c: Color32) -> Color32 {
        if self.alpha >= 1.0 {
            c
        } else {
            c.gamma_multiply(self.alpha.max(0.0))
        }
    }

    /// 填充任意简单多边形（凹多边形用耳切法），带抗锯齿边。
    pub fn fill(&mut self, pts: &[Pos2], color: Color32) {
        self.grow();
        let color = self.a(color);
        if pts.len() < 3 || color.a() == 0 {
            return;
        }
        fill_polygon(&mut self.mesh, pts, |_| color, self.feather);
    }

    /// 填充多个环组成的路径（地图的 MultiPolygon、带洞多边形）：按奇偶规则，
    /// 被奇数个环包住的环是洞。每个外环与它的洞一起三角化，边都带抗锯齿。
    pub fn fill_rings(&mut self, rings: &[Vec<Pos2>], color: Color32) {
        self.grow();
        let color = self.a(color);
        if color.a() == 0 {
            return;
        }
        fill_rings(&mut self.mesh, rings, color, self.feather);
    }

    /// 按点着色填充（渐变）。
    pub fn fill_with(&mut self, pts: &[Pos2], color: impl Fn(Pos2) -> Color32) {
        self.grow();
        fill_with_into(&mut self.mesh, pts, &color, self.alpha, self.feather);
    }

    /// 渐变填充：先把多边形沿渐变方向细分，保证颜色变化平滑。
    pub fn fill_gradient(&mut self, pts: &[Pos2], gradient: &Gradient) {
        self.grow();
        if pts.len() < 3 {
            return;
        }
        let bbox = Rect::from_points(pts);
        // 细分长边，让顶点色插值接近真实渐变。
        let mut dense = Vec::with_capacity(pts.len() * 4);
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            let n = ((b - a).length() / 6.0).ceil().clamp(1.0, 64.0) as usize;
            for k in 0..n {
                dense.push(a + (b - a) * (k as f32 / n as f32));
            }
        }
        let g = gradient.clone();
        // 内部也需要顶点：按网格切成条带（凸包里扫描线）。
        let alpha = self.alpha;
        let color = move |p: Pos2| {
            let c = g.color(bbox, p);
            if alpha >= 1.0 {
                c
            } else {
                c.gamma_multiply(alpha.max(0.0))
            }
        };
        fill_polygon_gridded(&mut self.mesh, &dense, &color, self.feather, bbox);
    }

    /// 画折线 / 闭合线。
    pub fn stroke(&mut self, pts: &[Pos2], closed: bool, style: &LineStyle) {
        self.grow();
        let color = self.a(style.color);
        if pts.len() < 2 || style.width <= 0.0 || color.a() == 0 {
            return;
        }
        if !style.dash.is_empty() && style.dash.iter().any(|d| *d > 0.0) {
            for seg in dash_path(pts, closed, &style.dash) {
                self.polyline(&seg, false, style.width, color, style.cap);
            }
            return;
        }
        self.polyline(pts, closed, style.width, color, style.cap);
    }

    fn polyline(&mut self, pts: &[Pos2], closed: bool, width: f32, color: Color32, cap: Cap) {
        let stroke = Stroke::new(width, color);
        let mut pts: Vec<Pos2> = pts.to_vec();
        pts.dedup_by(|a, b| (*a - *b).length_sq() < 1e-6);
        // 闭合线的终点与起点重合（SVG 路径 `… Z`）：去掉，否则接合处方向退化、斜接尖刺。
        while closed && pts.len() > 2 && (pts[0] - pts[pts.len() - 1]).length_sq() < 1e-4 {
            pts.pop();
        }
        if pts.len() < 2 {
            if cap == Cap::Round && width > 0.0 {
                self.tess.tessellate_circle(
                    CircleShape::filled(pts[0], width / 2.0, color),
                    &mut self.mesh,
                );
            }
            return;
        }
        // 尖角（转角 > ~150°）：egui 的斜接没有上限，粗线会拉出长刺；按 SVG `miterlimit` 4 的效果在尖角处
        // 断开（平头相接）。
        if width > 1.0
            && pts.len() >= 3
            && let Some(segs) = split_sharp(&pts, closed)
        {
            {
                let cap = if closed { Cap::Butt } else { cap };
                for seg in &segs {
                    self.polyline(seg, false, width, color, cap);
                }
                return;
            }
        }
        if !closed && cap == Cap::Square {
            let n = pts.len();
            let d0 = (pts[0] - pts[1]).normalized() * width / 2.0;
            let d1 = (pts[n - 1] - pts[n - 2]).normalized() * width / 2.0;
            pts[0] += d0;
            pts[n - 1] += d1;
        }
        let shape = if closed {
            PathShape::closed_line(pts.clone(), stroke)
        } else {
            PathShape::line(pts.clone(), stroke)
        };
        self.tess.tessellate_path(&shape, &mut self.mesh);
        if !closed && cap == Cap::Round && width > 1.5 {
            let n = pts.len();
            for p in [pts[0], pts[n - 1]] {
                self.tess
                    .tessellate_circle(CircleShape::filled(p, width / 2.0, color), &mut self.mesh);
            }
        }
    }

    /// 线段。
    pub fn line(&mut self, a: Pos2, b: Pos2, style: &LineStyle) {
        self.stroke(&[a, b], false, style);
    }

    /// 圆。
    pub fn circle(
        &mut self,
        c: Pos2,
        r: f32,
        fill: Option<Color32>,
        stroke: Option<(f32, Color32)>,
    ) {
        self.grow();
        if r <= 0.0 {
            return;
        }
        let fill = fill.map(|f| self.a(f)).unwrap_or(Color32::TRANSPARENT);
        let stroke = stroke.map_or(Stroke::NONE, |(w, c)| Stroke::new(w, self.a(c)));
        self.tess.tessellate_circle(
            CircleShape {
                center: c,
                radius: r,
                fill,
                stroke,
            },
            &mut self.mesh,
        );
    }

    /// 矩形（四角半径：左上、右上、右下、左下）。
    pub fn rect(
        &mut self,
        r: Rect,
        radius: [f32; 4],
        fill: Option<Color32>,
        stroke: Option<(f32, Color32)>,
    ) {
        self.grow();
        if !(r.width() >= 0.0 && r.height() >= 0.0) {
            return;
        }
        let fill = fill.map(|f| self.a(f)).unwrap_or(Color32::TRANSPARENT);
        let stroke = stroke.map_or(Stroke::NONE, |(w, c)| Stroke::new(w, self.a(c)));
        let max = r.width().min(r.height()) / 2.0;
        let cr = |v: f32| v.clamp(0.0, max).round().min(255.0) as u8;
        let corner = CornerRadius {
            nw: cr(radius[0]),
            ne: cr(radius[1]),
            se: cr(radius[2]),
            sw: cr(radius[3]),
        };
        self.tess.tessellate_rect(
            &RectShape::new(r, corner, fill, stroke, StrokeKind::Middle),
            &mut self.mesh,
        );
    }

    /// 文字：`anchor` 是文字框上的比例点（0,0 左上，0.5,0.5 中心），旋转绕锚点。
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        text: &str,
        pos: Pos2,
        size: f32,
        color: Color32,
        anchor: Vec2,
        rotate: f32,
        bold: bool,
    ) -> Rect {
        let (shapes, rect) = layout_text(
            self.fonts,
            self.metrics,
            self.line_height,
            self.alpha,
            text,
            pos,
            size,
            color,
            anchor,
            rotate,
            bold,
        );
        if !shapes.is_empty() {
            self.flush();
            for shape in shapes {
                self.out.push((self.clip, Shape::Text(shape)));
            }
        }
        rect
    }
}

impl<'a> crate::scene::Sink<'a> for TessSink<'a> {
    fn field(&mut self, field: Arc<crate::field::Field>) {
        let Some(r) = crate::field::rasterize(&field, self.ppp) else {
            return;
        };
        let Some(tex) = self.fonts.texture("eguichart-field", r.image) else {
            return;
        };
        let clip = self.clip;
        self.set_clip(clip.intersect(field.rect));
        let tint = self.a(Color32::WHITE);
        self.shape(crate::field::image_shape(tex.id(), r.rect, tint));
        self.set_clip(clip);
        self.textures.push(tex);
    }
    fn fonts(&self) -> &'a dyn Fonts {
        self.fonts
    }
    fn pixels_per_point(&self) -> Option<f32> {
        Some(self.ppp)
    }
    fn metrics(&self) -> TextMetrics {
        self.metrics
    }
    fn images(&self) -> Option<&'a termchart::image::ImageStore> {
        self.images
    }
    fn alpha(&self) -> f32 {
        self.alpha
    }
    fn set_alpha(&mut self, alpha: f32) {
        self.alpha = alpha;
    }
    fn line_height(&self) -> Option<f32> {
        self.line_height
    }
    fn set_line_height(&mut self, line_height: Option<f32>) {
        self.line_height = line_height;
    }
    fn clip(&self) -> Rect {
        self.clip
    }
    fn set_clip(&mut self, clip: Rect) {
        TessSink::set_clip(self, clip);
    }
    fn shape(&mut self, shape: Shape) {
        TessSink::shape(self, shape);
    }
    fn append_mesh(&mut self, mesh: &Mesh) {
        TessSink::append_mesh(self, mesh);
    }
    fn image(&mut self, src: &str, quad: [Pos2; 4], opacity: f32) -> bool {
        TessSink::image(self, src, quad, opacity)
    }
    fn image_size(&mut self, src: &str) -> Option<[usize; 2]> {
        TessSink::image_size(self, src)
    }
    fn fill(&mut self, pts: &[Pos2], color: Color32) {
        TessSink::fill(self, pts, color);
    }
    fn fill_rings(&mut self, rings: &[Vec<Pos2>], color: Color32) {
        TessSink::fill_rings(self, rings, color);
    }
    fn fill_with(&mut self, pts: &[Pos2], color: &dyn Fn(Pos2) -> Color32) {
        fill_with_into(&mut self.mesh, pts, color, self.alpha, self.feather);
    }
    fn fill_gradient(&mut self, pts: &[Pos2], gradient: &Gradient) {
        TessSink::fill_gradient(self, pts, gradient);
    }
    fn stroke(&mut self, pts: &[Pos2], closed: bool, style: &LineStyle) {
        TessSink::stroke(self, pts, closed, style);
    }
    fn line(&mut self, a: Pos2, b: Pos2, style: &LineStyle) {
        TessSink::line(self, a, b, style);
    }
    fn circle(&mut self, c: Pos2, r: f32, fill: Option<Color32>, stroke: Option<(f32, Color32)>) {
        TessSink::circle(self, c, r, fill, stroke);
    }
    fn rect(
        &mut self,
        r: Rect,
        radius: [f32; 4],
        fill: Option<Color32>,
        stroke: Option<(f32, Color32)>,
    ) {
        TessSink::rect(self, r, radius, fill, stroke);
    }
    fn text(
        &mut self,
        text: &str,
        pos: Pos2,
        size: f32,
        color: Color32,
        anchor: Vec2,
        rotate: f32,
        bold: bool,
    ) -> Rect {
        TessSink::text(self, text, pos, size, color, anchor, rotate, bold)
    }
}

/// 整体不透明度乘到颜色上。
fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    if alpha >= 1.0 {
        c
    } else {
        c.gamma_multiply(alpha.max(0.0))
    }
}

/// 图片四边形网格（两个 `Sink` 共用）。没就绪时记下（解码中 / 缺图），返回 `None`。
#[allow(clippy::too_many_arguments)]
pub(crate) fn image_mesh(
    fonts: &dyn Fonts,
    images: Option<&termchart::image::ImageStore>,
    alpha: f32,
    src: &str,
    quad: [Pos2; 4],
    opacity: f32,
    pending_images: &mut bool,
    missing_images: &mut Vec<String>,
) -> Option<Shape> {
    match fonts.image(src, images) {
        crate::image::Tex::Ready(tex, _) => {
            let tint = with_alpha(
                Color32::WHITE.gamma_multiply(opacity.clamp(0.0, 1.0)),
                alpha,
            );
            let mut mesh = Mesh::with_texture(tex);
            let uv = [
                pos2(0.0, 0.0),
                pos2(1.0, 0.0),
                pos2(1.0, 1.0),
                pos2(0.0, 1.0),
            ];
            for (p, uv) in quad.iter().zip(uv) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: *p,
                    uv,
                    color: tint,
                });
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3]);
            Some(Shape::Mesh(Arc::new(mesh)))
        }
        crate::image::Tex::Pending => {
            *pending_images = true;
            None
        }
        crate::image::Tex::Missing => {
            let s = src.trim();
            if termchart::image::needs_host(s) && !missing_images.iter().any(|m| m == s) {
                missing_images.push(s.to_string());
            }
            None
        }
    }
}

/// 图片的像素宽高（就绪时）。
pub(crate) fn image_size(
    fonts: &dyn Fonts,
    images: Option<&termchart::image::ImageStore>,
    src: &str,
) -> Option<[usize; 2]> {
    match fonts.image(src, images) {
        crate::image::Tex::Ready(_, size) => Some(size),
        _ => None,
    }
}

/// 按点着色填充进网格（两个 `Sink` 共用）。
pub(crate) fn fill_with_into(
    mesh: &mut Mesh,
    pts: &[Pos2],
    color: &dyn Fn(Pos2) -> Color32,
    alpha: f32,
    feather: f32,
) {
    if pts.len() < 3 {
        return;
    }
    let f = |p: Pos2| with_alpha(color(p), alpha);
    fill_polygon(mesh, pts, f, feather);
}

/// 文字排版成已定位的形状（两个 `Sink` 共用）：返回形状（每行一个，假粗体再加一份）与文字框。
#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_text(
    fonts: &dyn Fonts,
    metrics: TextMetrics,
    line_height: Option<f32>,
    alpha: f32,
    text: &str,
    pos: Pos2,
    size: f32,
    color: Color32,
    anchor: Vec2,
    rotate: f32,
    bold: bool,
) -> (Vec<TextShape>, Rect) {
    let color = with_alpha(color, alpha);
    if text.is_empty() || color.a() == 0 {
        return (Vec::new(), Rect::NOTHING);
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let line_h = line_height.unwrap_or(size * 1.2);
    let box_h = metrics.height(size) + (lines.len() - 1) as f32 * line_h;
    let galleys: Vec<_> = lines
        .iter()
        // 颜色不进排版（占位色，画的时候用 `TextShape` 的 fallback 色）：测量与绘制、不同颜色的同一段文字
        // 共用 egui 的排版缓存（tooltip 每帧的新文字只排一次）。
        .map(|l| fonts.galley(l, size, bold, Color32::PLACEHOLDER))
        .collect();
    let w = galleys.iter().map(|g| g.rect.width()).fold(0.0, f32::max);
    let (sin, cos) = rotate.sin_cos();
    let rot = |v: Vec2| vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos);
    let faux_bold = bold && !fonts.has_bold();
    let mut out = Vec::with_capacity(galleys.len() * if faux_bold { 2 } else { 1 });
    for (i, g) in galleys.into_iter().enumerate() {
        let gw = g.rect.width();
        let gh = g.rect.height();
        // 行内水平对齐按锚点比例（多行文字每行各自对齐）。
        let line_top = (box_h - (lines.len() - 1) as f32 * line_h - gh) / 2.0 + i as f32 * line_h;
        // 这一行左上角相对锚点的位置（未旋转），再绕锚点旋转。
        let d = vec2(
            (w - gw) * anchor.x - anchor.x * w,
            line_top - anchor.y * box_h,
        );
        let top_left = pos + rot(d);
        let mut shape = TextShape::new(top_left, g.clone(), color);
        shape.angle = rotate;
        out.push(shape);
        if faux_bold {
            let mut s2 = TextShape::new(top_left + rot(vec2(size * 0.05, 0.0)), g, color);
            s2.angle = rotate;
            out.push(s2);
        }
    }
    // 返回未旋转时的文字框（旋转时为包围盒）。
    let corners = [
        vec2(0.0, 0.0),
        vec2(w, 0.0),
        vec2(0.0, box_h),
        vec2(w, box_h),
    ];
    let origin = vec2(anchor.x * w, anchor.y * box_h);
    (
        out,
        Rect::from_points(&corners.map(|c| pos + rot(c - origin))),
    )
}

/// 有向面积（正为顺时针，屏幕坐标 y 向下）。
pub fn signed_area(pts: &[Pos2]) -> f32 {
    let mut a = 0.0;
    for i in 0..pts.len() {
        let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
        a += p.x * q.y - q.x * p.y;
    }
    a / 2.0
}

thread_local! {
    static EARCUT: std::cell::RefCell<earcut::Earcut<f32>> =
        std::cell::RefCell::new(earcut::Earcut::new());
}

/// 三角化多边形（mapbox earcut：z-order 哈希加速的耳切，处理自相交 / 退化输入），
/// 返回顶点下标三元组。地图边界这类上千点的多边形也是近线性耗时。
pub fn triangulate(pts: &[Pos2]) -> Vec<[u32; 3]> {
    let n = pts.len();
    if n < 3 {
        return Vec::new();
    }
    // 凸多边形（矩形、扇形、圆）直接扇形三角化：最常见，也最便宜。
    if is_convex(pts) {
        return fan(n);
    }
    earcut(pts)
}

fn fan(n: usize) -> Vec<[u32; 3]> {
    (1..n as u32 - 1).map(|k| [0, k, k + 1]).collect()
}

fn is_convex(pts: &[Pos2]) -> bool {
    let n = pts.len();
    let cross = |i: usize| {
        let (a, b, c) = (pts[i], pts[(i + 1) % n], pts[(i + 2) % n]);
        (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x)
    };
    let (mut pos, mut neg) = (false, false);
    for i in 0..n {
        let z = cross(i);
        pos |= z > 1e-6;
        neg |= z < -1e-6;
        if pos && neg {
            return false;
        }
    }
    true
}

fn earcut(pts: &[Pos2]) -> Vec<[u32; 3]> {
    let mut flat: Vec<u32> = Vec::with_capacity((pts.len() - 2) * 3);
    EARCUT.with(|e| {
        e.borrow_mut()
            .earcut(pts.iter().map(|p| [p.x, p.y]), &[] as &[u32], &mut flat)
    });
    if flat.is_empty() {
        // 完全退化（共线、零面积）：扇形兜底，交给描边与羽化处理。
        return fan(pts.len());
    }
    flat.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect()
}

/// 羽化填充的内部三角化：凸多边形扇形；x 单调多边形（面积图）按竖条 O(n) 切分；
/// 其余交给 earcut。`topo` 是原始点，`pos` 是同序的内缩点（实际顶点，竖条切分时可能被微调）。
fn triangulate_ring(topo: &[Pos2], pos: &mut [Pos2]) -> (Vec<Pos2>, Vec<[u32; 3]>) {
    if is_convex(pos) {
        return (Vec::new(), fan(pos.len()));
    }
    // 小多边形 earcut 已经很快，结果也与以往逐像素一致；大的 x 单调多边形（面积图的长条）
    // earcut 接近平方级，改用竖条切分。
    if pos.len() >= BAND_MIN_POINTS
        && let Some(band) = triangulate_band(topo, pos)
    {
        return band;
    }
    (Vec::new(), earcut(pos))
}

/// 用竖条切分的最少点数。
const BAND_MIN_POINTS: usize = 256;

/// x 单调多边形（面积图：上下两条边都随 x 单调）按竖条切成梯形三角化，O(n)。
///
/// 是否单调按 `topo`（原始点）判断；三角化用同序的 `pos`（羽化内缩后的点）。内缩在陡峭、
/// 密集的数据上会让点的 x 略微倒退，这里沿两条链把 x 夹成不减（只在折叠处改动，正常数据不变），
/// 于是竖条互不重叠：半透明填充不会出现重叠的深色条纹。返回（额外顶点，三角形）；
/// 三角形里 `< n` 的下标指 `pos[i]`，`>= n` 的指额外顶点 `extra[i - n]`。
/// 上下边交叉（面积跨过基线）时在交点处拆成两个三角形。不是 x 单调时返回 `None`（`pos` 不变）。
fn triangulate_band(topo: &[Pos2], pos: &mut [Pos2]) -> Option<(Vec<Pos2>, Vec<[u32; 3]>)> {
    let n = topo.len();
    let (mut lo, mut hi) = (0, 0);
    for (i, p) in topo.iter().enumerate() {
        if p.x < topo[lo].x {
            lo = i;
        }
        if p.x > topo[hi].x {
            hi = i;
        }
    }
    if topo[hi].x - topo[lo].x < 1e-3 {
        return None;
    }
    // 两条链都从最左点走到最右点：a 沿环正向，b 沿环反向。
    let walk = |from: usize, to: usize| -> Vec<usize> {
        (0..=(to + n - from) % n).map(|k| (from + k) % n).collect()
    };
    let a = walk(lo, hi);
    let mut b = walk(hi, lo);
    b.reverse();
    let monotone = |c: &[usize]| c.windows(2).all(|w| topo[w[0]].x <= topo[w[1]].x);
    if !monotone(&a) || !monotone(&b) {
        return None;
    }
    // 两条链共享首尾：先夹 a 再夹 b，b 抬高终点时 a 仍然单调。
    for chain in [&a, &b] {
        let mut max = pos[chain[0]].x;
        for &i in &chain[1..] {
            pos[i].x = pos[i].x.max(max);
            max = pos[i].x;
        }
    }
    let pos: &[Pos2] = pos;
    let mut extra: Vec<Pos2> = Vec::new();
    let mut tris: Vec<[u32; 3]> = Vec::with_capacity(n * 2);
    let mut tri = |t: [u32; 3]| {
        if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
            tris.push(t);
        }
    };
    // 顶点：（下标，位置）。
    type V = (u32, Pos2);
    // 链在 x 处的竖直段（没有点落在 x 上时在跨过 x 的边上插一个点）。
    let run = |chain: &[usize], k: &mut usize, x: f32, extra: &mut Vec<Pos2>| -> Vec<V> {
        let mut out = Vec::new();
        while *k < chain.len() && pos[chain[*k]].x == x {
            let i = chain[*k];
            out.push((i as u32, pos[i]));
            *k += 1;
        }
        if out.is_empty() {
            // 两条链都从同一个最左点出发，这里 k ≥ 1。
            let (p, q) = (pos[chain[*k - 1]], pos[chain[*k]]);
            let v = p.lerp(q, (x - p.x) / (q.x - p.x));
            extra.push(v);
            out.push(((n + extra.len() - 1) as u32, v));
        }
        out
    };
    let (mut ka, mut kb) = (0, 0);
    let mut left: Option<(V, V)> = None;
    while ka < a.len() && kb < b.len() {
        let x = pos[a[ka]].x.min(pos[b[kb]].x);
        let ra = run(&a, &mut ka, x, &mut extra);
        let rb = run(&b, &mut kb, x, &mut extra);
        let (af, al) = (ra[0], ra[ra.len() - 1]);
        let (bf, bl) = (rb[0], rb[rb.len() - 1]);
        if let Some((la, lb)) = left {
            // 条带：左边（la, lb）到右边（af, bf）。上下边在条带内交叉时从交点拆开。
            let (dl, dr) = (la.1.y - lb.1.y, af.1.y - bf.1.y);
            if (dl > 0.0 && dr < 0.0) || (dl < 0.0 && dr > 0.0) {
                extra.push(la.1.lerp(af.1, dl / (dl - dr)));
                let c = (n + extra.len() - 1) as u32;
                tri([la.0, c, lb.0]);
                tri([c, af.0, bf.0]);
            } else {
                tri([la.0, af.0, bf.0]);
                tri([la.0, bf.0, lb.0]);
            }
        }
        // 同一 x 上的竖直段（阶梯线、两端的封口）面积为 0：左右两个条带正好在这里相接。
        left = Some((al, bl));
    }
    Some((extra, tris))
}

/// 填充多边形：三角化内部 + 沿边羽化（外侧顶点透明）。
/// 返回内部三角形在 `mesh.indices` 里的区间（羽化边带在它之后）。
fn fill_polygon(
    mesh: &mut Mesh,
    pts: &[Pos2],
    color: impl Fn(Pos2) -> Color32,
    feather: f32,
) -> std::ops::Range<usize> {
    let mut pts: Vec<Pos2> = pts
        .iter()
        .copied()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .collect();
    pts.dedup_by(|a, b| (*a - *b).length_sq() < 1e-8);
    while pts.len() > 2 && (pts[0] - pts[pts.len() - 1]).length_sq() < 1e-8 {
        pts.pop();
    }
    let n = pts.len();
    if n < 3 {
        return 0..0;
    }
    let area = signed_area(&pts);
    if area.abs() < 1e-6 {
        return 0..0;
    }
    // 外法线方向：顺时针（y 向下时面积为正）多边形的边法线朝右。
    let sign = if area > 0.0 { 1.0 } else { -1.0 };
    let base = mesh.vertices.len() as u32;
    let half = feather / 2.0;
    let mut normals = Vec::with_capacity(n);
    for i in 0..n {
        let (prev, cur, next) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let e0 = (cur - prev).normalized();
        let e1 = (next - cur).normalized();
        let n0 = vec2(e0.y, -e0.x) * sign;
        let n1 = vec2(e1.y, -e1.x) * sign;
        let mut nm = n0 + n1;
        let len = nm.length();
        if len < 1e-4 {
            nm = n0;
        } else {
            nm /= len;
            let cos = nm.dot(n0).max(0.25);
            nm /= cos;
        }
        normals.push(nm);
    }
    // 内圈（不透明）与外圈（透明）顶点。
    for i in 0..n {
        let c = color(pts[i]);
        mesh.colored_vertex(pts[i] - normals[i] * half, c);
        mesh.colored_vertex(pts[i] + normals[i] * half, Color32::TRANSPARENT);
    }
    let mut inner: Vec<Pos2> = (0..n).map(|i| pts[i] - normals[i] * half).collect();
    let (extra, tris) = triangulate_ring(&pts, &mut inner);
    for (i, p) in inner.iter().enumerate() {
        mesh.vertices[base as usize + 2 * i].pos = *p;
    }
    for &p in &extra {
        mesh.colored_vertex(p, color(p));
    }
    let n32 = n as u32;
    let vertex = |i: u32| {
        if i < n32 {
            base + 2 * i
        } else {
            base + 2 * n32 + (i - n32)
        }
    };
    let interior_start = mesh.indices.len();
    for t in tris {
        mesh.add_triangle(vertex(t[0]), vertex(t[1]), vertex(t[2]));
    }
    let interior = interior_start..mesh.indices.len();
    for i in 0..n {
        let j = (i + 1) % n;
        let (ii, io, ji, jo) = (
            base + 2 * i as u32,
            base + 2 * i as u32 + 1,
            base + 2 * j as u32,
            base + 2 * j as u32 + 1,
        );
        mesh.add_triangle(ii, io, jo);
        mesh.add_triangle(ii, jo, ji);
    }
    interior
}

/// 清理一个环：去掉非有限点、重复点与首尾重复；点数不足或面积为 0 时返回 `None`。
fn clean_ring(pts: &[Pos2]) -> Option<Vec<Pos2>> {
    let mut pts: Vec<Pos2> = pts
        .iter()
        .copied()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .collect();
    pts.dedup_by(|a, b| (*a - *b).length_sq() < 1e-8);
    while pts.len() > 2 && (pts[0] - pts[pts.len() - 1]).length_sq() < 1e-8 {
        pts.pop();
    }
    (pts.len() >= 3 && signed_area(&pts).abs() >= 1e-6).then_some(pts)
}

/// 点是否在多边形内（射线法）。
fn point_in_ring(p: Pos2, ring: &[Pos2]) -> bool {
    let mut inside = false;
    let n = ring.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (ring[i], ring[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// 环的羽化顶点：每点一对（不透明、透明），不透明的一侧朝填充区。`hole` 时填充区在环外。
/// 返回不透明顶点的位置（三角化用）。
fn feather_ring(mesh: &mut Mesh, pts: &[Pos2], color: Color32, half: f32, hole: bool) -> Vec<Pos2> {
    let n = pts.len();
    let area = signed_area(pts);
    let sign = if area > 0.0 { 1.0 } else { -1.0 };
    let toward_fill = if hole { 1.0 } else { -1.0 };
    let base = mesh.vertices.len() as u32;
    let mut opaque = Vec::with_capacity(n);
    for i in 0..n {
        let (prev, cur, next) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let e0 = (cur - prev).normalized();
        let e1 = (next - cur).normalized();
        let n0 = vec2(e0.y, -e0.x) * sign;
        let n1 = vec2(e1.y, -e1.x) * sign;
        let mut nm = n0 + n1;
        let len = nm.length();
        if len < 1e-4 {
            nm = n0;
        } else {
            nm /= len;
            nm /= nm.dot(n0).max(0.25);
        }
        let o = cur + nm * half * toward_fill;
        mesh.colored_vertex(o, color);
        mesh.colored_vertex(cur - nm * half * toward_fill, Color32::TRANSPARENT);
        opaque.push(o);
    }
    for i in 0..n as u32 {
        let j = (i + 1) % n as u32;
        let (ii, io, ji, jo) = (
            base + 2 * i,
            base + 2 * i + 1,
            base + 2 * j,
            base + 2 * j + 1,
        );
        mesh.add_triangle(ii, io, jo);
        mesh.add_triangle(ii, jo, ji);
    }
    opaque
}

fn fill_rings(mesh: &mut Mesh, rings: &[Vec<Pos2>], color: Color32, feather: f32) {
    let rings: Vec<Vec<Pos2>> = rings.iter().filter_map(|r| clean_ring(r)).collect();
    if rings.len() <= 1 {
        if let Some(r) = rings.first() {
            fill_polygon(mesh, r, |_| color, feather);
        }
        return;
    }
    // 包围盒预筛 + 射线法：每个环被几个环包住（奇偶规则的深度）。
    let boxes: Vec<Rect> = rings.iter().map(|r| Rect::from_points(r)).collect();
    let containers = |i: usize| -> Vec<usize> {
        let p = rings[i][0];
        (0..rings.len())
            .filter(|&j| j != i && boxes[j].contains(p) && point_in_ring(p, &rings[j]))
            .collect()
    };
    let parents: Vec<Vec<usize>> = (0..rings.len()).map(containers).collect();
    let depth: Vec<usize> = parents.iter().map(Vec::len).collect();
    let half = feather / 2.0;
    for (i, ring) in rings.iter().enumerate() {
        if depth[i] % 2 == 1 {
            continue;
        }
        // 这个外环的洞：深度多 1、直接被它包住的环。
        let holes: Vec<usize> = (0..rings.len())
            .filter(|&h| depth[h] == depth[i] + 1 && parents[h].contains(&i))
            .collect();
        if holes.is_empty() {
            fill_polygon(mesh, ring, |_| color, feather);
            continue;
        }
        let mut flat: Vec<Pos2> = feather_ring(mesh, ring, color, half, false);
        let mut bases = vec![mesh.vertices.len() as u32 - 2 * ring.len() as u32];
        let mut hole_starts: Vec<u32> = Vec::with_capacity(holes.len());
        for &h in &holes {
            hole_starts.push(flat.len() as u32);
            bases.push(mesh.vertices.len() as u32);
            flat.extend(feather_ring(mesh, &rings[h], color, half, true));
        }
        // flat 的第 k 个点 → 网格里的不透明顶点：找它所在的环。
        let mut starts = vec![0u32];
        starts.extend(&hole_starts);
        let vertex = |k: u32| -> u32 {
            let r = starts.partition_point(|&s| s <= k) - 1;
            bases[r] + 2 * (k - starts[r])
        };
        let mut tris: Vec<u32> = Vec::new();
        EARCUT.with(|e| {
            e.borrow_mut()
                .earcut(flat.iter().map(|p| [p.x, p.y]), &hole_starts, &mut tris)
        });
        for t in tris.chunks_exact(3) {
            mesh.add_triangle(vertex(t[0]), vertex(t[1]), vertex(t[2]));
        }
    }
}

/// 渐变填充：多边形三角化后把大三角形细分，让顶点色插值贴近渐变。
fn fill_polygon_gridded(
    mesh: &mut Mesh,
    pts: &[Pos2],
    color: &dyn Fn(Pos2) -> Color32,
    feather: f32,
    _bbox: Rect,
) {
    // 先画完整的填充（含羽化边），再把内部三角形换成细分后的：记下内部三角形的下标区间后删掉。
    let interior = fill_polygon(mesh, pts, color, feather);
    if interior.is_empty() {
        return;
    }
    let interior: Vec<u32> = mesh.indices.drain(interior).collect();
    for t in interior.chunks(3) {
        let (a, b, c) = (
            mesh.vertices[t[0] as usize].pos,
            mesh.vertices[t[1] as usize].pos,
            mesh.vertices[t[2] as usize].pos,
        );
        subdivide(mesh, a, b, c, color, 0);
    }
}

fn subdivide(
    mesh: &mut Mesh,
    a: Pos2,
    b: Pos2,
    c: Pos2,
    color: &dyn Fn(Pos2) -> Color32,
    depth: u32,
) {
    let longest = (a - b).length().max((b - c).length()).max((c - a).length());
    if longest <= 12.0 || depth > 8 {
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(a, color(a));
        mesh.colored_vertex(b, color(b));
        mesh.colored_vertex(c, color(c));
        mesh.add_triangle(i, i + 1, i + 2);
        return;
    }
    let (ab, bc, ca) = (a.lerp(b, 0.5), b.lerp(c, 0.5), c.lerp(a, 0.5));
    subdivide(mesh, a, ab, ca, color, depth + 1);
    subdivide(mesh, ab, b, bc, color, depth + 1);
    subdivide(mesh, ca, bc, c, color, depth + 1);
    subdivide(mesh, ab, bc, ca, color, depth + 1);
}

/// 把路径按虚线模式切段。
pub fn dash_path(pts: &[Pos2], closed: bool, dash: &[f32]) -> Vec<Vec<Pos2>> {
    let pattern: Vec<f32> = if dash.len() % 2 == 1 {
        dash.iter().chain(dash.iter()).copied().collect()
    } else {
        dash.to_vec()
    };
    let total: f32 = pattern.iter().sum();
    if total <= 0.0 {
        return vec![pts.to_vec()];
    }
    let mut path = pts.to_vec();
    if closed && !pts.is_empty() {
        path.push(pts[0]);
    }
    let mut out = Vec::new();
    let mut cur: Vec<Pos2> = Vec::new();
    let (mut k, mut left) = (0usize, pattern[0]);
    let mut on = true;
    for w in path.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        let mut seg = (b - a).length();
        if seg <= 0.0 {
            continue;
        }
        let dir = (b - a) / seg;
        while seg > 0.0 {
            let step = left.min(seg);
            let next = a + dir * step;
            if on {
                if cur.is_empty() {
                    cur.push(a);
                }
                cur.push(next);
            }
            a = next;
            seg -= step;
            left -= step;
            if left <= 1e-6 {
                if on && cur.len() >= 2 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
                k = (k + 1) % pattern.len();
                left = pattern[k];
                on = !on;
            }
        }
    }
    if on && cur.len() >= 2 {
        out.push(cur);
    }
    out
}

/// 尖角（转角 > ~150°）处把折线断开（SVG `miterlimit` 4 的效果）。没有尖角时返回 `None`
/// （闭合线只有一个尖角时也要断开成一段开放折线，所以不能用"段数 > 1"判断）。
/// CPU 细分与 GPU 线段（`gpu::scene`）共用。
pub(crate) fn split_sharp(pts: &[Pos2], closed: bool) -> Option<Vec<Vec<Pos2>>> {
    let n = pts.len();
    let sharp = |i: usize| -> bool {
        let (prev, next) = match (i, closed) {
            (0, false) => return false,
            (0, true) => (pts[n - 1], pts[1]),
            (i, false) if i == n - 1 => return false,
            (i, true) if i == n - 1 => (pts[i - 1], pts[0]),
            (i, _) => (pts[i - 1], pts[i + 1]),
        };
        (pts[i] - prev)
            .normalized()
            .dot((next - pts[i]).normalized())
            < -0.85
    };
    let cuts: Vec<usize> = (0..n).filter(|&i| sharp(i)).collect();
    if !cuts.is_empty() {
        let mut segs: Vec<Vec<Pos2>> = Vec::new();
        if closed {
            for (k, &c) in cuts.iter().enumerate() {
                let end = cuts[(k + 1) % cuts.len()];
                let mut seg = vec![pts[c]];
                let mut i = c;
                loop {
                    i = (i + 1) % n;
                    seg.push(pts[i]);
                    if i == end {
                        break;
                    }
                }
                segs.push(seg);
            }
        } else {
            let mut start = 0;
            for &c in &cuts {
                segs.push(pts[start..=c].to_vec());
                start = c;
            }
            segs.push(pts[start..].to_vec());
        }
        return Some(segs);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 锯齿边界（类似国界）的大多边形：三角化不能退化成 O(n³)。
    fn jagged(n: usize) -> Vec<Pos2> {
        (0..n)
            .map(|i| {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                let r = if i % 2 == 0 { 100.0 } else { 93.0 };
                Pos2::new(r * a.cos(), r * a.sin())
            })
            .collect()
    }

    #[test]
    fn fill_polygon_feather_straddles_the_edge_for_both_windings() {
        // 羽化带以边为中心：不透明圈在内、透明圈在外（两种绕向，以及带洞环的洞）。
        let square = [
            pos2(0.0, 0.0),
            pos2(10.0, 0.0),
            pos2(10.0, 10.0),
            pos2(0.0, 10.0),
        ];
        let inside = |p: Pos2| p.x > 0.0 && p.x < 10.0 && p.y > 0.0 && p.y < 10.0;
        for pts in [square.to_vec(), square.iter().rev().copied().collect()] {
            let mut mesh = Mesh::default();
            fill_polygon(&mut mesh, &pts, |_| Color32::RED, 1.0);
            for v in &mesh.vertices[..2 * pts.len()] {
                assert_eq!(v.color != Color32::TRANSPARENT, inside(v.pos), "{v:?}");
            }
        }
        let hole = [
            pos2(3.0, 3.0),
            pos2(7.0, 3.0),
            pos2(7.0, 7.0),
            pos2(3.0, 7.0),
        ];
        let mut mesh = Mesh::default();
        let in_hole = |p: Pos2| p.x > 3.0 && p.x < 7.0 && p.y > 3.0 && p.y < 7.0;
        feather_ring(&mut mesh, &hole, Color32::RED, 0.5, true);
        for v in &mesh.vertices {
            assert_eq!(v.color == Color32::TRANSPARENT, in_hole(v.pos), "{v:?}");
        }
    }

    #[test]
    fn triangulate_covers_concave_polygon_with_n_minus_2_triangles() {
        let pts = jagged(64);
        let tris = triangulate(&pts);
        assert_eq!(tris.len(), 62);
        let area: f32 = tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| pts[i as usize]);
                ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0
            })
            .sum();
        assert!((area - signed_area(&pts).abs()).abs() < 1.0, "{area}");
    }

    #[test]
    fn triangulate_large_jagged_polygon_is_fast() {
        let pts = jagged(20_000);
        let t = std::time::Instant::now();
        let tris = triangulate(&pts);
        assert_eq!(tris.len(), 19_998);
        // debug 构建下也远低于 2 秒（旧的耳切在国界这类多边形上要数十秒）。
        assert!(
            t.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            t.elapsed()
        );
    }

    /// 面积图多边形：上边从左到右，下边从右到左。
    fn band(top: &[Pos2], bottom: &[Pos2]) -> Vec<Pos2> {
        top.iter().chain(bottom.iter().rev()).copied().collect()
    }

    /// 三角形（下标可指额外顶点）的面积和。
    fn band_area(pts: &[Pos2], extra: &[Pos2], tris: &[[u32; 3]]) -> f32 {
        let at = |i: u32| {
            let i = i as usize;
            if i < pts.len() {
                pts[i]
            } else {
                extra[i - pts.len()]
            }
        };
        tris.iter()
            .map(|t| {
                let [a, b, c] = t.map(at);
                ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0
            })
            .sum()
    }

    #[test]
    fn band_triangulation_tiles_area_polygon_without_overlap() {
        // 锯齿上边 + 平的下边，两端从基线起（首尾与下边重合的点）。
        let top: Vec<Pos2> = (0..200)
            .map(|i| pos2(i as f32 * 2.0, if i % 2 == 0 { 10.0 } else { 60.0 }))
            .collect();
        let bottom: Vec<Pos2> = (0..200).map(|i| pos2(i as f32 * 2.0, 100.0)).collect();
        let pts = band(&top, &bottom);
        let (extra, tris) = triangulate_band(&pts, &mut pts.clone()).expect("x 单调");
        // 面积之和等于多边形面积：铺满且不重叠（重叠会让半透明填充出现深色条纹）。
        let area = band_area(&pts, &extra, &tris);
        assert!((area - signed_area(&pts).abs()).abs() < 0.5, "{area}");
        assert!(tris.len() <= pts.len() * 2, "{}", tris.len());
    }

    #[test]
    fn band_triangulation_splits_where_area_crosses_baseline() {
        // 正负交替的面积：上边穿过基线，多边形自交成一串「8」字。
        let top: Vec<Pos2> = (0..101)
            .map(|i| pos2(i as f32 * 4.0, 50.0 + 40.0 * (i as f32 * 0.3).sin()))
            .collect();
        let bottom: Vec<Pos2> = (0..101).map(|i| pos2(i as f32 * 4.0, 50.0)).collect();
        let pts = band(&top, &bottom);
        let (extra, tris) = triangulate_band(&pts, &mut pts.clone()).expect("x 单调");
        // 期望面积：|上边 - 基线| 的积分（逐段按线性插值精确计算，含过零点）。
        let mut want = 0.0;
        for w in top.windows(2) {
            let (d0, d1, dx) = (w[0].y - 50.0, w[1].y - 50.0, w[1].x - w[0].x);
            want += if d0 * d1 >= 0.0 {
                (d0 + d1).abs() * dx / 2.0
            } else {
                (d0 * d0 + d1 * d1) / (d0 - d1).abs() * dx / 2.0
            };
        }
        let area = band_area(&pts, &extra, &tris);
        assert!((area - want).abs() < 0.5, "{area} vs {want}");
    }

    #[test]
    fn band_triangulation_handles_step_edges_and_rejects_non_monotone() {
        // 阶梯线（hv）：同一 x 上有竖直段，上下边点数不同。
        let mut top = Vec::new();
        for i in 0..50 {
            let y = if i % 3 == 0 {
                20.0
            } else {
                40.0 + i as f32 % 5.0
            };
            top.push(pos2(i as f32 * 8.0, y));
            top.push(pos2(i as f32 * 8.0 + 8.0, y));
        }
        let bottom = [pos2(0.0, 90.0), pos2(400.0, 90.0)];
        let pts = band(&top, &bottom);
        let (extra, tris) = triangulate_band(&pts, &mut pts.clone()).expect("x 单调");
        let area = band_area(&pts, &extra, &tris);
        assert!((area - signed_area(&pts).abs()).abs() < 0.5, "{area}");
        // 环形不是 x 单调：交给 earcut。
        assert!(triangulate_band(&jagged(64), &mut jagged(64)).is_none());
    }

    #[test]
    fn dense_spiky_area_fill_has_no_overlapping_interior_triangles() {
        // 每像素好几个点的尖刺：羽化内缩会让内圈点的 x 倒退（折叠）。重叠的三角形会让半透明
        // 填充出现深色竖纹，所以逐列看，内部三角形的竖直截面不能互相重叠。（内圈在最左端的尖刺上
        // 会自交成"8"字形，鞋带公式的面积在那里偏小，不能拿来比。）
        let top: Vec<Pos2> = (0..600)
            .map(|i| pos2(i as f32 * 0.3, if i % 3 == 0 { 10.0 } else { 80.0 }))
            .collect();
        let bottom: Vec<Pos2> = (0..600).map(|i| pos2(i as f32 * 0.3, 100.0)).collect();
        let pts = band(&top, &bottom);
        let mut mesh = Mesh::default();
        let interior = fill_polygon(&mut mesh, &pts, |_| Color32::WHITE, 1.0);
        let dx = 0.01;
        let cols = (180.0 / dx) as usize + 1;
        let mut spans: Vec<Vec<(f32, f32)>> = vec![Vec::new(); cols];
        for t in mesh.indices[interior].chunks_exact(3) {
            let v = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].pos);
            let (x0, x1) = (
                v.iter().map(|p| p.x).fold(f32::MAX, f32::min),
                v.iter().map(|p| p.x).fold(f32::MIN, f32::max),
            );
            for c in
                ((x0 / dx).ceil().max(0.0) as usize)..=((x1 / dx).floor() as usize).min(cols - 1)
            {
                let x = c as f32 * dx + dx * 0.5;
                if x > x1 {
                    continue;
                }
                // 三角形在 x 处的竖直截面。
                let mut ys = Vec::new();
                for k in 0..3 {
                    let (a, b) = (v[k], v[(k + 1) % 3]);
                    if (a.x <= x && x <= b.x || b.x <= x && x <= a.x) && a.x != b.x {
                        ys.push(a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x));
                    }
                }
                if let (Some(lo), Some(hi)) = (
                    ys.iter().copied().reduce(f32::min),
                    ys.iter().copied().reduce(f32::max),
                ) {
                    spans[c].push((lo, hi));
                }
            }
        }
        let (mut total, mut overlap) = (0.0f32, 0.0f32);
        for col in &mut spans {
            col.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut reach = f32::MIN;
            for &(lo, hi) in col.iter() {
                total += (hi - lo) * dx;
                overlap += (reach.min(hi) - lo).max(0.0) * dx;
                reach = reach.max(hi);
            }
        }
        assert!(total > 3000.0, "{total}");
        assert!(overlap < total * 1e-3, "overlap {overlap} of {total}");
    }

    #[test]
    fn band_triangulation_of_huge_area_is_linear() {
        let n = 200_000;
        let top: Vec<Pos2> = (0..n)
            .map(|i| {
                pos2(
                    i as f32 * 0.01,
                    50.0 + 40.0 * ((i * 7919 % 1000) as f32 / 1000.0),
                )
            })
            .collect();
        let bottom: Vec<Pos2> = (0..n).map(|i| pos2(i as f32 * 0.01, 95.0)).collect();
        let pts = band(&top, &bottom);
        let t = std::time::Instant::now();
        let (_, tris) = triangulate_band(&pts, &mut pts.clone()).expect("x 单调");
        assert!(tris.len() >= pts.len() - 2);
        // debug 构建下也是毫秒级（earcut 在这类长条多边形上是平方级）。
        assert!(
            t.elapsed() < std::time::Duration::from_millis(500),
            "{:?}",
            t.elapsed()
        );
    }

    /// 网格里不透明三角形覆盖的面积（羽化边带是半透明的，只计不透明顶点组成的三角形）。
    fn opaque_area(mesh: &Mesh) -> f32 {
        mesh.indices
            .chunks_exact(3)
            .filter(|t| {
                t.iter()
                    .all(|&i| mesh.vertices[i as usize].color.a() == 255)
            })
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].pos);
                ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0
            })
            .sum()
    }

    fn square(x: f32, y: f32, s: f32) -> Vec<Pos2> {
        vec![
            Pos2::new(x, y),
            Pos2::new(x + s, y),
            Pos2::new(x + s, y + s),
            Pos2::new(x, y + s),
        ]
    }

    #[test]
    fn fill_rings_keeps_separate_polygons_apart_and_cuts_holes() {
        // 两个分开的方块（MultiPolygon）+ 第一个方块里的洞：面积 = 100² - 20² + 50²。
        let rings = [
            square(0.0, 0.0, 100.0),
            square(200.0, 0.0, 50.0),
            square(40.0, 40.0, 20.0),
        ];
        let mut mesh = Mesh::default();
        fill_rings(&mut mesh, &rings, Color32::RED, 0.0);
        let area = opaque_area(&mesh);
        assert!((area - (10_000.0 - 400.0 + 2_500.0)).abs() < 1.0, "{area}");
    }

    #[test]
    fn multiline_text_uses_line_height_when_set() {
        let ctx = egui::Context::default();
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        let tops = |lh: Option<f64>| {
            let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 400.0));
            let mut canvas = TessSink::new(&ctx, TextMetrics::default(), 1.0, rect);
            canvas.with_line_height(lh, |c| {
                c.text(
                    "a\nb",
                    pos2(100.0, 100.0),
                    10.0,
                    Color32::BLACK,
                    vec2(0.0, 0.0),
                    0.0,
                    false,
                );
            });
            assert_eq!(canvas.line_height, None, "restored after the call");
            canvas
                .finish()
                .iter()
                .filter_map(|(_, s)| match s {
                    Shape::Text(t) => Some(t.pos.y),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let default = tops(None);
        let tall = tops(Some(30.0));
        assert_eq!(default.len(), 2);
        assert!((default[1] - default[0] - 12.0).abs() < 0.01, "{default:?}");
        assert!((tall[1] - tall[0] - 30.0).abs() < 0.01, "{tall:?}");
    }
}
