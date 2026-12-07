//! GPU 后端（feature `gpu`）：[`ChartGpu`] = 共用的 [`vizgpu::VizGpu`]（device / queue、pipeline 缓存、
//! 原语）+ 图表自己的部分（层缓存预算、像素场 pipeline、合并 GPU 层的开关）。
//!
//! - 应用里由 egui-wgpu 的 `RenderState` 创建（[`ChartGpu::from_render_state`]），与 egui 共用同一个
//!   device / queue；测试、基准里由 [`ChartGpu::headless`] 不开窗口直接拿 adapter。与其他画家共用一个
//!   [`VizGpu`] 时用 [`ChartGpu::with_core`]。
//! - pipeline、实例格式、颜料表、交互状态格式、动画插值都在 vizgpu（`docs/vizgpu-design.md`）；这里是从图表 IR
//!   编译场景（[`scene`]）、G2 颜料翻译（[`paint`]）、G2 交互状态（[`state`]）、动画配对（[`anim`]）、像素场
//!   （[`field`]）。设计见 `docs/eguichart-gpu-design.md` §3、§5.2。

pub mod anim;
pub mod field;
pub mod paint;
pub mod scene;
pub mod state;

use std::sync::Arc;

pub use vizgpu::{
    GpuMesh, PipelineKind, REQUIRED_STORAGE_BUFFERS, ViewUniform, VizGpu, adapter_rank, clear_pass,
    egui_wgpu, wgpu,
};

/// 图表的 GPU 上下文：共用的 [`VizGpu`] 加图表自己的缓存。克隆是浅拷贝（共享缓存）。
/// 解引用到 [`VizGpu`]（`gpu.device`、`gpu.pipeline(kind)` 等直接可用）。
#[derive(Clone)]
pub struct ChartGpu {
    /// 共用的 GPU 上下文（device、queue、pipeline 缓存、暂存带）。
    core: VizGpu,
    /// 后台编译时合并不相交的 GPU 层（[`scene::GpuSceneData::merge_layers`]，默认开；关掉只用于对照测试）。
    pub merge_layers: bool,
    /// 像素场（密度、heatmap）的 pipeline（第一次用到时编译）。
    pub(crate) fields: field::FieldCache,
}

impl std::ops::Deref for ChartGpu {
    type Target = VizGpu;

    /// 共用的上下文。例：`gpu.device` → `gpu.core().device`。
    fn deref(&self) -> &VizGpu {
        &self.core
    }
}

impl std::fmt::Debug for ChartGpu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChartGpu")
            .field("adapter", &self.info.name)
            .field("device_type", &self.info.device_type)
            .field("backend", &self.info.backend)
            .field("target_format", &self.target_format)
            .finish_non_exhaustive()
    }
}

impl ChartGpu {
    /// 在已有的共用上下文上建图表后端（与 eguidiagram 等画家共用 device 与 pipeline 缓存）。O(1)。
    ///
    /// 例：`ChartGpu::with_core(viz.clone())` → `gpu.core()` 与 `viz` 共用同一个 pipeline 缓存。
    pub fn with_core(core: VizGpu) -> ChartGpu {
        ChartGpu {
            core,
            merge_layers: true,
            fields: Arc::default(),
        }
    }

    /// 共用的上下文（交给其他画家）。例：`gpu.core().clone()` → 同一个 device 的 [`VizGpu`]。
    pub fn core(&self) -> &VizGpu {
        &self.core
    }

    /// 由已有的 device / queue 创建（[`VizGpu::new`]）。
    ///
    /// 例：`ChartGpu::new(device, queue, info, Rgba8Unorm, 1)` → 单采样的图表后端。
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        info: wgpu::AdapterInfo,
        target_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> ChartGpu {
        ChartGpu::with_core(VizGpu::new(
            device,
            queue,
            info,
            target_format,
            sample_count,
        ))
    }

    /// 与 egui-wgpu 共用 device / queue（[`VizGpu::from_render_state`]）。O(1)，不编译 pipeline。
    ///
    /// 例：`ChartGpu::from_render_state(cc.wgpu_render_state.as_ref()?, 4)` → 与 egui 同一个 device。
    pub fn from_render_state(render_state: &egui_wgpu::RenderState, samples: u32) -> ChartGpu {
        ChartGpu::with_core(VizGpu::from_render_state(render_state, samples))
    }

    /// 图表 GPU 后端需要的能力（[`VizGpu::check_capabilities`]）。不满足时返回原因（宿主打印后走 CPU 路径）。
    ///
    /// 例：GL 后端（没有计算着色器）→ `Err("… lacks COMPUTE_SHADERS …")`。
    pub fn check_capabilities(
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
    ) -> Result<(), String> {
        VizGpu::check_capabilities(adapter, device)
    }

    /// 不开窗口拿一个 adapter（[`VizGpu::headless`]；测试、基准、离屏）。
    ///
    /// 例：没有任何 adapter → `Err("no wgpu adapter")`（调用方打印后跳过）。
    pub fn headless() -> Result<ChartGpu, String> {
        VizGpu::headless().map(ChartGpu::with_core)
    }
}
