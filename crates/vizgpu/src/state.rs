//! 交互状态的 GPU 数据格式（`state.wgsl`，group 2）：每个实例（网格逐顶点）一个 `inst` 字（元素号 + 1 与标志），
//! 每个元素一条静态记录（[`ElemInfo`]：外框中心、槽、颜色类），每个元素一个动态状态字节、每个颜色类一个动态字，
//! 每个槽一份四种状态的样式（[`SlotStyle`]：active / inactive / selected / unselected 的透明度倍数、填充 / 描边 /
//! 线宽覆盖、缩放窗口），再加一份全局（[`StateGlobal`]：区域高亮、热集合）。shader 在顶点阶段按这些改颜色、线宽、位置。
//!
//! 这里只有格式与 buffer / bind group 的创建；"哪个元素处于什么状态"由画家决定（eguichart 按 G2 的交互状态
//! 写，`eguichart::gpu::state`）。

use crate::context::VizGpu;
use wgpu::util::DeviceExt;

/// `inst` 字里图元号 + 1 的位。
pub const ID_MASK: u32 = 0x00FF_FFFF;
/// `inst` 字：描边轮廓（只在状态样式加描边时可见）。
pub const GHOST: u32 = 1 << 24;
/// `inst` 字：细矩形的网格（CPU 细分；状态加描边时整块画成描边色，与 CPU 的"描边盖住填充"相同）。
pub const THIN: u32 = 1 << 25;
/// mark 槽的上限（`meta` 低 8 位；255 = 没有槽）。
pub const MAX_SLOTS: usize = 255;

/// 全局标志（[`StateGlobal::flags`]）：有选中。
pub const G_SELECTED: u32 = 1;
/// 全局标志：有高亮集合（字节 bit0 或热集合）。
pub const G_HIGHLIGHT: u32 = 2;
/// 全局标志：逐元素模式（图示画家）：每个元素按自己的字节决定状态——隐藏 > 选中 > active >
/// inactive（有 [`G_HIGHLIGHT`] 时其余元素）> unselected（有 [`G_SELECTED`] 时其余元素）。图表不设。
pub const G_PER_ELEMENT: u32 = 8;
/// 元素字节（逐元素模式）：active。
pub const E_ACTIVE: u8 = 1;
/// 元素字节：选中。
pub const E_SELECTED: u8 = 2;
/// 元素字节（逐元素模式）：隐藏（整个元素剔除）。
pub const E_HIDDEN: u8 = 4;
/// [`SlotStyle::zoom`]：平移整个元素、字形也跟着动（图示拖动槽，`window = [1, 1, dx, dy]`）。
pub const ZOOM_MOVE_ALL: u32 = 2;

/// 状态样式标志：填充覆盖。
pub const FILL_OV: u32 = 1;
/// 描边覆盖。
pub const STROKE_OV: u32 = 2;
/// 线宽覆盖。
pub const WIDTH_OV: u32 = 4;
/// 默认描边（不透明黑色、线宽至少 1；G2 active / selected 没写样式时）。
pub const DEFAULT_STROKE: u32 = 8;

/// 一种状态的样式（`state.wgsl` 的 `StStyle`，32 B）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct StateStyle {
    /// 填充透明度倍数。
    pub fill_k: f32,
    /// 描边透明度倍数。
    pub stroke_k: f32,
    /// 填充覆盖色（预乘）。
    pub fill: u32,
    /// 描边覆盖色（预乘）。
    pub stroke: u32,
    /// 线宽覆盖。
    pub width: f32,
    /// 标志（[`FILL_OV`] 等）。
    pub flags: u32,
    /// 对齐。
    pub _pad: [u32; 2],
}

impl StateStyle {
    /// 不改变。
    pub const IDENTITY: StateStyle = StateStyle {
        fill_k: 1.0,
        stroke_k: 1.0,
        fill: 0,
        stroke: 0,
        width: 0.0,
        flags: 0,
        _pad: [0; 2],
    };
}

/// 一个 mark 槽（`state.wgsl` 的 `StSlot`，176 B）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SlotStyle {
    /// active、inactive、selected、unselected。
    pub st: [StateStyle; 4],
    /// 缩放：局部 `p' = p * window.xy + window.zw`。
    pub window: [f32; 4],
    /// 绘图区（缩放时裁剪）。
    pub plot: [f32; 4],
    /// 所在视图。
    pub view: u32,
    /// 是否缩放。
    pub zoom: u32,
    /// 对齐。
    pub _pad: [u32; 2],
}

/// 一个图元的静态记录（`state.wgsl` 的 `StElem`，12 B）。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ElemInfo {
    /// 外框中心（区域高亮的判据）。
    pub cx: f32,
    /// 外框中心。
    pub cy: f32,
    /// 低 8 位 mark 槽，高 24 位颜色类。
    pub meta: u32,
}

/// 全局状态（`state.wgsl` 的 `StGlobal`，64 B）。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct StateGlobal {
    /// 全局标志（区域高亮等，`state.wgsl` 的 `StGlobal.flags`）。
    pub flags: u32,
    /// 区域高亮所在视图。
    pub region_view: u32,
    /// 颜色类字在动态 buffer 里的起点（字）。
    pub class_base: u32,
    /// 循环动效的时间（秒）：图示画家的着色器虚线（[`crate::instance::segment_flags::DASH`]）按它流动；
    /// 图表不用（0）。
    pub time: f32,
    /// 区域高亮的矩形（局部坐标，min.x、min.y、max.x、max.y）。
    pub region: [f32; 4],
    /// 热集合（图元号 + 1，升序，0 = 空）：不超过 [`HOT_IDS`] 个图元的高亮集合放在这里，不写状态字节。
    pub hot: [u32; HOT_IDS],
}

/// 热集合容量：悬停高亮通常是一个图元（合成区间再加一个）。
pub const HOT_IDS: usize = 8;

/// 只读 storage buffer（`copy`：还要能被写入）；空内容时放 16 B 的 0（绑定不能是空 buffer）。
///
/// 例：`storage(device, "inst", &[], false)` → 16 B 的全 0 buffer。
pub fn storage(device: &wgpu::Device, label: &str, bytes: &[u8], copy: bool) -> wgpu::Buffer {
    let mut usage = wgpu::BufferUsages::STORAGE;
    if copy {
        usage |= wgpu::BufferUsages::COPY_DST;
    }
    let pad = [0u8; 16];
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: if bytes.is_empty() { &pad } else { bytes },
        usage,
    })
}

/// 交互状态的 bind group（group 2，[`VizGpu::state_layout`]）：实例字、元素记录、动态字、槽样式、全局。
///
/// 例：`bind(gpu, &inst, &elems, &dyn_buf, &slots, &global)` → 可直接 `set_bind_group(2, ..)` 的 bind group。
pub fn bind(
    gpu: &VizGpu,
    inst: &wgpu::Buffer,
    elems: &wgpu::Buffer,
    dyn_buf: &wgpu::Buffer,
    slots: &wgpu::Buffer,
    global: &wgpu::Buffer,
) -> wgpu::BindGroup {
    let layout = gpu.state_layout();
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("vizgpu state"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: inst.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: elems.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: dyn_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: slots.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: global.as_entire_binding(),
            },
        ],
    })
}

/// 图元号 buffer（一种实例；空时一个 0）。
pub fn inst_buffer(gpu: &VizGpu, words: &[u32]) -> wgpu::Buffer {
    storage(
        &gpu.device,
        "vizgpu state inst",
        bytemuck::cast_slice(words),
        false,
    )
}

/// 没有交互状态的场景用的 bind group（全 0：每个实例都不属于图元，按普通状态画）。
pub fn null_bind_group(gpu: &VizGpu) -> wgpu::BindGroup {
    if let Some(b) = gpu.null_state() {
        return b;
    }
    let device = &gpu.device;
    let zero = storage(device, "vizgpu state null", &[0u8; 16], false);
    let elems = storage(device, "vizgpu state null elems", &[0u8; 16], false);
    let slots = storage(
        device,
        "vizgpu state null slots",
        &[0u8; std::mem::size_of::<SlotStyle>()],
        false,
    );
    let global = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("vizgpu state null global"),
        contents: bytemuck::bytes_of(&StateGlobal::default()),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let b = bind(gpu, &zero, &elems, &zero, &slots, &global);
    gpu.set_null_state(b.clone());
    b
}
