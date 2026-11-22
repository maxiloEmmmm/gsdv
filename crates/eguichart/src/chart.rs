//! egui 图表控件：spec / 数据 / prepare 由 termchart 的 `Chart` 管理（窗口、颜色记忆、关键帧），
//! 这里只加像素布局、网格缓存、动画与 egui 输入。
//!
//! 事件架构（gsdv `docs/gui-event-architecture.md`）：控件不修改交互状态，[`Chart::show`] 返回
//! [`Action`]，宿主在 `AppEvent` 处理函数里（或拥有状态的当前 UI pass 里）`state.apply(action)`；
//! [`ChartResponse::next_frame`] 只是唤醒时间（动画进度由时钟算出，不是业务状态）。

use crate::animate::{self, Anim};
use crate::canvas::{Canvas, Output};
use crate::layout::{LayoutOptions, layout};
use crate::paint::{PaintInput, paint_plan};
use crate::plan::Plan;
use crate::text::{Fonts, TextMetrics};
use egui::{Pos2, Rect, Sense, Shape, Vec2, pos2};
use std::sync::Arc;
use std::time::{Duration, Instant};
use termchart::data::Table;
use termchart::model::Prepared;
use termchart::opts::Opt;
use termchart::prepare::SpecError;
use termchart::state::{Action, ChartState};

/// [`Chart::show`] 的结果。
pub struct ChartResponse {
    /// egui 响应（悬停、点击、拖动）。
    pub response: egui::Response,
    /// 交给宿主 `state.apply` 的动作。
    pub actions: Vec<Action>,
    /// 动画进行中时下一帧的时间（宿主交给 `request_repaint_after` / uiloop `wake_at`）。
    pub next_frame: Option<Instant>,
}

#[derive(Clone, PartialEq)]
struct PlanKey {
    size: (u32, u32),
    layout: u64,
    metrics: (u32, u32),
}

#[derive(Clone, PartialEq)]
struct PaintKey {
    plan: usize,
    origin: (u32, u32),
    style: u64,
    ppp: u32,
}

/// egui 图表。
pub struct Chart {
    inner: termchart::Chart,
    prepared: Option<Arc<Prepared>>,
    plan: Option<Arc<Plan>>,
    plan_key: Option<PlanKey>,
    options: LayoutOptions,
    cache: Option<(PaintKey, Arc<Output>)>,
    /// 绘制时发现还缺的图片地址（图形树、图例标记；image mark 的由 termchart 列出）。
    missing_images: Vec<String>,
    anim: Anim,
    animate_updates: bool,
    animate_enter: bool,
    first: bool,
}

impl Chart {
    /// 由 spec 创建。
    pub fn new(spec: Opt) -> Chart {
        Chart::wrap(termchart::Chart::new(spec))
    }

    /// 由 JSON 创建（G2 兼容写法）。
    pub fn from_json(text: &str) -> Result<Chart, SpecError> {
        Ok(Chart::wrap(termchart::Chart::from_json(text)?))
    }

    /// 包装一个已有的 termchart 图表（例如在后台线程已经 `prepare` 过的）。
    pub fn from_core(inner: termchart::Chart) -> Chart {
        Chart::wrap(inner)
    }

    fn wrap(inner: termchart::Chart) -> Chart {
        Chart {
            inner,
            prepared: None,
            plan: None,
            plan_key: None,
            options: LayoutOptions::default(),
            cache: None,
            missing_images: Vec::new(),
            anim: Anim::default(),
            animate_updates: true,
            animate_enter: false,
            first: true,
        }
    }

    /// 共享核心（spec、数据、prepare）。
    pub fn core(&self) -> &termchart::Chart {
        &self.inner
    }

    /// 共享核心（可变）：`set_data`、`push_rows`、`set_window` 等直接用 termchart 的接口。
    pub fn core_mut(&mut self) -> &mut termchart::Chart {
        &mut self.inner
    }

    /// 替换 spec。
    pub fn set_spec(&mut self, spec: Opt) {
        self.inner.set_spec(spec);
    }

    /// 替换数据。
    pub fn set_data(&mut self, table: Table) {
        self.inner.set_data(table);
    }

    /// 文字框度量（对照 G2 node 快照时用 [`TextMetrics::G2_NODE`]）。
    pub fn set_text_metrics(&mut self, metrics: TextMetrics) {
        self.options.metrics = metrics;
        self.plan_key = None;
    }

    /// 数据更新时播放 update 动画（G2 morphing，默认开启）。
    pub fn set_animate_updates(&mut self, on: bool) {
        self.animate_updates = on;
    }

    /// 第一次显示时播放 enter 动画（G2 默认开启；控件默认关闭，由宿主决定）。
    pub fn set_animate_enter(&mut self, on: bool) {
        self.animate_enter = on;
    }

    /// 立即播放 enter 动画。
    pub fn play_enter(&mut self, now: Instant) {
        if let Some(plan) = &self.plan {
            self.anim.enter(plan, now);
        }
    }

    /// prepare 错误。
    pub fn error(&self) -> Option<&SpecError> {
        self.inner.error()
    }

    /// 最近一次布局。
    pub fn plan(&self) -> Option<&Arc<Plan>> {
        self.plan.as_ref()
    }

    /// 按尺寸布局（缓存：prepare 结果、尺寸、影响布局的状态不变时复用）。
    pub fn layout(
        &mut self,
        size: Vec2,
        state: &ChartState,
        fonts: &dyn Fonts,
        now: Instant,
    ) -> Option<Arc<Plan>> {
        self.inner.advance_keyframes(now);
        let prepared = self.inner.prepare().ok()?.clone();
        let changed = !self
            .prepared
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, &prepared));
        let key = PlanKey {
            size: (size.x.to_bits(), size.y.to_bits()),
            layout: state.layout_key(),
            metrics: (
                self.options.metrics.line_ratio.to_bits(),
                self.options.metrics.line_offset.to_bits(),
            ),
        };
        if changed || self.plan_key.as_ref() != Some(&key) || self.plan.is_none() {
            let plan = Arc::new(layout(&prepared, size, state, fonts, &self.options));
            let old = self.plan.replace(plan.clone());
            if self.first {
                self.first = false;
                if self.animate_enter {
                    self.anim.enter(&plan, now);
                }
            } else if changed
                && self.animate_updates
                && let Some(old) = old
            {
                self.anim.update(&old, &plan, now);
            }
            self.prepared = Some(prepared);
            self.plan_key = Some(key);
            self.cache = None;
        }
        self.plan.clone()
    }

    /// 还缺的图片地址（不是 `data:` URI、宿主也还没提供）：宿主读取后调用
    /// [`Chart::provide_image`]，图表下一次绘制就会画出图片。
    pub fn image_sources(&self) -> Vec<String> {
        let mut out = self.inner.image_sources();
        for src in &self.missing_images {
            if !out.contains(src) && !self.inner.images().has(src) {
                out.push(src.clone());
            }
        }
        out
    }

    /// 提供一张图片（编码数据：PNG / JPEG / GIF / WebP）。像素在绘制时后台解码。
    pub fn provide_image(
        &mut self,
        src: &str,
        bytes: Vec<u8>,
    ) -> Result<(), termchart::image::ImageError> {
        self.inner.provide_image(src, bytes)?;
        self.missing_images.retain(|s| s != src);
        self.cache = None;
        Ok(())
    }

    /// 提供宿主后台线程建好的图片（[`termchart::image::LoadedImage::from_bytes`]）：UI 线程只插入，
    /// 不解码。
    pub fn provide_loaded_image(&mut self, src: &str, image: termchart::image::LoadedImage) {
        self.inner.provide_loaded_image(src, image);
        self.missing_images.retain(|s| s != src);
        self.cache = None;
    }

    /// 提供宿主解码好的图片（RGBA8，行优先）。
    pub fn provide_image_rgba(
        &mut self,
        src: &str,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<(), termchart::image::ImageError> {
        self.inner.provide_image_rgba(src, width, height, rgba)?;
        self.missing_images.retain(|s| s != src);
        self.cache = None;
        Ok(())
    }

    /// 画到形状列表（坐标原点为 `origin`）。`fonts` 是 egui 上下文。
    pub fn paint(
        &mut self,
        fonts: &dyn Fonts,
        rect: Rect,
        state: &ChartState,
        now: Instant,
        pixels_per_point: f32,
    ) -> Arc<Output> {
        let Some(plan) = self.layout(rect.size(), state, fonts, now) else {
            return Arc::new(self.error_output(fonts, rect));
        };
        let frame = self.anim.frame(&plan, now);
        let key = PaintKey {
            plan: Arc::as_ptr(&plan) as usize,
            origin: (rect.min.x.to_bits(), rect.min.y.to_bits()),
            style: style_key(state),
            ppp: pixels_per_point.to_bits(),
        };
        if frame.is_none()
            && let Some((k, out)) = &self.cache
            && *k == key
        {
            return out.clone();
        }
        let local = Rect::from_min_size(Pos2::ZERO, rect.size());
        let mut canvas = Canvas::new(
            fonts,
            self.options.metrics,
            pixels_per_point,
            local.expand(4096.0),
        );
        canvas.images = Some(self.inner.images());
        let input = PaintInput {
            plan: &plan,
            styles: &plan.styles,
            state,
            animated: frame.as_ref().map(|f| f.elements.as_slice()),
            alpha: frame.as_ref().map(|f| f.alpha.as_slice()),
        };
        paint_plan(&input, &mut canvas);
        let pending_images = canvas.pending_images;
        let missing = std::mem::take(&mut canvas.missing_images);
        let mut out = canvas.finish();
        for src in missing {
            if !self.missing_images.contains(&src) {
                self.missing_images.push(src);
            }
        }
        let delta = rect.min.to_vec2();
        if delta != Vec2::ZERO {
            for (clip, shape) in &mut out {
                *clip = clip.translate(delta);
                shape.translate(delta);
            }
        }
        let out = Arc::new(out);
        // 图片还在后台解码时不缓存：解码线程完成后请求重绘，下一帧重画。
        if frame.is_none() && !pending_images {
            self.cache = Some((key, out.clone()));
        }
        out
    }

    fn error_output(&self, fonts: &dyn Fonts, rect: Rect) -> Output {
        let mut canvas = Canvas::new(fonts, self.options.metrics, 1.0, rect.expand(4096.0));
        if let Some(e) = self.inner.error() {
            canvas.text(
                &format!("图表配置错误 {e}"),
                rect.min + egui::vec2(4.0, 4.0),
                12.0,
                egui::Color32::from_rgb(220, 80, 80),
                egui::vec2(0.0, 0.0),
                0.0,
                false,
            );
        }
        canvas.finish()
    }

    /// 动画进行中时下一帧的时间。
    pub fn next_frame(&self, now: Instant) -> Option<Instant> {
        let a = self.anim.next_frame(now);
        let k = self
            .inner
            .next_frame(now)
            .filter(|_| self.inner.keyframe_step().is_some());
        match (a, k) {
            (Some(a), Some(k)) => Some(a.min(k)),
            (a, k) => a.or(k),
        }
    }

    /// 在 egui 里显示：分配 `size` 的区域、处理输入、绘制。返回动作与下一帧时间。
    pub fn show(&mut self, ui: &mut egui::Ui, size: Vec2, state: &ChartState) -> ChartResponse {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        if response.clicked() {
            // 单击取得焦点（只在点击这一帧请求，不每帧抢焦点）：之后滚轮缩放、方向键导航。
            response.request_focus();
        }
        let now = Instant::now();
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let out = self.paint(&ctx, rect, state, now, ppp);
        let painter = ui.painter_at(rect);
        for (clip, shape) in out.iter() {
            painter
                .with_clip_rect(clip.intersect(rect))
                .add(shape.clone());
        }
        let actions = match &self.plan {
            Some(plan) => crate::interact::from_egui(plan, state, &response, rect, ui),
            None => Vec::new(),
        };
        if let Some(plan) = &self.plan {
            let mut overlay = Canvas::new(&ctx, self.options.metrics, ppp, rect);
            crate::tooltip::paint_overlay(plan, state, &mut overlay, rect.min.to_vec2());
            for (clip, shape) in overlay.finish() {
                painter.with_clip_rect(clip).add(shape);
            }
        }
        let next_frame = self.next_frame(now);
        ChartResponse {
            response,
            actions,
            next_frame,
        }
    }

    /// 画浮层（tooltip、十字线、框选）到形状列表（离屏、测试用）。
    pub fn paint_overlay(
        &self,
        fonts: &dyn Fonts,
        rect: Rect,
        state: &ChartState,
        ppp: f32,
    ) -> Output {
        let mut overlay = Canvas::new(fonts, self.options.metrics, ppp, rect);
        if let Some(plan) = &self.plan {
            crate::tooltip::paint_overlay(plan, state, &mut overlay, rect.min.to_vec2());
        }
        overlay.finish()
    }

    /// 抽象输入（像素坐标，相对图表左上角）→ 动作。
    pub fn handle(&self, state: &ChartState, input: termchart::Input) -> Vec<Action> {
        match &self.plan {
            Some(plan) => crate::interact::handle(plan, state, input),
            None => Vec::new(),
        }
    }

    /// 动画总时长（测试、宿主调度用）。
    pub fn animating(&self, now: Instant) -> bool {
        self.anim.next_frame(now).is_some()
    }

    /// 动画时长（默认 G2 主题 300ms）。
    pub fn set_animation_duration(&mut self, d: Duration) {
        self.anim.default_duration = d;
    }
}

/// 只影响绘制的交互状态摘要（高亮、选中、图例高亮）：变了就重新细分。
fn style_key(state: &ChartState) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut a: Vec<&str> = state.active.iter().map(|s| &**s).collect();
    a.sort_unstable();
    a.hash(&mut h);
    let mut s: Vec<&str> = state.selected.iter().map(|s| &**s).collect();
    s.sort_unstable();
    s.hash(&mut h);
    let mut l: Vec<String> = state
        .legend_active
        .iter()
        .map(|((v, k), x)| format!("{v}/{k}/{x}"))
        .collect();
    l.sort();
    l.hash(&mut h);
    let mut hv: Vec<&str> = state.hover.iter().map(|s| &**s).collect();
    hv.sort_unstable();
    hv.hash(&mut h);
    h.finish()
}

/// 把形状列表画到 painter（宿主自己布局时用）。
pub fn paint_into(painter: &egui::Painter, out: &Output) {
    for (clip, shape) in out.iter() {
        painter.with_clip_rect(*clip).add(shape.clone());
    }
}

/// 局部坐标转换的小工具。
pub fn local(p: Pos2, rect: Rect) -> Pos2 {
    pos2(p.x - rect.min.x, p.y - rect.min.y)
}

impl Chart {
    /// 不经过 egui 显示时用的整帧形状（离屏渲染）：图 + 浮层。
    pub fn frame_shapes(
        &mut self,
        fonts: &dyn Fonts,
        rect: Rect,
        state: &ChartState,
        now: Instant,
        ppp: f32,
    ) -> Vec<(Rect, Shape)> {
        let mut out: Vec<(Rect, Shape)> = self
            .paint(fonts, rect, state, now, ppp)
            .iter()
            .cloned()
            .collect();
        out.extend(self.paint_overlay(fonts, rect, state, ppp));
        out
    }

    /// 动画帧（测试用）。
    pub fn anim(&self) -> &Anim {
        &self.anim
    }

    /// 内部动画模块的帧计算（不缓存）。
    pub fn animated_elements(&self, now: Instant) -> Option<animate::Frame> {
        self.plan.as_ref().and_then(|p| self.anim.frame(p, now))
    }
}
