//! GPU 场景：把 [`SceneIr`] 编译成常驻 GPU buffer（后台线程），UI 线程每帧只录制绘制命令。
//!
//! 图元按能力分流（docs/eguichart-gpu-design.md §7.1 P2）：
//!
//! | 图元 | 去向 |
//! |---|---|
//! | 点标记（[`Prim::Markers`]，全部 G2 point shape）、圆（[`Prim::Circle`]） | 点 SDF pipeline（实例化） |
//! | 折线 / 线段（[`Prim::Stroke`]：mark 的线、轴线、网格线、刻度线）| 线段 pipeline（实例化，斜接连接、端头；虚线在后台切段） |
//! | 其余几何（多边形、矩形、渐变、预细分网格；P3 起换成 SDF） | 后台用 CPU 路径（[`TessSink`]）细分，网格 pipeline 画 |
//! | 文字、图片、宿主形状 | egui 形状（[`SceneLayer::Shapes`]），和 GPU 层按原顺序交替提交 |
//!
//! 几何存的是图表局部坐标；滚动、resize 拉伸、缩放平移只改 32 B 的视图统一变量（[`super::ViewUniform`]）。

use super::{ChartGpu, PipelineKind, ViewUniform};
use crate::canvas::{Cap, LineStyle, Output, TessSink, dash_path};
use crate::scene::{Marker, MarkerShape, Prim, SceneIr, Sink};
use crate::text::{Fonts, TextMetrics};
use egui::epaint::{Mesh, TextureId};
use egui::{Color32, Pos2, Rect, Shape, Vec2};
use std::ops::Range;
use std::sync::Mutex;
use termchart::image::ImageStore;
use wgpu::util::DeviceExt;

/// 点标记实例（28 B；`points.wgsl` 的 `Inst`）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PointInstance {
    /// 圆心（局部坐标）。
    pub center: [f32; 2],
    /// 半径。
    pub radius: f32,
    /// 描边宽度（没有描边时 0）。
    pub stroke_width: f32,
    /// 填充（预乘 sRGB，`r | g << 8 | b << 16 | a << 24`；没有填充时 0）。
    pub fill: u32,
    /// 描边颜色。
    pub stroke: u32,
    /// 形状（[`MarkerShape`] 的值）。
    pub shape: u32,
}

/// 线段实例（48 B；`segments.wgsl` 的 `Inst`）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SegmentInstance {
    /// 起点。
    pub a: [f32; 2],
    /// 终点。
    pub b: [f32; 2],
    /// 前一点（没有时等于起点）。
    pub prev: [f32; 2],
    /// 后一点（没有时等于终点）。
    pub next: [f32; 2],
    /// 线宽。
    pub width: f32,
    /// 颜色。
    pub color: u32,
    /// bit0 有前一段，bit1 有后一段，bit2-3 起点端头，bit4-5 终点端头（0 butt，1 round，2 square）。
    pub flags: u32,
    /// 对齐。
    pub _pad: u32,
}

/// 预乘 sRGB 颜色打包成 u32（与 egui `Vertex::color` 相同的字节序）。
pub fn pack(c: Color32) -> u32 {
    u32::from_le_bytes(c.to_array())
}

/// 一次绘制。
#[derive(Clone, Debug, PartialEq)]
enum Draw {
    /// 点实例范围。
    Points(Range<u32>),
    /// 线段实例范围。
    Segments(Range<u32>),
    /// 网格索引范围。
    Mesh(Range<u32>),
}

#[derive(Clone, Debug)]
struct Item {
    clip: Rect,
    draw: Draw,
}

/// 场景的一层：GPU 绘制（一次 paint 回调），或 egui 形状（`ChartScene::output` 的下标范围）。
#[derive(Clone, Debug, PartialEq)]
pub enum SceneLayer {
    /// GPU 绘制（内部下标范围）。
    Gpu(Range<usize>),
    /// egui 形状（`output` 的下标范围）。
    Shapes(Range<usize>),
}

/// 后台编译好的 CPU 侧数据（还没上传）。
#[derive(Default)]
pub struct GpuSceneData {
    points: Vec<PointInstance>,
    segments: Vec<SegmentInstance>,
    mesh: Mesh,
    items: Vec<Item>,
    /// 层（按绘制顺序）。
    pub layers: Vec<SceneLayer>,
    /// egui 形状（文字、图片；局部坐标）。
    pub shapes: Output,
}

impl GpuSceneData {
    /// 点实例数。
    pub fn point_count(&self) -> usize {
        self.points.len()
    }
    /// 线段实例数。
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }
    /// 网格顶点数。
    pub fn mesh_vertices(&self) -> usize {
        self.mesh.vertices.len()
    }
    /// GPU 层数（一层一次 paint 回调）。
    pub fn gpu_layers(&self) -> usize {
        self.layers
            .iter()
            .filter(|l| matches!(l, SceneLayer::Gpu(_)))
            .count()
    }
}

/// 把 IR 编译成 [`GpuSceneData`]（任意线程）。
pub fn compile(
    ir: &SceneIr,
    fonts: &dyn Fonts,
    metrics: TextMetrics,
    ppp: f32,
    images: Option<&ImageStore>,
) -> GpuSceneData {
    let mut tess = TessSink::new(fonts, metrics, ppp, ir.base_clip);
    tess.images = images;
    let mut c = Compiler {
        tess,
        clip: ir.base_clip,
        alpha: 1.0,
        data: GpuSceneData::default(),
    };
    for prim in &ir.prims {
        match prim {
            Prim::Clip(r) => {
                c.tess.set_clip(*r);
                c.clip = *r;
            }
            Prim::Alpha(a) => {
                Sink::set_alpha(&mut c.tess, *a);
                c.alpha = *a;
            }
            Prim::Markers(list) => {
                c.drain();
                for m in list {
                    c.marker(m);
                }
            }
            Prim::Circle {
                center,
                radius,
                fill,
                stroke,
            } => {
                c.drain();
                c.marker(&Marker {
                    shape: MarkerShape::Circle,
                    center: *center,
                    radius: *radius,
                    fill: *fill,
                    stroke: *stroke,
                });
            }
            Prim::Stroke { pts, closed, style } => {
                c.drain();
                c.stroke(pts, *closed, style);
            }
            other => crate::scene::replay_prim(other, &mut c.tess),
        }
    }
    c.drain();
    c.data
}

struct Compiler<'a> {
    tess: TessSink<'a>,
    clip: Rect,
    alpha: f32,
    data: GpuSceneData,
}

impl Compiler<'_> {
    fn a(&self, c: Color32) -> Color32 {
        if self.alpha >= 1.0 {
            c
        } else {
            c.gamma_multiply(self.alpha.max(0.0))
        }
    }

    /// CPU 细分器里积攒的形状：几何网格进 GPU 网格 buffer，文字 / 图片进 egui 形状层。
    fn drain(&mut self) {
        for (clip, shape) in self.tess.take_output() {
            match shape {
                Shape::Mesh(m) if m.texture_id == TextureId::default() => {
                    let start = self.data.mesh.indices.len() as u32;
                    self.data.mesh.append_ref(&m);
                    let end = self.data.mesh.indices.len() as u32;
                    if end > start {
                        self.push_item(clip, Draw::Mesh(start..end));
                    }
                }
                shape => self.push_shape(clip, shape),
            }
        }
    }

    fn push_shape(&mut self, clip: Rect, shape: Shape) {
        let i = self.data.shapes.len();
        self.data.shapes.push((clip, shape));
        match self.data.layers.last_mut() {
            Some(SceneLayer::Shapes(r)) => r.end = i + 1,
            _ => self.data.layers.push(SceneLayer::Shapes(i..i + 1)),
        }
    }

    fn push_item(&mut self, clip: Rect, draw: Draw) {
        if let (Some(SceneLayer::Gpu(_)), Some(last)) =
            (self.data.layers.last(), self.data.items.last_mut())
            && last.clip == clip
        {
            match (&mut last.draw, &draw) {
                (Draw::Points(a), Draw::Points(b))
                | (Draw::Segments(a), Draw::Segments(b))
                | (Draw::Mesh(a), Draw::Mesh(b))
                    if a.end == b.start =>
                {
                    a.end = b.end;
                    return;
                }
                _ => {}
            }
        }
        let i = self.data.items.len();
        self.data.items.push(Item { clip, draw });
        match self.data.layers.last_mut() {
            Some(SceneLayer::Gpu(r)) => r.end = i + 1,
            _ => self.data.layers.push(SceneLayer::Gpu(i..i + 1)),
        }
    }

    fn marker(&mut self, m: &Marker) {
        if m.radius.is_nan()
            || m.radius <= 0.0
            || !m.center.x.is_finite()
            || !m.center.y.is_finite()
        {
            return;
        }
        let fill = m.fill.map(|c| self.a(c)).unwrap_or(Color32::TRANSPARENT);
        let (sw, stroke) = m
            .stroke
            .map(|(w, c)| (w.max(0.0), self.a(c)))
            .unwrap_or((0.0, Color32::TRANSPARENT));
        if fill.a() == 0 && (stroke.a() == 0 || sw <= 0.0) {
            return;
        }
        let start = self.data.points.len() as u32;
        self.data.points.push(PointInstance {
            center: [m.center.x, m.center.y],
            radius: m.radius,
            stroke_width: sw,
            fill: pack(fill),
            stroke: pack(stroke),
            shape: m.shape as u32,
        });
        self.push_item(self.clip, Draw::Points(start..start + 1));
    }

    /// 与 `TessSink::stroke` 相同的规则（虚线切段、去重、尖角断开、端头）。
    fn stroke(&mut self, pts: &[Pos2], closed: bool, style: &LineStyle) {
        let color = self.a(style.color);
        if pts.len() < 2 || style.width <= 0.0 || color.a() == 0 {
            return;
        }
        if !style.dash.is_empty() && style.dash.iter().any(|d| *d > 0.0) {
            for seg in dash_path(pts, closed, &style.dash) {
                self.polyline(&seg, false, style.width, color, style.cap);
            }
            return;
        }
        self.polyline(pts, closed, style.width, color, style.cap);
    }

    fn polyline(&mut self, pts: &[Pos2], closed: bool, width: f32, color: Color32, cap: Cap) {
        let mut pts: Vec<Pos2> = pts.to_vec();
        pts.dedup_by(|a, b| (*a - *b).length_sq() < 1e-6);
        while closed && pts.len() > 2 && (pts[0] - pts[pts.len() - 1]).length_sq() < 1e-4 {
            pts.pop();
        }
        if pts.len() < 2 {
            if cap == Cap::Round && width > 0.0 && !pts.is_empty() {
                let alpha = self.alpha;
                self.alpha = 1.0;
                self.marker(&Marker {
                    shape: MarkerShape::Circle,
                    center: pts[0],
                    radius: width / 2.0,
                    fill: Some(color),
                    stroke: None,
                });
                self.alpha = alpha;
            }
            return;
        }
        if width > 1.0 && pts.len() >= 3 {
            let segs = crate::canvas::split_sharp(&pts, closed);
            if segs.len() > 1 {
                let cap = if closed { Cap::Butt } else { cap };
                for seg in &segs {
                    self.polyline(seg, false, width, color, cap);
                }
                return;
            }
        }
        let cap_bits = match cap {
            Cap::Butt => 0,
            Cap::Round if width > 1.5 => 1,
            Cap::Round => 0,
            Cap::Square => 2,
        };
        let n = pts.len();
        let count = if closed && n > 2 { n } else { n - 1 };
        let start = self.data.segments.len() as u32;
        let p = |i: usize| [pts[i].x, pts[i].y];
        for i in 0..count {
            let (ia, ib) = (i, (i + 1) % n);
            let mut flags = 0u32;
            let prev = if closed && n > 2 {
                flags |= 1;
                p((i + n - 1) % n)
            } else if i > 0 {
                flags |= 1;
                p(i - 1)
            } else {
                flags |= cap_bits << 2;
                p(ia)
            };
            let next = if closed && n > 2 {
                flags |= 2;
                p((i + 2) % n)
            } else if i + 2 < n {
                flags |= 2;
                p(i + 2)
            } else {
                flags |= cap_bits << 4;
                p(ib)
            };
            self.data.segments.push(SegmentInstance {
                a: p(ia),
                b: p(ib),
                prev,
                next,
                width,
                color: pack(color),
                flags,
                _pad: 0,
            });
        }
        let end = self.data.segments.len() as u32;
        if end > start {
            self.push_item(self.clip, Draw::Segments(start..end));
        }
    }
}

/// 上传好的 GPU 场景（`Send + Sync`；随 `ChartScene` 由 `Arc` 共享，最后一个引用释放时 wgpu 延迟销毁）。
pub struct GpuScene {
    items: Vec<Item>,
    /// 层（按绘制顺序）。
    pub layers: Vec<SceneLayer>,
    points: Option<wgpu::Buffer>,
    segments: Option<wgpu::Buffer>,
    mesh: Option<(wgpu::Buffer, wgpu::Buffer)>,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    pipelines: [wgpu::RenderPipeline; 3],
    last_view: Mutex<Option<ViewUniform>>,
    /// 上传的字节数。
    pub bytes: u64,
    /// 点、线段实例数与网格顶点数。
    pub counts: [usize; 3],
}

impl std::fmt::Debug for GpuScene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuScene")
            .field("layers", &self.layers.len())
            .field("counts", &self.counts)
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

impl GpuScene {
    /// 上传（后台线程；pipeline 已 `warm_up` 时不编译）。返回场景与 egui 形状（局部坐标）。
    pub fn upload(gpu: &ChartGpu, data: GpuSceneData) -> (GpuScene, Output) {
        let device = &gpu.device;
        let buffer = |label: &str, contents: &[u8], usage| {
            (!contents.is_empty()).then(|| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents,
                    usage,
                })
            })
        };
        let points = buffer(
            "eguichart points",
            bytemuck::cast_slice(&data.points),
            wgpu::BufferUsages::VERTEX,
        );
        let segments = buffer(
            "eguichart segments",
            bytemuck::cast_slice(&data.segments),
            wgpu::BufferUsages::VERTEX,
        );
        let mesh = buffer(
            "eguichart mesh vertices",
            bytemuck::cast_slice(&data.mesh.vertices),
            wgpu::BufferUsages::VERTEX,
        )
        .zip(buffer(
            "eguichart mesh indices",
            bytemuck::cast_slice(&data.mesh.indices),
            wgpu::BufferUsages::INDEX,
        ));
        let (uniform, bind_group) = gpu.view_bind_group(ViewUniform::identity([1.0; 2], 1.0));
        let bytes = points.as_ref().map_or(0, |b| b.size())
            + segments.as_ref().map_or(0, |b| b.size())
            + mesh.as_ref().map_or(0, |(v, i)| v.size() + i.size());
        let scene = GpuScene {
            items: data.items,
            layers: data.layers,
            points,
            segments,
            mesh,
            uniform,
            bind_group,
            pipelines: [
                gpu.pipeline(PipelineKind::Mesh),
                gpu.pipeline(PipelineKind::Points),
                gpu.pipeline(PipelineKind::Segments),
            ],
            last_view: Mutex::new(None),
            bytes,
            counts: [
                data.points.len(),
                data.segments.len(),
                data.mesh.vertices.len(),
            ],
        };
        (scene, data.shapes)
    }

    /// 写视图统一变量（值没变时跳过）。
    pub fn write_view(&self, queue: &wgpu::Queue, view: ViewUniform) {
        let mut last = self.last_view.lock().unwrap_or_else(|e| e.into_inner());
        if *last != Some(view) {
            queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&view));
            *last = Some(view);
        }
    }

    /// 录制一层（`items` 是 [`SceneLayer::Gpu`] 的范围）。`clip` 是外层裁剪（逻辑像素，屏幕坐标），
    /// `screen_px` 是渲染目标的物理尺寸。视口设为整个目标（统一变量里的坐标是屏幕坐标）。
    pub fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        items: Range<usize>,
        view: &ViewUniform,
        clip: Rect,
        screen_px: [u32; 2],
    ) {
        if screen_px[0] == 0 || screen_px[1] == 0 {
            return;
        }
        pass.set_viewport(0.0, 0.0, screen_px[0] as f32, screen_px[1] as f32, 0.0, 1.0);
        pass.set_bind_group(0, &self.bind_group, &[]);
        let ppp = view.ppp;
        let t = Vec2::from(view.translate);
        let s = Vec2::from(view.scale);
        let mut current: Option<usize> = None;
        for item in self.items.get(items).unwrap_or(&[]) {
            let local = item.clip;
            let screen = Rect::from_min_max(
                (t + local.min.to_vec2() * s).to_pos2(),
                (t + local.max.to_vec2() * s).to_pos2(),
            )
            .intersect(clip);
            let x0 = (screen.min.x * ppp).round().clamp(0.0, screen_px[0] as f32) as u32;
            let y0 = (screen.min.y * ppp).round().clamp(0.0, screen_px[1] as f32) as u32;
            let x1 = (screen.max.x * ppp).round().clamp(0.0, screen_px[0] as f32) as u32;
            let y1 = (screen.max.y * ppp).round().clamp(0.0, screen_px[1] as f32) as u32;
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
            let kind = match item.draw {
                Draw::Mesh(_) => 0,
                Draw::Points(_) => 1,
                Draw::Segments(_) => 2,
            };
            if current != Some(kind) {
                pass.set_pipeline(&self.pipelines[kind]);
                match kind {
                    0 => {
                        if let Some((v, i)) = &self.mesh {
                            pass.set_vertex_buffer(0, v.slice(..));
                            pass.set_index_buffer(i.slice(..), wgpu::IndexFormat::Uint32);
                        }
                    }
                    1 => {
                        if let Some(b) = &self.points {
                            pass.set_vertex_buffer(0, b.slice(..));
                        }
                    }
                    _ => {
                        if let Some(b) = &self.segments {
                            pass.set_vertex_buffer(0, b.slice(..));
                        }
                    }
                }
                current = Some(kind);
            }
            match &item.draw {
                Draw::Mesh(r) => pass.draw_indexed(r.clone(), 0, 0..1),
                Draw::Points(r) | Draw::Segments(r) => pass.draw(0..6, r.clone()),
            }
        }
    }
}

/// egui paint 回调：画场景的一层。UI 线程每帧只构造它（`Arc` 克隆 + 32 B 统一变量）。
pub struct ScenePaint {
    /// 场景。
    pub scene: std::sync::Arc<GpuScene>,
    /// 这一层的绘制范围。
    pub items: Range<usize>,
    /// 平移（图表左上角的屏幕位置）。
    pub translate: Vec2,
    /// 缩放（旧场景拉伸到新尺寸；通常为 1）。
    pub scale: Vec2,
}

impl ScenePaint {
    fn view(&self, screen_px: [u32; 2], ppp: f32) -> ViewUniform {
        ViewUniform {
            screen_points: [screen_px[0] as f32 / ppp, screen_px[1] as f32 / ppp],
            ppp,
            _pad: 0.0,
            translate: [self.translate.x, self.translate.y],
            scale: [self.scale.x, self.scale.y],
        }
    }
}

impl egui_wgpu::CallbackTrait for ScenePaint {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        _resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        self.scene.write_view(
            queue,
            self.view(screen.size_in_pixels, screen.pixels_per_point),
        );
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        _resources: &egui_wgpu::CallbackResources,
    ) {
        let view = self.view(info.screen_size_px, info.pixels_per_point);
        self.scene.draw(
            pass,
            self.items.clone(),
            &view,
            info.clip_rect,
            info.screen_size_px,
        );
    }
}
