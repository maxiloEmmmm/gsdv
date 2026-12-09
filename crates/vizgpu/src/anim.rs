//! GPU 动画插值的计算 pipeline（与数据量无关：UI 线程每帧只写 16 B 时间）。
//!
//! - [`VizGpu::anim_mix`]（`anim_mix.wgsl`）：一个调用一个实例（网格一个顶点），按 32 位字把起点 / 终点实例混合进
//!   绘制用的实例 buffer（每个字的类型：取终点、f32 插值、预乘颜色插值并乘透明度、颜料号），按每实例 12 个 f32 的
//!   记录（延迟、时长、缓动行、效果、透明度与裁剪进度的起止、范围、路径长度）与缓动 LUT（每行 256 格）写出片元效果
//!   （[`crate::FX_ATTRS`]，动画变体 pipeline 的 buffer 1）。绑定：0 参数、1 起点、2 终点、3 记录、4 LUT、5 输出实例、
//!   6 输出效果。
//! - [`VizGpu::anim_paint`]（`anim_paint.wgsl`）：形状变化时渐变 / 图案按这一帧插值出的包围盒重算颜料记录的几何，
//!   写进颜料表（[`crate::paint::PaintTable::upload`] 的 `storage` 视图）。
//!
//! 起点 / 终点怎样配对（哪个元素变成哪个、分组、错开）由画家决定（eguichart 按 G2 的动画语义配对，
//! `eguichart::gpu::anim`）。

use crate::context::VizGpu;
use crate::pipeline::PipelineKind;

/// 缓动 LUT 每行的格数（`anim_mix.wgsl` 的 `LUT_SIZE`）。
pub const LUT_SIZE: usize = 256;
/// 每个实例的动画记录的 f32 数（`anim_mix.wgsl` 的 `rec`）。
pub const REC_FLOATS: usize = 12;

/// 实例字的插值类型（[`MixParams::types`]；`anim_mix.wgsl`）。
pub mod word {
    /// 取终点。
    pub const END: u32 = 0;
    /// f32 线性插值。
    pub const LERP: u32 = 1;
    /// 预乘颜色逐字节插值并乘透明度。
    pub const COLOR: u32 = 2;
    /// 颜料号（u32）：取终点，起点不同时片元混合两种颜料。
    pub const PAINT: u32 = 3;
    /// 颜料号（f32，网格的 uv.x）。
    pub const PAINT_F32: u32 = 4;
}

/// 动画记录的效果字（`rec[3]`）。低 4 位是片元效果模式（0 无、1 露出 x、2 露出 y、3 沿路径），其余是标志。
pub mod fx {
    /// 带可见窗口（`rec[10..12]` 是缓动进度的窗口，窗口外透明；图表的过渡文字）。
    pub const WINDOW: u32 = 16;
    /// 循环：进度 = `(时间 − 延迟) / 时长` 取小数（图示的呼吸 / 涟漪；图表不设）。
    pub const LOOP: u32 = 32;
    /// 与 [`LOOP`] 一起：往返（奇数次反向，G `direction: alternate`）。
    pub const ALTERNATE: u32 = 64;
}

/// `anim_mix` 的参数（`anim_mix.wgsl` 的 `Params`，80 B）：每帧只改 `time`。
///
/// 例：线段（12 字）`MixParams { time: 0.0, count: n, stride: 12, kind: 2, types: [LERP × 9, COLOR, END, LERP, 0..] }`。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MixParams {
    /// 时间（毫秒，与记录里的延迟 / 时长同单位）。
    pub time: f32,
    /// 实例数。
    pub count: u32,
    /// 每个实例的 32 位字数。
    pub stride: u32,
    /// 种类（4 = 扇形：插值后重算外接框；其余无特殊处理）。
    pub kind: u32,
    /// 每个字的插值类型（[`word`]）。
    pub types: [u32; 16],
}

/// 缓动函数采样成一行 LUT（[`LUT_SIZE`] 格，`x = i / (LUT_SIZE − 1)`）。
///
/// 例：`ease_row(|x| x)` → `[0, 1/255, …, 1]`。
pub fn ease_row(f: impl Fn(f32) -> f32) -> Vec<f32> {
    (0..LUT_SIZE)
        .map(|i| f(i as f32 / (LUT_SIZE - 1) as f32))
        .collect()
}

impl VizGpu {
    /// 动画插值的计算 pipeline 与 bind group 布局（第一次用到时编译，之后返回缓存的克隆）。
    ///
    /// 例：`gpu.anim_mix()` → `(pipeline, layout)`；按上面的绑定建 bind group 后每 64 个实例派发一个工作组。
    pub fn anim_mix(&self) -> (wgpu::ComputePipeline, wgpu::BindGroupLayout) {
        let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(x) = &p.anim_mix {
            return x.clone();
        }
        let storage = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vizgpu anim mix"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    storage(1, true),
                    storage(2, true),
                    storage(3, true),
                    storage(4, true),
                    storage(5, false),
                    storage(6, false),
                ],
            });
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("vizgpu anim mix"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shaders/anim_mix.wgsl").into()),
            });
        let groups = [Some(&layout)];
        let pl = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("vizgpu anim mix"),
                bind_group_layouts: &groups,
                immediate_size: 0,
            });
        let pipeline = self
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("vizgpu anim mix"),
                layout: Some(&pl),
                module: &module,
                entry_point: Some("cs_mix"),
                compilation_options: Default::default(),
                cache: None,
            });
        p.anim_mix = Some((pipeline.clone(), layout.clone()));
        (pipeline, layout)
    }

    /// 动画中重算颜料记录的计算 pipeline（`anim_paint.wgsl`）与 bind group 布局：参数、条目、缓动 LUT、
    /// 颜料表（RGBA32F 存储纹理，只写）。
    ///
    /// 例：第一次调用编译 pipeline，之后返回缓存的克隆。
    pub fn anim_paint(&self) -> (wgpu::ComputePipeline, wgpu::BindGroupLayout) {
        let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(x) = &p.anim_paint {
            return x.clone();
        }
        let buffer = |binding: u32, ty: wgpu::BufferBindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let read = wgpu::BufferBindingType::Storage { read_only: true };
        let layout = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vizgpu anim paint"),
                entries: &[
                    buffer(0, wgpu::BufferBindingType::Uniform),
                    buffer(1, read),
                    buffer(2, read),
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: wgpu::TextureFormat::Rgba32Float,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                ],
            });
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("vizgpu anim paint"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shaders/anim_paint.wgsl").into()),
            });
        let groups = [Some(&layout)];
        let pl = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("vizgpu anim paint"),
                bind_group_layouts: &groups,
                immediate_size: 0,
            });
        let pipeline = self
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("vizgpu anim paint"),
                layout: Some(&pl),
                module: &module,
                entry_point: Some("cs_paint"),
                compilation_options: Default::default(),
                cache: None,
            });
        p.anim_paint = Some((pipeline.clone(), layout.clone()));
        (pipeline, layout)
    }

    /// `anim_mix` 的 bind group：参数、起点、终点、记录、缓动 LUT、绘制用的实例（输出）、片元效果（输出）。
    ///
    /// 例：`gpu.anim_mix_bind([&params, &from, &to, &rec, &lut, &cur, &fx])` → 每帧 `dispatch_workgroups(⌈n / 64⌉)`。
    pub fn anim_mix_bind(&self, buffers: [&wgpu::Buffer; 7]) -> wgpu::BindGroup {
        let (_, layout) = self.anim_mix();
        let entries: Vec<wgpu::BindGroupEntry<'_>> = buffers
            .iter()
            .enumerate()
            .map(|(i, b)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: b.as_entire_binding(),
            })
            .collect();
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vizgpu anim mix"),
            layout: &layout,
            entries: &entries,
        })
    }

    /// 预编译动画用的 pipeline（后台）。
    pub fn warm_up_anim(&self) {
        let _ = self.anim_mix();
        for k in [
            PipelineKind::Mesh,
            PipelineKind::Points,
            PipelineKind::Segments,
            PipelineKind::Rects,
            PipelineKind::Sectors,
            PipelineKind::Trails,
            PipelineKind::Glyphs,
        ] {
            let _ = self.pipeline_anim(k);
        }
    }
}
