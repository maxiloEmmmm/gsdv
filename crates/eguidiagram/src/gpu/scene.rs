//! 上传好的场景：每种实例一个 buffer、颜料图集、元素状态 buffer、绘制表；画进一个 render pass。
//! 场景不可变（`Arc` 共享），每帧只写视图统一变量（32 B）与变了的状态（见 [`crate::gpu::state`]）。

use super::compile::{Draw, Kind, SLOTS, SceneData};
use super::state::{ElemState, Written};
use std::sync::Mutex;
use vizgpu::state::{self, ElemInfo, SlotStyle, StateGlobal};
use vizgpu::view::ViewSlots;
use vizgpu::wgpu;
use vizgpu::wgpu::util::DeviceExt;
use vizgpu::{PipelineKind, ViewUniform, VizGpu};

/// 一种实例上传后的 buffer 与它的状态 bind group（inst 字按这种实例的下标）。
struct Part {
    /// 顶点 buffer（实例、网格顶点或字形顶点）。
    buffer: wgpu::Buffer,
    /// group 2：这种实例的 inst 字 + 共用的元素记录 / 动态字 / 槽 / 全局。
    state: wgpu::BindGroup,
    /// pipeline。
    pipeline: wgpu::RenderPipeline,
}

/// 上传好的 GPU 场景（`Send + Sync`，`Arc` 共享）。
pub struct GpuScene {
    /// 矩形。
    rects: Option<Part>,
    /// 文字底色矩形。
    label_rects: Option<Part>,
    /// 点。
    points: Option<Part>,
    /// 线段。
    segments: Option<Part>,
    /// 网格顶点（索引另放）。
    mesh: Option<Part>,
    /// 网格索引。
    mesh_index: Option<wgpu::Buffer>,
    /// 字形顶点。
    glyphs: Option<Part>,
    /// 颜料（字形图集）bind group。
    paint: wgpu::BindGroup,
    /// 绘制表。
    draws: Vec<Draw>,
    /// 元素记录（拖动时被拖的元素换槽要改写）。
    elems: wgpu::Buffer,
    /// 元素的静态记录（CPU 副本，换槽时按它恢复）。
    elem_info: Vec<ElemInfo>,
    /// 动态字（元素字节 + 一个颜色类字）。
    dyn_buf: wgpu::Buffer,
    /// 槽样式。
    slots: wgpu::Buffer,
    /// 槽样式（CPU 副本：拖动只改拖动槽的 window）。
    slot_styles: Vec<SlotStyle>,
    /// 全局状态。
    global: wgpu::Buffer,
    /// 视图槽。
    views: ViewSlots,
    /// 最后写进 buffer 的状态（相同时不写）。
    written: Mutex<Written>,
    /// 编译档位。
    pub scale: f32,
    /// 编译时的像素密度。
    pub ppp: f32,
    /// 图的尺寸（档位空间）。
    pub size: [f32; 2],
    /// 实例统计（[`SceneData::counts`]）。
    pub counts: [usize; 5],
    /// 上传的字节数。
    pub bytes: u64,
    /// 元素表（宿主把 Role 换成元素号写状态）。
    pub elements: super::compile::Elements,
}

impl GpuScene {
    /// 上传（可在后台线程）：每种实例一个 buffer，状态 buffer 按元素数建好，槽样式用 `styles`。
    ///
    /// 示例：`GpuScene::upload(&gpu, compile(..), &styles)` -> 可以画的场景；空图 -> 没有任何绘制命令的场景。
    pub fn upload(gpu: &VizGpu, data: SceneData, styles: &[SlotStyle; SLOTS]) -> GpuScene {
        let device = &gpu.device;
        let counts = data.counts();
        let mut bytes = 0u64;
        let n = data.elements.len();
        let elem_info = data.elements.info.clone();
        let elems = state::storage(
            device,
            "eguidiagram elems",
            bytemuck::cast_slice(&elem_info),
            true,
        );
        // 元素字节按 4 个一字打包，后面跟一个恒为 0 的颜色类字（逐元素模式不用颜色类）。
        let class_base = n.div_ceil(4);
        let dyn_buf = state::storage(
            device,
            "eguidiagram state",
            &vec![0u8; (class_base + 1) * 4],
            true,
        );
        let slot_styles = styles.to_vec();
        let slots = state::storage(
            device,
            "eguidiagram slots",
            bytemuck::cast_slice(&slot_styles),
            true,
        );
        let global0 = StateGlobal {
            flags: state::G_PER_ELEMENT,
            class_base: class_base as u32,
            ..StateGlobal::default()
        };
        let global = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("eguidiagram state global"),
            contents: bytemuck::bytes_of(&global0),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let mut part = |label: &str, contents: &[u8], ids: &[u32], kind: PipelineKind| {
            if ids.is_empty() {
                return None;
            }
            bytes += contents.len() as u64 + ids.len() as u64 * 4;
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage: wgpu::BufferUsages::VERTEX,
            });
            let inst = state::inst_buffer(gpu, ids);
            Some(Part {
                buffer,
                state: state::bind(gpu, &inst, &elems, &dyn_buf, &slots, &global),
                pipeline: gpu.pipeline(kind),
            })
        };
        let rects = part(
            "eguidiagram rects",
            bytemuck::cast_slice(&data.rects),
            &data.rect_ids,
            PipelineKind::Rects,
        );
        let label_rects = part(
            "eguidiagram label rects",
            bytemuck::cast_slice(&data.label_rects),
            &data.label_rect_ids,
            PipelineKind::Rects,
        );
        let points = part(
            "eguidiagram points",
            bytemuck::cast_slice(&data.points),
            &data.point_ids,
            PipelineKind::Points,
        );
        let segments = part(
            "eguidiagram segments",
            bytemuck::cast_slice(&data.segments),
            &data.segment_ids,
            PipelineKind::Segments,
        );
        let mesh = part(
            "eguidiagram mesh",
            bytemuck::cast_slice(&data.mesh.vertices),
            &data.mesh_ids,
            PipelineKind::Mesh,
        );
        let glyphs = part(
            "eguidiagram glyphs",
            bytemuck::cast_slice(&data.glyphs),
            &data.glyph_ids,
            PipelineKind::Glyphs,
        );
        let mesh_index = (!data.mesh.indices.is_empty()).then(|| {
            bytes += data.mesh.indices.len() as u64 * 4;
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("eguidiagram mesh index"),
                contents: bytemuck::cast_slice(&data.mesh.indices),
                usage: wgpu::BufferUsages::INDEX,
            })
        });
        let paint = if data.paints.is_empty() {
            gpu.empty_paint_bind_group()
        } else {
            let (bind, b, _) = data.paints.upload(gpu, false);
            bytes += b;
            bind
        };
        GpuScene {
            rects,
            label_rects,
            points,
            segments,
            mesh,
            mesh_index,
            glyphs,
            paint,
            draws: data.draws,
            elems,
            elem_info,
            dyn_buf,
            slots,
            slot_styles,
            global,
            views: ViewSlots::new(device, gpu.view_layout()),
            written: Mutex::new(Written::new(n)),
            scale: data.scale,
            ppp: data.ppp,
            size: data.size,
            counts,
            bytes,
            elements: data.elements,
        }
    }

    /// 绘制命令数。示例：G6 图（combo、边、节点）-> 5～8。
    pub fn draw_count(&self) -> usize {
        self.draws.len()
    }

    /// 每帧 `prepare`：写变了的状态（元素字节、全局、拖动槽），为这一帧认领视图槽并写视图。返回槽号。
    ///
    /// 示例：状态与上一帧相同、视图相同 -> 不写任何 buffer，返回同一个槽。
    pub fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: u64,
        view: ViewUniform,
        st: &ElemState,
    ) -> usize {
        self.write_state(queue, st);
        self.views.claim(device, queue, frame, view, false)
    }

    /// 把 `st` 写进状态 buffer（只写变化的部分）。示例：只改一个元素的字节 -> 写这一个 4 字节字。
    pub fn write_state(&self, queue: &wgpu::Queue, st: &ElemState) {
        let mut w = self.written.lock().unwrap_or_else(|e| e.into_inner());
        // 元素字节：比较后只写变了的字（按 4 字节对齐的连续区间合并写）。
        let n = self.elem_info.len();
        let bytes = |src: &[u8], i: usize| src.get(i).copied().unwrap_or(0);
        let mut run: Option<(usize, usize)> = None;
        let words = n.div_ceil(4);
        let flush = |w: &mut Written, a: usize, b: usize| {
            queue.write_buffer(&self.dyn_buf, (a * 4) as u64, &w.bytes[a * 4..b * 4]);
        };
        for k in 0..words {
            let mut changed = false;
            for j in 0..4 {
                let i = k * 4 + j;
                let v = if i < n { bytes(&st.bytes, i) } else { 0 };
                if w.bytes[i] != v {
                    w.bytes[i] = v;
                    changed = true;
                }
            }
            run = match (run, changed) {
                (None, true) => Some((k, k + 1)),
                (Some((a, _)), true) => Some((a, k + 1)),
                (Some((a, b)), false) => {
                    flush(&mut w, a, b);
                    None
                }
                (None, false) => None,
            };
        }
        if let Some((a, b)) = run {
            flush(&mut w, a, b);
        }
        // 全局：选中 / 激活标志与热集合。
        let mut g = StateGlobal {
            flags: state::G_PER_ELEMENT,
            class_base: words as u32,
            ..StateGlobal::default()
        };
        if st.any_selected {
            g.flags |= state::G_SELECTED;
        }
        if st.any_active || !st.hot.is_empty() {
            g.flags |= state::G_HIGHLIGHT;
        }
        let mut hot: Vec<u32> = st.hot.iter().map(|&id| id + 1).collect();
        hot.sort_unstable();
        for (slot, id) in g.hot.iter_mut().zip(hot) {
            *slot = id;
        }
        if w.global != Some(g) {
            queue.write_buffer(&self.global, 0, bytemuck::bytes_of(&g));
            w.global = Some(g);
        }
        // 拖动：被拖的元素换进拖动槽，槽的 window 平移。
        if w.drag_elems != st.drag_elems {
            for &id in w.drag_elems.iter().chain(&st.drag_elems) {
                let Some(base) = self.elem_info.get(id as usize) else {
                    continue;
                };
                let mut info = *base;
                if st.drag_elems.contains(&id) {
                    info.meta = (info.meta & !255) | super::compile::SLOT_DRAG;
                }
                queue.write_buffer(
                    &self.elems,
                    (id as usize * std::mem::size_of::<ElemInfo>()) as u64,
                    bytemuck::bytes_of(&info),
                );
            }
            w.drag_elems = st.drag_elems.clone();
        }
        let offset = st.drag_offset.map(|v| v * self.scale);
        if w.drag_offset != offset {
            let i = super::compile::SLOT_DRAG as usize;
            let mut s = self.slot_styles[i];
            s.window = [1.0, 1.0, offset[0], offset[1]];
            queue.write_buffer(
                &self.slots,
                (i * std::mem::size_of::<SlotStyle>()) as u64,
                bytemuck::bytes_of(&s),
            );
            w.drag_offset = offset;
        }
    }

    /// 画进 pass：绑定视图槽、颜料，按绘制表逐条画。`skip_glyphs` 时不画文字（小地图）。
    ///
    /// 示例：`scene.draw(pass, slot, false)` -> 每条绘制命令一次 draw / draw_indexed。
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, slot: usize, skip_glyphs: bool) {
        let (view_bind, _) = self.views.binds(slot);
        pass.set_bind_group(0, &view_bind, &[]);
        pass.set_bind_group(1, &self.paint, &[]);
        let mut current: Option<Kind> = None;
        for d in &self.draws {
            if skip_glyphs && d.kind == Kind::Glyphs {
                continue;
            }
            let part = match d.kind {
                Kind::Rects => &self.rects,
                Kind::LabelRects => &self.label_rects,
                Kind::Points => &self.points,
                Kind::Segments => &self.segments,
                Kind::Mesh => &self.mesh,
                Kind::Glyphs => &self.glyphs,
            };
            let Some(p) = part else { continue };
            if current != Some(d.kind) {
                pass.set_pipeline(&p.pipeline);
                pass.set_bind_group(2, &p.state, &[]);
                pass.set_vertex_buffer(0, p.buffer.slice(..));
                if d.kind == Kind::Mesh
                    && let Some(ib) = &self.mesh_index
                {
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                }
                current = Some(d.kind);
            }
            match d.kind {
                Kind::Mesh => pass.draw_indexed(d.range.clone(), 0, 0..1),
                Kind::Glyphs => pass.draw(d.range.clone(), 0..1),
                _ => pass.draw(0..6, d.range.clone()),
            }
        }
    }

    /// 视图统一变量：内容坐标原点在屏幕 `origin`（逻辑像素）、当前缩放 `zoom`，尺寸随视图缩放。
    ///
    /// 示例：档位 2、`zoom 3`、原点 `(10, 20)` -> `translate (10, 20)`、`scale 1.5`、`_pad 4`。
    pub fn view(
        &self,
        screen_points: [f32; 2],
        ppp: f32,
        origin: [f32; 2],
        zoom: f32,
    ) -> ViewUniform {
        let k = zoom / self.scale.max(1e-6);
        ViewUniform {
            screen_points,
            ppp,
            _pad: 0.0,
            translate: origin,
            scale: [k, k],
        }
        .scaled_sizes()
    }
}
