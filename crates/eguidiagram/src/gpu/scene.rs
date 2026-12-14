//! 上传好的场景：每种实例一个 buffer、颜料图集、元素状态 buffer、绘制表；画进一个 render pass。
//! 场景不可变（`Arc` 共享），每帧只写视图统一变量（32 B）与变了的状态（见 [`crate::gpu::state`]）。
//!
//! 动画（[`crate::gpu::anim`]）：过渡场景多一份 [`AnimBuffers`]（每帧写时间、派发 `anim_mix`，各种实例用动画
//! pipeline 画）；有循环动效的静止场景多一份 [`PulseBuffers`]（环按循环时间插值）；有流动虚线时每帧把循环时间
//! 写进状态全局（64 B）。没有这些的场景每帧什么都不派发。

use super::anim::{AnimBuffers, AnimData, PulseBuffers};
use super::compile::{Draw, KINDS, Kind, SLOT_DRAG, SLOTS, SceneData};
use super::state::{ElemState, Written};
use std::sync::Mutex;
use vizgpu::state::{self, ElemInfo, SlotStyle, StateGlobal};
use vizgpu::view::ViewSlots;
use vizgpu::wgpu;
use vizgpu::wgpu::util::DeviceExt;
use vizgpu::{PipelineKind, ViewUniform, VizGpu};

/// 一种实例上传后的 buffer 与它的状态 bind group（inst 字按这种实例的下标）。
pub(crate) struct Part {
    /// 顶点 buffer（实例、网格顶点或字形顶点）；过渡场景里它也是 `anim_mix` 的输出。
    pub buffer: wgpu::Buffer,
    /// group 2：这种实例的 inst 字 + 共用的元素记录 / 动态字 / 槽 / 全局。
    pub state: wgpu::BindGroup,
    /// pipeline。
    pub pipeline: wgpu::RenderPipeline,
}

/// 这一帧的动画时钟（[`GpuScene::animate`]）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Clock {
    /// 过渡已经过的毫秒数（过渡场景按它插值）。
    pub tween_ms: f32,
    /// 循环时间（毫秒，`vizcomp::anim_clock::loop_ms`；流动虚线与循环动效按它）。
    pub loop_ms: f32,
}

/// 上传好的 GPU 场景（`Send + Sync`，`Arc` 共享）。
pub struct GpuScene {
    /// 每种实例（[`Kind::index`] 顺序：网格顶点、矩形、点、线段、文字底色、字形）。
    parts: [Option<Part>; KINDS],
    /// 网格索引。
    mesh_index: Option<wgpu::Buffer>,
    /// 颜料（字形图集、虚线记录）bind group。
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
    /// 过渡的插值数据（过渡场景）。
    anim: Option<AnimBuffers>,
    /// 循环动效的环（有 `pulses` 的静止场景）。
    pulses: Option<PulseBuffers>,
    /// 有流动的虚线（每帧写循环时间）。
    pub flowing: bool,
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
    /// 上传静止场景（可在后台线程）：每种实例一个 buffer，状态 buffer 按元素数建好，槽样式用 `styles`。
    ///
    /// 示例：`GpuScene::upload(&gpu, compile(..), &styles)` -> 可以画的场景；空图 -> 没有任何绘制命令的场景。
    pub fn upload(gpu: &VizGpu, data: SceneData, styles: &[SlotStyle; SLOTS]) -> GpuScene {
        GpuScene::upload_with(gpu, data, styles, None)
    }

    /// 上传：`anim` 有值时是过渡场景（`data` 是终点的编译，实例 buffer 同时是 `anim_mix` 的输出）。
    ///
    /// 示例：`upload_with(&gpu, to_data, &styles, Some(anim::pair(&from, &to, &tween)?))` -> `is_tween() == true`。
    pub fn upload_with(
        gpu: &VizGpu,
        data: SceneData,
        styles: &[SlotStyle; SLOTS],
        anim: Option<AnimData>,
    ) -> GpuScene {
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
        // 过渡场景的实例 buffer 也是计算着色器的输出。
        let usage = if anim.is_some() {
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE
        } else {
            wgpu::BufferUsages::VERTEX
        };
        let mut part = |label: &str, contents: &[u8], ids: &[u32], kind: PipelineKind| {
            if ids.is_empty() {
                return None;
            }
            bytes += contents.len() as u64 + ids.len() as u64 * 4;
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            });
            let inst = state::inst_buffer(gpu, ids);
            Some(Part {
                buffer,
                state: state::bind(gpu, &inst, &elems, &dyn_buf, &slots, &global),
                pipeline: gpu.pipeline(kind),
            })
        };
        let parts = [
            part(
                "eguidiagram mesh",
                bytemuck::cast_slice(&data.mesh.vertices),
                &data.mesh_ids,
                PipelineKind::Mesh,
            ),
            part(
                "eguidiagram rects",
                bytemuck::cast_slice(&data.rects),
                &data.rect_ids,
                PipelineKind::Rects,
            ),
            part(
                "eguidiagram points",
                bytemuck::cast_slice(&data.points),
                &data.point_ids,
                PipelineKind::Points,
            ),
            part(
                "eguidiagram segments",
                bytemuck::cast_slice(&data.segments),
                &data.segment_ids,
                PipelineKind::Segments,
            ),
            part(
                "eguidiagram label rects",
                bytemuck::cast_slice(&data.label_rects),
                &data.label_rect_ids,
                PipelineKind::Rects,
            ),
            part(
                "eguidiagram glyphs",
                bytemuck::cast_slice(&data.glyphs),
                &data.glyph_ids,
                PipelineKind::Glyphs,
            ),
        ];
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
        let anim = anim.map(|a| {
            let to = super::anim::to_words(&data);
            let buffers = AnimBuffers::upload(gpu, &parts, a, to);
            bytes += buffers.bytes;
            buffers
        });
        let pulses = (!data.pulses.is_empty()).then(|| {
            let p = PulseBuffers::upload(gpu, &data.pulses, [&elems, &dyn_buf, &global], styles);
            bytes += p.bytes;
            p
        });
        GpuScene {
            parts,
            mesh_index,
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
            anim,
            pulses,
            flowing: data.flowing,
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

    /// 是过渡场景（每帧按 [`Clock::tween_ms`] 插值）。示例：`upload` 的场景 -> `false`。
    pub fn is_tween(&self) -> bool {
        self.anim.is_some()
    }

    /// 过渡总时长（毫秒；静止场景 0）。示例：轨道最长 `delay 100 + duration 500` -> `600.0`。
    pub fn tween_total(&self) -> f32 {
        self.anim.as_ref().map_or(0.0, |a| a.total)
    }

    /// 每帧要推进的循环（流动虚线或环）。示例：只有静止点线的图 -> `false`。
    pub fn looping(&self) -> bool {
        self.flowing || self.pulses.is_some()
    }

    /// 每帧 `prepare`：写变了的状态（元素字节、全局、拖动槽、流动的时间），为这一帧认领视图槽并写视图。
    /// 返回槽号。
    ///
    /// 示例：状态与上一帧相同、视图相同、没有流动 -> 不写任何 buffer，返回同一个槽。
    pub fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: u64,
        view: ViewUniform,
        st: &ElemState,
        clock: Clock,
    ) -> usize {
        self.write_state(queue, st, clock);
        self.views.claim(device, queue, frame, view, false)
    }

    /// 同 [`GpuScene::prepare`]，状态是共享的 `Arc`（paint 回调）：与上一帧是同一个 `Arc` 时不再逐个比较元素字节，
    /// 每帧只剩 O(1) 的写入（视图、全局里的时间）。
    ///
    /// 示例：静止帧、状态没变 -> 不扫元素，只写流动的时间。
    pub fn prepare_shared(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: u64,
        view: ViewUniform,
        st: &std::sync::Arc<ElemState>,
        clock: Clock,
    ) -> usize {
        let same = {
            let mut w = self.written.lock().unwrap_or_else(|e| e.into_inner());
            let same = w
                .shared
                .as_ref()
                .is_some_and(|x| std::ptr::eq(x.as_ptr(), std::sync::Arc::as_ptr(st)));
            w.shared = Some(std::sync::Arc::downgrade(st));
            same
        };
        self.write_parts(queue, st, clock, !same);
        self.views.claim(device, queue, frame, view, false)
    }

    /// 派发这一帧的动画插值（过渡按 `tween_ms`，环按 `loop_ms`）；录进 `encoder`，在画之前提交。同一帧、同一
    /// 时刻只派发一次；没有动画的场景什么都不做。返回派发了几种实例。
    ///
    /// 示例：过渡场景、两种实例 -> `2`；静止的点线图 -> `0`。
    pub fn animate(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: u64,
        clock: Clock,
    ) -> usize {
        let mut n = 0;
        if let Some(a) = &self.anim {
            n += a.dispatch(queue, encoder, clock.tween_ms, frame);
        }
        if let Some(p) = &self.pulses {
            n += p.dispatch(queue, encoder, clock.loop_ms, frame);
        }
        n
    }

    /// 把 `st` 写进状态 buffer（只写变化的部分）；有流动时全局带上循环时间（秒）。
    ///
    /// 示例：只改一个元素的字节 -> 写这一个 4 字节字。
    pub fn write_state(&self, queue: &wgpu::Queue, st: &ElemState, clock: Clock) {
        self.written
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .shared = None;
        self.write_parts(queue, st, clock, true);
    }

    /// 写状态；`bytes = false` 时跳过元素字节的比较（共享状态没换）。示例：见 [`GpuScene::write_state`]。
    fn write_parts(&self, queue: &wgpu::Queue, st: &ElemState, clock: Clock, bytes_changed: bool) {
        let mut w = self.written.lock().unwrap_or_else(|e| e.into_inner());
        // 元素字节：比较后只写变了的字（按 4 字节对齐的连续区间合并写）。
        let n = self.elem_info.len();
        let bytes = |src: &[u8], i: usize| src.get(i).copied().unwrap_or(0);
        let mut run: Option<(usize, usize)> = None;
        let words = n.div_ceil(4);
        let scan = if bytes_changed { words } else { 0 };
        let flush = |w: &mut Written, a: usize, b: usize| {
            queue.write_buffer(&self.dyn_buf, (a * 4) as u64, &w.bytes[a * 4..b * 4]);
        };
        for k in 0..scan {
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
        // 全局：选中 / 激活标志、热集合、流动的时间。
        let mut g = StateGlobal {
            flags: state::G_PER_ELEMENT,
            class_base: words as u32,
            time: if self.flowing {
                clock.loop_ms / 1000.0
            } else {
                0.0
            },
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
                    info.meta = (info.meta & !255) | SLOT_DRAG;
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
            let i = SLOT_DRAG as usize;
            let mut s = self.slot_styles[i];
            s.window = [1.0, 1.0, offset[0], offset[1]];
            let at = (i * std::mem::size_of::<SlotStyle>()) as u64;
            queue.write_buffer(&self.slots, at, bytemuck::bytes_of(&s));
            // 环的槽表（恒等样式）也要跟着平移：拖动节点时它的光晕一起动。
            if let Some(p) = &self.pulses {
                p.write_drag(queue, offset);
            }
            w.drag_offset = offset;
        }
    }

    /// 画进 pass：绑定视图槽、颜料，按绘制表逐条画（过渡场景的实例用动画 pipeline 与效果 buffer）。
    /// `key_shapes_only` 时只画元素的主图形（G6 minimap）：跳过文字、文字底色与循环动效的环。
    ///
    /// 示例：`scene.draw(pass, slot, false)` -> 每条绘制命令一次 draw / draw_indexed。
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, slot: usize, key_shapes_only: bool) {
        let (view_bind, _) = self.views.binds(slot);
        pass.set_bind_group(0, &view_bind, &[]);
        pass.set_bind_group(1, &self.paint, &[]);
        let mut current: Option<Kind> = None;
        for d in &self.draws {
            if key_shapes_only
                && matches!(
                    d.kind,
                    Kind::Glyphs | Kind::LabelRects | Kind::PulseRects | Kind::PulsePoints
                )
            {
                continue;
            }
            let Some(k) = d.kind.index() else {
                // 循环动效的环（自己的 buffer、pipeline 与状态）。
                if let Some(p) = &self.pulses {
                    p.draw(pass, d.kind, d.range.clone());
                }
                current = None;
                continue;
            };
            let Some(p) = &self.parts[k] else { continue };
            if current != Some(d.kind) {
                let anim = self.anim.as_ref().and_then(|a| a.part(k));
                match anim {
                    Some((pipeline, fx)) => {
                        pass.set_pipeline(pipeline);
                        pass.set_vertex_buffer(1, fx.slice(..));
                    }
                    None => pass.set_pipeline(&p.pipeline),
                }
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
