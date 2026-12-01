//! GPU 场景：把 [`SceneIr`] 编译成常驻 GPU buffer（后台线程），UI 线程每帧只录制绘制命令。
//!
//! 图元按能力分流（docs/eguichart-gpu-design.md §7.1 P2）：
//!
//! | 图元 | 去向 |
//! |---|---|
//! | 点标记（[`Prim::Markers`]，全部 G2 point shape）、圆（[`Prim::Circle`]） | 点 SDF pipeline（实例化） |
//! | 折线 / 线段（[`Prim::Stroke`]：mark 的线、轴线、网格线、刻度线）| 线段 pipeline（实例化，斜接连接、端头；虚线在后台切段） |
//! | trail（[`Prim::Trail`]：变宽线） | trail pipeline（实例化，每段梯形 + 圆头，半透明时按 CPU 路径的叠加次数合成） |
//! | 其余几何（多边形、矩形、渐变、预细分网格；P3 起换成 SDF） | 后台用 CPU 路径（[`TessSink`]）细分，网格 pipeline 画 |
//! | 文字、图片、宿主形状 | egui 形状（[`SceneLayer::Shapes`]），和 GPU 层交替提交；与后一个 GPU 层不相交的形状挪到它之后，两个 GPU 层合并（[`GpuSceneData::merge_layers`]） |
//!
//! 几何存的是图表局部坐标；滚动、resize 拉伸、缩放平移只改 32 B 的视图统一变量（[`super::ViewUniform`]）。

#[path = "effects.rs"]
mod effects;
#[doc(hidden)]
pub use effects::set_region_sharing as set_fx_region_sharing;

pub use effects::{BlurInstance, CompositeInstance, ShadowInstance};

use super::{ChartGpu, PipelineKind, ViewUniform};
use crate::canvas::{Cap, Gradient, LineStyle, Output, TessSink, dash_path};
use crate::fill::{GpuFill, PaintGeom, PaintPart};
use crate::scene::{Marker, MarkerShape, Prim, SceneIr, Sink};
use crate::text::{Fonts, TextMetrics};
use egui::epaint::{Mesh, TextureId};
use egui::{Color32, Pos2, Rect, Shape, Vec2};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

/// 一层的实例数超过它就画进层缓存纹理（静止帧只贴图；docs/eguichart-gpu-design.md §3.6）。
pub const LAYER_CACHE_INSTANCES: usize = 20_000;

/// 层缓存纹理的显存预算（docs/eguichart-gpu-design.md §6.4：每个文档 64 MB）。超出时按最近使用回收
/// 其他图（通常是滚出可见区、不再画的图）的缓存纹理；CPU 侧与实例 buffer 保留。
pub const LAYER_CACHE_BUDGET: u64 = 64 << 20;

/// 层缓存：一层画进图表大小的透明纹理（物理像素），键是（像素尺寸、拉伸、ppp）。
struct LayerCache {
    key: ([u32; 2], [u32; 2], u32),
    bind: wgpu::BindGroup,
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// 纹理里已经画好这一层。
    valid: bool,
    /// 画的时候的交互状态版本（[`super::state::GpuState::version`]；变了就重画）。
    state_ver: u64,
    /// 纹理字节数。
    bytes: u64,
}

/// 一层的缓存槽：纹理在场景到达时（后台）分配，被预算回收（或预算不够没分配）时为 `None`。
pub(crate) struct CacheSlot {
    tex: Mutex<Option<LayerCache>>,
    last: AtomicU64,
    /// 最后一次画它的帧序号（[`CacheBudget::note_frame`]）：这一帧、上一帧画过的槽不回收。
    epoch: AtomicU64,
}

impl CacheSlot {
    fn new(tex: Option<LayerCache>, budget: &CacheBudget) -> CacheSlot {
        CacheSlot {
            tex: Mutex::new(tex),
            last: AtomicU64::new(budget.tick()),
            epoch: AtomicU64::new(budget.epoch()),
        }
    }
}

/// 全部图共用的纹理缓存预算（[`ChartGpu`] 持有）：层缓存纹理与效果图集（阴影、透明组）一起计。
/// 超出时回收最久没用的层缓存或效果图集的 A、B 纹理（这一帧、上一帧用过的不回收；图集回收后下次要画时
/// 在 `prepare` 里重新分配、重画）。
#[derive(Default)]
pub(crate) struct CacheBudget {
    clock: AtomicU64,
    slots: Mutex<Vec<Weak<CacheSlot>>>,
    atlases: Mutex<Vec<Weak<effects::FxAtlas>>>,
    /// 帧序号：回调带来的帧号（egui pass 号）变了就加一（[`CacheBudget::note_frame`]）。
    epoch: AtomicU64,
    last_frame: AtomicU64,
    /// 分配过的层缓存纹理数（测试：可见的图超出预算时不再每帧回收、重新分配）。
    allocs: AtomicU64,
}

impl CacheBudget {
    fn tick(&self) -> u64 {
        self.clock.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Relaxed)
    }

    /// `prepare` 里记下回调的帧号：和上一个不同就进入新的一帧。
    fn note_frame(&self, frame: u64) {
        if self.last_frame.swap(frame, Ordering::Relaxed) != frame {
            self.epoch.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// 槽在这一帧或上一帧画过（不回收：可见的图互相回收会每帧重新分配、重画整层）。
    fn recent(&self, slot: &CacheSlot) -> bool {
        slot.epoch.load(Ordering::Relaxed) + 1 >= self.epoch()
    }

    /// 要再分配 `bytes` 字节的缓存纹理：先回收不是最近画过的槽，返回之后放不放得下。
    fn reserve(&self, bytes: u64) -> bool {
        self.evict(None, bytes) + bytes <= LAYER_CACHE_BUDGET
    }

    /// 现有效果图集的总字节数。
    fn atlas_bytes(&self) -> u64 {
        let mut atlases = self.atlases.lock().unwrap_or_else(|e| e.into_inner());
        atlases.retain(|w| w.strong_count() > 0);
        atlases
            .iter()
            .filter_map(Weak::upgrade)
            .map(|a| a.bytes())
            .sum()
    }

    /// 登记一个刚分配的效果图集（计入预算；超出时回收最久没用的层缓存或别的图集）。新图集算作这一帧
    /// 用过（它马上就要画），不会被自己的登记挤掉。
    fn admit_atlas(&self, atlas: &Arc<effects::FxAtlas>) {
        self.touch_atlas(atlas);
        self.atlases
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Arc::downgrade(atlas));
        self.evict(None, 0);
    }

    /// 记下效果图集这一帧用到了（最近使用的时钟与帧序号）。
    ///
    /// 例：`prepare` 里 `ensure_fx` → `touch_atlas` → 这一帧、下一帧都不回收它。
    fn touch_atlas(&self, atlas: &effects::FxAtlas) {
        atlas.last.store(self.tick(), Ordering::Relaxed);
        atlas.epoch.store(self.epoch(), Ordering::Relaxed);
    }

    /// 帧序号 `epoch` 是这一帧或上一帧（这时用过的层缓存 / 图集不回收）。
    ///
    /// 例：现在是第 10 帧 → `recent_epoch(9)`、`recent_epoch(10)` 为真，`recent_epoch(8)` 为假。
    fn recent_epoch(&self, epoch: u64) -> bool {
        epoch + 1 >= self.epoch()
    }

    /// 登记一个槽（纹理可能还没分配）；总量超出预算时回收不是最近画过的其他槽的纹理。
    fn admit(&self, slot: &Arc<CacheSlot>) {
        {
            let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            slots.retain(|w| w.strong_count() > 0);
            if !slots
                .iter()
                .any(|w| std::ptr::eq(w.as_ptr(), Arc::as_ptr(slot)))
            {
                slots.push(Arc::downgrade(slot));
            }
        }
        self.evict(Some(slot), 0);
    }

    /// 总量（层缓存 + 图集 + 将要分配的 `extra`）超出预算时，按最近使用回收层缓存（`keep` 和这一帧、上一帧画过的
    /// 除外）。返回回收后的总量（不含 `extra`）。
    fn evict(&self, keep: Option<&Arc<CacheSlot>>, extra: u64) -> u64 {
        let atlas = self.atlas_bytes();
        let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let live: Vec<Arc<CacheSlot>> = slots.iter().filter_map(Weak::upgrade).collect();
        drop(slots);
        let bytes = |s: &CacheSlot| {
            s.tex
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .map_or(0, |c| c.bytes)
        };
        let atlases: Vec<Arc<effects::FxAtlas>> = self
            .atlases
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        let mut used: u64 = live.iter().map(|s| bytes(s)).sum::<u64>() + atlas;
        while used + extra > LAYER_CACHE_BUDGET {
            // 最久没用的层缓存与最久没用的效果图集里取更久的那个（这一帧、上一帧用过的都不动）。
            let slot = live
                .iter()
                .filter(|s| {
                    keep.is_none_or(|k| !Arc::ptr_eq(s, k)) && bytes(s) > 0 && !self.recent(s)
                })
                .min_by_key(|s| s.last.load(Ordering::Relaxed));
            let fx = atlases
                .iter()
                .filter(|a| a.resident() && !self.recent_epoch(a.epoch.load(Ordering::Relaxed)))
                .min_by_key(|a| a.last.load(Ordering::Relaxed));
            let freed = match (slot, fx) {
                (Some(s), Some(a))
                    if a.last.load(Ordering::Relaxed) < s.last.load(Ordering::Relaxed) =>
                {
                    a.evict(|e| self.recent_epoch(e))
                }
                (Some(s), _) => s
                    .tex
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                    .map_or(0, |c| c.bytes),
                (None, Some(a)) => a.evict(|e| self.recent_epoch(e)),
                (None, None) => break,
            };
            // 图集在挑中之后被用到（另一线程的 `prepare`）时 `evict` 什么也不放；下一轮它已是"最近用过"，
            // 不会再被挑中，循环照样往前走。
            used = used.saturating_sub(freed);
        }
        used
    }

    /// 现有缓存纹理（层缓存 + 效果图集）的总字节数（测试、诊断）。
    pub(crate) fn used(&self) -> u64 {
        let atlas = self.atlas_bytes();
        let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        atlas
            + slots
                .iter()
                .filter_map(Weak::upgrade)
                .map(|s| {
                    s.tex
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .as_ref()
                        .map_or(0, |c| c.bytes)
                })
                .sum::<u64>()
    }
}

impl ChartGpu {
    /// 层缓存纹理与效果图集现在占用的显存（字节；所有图合计，上限 [`LAYER_CACHE_BUDGET`]）。
    pub fn layer_cache_bytes(&self) -> u64 {
        self.cache_budget.used()
    }

    /// 其中效果图集的字节数。
    pub fn fx_atlas_bytes(&self) -> u64 {
        self.cache_budget.atlas_bytes()
    }

    /// 分配过的层缓存纹理总数（诊断、测试）。
    pub fn layer_cache_allocs(&self) -> u64 {
        self.cache_budget.allocs.load(Ordering::Relaxed)
    }
}

/// 层缓存纹理的字节数。
fn cache_bytes(key: ([u32; 2], [u32; 2], u32)) -> u64 {
    u64::from(key.0[0]) * u64::from(key.0[1]) * 4
}

/// 层缓存的键：（物理像素尺寸、拉伸、ppp）。
fn cache_key(size: Vec2, scale: Vec2, ppp: f32) -> ([u32; 2], [u32; 2], u32) {
    let px = [
        (size.x * ppp).round().max(1.0) as u32,
        (size.y * ppp).round().max(1.0) as u32,
    ];
    (px, [scale.x.to_bits(), scale.y.to_bits()], ppp.to_bits())
}

/// 分配一张层缓存纹理（还没有内容）。
fn new_cache(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    key: ([u32; 2], [u32; 2], u32),
) -> Option<LayerCache> {
    let px = key.0;
    let max = device.limits().max_texture_dimension_2d;
    if px[0] > max || px[1] > max {
        return None;
    }
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("eguichart layer cache"),
        size: wgpu::Extent3d {
            width: px[0],
            height: px[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("eguichart layer cache"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    Some(LayerCache {
        key,
        bind,
        _texture: texture,
        view,
        valid: false,
        state_ver: 0,
        bytes: cache_bytes(key),
    })
}
use termchart::image::ImageStore;
use wgpu::util::DeviceExt;

/// 点标记实例（28 B；`points.wgsl` 的 `Inst`）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PointInstance {
    /// 圆心（局部坐标）。
    pub center: [f32; 2],
    /// 半径。
    pub radius: f32,
    /// 描边宽度（没有描边时 0）。
    pub stroke_width: f32,
    /// 填充（预乘 sRGB，`r | g << 8 | b << 16 | a << 24`；没有填充时 0；着色时是白色 × 整体不透明度）。
    pub fill: u32,
    /// 描边颜色。
    pub stroke: u32,
    /// 低 8 位形状（[`MarkerShape`] 的值）；8～15 位相对颜料的记录号 + 1（只在 [`Draw::PaintedPoints`]
    /// 里非 0，片元按点的 `center ± radius` 换算，`paint.wgsl` 的 `paint_fill_rel`）；高 16 位透明组的
    /// opacity（0 = 不是透明组）。
    pub shape: u32,
}

/// 线段实例（48 B；`segments.wgsl` 的 `Inst`）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SegmentInstance {
    /// 起点。
    pub a: [f32; 2],
    /// 终点。
    pub b: [f32; 2],
    /// 前一点（没有时等于起点）。
    pub prev: [f32; 2],
    /// 后一点（没有时等于终点）。
    pub next: [f32; 2],
    /// 线宽。
    pub width: f32,
    /// 颜色。
    pub color: u32,
    /// bit0 有前一段，bit1 有后一段，bit2-3 起点端头，bit4-5 终点端头（0 butt，1 round，2 square）。
    pub flags: u32,
    /// 颜料记录号 + 1（0 = 实色 `color`；[`super::paint`]）。
    pub paint: u32,
}

/// 圆角矩形实例（48 B；`rects.wgsl` 的 `Inst`）。外框与外半径已经按 egui `tessellate_rect` 的规则算好
/// （取整到物理像素、Middle 描边外扩、圆角修正），描边在外框内侧。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RectInstance {
    /// 左上（局部坐标）。
    pub min: [f32; 2],
    /// 右下。
    pub max: [f32; 2],
    /// 四角外半径（左上、右上、右下、左下）。
    pub radius: [f32; 4],
    /// 描边宽度（没有描边时 0）。
    pub stroke_width: f32,
    /// 填充（预乘 sRGB）。
    pub fill: u32,
    /// 描边颜色。
    pub stroke: u32,
    /// 填充的颜料记录号 + 1（0 = 实色 `fill`；[`super::paint`]）。
    pub paint: u32,
}

/// 扇形实例（60 B；`sectors.wgsl` 的 `Inst`）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SectorInstance {
    /// 圆心（局部坐标）。
    pub center: [f32; 2],
    /// 包围盒左上。
    pub bmin: [f32; 2],
    /// 包围盒右下。
    pub bmax: [f32; 2],
    /// 内半径、外半径、起始角、终止角。
    pub geom: [f32; 4],
    /// 圆角半径（已按扇形尺寸限制）。
    pub corner: f32,
    /// 描边宽度（居中于边；没有描边时 0）。
    pub stroke_width: f32,
    /// 填充（预乘 sRGB）。
    pub fill: u32,
    /// 描边颜色。
    pub stroke: u32,
    /// 填充的颜料记录号 + 1（0 = 实色 `fill`；[`super::paint`]）。
    pub paint: u32,
}

/// trail 段实例（36 B；`trails.wgsl` 的 `Inst`）：梯形 a→b（两端按各自半宽沿法线展开）+ 终点的圆，
/// `flags` bit0 另加起点的圆（第一段）。与 CPU 路径（`shape::draw_trail`）逐段相同的图形。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TrailInstance {
    /// 起点。
    pub a: [f32; 2],
    /// 终点。
    pub b: [f32; 2],
    /// 起点、终点处的半宽。
    pub half_widths: [f32; 2],
    /// 颜色（预乘 sRGB；着色时是白色 × 整体不透明度）。
    pub color: u32,
    /// bit0 画起点的圆。
    pub flags: u32,
    /// 颜料记录号 + 1（0 = 实色 `color`；[`super::paint`]）。
    pub paint: u32,
}

/// 着色文字的字形顶点（24 B；`glyphs.wgsl`，三角形列表、不用索引）：egui 细分出的字形四边形，
/// uv 换成颜料图片图集里字形覆盖率块的像素坐标（[`super::paint::PaintTable::glyph`]）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlyphVertex {
    /// 位置（局部坐标，逻辑像素）。
    pub pos: [f32; 2],
    /// 图片图集里的像素坐标（覆盖率在 alpha 里）。
    pub uv: [f32; 2],
    /// 白色 × 整体不透明度（预乘 sRGB；颜料自己的不透明度在记录里）。
    pub color: u32,
    /// 颜料记录号 + 1（[`super::paint`]；不会是 0）。
    pub paint: u32,
}

use effects::scale_color as effects_scale;

/// 预乘 sRGB 颜色打包成 u32（与 egui `Vertex::color` 相同的字节序）。
pub fn pack(c: Color32) -> u32 {
    u32::from_le_bytes(c.to_array())
}

/// 一次绘制。
#[derive(Clone, Debug, PartialEq)]
enum Draw {
    /// 点实例范围。
    Points(Range<u32>),
    /// 线段实例范围。
    Segments(Range<u32>),
    /// 网格索引范围。
    Mesh(Range<u32>),
    /// 圆角矩形实例范围。
    Rects(Range<u32>),
    /// 扇形实例范围。
    Sectors(Range<u32>),
    /// trail 段实例范围。
    Trails(Range<u32>),
    /// 解析阴影实例范围。
    Shadows(Range<u32>),
    /// 效果合成实例（一次一个；效果图集不可用时按区域回退）。
    Composite(Range<u32>),
    /// 像素场（下标；只在层缓存重画时着色，[`super::field`]）。
    Field(u32),
    /// 带相对颜料的点实例范围（与 `Points` 同一个实例 buffer，换成 [`PipelineKind::PaintedPoints`]；
    /// 5 万行以上的列式点的渐变 / 图案填充，§2.24）。单独一种绘制，没有颜料的点不付颜料求值的代价。
    PaintedPoints(Range<u32>),
    /// 着色文字的字形顶点范围（[`GlyphVertex`]，六个顶点一个字形；没有交互状态与动画变体，§2.24）。
    Glyphs(Range<u32>),
}

/// [`Draw::Glyphs`] 的 [`Draw::kind`]（字形顶点 buffer 与 [`PipelineKind::Glyphs`]）。
pub(super) const GLYPHS: usize = 10;

/// [`Draw::PaintedPoints`] 的 [`Draw::kind`]（pipeline 下标；实例 buffer 是点的，见 [`Draw::buf`]）。
pub(super) const PAINTED_POINTS: usize = 9;

impl Draw {
    /// pipeline 下标（[`GpuScene`] 的 `pipelines`；`PaintedPoints` 是 [`PAINTED_POINTS`]）。
    /// 例：`Draw::Rects(0..1).kind()` → 3。
    fn kind(&self) -> usize {
        match self {
            Draw::Mesh(_) => 0,
            Draw::Points(_) => 1,
            Draw::Segments(_) => 2,
            Draw::Rects(_) => 3,
            Draw::Sectors(_) => 4,
            Draw::Trails(_) => 5,
            Draw::Shadows(_) => 6,
            Draw::Composite(_) => 7,
            Draw::Field(_) => 8,
            Draw::PaintedPoints(_) => PAINTED_POINTS,
            Draw::Glyphs(_) => GLYPHS,
        }
    }

    /// 实例 buffer 的种类（交互状态的 bind group、覆盖层的热实例、动画的字表都按它分）：着色点用点的。
    /// 例：`Draw::PaintedPoints(0..4).buf()` → 1，`Draw::Rects(0..1).buf()` → 3。
    fn buf(&self) -> usize {
        buf_of(self.kind())
    }

    /// 空绘制（实例 / 索引范围为空）：跳过，不设 pipeline、不发 draw（空网格范围在场景没有网格 buffer 时
    /// 会因为没绑顶点 buffer 校验失败）。
    fn is_empty(&self) -> bool {
        match self {
            Draw::Points(r)
            | Draw::Segments(r)
            | Draw::Mesh(r)
            | Draw::Rects(r)
            | Draw::Sectors(r)
            | Draw::Trails(r)
            | Draw::Shadows(r)
            | Draw::Composite(r)
            | Draw::PaintedPoints(r)
            | Draw::Glyphs(r) => r.is_empty(),
            Draw::Field(_) => false,
        }
    }
}

/// [`Draw::kind`] → 实例 buffer 的种类（[`Draw::buf`]）。例：`buf_of(9)` → 1，`buf_of(2)` → 2。
pub(super) fn buf_of(kind: usize) -> usize {
    if kind == PAINTED_POINTS { 1 } else { kind }
}

#[derive(Clone, Debug)]
struct Item {
    clip: Rect,
    draw: Draw,
}

/// 场景的一层：GPU 绘制（一次 paint 回调），或 egui 形状（`ChartScene::output` 的下标范围）。
#[derive(Clone, Debug, PartialEq)]
pub enum SceneLayer {
    /// GPU 绘制（内部下标范围）。
    Gpu(Range<usize>),
    /// egui 形状（`output` 的下标范围）。
    Shapes(Range<usize>),
}

/// 后台编译好的 CPU 侧数据（还没上传）。
#[derive(Default)]
pub struct GpuSceneData {
    /// 颜料表要能被计算着色器写（动画编译发现着色图元 morph 时设，§2.22）。
    pub(super) paint_storage: bool,
    pub(super) points: Vec<PointInstance>,
    pub(super) segments: Vec<SegmentInstance>,
    pub(super) rects: Vec<RectInstance>,
    pub(super) sectors: Vec<SectorInstance>,
    pub(super) trails: Vec<TrailInstance>,
    /// 着色文字的字形顶点（[`Draw::Glyphs`]）。
    pub(super) glyphs: Vec<GlyphVertex>,
    pub(super) mesh: Mesh,
    items: Vec<Item>,
    /// 动画场景（P6）：实例 buffer 也是计算着色器的输出（STORAGE），实例多的层不走层缓存（每帧在变）。
    pub(super) animated: bool,
    /// 效果（阴影、透明组）。
    fx: effects::FxData,
    /// 层（按绘制顺序）。
    pub layers: Vec<SceneLayer>,
    /// egui 形状（文字、图片；局部坐标）。
    pub shapes: Output,
    /// 颜料表（渐变、图案；[`super::paint`]）。
    pub(super) paints: super::paint::PaintTable,
    /// 像素场（密度、heatmap）。
    fields: Vec<Arc<crate::field::Field>>,
    /// 交互状态（P7）：每种实例（网格逐顶点）的图元号字（[`super::state`]），与实例一一对应。
    pub(super) ids: Option<[Vec<u32>; INST_KINDS]>,
}

impl GpuSceneData {
    /// 有像素场或效果组（层缓存 / 效果图集按普通状态画好，GPU 交互状态改不到它们：这张图烘焙状态，状态变化时
    /// 重建场景）。字形逐顶点带图元号（第 7 种实例，`glyphs.wgsl` 按状态改颜色 / 隐藏，§2.25），不再烘焙。
    pub fn bakes_state(&self) -> bool {
        !self.fields.is_empty() || self.fx.has_any()
    }

    /// 点实例数。
    pub fn point_count(&self) -> usize {
        self.points.len()
    }
    /// 线段实例数。
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }
    /// 各 GPU buffer 的字节数（名称、字节；空的不列）。
    pub fn buffer_sizes(&self) -> Vec<(&'static str, u64)> {
        fn b<T>(v: &[T]) -> u64 {
            std::mem::size_of_val(v) as u64
        }
        [
            ("points", b(&self.points)),
            ("segments", b(&self.segments)),
            ("rects", b(&self.rects)),
            ("sectors", b(&self.sectors)),
            ("trails", b(&self.trails)),
            ("glyphs", b(&self.glyphs)),
            ("mesh vertices", b(&self.mesh.vertices)),
            ("mesh indices", b(&self.mesh.indices)),
            ("shadows", b(&self.fx.shadows)),
            ("composites", b(&self.fx.composites)),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .collect()
    }

    /// 上传前按设备上限检查 buffer 大小（§2.20）：单个 buffer 不超过 `max_buffer_size`；动画场景的实例 buffer
    /// 同时绑成计算的 storage buffer，还不能超过 `max_storage_buffer_binding_size`。超出时返回原因（调用方退回
    /// CPU 路径 / 不播 GPU 动画；之前直接 `create_buffer` 校验失败，应用退出）。
    pub fn check_limits(&self, limits: &wgpu::Limits) -> Result<(), String> {
        for (name, bytes) in self.buffer_sizes() {
            if bytes > limits.max_buffer_size {
                return Err(format!(
                    "{name} buffer {bytes} B exceeds max_buffer_size {}",
                    limits.max_buffer_size
                ));
            }
            if self.animated
                && name != "mesh indices"
                && name != "shadows"
                && name != "composites"
                && bytes > limits.max_storage_buffer_binding_size
            {
                return Err(format!(
                    "animated {name} buffer {bytes} B exceeds max_storage_buffer_binding_size {}",
                    limits.max_storage_buffer_binding_size
                ));
            }
        }
        Ok(())
    }

    /// 圆角矩形实例数。
    pub fn rect_count(&self) -> usize {
        self.rects.len()
    }
    /// 扇形实例数。
    pub fn sector_count(&self) -> usize {
        self.sectors.len()
    }
    /// trail 段实例数。
    pub fn trail_count(&self) -> usize {
        self.trails.len()
    }
    /// 网格顶点数。
    pub fn mesh_vertices(&self) -> usize {
        self.mesh.vertices.len()
    }
    /// 颜料统计（着色图元、渐变、图案）。
    pub fn paint_stats(&self) -> super::paint::PaintStats {
        self.paints.stats()
    }
    /// GPU 层数（一层一次 paint 回调）。
    pub fn gpu_layers(&self) -> usize {
        self.layers
            .iter()
            .filter(|l| matches!(l, SceneLayer::Gpu(_)))
            .count()
    }
}

/// 一层的实例数（层缓存的判断与合并的上限用同一个口径；网格按 30 个索引算一个实例）。
fn item_instances(item: &Item) -> usize {
    match &item.draw {
        Draw::Points(r)
        | Draw::PaintedPoints(r)
        | Draw::Segments(r)
        | Draw::Rects(r)
        | Draw::Sectors(r)
        | Draw::Trails(r)
        | Draw::Shadows(r)
        | Draw::Composite(r) => r.len(),
        Draw::Mesh(r) => r.len() / 30,
        // 六个顶点一个字形。
        Draw::Glyphs(r) => r.len() / 6,
        // 场所在的层总是走层缓存。
        Draw::Field(_) => LAYER_CACHE_INSTANCES + 1,
    }
}

/// 点集的包围盒外扩 `pad` + 1 逻辑像素。
fn around(pts: &[[f32; 2]], pad: f32) -> Rect {
    let mut r = Rect::NOTHING;
    for p in pts {
        r.extend_with(Pos2::new(p[0], p[1]));
    }
    r.expand(pad + 1.0)
}

impl GpuSceneData {
    /// 合并 GPU 层（减少 paint 回调）：`G1, S, G2` 里 G2 的内容与 S（文字、图片）的包围盒不相交时，
    /// 把 S 挪到 G2 之后，G1、G2 合成一层（一次回调）。像素不相交时两者谁先画结果相同，所以图像不变。
    /// 包围盒取保守值：每个实例按 shader 展开的四边形再外扩 1 逻辑像素、与绘制的裁剪区求交；形状按
    /// `visual_bounding_rect` 外扩 1 逻辑像素、与它的裁剪区求交。合并后的实例数不超过
    /// [`LAYER_CACHE_INSTANCES`]（不改变哪些层走层缓存：缓存层贴图与直接画在量化上可能差 1）。
    pub fn merge_layers(&mut self, ppp: f32) {
        if self.gpu_layers() < 2 {
            return;
        }
        let layers = std::mem::take(&mut self.layers);
        let mut out = Vec::with_capacity(layers.len());
        // 当前合并中的 GPU 层（绘制范围、实例数），以及挪到它之后的形状（范围、包围盒）。
        let mut cur: Option<(Range<usize>, usize)> = None;
        let mut pending: Option<Range<usize>> = None;
        let mut boxes: Vec<Rect> = Vec::new();
        let mut union = Rect::NOTHING;
        for layer in layers {
            match layer {
                SceneLayer::Shapes(r) => {
                    if cur.is_none() {
                        out.push(SceneLayer::Shapes(r));
                        continue;
                    }
                    for (clip, shape) in &self.shapes[r.clone()] {
                        let b = shape.visual_bounding_rect().expand(1.0).intersect(*clip);
                        if b.is_positive() {
                            union = union.union(b);
                            boxes.push(b);
                        }
                    }
                    pending = Some(match pending {
                        Some(p) => p.start..r.end,
                        None => r,
                    });
                }
                SceneLayer::Gpu(items) => {
                    let n: usize = self.items[items.clone()].iter().map(item_instances).sum();
                    let merge = cur.as_ref().is_some_and(|(c, m)| {
                        c.end == items.start
                            && m + n <= LAYER_CACHE_INSTANCES
                            && !self.items_overlap(items.clone(), &boxes, union, ppp)
                    });
                    match &mut cur {
                        Some((c, m)) if merge => {
                            c.end = items.end;
                            *m += n;
                        }
                        _ => {
                            if let Some((c, _)) = cur.take() {
                                out.push(SceneLayer::Gpu(c));
                            }
                            if let Some(p) = pending.take() {
                                out.push(SceneLayer::Shapes(p));
                            }
                            boxes.clear();
                            union = Rect::NOTHING;
                            cur = Some((items, n));
                        }
                    }
                }
            }
        }
        if let Some((c, _)) = cur {
            out.push(SceneLayer::Gpu(c));
        }
        if let Some(p) = pending {
            out.push(SceneLayer::Shapes(p));
        }
        self.layers = out;
    }

    /// 绘制范围 `items` 里有没有实例的保守包围盒与 `boxes` 中的某个相交（`union` 是 `boxes` 的并）。
    fn items_overlap(&self, items: Range<usize>, boxes: &[Rect], union: Rect, ppp: f32) -> bool {
        if boxes.is_empty() {
            return false;
        }
        let px = 1.0 / ppp.max(1e-3);
        let hit = |b: Rect, clip: Rect| {
            let b = b.intersect(clip);
            // NaN 坐标的包围盒按相交处理（保守）。
            if b.min.any_nan() || b.max.any_nan() {
                return true;
            }
            b.is_positive() && b.intersects(union) && boxes.iter().any(|x| x.intersects(b))
        };
        let span = |r: &Range<u32>| r.start as usize..r.end as usize;
        self.items[items].iter().any(|item| {
            let clip = item.clip;
            match &item.draw {
                Draw::Points(r) | Draw::PaintedPoints(r) => self.points[span(r)].iter().any(|p| {
                    let pad = p.radius + p.stroke_width.max(px) + 1.5 * px;
                    hit(around(&[p.center], pad), clip)
                }),
                // 斜接展开最多 4 × (半宽 + 1 px)，端头再延长半宽 + 1 px。
                Draw::Segments(r) => self.segments[span(r)].iter().any(|s| {
                    let ext = s.width.max(px) * 0.5 + px;
                    hit(around(&[s.a, s.b], ext * 5.0), clip)
                }),
                Draw::Rects(r) => self.rects[span(r)]
                    .iter()
                    .any(|q| hit(around(&[q.min, q.max], 1.5 * px), clip)),
                Draw::Sectors(r) => self.sectors[span(r)].iter().any(|q| {
                    let pad = q.stroke_width * 0.5 + 1.5 * px;
                    hit(around(&[q.bmin, q.bmax], pad), clip)
                }),
                Draw::Trails(r) => self.trails[span(r)].iter().any(|t| {
                    let w = t.half_widths[0].max(t.half_widths[1]).max(0.0);
                    hit(around(&[t.a, t.b], w + px), clip)
                }),
                Draw::Mesh(r) => {
                    let mut b = Rect::NOTHING;
                    for &i in &self.mesh.indices[span(r)] {
                        if let Some(v) = self.mesh.vertices.get(i as usize) {
                            b.extend_with(v.pos);
                        }
                    }
                    hit(b.expand(1.0), clip)
                }
                Draw::Field(i) => hit(self.fields[*i as usize].rect.expand(px), clip),
                Draw::Shadows(_) | Draw::Composite(_) | Draw::Glyphs(_) => {
                    hit(self.draw_bounds(&item.draw, ppp), clip)
                }
            }
        })
    }

    /// 一次绘制的保守外框（局部坐标；与 [`GpuSceneData::items_overlap`] 同一口径，取并集）。
    fn draw_bounds(&self, draw: &Draw, ppp: f32) -> Rect {
        let px = 1.0 / ppp.max(1e-3);
        let span = |r: &Range<u32>| r.start as usize..r.end as usize;
        let mut b = Rect::NOTHING;
        match draw {
            Draw::Points(r) | Draw::PaintedPoints(r) => {
                for p in &self.points[span(r)] {
                    let pad = p.radius + p.stroke_width.max(px) + 1.5 * px;
                    b = b.union(around(&[p.center], pad));
                }
            }
            Draw::Segments(r) => {
                for s in &self.segments[span(r)] {
                    let ext = s.width.max(px) * 0.5 + px;
                    b = b.union(around(&[s.a, s.b], ext * 5.0));
                }
            }
            Draw::Rects(r) => {
                for q in &self.rects[span(r)] {
                    b = b.union(around(&[q.min, q.max], 1.5 * px));
                }
            }
            Draw::Sectors(r) => {
                for q in &self.sectors[span(r)] {
                    b = b.union(around(&[q.bmin, q.bmax], q.stroke_width * 0.5 + 1.5 * px));
                }
            }
            Draw::Trails(r) => {
                for t in &self.trails[span(r)] {
                    let w = t.half_widths[0].max(t.half_widths[1]).max(0.0);
                    b = b.union(around(&[t.a, t.b], w + px));
                }
            }
            Draw::Mesh(r) => {
                for &i in &self.mesh.indices[span(r)] {
                    if let Some(v) = self.mesh.vertices.get(i as usize) {
                        b.extend_with(v.pos);
                    }
                }
                b = b.expand(1.0);
            }
            Draw::Glyphs(r) => {
                for v in &self.glyphs[span(r)] {
                    b.extend_with(Pos2::from(v.pos));
                }
                b = b.expand(1.0);
            }
            Draw::Shadows(r) => {
                for q in &self.fx.shadows[span(r)] {
                    b = b.union(around(&[q.min, q.max], 3.0 * q.sigma + px));
                }
            }
            Draw::Composite(r) => {
                for q in &self.fx.composites[span(r)] {
                    b = b.union(around(&[q.min, q.max], px));
                }
            }
            Draw::Field(i) => b = self.fields[*i as usize].rect.expand(px),
        }
        b
    }
}

/// 把 IR 编译成 [`GpuSceneData`]（任意线程）。
pub fn compile(
    ir: &SceneIr,
    fonts: &dyn Fonts,
    metrics: TextMetrics,
    ppp: f32,
    images: Option<&ImageStore>,
) -> GpuSceneData {
    compile_with(ir, fonts, metrics, ppp, images, None)
}

/// [`compile`]，带交互状态（P7）：IR 带标签（[`crate::scene::SceneSink::with_ids`]）时，每个实例记下所属图元，
/// 只有填充的图元（面积、多边形）在槽的 active / selected 样式会加描边时补一圈描边轮廓（平时不可见）。
pub fn compile_with(
    ir: &SceneIr,
    fonts: &dyn Fonts,
    metrics: TextMetrics,
    ppp: f32,
    images: Option<&ImageStore>,
    state: Option<&Arc<super::state::StateMeta>>,
) -> GpuSceneData {
    let mut c = Compiler::new(fonts, metrics, ppp, ir.base_clip, images);
    c.set_marker_paints(&ir.marker_paints);
    if let Some(meta) = state {
        c.ids = Some(IdTrack::new(meta.clone(), &ir.marker_tags));
    }
    let mut i = 0;
    let mut ghosts = ir.ghosts.iter().peekable();
    while i < ir.prims.len() {
        if c.ids.is_some() {
            while let Some((_, tag, prim)) = ghosts.next_if(|g| g.0 as usize <= i) {
                c.ghost(*tag, prim);
            }
            let tag = ir.tags.get(i).copied().unwrap_or(0);
            c.begin_element(tag, &ir.prims[i]);
        }
        if let Prim::Effect(fx) = &ir.prims[i] {
            let rest = &ir.prims[i + 1..];
            let n = rest
                .iter()
                .position(|p| matches!(p, Prim::EndEffect | Prim::Effect(_)))
                .unwrap_or(rest.len());
            c.effect(fx, &rest[..n]);
            c.end_prim();
            i += 1 + n + usize::from(matches!(rest.get(n), Some(Prim::EndEffect)));
            continue;
        }
        c.prim(&ir.prims[i]);
        c.end_prim();
        i += 1;
    }
    if c.ids.is_some() {
        for (_, tag, prim) in ghosts {
            c.ghost(*tag, prim);
        }
    }
    c.drain();
    c.finish_fx();
    c.end_prim();
    if let Some(t) = c.ids.take() {
        c.data.ids = Some(t.kinds);
    }
    c.data
}

/// 有交互状态 / 动画数据的实例种类数（[`kind_counts`]；字形顶点是第 7 种，§2.25）。
pub(super) const INST_KINDS: usize = 7;

/// [`Draw::kind`] → 实例种类（[`kind_counts`] 的下标：状态 bind group、动画 buffer）；阴影、合成、像素场没有。
/// 着色点用点的，字形是 6。例：`inst_of(9)` → `Some(1)`，`inst_of(GLYPHS)` → `Some(6)`，`inst_of(7)` → `None`。
pub(super) fn inst_of(kind: usize) -> Option<usize> {
    match kind {
        0..=5 => Some(kind),
        PAINTED_POINTS => Some(1),
        GLYPHS => Some(6),
        _ => None,
    }
}

/// 每种实例数（交互状态的图元号与动画的字表都按这 [`INST_KINDS`] 种分：网格顶点、点、线段、矩形、扇形、trail、
/// 字形顶点）。例：一根矩形柱 + 一个两字的着色标签 → [0, 0, 0, 1, 0, 0, 12]。
pub(super) fn kind_counts(d: &GpuSceneData) -> [usize; INST_KINDS] {
    [
        d.mesh.vertices.len(),
        d.points.len(),
        d.segments.len(),
        d.rects.len(),
        d.sectors.len(),
        d.trails.len(),
        d.glyphs.len(),
    ]
}

/// 编译时的图元号跟踪（[`compile_with`]）。
pub(super) struct IdTrack<'a> {
    meta: Arc<super::state::StateMeta>,
    marker_tags: &'a [u32],
    marker_cursor: usize,
    /// 当前图元的 `inst` 字。
    cur: u32,
    /// 每种实例的字。
    pub(super) kinds: [Vec<u32>; INST_KINDS],
}

impl<'a> IdTrack<'a> {
    pub(super) fn new(meta: Arc<super::state::StateMeta>, marker_tags: &'a [u32]) -> Self {
        IdTrack {
            meta,
            marker_tags,
            marker_cursor: 0,
            cur: 0,
            kinds: Default::default(),
        }
    }
}

pub(super) struct Compiler<'a> {
    tess: TessSink<'a>,
    pub(super) clip: Rect,
    pub(super) alpha: f32,
    ppp: f32,
    pub(super) data: GpuSceneData,
    /// 动画编译（P6）：起点 / 终点的实例必须一一对应，所以不跳过退化（零尺寸、透明）的图元，
    /// 折线不去重、不在尖角处断开，细矩形也走 SDF。
    pub(super) anim: bool,
    /// 下一个点标记是透明组（[`effects`]：点 SDF 里精确合成）；1 表示不是。
    group_opacity: f32,
    /// 透明组的离屏内容：颜色乘回 1 / opacity（组内颜色已经乘过 opacity）。
    unbake: f32,
    /// 正在编译效果图集的内容：绘制收在这里、不进层，egui 形状丢弃（[`effects`]）。
    capture: Option<Vec<Item>>,
    images: Option<&'a ImageStore>,
    /// 交互状态的图元号跟踪（P7；[`compile_with`]）。
    pub(super) ids: Option<IdTrack<'a>>,
    /// 动画中的效果组（[`super::anim`]）：阴影一律走离屏（图集每帧按插值后的实例重画），
    /// 离屏块的范围再并上 `fx_extra`（起点内容的范围）。
    pub(super) fx_anim: bool,
    /// 见 `fx_anim`。
    pub(super) fx_extra: Rect,
    /// 动画编译：下一次绘制开新的一层（像素场各占一层，换数据时按各自的透明度交叉淡化）。
    layer_break: bool,
    /// 离屏阴影块按内容去重（[`effects`]：内容键 → 区域号）。
    pub(super) fx_shared: std::collections::HashMap<Vec<u32>, usize>,
    /// 点标记的相对颜料（[`SceneIr::marker_paints`]；动画编译用终点的）。
    pub(super) marker_paints: Vec<Arc<GpuFill>>,
    /// `marker_paints` 的下标 → 颜料记录号 + 1（每种颜料只建一条单位包围盒的记录；0 = 建不成）。
    marker_records: std::collections::HashMap<u32, u32>,
    /// egui 字体图集的副本（着色文字第一次用到时取一次；内层 `None` = 没有字体图集）。
    font_atlas: Option<Option<Arc<egui::ColorImage>>>,
    /// 动画中的效果组的组员表（[`super::anim`] 编译一组时设成 `Some`）：每个组员图元编译之前的
    /// （组员下标, 每种实例数）。之后的实例按它分给各自组员的动画槽（§2.24）。
    pub(super) member_marks: Option<Vec<(usize, [usize; INST_KINDS])>>,
    /// 动画编译（§2.25）：组员下标 → 这个组员的文字改画成的字形段（[`TextRun`]）。效果组里的文字、着色文字
    /// 由它画成带动画数据的字形（平移、换 galley 都在 GPU 上），阴影遮罩随之移动。空 = 照旧画 egui 文字。
    pub(super) text_runs: Vec<Option<Arc<[TextRun]>>>,
    /// 正在编译的组员（[`Self::text_runs`] 的下标；`member_prim` 设，效果组之外为 0）。
    pub(super) text_member: usize,
    /// 编译起点（`true`）：字形段按 [`TextRun::from_off`] 平移到起点位置。
    pub(super) text_from: bool,
    /// 动画编译：每个字形顶点的可见进度窗口（与 `data.glyphs` 一一对应；[`TextRun::window`]）。
    pub(super) glyph_windows: Vec<[f32; 2]>,
}

/// 动画中的一段文字的一次绘制（§2.25）：一个 galley、它在终点的位置、到起点的平移、可见的进度窗口。
/// 数值标签的过渡文字是多段（每个预排的 galley 一段，窗口按 [`crate::animate::Tween::apply`] 的选取规则），
/// 外加终点文字一段（窗口 [1, ∞)）；其余文字一段、一直可见。
#[derive(Clone)]
pub struct TextRun {
    /// 终点的文字形状（galley 换成这一段的，位置已按锚点修正）。
    pub(super) shape: egui::epaint::TextShape,
    /// 起点位置 − 终点位置（GPU 按缓动进度线性插值，与 CPU `lerp_pos` + 锚点修正相同）。
    pub(super) from_off: Vec2,
    /// 可见的缓动进度窗口 [lo, hi)（[`ALWAYS`] = 一直可见）。
    pub(super) window: [f32; 2],
}

/// 一直可见的进度窗口（[`TextRun::window`]；超出 [-1e9, 1e9] 的缓动进度不会出现）。
pub(super) const ALWAYS: [f32; 2] = [-1e9, 1e9];

/// 矩形的去向。
enum RectOut {
    /// SDF 实例。
    Instance(RectInstance),
    /// 看不见（透明、空）。
    Skip,
    /// 交给 CPU 细分（egui 把细矩形画成线段，SDF 与之不同；非有限坐标）。
    Mesh,
}

impl<'a> Compiler<'a> {
    pub(super) fn new(
        fonts: &'a dyn Fonts,
        metrics: TextMetrics,
        ppp: f32,
        base_clip: Rect,
        images: Option<&'a ImageStore>,
    ) -> Compiler<'a> {
        let mut tess = TessSink::new(fonts, metrics, ppp, base_clip);
        tess.images = images;
        Compiler {
            tess,
            clip: base_clip,
            alpha: 1.0,
            ppp,
            data: GpuSceneData::default(),
            anim: false,
            group_opacity: 1.0,
            unbake: 1.0,
            capture: None,
            images,
            ids: None,
            fx_anim: false,
            fx_extra: Rect::NOTHING,
            layer_break: false,
            fx_shared: std::collections::HashMap::new(),
            marker_paints: Vec::new(),
            marker_records: std::collections::HashMap::new(),
            font_atlas: None,
            member_marks: None,
            text_runs: Vec::new(),
            text_member: 0,
            text_from: false,
            glyph_windows: Vec::new(),
        }
    }

    /// 开始一个图元（标签 `tag` 的 IR 图元 `prim`）。
    pub(super) fn begin_element(&mut self, tag: u32, prim: &Prim) {
        let Some(t) = &mut self.ids else { return };
        if matches!(prim, Prim::Clip(_) | Prim::Alpha(_)) {
            return;
        }
        t.cur = t.meta.word(tag);
    }

    /// 状态描边（[`crate::scene::SceneIr::ghosts`]）：编译成线段，图元号带 `GHOST`（平时不可见）。
    pub(super) fn ghost(&mut self, tag: u32, prim: &Prim) {
        let Some(t) = &mut self.ids else { return };
        let word = t.meta.word(tag);
        if word == 0 || !t.meta.wants_ghost(word) {
            return;
        }
        self.end_prim();
        let saved = self.ids.as_ref().map_or(0, |t| t.cur);
        let before = self.data.segments.len();
        self.prim(prim);
        self.drain();
        let counts = kind_counts(&self.data);
        if let Some(t) = &mut self.ids {
            let k = &mut t.kinds[2];
            k.resize(before.max(k.len()), saved);
            k.resize(counts[2], word | super::state::GHOST);
            for (j, &n) in counts.iter().enumerate() {
                if j != 2 {
                    t.kinds[j].resize(n.max(t.kinds[j].len()), word | super::state::GHOST);
                }
            }
        }
    }

    /// 动画编译（[`super::anim`]）：之后的实例属于标签 `tag` 的图元（不补描边轮廓）。
    pub(super) fn set_state_tag(&mut self, tag: u32) {
        if let Some(t) = &mut self.ids {
            t.cur = t.meta.word(tag);
        }
    }

    /// 一个 IR 图元编译完：细分器里的网格立即收进来（图元号按实例对齐），新实例记上当前图元。
    pub(super) fn end_prim(&mut self) {
        if self.ids.is_none() {
            return;
        }
        self.drain();
        let counts = kind_counts(&self.data);
        let Some(t) = &mut self.ids else { return };
        for (k, &n) in counts.iter().enumerate() {
            let cur = t.cur;
            t.kinds[k].resize(n.max(t.kinds[k].len()), cur);
        }
    }

    /// 清空已编译的数据（动画编译的起点草稿复用同一个编译器），裁剪与不透明度设成给定值。
    pub(super) fn reset(&mut self, clip: Rect, alpha: f32) {
        let _ = self.tess.take_output();
        self.data = GpuSceneData::default();
        self.glyph_windows.clear();
        self.tess.set_clip(clip);
        self.clip = clip;
        Sink::set_alpha(&mut self.tess, alpha);
        self.alpha = alpha;
    }

    /// 编译一个效果组（[`compile`] 的分组逻辑；动画编译用）。
    pub(super) fn effect_group(&mut self, fx: &crate::scene::Effect, prims: &[Prim]) {
        self.effect(fx, prims);
    }

    /// 收尾（效果图集）。
    pub(super) fn finish(mut self) -> GpuSceneData {
        self.drain();
        self.finish_fx();
        self.data
    }

    fn a(&self, c: Color32) -> Color32 {
        let c = if self.alpha >= 1.0 {
            c
        } else {
            c.gamma_multiply(self.alpha.max(0.0))
        };
        if self.unbake == 1.0 {
            c
        } else {
            effects_scale(c, self.unbake)
        }
    }

    /// 编译一个图元（效果组之外；[`Prim::Effect`] 由 [`compile`] 分组处理）。
    pub(super) fn prim(&mut self, prim: &Prim) {
        let c = self;
        match prim {
            Prim::Effect(_) | Prim::EndEffect => {}
            Prim::Clip(r) => {
                c.tess.set_clip(*r);
                c.clip = *r;
            }
            Prim::Alpha(a) => {
                Sink::set_alpha(&mut c.tess, *a);
                c.alpha = *a;
            }
            Prim::Markers(list) => {
                c.drain();
                for m in list {
                    c.marker(m);
                    // 交互状态：跨图元合批的标记逐个记图元号（`SceneIr::marker_tags`）。
                    if let Some(t) = &mut c.ids {
                        let word = match t.marker_tags.get(t.marker_cursor) {
                            Some(&tag) => t.meta.word(tag),
                            None => t.cur,
                        };
                        t.marker_cursor += 1;
                        let n = c.data.points.len();
                        let k = &mut t.kinds[1];
                        k.resize(n.max(k.len()), word);
                    }
                }
            }
            Prim::Circle {
                center,
                radius,
                fill,
                stroke,
            } => {
                c.drain();
                c.marker(&Marker {
                    shape: MarkerShape::Circle,
                    center: *center,
                    radius: *radius,
                    fill: *fill,
                    stroke: *stroke,
                    paint: 0,
                });
            }
            Prim::Stroke { pts, closed, style } => {
                c.drain();
                c.stroke(pts, *closed, style);
            }
            Prim::Rect {
                rect,
                radius,
                fill,
                stroke,
            } => match c.rect_instance(*rect, *radius, *fill, *stroke) {
                RectOut::Instance(inst) => {
                    c.drain();
                    let start = c.data.rects.len() as u32;
                    c.data.rects.push(inst);
                    c.push_item(c.clip, Draw::Rects(start..start + 1));
                }
                RectOut::Skip => {}
                RectOut::Mesh => {
                    crate::scene::replay_prim(prim, &mut c.tess);
                    if c.ids.is_some() {
                        c.drain();
                        if let Some(t) = &mut c.ids {
                            let n = c.data.mesh.vertices.len();
                            let word = t.cur | super::state::THIN;
                            t.kinds[0].resize(n.max(t.kinds[0].len()), word);
                        }
                    }
                }
            },
            Prim::Trail {
                pts,
                half_widths,
                color,
            } => {
                c.drain();
                c.trail(pts, half_widths, *color);
            }
            Prim::Sector { sector, .. } => {
                if let Some(inst) = c.sector_instance(sector) {
                    c.drain();
                    let start = c.data.sectors.len() as u32;
                    c.data.sectors.push(inst);
                    c.push_item(c.clip, Draw::Sectors(start..start + 1));
                }
            }
            Prim::Painted { parts, cpu } => c.painted(parts, cpu),
            Prim::Field(f) => {
                c.drain();
                let i = c.data.fields.len() as u32;
                c.data.fields.push(f.clone());
                if c.anim {
                    // 动画场景：像素场单独成层（层缓存按层贴图，贴图时乘这个场的淡入淡出）。
                    c.layer_break = true;
                    c.push_item_unmerged(c.clip, Draw::Field(i));
                    c.layer_break = true;
                } else {
                    c.push_item(c.clip, Draw::Field(i));
                }
            }
            Prim::FillGradient { pts, gradient } => c.fill_gradient(pts, gradient),
            // 动画编译里有字形段的文字（效果组的组员，§2.25）：画成带动画数据的字形，阴影遮罩跟着动。
            Prim::Shape(Shape::Text(_)) if c.anim && c.runs_now().is_some() => {
                if let Some(runs) = c.runs_now()
                    && !c.emit_glyphs(&runs, 0)
                {
                    crate::scene::replay_prim(prim, &mut c.tess);
                }
            }
            other => crate::scene::replay_prim(other, &mut c.tess),
        }
    }

    /// CPU 细分器里积攒的形状：几何网格进 GPU 网格 buffer，文字 / 图片进 egui 形状层。
    pub(super) fn drain(&mut self) {
        for (clip, shape) in self.tess.take_output() {
            match shape {
                Shape::Mesh(m) if m.texture_id == TextureId::default() => {
                    let start = self.data.mesh.indices.len() as u32;
                    let first = self.data.mesh.vertices.len();
                    self.data.mesh.append_ref(&m);
                    if self.unbake != 1.0 {
                        for v in &mut self.data.mesh.vertices[first..] {
                            v.color = effects_scale(v.color, self.unbake);
                        }
                    }
                    let end = self.data.mesh.indices.len() as u32;
                    if end > start {
                        self.push_item(clip, Draw::Mesh(start..end));
                    }
                }
                shape => self.push_shape(clip, shape),
            }
        }
    }

    fn push_shape(&mut self, clip: Rect, shape: Shape) {
        if self.capture.is_some() {
            return;
        }
        let i = self.data.shapes.len();
        self.data.shapes.push((clip, shape));
        match self.data.layers.last_mut() {
            Some(SceneLayer::Shapes(r)) => r.end = i + 1,
            _ => self.data.layers.push(SceneLayer::Shapes(i..i + 1)),
        }
    }

    fn push_item(&mut self, clip: Rect, draw: Draw) {
        let last = match &mut self.capture {
            Some(list) => list.last_mut(),
            None => match self.data.layers.last() {
                Some(SceneLayer::Gpu(_)) if !self.layer_break => self.data.items.last_mut(),
                _ => None,
            },
        };
        if let Some(last) = last
            && last.clip == clip
        {
            match (&mut last.draw, &draw) {
                (Draw::Points(a), Draw::Points(b))
                | (Draw::PaintedPoints(a), Draw::PaintedPoints(b))
                | (Draw::Segments(a), Draw::Segments(b))
                | (Draw::Mesh(a), Draw::Mesh(b))
                | (Draw::Rects(a), Draw::Rects(b))
                | (Draw::Sectors(a), Draw::Sectors(b))
                | (Draw::Trails(a), Draw::Trails(b))
                | (Draw::Shadows(a), Draw::Shadows(b))
                | (Draw::Glyphs(a), Draw::Glyphs(b))
                    if a.end == b.start =>
                {
                    a.end = b.end;
                    return;
                }
                _ => {}
            }
        }
        self.push_item_unmerged(clip, draw);
    }

    /// 加一次绘制（不与前一次合并）。
    fn push_item_unmerged(&mut self, clip: Rect, draw: Draw) {
        if let Some(list) = &mut self.capture {
            list.push(Item { clip, draw });
            return;
        }
        let i = self.data.items.len();
        self.data.items.push(Item { clip, draw });
        match self.data.layers.last_mut() {
            Some(SceneLayer::Gpu(r)) if !self.layer_break => r.end = i + 1,
            _ => self.data.layers.push(SceneLayer::Gpu(i..i + 1)),
        }
        self.layer_break = false;
    }

    fn marker(&mut self, m: &Marker) {
        if m.radius.is_nan()
            || (m.radius <= 0.0 && !self.anim)
            || !m.center.x.is_finite()
            || !m.center.y.is_finite()
        {
            return;
        }
        // 相对颜料（列式点 > 5 万行）：颜色是白色 × 整体不透明度（颜料自己的不透明度在记录 / 色标里）。
        let paint = if m.fill.is_some() {
            self.marker_record(m.paint)
        } else {
            0
        };
        let fill = match m.fill {
            Some(_) if paint != 0 => self.a(Color32::WHITE),
            Some(c) => self.a(c),
            None => Color32::TRANSPARENT,
        };
        let (sw, stroke) = m
            .stroke
            .map(|(w, c)| (w.max(0.0), self.a(c)))
            .unwrap_or((0.0, Color32::TRANSPARENT));
        if fill.a() == 0 && (stroke.a() == 0 || sw <= 0.0) && !self.anim {
            return;
        }
        let start = self.data.points.len() as u32;
        self.data.points.push(PointInstance {
            center: [m.center.x, m.center.y],
            radius: m.radius,
            stroke_width: sw,
            fill: pack(fill),
            stroke: pack(stroke),
            // 8～15 位：相对颜料的记录号 + 1（≤ 255，见 `set_marker_paints`）；
            // 高 16 位：透明组的 opacity（0 表示不是透明组）。
            shape: m.shape as u32
                | (paint << 8)
                | if self.group_opacity < 1.0 {
                    ((self.group_opacity.clamp(1.0 / 65535.0, 1.0) * 65535.0).round() as u32) << 16
                } else {
                    0
                },
        });
        // 着色的点单独一种绘制（自己的 pipeline），没有颜料的点的片元不变（§2.24）。
        let range = start..start + 1;
        self.push_item(
            self.clip,
            if paint != 0 {
                Draw::PaintedPoints(range)
            } else {
                Draw::Points(range)
            },
        );
    }

    /// 设置点标记的相对颜料（[`SceneIr::marker_paints`]），并按顺序先建好前 255 种的记录：记录号要放进
    /// 实例 `shape` 的 8～15 位（实例保持 28 B，没有颜料的点不多带一个字），所以要在别的着色图元之前
    /// 占住 1..=255 号。例：两种颜料、空表 → 记录号 1、2。
    pub(super) fn set_marker_paints(&mut self, paints: &[Arc<GpuFill>]) {
        self.marker_paints = paints.to_vec();
        for index in 1..=paints.len().min(255) as u32 {
            self.marker_record(index);
        }
    }

    /// 点标记相对颜料 `index`（[`Marker::paint`]）的记录号 + 1：每种颜料第一次用到时按单位包围盒
    /// [-1, 1]² 建一条记录，所有点共用（片元按各自的 `center ± radius` 换算，见 `paint_fill_rel`）。
    /// 没有这个颜料、图片未就绪、表满或记录号超过 255（放不进实例的 8 位）时返回 0（画实色代表色）。
    /// 例：`marker_record(1)` → 1，再调 → 1。
    fn marker_record(&mut self, index: u32) -> u32 {
        if index == 0 {
            return 0;
        }
        if let Some(&id) = self.marker_records.get(&index) {
            return id;
        }
        let unit = Rect::from_min_max(Pos2::new(-1.0, -1.0), Pos2::new(1.0, 1.0));
        let id = self
            .marker_paints
            .get(index as usize - 1)
            .and_then(|f| self.data.paints.add(f, unit, 1.0, self.images))
            .filter(|&id| id <= 255)
            .unwrap_or(0);
        self.marker_records.insert(index, id);
        id
    }

    /// 与 `TessSink::rect`（egui `tessellate_rect`，Middle 描边、按物理像素取整）相同的几何：
    /// 描边盖住填充时改成描边色的填充；取整到物理像素；外扩半个描边、修正圆角。
    fn rect_instance(
        &self,
        r: Rect,
        radius: [f32; 4],
        fill: Option<Color32>,
        stroke: Option<(f32, Color32)>,
    ) -> RectOut {
        use egui::emath::GuiRounding;
        if !(r.width() >= 0.0 && r.height() >= 0.0) {
            return RectOut::Skip;
        }
        if ![r.min.x, r.min.y, r.max.x, r.max.y]
            .iter()
            .all(|v| v.is_finite())
        {
            return RectOut::Mesh;
        }
        let ppp = self.ppp;
        let feather = 1.0 / ppp;
        let mut fill = fill.map(|f| self.a(f)).unwrap_or(Color32::TRANSPARENT);
        let (mut sw, mut sc) = stroke
            .map(|(w, c)| (w, self.a(c)))
            .unwrap_or((0.0, Color32::TRANSPARENT));
        if sw == 0.0 {
            sc = Color32::TRANSPARENT;
        }
        // CPU `rect` 的半径：按原矩形短边的一半夹住，取整成 u8（egui `CornerRadius`）。
        let max = r.width().min(r.height()) / 2.0;
        let cr = radius.map(|v| f32::from(v.clamp(0.0, max).round().min(255.0) as u8));
        let mut rect = Rect::from_min_max(
            r.min.max(Pos2::new(-1e7, -1e7)),
            r.max.min(Pos2::new(1e7, 1e7)),
        );
        let stroke_empty = |w: f32, c: Color32| w <= 0.0 || c == Color32::TRANSPARENT;
        if !stroke_empty(sw, sc) {
            let with = rect.expand(sw * 0.5);
            if with.size().min_elem() <= 2.0 * sw + 0.5 * feather {
                rect = with;
                fill = sc;
                sw = 0.0;
                sc = Color32::TRANSPARENT;
            }
        }
        if stroke_empty(sw, sc)
            && (rect.width() <= 2.0 * feather || rect.height() <= 2.0 * feather)
            && !self.anim
        {
            // egui 把细矩形画成线段（细于一像素时按宽度变淡）：交给 CPU 细分，保持一致。
            return if fill.a() == 0 {
                RectOut::Skip
            } else {
                RectOut::Mesh
            };
        }
        if fill.a() == 0 && stroke_empty(sw, sc) && !self.anim {
            return RectOut::Skip;
        }
        // 取整（egui `Stroke::round_rect_to_pixel`；描边宽为 0 时按无描边）。
        let odd = |x: f32| (x * 0.5 + 0.25).fract() > 0.5;
        rect = if sw <= 0.0 {
            rect.round_to_pixels(ppp)
        } else if sw <= feather || odd(ppp * sw) {
            rect.round_to_pixel_center(ppp)
        } else {
            rect.round_to_pixels(ppp)
        };
        let (sw, sc) = if stroke_empty(sw, sc) {
            (0.0, Color32::TRANSPARENT)
        } else {
            (sw, sc)
        };
        // 外框：Middle 描边外扩一半，圆角加一半；非零圆角再加 0.4、至少是描边宽 + 0.1；再按外框短边一半夹住。
        rect = rect.expand(sw * 0.5);
        let half = rect.size().min_elem() * 0.5;
        let outer = cr.map(|v| {
            if v == 0.0 {
                0.0
            } else {
                (v + sw * 0.5 + 0.4).max(sw + 0.1).min(half)
            }
        });
        // 超大矩形（背景）：裁到可见区附近，避免 shader 里 f32 精度不够。
        if rect.width() > 1e5 || rect.height() > 1e5 {
            let limit = self
                .clip
                .expand(64.0 + sw + outer.iter().copied().fold(0.0, f32::max));
            rect = rect.intersect(limit);
            if !(self.anim || rect.width() > 0.0 && rect.height() > 0.0) {
                return RectOut::Skip;
            }
        }
        RectOut::Instance(RectInstance {
            min: [rect.min.x, rect.min.y],
            max: [rect.max.x, rect.max.y],
            radius: outer,
            stroke_width: sw,
            fill: pack(fill),
            stroke: pack(sc),
            paint: 0,
        })
    }

    /// 扇形实例：圆角按 d3 `arc().cornerRadius` 的上限夹住（环宽一半；窄扇形按内切圆）。
    fn sector_instance(&self, s: &crate::scene::Sector) -> Option<SectorInstance> {
        use std::f32::consts::{FRAC_PI_2, PI};
        let fill = s.fill.map(|c| self.a(c)).unwrap_or(Color32::TRANSPARENT);
        let (sw, sc) = s
            .stroke
            .map(|(w, c)| (w.max(0.0), self.a(c)))
            .unwrap_or((0.0, Color32::TRANSPARENT));
        let (sw, sc) = if sw <= 0.0 || sc.a() == 0 {
            (0.0, Color32::TRANSPARENT)
        } else {
            (sw, sc)
        };
        if fill.a() == 0 && sw == 0.0 && !self.anim {
            return None;
        }
        let (r0, r1) = (s.r0.max(0.0), s.r1);
        let span = (s.a1 - s.a0).clamp(0.0, 2.0 * PI);
        let degenerate = !(r1 > r0 && span > 0.0);
        if (degenerate && !(self.anim && r1 >= r0 && span >= 0.0))
            || !(s.center.x.is_finite() && s.center.y.is_finite())
        {
            return None;
        }
        let mut corner = s.corner.max(0.0).min((r1 - r0) / 2.0);
        let h = span / 2.0;
        if h < FRAC_PI_2 {
            let sin = h.sin();
            corner = corner.min(r1 * sin / (1.0 + sin));
        }
        // 包围盒：两条半径边的端点，加上外弧经过的坐标轴方向上的点。
        let (a0, a1) = (s.a0, s.a0 + span);
        let mut bb = Rect::NOTHING;
        let at = |a: f32, r: f32| s.center + Vec2::angled(a) * r;
        for a in [a0, a1] {
            bb.extend_with(at(a, r0));
            bb.extend_with(at(a, r1));
        }
        let mut k = (a0 / FRAC_PI_2).ceil();
        while k * FRAC_PI_2 <= a1 {
            bb.extend_with(at(k * FRAC_PI_2, r1));
            k += 1.0;
        }
        Some(SectorInstance {
            center: [s.center.x, s.center.y],
            bmin: [bb.min.x, bb.min.y],
            bmax: [bb.max.x, bb.max.y],
            geom: [r0, r1, a0, a1],
            corner,
            stroke_width: sw,
            fill: pack(fill),
            stroke: pack(sc),
            paint: 0,
        })
    }

    /// trail：与 `shape::draw_trail` 逐段相同（非有限端点的段跳过；圆在第一段的起点与每段终点）。
    fn trail(&mut self, pts: &[Pos2], half_widths: &[f32], color: Color32) {
        let color = self.a(color);
        if color.a() == 0 && !self.anim {
            return;
        }
        let n = pts.len().min(half_widths.len());
        let start = self.data.trails.len() as u32;
        let finite = |p: Pos2| p.x.is_finite() && p.y.is_finite();
        for i in 0..n.saturating_sub(1) {
            let (a, b) = (pts[i], pts[i + 1]);
            if !finite(a) || !finite(b) {
                continue;
            }
            self.data.trails.push(TrailInstance {
                a: [a.x, a.y],
                b: [b.x, b.y],
                half_widths: [half_widths[i], half_widths[i + 1]],
                color: pack(color),
                flags: u32::from(i == 0),
                paint: 0,
            });
        }
        let end = self.data.trails.len() as u32;
        if end > start {
            self.push_item(self.clip, Draw::Trails(start..end));
        }
    }

    /// 着色的几何（[`Prim::Painted`]）：先给每块几何的颜料建记录（图片还没就绪、表满时整块改画 CPU 图元），
    /// 再按几何发 SDF / 线段 / 覆盖率网格实例，实例带颜料记录号。
    fn painted(&mut self, parts: &[PaintPart], cpu: &[Prim]) {
        let mut ids = Vec::with_capacity(parts.len());
        for part in parts {
            let id = match &part.fill {
                None => 0,
                Some(f) => match self.data.paints.add(f, part.bbox, 1.0, self.images) {
                    Some(id) => id,
                    None => {
                        for p in cpu {
                            crate::scene::replay_prim(p, &mut self.tess);
                        }
                        return;
                    }
                },
            };
            ids.push(id);
        }
        for (part, id) in parts.iter().zip(ids) {
            // 文字的几何是 `cpu` 里的文字形状。
            if let PaintGeom::Text { .. } = part.geom {
                self.painted_text(cpu, id);
                continue;
            }
            self.paint_part(&part.geom, id);
        }
    }

    /// 着色文字（[`PaintGeom::Text`]，§2.24）：`cpu` 里的每个文字形状按 egui 的规则细分成字形四边形，
    /// 字形的覆盖率块从 egui 字体图集复制进颜料的图片图集（相同的块共用），顶点带颜料记录号，片元
    /// 逐像素取颜料 × 覆盖率（`glyphs.wgsl`）。
    ///
    /// 动画编译（§2.25）：这个图元有字形段（[`Self::runs_now`]）时按字形段画（起点 / 终点各一份，GPU 插值）；
    /// 没有时（静止的着色文字）照常画成字形、记录是静止的。
    /// 不着色、画 `cpu`（egui 文字，代表色）的情况：颜料号为 0；静止的效果图集内容（文字遮罩另有路径）；
    /// 没有字体图集；图集满。
    /// 例：`painted_text(&[Prim::Shape(文字 "AB")], 3)` → 12 个字形顶点、一个 `Draw::Glyphs`。
    fn painted_text(&mut self, cpu: &[Prim], id: u32) {
        let replay = |c: &mut Self| {
            for p in cpu {
                crate::scene::replay_prim(p, &mut c.tess);
            }
        };
        if id == 0 {
            replay(self);
            return;
        }
        if self.anim
            && let Some(runs) = self.runs_now()
        {
            if !self.emit_glyphs(&runs, id) {
                replay(self);
            }
            return;
        }
        if self.capture.is_some() {
            replay(self);
            return;
        }
        let runs: Vec<TextRun> = cpu
            .iter()
            .filter_map(|p| match p {
                Prim::Shape(Shape::Text(t)) => Some(TextRun {
                    shape: t.clone(),
                    from_off: Vec2::ZERO,
                    window: ALWAYS,
                }),
                _ => None,
            })
            .collect();
        if !self.emit_glyphs(&runs, id) {
            replay(self);
        }
    }

    /// 当前组员的字形段（[`Self::text_runs`]；没有时 `None`）。
    /// 例：`text_runs = [None, Some(段)]`、`text_member = 1` → `Some(段)`。
    pub(super) fn runs_now(&self) -> Option<Arc<[TextRun]>> {
        self.text_runs.get(self.text_member).cloned().flatten()
    }

    /// 字形段画成字形顶点（一个 `Draw::Glyphs`）：每段按 egui 的规则细分（编译起点时先平移 `from_off`），
    /// 覆盖率块复制进颜料的图片图集。`paint` 为颜料记录号 + 1；0 = 实色，顶点色取 egui 细分出的文字颜色
    /// （已含 `opacity_factor`）× 整体不透明度。动画编译时每个顶点记下段的可见窗口。
    /// 没有字体图集、图集满时返回 `false`（调用方改画 egui 文字）。
    /// 例：一段 "AB"、`paint` 3 → 12 个顶点、`true`；图集满 → `false`，什么也不加。
    pub(super) fn emit_glyphs(&mut self, runs: &[TextRun], paint: u32) -> bool {
        if self.font_atlas.is_none() {
            let mut img = None;
            self.tess
                .fonts()
                .with_font_atlas(&mut |i| img = Some(Arc::new(i.clone())));
            self.font_atlas = Some(img);
        }
        let Some(Some(atlas)) = self.font_atlas.clone() else {
            return false;
        };
        let [tw, th] = atlas.size;
        let mut tess = egui::epaint::Tessellator::new(
            self.ppp,
            egui::epaint::TessellationOptions::default(),
            atlas.size,
            Vec::new(),
        );
        // 白色 × 整体不透明度（颜料自己的不透明度在记录里，代表色的 alpha 不再乘）。
        let base = self.a(Color32::WHITE);
        let mut verts: Vec<GlyphVertex> = Vec::new();
        let mut windows: Vec<[f32; 2]> = Vec::new();
        for run in runs {
            let mut t = run.shape.clone();
            if self.text_from {
                t.pos += run.from_off;
            }
            let mut mesh = egui::epaint::Mesh::default();
            tess.tessellate_text(&t, &mut mesh);
            let painted = pack(base.gamma_multiply(t.opacity_factor));
            // egui 的字形（以及下划线等实心矩形）都是四个顶点一组（`add_rect_with_uv`）：每组一个覆盖率块。
            let mut quads = Vec::with_capacity(mesh.vertices.len() / 4);
            for q in mesh.vertices.chunks_exact(4) {
                let (mut u0, mut v0, mut u1, mut v1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for v in q {
                    u0 = u0.min(v.uv.x * tw as f32);
                    v0 = v0.min(v.uv.y * th as f32);
                    u1 = u1.max(v.uv.x * tw as f32);
                    v1 = v1.max(v.uv.y * th as f32);
                }
                // 外扩 1 像素：双线性取样在块边上读到的是图集里的真实邻居（通常是 0）。
                let x0 = (u0.floor() as i64 - 1).clamp(0, tw as i64) as u32;
                let y0 = (v0.floor() as i64 - 1).clamp(0, th as i64) as u32;
                let x1 = (u1.ceil() as i64 + 1).clamp(0, tw as i64) as u32;
                let y1 = (v1.ceil() as i64 + 1).clamp(0, th as i64) as u32;
                let key = [x0, y0, (x1 - x0).max(1), (y1 - y0).max(1)];
                let alpha = || {
                    let mut out = Vec::with_capacity((key[2] * key[3]) as usize);
                    for y in key[1]..key[1] + key[3] {
                        for x in key[0]..key[0] + key[2] {
                            let i = y as usize * tw + x as usize;
                            out.push(atlas.pixels.get(i).map_or(0, |c| c.a()));
                        }
                    }
                    out
                };
                let Some(pos) = self.data.paints.glyph(key, alpha) else {
                    return false;
                };
                quads.push([pos[0] as f32 - x0 as f32, pos[1] as f32 - y0 as f32]);
            }
            for &i in &mesh.indices {
                let i = i as usize;
                let (Some(v), Some(off)) = (mesh.vertices.get(i), quads.get(i / 4)) else {
                    continue;
                };
                verts.push(GlyphVertex {
                    pos: [v.pos.x, v.pos.y],
                    uv: [v.uv.x * tw as f32 + off[0], v.uv.y * th as f32 + off[1]],
                    // 实色文字：egui 细分出的顶点色（含文字颜色与 opacity_factor）× 整体不透明度。
                    color: if paint != 0 {
                        painted
                    } else {
                        pack(self.a(v.color))
                    },
                    paint,
                });
                windows.push(run.window);
            }
        }
        if verts.is_empty() {
            return true;
        }
        self.drain();
        let start = self.data.glyphs.len() as u32;
        self.data.glyphs.extend(verts);
        if self.anim {
            self.glyph_windows.extend(windows);
        }
        let end = self.data.glyphs.len() as u32;
        self.push_item(self.clip, Draw::Glyphs(start..end));
        true
    }

    /// 渐变填充（[`Prim::FillGradient`]）：CPU 路径按 12 px 网格的顶点色，这里逐像素查 LUT（同一个包围盒）。
    fn fill_gradient(&mut self, pts: &[Pos2], gradient: &Gradient) {
        if pts.len() < 3 {
            return;
        }
        let fill = GpuFill::gradient(gradient);
        // 整体不透明度在顶点色里（`paint_fill` 乘 `base.a`），记录只带颜料自己的不透明度。
        match self
            .data
            .paints
            .add(&fill, Rect::from_points(pts), 1.0, None)
        {
            Some(id) => self.coverage_mesh(id, |t| t.fill(pts, Color32::WHITE)),
            None => Sink::fill_gradient(&mut self.tess, pts, gradient),
        }
    }

    /// 后台细分一块白色填充（覆盖率），顶点的 uv.x 标上颜料记录号（`mesh.wgsl`）。
    fn coverage_mesh(&mut self, id: u32, draw: impl FnOnce(&mut TessSink<'_>)) {
        self.drain();
        // 顶点色 = 白色 × 整体不透明度 × 覆盖率（`paint_fill` 乘 `base.a`）。
        draw(&mut self.tess);
        let v0 = self.data.mesh.vertices.len();
        self.drain();
        for v in &mut self.data.mesh.vertices[v0..] {
            v.uv = Pos2::new(id as f32, 0.0);
        }
    }

    /// 一块着色几何（`id` 为 0 时按几何里的实色画）。
    fn paint_part(&mut self, geom: &PaintGeom, id: u32) {
        match geom {
            PaintGeom::Polygon { pts, color } => {
                if id == 0 {
                    self.tess.fill(pts, *color);
                } else if pts.len() >= 3 {
                    self.coverage_mesh(id, |t| t.fill(pts, Color32::WHITE));
                }
            }
            PaintGeom::Rings { rings, color } => {
                if id == 0 {
                    self.tess.fill_rings(rings, *color);
                } else {
                    self.coverage_mesh(id, |t| t.fill_rings(rings, Color32::WHITE));
                }
            }
            PaintGeom::Rect {
                rect,
                radius,
                fill,
                stroke,
            } => {
                // 描边盖住填充（细矩形）时 `rect_instance` 改成描边色的填充，这时不着色。
                let covered = stroke.is_some_and(|(w, c)| {
                    w > 0.0
                        && self.a(c) != Color32::TRANSPARENT
                        && rect.expand(w * 0.5).size().min_elem() <= 2.0 * w + 0.5 / self.ppp
                });
                let fill_color = if id == 0 { *fill } else { Color32::WHITE };
                match self.rect_instance(*rect, *radius, Some(fill_color), *stroke) {
                    RectOut::Instance(mut inst) => {
                        if !covered {
                            inst.paint = id;
                        }
                        self.drain();
                        let start = self.data.rects.len() as u32;
                        self.data.rects.push(inst);
                        self.push_item(self.clip, Draw::Rects(start..start + 1));
                    }
                    RectOut::Skip => {}
                    RectOut::Mesh => {
                        if id == 0 {
                            self.tess.rect(*rect, *radius, Some(*fill), *stroke);
                        } else {
                            let pts = crate::shape::rounded_rect_pts(*rect, *radius);
                            self.coverage_mesh(id, |t| t.fill(&pts, Color32::WHITE));
                            if let Some((w, c)) = stroke {
                                self.stroke(&pts, true, &LineStyle::solid(*w, *c));
                            }
                        }
                    }
                }
            }
            PaintGeom::Sector(s) => {
                let mut s = *s;
                if id != 0 {
                    s.fill = Some(Color32::WHITE);
                }
                if let Some(mut inst) = self.sector_instance(&s) {
                    inst.paint = id;
                    self.drain();
                    let start = self.data.sectors.len() as u32;
                    self.data.sectors.push(inst);
                    self.push_item(self.clip, Draw::Sectors(start..start + 1));
                }
            }
            PaintGeom::Stroke { pts, closed, style } => {
                if id == 0 {
                    self.drain();
                    self.stroke(pts, *closed, style);
                    return;
                }
                let mut style = style.clone();
                style.color = Color32::WHITE;
                self.drain();
                let start = self.data.segments.len();
                self.stroke(pts, *closed, &style);
                for seg in &mut self.data.segments[start..] {
                    seg.paint = id;
                }
            }
            PaintGeom::Trail {
                pts,
                half_widths,
                color,
            } => {
                // 着色时实例颜色是白色 × 整体不透明度（`paint_fill` 乘 `base.a`），每段带同一个颜料号。
                let start = self.data.trails.len();
                let c = if id == 0 { *color } else { Color32::WHITE };
                self.trail(pts, half_widths, c);
                for t in &mut self.data.trails[start..] {
                    t.paint = id;
                }
            }
            // 文字的几何在 CPU 图元里，由 `painted` 交给 `painted_text`。
            PaintGeom::Text { .. } => {}
        }
    }

    /// 与 `TessSink::stroke` 相同的规则（虚线切段、去重、尖角断开、端头）。
    fn stroke(&mut self, pts: &[Pos2], closed: bool, style: &LineStyle) {
        let color = self.a(style.color);
        if pts.len() < 2 || ((style.width <= 0.0 || color.a() == 0) && !self.anim) {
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
        let mut pts: Vec<Pos2> = pts.to_vec();
        if !self.anim {
            pts.dedup_by(|a, b| (*a - *b).length_sq() < 1e-6);
            while closed && pts.len() > 2 && (pts[0] - pts[pts.len() - 1]).length_sq() < 1e-4 {
                pts.pop();
            }
        }
        if pts.len() < 2 {
            if cap == Cap::Round && width > 0.0 && !pts.is_empty() {
                let alpha = self.alpha;
                self.alpha = 1.0;
                self.marker(&Marker {
                    shape: MarkerShape::Circle,
                    center: pts[0],
                    radius: width / 2.0,
                    fill: Some(color),
                    stroke: None,
                    paint: 0,
                });
                self.alpha = alpha;
            }
            return;
        }
        if width > 1.0
            && pts.len() >= 3
            && !self.anim
            && let Some(segs) = crate::canvas::split_sharp(&pts, closed)
        {
            let cap = if closed { Cap::Butt } else { cap };
            for seg in &segs {
                self.polyline(seg, false, width, color, cap);
            }
            return;
        }
        let cap_bits = match cap {
            Cap::Butt => 0,
            Cap::Round if width > 1.5 => 1,
            Cap::Round => 0,
            Cap::Square => 2,
        };
        let n = pts.len();
        let count = if closed && n > 2 { n } else { n - 1 };
        let start = self.data.segments.len() as u32;
        let p = |i: usize| [pts[i].x, pts[i].y];
        for i in 0..count {
            let (ia, ib) = (i, (i + 1) % n);
            let mut flags = 0u32;
            let prev = if closed && n > 2 {
                flags |= 1;
                p((i + n - 1) % n)
            } else if i > 0 {
                flags |= 1;
                p(i - 1)
            } else {
                flags |= cap_bits << 2;
                p(ia)
            };
            let next = if closed && n > 2 {
                flags |= 2;
                p((i + 2) % n)
            } else if i + 2 < n {
                flags |= 2;
                p(i + 2)
            } else {
                flags |= cap_bits << 4;
                p(ib)
            };
            self.data.segments.push(SegmentInstance {
                a: p(ia),
                b: p(ib),
                prev,
                next,
                width,
                color: pack(color),
                flags,
                paint: 0,
            });
        }
        let end = self.data.segments.len() as u32;
        if end > start {
            self.push_item(self.clip, Draw::Segments(start..end));
        }
    }
}

/// 上传好的 GPU 场景（`Send + Sync`；随 `ChartScene` 由 `Arc` 共享，最后一个引用释放时 wgpu 延迟销毁）。
pub struct GpuScene {
    items: Vec<Item>,
    /// 层（按绘制顺序）。
    pub layers: Vec<SceneLayer>,
    pub(super) points: Option<wgpu::Buffer>,
    pub(super) segments: Option<wgpu::Buffer>,
    pub(super) rects: Option<wgpu::Buffer>,
    pub(super) sectors: Option<wgpu::Buffer>,
    pub(super) trails: Option<wgpu::Buffer>,
    /// 着色文字的字形顶点（[`GlyphVertex`]）。
    pub(super) glyphs: Option<wgpu::Buffer>,
    /// 着色文字的 pipeline（[`PipelineKind::Glyphs`]；场景里没有着色文字时不取）。
    glyph_pipeline: Option<wgpu::RenderPipeline>,
    pub(super) mesh: Option<(wgpu::Buffer, wgpu::Buffer)>,
    /// 动画（P6）：from / to / 记录 buffer、计算 pipeline 与动画 pipeline（[`super::anim`]）。
    pub anim: Option<super::anim::AnimBuffers>,
    shadows: Option<wgpu::Buffer>,
    composites: Option<wgpu::Buffer>,
    composite_region: Vec<u32>,
    fx: Option<Arc<effects::FxAtlas>>,
    fx_blur: wgpu::RenderPipeline,
    /// 视图统一变量槽（group 0）：同一场景一帧里画在几个位置（两个视口、同一张图出现两次）时每个位置一个槽，
    /// 回调在 `prepare` 里按帧号认领（[`ScenePaint::frame`]），`paint` 用认领到的槽（§2.20）。槽 0 也给计时用。
    views: Mutex<Vec<ViewSlot>>,
    view_layout: wgpu::BindGroupLayout,
    /// 颜料表（group 1）。
    paint_bind: wgpu::BindGroup,
    /// 可写的颜料表视图（动画中按当前包围盒重算记录，§2.22；只有动画场景里有着色图元 morph 时才有）。
    pub(super) paint_table: Option<wgpu::TextureView>,
    /// 颜料统计。
    pub paint_stats: super::paint::PaintStats,
    pipelines: [wgpu::RenderPipeline; 8],
    /// 带相对颜料的点的 pipeline（[`Draw::PaintedPoints`]；场景里没有时不取）。
    pub(super) painted_points: Option<wgpu::RenderPipeline>,
    /// 每层是否走层缓存（实例多的层）。
    heavy: Vec<bool>,
    cache_uniform: wgpu::Buffer,
    cache_bind: wgpu::BindGroup,
    blit: wgpu::RenderPipeline,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    caches: HashMap<usize, Arc<CacheSlot>>,
    budget: Arc<CacheBudget>,
    pipelines_format: wgpu::TextureFormat,
    /// 像素场（[`super::field`]）。
    fields: Vec<super::field::GpuField>,
    /// 层缓存重画期间每个场的着色 bind group（持有临时累积纹理；提交后清掉）。
    field_binds: Mutex<Vec<Option<wgpu::BindGroup>>>,
    /// 上传的字节数。
    pub bytes: u64,
    /// 点、线段实例数、网格顶点数、圆角矩形、扇形与 trail 段实例数。
    pub counts: [usize; 6],
    /// 效果：解析阴影实例数、合成实例数、离屏块数、要模糊的块数。
    pub fx_counts: [usize; 4],
    /// 交互状态（P7；[`super::state`]）：有它时状态变化只写 GPU buffer，不重建场景。
    pub state: Option<Arc<super::state::GpuState>>,
    /// 每种实例（网格、点、线段、矩形、扇形、trail）的状态 bind group（group 2）。
    state_binds: [wgpu::BindGroup; INST_KINDS],
    /// 每种实例按图元号的连续段（覆盖层只画热集合的实例；网格逐顶点，不用）。
    runs: [InstRuns; 6],
}

/// 一种实例按图元号的连续段（编译时记下，后台建好）：悬停的覆盖层只画热集合那几个图元的实例区间，
/// 不再对全部实例跑顶点着色再剔除（100 万点约 14 ms → 亚毫秒，§2.21）。
#[derive(Default)]
pub(crate) struct InstRuns {
    /// 段的起点（实例号，升序），末尾多一项总数。
    starts: Vec<u32>,
    /// 每段的图元号（`ID_MASK` 之后）。
    ids: Vec<u32>,
    /// 按图元号排序的段号（段的图元号本来就不降时为空）。
    order: Vec<u32>,
}

impl InstRuns {
    /// 由逐实例的图元号字建段。
    pub(crate) fn build(words: &[u32]) -> InstRuns {
        let mut runs = InstRuns::default();
        let mut prev = None;
        for (i, w) in words.iter().enumerate() {
            let id = w & super::state::ID_MASK;
            if prev != Some(id) {
                runs.starts.push(i as u32);
                runs.ids.push(id);
                prev = Some(id);
            }
        }
        if runs.ids.is_empty() {
            return runs;
        }
        runs.starts.push(words.len() as u32);
        if runs.ids.windows(2).any(|w| w[0] > w[1]) {
            runs.order = (0..runs.ids.len() as u32).collect();
            let ids = &runs.ids;
            runs.order.sort_by_key(|&r| (ids[r as usize], r));
        }
        runs.ids.shrink_to_fit();
        runs.starts.shrink_to_fit();
        runs
    }

    /// 图元 `id` 的实例区间（按起点升序）追加到 `out`。
    pub(crate) fn ranges_of(&self, id: u32, out: &mut Vec<Range<u32>>) {
        let run = |r: usize| self.starts[r]..self.starts[r + 1];
        if self.order.is_empty() {
            let lo = self.ids.partition_point(|&x| x < id);
            let hi = self.ids.partition_point(|&x| x <= id);
            out.extend((lo..hi).map(run));
        } else {
            let key = |r: &u32| self.ids[*r as usize];
            let lo = self.order.partition_point(|r| key(r) < id);
            let hi = self.order.partition_point(|r| key(r) <= id);
            out.extend(self.order[lo..hi].iter().map(|&r| run(r as usize)));
        }
    }
}

/// 热集合的实例区间（每种实例一组，按起点升序、不重叠）：覆盖层按它只画这几个区间。
pub struct HotRanges {
    kinds: [Vec<Range<u32>>; 6],
}

impl HotRanges {
    /// `kind` 的区间与 `r` 的交，按顺序。
    fn clip(&self, kind: usize, r: &Range<u32>) -> impl Iterator<Item = Range<u32>> + '_ {
        let v = self.kinds.get(kind).map_or(&[][..], |v| &v[..]);
        let lo = v.partition_point(|x| x.end <= r.start);
        let (a, b) = (r.start, r.end);
        v[lo..]
            .iter()
            .take_while(move |x| x.start < b)
            .map(move |x| x.start.max(a)..x.end.min(b))
            .filter(|x| x.start < x.end)
    }

    /// 实例总数（测试、诊断）。
    pub fn instances(&self) -> u64 {
        self.kinds
            .iter()
            .flatten()
            .map(|r| u64::from(r.end - r.start))
            .sum()
    }
}

/// 一个视图统一变量槽：普通视图与悬停覆盖层的视图（`_pad` = 2：只画热集合；走层缓存的层贴图之后，把悬停的
/// 图元画在上面，悬停移动不重画整层，§3.8）。
struct ViewSlot {
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    overlay_uniform: wgpu::Buffer,
    overlay_bind: wgpu::BindGroup,
    last: Option<ViewUniform>,
    last_overlay: Option<ViewUniform>,
    /// 最后认领它的帧号（[`ScenePaint::frame`]）。
    frame: u64,
}

impl ViewSlot {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> ViewSlot {
        let make = || {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("eguichart view"),
                size: std::mem::size_of::<ViewUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("eguichart view"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            (buffer, bind)
        };
        let (uniform, bind) = make();
        let (overlay_uniform, overlay_bind) = make();
        ViewSlot {
            uniform,
            bind,
            overlay_uniform,
            overlay_bind,
            last: None,
            last_overlay: None,
            frame: u64::MAX,
        }
    }

    fn write(&mut self, queue: &wgpu::Queue, view: ViewUniform) {
        if self.last != Some(view) {
            queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&view));
            self.last = Some(view);
        }
    }

    fn write_overlay(&mut self, queue: &wgpu::Queue, mut view: ViewUniform) {
        view._pad = 2.0;
        if self.last_overlay != Some(view) {
            queue.write_buffer(&self.overlay_uniform, 0, bytemuck::bytes_of(&view));
            self.last_overlay = Some(view);
        }
    }
}

/// 一个场景最多的视图槽（超过时复用最后一个：同一场景一帧画在 8 个以上不同位置的极端情况，最后几个位置共用视图）。
const MAX_VIEW_SLOTS: usize = 8;

impl std::fmt::Debug for GpuScene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuScene")
            .field("layers", &self.layers.len())
            .field("counts", &self.counts)
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

impl GpuScene {
    /// 上传（后台线程；pipeline 已 `warm_up` 时不编译）。返回场景与 egui 形状（局部坐标）。
    /// `size` / `ppp` 是图表的逻辑尺寸与像素比：实例多的层在这里（后台）分配层缓存纹理（§5.2）。
    pub fn upload(gpu: &ChartGpu, data: GpuSceneData, size: Vec2, ppp: f32) -> (GpuScene, Output) {
        Self::upload_with_state(gpu, data, size, ppp, None)
    }

    /// [`GpuScene::upload`]，带交互状态（编译时记了图元号：[`compile_with`]；动画场景与静止场景共用 `state`）。
    pub fn upload_with_state(
        gpu: &ChartGpu,
        mut data: GpuSceneData,
        size: Vec2,
        ppp: f32,
        state: Option<Arc<super::state::GpuState>>,
    ) -> (GpuScene, Output) {
        let device = &gpu.device;
        let state = state.filter(|_| data.ids.is_some());
        let runs: [InstRuns; 6] = match (&state, &data.ids) {
            (Some(_), Some(ids)) => std::array::from_fn(|k| {
                if k == 0 {
                    InstRuns::default()
                } else {
                    InstRuns::build(&ids[k])
                }
            }),
            _ => Default::default(),
        };
        let mut state_inst_bytes = 0;
        let state_binds: [wgpu::BindGroup; INST_KINDS] = match (&state, &data.ids) {
            (Some(st), Some(ids)) => std::array::from_fn(|k| {
                let b = super::state::inst_buffer(gpu, &ids[k]);
                state_inst_bytes += b.size();
                st.bind_group(gpu, &b)
            }),
            _ => {
                let b = super::state::null_bind_group(gpu);
                std::array::from_fn(|_| b.clone())
            }
        };
        let buffer = |label: &str, contents: &[u8], usage| {
            (!contents.is_empty()).then(|| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents,
                    usage,
                })
            })
        };
        let inst_usage = if data.animated {
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC
        } else {
            wgpu::BufferUsages::VERTEX
        };
        let points = buffer(
            "eguichart points",
            bytemuck::cast_slice(&data.points),
            inst_usage,
        );
        let segments = buffer(
            "eguichart segments",
            bytemuck::cast_slice(&data.segments),
            inst_usage,
        );
        let rects = buffer(
            "eguichart rects",
            bytemuck::cast_slice(&data.rects),
            inst_usage,
        );
        let sectors = buffer(
            "eguichart sectors",
            bytemuck::cast_slice(&data.sectors),
            inst_usage,
        );
        let trails = buffer(
            "eguichart trails",
            bytemuck::cast_slice(&data.trails),
            inst_usage,
        );
        // 字形顶点（着色文字；动画场景里也是计算着色器的输出，§2.25）。
        let glyphs = buffer(
            "eguichart glyphs",
            bytemuck::cast_slice(&data.glyphs),
            inst_usage,
        );
        let mesh = buffer(
            "eguichart mesh vertices",
            bytemuck::cast_slice(&data.mesh.vertices),
            inst_usage,
        )
        .zip(buffer(
            "eguichart mesh indices",
            bytemuck::cast_slice(&data.mesh.indices),
            wgpu::BufferUsages::INDEX,
        ));
        let view_layout = gpu.view_layout();
        let views = Mutex::new(vec![ViewSlot::new(device, &view_layout)]);
        let paint_stats = data.paints.stats();
        let (paint_bind, paint_bytes, paint_table) = if data.paints.is_empty() {
            (gpu.empty_paint_bind_group(), 0, None)
        } else {
            data.paints.upload(gpu, data.paint_storage)
        };
        let (cache_uniform, cache_bind) = gpu.view_bind_group(ViewUniform::identity([1.0; 2], 1.0));
        let fields: Vec<super::field::GpuField> = data
            .fields
            .iter()
            .filter_map(|f| {
                super::field::GpuField::upload(
                    gpu,
                    f,
                    ppp,
                    cache_key(size, Vec2::splat(1.0), ppp).0,
                )
            })
            .collect();
        // 上传失败（空场）的场画不出来：把它们的绘制换成空的网格范围，下标与 `fields` 对齐。
        if fields.len() != data.fields.len() {
            let mut map = Vec::new();
            let mut next = 0u32;
            for f in &data.fields {
                map.push((!f.is_empty()).then(|| {
                    next += 1;
                    next - 1
                }));
            }
            for item in &mut data.items {
                if let Draw::Field(i) = item.draw {
                    item.draw = match map[i as usize] {
                        Some(j) => Draw::Field(j),
                        None => Draw::Mesh(0..0),
                    };
                }
            }
        }
        // 只剩空绘制的层（例如只有一个空像素场）：换成空的形状层，不再发 paint 回调。
        for layer in &mut data.layers {
            if let SceneLayer::Gpu(items) = layer
                && data.items[items.clone()].iter().all(|i| i.draw.is_empty())
            {
                *layer = SceneLayer::Shapes(0..0);
            }
        }
        let heavy: Vec<bool> = data
            .layers
            .iter()
            .map(|l| match l {
                SceneLayer::Gpu(items) => {
                    let n: usize = data.items[items.clone()].iter().map(item_instances).sum();
                    let field = data.items[items.clone()]
                        .iter()
                        .any(|i| matches!(i.draw, Draw::Field(_)));
                    // 动画场景每帧都在变：只有像素场的层走缓存（场只能经缓存画）。
                    n > LAYER_CACHE_INSTANCES && (!data.animated || field)
                }
                SceneLayer::Shapes(_) => false,
            })
            .collect();
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("eguichart layer cache"),
            ..Default::default()
        });
        let texture_layout = gpu.texture_layout();
        let fx_counts = [
            data.fx.shadows.len(),
            data.fx.composites.len(),
            data.fx.regions.len(),
            data.fx_blur_count(),
        ];
        let fx = effects::FxAtlas::upload(gpu, &mut data.fx, &texture_layout, &sampler, ppp)
            .map(Arc::new);
        if let Some(a) = &fx {
            gpu.cache_budget.admit_atlas(a);
        }
        let shadows = buffer(
            "eguichart shadows",
            bytemuck::cast_slice(&data.fx.shadows),
            wgpu::BufferUsages::VERTEX,
        );
        let composites = buffer(
            "eguichart composites",
            bytemuck::cast_slice(&data.fx.composites),
            wgpu::BufferUsages::VERTEX,
        );
        let budget = gpu.cache_budget.clone();
        let mut caches = HashMap::new();
        for (layer, _) in heavy.iter().enumerate().filter(|(_, h)| **h) {
            let key = cache_key(size, Vec2::splat(1.0), ppp);
            let max = device.limits().max_texture_dimension_2d;
            if key.0[0] > max || key.0[1] > max {
                continue;
            }
            // 预算不够（可见的图已占满）时先不分配：这一层直接画，`prepare` 里有空间时再分配（像素场只能经缓存画，
            // 总是分配）。
            let field = data.items[match &data.layers[layer] {
                SceneLayer::Gpu(items) => items.clone(),
                SceneLayer::Shapes(_) => 0..0,
            }]
            .iter()
            .any(|i| matches!(i.draw, Draw::Field(_)));
            let tex = if field || budget.reserve(cache_bytes(key)) {
                budget.allocs.fetch_add(1, Ordering::Relaxed);
                new_cache(device, &texture_layout, &sampler, gpu.target_format, key)
            } else {
                None
            };
            let slot = Arc::new(CacheSlot::new(tex, &budget));
            budget.admit(&slot);
            caches.insert(layer, slot);
        }
        let bytes = points.as_ref().map_or(0, |b| b.size())
            + segments.as_ref().map_or(0, |b| b.size())
            + rects.as_ref().map_or(0, |b| b.size())
            + sectors.as_ref().map_or(0, |b| b.size())
            + trails.as_ref().map_or(0, |b| b.size())
            + glyphs.as_ref().map_or(0, |b| b.size())
            + mesh.as_ref().map_or(0, |(v, i)| v.size() + i.size())
            + shadows.as_ref().map_or(0, |b| b.size())
            + composites.as_ref().map_or(0, |b| b.size())
            + fx.as_ref().map_or(0, |f| f.bytes())
            + fields.iter().map(|f| f.bytes).sum::<u64>()
            + paint_bytes
            + state_inst_bytes;
        let painted_points = data
            .items
            .iter()
            .any(|i| matches!(i.draw, Draw::PaintedPoints(_)))
            .then(|| gpu.pipeline(PipelineKind::PaintedPoints));
        let glyph_pipeline = glyphs.is_some().then(|| gpu.pipeline(PipelineKind::Glyphs));
        let scene = GpuScene {
            items: data.items,
            layers: data.layers,
            anim: None,
            points,
            segments,
            rects,
            sectors,
            trails,
            glyphs,
            glyph_pipeline,
            mesh,
            shadows,
            composites,
            composite_region: std::mem::take(&mut data.fx.composite_region),
            fx,
            fx_blur: gpu.pipeline(PipelineKind::Blur),
            views,
            view_layout,
            paint_bind,
            paint_table,
            paint_stats,
            pipelines: [
                gpu.pipeline(PipelineKind::Mesh),
                gpu.pipeline(PipelineKind::Points),
                gpu.pipeline(PipelineKind::Segments),
                gpu.pipeline(PipelineKind::Rects),
                gpu.pipeline(PipelineKind::Sectors),
                gpu.pipeline(PipelineKind::Trails),
                gpu.pipeline(PipelineKind::Shadows),
                gpu.pipeline(PipelineKind::Composite),
            ],
            painted_points,
            heavy,
            cache_uniform,
            cache_bind,
            blit: gpu.pipeline(PipelineKind::Blit),
            texture_layout,
            sampler,
            caches,
            budget,
            pipelines_format: gpu.target_format,
            field_binds: Mutex::new(vec![None; fields.len()]),
            fields,
            bytes,
            counts: [
                data.points.len(),
                data.segments.len(),
                data.mesh.vertices.len(),
                data.rects.len(),
                data.sectors.len(),
                data.trails.len(),
            ],
            fx_counts,
            state,
            state_binds,
            runs,
        };
        (scene, data.shapes)
    }

    /// 写槽 0 的视图统一变量（值没变时跳过；计时、[`GpuScene::draw`] 用）。
    pub fn write_view(&self, queue: &wgpu::Queue, view: ViewUniform) {
        self.views.lock().unwrap_or_else(|e| e.into_inner())[0].write(queue, view);
    }

    /// 视图槽的（视图，覆盖层）bind group。
    fn view_binds(&self, slot: usize) -> (wgpu::BindGroup, wgpu::BindGroup) {
        let views = self.views.lock().unwrap_or_else(|e| e.into_inner());
        let v = &views[slot.min(views.len() - 1)];
        (v.bind.clone(), v.overlay_bind.clone())
    }

    /// 视图槽个数（测试：同一场景一帧画两处时为 2）。
    pub fn view_slots(&self) -> usize {
        self.views.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// 为 `frame` 帧里的一个回调认领视图槽并写入视图（`prepare` 里调用）：同一帧里视图相同的回调共用一个槽，
    /// 不同的各用一个（之前所有回调写同一个统一变量，同一场景一帧画两处时后写的覆盖先写的）。
    fn claim_view(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: u64,
        view: ViewUniform,
        overlay: bool,
    ) -> usize {
        let mut views = self.views.lock().unwrap_or_else(|e| e.into_inner());
        let found = views
            .iter()
            .position(|v| v.frame == frame && v.last == Some(view))
            .or_else(|| views.iter().position(|v| v.frame != frame));
        let i = match found {
            Some(i) => i,
            None if views.len() < MAX_VIEW_SLOTS => {
                views.push(ViewSlot::new(device, &self.view_layout));
                views.len() - 1
            }
            None => views.len() - 1,
        };
        let v = &mut views[i];
        v.frame = frame;
        v.write(queue, view);
        if overlay {
            v.write_overlay(queue, view);
        }
        i
    }

    /// 把交互状态的待写改动录进 `encoder`（[`super::state::GpuState::flush`]）。
    pub fn flush_state(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: Option<u64>,
    ) -> bool {
        self.state
            .as_ref()
            .is_some_and(|s| s.flush(queue, encoder, frame))
    }

    /// 热集合（悬停的图元）的实例区间；没有热集合时 `None`。
    pub fn hot_ranges(&self) -> Option<HotRanges> {
        let ids = self.state.as_ref()?.hot_ids();
        if ids.is_empty() {
            return None;
        }
        let mut kinds: [Vec<Range<u32>>; 6] = Default::default();
        for (k, out) in kinds.iter_mut().enumerate().skip(1) {
            for &id in &ids {
                self.runs[k].ranges_of(id, out);
            }
            out.sort_unstable_by_key(|r| r.start);
        }
        Some(HotRanges { kinds })
    }

    /// 有热集合（悬停的小高亮集合）：走层缓存的层要在贴图之上画覆盖层。
    pub fn has_hot(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.has_hot())
    }

    /// 槽 0 的覆盖层视图统一变量（与 `write_view` 相同，`_pad` = 2）；没变时不写。
    fn write_overlay_view(&self, queue: &wgpu::Queue, view: ViewUniform) {
        self.views.lock().unwrap_or_else(|e| e.into_inner())[0].write_overlay(queue, view);
    }

    /// 这一层是否走层缓存。
    pub fn is_cached_layer(&self, layer: usize) -> bool {
        self.heavy.get(layer).copied().unwrap_or(false)
    }

    /// 这一层有像素场（只能经层缓存画：缓存按构建尺寸画，resize 期间拉伸贴图）。
    pub fn is_field_layer(&self, layer: usize) -> bool {
        matches!(self.layers.get(layer), Some(SceneLayer::Gpu(items))
            if self.items[items.clone()].iter().any(|i| matches!(i.draw, Draw::Field(_))))
    }

    /// 像素场个数。
    pub fn field_count(&self) -> usize {
        self.fields.len()
    }

    /// 层缓存（`prepare` 里调用）：纹理在场景到达时已经分配（后台），这里只在内容还没画时画一次。
    /// 返回是否有可用的缓存。键（尺寸、拉伸、ppp）与分配时不同（resize 拉伸期间、ppp 变了）时不缓存、
    /// 不分配，直接画这一层，等新场景；纹理被预算回收后这张图又被画时，才在这里重新分配（例外，§5.2）。
    /// `frame` 是回调的帧号；`None`（离屏计时）时键不同也重新分配、不看预算。
    ///
    /// 预算（§2.20）：这一帧、上一帧画过的缓存不回收；放不下时不分配，这一层直接画（返回 `false`），像素场的层
    /// 例外（只能经缓存画）。之前可见的图超出预算时互相回收，每帧重新分配、重画整层。
    ///
    /// 缓存用自己的 encoder 画并**立即提交**，不录进 egui 的 encoder：eframe 在 `prepare` 之后还可能跳过这一帧
    /// （surface 超时 / 窗口被遮挡时 `get_current_texture` 失败），那时 egui 的 encoder 被丢弃不提交，
    /// 缓存却已经标成有效，之后每帧都贴一张空纹理（应用里 2 万点以上的图层整层消失就是这个原因）。
    /// 自己提交的命令排在这一帧 egui 的提交之前，顺序不变。
    fn ensure_cache(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layer: usize,
        size: Vec2,
        scale: Vec2,
        ppp: f32,
        frame: Option<u64>,
    ) -> bool {
        let realloc = frame.is_none();
        let Some(SceneLayer::Gpu(items)) = self.layers.get(layer) else {
            return false;
        };
        let Some(slot) = self.caches.get(&layer) else {
            return false;
        };
        let key = cache_key(size, scale, ppp);
        if let Some(f) = frame {
            self.budget.note_frame(f);
        }
        slot.last.store(self.budget.tick(), Ordering::Relaxed);
        slot.epoch.store(self.budget.epoch(), Ordering::Relaxed);
        let mut tex = slot.tex.lock().unwrap_or_else(|e| e.into_inner());
        let mut admit = false;
        let fresh = match tex.as_ref() {
            Some(c) => c.key != key,
            None => true,
        };
        if fresh {
            if !realloc && (tex.is_some() || scale != Vec2::splat(1.0)) {
                return false;
            }
            if !realloc && !self.is_field_layer(layer) {
                // 回收要锁所有槽（含这一个）：先放开（这里 `tex` 一定是 `None`，UI 线程独占 `prepare`）。
                drop(tex);
                if !self.budget.reserve(cache_bytes(key)) {
                    return false;
                }
                tex = slot.tex.lock().unwrap_or_else(|e| e.into_inner());
            }
            self.budget.allocs.fetch_add(1, Ordering::Relaxed);
            {
                let Some(cache) = new_cache(
                    device,
                    &self.texture_layout,
                    &self.sampler,
                    self.blit_format(),
                    key,
                ) else {
                    return false;
                };
                *tex = Some(cache);
                admit = true;
            }
        }
        let Some(cache) = tex.as_mut() else {
            return false;
        };
        let state_ver = self.state.as_ref().map_or(0, |s| s.version());
        if cache.state_ver != state_ver {
            cache.valid = false;
            cache.state_ver = state_ver;
        }
        if !cache.valid {
            let px = key.0;
            // `_pad` = 1：底图里热集合不算高亮（悬停移动不作废缓存，悬停的图元由覆盖层画）。
            let uniform = ViewUniform {
                screen_points: [px[0] as f32 / ppp, px[1] as f32 / ppp],
                ppp,
                _pad: 1.0,
                translate: [0.0; 2],
                scale: [scale.x, scale.y],
            };
            queue.write_buffer(&self.cache_uniform, 0, bytemuck::bytes_of(&uniform));
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("eguichart layer cache"),
            });
            // 状态的待写改动先录进这个 encoder（它马上提交，排在 egui 的 encoder 之前）。
            self.flush_state(queue, &mut encoder, None);
            // 像素场：先累积进临时纹理，着色 bind group 留到这一层的 pass 里用。
            let mut has_fields = false;
            for item in &self.items[items.clone()] {
                if let Draw::Field(i) = item.draw {
                    let bind = self.fields[i as usize].accumulate(
                        device,
                        &mut encoder,
                        &self.cache_bind,
                        px,
                    );
                    self.field_binds.lock().unwrap_or_else(|e| e.into_inner())[i as usize] =
                        Some(bind);
                    has_fields = true;
                }
            }
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("eguichart layer cache"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &cache.view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                let clip = Rect::from_min_size(Pos2::ZERO, size);
                self.draw_with(
                    &mut pass,
                    items.clone(),
                    &uniform,
                    clip,
                    px,
                    &self.cache_bind,
                    None,
                );
            }
            queue.submit([encoder.finish()]);
            if has_fields {
                for b in self
                    .field_binds
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .iter_mut()
                {
                    *b = None;
                }
            }
            cache.valid = true;
        }
        drop(tex);
        if admit {
            self.budget.admit(slot);
        }
        true
    }

    fn blit_format(&self) -> wgpu::TextureFormat {
        // 与渲染目标同格式（pipeline 按目标格式编译；层缓存由同一组 pipeline 画）。
        self.pipelines_format
    }

    /// 贴回一层缓存（`paint` 里调用）。没有缓存时返回 `false`。
    #[allow(clippy::too_many_arguments)]
    fn blit_cache(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view_bind: &wgpu::BindGroup,
        layer: usize,
        clip: Rect,
        ppp: f32,
        screen_px: [u32; 2],
        anim_ms: Option<f32>,
    ) -> bool {
        let Some(slot) = self.caches.get(&layer) else {
            return false;
        };
        // 动画中的像素场层：按它的槽淡入淡出（交叉淡化新旧两个场）。
        let alpha = match (&self.anim, anim_ms) {
            (Some(a), Some(ms)) => a.layer_alpha(layer, ms),
            _ => 1.0,
        };
        let tex = slot.tex.lock().unwrap_or_else(|e| e.into_inner());
        let Some(cache) = tex.as_ref().filter(|c| c.valid) else {
            return false;
        };
        let _ = &cache.view;
        let Some([x0, y0, w, h]) = scissor(clip, ppp, screen_px) else {
            return true;
        };
        pass.set_viewport(0.0, 0.0, screen_px[0] as f32, screen_px[1] as f32, 0.0, 1.0);
        pass.set_scissor_rect(x0, y0, w, h);
        pass.set_pipeline(&self.blit);
        pass.set_bind_group(0, view_bind, &[]);
        pass.set_bind_group(1, &cache.bind, &[]);
        if alpha <= 0.0 {
            return true;
        }
        // 贴图的不透明度经实例号传给 `blit.wgsl`（实例 k → 1 - k / 1024；平常是 0 → 1）。
        let k = ((1.0 - alpha.clamp(0.0, 1.0)) * 1024.0).round() as u32;
        pass.draw(0..6, k..k + 1);
        true
    }

    /// 录制一层（`items` 是 [`SceneLayer::Gpu`] 的范围）。`clip` 是外层裁剪（逻辑像素，屏幕坐标），
    /// `screen_px` 是渲染目标的物理尺寸。视口设为整个目标（统一变量里的坐标是屏幕坐标）。
    pub fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        items: Range<usize>,
        view: &ViewUniform,
        clip: Rect,
        screen_px: [u32; 2],
    ) {
        let (bind, _) = self.view_binds(0);
        self.draw_with(pass, items, view, clip, screen_px, &bind, None);
    }

    /// 画 `items`；`hot` 是覆盖层（走层缓存的层贴图之后只画热集合）：实例绘制只画热集合的实例区间，
    /// 网格整块画（顶点阶段剔除），没有交互状态的阴影、合成、像素场不画。
    #[allow(clippy::too_many_arguments)]
    fn draw_with(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        items: Range<usize>,
        view: &ViewUniform,
        clip: Rect,
        screen_px: [u32; 2],
        bind_group: &wgpu::BindGroup,
        hot: Option<&HotRanges>,
    ) {
        if screen_px[0] == 0 || screen_px[1] == 0 {
            return;
        }
        pass.set_viewport(0.0, 0.0, screen_px[0] as f32, screen_px[1] as f32, 0.0, 1.0);
        pass.set_bind_group(0, bind_group, &[]);
        pass.set_bind_group(1, &self.paint_bind, &[]);
        let ppp = view.ppp;
        let t = Vec2::from(view.translate);
        let s = Vec2::from(view.scale);
        let mut current: Option<usize> = None;
        let atlas_ok = self.fx.as_ref().is_some_and(|f| f.is_valid());
        for item in self.items.get(items).unwrap_or(&[]) {
            if item.draw.is_empty() {
                continue;
            }
            if let Some(h) = hot {
                // 网格与字形逐顶点、不按热区间裁：整段画，状态着色器把不在热集合的顶点移出裁剪体。
                let skip = match &item.draw {
                    Draw::Mesh(_) | Draw::Glyphs(_) => false,
                    Draw::Points(r)
                    | Draw::PaintedPoints(r)
                    | Draw::Segments(r)
                    | Draw::Rects(r)
                    | Draw::Sectors(r)
                    | Draw::Trails(r) => h.clip(item.draw.buf(), r).next().is_none(),
                    Draw::Shadows(_) | Draw::Composite(_) | Draw::Field(_) => true,
                };
                if skip {
                    continue;
                }
            }
            if let (Draw::Composite(r), Some(fx)) = (&item.draw, &self.fx) {
                let region = self.composite_region[r.start as usize] as usize;
                match fx.composite_kind(region, atlas_ok) {
                    effects::CompositeKind::Atlas => {}
                    effects::CompositeKind::Skip => continue,
                    effects::CompositeKind::Direct => {
                        if let Some(range) = fx.region_items(region) {
                            self.draw_with(pass, range, view, clip, screen_px, bind_group, hot);
                            current = None;
                        }
                        continue;
                    }
                }
            }
            let local = item.clip;
            let screen = Rect::from_min_max(
                (t + local.min.to_vec2() * s).to_pos2(),
                (t + local.max.to_vec2() * s).to_pos2(),
            )
            .intersect(clip);
            let Some([x0, y0, w, h]) = scissor(screen, ppp, screen_px) else {
                continue;
            };
            pass.set_scissor_rect(x0, y0, w, h);
            if let Draw::Field(i) = item.draw {
                let bind =
                    self.field_binds.lock().unwrap_or_else(|e| e.into_inner())[i as usize].clone();
                if let Some(bind) = bind {
                    self.fields[i as usize].resolve(pass, bind_group, &bind);
                    pass.set_bind_group(1, &self.paint_bind, &[]);
                    current = None;
                }
                continue;
            }
            let kind = item.draw.kind();
            // 实例 buffer 的种类（着色点与点共用实例 buffer、状态与热实例区间）。
            let buf = item.draw.buf();
            if current != Some(kind) {
                match self.anim.as_ref().and_then(|a| a.pipeline(kind)) {
                    Some((p, fx)) => {
                        pass.set_pipeline(p);
                        pass.set_vertex_buffer(1, fx.slice(..));
                    }
                    None => match (kind, &self.painted_points, &self.glyph_pipeline) {
                        (PAINTED_POINTS, Some(p), _) | (GLYPHS, _, Some(p)) => pass.set_pipeline(p),
                        (PAINTED_POINTS | GLYPHS, _, _) => continue,
                        _ => pass.set_pipeline(&self.pipelines[kind]),
                    },
                }
                // 状态 bind group 按实例种类（字形是第 7 种；阴影、合成、像素场没有 group 2）。
                if let Some(b) = inst_of(kind).and_then(|i| self.state_binds.get(i)) {
                    pass.set_bind_group(2, b, &[]);
                }
                if current == Some(7) && kind != 7 {
                    pass.set_bind_group(1, &self.paint_bind, &[]);
                }
                match buf {
                    0 => {
                        if let Some((v, i)) = &self.mesh {
                            pass.set_vertex_buffer(0, v.slice(..));
                            pass.set_index_buffer(i.slice(..), wgpu::IndexFormat::Uint32);
                        }
                    }
                    _ => {
                        let b = match buf {
                            1 => &self.points,
                            2 => &self.segments,
                            3 => &self.rects,
                            4 => &self.sectors,
                            5 => &self.trails,
                            6 => &self.shadows,
                            GLYPHS => &self.glyphs,
                            _ => &self.composites,
                        };
                        // 合成的 group 1 是效果图集，其余 pipeline 是颜料表。
                        if kind == 7
                            && let Some(bind) = self.fx.as_ref().and_then(|fx| fx.atlas_bind())
                        {
                            pass.set_bind_group(1, &bind, &[]);
                        }
                        if let Some(b) = b {
                            pass.set_vertex_buffer(0, b.slice(..));
                        }
                    }
                }
                current = Some(kind);
            }
            match &item.draw {
                Draw::Mesh(r) => pass.draw_indexed(r.clone(), 0, 0..1),
                Draw::Points(r)
                | Draw::PaintedPoints(r)
                | Draw::Segments(r)
                | Draw::Rects(r)
                | Draw::Sectors(r)
                | Draw::Trails(r)
                | Draw::Shadows(r)
                | Draw::Composite(r) => match hot {
                    Some(h) => {
                        for sub in h.clip(buf, r) {
                            pass.draw(0..6, sub);
                        }
                    }
                    None => pass.draw(0..6, r.clone()),
                },
                // 字形顶点是三角形列表（不实例化）。
                Draw::Glyphs(r) => pass.draw(r.clone(), 0..1),
                Draw::Field(_) => {}
            }
        }
    }

    /// 效果图集画过几次（没有离屏效果时为 0；静止帧不重画）。
    pub fn fx_renders(&self) -> usize {
        self.fx
            .as_ref()
            .map_or(0, |f| f.renders.load(Ordering::Relaxed))
    }

    /// 画效果图集（`prepare` 里调用；没有离屏效果、已画好、ppp / 拉伸与上传时不同时什么也不做）。
    pub fn ensure_fx(&self, device: &wgpu::Device, queue: &wgpu::Queue, ppp: f32, scale: Vec2) {
        if let Some(fx) = &self.fx {
            // 先记下这一帧用到它（预算回收看这个），再画：回收与 `ensure` 互斥，记下之后它就不会被回收。
            self.budget.touch_atlas(fx);
            fx.ensure(self, device, queue, ppp, scale);
        }
    }
}

/// 屏幕矩形（逻辑像素）→ 裁剪矩形（物理像素，限制在目标内）；空时 `None`。
fn scissor(r: Rect, ppp: f32, screen_px: [u32; 2]) -> Option<[u32; 4]> {
    let x0 = (r.min.x * ppp).round().clamp(0.0, screen_px[0] as f32) as u32;
    let y0 = (r.min.y * ppp).round().clamp(0.0, screen_px[1] as f32) as u32;
    let x1 = (r.max.x * ppp).round().clamp(0.0, screen_px[0] as f32) as u32;
    let y1 = (r.max.y * ppp).round().clamp(0.0, screen_px[1] as f32) as u32;
    (x1 > x0 && y1 > y0).then(|| [x0, y0, x1 - x0, y1 - y0])
}

/// egui paint 回调：画场景的一层。UI 线程每帧只构造它（`Arc` 克隆 + 32 B 统一变量）。
pub struct ScenePaint {
    /// 场景。
    pub scene: std::sync::Arc<GpuScene>,
    /// 这一层的绘制范围。
    pub items: Range<usize>,
    /// 层下标（[`GpuScene::layers`]；层缓存的键）。
    pub layer: usize,
    /// 图表尺寸（逻辑像素；层缓存纹理的大小）。
    pub size: Vec2,
    /// 平移（图表左上角的屏幕位置）。
    pub translate: Vec2,
    /// 缩放（旧场景拉伸到新尺寸；通常为 1）。
    pub scale: Vec2,
    /// 动画场景：动画开始后的毫秒数（[`super::anim`]；`prepare` 里按它插值实例）。
    pub anim_ms: Option<f32>,
    /// 帧号（egui 的 `cumulative_pass_nr`）：同一帧里的回调按它认领视图槽。
    pub frame: u64,
    /// `prepare` 认领到的视图槽（`paint` 用）。
    slot: std::sync::atomic::AtomicUsize,
}

impl ScenePaint {
    /// 构造一个回调（UI 线程每帧每层一个）。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        scene: std::sync::Arc<GpuScene>,
        items: Range<usize>,
        layer: usize,
        size: Vec2,
        translate: Vec2,
        scale: Vec2,
        anim_ms: Option<f32>,
        frame: u64,
    ) -> ScenePaint {
        ScenePaint {
            scene,
            items,
            layer,
            size,
            translate,
            scale,
            anim_ms,
            frame,
            slot: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn view(&self, screen_px: [u32; 2], ppp: f32) -> ViewUniform {
        ViewUniform {
            screen_points: [screen_px[0] as f32 / ppp, screen_px[1] as f32 / ppp],
            ppp,
            _pad: 0.0,
            translate: [self.translate.x, self.translate.y],
            scale: [self.scale.x, self.scale.y],
        }
    }
}

impl egui_wgpu::CallbackTrait for ScenePaint {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        _resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        // 交互状态（UI 线程 `sync` 记下的改动）：经暂存带录进 egui 的 encoder，`paint` 确认。
        self.scene.flush_state(queue, encoder, Some(self.frame));
        if let (Some(anim), Some(ms)) = (&self.scene.anim, self.anim_ms)
            && anim.dispatch(queue, encoder, ms, self.frame)
            && anim.fx_groups > 0
            && let Some(fx) = &self.scene.fx
        {
            // 动画中的效果组：插值之后在同一个 encoder 里重画效果图集（内容、模糊），阴影 / 透明组跟着动。
            self.scene.budget.note_frame(self.frame);
            self.scene.budget.touch_atlas(fx);
            fx.encode(
                &self.scene,
                device,
                encoder,
                screen.pixels_per_point,
                self.scale,
            );
        }
        let view = self.view(screen.size_in_pixels, screen.pixels_per_point);
        let overlay = self.scene.is_cached_layer(self.layer) && self.scene.has_hot();
        let slot = self
            .scene
            .claim_view(device, queue, self.frame, view, overlay);
        self.slot.store(slot, Ordering::Relaxed);
        // 帧序号先进到这一帧（效果图集的"最近用过"按它算；层缓存的 `ensure_cache` 也会记）。
        self.scene.budget.note_frame(self.frame);
        self.scene
            .ensure_fx(device, queue, screen.pixels_per_point, self.scale);
        if self.scene.is_cached_layer(self.layer) {
            // 像素场的层按构建尺寸缓存（拉伸期间贴图时缩放），不在每帧拉伸时重新累积。
            let field = self.scene.is_field_layer(self.layer);
            self.scene.ensure_cache(
                device,
                queue,
                self.layer,
                if field {
                    self.size / self.scale
                } else {
                    self.size
                },
                if field { Vec2::splat(1.0) } else { self.scale },
                screen.pixels_per_point,
                Some(self.frame),
            );
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        _resources: &egui_wgpu::CallbackResources,
    ) {
        if let (Some(anim), Some(ms)) = (&self.scene.anim, self.anim_ms) {
            anim.confirm(ms);
        }
        if let Some(st) = &self.scene.state {
            st.confirm(self.frame);
        }
        let view = self.view(info.screen_size_px, info.pixels_per_point);
        let (view_bind, overlay_bind) = self.scene.view_binds(self.slot.load(Ordering::Relaxed));
        if self.scene.is_cached_layer(self.layer)
            && self.scene.blit_cache(
                pass,
                &view_bind,
                self.layer,
                info.clip_rect,
                info.pixels_per_point,
                info.screen_size_px,
                self.anim_ms,
            )
        {
            if let Some(hot) = self.scene.hot_ranges() {
                self.scene.draw_with(
                    pass,
                    self.items.clone(),
                    &view,
                    info.clip_rect,
                    info.screen_size_px,
                    &overlay_bind,
                    Some(&hot),
                );
            }
            return;
        }
        self.scene.draw_with(
            pass,
            self.items.clone(),
            &view,
            info.clip_rect,
            info.screen_size_px,
            &view_bind,
            None,
        );
    }
}

impl GpuScene {
    /// 层缓存重画的耗时（GPU 关卡：缓存失效那一帧；像素场 = 累积 + 着色）：每次先作废全部层缓存，
    /// 再按 `prepare` 的路径重画（含临时累积纹理的分配），返回从录制到 GPU 完成的墙钟时间。
    pub fn time_cache_fill(
        &self,
        gpu: &ChartGpu,
        size_points: [f32; 2],
        ppp: f32,
        iters: usize,
    ) -> Vec<std::time::Duration> {
        let size = Vec2::from(size_points);
        (0..iters)
            .map(|_| {
                for slot in self.caches.values() {
                    if let Some(c) = slot.tex.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                        c.valid = false;
                    }
                }
                let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
                let t = std::time::Instant::now();
                for layer in 0..self.layers.len() {
                    if self.is_cached_layer(layer) {
                        self.ensure_cache(
                            &gpu.device,
                            &gpu.queue,
                            layer,
                            size,
                            Vec2::splat(1.0),
                            ppp,
                            None,
                        );
                    }
                }
                let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
                t.elapsed()
            })
            .collect()
    }

    /// 把整个场景（全部 GPU 层）离屏画 `iters` 次并计时（基准、GPU 关卡）：返回每次提交到完成的墙钟时间，
    /// 以及 adapter 支持 `TIMESTAMP_QUERY` 时 pass 的 GPU 时间。`cached` 为真时先建好层缓存，
    /// 计的是静止帧（缓存层只贴图）；否则是缓存失效那一帧的全量重画。
    pub fn time_gpu(
        &self,
        gpu: &ChartGpu,
        size_points: [f32; 2],
        ppp: f32,
        iters: usize,
        cached: bool,
    ) -> (Vec<std::time::Duration>, Vec<std::time::Duration>) {
        let (w, h) = (
            (size_points[0] * ppp).round().max(1.0) as u32,
            (size_points[1] * ppp).round().max(1.0) as u32,
        );
        let device = &gpu.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("eguichart timing"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: gpu.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let timestamps = device.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let queries = timestamps.then(|| {
            let set = device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("eguichart timing"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            });
            let resolve = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("eguichart timing resolve"),
                size: 16,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let read = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("eguichart timing read"),
                size: 16,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            (set, resolve, read)
        });
        let uniform = ViewUniform::identity(size_points, ppp);
        self.write_view(&gpu.queue, uniform);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::from(size_points));
        let period = f64::from(gpu.queue.get_timestamp_period());
        let size = Vec2::from(size_points);
        self.ensure_fx(device, &gpu.queue, ppp, Vec2::splat(1.0));
        if cached {
            for layer in 0..self.layers.len() {
                if self.is_cached_layer(layer) {
                    self.ensure_cache(device, &gpu.queue, layer, size, Vec2::splat(1.0), ppp, None);
                }
            }
        }
        let (mut wall, mut gpu_times) = (Vec::new(), Vec::new());
        for it in 0..iters {
            let mut encoder = device.create_command_encoder(&Default::default());
            self.flush_state(&gpu.queue, &mut encoder, None);
            if let Some(a) = &self.anim {
                // 动画场景：每次按新的时间插值（计算 pass）再画。
                a.invalidate();
                a.dispatch(&gpu.queue, &mut encoder, it as f32 * 16.7, it as u64);
            }
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("eguichart timing"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: queries.as_ref().map(|(set, _, _)| {
                        wgpu::RenderPassTimestampWrites {
                            query_set: set,
                            beginning_of_pass_write_index: Some(0),
                            end_of_pass_write_index: Some(1),
                        }
                    }),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                let (view_bind, _) = self.view_binds(0);
                for (index, layer) in self.layers.iter().enumerate() {
                    if let SceneLayer::Gpu(items) = layer {
                        if cached
                            && self.is_cached_layer(index)
                            && self.blit_cache(
                                &mut pass,
                                &view_bind,
                                index,
                                screen,
                                ppp,
                                [w, h],
                                None,
                            )
                        {
                            continue;
                        }
                        self.draw(&mut pass, items.clone(), &uniform, screen, [w, h]);
                    }
                }
            }
            if let Some((set, resolve, read)) = &queries {
                encoder.resolve_query_set(set, 0..2, resolve, 0);
                encoder.copy_buffer_to_buffer(resolve, 0, read, 0, 16);
            }
            let t = std::time::Instant::now();
            gpu.queue.submit([encoder.finish()]);
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            wall.push(t.elapsed());
            if let Some((_, _, read)) = &queries {
                let slice = read.slice(..);
                slice.map_async(wgpu::MapMode::Read, |_| {});
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
                if let Ok(data) = slice.get_mapped_range() {
                    let ts: &[u64] = bytemuck::cast_slice(&data);
                    let ns = ts[1].saturating_sub(ts[0]) as f64 * period;
                    gpu_times.push(std::time::Duration::from_nanos(ns as u64));
                }
                read.unmap();
            }
        }
        (wall, gpu_times)
    }

    /// 交互状态变化后一帧的 GPU 墙钟（关卡：悬停移动不重画整层）：每次先调用 `change(i)`（测试在里面改状态
    /// 并 [`super::state::GpuState::sync`]），再按 `prepare` / `paint` 的路径画一帧（层缓存失效时重画、贴图、
    /// 热集合的覆盖层），返回从开始画到 GPU 完成的时间。
    pub fn time_state_frames(
        &self,
        gpu: &ChartGpu,
        size_points: [f32; 2],
        ppp: f32,
        iters: usize,
        change: &mut dyn FnMut(usize),
    ) -> Vec<std::time::Duration> {
        let (w, h) = (
            (size_points[0] * ppp).round().max(1.0) as u32,
            (size_points[1] * ppp).round().max(1.0) as u32,
        );
        let device = &gpu.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("eguichart timing"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: gpu.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let uniform = ViewUniform::identity(size_points, ppp);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::from(size_points));
        let size = Vec2::from(size_points);
        (0..iters)
            .map(|it| {
                change(it);
                let t = std::time::Instant::now();
                self.write_view(&gpu.queue, uniform);
                self.ensure_fx(device, &gpu.queue, ppp, Vec2::splat(1.0));
                let hot = self.has_hot();
                let hot_ranges = if hot { self.hot_ranges() } else { None };
                for layer in 0..self.layers.len() {
                    if self.is_cached_layer(layer) {
                        self.ensure_cache(
                            device,
                            &gpu.queue,
                            layer,
                            size,
                            Vec2::splat(1.0),
                            ppp,
                            None,
                        );
                        if hot {
                            self.write_overlay_view(&gpu.queue, uniform);
                        }
                    }
                }
                let mut encoder = device.create_command_encoder(&Default::default());
                self.flush_state(&gpu.queue, &mut encoder, None);
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("eguichart timing"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    let (view_bind, overlay_bind) = self.view_binds(0);
                    for (index, layer) in self.layers.iter().enumerate() {
                        if let SceneLayer::Gpu(items) = layer {
                            if self.is_cached_layer(index)
                                && self.blit_cache(
                                    &mut pass,
                                    &view_bind,
                                    index,
                                    screen,
                                    ppp,
                                    [w, h],
                                    None,
                                )
                            {
                                if let Some(hot) = &hot_ranges {
                                    self.draw_with(
                                        &mut pass,
                                        items.clone(),
                                        &uniform,
                                        screen,
                                        [w, h],
                                        &overlay_bind,
                                        Some(hot),
                                    );
                                }
                                continue;
                            }
                            self.draw(&mut pass, items.clone(), &uniform, screen, [w, h]);
                        }
                    }
                }
                gpu.queue.submit([encoder.finish()]);
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
                t.elapsed()
            })
            .collect()
    }
}

#[cfg(test)]
mod inst_runs_test {
    use super::{HotRanges, InstRuns};
    use crate::gpu::state::GHOST;

    #[test]
    fn instance_runs_find_every_range_of_an_element() {
        // 有序：0 0 1 2 2 2 5
        let r = InstRuns::build(&[0, 0, 1, 2, 2 | GHOST, 2, 5]);
        assert!(r.order.is_empty());
        let mut out = Vec::new();
        r.ranges_of(2, &mut out);
        assert_eq!(out, vec![3..6]);
        out.clear();
        r.ranges_of(3, &mut out);
        assert!(out.is_empty());
        // 无序（描边轮廓、多个 mark 交错）：7 3 7 3 3
        let r = InstRuns::build(&[7, 3, 7 | GHOST, 3, 3]);
        assert!(!r.order.is_empty());
        out.clear();
        r.ranges_of(7, &mut out);
        assert_eq!(out, vec![0..1, 2..3]);
        out.clear();
        r.ranges_of(3, &mut out);
        assert_eq!(out, vec![1..2, 3..5]);
    }

    #[test]
    fn hot_ranges_clip_to_the_drawn_instance_range() {
        let mut kinds: [Vec<std::ops::Range<u32>>; 6] = Default::default();
        kinds[1] = vec![2..4, 10..12, 30..31];
        let h = HotRanges { kinds };
        assert_eq!(h.clip(1, &(3..11)).collect::<Vec<_>>(), vec![3..4, 10..11]);
        assert_eq!(h.clip(1, &(12..30)).count(), 0);
        assert_eq!(h.clip(2, &(0..100)).count(), 0);
        assert_eq!(h.instances(), 5);
    }
}
