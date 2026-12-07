//! 番茄钟黑洞透镜。根窗口的 output_hook 把透镜之前的图形画入 GPU 纹理，
//! 由 eframe 在同帧合成透镜与前景。

use eframe::egui;
use eframe::egui_wgpu::{self, CallbackResources, ScreenDescriptor};
use eframe::wgpu;

/// 哈基米黑洞透镜每帧的绘制参数。
#[derive(Clone, Copy, Debug)]
pub(crate) struct GravityLensPaint {
    /// 透镜作用的矩形（egui 逻辑坐标）；覆盖整个窗口。
    pub rect: egui::Rect,
    /// 透镜中心（egui 逻辑坐标）。
    pub center: egui::Pos2,
    /// 透镜影响半径，单位是 egui 逻辑点。
    pub radius: f32,
    /// 当前动画时间，单位秒。
    pub time_seconds: f32,
}

/// 在图形队列中标记透镜位置。例如背景、标记、猫 → 合成时只扭曲背景。
pub(crate) fn gravity_lens_callback(lens: GravityLensPaint) -> egui::PaintCallback {
    egui::PaintCallback {
        rect: lens.rect,
        callback: std::sync::Arc::new(lens),
    }
}

/// 透镜 uniform（std140 布局，48 字节）。
///
/// 坐标都是物理像素，y 向下（wgpu 纹理原点在左上，不需要 glow 版的 y 翻转）。
fn lens_uniform(lens: &GravityLensPaint, screen: &ScreenDescriptor) -> [f32; 12] {
    let ppp = screen.pixels_per_point;
    let rect_min = [
        (lens.rect.min.x * ppp).round(),
        (lens.rect.min.y * ppp).round(),
    ];
    let rect_max = [
        (lens.rect.max.x * ppp).round(),
        (lens.rect.max.y * ppp).round(),
    ];
    [
        screen.size_in_pixels[0] as f32,
        screen.size_in_pixels[1] as f32,
        rect_min[0],
        rect_min[1],
        (rect_max[0] - rect_min[0]).max(1.0),
        (rect_max[1] - rect_min[1]).max(1.0),
        (lens.center.x - lens.rect.min.x) * ppp,
        (lens.center.y - lens.rect.min.y) * ppp,
        lens.radius * ppp,
        lens.time_seconds,
        0.0,
        0.0,
    ]
}

/// 将着色器的十二个 f32 参数编码为 GPU uniform。例如 12 个零 → 48 个零字节。
fn uniform_bytes(values: &[f32; 12]) -> [u8; 48] {
    let mut bytes = [0_u8; 48];
    for (chunk, value) in bytes.chunks_exact_mut(4).zip(values) {
        chunk.copy_from_slice(&value.to_ne_bytes());
    }
    bytes
}

/// 窗口级透镜，复用 eframe 当前的渲染器、字形图集与回调资源。
pub(super) struct LensRenderer {
    /// 与窗口共享的设备和渲染器。
    state: egui_wgpu::RenderState,
    /// 与窗口 render pass 一致的采样数。
    samples: u32,
    /// 首次出现透镜时创建的管线。
    resources: Option<GravityLensResources>,
    /// 休息期间保留同尺寸的背景纹理。
    target: Option<LensTarget>,
}

impl LensRenderer {
    /// 从 eframe 的启动配置接入。例如 multisampling=0 → 单采样。
    pub(super) fn new(state: egui_wgpu::RenderState, samples: u32) -> Self {
        Self {
            state,
            samples: samples.max(1),
            resources: None,
            target: None,
        }
    }

    /// 在透镜标记处分开同一帧的图形。例如背景、标记、猫 → 离屏背景 + 窗口透镜、猫。
    pub(super) fn compose(
        &mut self,
        ctx: &egui::Context,
        output: &mut egui::FullOutput,
        active: bool,
        clear: [f32; 4],
    ) {
        if !active {
            self.target = None;
            return;
        }
        let Some((index, lens)) = output.shapes.iter().enumerate().find_map(|(index, shape)| {
            let egui::Shape::Callback(callback) = &shape.shape else {
                return None;
            };
            Some((
                index,
                *callback.callback.downcast_ref::<GravityLensPaint>()?,
            ))
        }) else {
            self.target = None;
            return;
        };
        let ppp = output.pixels_per_point;
        let extent = ctx.input(|input| input.viewport_rect().size()) * ppp;
        let size = [extent.x.round() as u32, extent.y.round() as u32];
        if size.contains(&0) {
            return;
        }
        let state = &self.state;
        let res = self.resources.get_or_insert_with(|| {
            GravityLensResources::new(&state.device, state.target_format, self.samples)
        });
        let target = self
            .target
            .take()
            .filter(|t| t.view.texture().width() == size[0] && t.view.texture().height() == size[1])
            .unwrap_or_else(|| LensTarget::new(state, res, size, self.samples));
        let screen = ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: ppp,
        };
        let foreground = output.shapes.split_off(index);
        let background = std::mem::replace(&mut output.shapes, foreground);
        let primitives = ctx.tessellate(background, ppp);
        let mut renderer = state.renderer.write();
        for (id, deltas) in output.textures_delta.set.drain() {
            for delta in deltas {
                renderer.update_texture(&state.device, &state.queue, id, &delta);
            }
        }
        let mut encoder = state.device.create_command_encoder(&Default::default());
        let commands = renderer.update_buffers(
            &state.device,
            &state.queue,
            &mut encoder,
            &primitives,
            &screen,
        );
        let attachment = wgpu::RenderPassColorAttachment {
            view: target.msaa.as_ref().unwrap_or(&target.view),
            resolve_target: target.msaa.as_ref().map(|_| &target.view),
            depth_slice: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: clear[0].into(),
                    g: clear[1].into(),
                    b: clear[2].into(),
                    a: clear[3].into(),
                }),
                store: wgpu::StoreOp::Store,
            },
        };
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("pomodoro background"),
                    color_attachments: &[Some(attachment)],
                    ..Default::default()
                })
                .forget_lifetime();
            renderer.render(&mut pass, &primitives, &screen);
        }
        // eframe 会复用同一组顶点缓冲，先提交背景，确保后续上传不会覆盖这一遍的数据。
        state
            .queue
            .submit(commands.into_iter().chain([encoder.finish()]));
        state.queue.write_buffer(
            &res.uniform,
            0,
            &uniform_bytes(&lens_uniform(&lens, &screen)),
        );
        output.shapes[0].shape = egui_wgpu::Callback::new_paint_callback(
            lens.rect,
            GravityLensCallback {
                pipeline: res.pipeline.clone(),
                bind_group: target.bind_group.clone(),
            },
        )
        .into();
        self.target = Some(target);
    }
}

/// 尺寸相关的资源。窗口缩放时同时替换纹理和对应的绑定。
struct LensTarget {
    /// 透镜读取的背景。
    view: wgpu::TextureView,
    /// 宿主启用 MSAA 时的多采样附件。
    msaa: Option<wgpu::TextureView>,
    /// 背景与透镜 uniform 的绑定。
    bind_group: wgpu::BindGroup,
}

impl LensTarget {
    /// 为当前物理尺寸建立纹理。例如 1600×1200 → 同分辨率背景。
    fn new(
        state: &egui_wgpu::RenderState,
        res: &GravityLensResources,
        size: [u32; 2],
        samples: u32,
    ) -> Self {
        let descriptor = wgpu::TextureDescriptor {
            label: Some("pomodoro background"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: state.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        };
        let view = state
            .device
            .create_texture(&descriptor)
            .create_view(&Default::default());
        let msaa = (samples > 1).then(|| {
            state
                .device
                .create_texture(&wgpu::TextureDescriptor {
                    sample_count: samples,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    ..descriptor
                })
                .create_view(&Default::default())
        });
        let bind_group = res.bind_backdrop(&state.device, &view);
        Self {
            view,
            msaa,
            bind_group,
        }
    }
}

/// 窗口 render pass 中的全屏透镜。
struct GravityLensCallback {
    /// GPU 扭曲管线。
    pipeline: wgpu::RenderPipeline,
    /// 当前帧的背景和参数。
    bind_group: wgpu::BindGroup,
}

/// 跨帧复用的透镜资源。
struct GravityLensResources {
    /// 与窗口输出格式、采样数一致的管线。
    pipeline: wgpu::RenderPipeline,
    /// 透镜参数与背景的绑定布局。
    layout: wgpu::BindGroupLayout,
    /// 双线性采样器。
    sampler: wgpu::Sampler,
    /// 当前帧的中心、半径和时间。
    uniform: wgpu::Buffer,
}

impl GravityLensResources {
    /// 为宿主 render pass 创建管线。例如四倍采样窗口 → 四倍采样透镜。
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, samples: u32) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gsdv gravity lens"),
            source: wgpu::ShaderSource::Wgsl(GRAVITY_LENS_WGSL.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gsdv gravity lens"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gsdv gravity lens"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gsdv gravity lens"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // 透镜写满整个目标：替换，不混合（glow 版输出 alpha=1 的预乘混合，等价）。
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: samples,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("gsdv gravity lens"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gsdv gravity lens"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            sampler,
            uniform,
        }
    }

    /// 将当前背景纹理绑定到透镜。例如窗口调整尺寸 → 绑定新 view。
    fn bind_backdrop(&self, device: &wgpu::Device, view: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gsdv gravity lens"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
}

impl egui_wgpu::CallbackTrait for GravityLensCallback {
    /// 在窗口 pass 绘制同帧背景。例如休息帧 → 全屏扭曲。
    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        _resources: &CallbackResources,
    ) {
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, &self.bind_group, &[]);
        render_pass.draw(0..3, 0..1);
    }
}

/// 与原 glow 版 GLSL 相同的扭曲；坐标改为 y 向下，所以切向量取 `(r.y, -r.x)`
/// （glow 版在 y 向上坐标里用 `(-r.y, r.x)`，两者是屏幕上的同一个旋转方向）。
const GRAVITY_LENS_WGSL: &str = r#"
struct Lens {
    screen_size: vec2<f32>,
    rect_min: vec2<f32>,
    rect_size: vec2<f32>,
    center: vec2<f32>,
    radius: f32,
    time: f32,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> lens: Lens;
@group(0) @binding(1) var backdrop: texture_2d<f32>;
@group(0) @binding(2) var backdrop_sampler: sampler;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // 覆盖 viewport 的单个大三角形。
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

fn sample_rect(pos: vec2<f32>) -> vec3<f32> {
    let clamped = clamp(pos, vec2<f32>(0.0), lens.rect_size);
    let uv = (lens.rect_min + clamped) / lens.screen_size;
    return textureSampleLevel(backdrop, backdrop_sampler, uv, 0.0).rgb;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let pos = frag.xy - lens.rect_min;
    let delta = pos - lens.center;
    let dist = length(delta);
    if (dist <= 0.5) {
        return vec4<f32>(sample_rect(pos), 1.0);
    }

    let radius_factor = max(1.0 - dist / lens.radius, 0.0);
    let edge_fade = 1.0 - smoothstep(lens.radius * 0.68, lens.radius, dist);
    let gravity = pow(radius_factor, 0.58) * edge_fade;
    let radial = delta / dist;
    let tangent = vec2<f32>(radial.y, -radial.x);
    let pulse = sin(lens.time * 1.4 + dist * 0.03) * 0.04;
    let pull = gravity * 104.0;
    let swirl = (gravity * 2.8 + pulse) * 34.0;
    let sample_pos = pos + radial * pull + tangent * swirl;
    // 只输出扭曲结果，不混回原图（否则边缘会叠出原线和扭曲线）。
    return vec4<f32>(sample_rect(sample_pos), 1.0);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lens_uniform_uses_physical_pixels_with_top_left_origin() {
        let lens = GravityLensPaint {
            rect: egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0)),
            center: egui::pos2(100.0, 50.0),
            radius: 200.0,
            time_seconds: 1.5,
        };
        let screen = ScreenDescriptor {
            size_in_pixels: [1600, 1200],
            pixels_per_point: 2.0,
        };
        let uniform = lens_uniform(&lens, &screen);
        assert_eq!(&uniform[0..6], &[1600.0, 1200.0, 0.0, 0.0, 1600.0, 1200.0]);
        // 中心不做 y 翻转：wgpu 纹理与 egui 都是左上原点。
        assert_eq!(&uniform[6..10], &[200.0, 100.0, 400.0, 1.5]);
    }

    #[test]
    fn gravity_lens_shader_is_valid_wgsl() {
        let module = naga::front::wgsl::parse_str(GRAVITY_LENS_WGSL).expect("lens WGSL parses");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("lens WGSL validates");
    }
}
