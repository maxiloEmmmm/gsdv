//! 图浏览 + G6 交互控件（`docs/g6-design.md` §9.7）：在 [`crate::view`] 的浏览（平移、缩放、小地图、焦点）之上，
//! 把 egui 输入换成 `vizcomp::graph` 事件（命中用 [`GraphIndex`]），状态归宿主（[`GraphView`]），内容走 GPU
//! （feature `gpu`、有设备、场景已编译）或 CPU（同一份外观表，[`crate::interact::restyle`]）。
//!
//! 宿主要做的：拖动结束（[`Action::DragEnd`]）按新位置重建几何、折叠（[`Action::ToggleCollapse`]）带折叠集合
//! 重新解析与布局——都在 [`GraphResponse::actions`] 里交给宿主；其余（选中、悬停、聚焦、平移、框选）控件自己处理。
//!
//! 插件：`grid-line`（内容下面的网格）、`watermark`（平铺的淡字）、`tooltip`（悬停元素的标签）、`minimap`（G6 插件：
//! 常显的缩略图，画同一份 GPU 场景的主图形、拖遮罩平移，见 [`crate::view`]；没写插件时是浏览自带的自动隐藏小地图，
//! 大图用缩略贴图，不每帧画几千个块）。
//!
//! 动画（[`crate::motion`]）：宿主换几何时控件按原因过渡——拖动松开（[`Action::DragEnd`]）是 `Layout`，被拖的元素
//! 保持在落点直到重排的几何到达，再从"旧几何 + 落点"过渡；折叠 / 展开（[`Action::ToggleCollapse`]）是
//! `Collapse` / `Expand`；其余默认 `Data`（宿主可 [`GraphView::set_cause`]）。过渡中命中与交互按目标几何。
//! [`GraphResponse::next_frame`] 是下一帧的唤醒时间。

use crate::cpu_anim::CpuAnim;
use crate::interact::{GraphIndex, Look, look_of, looks, restyle};
use crate::motion::Hold;
#[cfg(feature = "gpu")]
use crate::motion::paint_frame;
use crate::paint::Transform;
use crate::style::Style;
use crate::view::{Browse, Content, Options, is_dark, minimap_items, show_with};
use egui::{Color32, Painter, Pos2, Rect, Response, Shape, Stroke, Ui, pos2, vec2};
use std::sync::Arc;
use std::time::Instant;
use vizcomp::graph::{
    self, Action, Behaviors, Elem, Event, GraphKey, Mods, Region, State, Topology,
};
use vizcomp::pan_zoom::{Nav, View};
use vizshape::geom::Geometry;
use vizshape::tween::Cause;

/// 插件开关（G6 `plugins` 里能对上的）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plugins {
    /// 悬停元素时在指针旁显示它的标签。
    pub tooltip: bool,
    /// 网格线：(格子边长 内容单位, 线色, 跟着画布缩放)。
    pub grid_line: Option<(f32, Color32, bool)>,
    /// 水印文字。
    pub watermark: Option<String>,
    /// G6 `minimap` 插件（设了就代替浏览自带的小地图）。
    pub minimap: Option<vizcomp::minimap_plugin::Plugin>,
}

/// 宿主持有的图控件状态。
#[derive(Default)]
pub struct GraphView {
    /// 浏览状态（视图）。
    pub browse: Browse,
    /// 交互状态。
    pub state: State,
    /// 启用的行为。
    pub behaviors: Behaviors,
    /// 插件。
    pub plugins: Plugins,
    /// 树节点可折叠（G6 树图）。
    pub trees: bool,
    /// 宿主标记的已折叠树节点（下标；换几何时一起换），双击可展开。
    pub folded: Vec<usize>,
    /// 命中索引（按几何的 `Arc` 地址缓存）。
    index: Option<(usize, Arc<GraphIndex>)>,
    /// 交互状态的修订号（变了就重建 GPU 状态）。
    rev: u64,
    /// 小地图缩略贴图（几何地址、像素尺寸、贴图）。
    thumb: Option<(usize, [usize; 2], egui::TextureHandle)>,
    /// G6 minimap 的 CPU 画法用的主图形几何（几何地址、去掉文字的几何）。
    keys: Option<(usize, Arc<Geometry>)>,
    /// GPU 缓存（没有时走 CPU）。
    #[cfg(feature = "gpu")]
    pub gpu: Option<crate::gpu::GpuDiagram>,
    /// GPU 状态（修订号、元素表地址、有没有拖动保持、状态）。
    #[cfg(feature = "gpu")]
    elem_state: Option<(u64, usize, bool, Arc<crate::gpu::ElemState>)>,
    /// 没有 GPU 时的动画时间线（有 GPU 时用 GPU 缓存里的）。
    cpu: CpuAnim,
    /// 测试 / 探针钉住的时刻（`None` = `Instant::now()`）。
    pub now: Option<Instant>,
}

/// 控件的结果。
pub struct GraphResponse {
    /// egui 响应。
    pub response: Response,
    /// 这一帧宿主要处理的动作：`DragEnd`（重建几何）、`ToggleCollapse`（重新布局）、`Select`（选中变了）。
    pub actions: Vec<Action>,
    /// 这一帧画内容走了 GPU。
    pub gpu: bool,
    /// 下一帧的唤醒时间（过渡中、或有循环动效且可见时才有；宿主交给 `request_repaint_after` / uiloop）。
    pub next_frame: Option<Instant>,
}

impl GraphView {
    /// 新控件：按 `behaviors` 交互。示例：`GraphView::new(Behaviors::browse())`。
    pub fn new(behaviors: Behaviors) -> GraphView {
        GraphView {
            behaviors,
            ..GraphView::default()
        }
    }

    /// 这张几何的命中索引（缓存）。示例：同一个 `Arc` 连续两帧 -> 只建一次。
    pub fn index(&mut self, geom: &Arc<Geometry>) -> Arc<GraphIndex> {
        let key = Arc::as_ptr(geom) as usize;
        match &self.index {
            Some((k, ix)) if *k == key => ix.clone(),
            _ => {
                let mut ix = GraphIndex::of(geom, self.trees);
                ix.folded = self.folded.clone();
                let ix = Arc::new(ix);
                self.index = Some((key, ix.clone()));
                ix
            }
        }
    }

    /// 换入宿主持有的交互状态（宿主经自己的事件队列合并状态、绘制前交给控件）；与当前不同时修订号加一，
    /// GPU 状态随后重建。示例：`set_state(app_state.clone())` 连续两帧相同 -> 只在第一帧变。
    pub fn set_state(&mut self, state: State) {
        if self.state != state {
            self.state = state;
            self.rev += 1;
        }
    }

    /// 下一次换几何的原因（宿主在换几何之前设；拖动松开、折叠 / 展开时控件自己设）。
    ///
    /// 示例：宿主改了数据 -> 默认 `Data`，不用设；切换布局 -> `set_cause(Cause::Layout)`。
    pub fn set_cause(&mut self, cause: Cause) {
        #[cfg(feature = "gpu")]
        if let Some(g) = &mut self.gpu {
            g.set_cause(cause);
            return;
        }
        self.cpu.set_cause(cause);
    }

    /// 等在跑的后台构建（过渡、GPU 编译）完成（测试、探针、关卡）；结果在下一帧换入。
    ///
    /// 示例：换几何后跑一帧、`wait(ctx)`、再跑一帧 -> 过渡从这一帧开始。
    pub fn wait(&mut self, ctx: &egui::Context) {
        #[cfg(feature = "gpu")]
        if let Some(g) = &mut self.gpu {
            g.wait(ctx);
            return;
        }
        let _ = ctx;
        self.cpu.wait();
    }

    /// 应用一个动作（宿主也可以直接喂动作，例如脚本）。示例：`apply(&Action::Select(..))` -> 修订号加一。
    pub fn apply(&mut self, a: &Action) -> bool {
        let changed = self.state.apply(a);
        if changed {
            self.rev += 1;
        }
        changed
    }
}

/// 一帧里内容的画法与输入映射（借用 [`GraphView`] 的各部分）。
struct GraphContent<'a> {
    /// 几何。
    geom: &'a Arc<Geometry>,
    /// 外观。
    style: &'a Style,
    /// 命中索引。
    index: Arc<GraphIndex>,
    /// 交互状态。
    state: &'a mut State,
    /// 修订号。
    rev: &'a mut u64,
    /// 行为。
    behaviors: Behaviors,
    /// 插件。
    plugins: &'a Plugins,
    /// 留白。
    pad: f64,
    /// 交给宿主的动作。
    out: Vec<Action>,
    /// 缩略贴图缓存。
    thumb: &'a mut Option<(usize, [usize; 2], egui::TextureHandle)>,
    /// G6 minimap 的主图形几何缓存（CPU 画法）。
    keys: &'a mut Option<(usize, Arc<Geometry>)>,
    /// 这一帧主内容画的 GPU 场景、状态、时钟与帧号（G6 minimap 用同一份再画一次）。
    #[cfg(feature = "gpu")]
    drawn: Option<(
        Arc<crate::gpu::GpuScene>,
        Arc<crate::gpu::ElemState>,
        crate::gpu::Clock,
        u64,
    )>,
    /// 悬停的指针位置（tooltip）。
    pointer: Option<Pos2>,
    /// 外观表。
    looks: [[Look; 4]; 4],
    /// GPU。
    #[cfg(feature = "gpu")]
    gpu: Option<&'a mut crate::gpu::GpuDiagram>,
    /// GPU 状态缓存。
    #[cfg(feature = "gpu")]
    elem_state: &'a mut Option<(u64, usize, bool, Arc<crate::gpu::ElemState>)>,
    /// 没有 GPU 时的动画时间线。
    cpu: &'a mut CpuAnim,
    /// 钉住的时刻。
    pin: Option<Instant>,
    /// 图看得见。
    visible: bool,
    /// 下一帧的唤醒时间。
    next: Option<Instant>,
    /// 画内容走了 GPU。
    used_gpu: bool,
}

/// 图控件：浏览 + 交互。`geom` 用 `Arc` 传（GPU 缓存与命中索引按它的地址认图）。
///
/// 示例：`let r = show_graph(ui, &geom, &style, &mut gv, &Options::default());`
/// `for a in r.actions { if let Action::ToggleCollapse(e) = a { /* 宿主重新布局 */ } }`。
pub fn show_graph(
    ui: &mut Ui,
    geom: &Arc<Geometry>,
    style: &Style,
    gv: &mut GraphView,
    opts: &Options,
) -> GraphResponse {
    let index = gv.index(geom);
    let dark = is_dark(style.palette_for(geom).bg);
    let mut content = GraphContent {
        geom,
        style,
        index,
        state: &mut gv.state,
        rev: &mut gv.rev,
        behaviors: gv.behaviors,
        plugins: &gv.plugins,
        pad: f64::from(opts.pad),
        out: Vec::new(),
        thumb: &mut gv.thumb,
        keys: &mut gv.keys,
        #[cfg(feature = "gpu")]
        drawn: None,
        pointer: None,
        looks: looks(
            dark,
            gv.behaviors.click_select.is_some_and(|c| c.unselected),
        ),
        #[cfg(feature = "gpu")]
        gpu: gv.gpu.as_mut(),
        #[cfg(feature = "gpu")]
        elem_state: &mut gv.elem_state,
        cpu: &mut gv.cpu,
        pin: gv.now,
        visible: opts.visible,
        next: None,
        used_gpu: false,
    };
    // 节点-边图没有时序图的表头：关掉冻结表头，省掉每帧扫一遍图元找参与者。写了 G6 minimap 插件时它代替
    // 浏览自带的小地图（[`crate::view`]）。
    let opts = Options {
        frozen_header: false,
        g6_minimap: gv.plugins.minimap,
        // Tab / Shift+Tab 在节点间移键盘光标（不切换 egui 焦点）。
        lock_tab: true,
        ..*opts
    };
    let response = show_with(ui, geom, style, &mut gv.browse, &opts, &mut content);
    GraphResponse {
        response,
        actions: content.out,
        gpu: content.used_gpu,
        next_frame: content.next,
    }
}

impl GraphContent<'_> {
    /// 跑一个事件：状态迁移、收集给宿主与给浏览的动作。
    ///
    /// 示例：`Focus(Node(1))` -> 往 `navs` 里加 `Nav::Center`（节点中心 + 留白）。
    fn event(&mut self, ev: Event, navs: &mut Vec<Nav>, pan: &mut bool) {
        for a in graph::handle(self.state, &*self.index, &self.behaviors, ev) {
            if self.state.apply(&a) {
                *self.rev += 1;
            }
            match &a {
                Action::DragEnd { elems, offset, .. } => {
                    // 松手：被拖的元素留在落点，直到宿主重排的几何到达，再从落点过渡过去。
                    self.set_cause(Cause::Layout);
                    let hold = Hold {
                        elems: elems.clone(),
                        offset: *offset,
                    };
                    #[cfg(feature = "gpu")]
                    if let Some(g) = self.gpu.as_deref_mut() {
                        g.hold(hold.clone());
                    }
                    self.cpu.hold(hold);
                    self.out.push(a.clone());
                }
                Action::ToggleCollapse(e) => {
                    let target = GraphIndex::role(*e);
                    self.set_cause(if self.state.collapsed.contains(e) {
                        Cause::Collapse { target }
                    } else {
                        Cause::Expand { target }
                    });
                    self.out.push(a.clone());
                }
                Action::Pan(_) => *pan = true,
                Action::Focus(e) => {
                    if let Some((x, y)) = self.index.center(*e) {
                        navs.push(Nav::Center {
                            x: x + self.pad,
                            y: y + self.pad,
                        });
                    }
                }
                Action::Select(_) => {
                    self.out.push(a.clone());
                }
                _ => {}
            }
        }
    }

    /// 画网格线与水印（内容下面 / 上面的插件）。示例：`grid-line` 20 -> 每 20 × 缩放 px 一条淡线。
    fn grid(&self, painter: &Painter, tf: Transform) {
        let Some((size, color, follow)) = self.plugins.grid_line else {
            return;
        };
        let clip = painter.clip_rect();
        let step = if follow { size * tf.scale } else { size }.max(4.0);
        let (ox, oy) = if follow {
            (tf.origin.x, tf.origin.y)
        } else {
            (clip.min.x, clip.min.y)
        };
        let stroke = Stroke::new(1.0, color);
        let mut x = ox + ((clip.min.x - ox) / step).ceil() * step;
        while x <= clip.max.x {
            painter.line_segment([pos2(x, clip.min.y), pos2(x, clip.max.y)], stroke);
            x += step;
        }
        let mut y = oy + ((clip.min.y - oy) / step).ceil() * step;
        while y <= clip.max.y {
            painter.line_segment([pos2(clip.min.x, y), pos2(clip.max.x, y)], stroke);
            y += step;
        }
    }

    /// 下一次换几何的原因（GPU 缓存或 CPU 时间线）。示例：拖动松开 -> `Layout`。
    fn set_cause(&mut self, cause: Cause) {
        #[cfg(feature = "gpu")]
        if let Some(g) = self.gpu.as_deref_mut() {
            g.set_cause(cause);
        }
        self.cpu.set_cause(cause);
    }

    /// 内容：GPU 回调（有场景时）或按状态改过外观的 CPU 形状（过渡、流动、循环动效照样画）。
    ///
    /// 示例：GPU 场景就绪 -> 一个 paint 回调；没有 GPU -> CPU 时间线推进一帧、画这一帧的形状。
    fn content(&mut self, painter: &Painter, tf: Transform) {
        let now = self.pin.unwrap_or_else(Instant::now);
        #[cfg(feature = "gpu")]
        if let Some(gpu) = self.gpu.as_deref_mut() {
            let ctx = painter.ctx().clone();
            gpu.now = self.pin;
            let t = ctx.input(|i| i.time);
            let drawn = gpu.frame(&ctx, self.geom, self.style, tf.scale, (t, self.visible));
            self.next = gpu.next_wake();
            match drawn {
                crate::gpu::Drawn::Gpu { scene, clock, hold } => {
                    self.gpu_content(painter, tf, scene, clock, hold);
                    self.used_gpu = true;
                }
                crate::gpu::Drawn::Cpu => {
                    let gpu = self.gpu.as_deref_mut().expect("gpu");
                    let loop_ms = gpu.loop_ms();
                    let crate::gpu::GpuDiagram { anim, scratch, .. } = gpu;
                    let (state, looks) = (&*self.state, &self.looks);
                    painter.extend(paint_frame(
                        painter,
                        anim.frame(now),
                        tf,
                        self.style,
                        loop_ms,
                        scratch,
                        &mut |g, starts, shapes| decorate(state, looks, g, starts, shapes, tf),
                    ));
                }
            }
            return;
        }
        let (state, looks) = (&*self.state, &self.looks);
        painter.extend(self.cpu.paint(
            painter,
            self.geom,
            self.style,
            tf,
            now,
            self.visible,
            &mut |g, starts, shapes| decorate(state, looks, g, starts, shapes, tf),
        ));
        self.next = self.cpu.next_wake();
    }

    /// GPU 内容：加 paint 回调，状态（或拖动保持）变了才重建 `ElemState`。
    ///
    /// 示例：选中节点 1 -> 这一帧的元素状态里节点 1 是选中；拖动松手后 -> 被拖的元素在拖动槽里留在落点。
    #[cfg(feature = "gpu")]
    fn gpu_content(
        &mut self,
        painter: &Painter,
        tf: Transform,
        scene: Arc<crate::gpu::GpuScene>,
        clock: crate::gpu::Clock,
        hold: Option<Hold>,
    ) {
        use crate::gpu::DiagramPaint;
        let key = (*self.rev, Arc::as_ptr(&scene) as usize, hold.is_some());
        let st = match &*self.elem_state {
            Some((r, s, h, st)) if (*r, *s, *h) == key => st.clone(),
            _ => {
                let mut st = elem_state(self.state, &scene.elements);
                if let Some(h) = &hold
                    && self.state.drag.is_none()
                {
                    st.drag_elems = h
                        .elems
                        .iter()
                        .filter_map(|e| scene.elements.id(GraphIndex::role(*e)))
                        .collect();
                    st.drag_offset = [h.offset.0 as f32, h.offset.1 as f32];
                }
                let st = Arc::new(st);
                *self.elem_state = Some((key.0, key.1, key.2, st.clone()));
                st
            }
        };
        let Some(gpu) = self.gpu.as_deref_mut() else {
            return;
        };
        let frame = gpu.next_frame();
        if self.plugins.minimap.is_some() {
            self.drawn = Some((scene.clone(), st.clone(), clock, frame));
        }
        let mut paint = DiagramPaint::new(scene, st, [tf.origin.x, tf.origin.y], tf.scale, frame);
        paint.clock = clock;
        painter.add(paint.into_shape(painter.clip_rect()));
    }

    /// 框选区域与 tooltip（内容上面）。示例：拖框时 -> 一个半透明的强调色矩形。
    fn overlay(&self, painter: &Painter, tf: Transform) {
        let accent = Color32::from_rgb(0x17, 0x83, 0xFF);
        let to_s = |p: (f64, f64)| {
            pos2(
                tf.origin.x + p.0 as f32 * tf.scale,
                tf.origin.y + p.1 as f32 * tf.scale,
            )
        };
        match &self.state.region {
            Some(Region::Rect(a, b)) => {
                let r = Rect::from_two_pos(to_s(*a), to_s(*b));
                painter.rect_filled(r, 0.0, accent.gamma_multiply(0.12));
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, accent), egui::StrokeKind::Inside);
            }
            Some(Region::Lasso(pts)) if pts.len() >= 2 => {
                let v: Vec<Pos2> = pts.iter().map(|p| to_s(*p)).collect();
                painter.add(Shape::closed_line(v, Stroke::new(1.0, accent)));
            }
            _ => {}
        }
        if let Some(text) = &self.plugins.watermark {
            let clip = painter.clip_rect();
            let font = egui::FontId::proportional(14.0);
            let color = Color32::from_rgba_unmultiplied(128, 128, 128, 40);
            let (sx, sy) = (220.0, 120.0);
            let mut y = clip.min.y + 40.0;
            let mut row = 0;
            while y < clip.max.y {
                let mut x = clip.min.x + 20.0 + if row % 2 == 1 { sx / 2.0 } else { 0.0 };
                while x < clip.max.x {
                    painter.text(
                        pos2(x, y),
                        egui::Align2::LEFT_CENTER,
                        text,
                        font.clone(),
                        color,
                    );
                    x += sx;
                }
                y += sy;
                row += 1;
            }
        }
        // 图例项不是图元素：不出 tooltip（G6 的图例在另一张画布上）。
        if self.plugins.tooltip
            && let (Some(e), Some(p)) = (self.state.hover, self.pointer)
            && !matches!(e, Elem::Legend(_))
        {
            let label = self.label(e);
            let text = if label.is_empty() {
                format!("{e:?}")
            } else {
                label
            };
            let font = egui::FontId::proportional(12.0);
            let galley = painter.layout_no_wrap(text, font, Color32::from_gray(30));
            let r = Rect::from_min_size(p + vec2(12.0, 12.0), galley.size() + vec2(16.0, 10.0));
            painter.rect_filled(r, 4.0, Color32::WHITE);
            painter.rect_stroke(
                r,
                4.0,
                Stroke::new(1.0, Color32::from_gray(200)),
                egui::StrokeKind::Inside,
            );
            painter.galley(r.min + vec2(8.0, 5.0), galley, Color32::from_gray(30));
        }
    }

    /// 元素的标签文字（几何里同 Role 的文字图元，多行用空格连）。示例：节点 "A" -> `"A"`。
    fn label(&self, e: Elem) -> String {
        let role = GraphIndex::role(e);
        let mut out = String::new();
        for p in &self.geom.prims {
            if let vizshape::geom::Prim::Text { label, role: r, .. } = p
                && (GraphIndex::elem(*r) == Some(e) || *r == role)
            {
                for line in &label.lines {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.extend(line.iter().map(|s| s.text.as_str()));
                }
            }
        }
        out
    }
}

impl Content for GraphContent<'_> {
    /// 网格线 → 内容（GPU / CPU）→ 框选、水印、tooltip。
    fn paint(&mut self, painter: &Painter, tf: Transform) {
        self.grid(painter, tf);
        self.content(painter, tf);
        self.overlay(painter, tf);
    }

    /// 大图（> 400 个块）的缩略图画成一张贴图（按几何与尺寸缓存）；小图走默认的矩形块。
    fn minimap(
        &mut self,
        painter: &Painter,
        thumb: Rect,
        origin: Pos2,
        k: f32,
        alpha: f32,
    ) -> bool {
        // 判断大小用命中索引的节点数（每帧都调，不能每帧遍历图元）。
        if self.index.nodes.len() <= 400 {
            return false;
        }
        let ppp = painter.ctx().pixels_per_point();
        let size = [
            (thumb.width() * ppp).round().max(1.0) as usize,
            (thumb.height() * ppp).round().max(1.0) as usize,
        ];
        let key = Arc::as_ptr(self.geom) as usize;
        let fresh = !matches!(&*self.thumb, Some((g, s, _)) if *g == key && *s == size);
        if fresh {
            let items = minimap_items(self.geom, 0.0);
            let mut img = egui::ColorImage::filled(size, Color32::TRANSPARENT);
            let item = Color32::from_rgb(0x94, 0xA3, 0xB8);
            let off = (origin - thumb.min) * ppp;
            for r in &items {
                let x0 = (off.x + r.x as f32 * k * ppp).floor().max(0.0) as usize;
                let y0 = (off.y + r.y as f32 * k * ppp).floor().max(0.0) as usize;
                let x1 = ((off.x + (r.x + r.w) as f32 * k * ppp).ceil() as usize)
                    .max(x0 + 1)
                    .min(size[0]);
                let y1 = ((off.y + (r.y + r.h) as f32 * k * ppp).ceil() as usize)
                    .max(y0 + 1)
                    .min(size[1]);
                for y in y0.min(size[1])..y1 {
                    for x in x0.min(size[0])..x1 {
                        img[(x, y)] = item;
                    }
                }
            }
            let tex = painter.ctx().load_texture(
                "eguidiagram minimap",
                img,
                egui::TextureOptions::LINEAR,
            );
            *self.thumb = Some((key, size, tex));
        }
        if let Some((_, _, tex)) = &*self.thumb {
            painter.image(
                tex.id(),
                thumb,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE.gamma_multiply(alpha.clamp(0.0, 1.0)),
            );
        }
        true
    }

    /// G6 minimap 的内容：主内容走了 GPU 时把同一份场景按缩略图的视图再画一次（同一帧号，另一个视图槽；只画
    /// 主图形；场景按主视图档位编译，线宽随视图等比缩小）；否则 CPU 画去掉文字的几何（按几何缓存），按
    /// [`crate::paint::thumbnail_shapes`] 同样等比缩小主视图的形状。G6 的缩略图按 `shape: "key"` 复制每个元素的主图形。
    ///
    /// 示例：GPU 场景就绪 -> 再加一个 `key_shapes_only` 的 paint 回调；没有 GPU -> 节点框与边，没有标签；
    /// 两条路径下 `lineWidth 1` 的边在主视图 `1`、缩略图 `0.08` 时都宽 `0.08`。
    fn minimap_shapes(&mut self, painter: &Painter, tf: Transform, main_scale: f32) {
        #[cfg(feature = "gpu")]
        if let Some((scene, st, clock, frame)) = self.drawn.take() {
            let mut paint = crate::gpu::DiagramPaint::new(
                scene,
                st,
                [tf.origin.x, tf.origin.y],
                tf.scale,
                frame,
            );
            paint.clock = clock;
            paint.key_shapes_only = true;
            painter.add(paint.into_shape(painter.clip_rect()));
            return;
        }
        let key = Arc::as_ptr(self.geom) as usize;
        let keys = match &*self.keys {
            Some((k, g)) if *k == key => g.clone(),
            _ => {
                let mut g = Geometry::clone(self.geom);
                g.prims
                    .retain(|p| !matches!(p, vizshape::geom::Prim::Text { .. }));
                let g = Arc::new(g);
                *self.keys = Some((key, g.clone()));
                g
            }
        };
        painter.extend(crate::paint::thumbnail_shapes(
            painter, &keys, main_scale, tf, self.style,
        ));
    }

    /// egui 输入 → 图事件：按下 / 移动 / 松开 / 双击 / 离开、键盘（有焦点时 Tab / Shift+Tab 移动光标，
    /// Space / Enter 选中，`C` 折叠）；画布平移由图状态机决定（按在元素上拖动不再平移）。
    fn navs(
        &mut self,
        ui: &Ui,
        response: &Response,
        rect: Rect,
        view: &View,
        navs: Vec<Nav>,
    ) -> Vec<Nav> {
        let s = view.scale;
        let to_c = |p: Pos2| {
            (
                f64::from(p.x - rect.min.x) / s + view.x - self.pad,
                f64::from(p.y - rect.min.y) / s + view.y - self.pad,
            )
        };
        let tol = 5.0 / s;
        let (pressed, released, m) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.modifiers,
            )
        });
        let mods = Mods {
            shift: m.shift,
            ctrl: m.command || m.ctrl,
            alt: m.alt,
        };
        let mut out: Vec<Nav> = Vec::new();
        let mut pan = false;
        let pointer = response.hover_pos().or(if self.state.press.is_some() {
            response.interact_pointer_pos()
        } else {
            None
        });
        self.pointer = response.hover_pos();
        let mut dbl_on_elem = false;
        match pointer {
            Some(p) => {
                let at = to_c(p);
                let hit = self.index.hit(at, tol);
                if pressed && response.hovered() {
                    self.event(Event::Press { at, hit, mods }, &mut out, &mut pan);
                }
                self.event(Event::Move { at, hit }, &mut out, &mut pan);
                if released && self.state.press.is_some() {
                    self.event(Event::Release { at, hit }, &mut out, &mut pan);
                }
                if response.double_clicked() {
                    dbl_on_elem = hit.is_some();
                    self.event(Event::DoubleClick { hit }, &mut out, &mut pan);
                }
            }
            None => {
                if released && let Some(pr) = self.state.press.clone() {
                    self.event(
                        Event::Release {
                            at: pr.last,
                            hit: None,
                        },
                        &mut out,
                        &mut pan,
                    );
                }
                if self.state.press.is_none() {
                    self.event(Event::Leave, &mut out, &mut pan);
                }
            }
        }
        if response.has_focus() {
            let keys = ui.input(|i| {
                let mut v = Vec::new();
                for e in &i.events {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } = e
                    {
                        v.push(match key {
                            egui::Key::Tab if modifiers.shift => GraphKey::Prev,
                            egui::Key::Tab => GraphKey::Next,
                            egui::Key::Space | egui::Key::Enter => GraphKey::Toggle,
                            egui::Key::C => GraphKey::Collapse,
                            egui::Key::Backspace | egui::Key::Delete => GraphKey::Clear,
                            _ => continue,
                        });
                    }
                }
                v
            });
            for k in keys {
                self.event(Event::Key(k), &mut out, &mut pan);
            }
        }
        // 画布平移：只有状态机判定为平移画布（空白处拖动、drag-canvas 开）时才平移；按在元素上拖是拖元素。
        let canvas_drag = pan
            || self
                .state
                .press
                .as_ref()
                .is_some_and(|p| p.gesture == graph::Gesture::Pan && p.hit.is_none());
        for nav in navs {
            match nav {
                Nav::Drag { .. } if !(canvas_drag && self.behaviors.drag_canvas) => {}
                Nav::Toggle { .. } if dbl_on_elem => {}
                n if self.behaviors.canvas(&n) => out.push(n),
                _ => {}
            }
        }
        if self.state.press.is_some() || self.state.drag.is_some() {
            ui.ctx().request_repaint();
        }
        out
    }
}

/// CPU 路径：按交互状态改每个元素的外观，拖动中的元素平移（`starts` 是每个图元的形状起点）。
///
/// 示例：选中节点 1 -> 节点 1 的形状换成 selected 外观；拖动节点 2 -> 它的形状平移 `offset × 缩放`。
fn decorate(
    state: &State,
    table: &[[Look; 4]; 4],
    geom: &Geometry,
    starts: &[usize],
    shapes: &mut [Shape],
    tf: Transform,
) {
    let drag = state.drag.as_ref();
    for (i, prim) in geom.prims.iter().enumerate() {
        let Some(e) = GraphIndex::elem(prim.role()) else {
            continue;
        };
        let (Some(&a), Some(&b)) = (starts.get(i), starts.get(i + 1)) else {
            break;
        };
        if let Some(look) = look_of(state, e, table) {
            for s in &mut shapes[a..b] {
                restyle(s, &look, tf.scale);
            }
        }
        if let Some(d) = drag
            && d.elems.contains(&e)
        {
            let v = vec2(d.offset.0 as f32, d.offset.1 as f32) * tf.scale;
            for s in &mut shapes[a..b] {
                s.translate(v);
            }
        }
    }
}

/// 交互状态 → GPU 元素状态（元素号按场景的元素表）：选中、active 字节，选中 / 激活标志，变淡的图例项，
/// 拖动的元素与平移。
///
/// 示例：选中节点 1 -> `bytes[1] == E_SELECTED`、`any_selected`。
#[cfg(feature = "gpu")]
pub fn elem_state(state: &State, elements: &crate::gpu::Elements) -> crate::gpu::ElemState {
    use vizgpu::state::{E_ACTIVE, E_SELECTED};
    use vizshape::geom::Role;
    let id = |e: Elem| elements.id(GraphIndex::role(e));
    let mut st = crate::gpu::ElemState::default();
    for e in &state.selected {
        if let Some(i) = id(*e) {
            st.set(i, E_SELECTED);
        }
    }
    for e in &state.active {
        if let Some(i) = id(*e) {
            st.set(i, E_ACTIVE);
        }
    }
    // 图例项：变淡的项在图例槽里置 `LEGEND_DIM` 位（图例槽的样式只认这一位）。
    let base = elements.nodes + elements.edges + elements.clusters;
    for (k, role) in elements.others.iter().enumerate() {
        if let Role::Legend(item) = *role
            && vizcomp::graph::legend_dimmed(&state.legend, item)
        {
            st.set(base + k as u32, crate::gpu::state::LEGEND_DIM);
        }
    }
    st.any_selected = !state.selected.is_empty();
    st.any_active = state.dim_others && !state.active.is_empty();
    if let Some(d) = &state.drag {
        st.drag_elems = d.elems.iter().filter_map(|e| id(*e)).collect();
        st.drag_offset = [d.offset.0 as f32, d.offset.1 as f32];
    }
    st
}
