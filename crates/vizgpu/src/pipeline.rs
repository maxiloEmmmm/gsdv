//! pipeline 与 bind group 布局的缓存（第一次用到时编译）。
//!
//! 每条渲染 pipeline 的着色器源文 = `view.wgsl`（group 0 视图变换）+ `paint.wgsl`（group 1 颜料表）+
//! `anim.wgsl` / `state.wgsl`（可动画的种类：效果 buffer、group 2 交互状态）+ 种类自己的源文。绑定约定：
//!
//! | group | 内容 |
//! |---|---|
//! | 0 | [`crate::ViewUniform`]（32 B） |
//! | 1 | 颜料表（[`crate::paint::PaintTable::upload`]），层缓存贴图 / 合成 / 模糊是源纹理 + 采样器 |
//! | 2 | 交互状态（[`VizGpu::state_layout`]；没有状态时 [`VizGpu::null_state`]） |
//!
//! 顶点 buffer 0 是实例（[`crate::instance`]），动画变体的 buffer 1 是逐实例的 16 B 效果（[`FX_ATTRS`]）。

use crate::context::VizGpu;
use egui::epaint::Vertex;
use std::collections::HashMap;

/// 视图变换的着色器源文（group 0 的 `View` 与 `to_clip`）：画家自己的 pipeline（例如 eguichart 的像素场）拼在
/// 自己的源文前面，与这里的 pipeline 用同一个 [`crate::ViewUniform`]。
pub const VIEW_WGSL: &str = include_str!("shaders/view.wgsl");

/// 效果 buffer 的顶点属性（`vs_anim` 的 `@location(15)`；`anim.wgsl`）。
pub const FX_ATTRS: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![15 => Float32x4];

/// 有动画变体（`vs_anim`）与交互状态（group 2）的 pipeline。
///
/// 例：`animatable(PipelineKind::Points)` → `true`；`animatable(PipelineKind::Blit)` → `false`。
pub fn animatable(kind: PipelineKind) -> bool {
    matches!(
        kind,
        PipelineKind::Mesh
            | PipelineKind::Points
            | PipelineKind::PaintedPoints
            | PipelineKind::Segments
            | PipelineKind::Rects
            | PipelineKind::Sectors
            | PipelineKind::Trails
            | PipelineKind::Glyphs
    )
}

/// pipeline 种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PipelineKind {
    /// 顶点色三角形（egui 顶点格式，逻辑像素坐标）。
    Mesh,
    /// 点标记：实例化四边形 + SDF（[`crate::instance::PointInstance`]）。
    Points,
    /// 线段：实例化四边形，斜接连接与端头（[`crate::instance::SegmentInstance`]）。
    Segments,
    /// 层缓存纹理贴回屏幕（预乘 alpha）。
    Blit,
    /// 圆角矩形：实例化四边形 + SDF（[`crate::instance::RectInstance`]）。
    Rects,
    /// 扇形 / 扇环：实例化四边形 + SDF（[`crate::instance::SectorInstance`]）。
    Sectors,
    /// trail（变宽线）段：实例化四边形 + SDF（[`crate::instance::TrailInstance`]）。
    Trails,
    /// 解析式模糊阴影：矩形 / 圆角矩形 / 圆（[`crate::instance::ShadowInstance`]）。
    Shadows,
    /// 效果图集合成：阴影染色、透明组整体乘 opacity（[`crate::instance::CompositeInstance`]，group 1 = 图集）。
    Composite,
    /// 效果图集的可分离高斯模糊（[`crate::instance::BlurInstance`]，group 1 = 源纹理，不混合）。
    Blur,
    /// 带相对颜料的点标记（与 `Points` 同一种实例；片元按点中心查渐变 / 图案，§2.24）。单独的
    /// pipeline，`Points` 的片元一个字都不变。
    PaintedPoints,
    /// 着色文字：字形三角形（[`crate::instance::GlyphVertex`]），覆盖率取自颜料的图片图集，颜色逐像素查颜料（§2.24）。
    Glyphs,
}

/// pipeline 缓存的键。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PipelineKey {
    /// 种类。
    kind: PipelineKind,
    /// 渲染目标格式。
    format: wgpu::TextureFormat,
    /// MSAA 采样数。
    samples: u32,
    /// 动画变体（`vs_anim` 入口，多一个效果 buffer；[`crate::anim`]）。
    anim: bool,
}

/// 每个 [`VizGpu`] 一份的缓存（克隆共用）。
#[derive(Default)]
pub(crate) struct Pipelines {
    /// 视图统一变量的布局（group 0）。
    layout: Option<wgpu::BindGroupLayout>,
    /// 源纹理 + 采样器的布局（层缓存贴图、合成、模糊的 group 1）。
    texture_layout: Option<wgpu::BindGroupLayout>,
    /// 颜料表的布局（group 1）。
    paint_layout: Option<wgpu::BindGroupLayout>,
    /// 空颜料表的 bind group。
    empty_paint: Option<wgpu::BindGroup>,
    /// 已编译的渲染 pipeline。
    map: HashMap<PipelineKey, wgpu::RenderPipeline>,
    /// 动画插值的计算 pipeline 与它的 bind group 布局（[`crate::anim`]）。
    pub(crate) anim_mix: Option<(wgpu::ComputePipeline, wgpu::BindGroupLayout)>,
    /// 动画中按当前包围盒重算颜料记录的计算 pipeline 与 bind group 布局（`anim_paint.wgsl`，§2.22）。
    pub(crate) anim_paint: Option<(wgpu::ComputePipeline, wgpu::BindGroupLayout)>,
    /// 交互状态的 bind group 布局（group 2；`state.wgsl`）。
    state_layout: Option<wgpu::BindGroupLayout>,
    /// 没有状态的场景用的空状态 bind group（由画家建好后存入，[`VizGpu::set_null_state`]）。
    null_state: Option<wgpu::BindGroup>,
}

impl VizGpu {
    /// 视图统一变量的布局（调用方已持锁）。例：第一次 → 新建并缓存，之后 → 同一个布局的克隆。
    pub(crate) fn bind_group_layout(&self, p: &mut Pipelines) -> wgpu::BindGroupLayout {
        p.layout
            .get_or_insert_with(|| {
                self.device
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("vizgpu view"),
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

    /// 交互状态的 bind group 布局（group 2：图元号、图元记录、动态状态、槽样式、全局；`state.wgsl`）。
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
                        label: Some("vizgpu state"),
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

    /// 缓存的空状态 bind group（group 2 的占位）。例：还没 [`VizGpu::set_null_state`] → `None`。
    pub fn null_state(&self) -> Option<wgpu::BindGroup> {
        self.pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .null_state
            .clone()
    }

    /// 存入空状态 bind group（之后 [`VizGpu::null_state`] 返回它）。例：`set_null_state(b)` → `null_state() == Some(b)`。
    pub fn set_null_state(&self, b: wgpu::BindGroup) {
        self.pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .null_state = Some(b);
    }

    /// 视图统一变量的 bind group 布局（group 0）。
    pub fn view_layout(&self) -> wgpu::BindGroupLayout {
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
                        label: Some("vizgpu layer cache"),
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
                        label: Some("vizgpu paint"),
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
            label: Some("vizgpu paint"),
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
        let (bind, _, _) = crate::paint::PaintTable::default().upload(self, false);
        self.pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .empty_paint = Some(bind.clone());
        bind
    }

    /// 取（第一次时编译）pipeline。编译较慢，应在后台线程先调用一次（[`VizGpu::warm_up`]）。
    pub fn pipeline(&self, kind: PipelineKind) -> wgpu::RenderPipeline {
        self.pipeline_variant(kind, false)
    }

    /// 动画变体（P6）：顶点入口 `vs_anim`，第二个 buffer 是逐实例（网格逐顶点）的效果（[`crate::anim`]）。
    /// 只有网格、点、线段、矩形、扇形、trail 有；其余种类返回静止 pipeline。
    pub fn pipeline_anim(&self, kind: PipelineKind) -> wgpu::RenderPipeline {
        self.pipeline_variant(kind, animatable(kind))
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
        let state_layout = animatable(kind).then(|| self.state_layout());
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
                "vizgpu blit",
                include_str!("shaders/blit.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: 0,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[],
                },
            ),
            PipelineKind::Mesh => (
                "vizgpu mesh",
                include_str!("shaders/mesh.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &MESH_ATTRS,
                },
            ),
            PipelineKind::Points | PipelineKind::PaintedPoints => (
                if kind == PipelineKind::Points {
                    "vizgpu points"
                } else {
                    "vizgpu painted points"
                },
                include_str!("shaders/points.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<crate::instance::PointInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &POINT_ATTRS,
                },
            ),
            PipelineKind::Glyphs => (
                "vizgpu glyphs",
                include_str!("shaders/glyphs.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<crate::instance::GlyphVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &GLYPH_ATTRS,
                },
            ),
            PipelineKind::Rects => (
                "vizgpu rects",
                include_str!("shaders/rects.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<crate::instance::RectInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &RECT_ATTRS,
                },
            ),
            PipelineKind::Sectors => (
                "vizgpu sectors",
                include_str!("shaders/sectors.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<crate::instance::SectorInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &SECTOR_ATTRS,
                },
            ),
            PipelineKind::Trails => (
                "vizgpu trails",
                include_str!("shaders/trails.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<crate::instance::TrailInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &TRAIL_ATTRS,
                },
            ),
            PipelineKind::Shadows => (
                "vizgpu shadows",
                include_str!("shaders/shadows.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<crate::instance::ShadowInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &SHADOW_ATTRS,
                },
            ),
            PipelineKind::Composite => (
                "vizgpu composite",
                include_str!("shaders/composite.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<crate::instance::CompositeInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &COMPOSITE_ATTRS,
                },
            ),
            PipelineKind::Blur => (
                "vizgpu blur",
                include_str!("shaders/blur.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<crate::instance::BlurInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &BLUR_ATTRS,
                },
            ),
            PipelineKind::Segments => (
                "vizgpu segments",
                include_str!("shaders/segments.wgsl"),
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<crate::instance::SegmentInstance>() as u64,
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
            include_str!("shaders/paint.wgsl")
        };
        // 网格、点、线段、矩形、扇形、trail 的片元都按动画效果丢弃（静止 pipeline 的效果是 0）。
        let anim_src = if animatable(kind) {
            include_str!("shaders/anim.wgsl")
        } else {
            ""
        };
        // 同一组 pipeline 按交互状态改颜色、线宽、位置（group 2；state.wgsl）。
        let state_src = if animatable(kind) {
            include_str!("shaders/state.wgsl")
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
            include_str!("shaders/view.wgsl"),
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
            attributes: &FX_ATTRS,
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
