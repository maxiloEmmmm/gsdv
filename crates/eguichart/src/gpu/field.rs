//! GPU 像素场（[`crate::field`]：密度、G2 heatmap）。
//!
//! 场所在的层总是走层缓存（[`super::scene`]）：缓存失效、要重画这一层时，先在一张临时浮点纹理（图表大小，
//! 物理像素）里**累积**——密度：每个点一个 `PointList` 顶点，加法混合；heatmap：每个点一个径向模板四边形，
//! `src + dst (1 − src)` 混合——再在层缓存的 pass 里**着色**（`fs_resolve`：方框核求和 + 传递函数，
//! 或 256 色色带）。临时纹理在提交后释放；静止帧只贴层缓存，滚动不重画，resize 期间拉伸贴图。
//!
//! 累积纹理：设备有 `FLOAT32_BLENDABLE` 时用 `R32Float` / `Rgba32Float`（计数精确到 2²⁴），否则 `R16Float` /
//! `Rgba16Float`（每个像素计数到 2048 后不再增长，log 传递函数下差别很小）。

use super::ChartGpu;
use crate::field::{Field, FieldKind, Transfer};
use std::sync::{Arc, OnceLock};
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

/// 像素场的 pipeline（每个 [`ChartGpu`] 一份，第一次用到时编译）。
pub(crate) struct FieldPipelines {
    accum_layout: wgpu::BindGroupLayout,
    resolve_layout: wgpu::BindGroupLayout,
    density_multi: wgpu::RenderPipeline,
    density_single: wgpu::RenderPipeline,
    heat: wgpu::RenderPipeline,
    resolve: wgpu::RenderPipeline,
    multi_format: wgpu::TextureFormat,
    single_format: wgpu::TextureFormat,
}

/// 场的 pipeline 缓存（[`ChartGpu`] 持有）。
pub(crate) type FieldCache = Arc<OnceLock<Arc<FieldPipelines>>>;

impl ChartGpu {
    /// 累积纹理用 32 位浮点（设备能混合 32 位浮点时）。
    pub fn field_f32(&self) -> bool {
        self.device
            .features()
            .contains(wgpu::Features::FLOAT32_BLENDABLE)
    }

    pub(crate) fn field_pipelines(&self) -> Arc<FieldPipelines> {
        self.fields
            .get_or_init(|| Arc::new(self.build_field_pipelines()))
            .clone()
    }

    fn build_field_pipelines(&self) -> FieldPipelines {
        let device = &self.device;
        let f32_ok = self.field_f32();
        let (multi_format, single_format) = if f32_ok {
            (
                wgpu::TextureFormat::Rgba32Float,
                wgpu::TextureFormat::R32Float,
            )
        } else {
            (
                wgpu::TextureFormat::Rgba16Float,
                wgpu::TextureFormat::R16Float,
            )
        };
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
        let accum_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("eguichart field accumulate"),
            entries: &[
                uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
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
            ],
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
        let accum = layout(&accum_layout);
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        // a + b(1 − a)：G2 heatmap 的 source-over 只看 alpha。
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrc,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = |label: &str,
                        layout: &wgpu::PipelineLayout,
                        vs: &str,
                        fs: &str,
                        buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
                        topology: wgpu::PrimitiveTopology,
                        format: wgpu::TextureFormat,
                        blend: wgpu::BlendState,
                        samples: u32| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    buffers,
                    compilation_options: Default::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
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
        let point_buffer = [Some(wgpu::VertexBufferLayout {
            array_stride: 4,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Unorm16x2,
                offset: 0,
                shader_location: 0,
            }],
        })];
        let heat_buffer = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<HeatInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32, 2 => Float32],
        })];
        let additive = wgpu::BlendState {
            color: add,
            alpha: add,
        };
        let density_multi = pipeline(
            "eguichart density",
            &accum,
            "vs_density",
            "fs_count",
            &point_buffer,
            wgpu::PrimitiveTopology::PointList,
            multi_format,
            additive,
            1,
        );
        let density_single = pipeline(
            "eguichart density (count)",
            &accum,
            "vs_density",
            "fs_count",
            &point_buffer,
            wgpu::PrimitiveTopology::PointList,
            single_format,
            additive,
            1,
        );
        let heat = pipeline(
            "eguichart heatmap",
            &accum,
            "vs_heat",
            "fs_heat",
            &heat_buffer,
            wgpu::PrimitiveTopology::TriangleList,
            wgpu::TextureFormat::R16Float,
            wgpu::BlendState {
                color: over,
                alpha: over,
            },
            1,
        );
        // 着色画进层缓存（与 egui 相同的预乘 alpha 混合）。
        let resolve = pipeline(
            "eguichart field resolve",
            &layout(&resolve_layout),
            "vs_resolve",
            "fs_resolve",
            &[],
            wgpu::PrimitiveTopology::TriangleList,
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
            1,
        );
        FieldPipelines {
            accum_layout,
            resolve_layout,
            density_multi,
            density_single,
            heat,
            resolve,
            multi_format,
            single_format,
        }
    }
}

/// 上传好的一个场（后台创建；累积纹理在缓存重画时临时分配）。
pub(crate) struct GpuField {
    /// 0 密度单类别、1 密度多类别、2 heatmap。
    kind: u32,
    vertices: wgpu::Buffer,
    /// 密度：每个类别的顶点范围（实例号 = 类别）；heatmap：一段，实例范围。
    ranges: Vec<std::ops::Range<u32>>,
    acc_bind: wgpu::BindGroup,
    resolve_uniform: wgpu::Buffer,
    pipelines: Arc<FieldPipelines>,
    /// 上传的字节数。
    pub bytes: u64,
}

impl GpuField {
    /// 上传（任意线程）。`ppp` 是构建时的像素比（密度的归一化分母在这里按它算）。
    pub(crate) fn upload(gpu: &ChartGpu, field: &Field, ppp: f32) -> Option<GpuField> {
        if field.is_empty() {
            return None;
        }
        let device = &gpu.device;
        let pipelines = gpu.field_pipelines();
        let g = crate::field::grid(field.rect, ppp);
        let grid_rect = [
            g[0] as f32 / ppp,
            g[1] as f32 / ppp,
            g[2] as f32 / ppp,
            g[3] as f32 / ppp,
        ];
        let mut resolve: Vec<u32> = Vec::with_capacity(1040);
        let f = |v: f32| v.to_bits();
        resolve.extend(grid_rect.map(f));
        let (kind, vertices, ranges, colors, inner) = match &field.kind {
            FieldKind::Density(d) => {
                let kind = if d.single() { 0 } else { 1 };
                let max = crate::field::density_max(d, field.rect, ppp);
                let transfer = match d.transfer {
                    Transfer::Log => 0u32,
                    Transfer::Linear => 1,
                };
                resolve.extend([kind, d.kernel(ppp) as u32, f(max), transfer]);
                let c = d.classes.first().map_or(egui::Color32::GRAY, |c| c.1);
                resolve.extend(rgba(c).map(f));
                resolve.extend([d.opacity, crate::field::MIN_ALPHA, 0.0, 0.0].map(f));
                resolve.extend(std::iter::repeat_n(0u32, 1024));
                let mut ranges = Vec::new();
                let mut start = 0u32;
                let mut colors: Vec<[f32; 4]> = Vec::new();
                for &(end, color) in &d.classes {
                    ranges.push(start..end);
                    colors.push(rgba(color));
                    start = end;
                }
                let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("eguichart density points"),
                    contents: bytemuck::cast_slice(&d.pos),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                (kind, vertices, ranges, colors, 0.0)
            }
            FieldKind::Heat(h) => {
                resolve.extend([2u32, 0, 0, 0]);
                resolve.extend([0u32; 4]);
                let gopa = if h.gradient_opacity { 1.0 } else { 0.0 };
                resolve.extend([h.opacity, h.min_opacity, h.max_opacity, gopa].map(f));
                for c in &h.palette {
                    resolve.extend(c.map(|v| f(f32::from(v) / 255.0)));
                }
                resolve.resize(1040, 0);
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
                let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("eguichart heatmap points"),
                    contents: bytemuck::cast_slice(&inst),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                (
                    2,
                    vertices,
                    vec![0..inst.len() as u32],
                    vec![[0.0; 4]],
                    h.inner,
                )
            }
        };
        let acc: [f32; 8] = [
            field.rect.min.x,
            field.rect.min.y,
            field.rect.width(),
            field.rect.height(),
            if kind == 0 { 1.0 } else { 0.0 },
            inner,
            0.0,
            0.0,
        ];
        let acc_uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("eguichart field accumulate"),
            contents: bytemuck::cast_slice(&acc),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let colors_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("eguichart field classes"),
            contents: bytemuck::cast_slice(&colors),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let acc_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("eguichart field accumulate"),
            layout: &pipelines.accum_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: acc_uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: colors_buf.as_entire_binding(),
                },
            ],
        });
        let resolve_uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("eguichart field resolve"),
            contents: bytemuck::cast_slice(&resolve),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bytes = vertices.size() + colors_buf.size() + resolve_uniform.size() + 32;
        Some(GpuField {
            kind,
            vertices,
            ranges,
            acc_bind,
            resolve_uniform,
            pipelines,
            bytes,
        })
    }

    /// 在 `encoder` 里累积（层缓存重画前；`view` 是层缓存的视图 bind group），返回着色用的 bind group
    /// （持有临时累积纹理，提交后随 bind group 释放）。
    pub(crate) fn accumulate(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::BindGroup,
        px: [u32; 2],
    ) -> wgpu::BindGroup {
        let p = &self.pipelines;
        let format = match self.kind {
            0 => p.single_format,
            1 => p.multi_format,
            _ => wgpu::TextureFormat::R16Float,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("eguichart field counts"),
            size: wgpu::Extent3d {
                width: px[0].max(1),
                height: px[1].max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let target = texture.create_view(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("eguichart field accumulate"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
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
            pass.set_pipeline(match self.kind {
                0 => &p.density_single,
                1 => &p.density_multi,
                _ => &p.heat,
            });
            pass.set_bind_group(0, view, &[]);
            pass.set_bind_group(1, &self.acc_bind, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            if self.kind == 2 {
                for r in &self.ranges {
                    pass.draw(0..6, r.clone());
                }
            } else {
                for (class, r) in self.ranges.iter().enumerate() {
                    if !r.is_empty() {
                        pass.draw(r.clone(), class as u32..class as u32 + 1);
                    }
                }
            }
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("eguichart field resolve"),
            layout: &p.resolve_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&target),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.resolve_uniform.as_entire_binding(),
                },
            ],
        })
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
