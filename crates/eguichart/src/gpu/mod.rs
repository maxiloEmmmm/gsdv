//! GPU 后端的基础设施（feature `gpu`）：[`ChartGpu`] 持有 wgpu device / queue 与 pipeline 缓存。
//!
//! - 应用里由 egui-wgpu 的 `RenderState` 创建（[`ChartGpu::from_render_state`]），与 egui 共用同一个
//!   device / queue；测试、基准里由 [`ChartGpu::headless`] 不开窗口直接拿 adapter。
//! - 选卡规则与 gsdv 相同：`PowerPreference::HighPerformance`，独显 → 集显 → 软件 adapter。
//! - pipeline 第一次用到时编译（这台机器每条约 45 ms），之后缓存；编译和上传都可以在后台线程做
//!   （wgpu 的 `Device` / `Queue` 是 `Send + Sync`，克隆只是引用计数）。
//!
//! P0 只有一条顶点色三角形 pipeline（[`PipelineKind::Mesh`]），用于 headless 骨架、上传基准，
//! 以及以后把 CPU 细分的网格直接放进 GPU buffer。点 / 线 / 矩形等 SDF pipeline 从 P2 起加在这里。
//! 设计见 `docs/eguichart-gpu-design.md` §3、§5.2。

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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PipelineKey {
    kind: PipelineKind,
    format: wgpu::TextureFormat,
    samples: u32,
}

#[derive(Default)]
struct Pipelines {
    layout: Option<wgpu::BindGroupLayout>,
    map: HashMap<PipelineKey, wgpu::RenderPipeline>,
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

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ScreenUniform {
    size_points: [f32; 2],
    _pad: [f32; 2],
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
            device,
            queue,
            info,
            target_format,
            sample_count: sample_count.max(1),
            pipelines: Arc::default(),
        }
    }

    /// 与 egui-wgpu 共用 device / queue（eframe 的 `CreationContext::wgpu_render_state`）。O(1)，不编译 pipeline。
    pub fn from_render_state(render_state: &egui_wgpu::RenderState) -> ChartGpu {
        ChartGpu::new(
            render_state.device.clone(),
            render_state.queue.clone(),
            render_state.adapter.get_info(),
            render_state.target_format,
            1,
        )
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
            (device_rank(info.device_type), backend_rank(info.backend))
        });
        let adapter = adapters.swap_remove(0);
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("eguichart headless"),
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
                        label: Some("eguichart screen"),
                        entries: &[wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::VERTEX,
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

    /// 取（第一次时编译）pipeline。编译较慢，应在后台线程先调用一次（[`ChartGpu::warm_up`]）。
    pub fn pipeline(&self, kind: PipelineKind) -> wgpu::RenderPipeline {
        let key = PipelineKey {
            kind,
            format: self.target_format,
            samples: self.sample_count,
        };
        let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pipeline) = p.map.get(&key) {
            return pipeline.clone();
        }
        let layout = self.bind_group_layout(&mut p);
        let pipeline = match kind {
            PipelineKind::Mesh => self.mesh_pipeline(&layout),
        };
        p.map.insert(key, pipeline.clone());
        pipeline
    }

    /// 编译全部 pipeline（后台调用；之后 UI 线程取缓存）。
    pub fn warm_up(&self) {
        self.pipeline(PipelineKind::Mesh);
    }

    fn mesh_pipeline(&self, layout: &wgpu::BindGroupLayout) -> wgpu::RenderPipeline {
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("eguichart mesh"),
                source: wgpu::ShaderSource::Wgsl(include_str!("mesh.wgsl").into()),
            });
        let pipeline_layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("eguichart mesh"),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("eguichart mesh"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32],
                    })],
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
                        // 与 egui-wgpu 相同的预乘 alpha 混合。
                        blend: Some(wgpu::BlendState {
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

    /// 逻辑尺寸的统一变量与 bind group（每个绘制区一个；改尺寸只需 `queue.write_buffer`）。
    pub fn screen_bind_group(&self, size_points: [f32; 2]) -> (wgpu::Buffer, wgpu::BindGroup) {
        let layout = {
            let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
            self.bind_group_layout(&mut p)
        };
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("eguichart screen"),
                contents: bytemuck::bytes_of(&ScreenUniform {
                    size_points,
                    _pad: [0.0; 2],
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("eguichart screen"),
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
        let pipeline = self.pipeline(PipelineKind::Mesh);
        let (_uniform, bind_group) = self.screen_bind_group(size_points);
        let uploaded: Vec<GpuMesh> = meshes
            .iter()
            .filter(|m| !m.indices.is_empty())
            .map(|m| self.upload_mesh(m))
            .collect();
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
        {
            let c = clear.map(|v| f64::from(v) / 255.0);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("eguichart offscreen"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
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
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            for m in &uploaded {
                pass.set_vertex_buffer(0, m.vertices.slice(..));
                pass.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..m.index_count, 0, 0..1);
            }
        }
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
        self.queue.submit([encoder.finish()]);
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
        Ok((w, h, out))
    }
}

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
