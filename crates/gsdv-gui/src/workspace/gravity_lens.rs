//! 哈基米黑洞透镜：wgpu 全屏后处理。
//!
//! 透镜是一个 `reads_backdrop` 的 egui-wgpu paint callback（gsdv 补丁版 egui-wgpu，见
//! `vendor/egui-wgpu/README.md`）：painter 先把它之前画的所有 UI 渲染进离屏 backdrop 纹理，
//! 再开新的 render pass，由透镜把扭曲后的整屏画到 surface；它之后的形状（哈基米本身、
//! 喵喵气泡）照常画在上面。效果与原来 glow 版"拷贝当前 framebuffer 再扭曲"一致：同一帧、
//! 无延迟，扭曲的是底下真实的 UI。

use eframe::egui;
use eframe::egui_wgpu::{self, BackdropTexture, CallbackResources, ScreenDescriptor};
use eframe::wgpu;

/// 哈基米黑洞透镜每帧的绘制参数。
#[derive(Clone, Copy, Debug)]
pub(crate) struct GravityLensPaint {
    /// 透镜作用的矩形（egui 逻辑坐标）；必须覆盖整个屏幕，见 `reads_backdrop` 的约定。
    pub rect: egui::Rect,
    /// 透镜中心（egui 逻辑坐标）。
    pub center: egui::Pos2,
    /// 透镜影响半径，单位是 egui 逻辑点。
    pub radius: f32,
    /// 当前动画时间，单位秒。
    pub time_seconds: f32,
}

/// 构造放进 egui painter 的透镜回调。
pub(crate) fn gravity_lens_callback(lens: GravityLensPaint) -> egui::PaintCallback {
    egui_wgpu::Callback::new_paint_callback(lens.rect, GravityLensCallback { lens })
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

fn uniform_bytes(values: &[f32; 12]) -> [u8; 48] {
    let mut bytes = [0_u8; 48];
    for (chunk, value) in bytes.chunks_exact_mut(4).zip(values) {
        chunk.copy_from_slice(&value.to_ne_bytes());
    }
    bytes
}

/// 一帧的透镜回调。
struct GravityLensCallback {
    lens: GravityLensPaint,
}

/// 跨帧复用的 GPU 资源，放在 egui-wgpu 的 `callback_resources` 里，首次使用时创建。
struct GravityLensResources {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
    format: wgpu::TextureFormat,
    /// 绑定当前 backdrop 的 bind group 及其 backdrop 代数。
    bind_group: Option<(u64, wgpu::BindGroup)>,
}

impl GravityLensResources {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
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
            multisample: wgpu::MultisampleState::default(),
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
            format,
            bind_group: None,
        }
    }

    /// 保证 bind group 指向当前 backdrop。
    fn bind_backdrop(&mut self, device: &wgpu::Device, backdrop: &BackdropTexture) {
        if self
            .bind_group
            .as_ref()
            .is_some_and(|(generation, _)| *generation == backdrop.generation)
        {
            return;
        }
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gsdv gravity lens"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&backdrop.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.bind_group = Some((backdrop.generation, bind_group));
    }
}

impl egui_wgpu::CallbackTrait for GravityLensCallback {
    fn reads_backdrop(&self) -> bool {
        true
    }

    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(backdrop) = resources.remove::<BackdropTexture>() else {
            return Vec::new();
        };
        let stale = resources
            .get::<GravityLensResources>()
            .is_some_and(|lens| lens.format != backdrop.format);
        if stale {
            resources.remove::<GravityLensResources>();
        }
        let lens = resources
            .entry::<GravityLensResources>()
            .or_insert_with(|| GravityLensResources::new(device, backdrop.format));
        lens.bind_backdrop(device, &backdrop);
        queue.write_buffer(
            &lens.uniform,
            0,
            &uniform_bytes(&lens_uniform(&self.lens, screen_descriptor)),
        );
        resources.insert(backdrop);
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(lens) = resources.get::<GravityLensResources>() else {
            return;
        };
        let Some((_, bind_group)) = &lens.bind_group else {
            return;
        };
        render_pass.set_pipeline(&lens.pipeline);
        render_pass.set_bind_group(0, bind_group, &[]);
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
