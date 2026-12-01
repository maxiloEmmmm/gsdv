//! GPU 后端的基础设施（feature `gpu`）：[`ChartGpu`] 持有 wgpu device / queue 与 pipeline 缓存。
//!
//! - 应用里由 egui-wgpu 的 `RenderState` 创建（[`ChartGpu::from_render_state`]），与 egui 共用同一个
//!   device / queue；测试、基准里由 [`ChartGpu::headless`] 不开窗口直接拿 adapter。
//! - 选卡规则与 gsdv 相同：`PowerPreference::HighPerformance`，独显 → 集显 → 软件 adapter。
//! - pipeline 第一次用到时编译（这台机器每条约 45 ms），之后缓存；编译和上传都可以在后台线程做
//!   （wgpu 的 `Device` / `Queue` 是 `Send + Sync`，克隆只是引用计数）。
//!
//! pipeline：顶点色三角形（[`PipelineKind::Mesh`]，后台细分的填充）、点标记 SDF（[`PipelineKind::Points`]）、
//! 线段（[`PipelineKind::Segments`]）。三条共用一个 32 B 的视图统一变量（`view.wgsl`：
//! 屏幕位置 = translate + 局部位置 × scale）。场景见 [`scene`]。设计见 `docs/eguichart-gpu-design.md` §3、§5.2。

pub mod anim;
pub mod field;
pub mod paint;
pub mod scene;
pub mod state;

use egui::epaint::{Mesh, Vertex};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use wgpu::util::DeviceExt;

pub use egui_wgpu;
pub use wgpu;

/// pipeline 种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PipelineKind {
    /// 顶点色三角形（egui 顶点格式，逻辑像素坐标）。
    Mesh,
    /// 点标记：实例化四边形 + SDF（[`scene::PointInstance`]）。
    Points,
    /// 线段：实例化四边形，斜接连接与端头（[`scene::SegmentInstance`]）。
    Segments,
    /// 层缓存纹理贴回屏幕（预乘 alpha）。
    Blit,
    /// 圆角矩形：实例化四边形 + SDF（[`scene::RectInstance`]）。
    Rects,
    /// 扇形 / 扇环：实例化四边形 + SDF（[`scene::SectorInstance`]）。
    Sectors,
    /// trail（变宽线）段：实例化四边形 + SDF（[`scene::TrailInstance`]）。
    Trails,
    /// 解析式模糊阴影：矩形 / 圆角矩形 / 圆（[`scene::ShadowInstance`]）。
    Shadows,
    /// 效果图集合成：阴影染色、透明组整体乘 opacity（[`scene::CompositeInstance`]，group 1 = 图集）。
    Composite,
    /// 效果图集的可分离高斯模糊（[`scene::BlurInstance`]，group 1 = 源纹理，不混合）。
    Blur,
    /// 带相对颜料的点标记（与 `Points` 同一种实例；片元按点中心查渐变 / 图案，§2.24）。单独的
    /// pipeline，`Points` 的片元一个字都不变。
    PaintedPoints,
    /// 着色文字：字形三角形（[`scene::GlyphVertex`]），覆盖率取自颜料的图片图集，颜色逐像素查颜料（§2.24）。
    Glyphs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PipelineKey {
    kind: PipelineKind,
    format: wgpu::TextureFormat,
    samples: u32,
    /// 动画变体（`vs_anim` 入口，多一个效果 buffer；[`anim`]）。
    anim: bool,
}

#[derive(Default)]
struct Pipelines {
    layout: Option<wgpu::BindGroupLayout>,
    texture_layout: Option<wgpu::BindGroupLayout>,
    paint_layout: Option<wgpu::BindGroupLayout>,
    empty_paint: Option<wgpu::BindGroup>,
    map: HashMap<PipelineKey, wgpu::RenderPipeline>,
    /// 动画插值的计算 pipeline 与它的 bind group 布局（[`anim`]）。
    anim_mix: Option<(wgpu::ComputePipeline, wgpu::BindGroupLayout)>,
    /// 动画中按当前包围盒重算颜料记录的计算 pipeline 与 bind group 布局（`anim_paint.wgsl`，§2.22）。
    anim_paint: Option<(wgpu::ComputePipeline, wgpu::BindGroupLayout)>,
    /// 交互状态的 bind group 布局（group 2；[`state`]）与没有状态的场景用的空 bind group。
    state_layout: Option<wgpu::BindGroupLayout>,
    null_state: Option<wgpu::BindGroup>,
}

/// 图表的 GPU 上下文：device、queue、目标格式与 pipeline 缓存。克隆是浅拷贝（共享缓存）。
#[derive(Clone)]
pub struct ChartGpu {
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
    pipelines: Arc<Mutex<Pipelines>>,
    /// 层缓存纹理的显存预算（所有图共用，按最近使用回收）。
    pub(crate) cache_budget: Arc<scene::CacheBudget>,
    /// 后台编译时合并不相交的 GPU 层（[`scene::GpuSceneData::merge_layers`]，默认开；关掉只用于对照测试）。
    pub merge_layers: bool,
    /// 像素场（密度、heatmap）的 pipeline（第一次用到时编译）。
    pub(crate) fields: field::FieldCache,
    /// device 丢失了（[`ChartGpu::on_device_lost`] 的回调置位）：图表不再用它构建、绘制，退回 CPU 路径。
    lost: Arc<std::sync::atomic::AtomicBool>,
    /// 交互状态写入用的暂存带（`prepare` 里录制，映射好的块复用；§2.21）。
    pub(crate) belt: Arc<Mutex<wgpu::util::StagingBelt>>,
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

/// 上传到 GPU 的一块网格。
pub struct GpuMesh {
    /// 顶点 buffer（egui `Vertex`，20 B / 顶点）。
    pub vertices: wgpu::Buffer,
    /// 索引 buffer（u32）。
    pub indices: wgpu::Buffer,
    /// 索引个数。
    pub index_count: u32,
}

impl GpuMesh {
    /// 上传的字节数。
    pub fn bytes(&self) -> u64 {
        self.vertices.size() + self.indices.size()
    }
}

/// 视图统一变量（`view.wgsl` 的 `View`，32 B）：屏幕位置 = `translate` + 局部位置 × `scale`。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ViewUniform {
    /// 渲染目标的逻辑尺寸。
    pub screen_points: [f32; 2],
    /// 每逻辑像素的物理像素数。
    pub ppp: f32,
    /// 对齐。
    pub _pad: f32,
    /// 平移（逻辑像素）。
    pub translate: [f32; 2],
    /// 缩放。
    pub scale: [f32; 2],
}

impl ViewUniform {
    /// 恒等变换（局部坐标就是屏幕坐标）。
    pub fn identity(screen_points: [f32; 2], ppp: f32) -> ViewUniform {
        ViewUniform {
            screen_points,
            ppp,
            _pad: 0.0,
            translate: [0.0; 2],
            scale: [1.0; 2],
        }
    }
}

impl ChartGpu {
    /// 由已有的 device / queue 创建。
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        info: wgpu::AdapterInfo,
        target_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> ChartGpu {
        ChartGpu {
            queue,
            info,
            target_format,
            sample_count: sample_count.max(1),
            pipelines: Arc::default(),
            cache_budget: Arc::default(),
            merge_layers: true,
            fields: Arc::default(),
            lost: Arc::default(),
            belt: Arc::new(Mutex::new(wgpu::util::StagingBelt::new(
                device.clone(),
                state::BELT_CHUNK,
            ))),
            device,
        }
    }

    /// 注册 device 丢失回调（驱动重置、GPU 被拔出、`device.destroy()`；§2.20）：置位 [`ChartGpu::is_lost`]（持有这个后端的
    /// 图表随即走 CPU 路径：[`crate::Chart::uses_gpu`] 为假、旧 GPU 场景不再画），再调 `f`（宿主投递事件、丢掉后端）。
    /// 回调在 wgpu 的线程上执行，`f` 只能投递消息。一个 device 只有一个回调，后注册的替换先注册的。
    pub fn on_device_lost(&self, f: impl Fn(String) + Send + 'static) {
        let lost = self.lost.clone();
        self.device
            .set_device_lost_callback(move |reason, message| {
                lost.store(true, std::sync::atomic::Ordering::SeqCst);
                f(format!("{reason:?}: {message}"));
            });
    }

    /// device 已丢失（见 [`ChartGpu::on_device_lost`]）。
    pub fn is_lost(&self) -> bool {
        self.lost.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// 与 egui-wgpu 共用 device / queue（eframe 的 `CreationContext::wgpu_render_state`）。O(1)，不编译 pipeline。
    /// 采样数取 egui 渲染器的（paint 回调画在 egui 的渲染 pass 里，pipeline 的采样数要一致）。
    pub fn from_render_state(render_state: &egui_wgpu::RenderState) -> ChartGpu {
        let samples = render_state.renderer.read().msaa_samples();
        ChartGpu::new(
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
    pub fn headless() -> Result<ChartGpu, String> {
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
            label: Some("eguichart headless"),
            required_features: features,
            ..Default::default()
        }))
        .map_err(|e| format!("request_device on {}: {e}", info.name))?;
        Ok(ChartGpu::new(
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

    fn bind_group_layout(&self, p: &mut Pipelines) -> wgpu::BindGroupLayout {
        p.layout
            .get_or_insert_with(|| {
                self.device
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("eguichart view"),
                        entries: &[wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        }],
                    })
            })
            .clone()
    }

    /// 交互状态的 bind group 布局（group 2：图元号、图元记录、动态状态、槽样式、全局；[`state`]）。
    pub fn state_layout(&self) -> wgpu::BindGroupLayout {
        let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
        p.state_layout
            .get_or_insert_with(|| {
                let storage = |binding: u32| wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                };
                self.device
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("eguichart state"),
                        entries: &[
                            storage(0),
                            storage(1),
                            storage(2),
                            storage(3),
                            wgpu::BindGroupLayoutEntry {
                                binding: 4,
                                visibility: wgpu::ShaderStages::VERTEX,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Uniform,
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                        ],
                    })
            })
            .clone()
    }

    pub(crate) fn null_state(&self) -> Option<wgpu::BindGroup> {
        self.pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .null_state
            .clone()
    }

    pub(crate) fn set_null_state(&self, b: wgpu::BindGroup) {
        self.pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .null_state = Some(b);
    }

    /// 视图统一变量的 bind group 布局（group 0）。
    pub(crate) fn view_layout(&self) -> wgpu::BindGroupLayout {
        let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
        self.bind_group_layout(&mut p)
    }

    /// 层缓存纹理的 bind group 布局（纹理 + 采样器，group 1）。
    pub fn texture_layout(&self) -> wgpu::BindGroupLayout {
        let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
        p.texture_layout
            .get_or_insert_with(|| {
                self.device
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("eguichart layer cache"),
                        entries: &[
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                                ty: wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Float {
                                        filterable: false,
                                    },
                                    view_dimension: wgpu::TextureViewDimension::D2,
                                    multisampled: false,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 1,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Sampler(
                                    wgpu::SamplerBindingType::NonFiltering,
                                ),
                                count: None,
                            },
                        ],
                    })
            })
            .clone()
    }

    /// 颜料表的 bind group 布局（group 1：记录表、图形表、渐变 LUT、图片图集，都只 `textureLoad`；`paint.wgsl`）。
    pub fn paint_layout(&self) -> wgpu::BindGroupLayout {
        let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
        p.paint_layout
            .get_or_insert_with(|| {
                let entry = |binding: u32| wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                };
                self.device
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("eguichart paint"),
                        entries: &[entry(0), entry(1), entry(2), entry(3)],
                    })
            })
            .clone()
    }

    /// 颜料表的 bind group（四张纹理按 `paint.wgsl` 的顺序）。
    pub fn paint_bind_group(&self, views: [&wgpu::TextureView; 4]) -> wgpu::BindGroup {
        let layout = self.paint_layout();
        let entries: Vec<wgpu::BindGroupEntry<'_>> = views
            .iter()
            .enumerate()
            .map(|(i, v)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: wgpu::BindingResource::TextureView(v),
            })
            .collect();
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("eguichart paint"),
            layout: &layout,
            entries: &entries,
        })
    }

    /// 空颜料表（没有着色图元时；缓存）。
    pub fn empty_paint_bind_group(&self) -> wgpu::BindGroup {
        if let Some(b) = &self
            .pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .empty_paint
        {
            return b.clone();
        }
        let (bind, _, _) = paint::PaintTable::default().upload(self, false);
        self.pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .empty_paint = Some(bind.clone());
        bind
    }

    /// 取（第一次时编译）pipeline。编译较慢，应在后台线程先调用一次（[`ChartGpu::warm_up`]）。
    pub fn pipeline(&self, kind: PipelineKind) -> wgpu::RenderPipeline {
        self.pipeline_variant(kind, false)
    }

    /// 动画变体（P6）：顶点入口 `vs_anim`，第二个 buffer 是逐实例（网格逐顶点）的效果（[`anim`]）。
    /// 只有网格、点、线段、矩形、扇形、trail 有；其余种类返回静止 pipeline。
    pub fn pipeline_anim(&self, kind: PipelineKind) -> wgpu::RenderPipeline {
        self.pipeline_variant(kind, anim::animatable(kind))
    }

    fn pipeline_variant(&self, kind: PipelineKind, anim: bool) -> wgpu::RenderPipeline {
        let key = PipelineKey {
            kind,
            format: self.target_format,
            samples: self.sample_count,
            anim,
        };
        let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pipeline) = p.map.get(&key) {
            return pipeline.clone();
        }
        let layout = self.bind_group_layout(&mut p);
        drop(p);
        // 层缓存贴图、效果合成与模糊的 group 1 是源纹理（不拼颜料）。
        let texture_layout = if matches!(
            kind,
            PipelineKind::Blit | PipelineKind::Composite | PipelineKind::Blur
        ) {
            self.texture_layout()
        } else {
            self.paint_layout()
        };
        let state_layout = anim::animatable(kind).then(|| self.state_layout());
        let pipeline =
            self.build_pipeline(kind, &layout, &texture_layout, state_layout.as_ref(), anim);
        let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
        p.map.insert(key, pipeline.clone());
        pipeline
    }

    /// 编译全部 pipeline（后台调用；之后 UI 线程取缓存）。
    pub fn warm_up(&self) {
        for kind in [
            PipelineKind::Mesh,
            PipelineKind::Points,
            PipelineKind::Segments,
            PipelineKind::Blit,
            PipelineKind::Rects,
            PipelineKind::Sectors,
            PipelineKind::Trails,
            PipelineKind::Shadows,
            PipelineKind::Composite,
            PipelineKind::Blur,
        ] {
            self.pipeline(kind);
        }
        self.warm_up_anim();
    }

    fn build_pipeline(
        &self,
        kind: PipelineKind,
        layout: &wgpu::BindGroupLayout,
        texture_layout: &wgpu::BindGroupLayout,
        state_layout: Option<&wgpu::BindGroupLayout>,
        anim: bool,
    ) -> wgpu::RenderPipeline {
        let (label, body, buffer) = match kind {
            PipelineKind::Blit => (
                "eguichart blit",
                include_str!("blit.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: 0,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[],
                },
            ),
            PipelineKind::Mesh => (
                "eguichart mesh",
                include_str!("mesh.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &MESH_ATTRS,
                },
            ),
            PipelineKind::Points | PipelineKind::PaintedPoints => (
                if kind == PipelineKind::Points {
                    "eguichart points"
                } else {
                    "eguichart painted points"
                },
                include_str!("points.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<scene::PointInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &POINT_ATTRS,
                },
            ),
            PipelineKind::Glyphs => (
                "eguichart glyphs",
                include_str!("glyphs.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<scene::GlyphVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &GLYPH_ATTRS,
                },
            ),
            PipelineKind::Rects => (
                "eguichart rects",
                include_str!("rects.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<scene::RectInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &RECT_ATTRS,
                },
            ),
            PipelineKind::Sectors => (
                "eguichart sectors",
                include_str!("sectors.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<scene::SectorInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &SECTOR_ATTRS,
                },
            ),
            PipelineKind::Trails => (
                "eguichart trails",
                include_str!("trails.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<scene::TrailInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &TRAIL_ATTRS,
                },
            ),
            PipelineKind::Shadows => (
                "eguichart shadows",
                include_str!("shadows.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<scene::ShadowInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &SHADOW_ATTRS,
                },
            ),
            PipelineKind::Composite => (
                "eguichart composite",
                include_str!("composite.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<scene::CompositeInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &COMPOSITE_ATTRS,
                },
            ),
            PipelineKind::Blur => (
                "eguichart blur",
                include_str!("blur.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<scene::BlurInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &BLUR_ATTRS,
                },
            ),
            PipelineKind::Segments => (
                "eguichart segments",
                include_str!("segments.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<scene::SegmentInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &SEGMENT_ATTRS,
                },
            ),
        };
        // 层缓存贴图之外的 pipeline 都拼上颜料（group 1）。
        let paint = if matches!(
            kind,
            PipelineKind::Blit | PipelineKind::Composite | PipelineKind::Blur
        ) {
            ""
        } else {
            include_str!("paint.wgsl")
        };
        // 网格、点、线段、矩形、扇形、trail 的片元都按动画效果丢弃（静止 pipeline 的效果是 0）。
        let anim_src = if anim::animatable(kind) {
            include_str!("anim.wgsl")
        } else {
            ""
        };
        // 同一组 pipeline 按交互状态改颜色、线宽、位置（group 2；state.wgsl）。
        let state_src = if anim::animatable(kind) {
            include_str!("state.wgsl")
        } else {
            ""
        };
        // 着色点是点着色器的变体：只在这个 pipeline 里打开 `// @painted:` 行（点的 pipeline 编译的源文与以前
        // 只差注释，片元代价不变；§2.24）。
        let body = if kind == PipelineKind::PaintedPoints {
            std::borrow::Cow::Owned(painted_variant(body))
        } else {
            std::borrow::Cow::Borrowed(body)
        };
        let source = format!(
            "{}\n{}\n{}\n{}\n{}",
            include_str!("view.wgsl"),
            paint,
            anim_src,
            state_src,
            body
        );
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        let groups_with_state = [Some(layout), Some(texture_layout), state_layout];
        let groups: &[Option<&wgpu::BindGroupLayout>] = if state_layout.is_some() {
            &groups_with_state
        } else {
            &groups_with_state[..2]
        };
        let pipeline_layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: groups,
                immediate_size: 0,
            });
        let fx_layout = wgpu::VertexBufferLayout {
            array_stride: 16,
            // 网格与字形逐顶点（不实例化），其余逐实例。
            step_mode: if matches!(kind, PipelineKind::Mesh | PipelineKind::Glyphs) {
                wgpu::VertexStepMode::Vertex
            } else {
                wgpu::VertexStepMode::Instance
            },
            attributes: &anim::FX_ATTRS,
        };
        let with_fx = [Some(buffer.clone()), Some(fx_layout)];
        let plain = [Some(buffer)];
        let buffers: &[Option<wgpu::VertexBufferLayout<'_>>] = if kind == PipelineKind::Blit {
            &[]
        } else if anim {
            &with_fx
        } else {
            &plain
        };
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(if anim { "vs_anim" } else { "vs_main" }),
                    buffers,
                    compilation_options: Default::default(),
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: self.sample_count,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.target_format,
                        // 与 egui-wgpu 相同的预乘 alpha 混合（模糊直接替换）。
                        blend: (kind != PipelineKind::Blur).then_some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    /// 视图统一变量与 bind group（每个场景一个；每帧只需 `queue.write_buffer` 32 B）。
    pub fn view_bind_group(&self, view: ViewUniform) -> (wgpu::Buffer, wgpu::BindGroup) {
        let layout = {
            let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
            self.bind_group_layout(&mut p)
        };
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("eguichart view"),
                contents: bytemuck::bytes_of(&view),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("eguichart view"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        (buffer, bind_group)
    }

    /// 上传一块网格（后台线程可调用）。
    pub fn upload_mesh(&self, mesh: &Mesh) -> GpuMesh {
        let vertices = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("eguichart vertices"),
                contents: bytemuck::cast_slice(&mesh.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let indices = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("eguichart indices"),
                contents: bytemuck::cast_slice(&mesh.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
        GpuMesh {
            vertices,
            indices,
            index_count: mesh.indices.len() as u32,
        }
    }

    /// 离屏画网格并读回 RGBA8（headless 测试、GPU / CPU 对照）。`size_points` × `ppp` 是像素尺寸；
    /// `clear` 是底色（不预乘的 sRGB）。
    pub fn render_meshes(
        &self,
        meshes: &[Mesh],
        size_points: [f32; 2],
        ppp: f32,
        clear: [u8; 4],
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let (w, h) = (
            (size_points[0] * ppp).round().max(1.0) as u32,
            (size_points[1] * ppp).round().max(1.0) as u32,
        );
        let pipeline = self.pipeline(PipelineKind::Mesh);
        let (_uniform, bind_group) = self.view_bind_group(ViewUniform::identity(size_points, ppp));
        let paint = self.empty_paint_bind_group();
        let null_state = state::null_bind_group(self);
        let uploaded: Vec<GpuMesh> = meshes
            .iter()
            .filter(|m| !m.indices.is_empty())
            .map(|m| self.upload_mesh(m))
            .collect();
        let rgba = self.render_offscreen([w, h], clear, |encoder, view| {
            let mut pass = clear_pass(encoder, view, clear);
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_bind_group(1, &paint, &[]);
            pass.set_bind_group(2, &null_state, &[]);
            for m in &uploaded {
                pass.set_vertex_buffer(0, m.vertices.slice(..));
                pass.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..m.index_count, 0, 0..1);
            }
            Vec::new()
        })?;
        Ok((w, h, rgba))
    }

    /// 离屏画一帧并读回 RGBA8：`record` 往 encoder 里录制（目标纹理是 `view`，格式 [`ChartGpu::target_format`]），
    /// 返回需要先提交的命令（egui-wgpu `update_buffers` 的结果）。
    pub fn render_offscreen(
        &self,
        [w, h]: [u32; 2],
        _clear: [u8; 4],
        record: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::TextureView) -> Vec<wgpu::CommandBuffer>,
    ) -> Result<Vec<u8>, String> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("eguichart offscreen"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let row = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("eguichart readback"),
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("eguichart offscreen"),
            });
        let before = record(&mut encoder, &view);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue
            .submit(before.into_iter().chain([encoder.finish()]));
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("poll: {e}"))?;
        rx.recv()
            .map_err(|e| format!("map_async: {e}"))?
            .map_err(|e| format!("map_async: {e}"))?;
        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("get_mapped_range: {e}"))?;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let start = (y * row) as usize;
            out.extend_from_slice(&data[start..start + (w * 4) as usize]);
        }
        drop(data);
        readback.unmap();
        if matches!(
            self.target_format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            for px in out.chunks_exact_mut(4) {
                px.swap(0, 2);
            }
        }
        Ok(out)
    }
}

/// 开一个清成 `clear`（不预乘的 sRGB）的渲染 pass。
pub fn clear_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    clear: [u8; 4],
) -> wgpu::RenderPass<'e> {
    let c = clear.map(|v| f64::from(v) / 255.0);
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("eguichart offscreen"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: c[0] * c[3],
                    g: c[1] * c[3],
                    b: c[2] * c[3],
                    a: c[3],
                }),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// 着色器源文的着色变体（[`PipelineKind::PaintedPoints`]）：以 `// @unpainted` 结尾的行删掉，
/// `// @painted: ` 开头（缩进之后）的行去掉这个前缀。原文本身就是不着色的版本（变体行只是注释）。
/// 例：`"  a; // @unpainted\n  // @painted: b;\n"` → `"  b;\n"`。
fn painted_variant(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for line in src.lines() {
        if line.trim_end().ends_with("// @unpainted") {
            continue;
        }
        let body = line.trim_start();
        match body.strip_prefix("// @painted: ") {
            Some(code) => {
                out.push_str(&line[..line.len() - body.len()]);
                out.push_str(code);
            }
            None => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

const MESH_ATTRS: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32];
const GLYPH_ATTRS: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32, 3 => Uint32];
const POINT_ATTRS: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32, 2 => Float32, 3 => Uint32, 4 => Uint32, 5 => Uint32
];
const SEGMENT_ATTRS: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x2, 4 => Float32, 5 => Uint32, 6 => Uint32,
    7 => Uint32
];

const RECT_ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32, 4 => Uint32, 5 => Uint32, 6 => Uint32
];
const SECTOR_ATTRS: [wgpu::VertexAttribute; 9] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x4, 4 => Float32, 5 => Float32,
    6 => Uint32, 7 => Uint32, 8 => Uint32
];

const SHADOW_ATTRS: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32, 4 => Uint32
];
const COMPOSITE_ATTRS: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Uint32, 4 => Float32, 5 => Uint32
];
const BLUR_ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32x2, 2 => Float32, 3 => Uint32
];

const TRAIL_ATTRS: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Uint32, 4 => Uint32, 5 => Uint32
];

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
