//! GPU 上下文：[`VizGpu`] 持有 wgpu device / queue、adapter 信息、目标格式、pipeline 缓存、device 丢失标志与
//! 共用的暂存带。所有 egui 画家（eguichart 的图表、eguidiagram 的图）共用同一个上下文：克隆是浅拷贝。
//!
//! - 应用里由 egui-wgpu 的 `RenderState` 创建（[`VizGpu::from_render_state`]），与 egui 共用同一个
//!   device / queue；测试、基准里由 [`VizGpu::headless`] 不开窗口直接拿 adapter。
//! - 选卡规则：`PowerPreference::HighPerformance`，独显 → 集显 → 软件 adapter（[`adapter_rank`]）。
//! - pipeline 第一次用到时编译（这台机器每条约 45 ms），之后缓存；编译和上传都可以在后台线程做
//!   （wgpu 的 `Device` / `Queue` 是 `Send + Sync`，克隆只是引用计数）。

use crate::pipeline::Pipelines;
use std::sync::{Arc, Mutex};

/// 暂存带每块的字节数（交互状态等小写入共用；更大的写入另开临时 buffer）。
pub const BELT_CHUNK: u64 = 64 * 1024;

/// GPU 上下文：device、queue、目标格式与 pipeline 缓存。克隆是浅拷贝（共享缓存）。
#[derive(Clone)]
pub struct VizGpu {
    /// wgpu device。
    pub device: wgpu::Device,
    /// wgpu queue。
    pub queue: wgpu::Queue,
    /// adapter 信息（名称、类型、后端）。
    pub info: wgpu::AdapterInfo,
    /// 渲染目标格式（egui 的 surface 格式；headless 为 `Rgba8Unorm`）。
    pub target_format: wgpu::TextureFormat,
    /// MSAA 采样数（与 egui 的渲染 pass 一致）。
    pub sample_count: u32,
    /// pipeline、bind group 布局与计算 pipeline 的缓存（第一次用到时编译）。
    pub(crate) pipelines: Arc<Mutex<Pipelines>>,
    /// device 丢失了（[`VizGpu::on_device_lost`] 的回调置位）：画家不再用它构建、绘制，退回 CPU 路径。
    lost: Arc<std::sync::atomic::AtomicBool>,
    /// 层缓存与其他可回收纹理的显存预算（所有画家、所有场景共用，按最近使用回收；[`crate::cache`]）。
    pub cache_budget: Arc<crate::cache::CacheBudget>,
    /// 交互状态等小写入用的暂存带（`prepare` 里录制，映射好的块复用；docs/eguichart-gpu-design.md §2.21）。
    pub belt: Arc<Mutex<wgpu::util::StagingBelt>>,
}

impl std::fmt::Debug for VizGpu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VizGpu")
            .field("adapter", &self.info.name)
            .field("device_type", &self.info.device_type)
            .field("backend", &self.info.backend)
            .field("target_format", &self.target_format)
            .finish_non_exhaustive()
    }
}

impl VizGpu {
    /// 由已有的 device / queue 创建（O(1)，不编译 pipeline）。
    ///
    /// 例：`VizGpu::new(device, queue, info, Rgba8Unorm, 0)` → 采样数按 1 算的上下文。
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        info: wgpu::AdapterInfo,
        target_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> VizGpu {
        VizGpu {
            queue,
            info,
            target_format,
            sample_count: sample_count.max(1),
            pipelines: Arc::default(),
            lost: Arc::default(),
            cache_budget: Arc::default(),
            belt: Arc::new(Mutex::new(wgpu::util::StagingBelt::new(
                device.clone(),
                BELT_CHUNK,
            ))),
            device,
        }
    }

    /// 注册 device 丢失回调（驱动重置、GPU 被拔出、`device.destroy()`；§2.20）：置位 [`VizGpu::is_lost`]（持有这个后端的
    /// 画家随即走 CPU 路径：例如 eguichart 的 `Chart::uses_gpu` 为假、旧 GPU 场景不再画），再调 `f`（宿主投递事件、丢掉后端）。
    /// 回调在 wgpu 的线程上执行，`f` 只能投递消息。一个 device 只有一个回调，后注册的替换先注册的。
    pub fn on_device_lost(&self, f: impl Fn(String) + Send + 'static) {
        let lost = self.lost.clone();
        self.device
            .set_device_lost_callback(move |reason, message| {
                lost.store(true, std::sync::atomic::Ordering::SeqCst);
                f(format!("{reason:?}: {message}"));
            });
    }

    /// device 已丢失（见 [`VizGpu::on_device_lost`]）。
    pub fn is_lost(&self) -> bool {
        self.lost.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// 与 egui-wgpu 共用 device / queue（eframe 的 `CreationContext::wgpu_render_state`）。O(1)，不编译 pipeline。
    /// 采样数取 egui 渲染器的（paint 回调画在 egui 的渲染 pass 里，pipeline 的采样数要一致）。
    pub fn from_render_state(render_state: &egui_wgpu::RenderState) -> VizGpu {
        let samples = render_state.renderer.read().msaa_samples();
        VizGpu::new(
            render_state.device.clone(),
            render_state.queue.clone(),
            render_state.adapter.get_info(),
            render_state.target_format,
            samples,
        )
    }

    /// 图表 GPU 后端需要的能力（§2.20）：顶点阶段读 storage buffer（实例、交互状态）、计算着色器（动画插值、像素场），
    /// 每个阶段至少 6 个 storage buffer。GL 后端上 egui-wgpu 按 `downlevel_webgl2` 请求 device（没有这些），
    /// 之前照样启用 GPU 后端，第一次画就校验失败。不满足时返回原因（宿主打印后走 CPU 路径）。
    pub fn check_capabilities(
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
    ) -> Result<(), String> {
        let info = adapter.get_info();
        let flags = adapter.get_downlevel_capabilities().flags;
        let need = wgpu::DownlevelFlags::VERTEX_STORAGE | wgpu::DownlevelFlags::COMPUTE_SHADERS;
        if !flags.contains(need) {
            return Err(format!(
                "{} ({:?}) lacks {:?}",
                info.name,
                info.backend,
                need - (flags & need)
            ));
        }
        let limits = device.limits();
        let checks = [
            (
                "max_storage_buffers_per_shader_stage",
                limits.max_storage_buffers_per_shader_stage,
                REQUIRED_STORAGE_BUFFERS,
            ),
            (
                "max_compute_workgroup_size_x",
                limits.max_compute_workgroup_size_x,
                64,
            ),
            (
                "max_compute_invocations_per_workgroup",
                limits.max_compute_invocations_per_workgroup,
                64,
            ),
        ];
        for (name, have, need) in checks {
            if have < need {
                return Err(format!(
                    "{} ({:?}): device limit {name} = {have} < {need}",
                    info.name, info.backend
                ));
            }
        }
        if limits.max_storage_buffer_binding_size < 1 << 20 {
            return Err(format!(
                "{} ({:?}): max_storage_buffer_binding_size = {} < 1 MiB",
                info.name, info.backend, limits.max_storage_buffer_binding_size
            ));
        }
        Ok(())
    }

    /// 不开窗口拿一个 adapter（测试、基准、离屏）：高性能优先，独显 → 集显 → 软件 adapter。
    /// 没有任何 adapter 时返回原因（调用方打印后跳过，不算失败）。
    pub fn headless() -> Result<VizGpu, String> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let mut adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
        if adapters.is_empty() {
            return Err("no wgpu adapter".into());
        }
        adapters.sort_by_key(|a| {
            let info = a.get_info();
            adapter_rank(info.device_type, info.backend)
        });
        let adapter = adapters.swap_remove(0);
        let info = adapter.get_info();
        // 有时间戳查询就打开（基准、GPU 关卡测 GPU 时间）。
        let features = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("vizgpu headless"),
            required_features: features,
            ..Default::default()
        }))
        .map_err(|e| format!("request_device on {}: {e}", info.name))?;
        Ok(VizGpu::new(
            device,
            queue,
            info,
            wgpu::TextureFormat::Rgba8Unorm,
            1,
        ))
    }

    /// 软件 adapter（lavapipe / WARP / llvmpipe）：大数据应降级（密度、限制实例数）。
    pub fn is_software(&self) -> bool {
        self.info.device_type == wgpu::DeviceType::Cpu
    }
}

/// 一个 shader 阶段要用到的 storage buffer 数（`anim_mix.wgsl` 6 个；交互状态在顶点阶段 4 个）。
pub const REQUIRED_STORAGE_BUFFERS: u32 = 6;

/// 设备类型排序：独显 → 集显 → 虚拟 / 其他 → 软件。
fn device_rank(t: wgpu::DeviceType) -> u8 {
    match t {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Other => 3,
        wgpu::DeviceType::Cpu => 4,
    }
}

/// 后端排序：Metal / Vulkan / DX12 优先于 GL。
fn backend_rank(b: wgpu::Backend) -> u8 {
    match b {
        wgpu::Backend::Metal | wgpu::Backend::Vulkan | wgpu::Backend::Dx12 => 0,
        wgpu::Backend::Gl => 1,
        _ => 2,
    }
}

/// adapter 的排序键（越小越好；headless 与 gsdv 的选卡共用）：硬件原生后端（Metal / Vulkan / DX12，按独显 → 集显 →
/// 虚拟 / 其他）→ 硬件 GL → 软件 adapter。GL 排在所有原生硬件后端之后：GL 上 egui-wgpu 按 `downlevel_webgl2` 请求
/// device，没有顶点 storage buffer 和计算着色器，图表 GPU 后端用不了（之前独显 GL 排在集显 Metal / Vulkan 前面）。
pub fn adapter_rank(device_type: wgpu::DeviceType, backend: wgpu::Backend) -> (u8, u8, u8) {
    (
        u8::from(device_type == wgpu::DeviceType::Cpu),
        backend_rank(backend),
        device_rank(device_type),
    )
}
