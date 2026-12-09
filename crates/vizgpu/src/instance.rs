//! 实例格式（顶点 buffer 0）：每种 SDF 图元一个 `#[repr(C)]` 结构，与对应 `.wgsl` 的 `Inst` 逐字段一致。
//! 坐标都是局部坐标（逻辑像素，[`crate::ViewUniform`] 换算到屏幕），颜色是预乘 sRGB 打包的 u32（[`pack`]），
//! `paint` 字是颜料记录号 + 1（0 = 实色；[`crate::paint::PaintTable`]）。
//!
//! 画家只要填这些结构、`bytemuck::cast_slice` 成 buffer，再按 [`crate::PipelineKind`] 选 pipeline 画实例即可。

use egui::Color32;

/// 点标记的形状号（[`PointInstance::shape`] 的低 8 位；`points.wgsl` 的 `switch`）。线类（7～11）只描边。
pub mod point_shape {
    /// 圆。
    pub const CIRCLE: u32 = 0;
    /// 正方形。
    pub const SQUARE: u32 = 1;
    /// 菱形。
    pub const DIAMOND: u32 = 2;
    /// 三角形（尖朝上）。
    pub const TRIANGLE: u32 = 3;
    /// 三角形（尖朝下）。
    pub const TRIANGLE_DOWN: u32 = 4;
    /// 六边形。
    pub const HEXAGON: u32 = 5;
    /// 领结。
    pub const BOWTIE: u32 = 6;
    /// 竖线。
    pub const LINE: u32 = 7;
    /// 叉（×）。
    pub const CROSS: u32 = 8;
    /// 工字。
    pub const TICK: u32 = 9;
    /// 加号。
    pub const PLUS: u32 = 10;
    /// 横线。
    pub const HYPHEN: u32 = 11;
}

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
    /// 低 8 位形状（[`point_shape`]）；8～15 位相对颜料的记录号 + 1（只在 [`crate::PipelineKind::PaintedPoints`]
    /// 里非 0，片元按点的 `center ± radius` 换算，`paint.wgsl` 的 `paint_fill_rel`）；高 16 位透明组的
    /// opacity（0 = 不是透明组）。
    pub shape: u32,
}

/// [`SegmentInstance::flags`] 的位（`segments.wgsl`）。
pub mod segment_flags {
    /// 有前一段（斜接）。
    pub const PREV: u32 = 1;
    /// 有后一段（斜接）。
    pub const NEXT: u32 = 2;
    /// 着色器虚线（图示画家设，图表不设）：`paint` 字是路径起点到 `a` 的长度 s0（`f32` 位，局部单位），
    /// `flags >> DASH_SHIFT` 是颜料表里的虚线记录号（记录第一个 texel = [实长, 空长, 速度, 0]，局部单位、
    /// 局部单位 / 秒）。片元按 `s0 + 沿线距离 − 速度 × 时间` 取模决定覆盖；时间在
    /// [`crate::state::StateGlobal::time`]，所以边流动每帧只写这一个数。
    pub const DASH: u32 = 1 << 6;
    /// 虚线记录号在 `flags` 里的起始位。
    pub const DASH_SHIFT: u32 = 8;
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
    /// bit0 有前一段，bit1 有后一段，bit2-3 起点端头，bit4-5 终点端头（0 butt，1 round，2 square）；
    /// bit6 与高位见 [`segment_flags`]。
    pub flags: u32,
    /// 颜料记录号 + 1（0 = 实色 `color`；[`crate::paint`]）；着色器虚线时是 s0（见 [`segment_flags::DASH`]）。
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
    /// 填充的颜料记录号 + 1（0 = 实色 `fill`；[`crate::paint`]）。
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
    /// 填充的颜料记录号 + 1（0 = 实色 `fill`；[`crate::paint`]）。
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
    /// 颜料记录号 + 1（0 = 实色 `color`；[`crate::paint`]）。
    pub paint: u32,
}

/// 着色文字的字形顶点（24 B；`glyphs.wgsl`，三角形列表、不用索引）：egui 细分出的字形四边形，
/// uv 换成颜料图片图集里字形覆盖率块的像素坐标（[`crate::paint::PaintTable::glyph`]）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlyphVertex {
    /// 位置（局部坐标，逻辑像素）。
    pub pos: [f32; 2],
    /// 图片图集里的像素坐标（覆盖率在 alpha 里）。
    pub uv: [f32; 2],
    /// 白色 × 整体不透明度（预乘 sRGB；颜料自己的不透明度在记录里）。
    pub color: u32,
    /// 颜料记录号 + 1（[`crate::paint`]；不会是 0）。
    pub paint: u32,
}

/// 预乘 sRGB 颜色打包成 u32（与 egui `Vertex::color` 相同的字节序）。
///
/// 例：`pack(Color32::from_rgba_premultiplied(1, 2, 3, 4))` → `0x04030201`。
pub fn pack(c: Color32) -> u32 {
    u32::from_le_bytes(c.to_array())
}

/// 解析阴影实例（48 B；`shadows.wgsl` 的 `Inst`）：模糊前的阴影形状（已平移）、四角半径、σ、颜色。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShadowInstance {
    /// 左上（局部坐标，已加偏移）。
    pub min: [f32; 2],
    /// 右下。
    pub max: [f32; 2],
    /// 四角半径（左上、右上、右下、左下）。
    pub radius: [f32; 4],
    /// 高斯 σ（逻辑像素，= shadowBlur / 2）。
    pub sigma: f32,
    /// 颜色（预乘 sRGB，已乘填充的 alpha）。
    pub color: u32,
    /// 对齐。
    pub _pad: [u32; 2],
}

/// 合成实例（48 B；`composite.wgsl` 的 `Inst`）：把效果图集的一块贴到局部矩形。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CompositeInstance {
    /// 目标左上（局部坐标）。
    pub min: [f32; 2],
    /// 目标右下。
    pub max: [f32; 2],
    /// 图集里的像素范围（左上、右下）。
    pub uv: [f32; 4],
    /// 阴影颜色（预乘；`mode` 1）。
    pub color: u32,
    /// 整体不透明度（`mode` 0）。
    pub factor: f32,
    /// 0 透明组（取样 × factor），1 阴影（color × 取样的 alpha）。
    pub mode: u32,
    /// 对齐。
    pub _pad: u32,
}

/// 模糊实例（32 B；`blur.wgsl` 的 `Inst`）：图集里的一块（像素），σ（像素），方向。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BlurInstance {
    /// 左上（像素）。
    pub min: [f32; 2],
    /// 右下。
    pub max: [f32; 2],
    /// σ（像素）。
    pub sigma: f32,
    /// 0 横向，1 纵向。
    pub dir: u32,
    /// 对齐。
    pub _pad: [u32; 2],
}
