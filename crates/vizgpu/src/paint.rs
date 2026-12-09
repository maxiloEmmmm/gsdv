//! 颜料表（group 1，`paint.wgsl`）：片元着色器查的四张纹理与它们的 CPU 侧缓冲。
//!
//! | 纹理 | 格式 | 内容 |
//! |---|---|---|
//! | 颜料记录 `paint_table` | RGBA32F，宽 [`TABLE_WIDTH`] | 每个着色图元一条记录（[`RECORD_TEXELS`] 个 texel，[`Record`]）：种类（[`kind`]）、LUT 行、整体不透明度、渐变几何、图案单元 |
//! | 图案图形 `paint_shapes` | RGBA32F，宽 [`TABLE_WIDTH`] | 每个图形 [`SHAPE_TEXELS`] 个 texel：种类（[`shape_kind`]）、描边宽、同一路径的后续段标记、几何、填充色、描边色（预乘 sRGB） |
//! | 渐变 LUT `paint_lut` | RGBA8，[`LUT_WIDTH`] × 行数 | 每个渐变一行（相同色标共用）：未预乘 sRGB，片元在相邻两格之间线性插值再预乘 |
//! | 图片图集 `paint_atlas` | RGBA8 | 图片图案与着色文字的字形覆盖率，按行装箱 |
//!
//! 这里只管表的存储、去重、装箱与上传；"一种颜料怎样写成一条记录"由画家决定（eguichart 把 G2 的渐变 / 图案
//! 翻译成记录，`eguichart::gpu::paint`）。实例里的 `paint` 字 = 记录号 + 1（0 = 实色）。

use crate::context::VizGpu;
use egui::Color32;
use std::collections::HashMap;
use std::sync::Arc;

/// 记录表、图形表的纹理宽（texel）。
pub const TABLE_WIDTH: u32 = 1024;
/// 每条颜料记录的 texel 数。
pub const RECORD_TEXELS: u32 = 8;
/// 每个图案图形的 texel 数。
pub const SHAPE_TEXELS: u32 = 4;
/// LUT 每行的格数。
pub const LUT_WIDTH: u32 = 256;
/// 图集宽（像素）。
pub const ATLAS_WIDTH: u32 = 4096;
/// 记录 / 图形表最多的 texel 行数（8192 是常见的纹理边长上限）。
pub const MAX_ROWS: u32 = 8192;

/// 一条颜料记录（[`RECORD_TEXELS`] 个 RGBA32F texel；布局见 `paint.wgsl`）。
pub type Record = [[f32; 4]; RECORD_TEXELS as usize];

/// 着色器虚线的记录（[`crate::instance::segment_flags::DASH`]，`segments.wgsl` 的 `seg_dash`）：第一个 texel 是
/// `[实长, 空长, 速度, 0]`（局部单位、局部单位 / 秒），其余为 0。不经 `paint_fill`，只由线段的虚线读。
///
/// 例：`dash_record(9.0, 5.0, 45.0)[0]` → `[9.0, 5.0, 45.0, 0.0]`。
pub fn dash_record(on: f32, off: f32, speed: f32) -> Record {
    let mut r = [[0.0; 4]; RECORD_TEXELS as usize];
    r[0] = [on, off, speed, 0.0];
    r
}

/// 颜料种类（记录第 0 个 texel 的 x；`paint.wgsl` 的 `kind`）。
pub mod kind {
    /// 线性渐变。
    pub const LINEAR: f32 = 1.0;
    /// 径向渐变。
    pub const RADIAL: f32 = 2.0;
    /// 锥形（conic）渐变。
    pub const CONIC: f32 = 3.0;
    /// 矢量图案（图形表里的圆 / 矩形 / 线段）。
    pub const PATTERN: f32 = 4.0;
    /// 图片图案（图集里的像素）。
    pub const IMAGE: f32 = 5.0;
}

/// 图案图形种类（图形第 0 个 texel 的 x）。
pub mod shape_kind {
    /// 圆。
    pub const CIRCLE: f32 = 1.0;
    /// 矩形。
    pub const RECT: f32 = 2.0;
    /// 线段（路径的一段）。
    pub const SEGMENT: f32 = 3.0;
}

/// 图集里的一张图：宽、左上角、高、像素（RGBA8，行优先）。
type AtlasEntry = (u32, [u32; 2], u32, Arc<[u8]>);

/// 颜料表的 CPU 侧缓冲（后台编译时填，[`PaintTable::upload`] 上传）。
#[derive(Default)]
pub struct PaintTable {
    /// 记录 texel（每条 [`RECORD_TEXELS`] 个）。
    records: Vec<[f32; 4]>,
    /// 图形 texel（每个 [`SHAPE_TEXELS`] 个）。
    shapes: Vec<[f32; 4]>,
    /// LUT 格（每行 [`LUT_WIDTH`] 个）。
    lut: Vec<[u8; 4]>,
    /// 色标 → LUT 行（相同色标共用一行）。
    lut_rows: HashMap<Vec<u32>, u32>,
    /// 图集里的图。
    atlas: Vec<AtlasEntry>,
    /// 图的 id → 图集位置（相同的图共用）。
    atlas_pos: HashMap<u64, [u32; 2]>,
    /// 装箱游标：当前行的 x、行顶 y、行高。
    shelf: [u32; 3],
}

impl PaintTable {
    /// 记录数（下一条记录的下标）。
    ///
    /// 例：加过 3 条记录 → `3`。
    pub fn record_count(&self) -> u32 {
        self.records.len() as u32 / RECORD_TEXELS
    }

    /// 记录表满了（再加会超过 [`TABLE_WIDTH`] × [`MAX_ROWS`] texel）。
    ///
    /// 例：空表 → `false`；放了 1 048 576 条 → `true`。
    pub fn records_full(&self) -> bool {
        let max_records = (TABLE_WIDTH * MAX_ROWS / RECORD_TEXELS) as usize;
        self.records.len() / RECORD_TEXELS as usize >= max_records
    }

    /// 追加一条记录，返回它的记录号（实例里写记录号 + 1）。调用方先查 [`PaintTable::records_full`]。
    ///
    /// 例：空表 `push_record(&rec)` → `0`，再一次 → `1`。
    pub fn push_record(&mut self, rec: &Record) -> u32 {
        let id = self.record_count();
        self.records.extend_from_slice(rec);
        id
    }

    /// 图形表已用的 texel 数（满的判据：超过 [`TABLE_WIDTH`] × [`MAX_ROWS`]）。
    ///
    /// 例：放了 2 个图形 → `8`。
    pub fn shape_texels(&self) -> u32 {
        self.shapes.len() as u32
    }

    /// 追加一个图案图形（[`shape_kind`] 与几何、颜色；布局见 `paint.wgsl`）。
    ///
    /// 例：`push_shape([[CIRCLE, 0, 0, 0], [cx, cy, r, 0], fill, stroke])` → `shape_texels()` 加 4。
    pub fn push_shape(&mut self, texels: [[f32; 4]; SHAPE_TEXELS as usize]) {
        self.shapes.extend_from_slice(&texels);
    }

    /// 渐变 LUT 的行（相同色标共用一行）：`at(t)`（t ∈ [0, 1]）给出这一格的颜色，存成未预乘 sRGB。
    /// 色标为空或 LUT 满时返回 `None`。
    ///
    /// 例：`lut_row(&[(0.0, RED), (1.0, BLUE)], |t| lerp(t))` → `Some(0)`，同样的色标再调 → `Some(0)`。
    pub fn lut_row(
        &mut self,
        stops: &[(f32, Color32)],
        at: impl Fn(f32) -> Color32,
    ) -> Option<u32> {
        if stops.is_empty() {
            return None;
        }
        let key: Vec<u32> = stops
            .iter()
            .flat_map(|(t, c)| [t.to_bits(), u32::from_le_bytes(c.to_array())])
            .collect();
        if let Some(row) = self.lut_rows.get(&key) {
            return Some(*row);
        }
        let row = self.lut.len() as u32 / LUT_WIDTH;
        if row >= MAX_ROWS {
            return None;
        }
        for k in 0..LUT_WIDTH {
            let c = at(k as f32 / (LUT_WIDTH - 1) as f32);
            self.lut.push(c.to_srgba_unmultiplied());
        }
        self.lut_rows.insert(key, row);
        Some(row)
    }

    /// 渐变 LUT 的行数。例：两种色标 → `2`。
    pub fn gradient_count(&self) -> usize {
        self.lut.len() / LUT_WIDTH as usize
    }

    /// 图形数。例：一个圆加一个矩形 → `2`。
    pub fn shape_count(&self) -> usize {
        self.shapes.len() / SHAPE_TEXELS as usize
    }

    /// 图集里的图数。例：一张图片、两个字形块 → `3`。
    pub fn image_count(&self) -> usize {
        self.atlas.len()
    }

    /// 没有记录、图片图集也空（实色字形只用图集里的覆盖率块、没有记录，这时也要上传）。
    /// 例：只有实色字形 → `false`；什么都没有 → `true`。
    pub fn is_empty(&self) -> bool {
        self.records.is_empty() && self.atlas.is_empty()
    }

    /// 一块字形覆盖率放进图片图集（着色文字；`glyphs.wgsl` 按图集像素坐标双线性取 alpha）。
    /// `key` 是字体图集里的像素块（左、上、宽、高），相同的块共用；`alpha` 是这块的覆盖率（行优先，
    /// 宽 × 高）。返回块在图片图集里的左上角；图集满时 `None`。
    ///
    /// 例：`glyph([10, 20, 8, 12], || vec![..96 个字节])` → `Some([x, y])`，同一个 `key` 再调 → 同一个位置。
    pub fn glyph(&mut self, key: [u32; 4], alpha: impl FnOnce() -> Vec<u8>) -> Option<[u32; 2]> {
        // 字形块与图片共用 `atlas_pos`：键的高位标记成字形（图片 id 是内容哈希，碰撞概率可忽略）。
        let id = 0xf000_0000_0000_0000
            | u64::from(key[0])
            | u64::from(key[1]) << 15
            | u64::from(key[2]) << 30
            | u64::from(key[3]) << 45;
        if let Some(p) = self.atlas_pos.get(&id) {
            return Some(*p);
        }
        let [w, h] = [key[2], key[3]];
        let a = alpha();
        if a.len() != (w * h) as usize {
            return None;
        }
        let rgba: Vec<u8> = a.iter().flat_map(|&v| [255, 255, 255, v]).collect();
        self.atlas_add(id, w, h, Some(&rgba.into()))
    }

    /// 图片放进图集（按行装箱；相同 `id` 的图共用）。`rgba` 是宽 × 高的 RGBA8；没有像素、太大或图集满时
    /// 返回 `None`。
    ///
    /// 例：`atlas_add(7, 4, 4, Some(&px))` → `Some([0, 0])`，再加一张 4 × 4 → `Some([4, 0])`。
    pub fn atlas_add(
        &mut self,
        id: u64,
        w: u32,
        h: u32,
        rgba: Option<&Arc<[u8]>>,
    ) -> Option<[u32; 2]> {
        if let Some(p) = self.atlas_pos.get(&id) {
            return Some(*p);
        }
        let rgba = rgba?;
        if w == 0 || h == 0 || w > ATLAS_WIDTH {
            return None;
        }
        let [x, y, row_h] = &mut self.shelf;
        if *x + w > ATLAS_WIDTH {
            *y += *row_h;
            *x = 0;
            *row_h = 0;
        }
        if *y + h > MAX_ROWS {
            return None;
        }
        let pos = [*x, *y];
        *x += w;
        *row_h = (*row_h).max(h);
        self.atlas.push((w, pos, h, rgba.clone()));
        self.atlas_pos.insert(id, pos);
        Some(pos)
    }

    /// 上传成纹理并建 bind group（后台线程）。`storage`：颜料表要能被计算着色器写（动画中按当前包围盒重算
    /// 记录，[`crate::anim`]），这时也返回颜料表的视图。
    ///
    /// 例：`upload(gpu, false)` → `(bind group, 字节数, None)`；`upload(gpu, true)` → 第三项是颜料表视图。
    pub fn upload(
        &self,
        gpu: &VizGpu,
        storage: bool,
    ) -> (wgpu::BindGroup, u64, Option<wgpu::TextureView>) {
        let device = &gpu.device;
        let queue = &gpu.queue;
        let f32_texture = |label: &str, texels: &[[f32; 4]], extra: wgpu::TextureUsages| {
            let n = texels.len().max(1) as u32;
            let width = n.min(TABLE_WIDTH);
            let height = n.div_ceil(TABLE_WIDTH);
            let mut data = vec![[0.0f32; 4]; (width * height) as usize];
            data[..texels.len()].copy_from_slice(texels);
            texture(
                device,
                queue,
                label,
                [width, height],
                wgpu::TextureFormat::Rgba32Float,
                bytemuck::cast_slice(&data),
                extra,
            )
        };
        // 动画中按当前包围盒重算记录（`anim_paint.wgsl`）时颜料表要能被计算着色器写。
        let table_usage = if storage {
            wgpu::TextureUsages::STORAGE_BINDING
        } else {
            wgpu::TextureUsages::empty()
        };
        let table = f32_texture("vizgpu paint table", &self.records, table_usage);
        let shapes = f32_texture(
            "vizgpu paint shapes",
            &self.shapes,
            wgpu::TextureUsages::empty(),
        );
        let lut_rows = (self.lut.len() as u32 / LUT_WIDTH).max(1);
        let mut lut = vec![[0u8; 4]; (LUT_WIDTH * lut_rows) as usize];
        lut[..self.lut.len()].copy_from_slice(&self.lut);
        let lut_tex = texture(
            device,
            queue,
            "vizgpu paint lut",
            [LUT_WIDTH, lut_rows],
            wgpu::TextureFormat::Rgba8Unorm,
            bytemuck::cast_slice(&lut),
            wgpu::TextureUsages::empty(),
        );
        let (aw, ah) = if self.atlas.is_empty() {
            (1, 1)
        } else {
            let w = self
                .atlas
                .iter()
                .map(|(w, p, _, _)| p[0] + w)
                .max()
                .unwrap_or(1);
            let h = self.shelf[1] + self.shelf[2];
            (w.max(1), h.max(1))
        };
        let mut atlas = vec![0u8; (aw * ah * 4) as usize];
        for (w, pos, h, rgba) in &self.atlas {
            let row = (*w * 4) as usize;
            for y in 0..*h as usize {
                let dst = ((pos[1] as usize + y) * aw as usize + pos[0] as usize) * 4;
                if let Some(src) = rgba.get(y * row..(y + 1) * row) {
                    atlas[dst..dst + row].copy_from_slice(src);
                }
            }
        }
        let atlas_tex = texture(
            device,
            queue,
            "vizgpu paint atlas",
            [aw, ah],
            wgpu::TextureFormat::Rgba8Unorm,
            &atlas,
            wgpu::TextureUsages::empty(),
        );
        let bytes = (self.records.len().max(1) + self.shapes.len().max(1)) as u64 * 16
            + lut.len() as u64 * 4
            + atlas.len() as u64;
        (
            gpu.paint_bind_group([&table, &shapes, &lut_tex, &atlas_tex]),
            bytes,
            storage.then_some(table),
        )
    }
}

/// 建一张可取样（`extra` 另加用途）的 2D 纹理并写入 `data`，返回视图。
///
/// 例：`texture(device, queue, "lut", [256, 1], Rgba8Unorm, &bytes, empty())` → 256 × 1 纹理的视图。
fn texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    [width, height]: [u32; 2],
    format: wgpu::TextureFormat,
    data: &[u8],
    extra: wgpu::TextureUsages,
) -> wgpu::TextureView {
    use wgpu::util::DeviceExt;
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | extra,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        data,
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}
