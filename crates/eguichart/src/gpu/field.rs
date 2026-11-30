//! GPU 像素场（[`crate::field`]：密度、G2 heatmap）。
//!
//! 场所在的层总是走层缓存（[`super::scene`]）：缓存失效、要重画这一层时先**累积**——
//!
//! - 密度：计算着色器（`density_bin.wgsl`）每个点一个调用，`atomicAdd` 进图表大小（物理像素）的 u32 计数
//!   buffer；多类别时同时加类别颜色（0..255 定点）。比 `PointList` + 加法混合快得多（docs/eguichart-gpu-design.md
//!   §2.15），计数精确，与 CPU 参照同一个公式；
//! - heatmap：每个点一个径向模板四边形，`src + dst (1 − src)` 混合进 R16F 纹理（点少、面积大，光栅更合适）；
//!
//! 再在层缓存的 pass 里**着色**（`fs_resolve`：行前缀和上的圆盘核求和 + 传递函数，或 256 色色带）。累积用的 buffer /
//! 纹理是临时的，提交后释放；静止帧只贴层缓存，滚动不重画，resize 期间拉伸贴图。

use super::ChartGpu;
use crate::field::{Field, FieldKind, Transfer};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

/// heatmap 实例（16 B；`field.wgsl` 的 `HeatInst`）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct HeatInstance {
    /// 圆心（局部坐标）。
    pub center: [f32; 2],
    /// 半径。
    pub radius: f32,
    /// 强度。
    pub alpha: f32,
}

/// `Resolve` 统一变量的 u32 个数（`field.wgsl`）。
const RESOLVE_WORDS: usize = 20 + 1024;

/// 每个计算工作组的调用数（`density_bin.wgsl`）。
const BIN_GROUP: u32 = 256;

/// 像素场的 pipeline（每个 [`ChartGpu`] 一份，第一次用到时编译）。
pub(crate) struct FieldPipelines {
    accum_layout: wgpu::BindGroupLayout,
    resolve_layout: wgpu::BindGroupLayout,
    bin_layout: wgpu::BindGroupLayout,
    bin: wgpu::ComputePipeline,
    bin_prefix: wgpu::ComputePipeline,
    bin_max: wgpu::ComputePipeline,
    max_layout: wgpu::BindGroupLayout,
    heat: wgpu::RenderPipeline,
    resolve: wgpu::RenderPipeline,
    /// heatmap 着色时占位的计数 buffer、密度着色时占位的纹理。
    dummy_buffer: wgpu::Buffer,
    dummy_view: wgpu::TextureView,
}

/// 场的 pipeline 缓存（[`ChartGpu`] 持有）。
pub(crate) type FieldCache = Arc<OnceLock<Arc<FieldPipelines>>>;

impl ChartGpu {
    pub(crate) fn field_pipelines(&self) -> Arc<FieldPipelines> {
        self.fields
            .get_or_init(|| Arc::new(self.build_field_pipelines()))
            .clone()
    }

    fn build_field_pipelines(&self) -> FieldPipelines {
        let device = &self.device;
        let uniform = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let storage = |binding, visibility, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let accum_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("eguichart heatmap accumulate"),
            entries: &[uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let resolve_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("eguichart field resolve"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                uniform(1, wgpu::ShaderStages::VERTEX_FRAGMENT),
                storage(2, wgpu::ShaderStages::FRAGMENT, true),
            ],
        });
        let cs = wgpu::ShaderStages::COMPUTE;
        let bin_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("eguichart density bin"),
            entries: &[
                uniform(0, cs),
                storage(1, cs, true),
                storage(2, cs, true),
                storage(3, cs, true),
                storage(4, cs, false),
                storage(5, cs, false),
            ],
        });
        let bin_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("eguichart density bin"),
            source: wgpu::ShaderSource::Wgsl(include_str!("density_bin.wgsl").into()),
        });
        let bin_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("eguichart density bin"),
            bind_group_layouts: &[Some(&bin_layout)],
            immediate_size: 0,
        });
        let bin = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("eguichart density bin"),
            layout: Some(&bin_pipeline_layout),
            module: &bin_module,
            entry_point: Some("cs_bin"),
            compilation_options: Default::default(),
            cache: None,
        });
        let bin_prefix = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("eguichart density row prefix"),
            layout: Some(&bin_pipeline_layout),
            module: &bin_module,
            entry_point: Some("cs_prefix"),
            compilation_options: Default::default(),
            cache: None,
        });
        let max_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("eguichart density max"),
            entries: &[uniform(0, cs), storage(1, cs, true), storage(2, cs, false)],
        });
        let max_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("eguichart density max"),
            source: wgpu::ShaderSource::Wgsl(include_str!("density_max.wgsl").into()),
        });
        let bin_max = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("eguichart density max"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("eguichart density max"),
                    bind_group_layouts: &[Some(&max_layout)],
                    immediate_size: 0,
                }),
            ),
            module: &max_module,
            entry_point: Some("cs_max"),
            compilation_options: Default::default(),
            cache: None,
        });
        let view_layout = self.view_layout();
        let source = format!(
            "{}\n{}",
            include_str!("view.wgsl"),
            include_str!("field.wgsl")
        );
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("eguichart field"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let layout = |group1: &wgpu::BindGroupLayout| {
            let groups = [Some(&view_layout), Some(group1)];
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("eguichart field"),
                bind_group_layouts: &groups,
                immediate_size: 0,
            })
        };
        let pipeline = |label: &str,
                        layout: &wgpu::PipelineLayout,
                        vs: &str,
                        fs: &str,
                        buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
                        format: wgpu::TextureFormat,
                        blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    buffers,
                    compilation_options: Default::default(),
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let heat_buffer = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<HeatInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32, 2 => Float32],
        })];
        // a + b(1 − a)：G2 heatmap 的 source-over 只看 alpha。
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrc,
            operation: wgpu::BlendOperation::Add,
        };
        let heat = pipeline(
            "eguichart heatmap",
            &layout(&accum_layout),
            "vs_heat",
            "fs_heat",
            &heat_buffer,
            wgpu::TextureFormat::R16Float,
            wgpu::BlendState {
                color: over,
                alpha: over,
            },
        );
        // 着色画进层缓存（与 egui 相同的预乘 alpha 混合）。
        let resolve = pipeline(
            "eguichart field resolve",
            &layout(&resolve_layout),
            "vs_resolve",
            "fs_resolve",
            &[],
            self.target_format,
            wgpu::BlendState {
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
            },
        );
        let dummy_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("eguichart field dummy"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let dummy_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("eguichart field dummy"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        FieldPipelines {
            accum_layout,
            resolve_layout,
            bin_layout,
            bin,
            bin_prefix,
            bin_max,
            max_layout,
            heat,
            resolve,
            dummy_buffer,
            dummy_view,
        }
    }
}

/// 场的数据（GPU 侧）。
enum Data {
    /// 密度：点（unorm16x2 打包成 u32）、类别的结束下标、类别颜色。
    Density {
        pos: wgpu::Buffer,
        ends: wgpu::Buffer,
        colors: wgpu::Buffer,
        total: u32,
        classes: u32,
        multi: bool,
        rect: [f32; 4],
        ppp: f32,
        kernel: i32,
    },
    /// heatmap：实例与累积 pass 的统一变量。
    Heat {
        instances: wgpu::Buffer,
        count: u32,
        acc_bind: wgpu::BindGroup,
    },
}

/// 上传好的一个场（后台创建）。累积用的 buffer / 纹理、bind group 第一次重画层缓存时分配并留在 [`GpuField::scratch`]
/// 里（尺寸不变时之后的重画只 `clear_buffer`，§2.20；之前每次交互状态变化都重新分配）；超过
/// [`FIELD_SCRATCH_KEEP`] 的临时分配、用完释放。
pub(crate) struct GpuField {
    data: Data,
    resolve_uniform: wgpu::Buffer,
    pipelines: Arc<FieldPipelines>,
    /// 上传的字节数。
    pub bytes: u64,
    scratch: Mutex<Option<Scratch>>,
}

/// 常驻的累积 buffer 上限（字节）：更大的（4K 屏上的多类密度图）每次重画临时分配。
pub(crate) const FIELD_SCRATCH_KEEP: u64 = 32 << 20;

/// 累积的临时资源（按层缓存的物理尺寸）。
struct Scratch {
    px: [u32; 2],
    kind: ScratchKind,
    /// 着色用的 bind group。
    resolve: wgpu::BindGroup,
    bytes: u64,
}

enum ScratchKind {
    Density {
        counts: wgpu::Buffer,
        sums: wgpu::Buffer,
        max_out: wgpu::Buffer,
        /// 每段点的分箱 bind group 与工作组数。
        bins: Vec<(wgpu::BindGroup, u32, u32)>,
        /// 前缀和 / 最大值 pass 的 bind group 与工作组数（前缀和按行）。
        prefix: wgpu::BindGroup,
        rows: u32,
        max: wgpu::BindGroup,
        max_groups: (u32, u32),
        cells: u64,
        // 统一变量 buffer 由 bind group 持有。
    },
    Heat {
        target: wgpu::TextureView,
    },
}

impl GpuField {
    /// 上传（任意线程）。`ppp` 是构建时的像素比，`px` 是层缓存的物理尺寸（累积的范围；密度的归一化分母
    /// 也在这里按它们算）。
    pub(crate) fn upload(
        gpu: &ChartGpu,
        field: &Field,
        ppp: f32,
        px: [u32; 2],
    ) -> Option<GpuField> {
        if field.is_empty() {
            return None;
        }
        let device = &gpu.device;
        let pipelines = gpu.field_pipelines();
        let g = crate::field::grid(field.rect, ppp);
        let f = |v: f32| v.to_bits();
        let mut resolve: Vec<u32> = Vec::with_capacity(RESOLVE_WORDS);
        resolve.extend(
            [
                g[0] as f32 / ppp,
                g[1] as f32 / ppp,
                g[2] as f32 / ppp,
                g[3] as f32 / ppp,
            ]
            .map(f),
        );
        let max_binding = device.limits().max_storage_buffer_binding_size;
        let (data, extra) = match &field.kind {
            FieldKind::Density(d) => {
                // 多类别的计数 buffer 每像素 16 B：超出单个绑定的上限（4K 以上）时只计数、用第一类的颜色。
                let multi = !d.single() && u64::from(px[0]) * u64::from(px[1]) * 16 <= max_binding;
                let transfer = match d.transfer {
                    Transfer::Log => 0u32,
                    Transfer::Linear => 1,
                };
                // 归一化分母在 GPU 上算（`cs_max`），这里占位。
                resolve.extend([u32::from(multi), d.kernel(ppp) as u32, 0, transfer]);
                let c = d.classes.first().map_or(egui::Color32::GRAY, |c| c.1);
                resolve.extend(rgba(c).map(f));
                resolve.extend([d.opacity, crate::field::MIN_ALPHA, 0.0, 0.0].map(f));
                let cells = u64::from(px[0]) * u64::from(px[1]) * if multi { 4 } else { 1 };
                resolve.extend([px[0], px[1], cells as u32, 0]);
                resolve.resize(RESOLVE_WORDS, 0);
                let storage = |label, contents: &[u8]| {
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(label),
                        contents,
                        usage: wgpu::BufferUsages::STORAGE,
                    })
                };
                let ends: Vec<u32> = d.classes.iter().map(|c| c.0).collect();
                let colors: Vec<[f32; 4]> = d.classes.iter().map(|c| rgba(c.1)).collect();
                let data = Data::Density {
                    pos: storage("eguichart density points", bytemuck::cast_slice(&d.pos)),
                    ends: storage("eguichart density classes", bytemuck::cast_slice(&ends)),
                    colors: storage("eguichart density colors", bytemuck::cast_slice(&colors)),
                    total: d.pos.len() as u32,
                    classes: ends.len() as u32,
                    multi,
                    rect: [
                        field.rect.min.x,
                        field.rect.min.y,
                        field.rect.width(),
                        field.rect.height(),
                    ],
                    ppp,
                    kernel: d.kernel(ppp),
                };
                (data, (ends.len() * 20) as u64)
            }
            FieldKind::Heat(h) => {
                resolve.extend([2u32, 0, 0, 0]);
                resolve.extend([0u32; 4]);
                let gopa = if h.gradient_opacity { 1.0 } else { 0.0 };
                resolve.extend([h.opacity, h.min_opacity, h.max_opacity, gopa].map(f));
                resolve.extend([px[0], px[1], 0, 0]);
                for c in &h.palette {
                    resolve.extend(c.map(|v| f(f32::from(v) / 255.0)));
                }
                resolve.resize(RESOLVE_WORDS, 0);
                let inst: Vec<HeatInstance> = h
                    .pts
                    .iter()
                    .zip(&h.radius)
                    .zip(&h.alpha)
                    .map(|((p, &radius), &alpha)| HeatInstance {
                        center: *p,
                        radius,
                        alpha,
                    })
                    .collect();
                let instances = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("eguichart heatmap points"),
                    contents: bytemuck::cast_slice(&inst),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let acc = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("eguichart heatmap accumulate"),
                    contents: bytemuck::cast_slice(&[h.inner, 0.0, 0.0, 0.0]),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let acc_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("eguichart heatmap accumulate"),
                    layout: &pipelines.accum_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: acc.as_entire_binding(),
                    }],
                });
                let data = Data::Heat {
                    instances,
                    count: inst.len() as u32,
                    acc_bind,
                };
                (data, 16)
            }
        };
        let resolve_uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("eguichart field resolve"),
            contents: bytemuck::cast_slice(&resolve),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bytes = match &data {
            Data::Density { pos, .. } => pos.size(),
            Data::Heat { instances, .. } => instances.size(),
        } + resolve_uniform.size()
            + extra;
        Some(GpuField {
            data,
            resolve_uniform,
            pipelines,
            bytes,
            scratch: Mutex::new(None),
        })
    }

    /// 在 `encoder` 里累积（层缓存重画前；`view` 是层缓存的视图 bind group，`px` 是层缓存的物理尺寸），
    /// 返回着色用的 bind group。
    pub(crate) fn accumulate(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::BindGroup,
        px: [u32; 2],
    ) -> wgpu::BindGroup {
        let mut slot = self.scratch.lock().unwrap_or_else(|e| e.into_inner());
        let reuse = slot.as_ref().is_some_and(|s| s.px == px);
        let scratch = if reuse {
            let s = slot.take().expect("checked");
            if let ScratchKind::Density { counts, sums, .. } = &s.kind {
                encoder.clear_buffer(counts, 0, None);
                // `sums` 不用清：`cs_prefix` 每格都重写，最后一格（归一化分母）从 `max_out` 复制过来。
                let _ = sums;
            }
            s
        } else {
            *slot = None;
            self.scratch_for(device, px)
        };
        let p = &self.pipelines;
        match (&scratch.kind, &self.data) {
            (
                ScratchKind::Density {
                    sums,
                    max_out,
                    bins,
                    prefix,
                    rows,
                    max,
                    max_groups,
                    cells,
                    ..
                },
                _,
            ) => {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("eguichart density bin"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&p.bin);
                for (bind, gx, gy) in bins {
                    pass.set_bind_group(0, bind, &[]);
                    pass.dispatch_workgroups(*gx, *gy, 1);
                }
                // cs_prefix：每行每通道一个工作组。
                pass.set_bind_group(0, prefix, &[]);
                pass.set_pipeline(&p.bin_prefix);
                pass.dispatch_workgroups((*rows).min(65_535), rows.div_ceil(65_535), 1);
                drop(pass);
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("eguichart density max"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&p.bin_max);
                pass.set_bind_group(0, max, &[]);
                pass.dispatch_workgroups(max_groups.0, max_groups.1, 1);
                drop(pass);
                encoder.copy_buffer_to_buffer(max_out, 0, sums, cells * 4, 4);
            }
            (
                ScratchKind::Heat { target },
                Data::Heat {
                    instances,
                    count,
                    acc_bind,
                },
            ) => {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("eguichart heatmap accumulate"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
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
                pass.set_pipeline(&p.heat);
                pass.set_bind_group(0, view, &[]);
                pass.set_bind_group(1, acc_bind, &[]);
                pass.set_vertex_buffer(0, instances.slice(..));
                pass.draw(0..6, 0..*count);
            }
            (ScratchKind::Heat { .. }, _) => {}
        }
        let resolve = scratch.resolve.clone();
        if scratch.bytes <= FIELD_SCRATCH_KEEP {
            *slot = Some(scratch);
        } else {
            // 太大：随命令提交后释放（bind group 持有它们，提交完成前不会真正释放）。
            drop(scratch);
        }
        resolve
    }

    /// 常驻的累积资源字节数（测试、诊断）。
    #[allow(dead_code)]
    pub(crate) fn scratch_bytes(&self) -> u64 {
        self.scratch
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map_or(0, |s| s.bytes)
    }

    /// 分配累积资源（buffer 由 wgpu 清零，统一变量按尺寸写好）。
    fn scratch_for(&self, device: &wgpu::Device, px: [u32; 2]) -> Scratch {
        let p = &self.pipelines;
        let (w, h) = (px[0].max(1), px[1].max(1));
        let resolve_bind = |texture: &wgpu::TextureView, counts: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("eguichart field resolve"),
                layout: &p.resolve_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(texture),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.resolve_uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: counts.as_entire_binding(),
                    },
                ],
            })
        };
        match &self.data {
            Data::Density {
                pos,
                ends,
                colors,
                total,
                classes,
                multi,
                rect,
                ppp,
                kernel,
            } => {
                let cells = u64::from(w) * u64::from(h) * if *multi { 4 } else { 1 };
                // 新 buffer 由 wgpu 清零。
                let counts = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("eguichart density counts"),
                    size: cells * 4 + 4,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                // 每行的前缀和（`cs_prefix`；着色与 `cs_max` 一行两次读取）；最后一个 u32 是归一化分母。
                let sums = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("eguichart density row sums"),
                    size: cells * 4 + 4,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                // 点 buffer 超过单个绑定的上限时分段（每段的偏移按 256 B 对齐）。
                let limit = device.limits().max_storage_buffer_binding_size / 4;
                let chunk = ((limit / 64) * 64).min(u64::from(u32::MAX)) as u32;
                let mut base = 0u32;
                let mut bins = Vec::new();
                while base < *total {
                    let n = (*total - base).min(chunk);
                    let groups = n.div_ceil(BIN_GROUP);
                    let gx = groups.min(65_535);
                    let gy = groups.div_ceil(gx);
                    let words: [u32; 16] = [
                        rect[0].to_bits(),
                        rect[1].to_bits(),
                        rect[2].to_bits(),
                        rect[3].to_bits(),
                        w,
                        h,
                        ppp.to_bits(),
                        u32::from(*multi),
                        n,
                        *classes,
                        base,
                        gx,
                        *kernel as u32,
                        cells as u32,
                        0,
                        0,
                    ];
                    let ub = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("eguichart density bin"),
                        contents: bytemuck::cast_slice(&words),
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("eguichart density bin"),
                        layout: &p.bin_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: ub.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: pos,
                                    offset: u64::from(base) * 4,
                                    size: std::num::NonZeroU64::new(u64::from(n) * 4),
                                }),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: ends.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: colors.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: counts.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: sums.as_entire_binding(),
                            },
                        ],
                    });
                    bins.push((bind, gx, gy));
                    base += n;
                }
                // 行前缀和（`cs_prefix`）与归一化分母（`cs_max`：每个像素的圆盘和取最大，一个像素一个调用）。
                let pixels = w * h;
                let groups = pixels.div_ceil(BIN_GROUP);
                let gx = groups.min(65_535);
                let words: [u32; 16] = [
                    0,
                    0,
                    0,
                    0,
                    w,
                    h,
                    ppp.to_bits(),
                    u32::from(*multi),
                    pixels,
                    *classes,
                    0,
                    gx,
                    *kernel as u32,
                    cells as u32,
                    0,
                    0,
                ];
                let ub = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("eguichart density max"),
                    contents: bytemuck::cast_slice(&words),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let first = u64::from((*total).min(chunk).max(1)) * 4;
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("eguichart density max"),
                    layout: &p.bin_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: ub.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: pos,
                                offset: 0,
                                size: std::num::NonZeroU64::new(first.min(pos.size())),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: ends.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: colors.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: counts.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: sums.as_entire_binding(),
                        },
                    ],
                });
                let rows = h * if *multi { 4 } else { 1 };
                // 归一化分母：行前缀和只读绑定（普通读取），结果复制到 sums 的最后一个 u32（着色读它）。
                let max_out = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("eguichart density max"),
                    size: 4,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                });
                let max_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("eguichart density max"),
                    layout: &p.max_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: ub.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: sums.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: max_out.as_entire_binding(),
                        },
                    ],
                });
                let resolve = resolve_bind(&p.dummy_view, &sums);
                let bytes = counts.size() + sums.size();
                Scratch {
                    px,
                    resolve,
                    bytes,
                    kind: ScratchKind::Density {
                        counts,
                        sums,
                        max_out,
                        bins,
                        prefix: bind,
                        rows,
                        max: max_bind,
                        // cs_max 按 16 × 16 的像素块分组：块内相邻像素读同几行前缀和，共用缓存
                        // （一维按行 256 个一组时每个调用的 2k + 1 行几乎不与组内别的调用共用）。
                        max_groups: (w.div_ceil(16), h.div_ceil(16)),
                        cells,
                    },
                }
            }
            Data::Heat { .. } => {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("eguichart heatmap alpha"),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R16Float,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                let target = texture.create_view(&Default::default());
                let resolve = resolve_bind(&target, &p.dummy_buffer);
                Scratch {
                    px,
                    resolve,
                    bytes: u64::from(w) * u64::from(h) * 2,
                    kind: ScratchKind::Heat { target },
                }
            }
        }
    }

    /// 着色（层缓存的 pass 里；`resolve` 是 [`GpuField::accumulate`] 的结果）。
    pub(crate) fn resolve(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: &wgpu::BindGroup,
        resolve: &wgpu::BindGroup,
    ) {
        pass.set_pipeline(&self.pipelines.resolve);
        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(1, resolve, &[]);
        pass.draw(0..6, 0..1);
    }
}

/// 颜色 → 未预乘 RGBA（0..1）。
fn rgba(c: egui::Color32) -> [f32; 4] {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    [r, g, b, a].map(|v| f32::from(v) / 255.0)
}
