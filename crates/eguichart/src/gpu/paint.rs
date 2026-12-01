//! GPU 颜料表（docs/eguichart-gpu-design.md §3.4 渐变 / 图案两行，P4）：后台编译时把 [`GpuFill`] 翻译成
//! 片元着色器查的几张纹理，上传时建成场景的 group 1 bind group（`paint.wgsl`）。
//!
//! | 纹理 | 格式 | 内容 |
//! |---|---|---|
//! | 颜料记录 `paint_table` | RGBA32F，宽 1024 | 每个着色图元一条记录（8 texel）：种类、LUT 行、整体不透明度、渐变几何（包围盒换算好的方向 / 圆心 / 半径 / 起始角）、图案单元（原点、旋转、尺寸、重复、底色、平均色、图形范围、图集位置） |
//! | 图案图形 `paint_shapes` | RGBA32F，宽 1024 | 每个图形 4 texel：种类（圆 / 矩形 / 线段）、描边宽、同一条路径的后续段标记、几何、填充色、描边色（预乘 sRGB） |
//! | 渐变 LUT `paint_lut` | RGBA8，256 × 行数 | 每个渐变一行（相同色标共用）：`Gradient::at(stops, k / 255)` 的未预乘 sRGB；片元在相邻两格之间线性插值再预乘（与 CPU 路径的 `lerp_color` 同一颜色空间） |
//! | 图片图集 `paint_atlas` | RGBA8 | 图片图案（`p(a)url`）的像素，按行装箱；片元按单元取模、双线性（预乘后插值） |
//!
//! 记录按图元各一条（包围盒不同），LUT 行与图案图形按颜料共用。图片还没就绪、表满时 [`PaintTable::add`]
//! 返回 `None`，调用方改画 CPU 路径的图元（代表色）。
//!
//! 表的存储、LUT 去重、图集装箱与上传在 [`vizgpu::paint::PaintTable`]（与其他画家共用）；这里只有 G2 颜料
//! （[`GpuFill`]：渐变、termchart 纹理、图案）到记录 / 图形的翻译，以及按纹理共用的图案缓存。

use crate::canvas::Gradient;
use crate::fill::{FillKind, GpuFill};
use egui::{Color32, Rect, pos2, vec2};
use std::collections::HashMap;
use std::sync::Arc;
use termchart::image::ImageStore;
use termchart::texture::{Pattern, PatternShape, Stop, Texture};
use vizgpu::paint::MAX_ROWS;
pub use vizgpu::paint::{LUT_WIDTH, RECORD_TEXELS, SHAPE_TEXELS, TABLE_WIDTH};
use vizgpu::paint::{
    kind::{CONIC as KIND_CONIC, IMAGE as KIND_IMAGE, LINEAR as KIND_LINEAR},
    kind::{PATTERN as KIND_PATTERN, RADIAL as KIND_RADIAL},
    shape_kind::{CIRCLE as SHAPE_CIRCLE, RECT as SHAPE_RECT, SEGMENT as SHAPE_SEGMENT},
};

/// 一个图案（按 `Arc<Texture>` 共用）：图形范围、平均色、图集位置。
#[derive(Clone, Copy)]
struct PatternEntry {
    shapes: [u32; 2],
    average: [f32; 4],
    background: [f32; 4],
    atlas: Option<[u32; 2]>,
    size: [f32; 2],
}

/// 颜料统计（测试与日志）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PaintStats {
    /// 颜料记录数（着色图元数）。
    pub records: usize,
    /// 渐变 LUT 行数。
    pub gradients: usize,
    /// 不同的图案数（含图片图案；内容相同的共用）。
    pub patterns: usize,
    /// 图案图形数。
    pub shapes: usize,
    /// 图集里的图片数。
    pub images: usize,
}

/// 后台编译的颜料表（CPU 侧）。
#[derive(Default)]
pub struct PaintTable {
    /// 记录、图形、LUT、图集的存储（vizgpu，共用的格式）。
    tables: vizgpu::paint::PaintTable,
    /// 纹理指针 → 已写进图形表 / 图集的图案。
    patterns: HashMap<usize, PatternEntry>,
    /// 图片图案的纹理（`with_images` 的结果；保持 `Arc` 存活，键才稳定）。
    keep: Vec<Arc<Texture>>,
    /// 不同的图案数。
    distinct: usize,
    /// 每条记录的来源（颜料、包围盒、不透明度）：[`PaintTable::relative_key`] 用。
    sources: Vec<(GpuFill, Rect, f32)>,
}

/// 预乘 sRGB（0..=1）。
fn premul(c: termchart::color::Rgb, a: f64) -> [f32; 4] {
    let a = a.clamp(0.0, 1.0) as f32;
    [
        f32::from(c.0) / 255.0 * a,
        f32::from(c.1) / 255.0 * a,
        f32::from(c.2) / 255.0 * a,
        a,
    ]
}

impl PaintTable {
    /// 统计。
    pub fn stats(&self) -> PaintStats {
        PaintStats {
            records: self.tables.record_count() as usize,
            gradients: self.tables.gradient_count(),
            patterns: self.distinct,
            shapes: self.tables.shape_count(),
            images: self.tables.image_count(),
        }
    }

    /// 没有记录、图片图集也空（实色字形只用图集里的覆盖率块、没有记录，§2.25：这时也要上传）。
    /// 例：只有实色动画文字的场景 → `false`；什么颜料都没有 → `true`。
    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
    }

    /// 记录数（下一条记录的下标）。
    ///
    /// 例：加过 3 条记录 → `3`。
    pub fn record_count(&self) -> u32 {
        self.tables.record_count()
    }
}

/// 动画中按当前包围盒重算颜料记录几何（`anim_paint.wgsl` 的模式与参数；§2.22）：`(模式, 参数)`。
/// 模式 1 = `Gradient::Linear`（参数：方向 cos、sin），2 = 纹理线性渐变（cos、sin），3 = `Gradient::Radial`（圆心比例
/// x、y，半径比例），4 = 纹理径向渐变（圆心比例 x、y，半径；< 0 表示取最远的角），5 = conic（圆心比例 x、y，起始角），
/// 6 = 图案（单元原点跟包围盒左上角；参数是记录里的旋转 cos、sin）。与 [`PaintTable::record`] 的几何部分一一对应。
///
/// 例：`l(90) 0:#f00 1:#00f` → `Some((1, [0.0, 1.0, 0, 0]))`；纯色 → `None`。
pub fn anim_params(fill: &GpuFill) -> Option<(u32, [f32; 4])> {
    match &fill.kind {
        FillKind::Gradient(Gradient::Linear(deg, _)) => {
            let (s, c) = deg.to_radians().sin_cos();
            Some((1, [c, s, 0.0, 0.0]))
        }
        FillKind::Gradient(Gradient::Radial(center, r, _)) => {
            Some((3, [center.x, center.y, *r, 0.0]))
        }
        FillKind::Conic { center, start, .. } => Some((5, [center.x, center.y, *start, 0.0])),
        FillKind::Texture(t) => match &**t {
            Texture::Linear { angle, .. } => {
                let (s, c) = (angle.to_radians() as f32).sin_cos();
                Some((2, [c, s, 0.0, 0.0]))
            }
            Texture::Radial { cx, cy, r, .. } => Some((
                4,
                [*cx as f32, *cy as f32, r.map_or(-1.0, |v| v as f32), 0.0],
            )),
            Texture::Pattern(p) => {
                let (s, c) = (-p.rotate as f32).sin_cos();
                Some((6, [c, s, 0.0, 0.0]))
            }
        },
        #[allow(unreachable_patterns)]
        _ => None,
    }
}

impl PaintTable {
    /// 加一条颜料记录：`bbox` 是颜料的参照包围盒（局部坐标），`alpha` 是 sink 的整体不透明度。
    /// 返回记录号 + 1（0 表示"不着色"）；图片还没就绪、表满时返回 `None`。
    pub fn add(
        &mut self,
        fill: &GpuFill,
        bbox: Rect,
        alpha: f32,
        images: Option<&ImageStore>,
    ) -> Option<u32> {
        if self.tables.records_full()
            || !bbox.min.x.is_finite()
            || !bbox.min.y.is_finite()
            || !bbox.max.x.is_finite()
            || !bbox.max.y.is_finite()
        {
            return None;
        }
        let rec = self.record(fill, bbox, alpha, images)?;
        let id = self.tables.push_record(&rec);
        self.sources.push((fill.clone(), bbox, alpha));
        Some(id + 1)
    }

    /// 记录 `paint`（记录号 + 1）平移到以 `origin` 为原点时的内容（效果图集按内容共用区域的键；§2.21）：
    /// 位置相关的项按平移后的包围盒重新算，浮点去掉末 8 位尾数（平移的舍入误差），接近 0 的取 0。
    pub fn relative_key(
        &mut self,
        paint: u32,
        origin: egui::Pos2,
        images: Option<&ImageStore>,
    ) -> Option<Vec<u32>> {
        let (fill, bbox, alpha) = self.sources.get(paint.checked_sub(1)? as usize)?.clone();
        let rec = self.record(&fill, bbox.translate(-origin.to_vec2()), alpha, images)?;
        Some(
            rec.iter()
                .flatten()
                .map(|&v| {
                    if v.abs() < 1e-4 {
                        0
                    } else {
                        v.to_bits().wrapping_add(0x80) & !0xFF
                    }
                })
                .collect(),
        )
    }

    fn record(
        &mut self,
        fill: &GpuFill,
        bbox: Rect,
        alpha: f32,
        images: Option<&ImageStore>,
    ) -> Option<[[f32; 4]; RECORD_TEXELS as usize]> {
        let alpha = (alpha * fill.opacity).clamp(0.0, 1.0);
        let (w, h) = (bbox.width().max(0.0), bbox.height().max(0.0));
        let mut rec = [[0.0f32; 4]; RECORD_TEXELS as usize];
        match &fill.kind {
            FillKind::Gradient(Gradient::Linear(deg, stops)) => {
                // 与 `Gradient::color` 相同：投影到方向上，按包围盒四角在该方向的范围归一化。
                let (s, c) = deg.to_radians().sin_cos();
                let dir = vec2(c, s);
                let proj = [
                    bbox.left_top(),
                    bbox.right_top(),
                    bbox.left_bottom(),
                    bbox.right_bottom(),
                ]
                .map(|q| q.to_vec2().dot(dir));
                let lo = proj.iter().copied().fold(f32::MAX, f32::min);
                let hi = proj.iter().copied().fold(f32::MIN, f32::max);
                let span = (hi - lo).max(1e-6);
                rec[0] = [KIND_LINEAR, self.lut_row(stops)? as f32, alpha, 0.0];
                rec[1] = [dir.x / span, dir.y / span, -lo / span, 0.0];
            }
            FillKind::Gradient(Gradient::Radial(center, r, stops)) => {
                let c = pos2(bbox.min.x + center.x * w, bbox.min.y + center.y * h);
                let radius = r * w.max(h).max(1e-6);
                rec[0] = [KIND_RADIAL, self.lut_row(stops)? as f32, alpha, 0.0];
                rec[1] = [c.x, c.y, 1.0 / radius.max(1e-6), 0.0];
            }
            FillKind::Conic {
                center,
                start,
                stops,
            } => {
                let c = pos2(bbox.min.x + center.x * w, bbox.min.y + center.y * h);
                rec[0] = [KIND_CONIC, self.lut_row(stops)? as f32, alpha, 0.0];
                rec[1] = [c.x, c.y, *start, 0.0];
            }
            FillKind::Texture(t) => match &**t {
                // termchart（G）的语义：线性渐变以包围盒中心为 0.5，长度是包围盒在方向上的投影。
                Texture::Linear { angle, stops } => {
                    let (s, c) = (angle.to_radians() as f32).sin_cos();
                    let len = (w * c).abs() + (h * s).abs();
                    let row = self.lut_row(&tc_stops(stops))? as f32;
                    rec[0] = [KIND_LINEAR, row, alpha, 0.0];
                    rec[1] = if len <= 1e-6 {
                        [0.0, 0.0, 1.0, 0.0]
                    } else {
                        let m = bbox.center();
                        [c / len, s / len, 0.5 - (m.x * c + m.y * s) / len, 0.0]
                    };
                }
                Texture::Radial { cx, cy, r, stops } => {
                    let o = pos2(bbox.min.x + *cx as f32 * w, bbox.min.y + *cy as f32 * h);
                    let far = r.map(|v| v as f32).unwrap_or_else(|| {
                        [
                            bbox.left_top(),
                            bbox.right_top(),
                            bbox.left_bottom(),
                            bbox.right_bottom(),
                        ]
                        .iter()
                        .map(|q| (*q - o).length())
                        .fold(0.0, f32::max)
                    });
                    let row = self.lut_row(&tc_stops(stops))? as f32;
                    rec[0] = [KIND_RADIAL, row, alpha, 0.0];
                    rec[1] = if far <= 1e-6 {
                        // 退化：整块取末端色（t 远大于 1）。
                        [o.x, o.y, 1e6, 0.0]
                    } else {
                        [o.x, o.y, 1.0 / far, 0.0]
                    };
                }
                Texture::Pattern(_) => {
                    let entry = self.pattern(t, images)?;
                    let Texture::Pattern(p) = &**t else {
                        unreachable!()
                    };
                    let (s, c) = (-p.rotate as f32).sin_cos();
                    let kind = if entry.atlas.is_some() {
                        KIND_IMAGE
                    } else {
                        KIND_PATTERN
                    };
                    rec[0] = [kind, 0.0, alpha, 0.0];
                    rec[1] = [bbox.min.x, bbox.min.y, c, s];
                    rec[2] = [
                        entry.size[0],
                        entry.size[1],
                        f32::from(u8::from(p.repeat_x)),
                        f32::from(u8::from(p.repeat_y)),
                    ];
                    rec[3] = [entry.shapes[0] as f32, entry.shapes[1] as f32, 0.0, 0.0];
                    rec[4] = entry.background;
                    rec[5] = entry.average;
                    let a = entry.atlas.unwrap_or([0, 0]);
                    rec[6] = [a[0] as f32, a[1] as f32, 0.0, 0.0];
                }
            },
        }
        Some(rec)
    }

    /// 渐变 LUT 的行（相同色标共用一行）。
    fn lut_row(&mut self, stops: &[(f32, Color32)]) -> Option<u32> {
        self.tables.lut_row(stops, |t| Gradient::at(stops, t))
    }

    /// 图案（按纹理共用）：图形表、平均色、图集。图片还没就绪时返回 `None`。
    fn pattern(&mut self, t: &Arc<Texture>, images: Option<&ImageStore>) -> Option<PatternEntry> {
        let key = Arc::as_ptr(t) as usize;
        if let Some(e) = self.patterns.get(&key) {
            return Some(*e);
        }
        // 每个图元的纹理是各自解析的（不同的 `Arc`）：内容相同的共用一份图形（只比最近的若干个，避免平方级）。
        if let Some(e) = self
            .keep
            .iter()
            .rev()
            .take(64)
            .find(|k| ***k == **t)
            .and_then(|k| self.patterns.get(&(Arc::as_ptr(k) as usize)).copied())
        {
            self.patterns.insert(key, e);
            self.keep.push(t.clone());
            return Some(e);
        }
        let resolved = Texture::with_images(t, images)?;
        let Texture::Pattern(p) = &*resolved else {
            return None;
        };
        if !(p.width > 0.0 && p.height > 0.0 && p.width.is_finite() && p.height.is_finite()) {
            return None;
        }
        let image = match p.shapes.as_slice() {
            [
                PatternShape::Image {
                    image: Some(img), ..
                },
            ] => Some(img.image.clone()),
            [PatternShape::Image { .. }] => return None,
            _ => None,
        };
        let atlas = match &image {
            Some(img) => {
                Some(
                    self.tables
                        .atlas_add(img.id, img.width, img.height, img.rgba.as_ref())?,
                )
            }
            None => None,
        };
        let start = self.tables.shape_texels() / SHAPE_TEXELS;
        if image.is_none() {
            for shape in &p.shapes {
                self.push_shape(shape);
            }
        }
        let end = self.tables.shape_texels() / SHAPE_TEXELS;
        if self.tables.shape_texels() > TABLE_WIDTH * MAX_ROWS {
            return None;
        }
        let background = p.background.map_or([0.0; 4], |(c, a)| premul(c, a));
        let entry = PatternEntry {
            shapes: [start, end - start],
            average: average(p, image.as_deref()),
            background,
            atlas,
            size: [p.width as f32, p.height as f32],
        };
        self.patterns.insert(key, entry);
        self.distinct += 1;
        // 键是指针：保持原纹理存活（编译期间 IR 持有它，这里再持有一份以防万一）。
        self.keep.push(t.clone());
        Some(entry)
    }

    fn push_shape(&mut self, shape: &PatternShape) {
        let stroke_of = |s: &Option<(termchart::color::Rgb, f64, f64)>| {
            s.map_or(([0.0; 4], 0.0), |(c, a, w)| (premul(c, a), w as f32))
        };
        match shape {
            PatternShape::Circle {
                cx,
                cy,
                r,
                fill,
                stroke,
            } => {
                let (sc, sw) = stroke_of(stroke);
                self.tables.push_shape([
                    [SHAPE_CIRCLE, sw, 0.0, 0.0],
                    [*cx as f32, *cy as f32, *r as f32, 0.0],
                    fill.map_or([0.0; 4], |(c, a)| premul(c, a)),
                    sc,
                ]);
            }
            PatternShape::Rect {
                x,
                y,
                w,
                h,
                fill,
                stroke,
            } => {
                let (sc, sw) = stroke_of(stroke);
                self.tables.push_shape([
                    [SHAPE_RECT, sw, 0.0, 0.0],
                    [*x as f32, *y as f32, *w as f32, *h as f32],
                    fill.map_or([0.0; 4], |(c, a)| premul(c, a)),
                    sc,
                ]);
            }
            PatternShape::Path { segments, stroke } => {
                let sc = premul(stroke.0, stroke.1);
                for (i, (a, b)) in segments.iter().enumerate() {
                    self.tables.push_shape([
                        [
                            SHAPE_SEGMENT,
                            stroke.2 as f32,
                            f32::from(u8::from(i > 0)),
                            0.0,
                        ],
                        [a.0 as f32, a.1 as f32, b.0 as f32, b.1 as f32],
                        [0.0; 4],
                        sc,
                    ]);
                }
            }
            PatternShape::Image { .. } => {}
        }
    }

    /// 一块字形覆盖率放进图片图集（着色文字，§2.24；`glyphs.wgsl` 按图集像素坐标双线性取 alpha）。
    /// `key` 是字体图集里的像素块（左、上、宽、高），相同的块共用；`alpha` 是这块的覆盖率（行优先，
    /// 宽 × 高）。返回块在图片图集里的左上角；图集满时 `None`。
    ///
    /// 例：`glyph([10, 20, 8, 12], &[..96 个字节])` → `Some([x, y])`，同一个 `key` 再调 → 同一个位置。
    pub fn glyph(&mut self, key: [u32; 4], alpha: impl FnOnce() -> Vec<u8>) -> Option<[u32; 2]> {
        self.tables.glyph(key, alpha)
    }

    /// 上传成纹理并建 bind group（后台线程）。`storage`：颜料表要能被计算着色器写（动画中按当前包围盒重算
    /// 记录，§2.22），这时也返回颜料表的视图。
    ///
    /// 例：`upload(gpu, false)` → `(bind group, 字节数, None)`；`upload(gpu, true)` → 第三项是颜料表视图。
    pub fn upload(
        &self,
        gpu: &super::ChartGpu,
        storage: bool,
    ) -> (wgpu::BindGroup, u64, Option<wgpu::TextureView>) {
        self.tables.upload(gpu, storage)
    }
}

/// termchart 色标 → 颜色色标（预乘；alpha 不同的段按 canvas 的未预乘插值细分，见
/// [`crate::canvas::unmultiplied_stops`]）。例：白 α0 → 蓝 α1 两个色标 → 17 个，中点是淡蓝而不是暗蓝。
fn tc_stops(stops: &[Stop]) -> Vec<(f32, Color32)> {
    let raw: Vec<(f32, [u8; 3], f64)> = stops
        .iter()
        .map(|s| {
            let c = s.color;
            (s.offset as f32, [c.0, c.1, c.2], s.alpha)
        })
        .collect();
    crate::canvas::unmultiplied_stops(&raw)
}
/// 图案单元的平均色（预乘）：单元比 2 个物理像素还小时片元直接用它（逐像素取样只剩摩尔纹）。
fn average(p: &Pattern, image: Option<&termchart::image::LoadedImage>) -> [f32; 4] {
    if let Some(img) = image {
        let Some(rgba) = &img.rgba else {
            return [0.0; 4];
        };
        let mut sum = [0.0f64; 4];
        for px in rgba.chunks_exact(4) {
            let a = f64::from(px[3]) / 255.0;
            for k in 0..3 {
                sum[k] += f64::from(px[k]) / 255.0 * a;
            }
            sum[3] += a;
        }
        let n = (rgba.len() / 4).max(1) as f64;
        return sum.map(|v| (v / n) as f32);
    }
    const N: usize = 16;
    let mut sum = [0.0f64; 4];
    for j in 0..N {
        for i in 0..N {
            let u = (i as f64 + 0.5) / N as f64 * p.width;
            let v = (j as f64 + 0.5) / N as f64 * p.height;
            let c = pattern_at(p, u, v);
            for k in 0..4 {
                sum[k] += f64::from(c[k]);
            }
        }
    }
    sum.map(|v| (v / (N * N) as f64) as f32)
}

/// 单元坐标处的颜色（预乘；与 `paint.wgsl` 相同的合成：底色 → 各图形按顺序 over，同一路径的线段取并），
/// 不抗锯齿。只用来算平均色。
pub fn pattern_at(p: &Pattern, u: f64, v: f64) -> [f32; 4] {
    let over = |dst: [f32; 4], src: [f32; 4]| -> [f32; 4] {
        let k = 1.0 - src[3];
        [
            src[0] + dst[0] * k,
            src[1] + dst[1] * k,
            src[2] + dst[2] * k,
            src[3] + dst[3] * k,
        ]
    };
    let mut col = p.background.map_or([0.0; 4], |(c, a)| premul(c, a));
    let offsets = [-1.0, 0.0, 1.0];
    let hit = |f: &dyn Fn(f64, f64) -> bool| {
        offsets.iter().any(|ox| {
            offsets
                .iter()
                .any(|oy| f(u + ox * p.width, v + oy * p.height))
        })
    };
    for shape in &p.shapes {
        match shape {
            PatternShape::Circle {
                cx,
                cy,
                r,
                fill,
                stroke,
            } => {
                if let Some((c, a)) = fill
                    && hit(&|x, y| (x - cx).hypot(y - cy) <= *r)
                {
                    col = over(col, premul(*c, *a));
                }
                if let Some((c, a, w)) = stroke
                    && hit(&|x, y| ((x - cx).hypot(y - cy) - r).abs() <= w / 2.0)
                {
                    col = over(col, premul(*c, *a));
                }
            }
            PatternShape::Rect {
                x: rx,
                y: ry,
                w,
                h,
                fill,
                stroke,
            } => {
                let inside = |x: f64, y: f64, g: f64| {
                    x >= rx - g && x <= rx + w + g && y >= ry - g && y <= ry + h + g
                };
                if let Some((c, a)) = fill
                    && hit(&|x, y| inside(x, y, 0.0))
                {
                    col = over(col, premul(*c, *a));
                }
                if let Some((c, a, lw)) = stroke
                    && hit(&|x, y| inside(x, y, lw / 2.0) && !inside(x, y, -lw / 2.0))
                {
                    col = over(col, premul(*c, *a));
                }
            }
            PatternShape::Path { segments, stroke } => {
                if hit(&|x, y| {
                    segments
                        .iter()
                        .any(|&(a, b)| segment_distance((x, y), a, b) <= stroke.2 / 2.0)
                }) {
                    col = over(col, premul(stroke.0, stroke.1));
                }
            }
            PatternShape::Image { .. } => {}
        }
    }
    col
}

fn segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= 1e-12 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}
