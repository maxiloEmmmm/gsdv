//! 图浏览 + G6 交互控件（`docs/g6-design.md` §9.7）：在 [`crate::view`] 的浏览（平移、缩放、小地图、焦点）之上，
//! 把 egui 输入换成 `vizcomp::graph` 事件（命中用 [`GraphIndex`]），状态归宿主（[`GraphView`]），内容走 GPU
//! （feature `gpu`、有设备、场景已编译）或 CPU（同一份外观表，[`crate::interact::restyle`]）。
//!
//! 宿主要做的：拖动结束（[`Action::DragEnd`]）按新位置重建几何、折叠（[`Action::ToggleCollapse`]）带折叠集合
//! 重新解析与布局——都在 [`GraphResponse::actions`] 里交给宿主；其余（选中、悬停、聚焦、平移、框选）控件自己处理。
//!
//! 插件：`grid-line`（内容下面的网格）、`watermark`（平铺的淡字）、`tooltip`（悬停元素的标签）、`minimap`（浏览
//! 自带；大图用缩略贴图，不每帧画几千个块）。

use crate::interact::{GraphIndex, Look, look_of, looks, restyle};
use crate::paint::{Transform, shapes_into};
use crate::style::Style;
use crate::view::{Browse, Content, Options, minimap_items, show_with};
use egui::{Color32, Painter, Pos2, Rect, Response, Shape, Stroke, Ui, pos2, vec2};
use std::sync::Arc;
use vizcomp::graph::{
    self, Action, Behaviors, Elem, Event, GraphKey, Mods, Region, State, Topology,
};
use vizcomp::pan_zoom::{Nav, View};
use vizshape::geom::Geometry;

/// 插件开关（G6 `plugins` 里能对上的）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plugins {
    /// 悬停元素时在指针旁显示它的标签。
    pub tooltip: bool,
    /// 网格线：(格子边长 内容单位, 线色, 跟着画布缩放)。
    pub grid_line: Option<(f32, Color32, bool)>,
    /// 水印文字。
    pub watermark: Option<String>,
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
    /// GPU 缓存（没有时走 CPU）。
    #[cfg(feature = "gpu")]
    pub gpu: Option<crate::gpu::GpuDiagram>,
    /// GPU 状态（修订号、元素表地址、状态）。
    #[cfg(feature = "gpu")]
    elem_state: Option<(u64, usize, Arc<crate::gpu::ElemState>)>,
}

/// 控件的结果。
pub struct GraphResponse {
    /// egui 响应。
    pub response: Response,
    /// 这一帧宿主要处理的动作：`DragEnd`（重建几何）、`ToggleCollapse`（重新布局）、`Select`（选中变了）。
    pub actions: Vec<Action>,
    /// 这一帧画内容走了 GPU。
    pub gpu: bool,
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
    /// 悬停的指针位置（tooltip）。
    pointer: Option<Pos2>,
    /// 外观表。
    looks: [[Look; 4]; 4],
    /// GPU。
    #[cfg(feature = "gpu")]
    gpu: Option<&'a mut crate::gpu::GpuDiagram>,
    /// GPU 状态缓存。
    #[cfg(feature = "gpu")]
    elem_state: &'a mut Option<(u64, usize, Arc<crate::gpu::ElemState>)>,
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
    let dark = {
        let bg = style.palette_for(geom).bg;
        0.299 * f32::from(bg.r()) + 0.587 * f32::from(bg.g()) + 0.114 * f32::from(bg.b()) < 128.0
    };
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
        pointer: None,
        looks: looks(
            dark,
            gv.behaviors.click_select.is_some_and(|c| c.unselected),
        ),
        #[cfg(feature = "gpu")]
        gpu: gv.gpu.as_mut(),
        #[cfg(feature = "gpu")]
        elem_state: &mut gv.elem_state,
        used_gpu: false,
    };
    // 节点-边图没有时序图的表头：关掉冻结表头，省掉每帧扫一遍图元找参与者。
    let opts = Options {
        frozen_header: false,
        // Tab / Shift+Tab 在节点间移键盘光标（不切换 egui 焦点）。
        lock_tab: true,
        ..*opts
    };
    let response = show_with(ui, geom, style, &mut gv.browse, &opts, &mut content);
    GraphResponse {
        response,
        actions: content.out,
        gpu: content.used_gpu,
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
                Action::Pan(_) => *pan = true,
                Action::Focus(e) => {
                    if let Some((x, y)) = self.index.center(*e) {
                        navs.push(Nav::Center {
                            x: x + self.pad,
                            y: y + self.pad,
                        });
                    }
                }
                Action::DragEnd { .. } | Action::ToggleCollapse(_) | Action::Select(_) => {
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

    /// 内容：GPU 回调（有场景时）或按状态改过外观的 CPU 形状。示例：GPU 场景就绪 -> 一个 paint 回调。
    fn content(&mut self, painter: &Painter, tf: Transform) {
        #[cfg(feature = "gpu")]
        if self.gpu_content(painter, tf) {
            self.used_gpu = true;
            return;
        }
        let mut shapes = Vec::new();
        let mut starts = Vec::with_capacity(self.geom.prims.len() + 1);
        shapes_into(
            painter,
            self.geom,
            tf,
            self.style,
            &mut shapes,
            &mut |_, at| starts.push(at),
        );
        let drag = self.state.drag.clone();
        for (i, prim) in self.geom.prims.iter().enumerate() {
            let Some(e) = GraphIndex::elem(prim.role()) else {
                continue;
            };
            let (Some(&a), Some(&b)) = (starts.get(i), starts.get(i + 1)) else {
                break;
            };
            if let Some(look) = look_of(self.state, e, &self.looks) {
                for s in &mut shapes[a..b] {
                    restyle(s, &look, tf.scale);
                }
            }
            if let Some(d) = &drag
                && d.elems.contains(&e)
            {
                let v = vec2(d.offset.0 as f32, d.offset.1 as f32) * tf.scale;
                for s in &mut shapes[a..b] {
                    s.translate(v);
                }
            }
        }
        painter.extend(shapes);
    }

    /// GPU 内容：场景就绪时加 paint 回调，状态变了才重建 `ElemState`。返回是否画了。
    ///
    /// 示例：第一帧（后台编译中）-> `false`（这一帧走 CPU）；之后 -> `true`。
    #[cfg(feature = "gpu")]
    fn gpu_content(&mut self, painter: &Painter, tf: Transform) -> bool {
        use crate::gpu::DiagramPaint;
        let Some(gpu) = self.gpu.as_deref_mut() else {
            return false;
        };
        let ctx = painter.ctx().clone();
        let now = ctx.input(|i| i.time);
        let Some(scene) = gpu.scene(&ctx, self.geom, self.style, tf.scale, now) else {
            return false;
        };
        let key = (*self.rev, Arc::as_ptr(&scene) as usize);
        let st = match &*self.elem_state {
            Some((r, s, st)) if (*r, *s) == key => st.clone(),
            _ => {
                let st = Arc::new(elem_state(self.state, &scene.elements));
                *self.elem_state = Some((key.0, key.1, st.clone()));
                st
            }
        };
        let frame = gpu.next_frame();
        let paint = DiagramPaint::new(scene, st, [tf.origin.x, tf.origin.y], tf.scale, frame);
        painter.add(paint.into_shape(painter.clip_rect()));
        true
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
        if self.plugins.tooltip
            && let (Some(e), Some(p)) = (self.state.hover, self.pointer)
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
                        img.pixels[y * size[0] + x] = item;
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

/// 交互状态 → GPU 元素状态（元素号按场景的元素表）：选中、active 字节，选中 / 激活标志，拖动的元素与平移。
///
/// 示例：选中节点 1 -> `bytes[1] == E_SELECTED`、`any_selected`。
#[cfg(feature = "gpu")]
pub fn elem_state(state: &State, elements: &crate::gpu::Elements) -> crate::gpu::ElemState {
    use vizgpu::state::{E_ACTIVE, E_SELECTED};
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
    st.any_selected = !state.selected.is_empty();
    st.any_active = state.dim_others && !state.active.is_empty();
    if let Some(d) = &state.drag {
        st.drag_elems = d.elems.iter().filter_map(|e| id(*e)).collect();
        st.drag_offset = [d.offset.0 as f32, d.offset.1 as f32];
    }
    st
}
