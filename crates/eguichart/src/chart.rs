//! egui 图表控件：spec / 数据 / prepare 由 termchart 的 `Chart` 管理（窗口、颜色记忆、关键帧），
//! 这里只加像素布局、网格缓存、动画与 egui 输入。
//!
//! 事件架构（gsdv `docs/gui-event-architecture.md`）：控件不修改交互状态，[`Chart::show`] 返回
//! [`Action`]，宿主在 `AppEvent` 处理函数里（或拥有状态的当前 UI pass 里）`state.apply(action)`；
//! [`ChartResponse::next_frame`] 只是唤醒时间（动画进度由时钟算出，不是业务状态）。

use crate::animate::{Anim, AnimInput, AnimIr, AnimSource};
use crate::build::{self, ChartScene, SceneJob, SceneKey, SceneParams};
use crate::canvas::{Canvas, Output};
use crate::layout::{LayoutOptions, layout};
use crate::plan::Plan;
use crate::text::{Fonts, TextMetrics};
use egui::{Pos2, Rect, Sense, Shape, Vec2, pos2};
use egui_kit::helper::keys_badge::{self, KeyMode};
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
    /// 需要在后台构建的场景（只有 [`Chart::show_scene`] 会给出）：宿主在事件处理里
    /// [`Chart::begin_build`]，后台 [`SceneJob::build`]，结果经事件交回 [`Chart::accept_scene`]。
    pub build: Option<SceneJob>,
}

/// 默认同步预算：估计耗时不超过它的场景在 UI 线程同帧构建（小图 resize 没有延迟）。
pub const DEFAULT_SYNC_BUDGET: Duration = Duration::from_micros(800);

/// 没有历史时每行的估计耗时（纳秒，偏保守）。
const DEFAULT_NS_PER_ROW: f64 = 4_000.0;
/// 每次构建的固定开销估计（纳秒）。
const BASE_NS: f64 = 150_000.0;
/// 同一输入连续构建失败（后台崩溃、任务丢失）这么多次后不再重试：GPU 后端退回 CPU 路径，CPU 路径显示错误。
pub const MAX_BUILD_FAILURES: u32 = 3;
/// 构建失败后的第一次退避；之后每次翻倍，最多 [`BUILD_BACKOFF_MAX`]。
const BUILD_BACKOFF: Duration = Duration::from_millis(100);
const BUILD_BACKOFF_MAX: Duration = Duration::from_secs(5);

/// 同一输入（场景摘要）的构建失败记录。
struct BuildFailures {
    key: SceneKey,
    /// 摘要里的 prepare 结果按地址比较：留住它，地址不会被新的 prepare 结果复用。
    _prepared: Arc<Prepared>,
    count: u32,
    retry_at: Instant,
    error: String,
}

#[derive(Clone, PartialEq)]
struct PlanKey {
    size: (u32, u32),
    layout: u64,
    metrics: (u32, u32),
    pixel_ratio: u32,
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
    cache: Option<(PaintKey, Arc<Output>, Vec<egui::TextureHandle>)>,
    anim: Anim,
    animate_updates: bool,
    animate_enter: bool,
    first: bool,
    /// 同步接口（`paint` / `show`）的动画：当前布局的动画来源与正在播放的动画。
    sync_src: Option<Arc<AnimSource>>,
    sync_anim: Option<Arc<AnimIr>>,
    sync_fonts: Option<Arc<dyn Fonts + Send + Sync>>,
    /// 场景状态（装箱：宿主常把图表放进事件枚举，避免枚举变大）。
    sc: Box<SceneState>,
}

/// [`Chart`] 的场景状态（[`Chart::show_scene`]）与图片缺失记录。
struct SceneState {
    /// 绘制时发现还缺的图片地址（图形树、图例标记；image mark 的由 termchart 列出）。
    missing_images: Vec<String>,
    /// 当前场景（[`Chart::show_scene`] 画它）。
    scene: Option<Arc<ChartScene>>,
    /// 场景平移到当前原点后的形状（原点、代数、形状）。
    placed: Option<(Pos2, u64, Arc<Output>)>,
    /// 后台正在构建的代数。
    building: Option<u64>,
    /// 图片每提供一次加一（场景摘要的一部分）。
    images_version: u64,
    /// 上次完整构建（含布局）的耗时（纳秒）与行数：按行数比例估计下次构建的耗时。
    last_build: Option<(f64, usize)>,
    /// 估计耗时不超过它的构建在 UI 线程同帧完成，超过的交给后台。
    sync_budget: Duration,
    /// 上一次 `show_scene` 的区域与 ppp（[`Chart::scene_params`]）。
    last_view: Option<(Rect, f32)>,
    /// [`Chart::release_gpu`] 释放掉的场景的摘要：重建时布局相同就复用 `Chart::plan`。
    released: Option<build::SceneKey>,
    /// 正在播放的动画（[`Chart::accept_scene`] 换入）。
    anim: Option<build::AnimScene>,
    /// [`Chart::play_enter`]：下一次构建带 enter 动画。
    replay_enter: bool,
    /// GPU 交互状态表达不了这张图（[`Chart::state_baked`]）：之后状态烘焙进场景。
    state_baked: bool,
    /// 在构建的任务的输入摘要（失败时按它计数）。
    building_key: Option<(SceneKey, Arc<Prepared>)>,
    /// 构建失败记录（[`Chart::fail_build`]）：退避、超过次数后退回 CPU / 显示错误。
    failures: Option<BuildFailures>,
    /// 这张图不再构建（CPU 路径也失败了 [`MAX_BUILD_FAILURES`] 次）：画错误文字，换数据 / spec 后重试。
    build_error: Option<(SceneKey, String, Arc<Prepared>)>,
    /// 给了 GPU 后端、这张图却走 CPU 路径的原因（buffer 超过设备上限、GPU 构建反复失败；换数据或换后端时清掉）。
    gpu_disabled: Option<String>,
    /// termchart 的 prepare 失败时的关键帧（失败结果按它缓存，termchart 在输入变化时清掉错误）：之前每帧重跑失败的 prepare。
    prepare_failed: Option<Option<(usize, usize)>>,
    /// GPU 后端（[`Chart::set_gpu`]）：有它时场景编译成 GPU buffer，没有时走 CPU 路径。
    #[cfg(feature = "gpu")]
    gpu: Option<crate::gpu::ChartGpu>,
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

    fn wrap(mut inner: termchart::Chart) -> Chart {
        // timingKeyframe 的其余关键帧在后台 prepare：换帧只换缓存，不在 UI 线程 prepare
        // （目标帧还没好时停在当前帧，见 `termchart::Chart::set_keyframe_prefetch`）。
        inner.set_keyframe_prefetch(true);
        Chart {
            inner,
            prepared: None,
            plan: None,
            plan_key: None,
            options: LayoutOptions::default(),
            cache: None,
            anim: Anim::default(),
            animate_updates: true,
            animate_enter: false,
            first: true,
            sync_src: None,
            sync_anim: None,
            sync_fonts: None,
            sc: Box::new(SceneState {
                missing_images: Vec::new(),
                scene: None,
                placed: None,
                building: None,
                images_version: 0,
                last_build: None,
                sync_budget: DEFAULT_SYNC_BUDGET,
                last_view: None,
                released: None,
                anim: None,
                replay_enter: false,
                state_baked: false,
                building_key: None,
                failures: None,
                build_error: None,
                gpu_disabled: None,
                prepare_failed: None,
                #[cfg(feature = "gpu")]
                gpu: None,
            }),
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
        self.sc.gpu_disabled = None;
    }

    /// 替换数据。
    pub fn set_data(&mut self, table: Table) {
        self.inner.set_data(table);
        self.sc.gpu_disabled = None;
    }

    /// prepare（结果由 termchart 缓存；失败按关键帧缓存在这里，不每帧重跑）。
    fn prepared_now(&mut self) -> Option<Arc<Prepared>> {
        if self.inner.error().is_some()
            && self.sc.prepare_failed == Some(self.inner.keyframe_step())
        {
            return None;
        }
        match self.inner.prepare() {
            Ok(p) => {
                self.sc.prepare_failed = None;
                Some(p.clone())
            }
            Err(_) => {
                self.sc.prepare_failed = Some(self.inner.keyframe_step());
                None
            }
        }
    }

    /// 文字框度量（对照 G2 node 快照时用 [`TextMetrics::G2_NODE`]）。
    pub fn set_text_metrics(&mut self, metrics: TextMetrics) {
        self.options.metrics = metrics;
        self.plan_key = None;
    }

    /// 列式快路径的最少行数（[`LayoutOptions::columns_min`]；测试与基准用，0 表示适用的 point mark 一律走列式，
    /// `usize::MAX` 表示关闭）。
    pub fn set_columns_min(&mut self, rows: usize) {
        self.options.columns_min = rows;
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
        if self.sc.scene.is_some() {
            // 场景接口：下一次构建带 enter 动画（后台编译）。
            self.sc.replay_enter = true;
            return;
        }
        if let (Some(plan), Some(fonts)) = (self.plan.clone(), self.sync_fonts.clone()) {
            self.start_sync(&plan, None, true, now, &*fonts);
        }
    }

    /// 同步接口的动画来源（带标签的 IR；UI 线程记录，只在动画开始时）。
    fn sync_source(
        &self,
        plan: &Arc<Plan>,
        prepared: Option<Arc<Prepared>>,
        fonts: &dyn Fonts,
    ) -> Arc<AnimSource> {
        let (ir, _, _) = build::record(
            plan,
            plan.size,
            &ChartState::default(),
            &self.options,
            Some(self.inner.images()),
            fonts,
            self.options.pixel_ratio.max(0.5),
            true,
            false,
        );
        Arc::new(AnimSource::new(plan.clone(), prepared, Arc::new(ir)))
    }

    /// 同步接口开始一段动画（`old` 是上一张布局与它的 prepare 结果；`enter` 时没有）。
    fn start_sync(
        &mut self,
        plan: &Arc<Plan>,
        old: Option<(&Arc<Plan>, Option<Arc<Prepared>>)>,
        enter: bool,
        now: Instant,
        fonts: &dyn Fonts,
    ) {
        let prev = match (&self.sync_src, old) {
            (Some(s), Some((o, _))) if Arc::ptr_eq(&s.plan, o) => Some(s.clone()),
            (_, Some((o, p))) => Some(self.sync_source(o, p, fonts)),
            _ => None,
        };
        let input = self.anim.input(prev, enter, now);
        let src = self.sync_source(plan, self.prepared.clone(), fonts);
        let ir = AnimIr::build(&input, &src, Some(fonts)).map(Arc::new);
        self.sync_src = Some(src);
        self.sync_anim = ir.clone();
        self.anim.start(ir, now);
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
        let prepared = self.prepared_now()?;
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
            pixel_ratio: self.options.pixel_ratio.to_bits(),
        };
        if changed || self.plan_key.as_ref() != Some(&key) || self.plan.is_none() {
            let plan = Arc::new(layout(&prepared, size, state, fonts, &self.options));
            let old = self.plan.replace(plan.clone());
            let old_prepared = self.prepared.replace(prepared);
            self.plan_key = Some(key);
            self.cache = None;
            if self.first {
                self.first = false;
                if self.animate_enter {
                    self.start_sync(&plan, None, true, now, fonts);
                }
            } else if changed
                && self.animate_updates
                && let Some(old) = old
            {
                self.start_sync(&plan, Some((&old, old_prepared)), false, now, fonts);
            }
        }
        self.plan.clone()
    }

    /// 还缺的图片地址（不是 `data:` URI、宿主也还没提供）：宿主读取后调用
    /// [`Chart::provide_image`]，图表下一次绘制就会画出图片。
    pub fn image_sources(&self) -> Vec<String> {
        let mut out = self.inner.image_sources();
        for src in &self.sc.missing_images {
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
        self.sc.missing_images.retain(|s| s != src);
        self.cache = None;
        self.sc.images_version += 1;
        Ok(())
    }

    /// 提供宿主后台线程建好的图片（[`termchart::image::LoadedImage::from_bytes`]）：UI 线程只插入，
    /// 不解码。
    pub fn provide_loaded_image(&mut self, src: &str, image: termchart::image::LoadedImage) {
        self.inner.provide_loaded_image(src, image);
        self.sc.missing_images.retain(|s| s != src);
        self.cache = None;
        self.sc.images_version += 1;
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
        self.sc.missing_images.retain(|s| s != src);
        self.cache = None;
        self.sc.images_version += 1;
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
        // M4 按物理像素列降采样：ppp 变了要重新布局（PlanKey 含 pixel_ratio）。
        self.options.pixel_ratio = pixels_per_point;
        let Some(plan) = self.layout(rect.size(), state, fonts, now) else {
            return Arc::new(self.error_output(fonts, rect));
        };
        let frame = self
            .sync_anim
            .clone()
            .and_then(|ir| Some((self.anim.ms(now)?, ir)));
        if frame.is_none() && self.sync_anim.is_some() && self.anim.freeze.is_none() {
            self.sync_anim = None;
        }
        if let Some((ms, ir)) = frame {
            // 动画帧：逐图元插值后细分（不重新布局、不克隆图元列表）。
            let mut out = build::replay_frame(
                &ir,
                ms,
                fonts,
                &self.options,
                self.inner.images(),
                pixels_per_point,
                rect.size(),
            );
            build::translate_in_place(&mut out, rect.min);
            return Arc::new(out);
        }
        let key = PaintKey {
            plan: Arc::as_ptr(&plan) as usize,
            origin: (rect.min.x.to_bits(), rect.min.y.to_bits()),
            style: style_key(state),
            ppp: pixels_per_point.to_bits(),
        };
        if let Some((k, out, _)) = &self.cache
            && *k == key
        {
            return out.clone();
        }
        let (mut out, pending_images, missing, textures) = build::render(
            &plan,
            rect.size(),
            state,
            &self.options,
            Some(self.inner.images()),
            fonts,
            pixels_per_point,
        );
        self.note_missing(missing);
        build::translate_in_place(&mut out, rect.min);
        let out = Arc::new(out);
        // 图片还在后台解码时不缓存：解码线程完成后请求重绘，下一帧重画。
        if !pending_images {
            self.cache = Some((key, out.clone(), textures));
        }
        out
    }

    fn error_output(&self, fonts: &dyn Fonts, rect: Rect) -> Output {
        let mut canvas = Canvas::new(fonts, self.options.metrics, 1.0, rect.expand(4096.0));
        let text = match (self.inner.error(), &self.sc.build_error) {
            (Some(e), _) => Some(format!("图表配置错误 {e}")),
            (None, Some((_, e, _))) => Some(format!("图表构建失败 {e}")),
            _ => None,
        };
        if let Some(text) = text {
            canvas.text(
                &text,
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

    /// 动画进行中（或构建失败后等待重试）时下一帧的时间。
    pub fn next_frame(&self, now: Instant) -> Option<Instant> {
        let retry = self
            .sc
            .failures
            .as_ref()
            .filter(|f| f.count < MAX_BUILD_FAILURES)
            .map(|f| f.retry_at.max(now));
        let a = match (self.anim.next_frame(now), retry) {
            (Some(a), Some(r)) => Some(a.min(r)),
            (a, r) => a.or(r),
        };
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
        let (rect, response, keys) = allocate(ui, size);
        let now = Instant::now();
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        if self.sync_fonts.is_none() && (self.animate_enter || self.animate_updates) {
            self.sync_fonts = Some(Arc::new(ctx.clone()));
        }
        let out = self.paint(&ctx, rect, state, now, ppp);
        let painter = ui.painter_at(rect);
        for (clip, shape) in out.iter() {
            painter
                .with_clip_rect(clip.intersect(rect))
                .add(shape.clone());
        }
        let actions = match &self.plan {
            Some(plan) => {
                crate::interact::from_egui(plan, state, &response, rect, ui, keys.escaped)
            }
            None => Vec::new(),
        };
        if let Some(plan) = &self.plan {
            // tooltip 的文字走跨帧的排版缓存（数字串按字符拼，见 `tip_text`）。
            let tip_fonts = crate::tip_text::TipFonts::new(&ctx);
            // 只在静止、指针不在图上的帧预热（动画帧本身就忙）。
            if state.pointer.is_none() && self.anim.next_frame(now).is_none() {
                tip_fonts.warm();
            }
            let mut overlay = Canvas::new(&tip_fonts, self.options.metrics, ppp, rect);
            crate::tooltip::paint_overlay(plan, state, &mut overlay, rect.min.to_vec2());
            for (clip, shape) in overlay.finish() {
                painter.with_clip_rect(clip).add(shape);
            }
        }
        paint_keys_badge(&painter, &response, keys);
        let next_frame = self.next_frame(now);
        ChartResponse {
            response,
            actions,
            next_frame,
            build: None,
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
        let tip_fonts = crate::tip_text::TipFonts::new(fonts);
        let mut overlay = Canvas::new(&tip_fonts, self.options.metrics, ppp, rect);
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

/// GPU 交互状态模式的样式摘要：只有 elementHoverScale（改几何），其余状态写 GPU 状态 buffer。
pub(crate) fn hover_key(state: &ChartState) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut hv: Vec<&str> = state.hover.iter().map(|s| &**s).collect();
    hv.sort_unstable();
    hv.hash(&mut h);
    h.finish()
}

/// 只影响绘制的交互状态摘要（高亮、选中、图例高亮）：变了就重新细分。
pub(crate) fn style_key(state: &ChartState) -> u64 {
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
    state
        .active_region
        .map(|(v, r)| (v, r.map(f32::to_bits)))
        .hash(&mut h);
    h.finish()
}

/// 画一份在 `origin` 构建的形状到 `rect`（左上角）：平移在细分之后做（`transform_after_tessellation`），形状本身
/// 只克隆 `Arc`。平移量取到物理像素整数倍，细分时的像素对齐不变（与在新原点构建的结果相同，位置差不到半个像素）。
pub(crate) fn paint_placed(
    painter: &egui::Painter,
    rect: Rect,
    out: &Output,
    origin: Pos2,
    ppp: f32,
) {
    let delta = rect.min - origin;
    let d = if delta == Vec2::ZERO {
        Vec2::ZERO
    } else {
        (delta * ppp).round() / ppp
    };
    let mut range = None;
    for (clip, shape) in out.iter() {
        // 裁剪在屏幕坐标里求，再换回构建时的坐标（平移时 egui 把裁剪一起平移回来）。
        let screen_clip = clip
            .translate(d)
            .intersect(rect)
            .intersect(painter.clip_rect());
        let mut p = painter.clone();
        p.set_clip_rect(screen_clip.translate(-d));
        let idx = p.add(shape.clone());
        range = Some(range.map_or((idx, idx), |(a, _)| (a, idx)));
    }
    if d != Vec2::ZERO
        && let Some((a, b)) = range
    {
        let t = egui::emath::TSTransform::from_translation(d);
        let layer = painter.layer_id();
        painter.ctx().graphics_mut(|g| {
            g.entry(layer)
                .transform_after_rounding_range(a, egui::layers::ShapeIdx(b.0 + 1), t);
        });
    }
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

    /// 动画状态（测试用）。
    pub fn anim(&self) -> &Anim {
        &self.anim
    }

    /// 正在播放的 GPU 动画场景（测试、基准）。
    #[cfg(feature = "gpu")]
    pub fn gpu_animation_scene(&self) -> Option<Arc<crate::gpu::scene::GpuScene>> {
        self.sc.anim.as_ref()?.gpu.as_ref().map(|g| g.0.clone())
    }

    /// GPU 动画场景里起点没能逐实例对上、退回静止终点的图元数（没有 GPU 动画场景时 `None`；测试用）。
    pub fn gpu_animation_fallbacks(&self) -> Option<usize> {
        #[cfg(feature = "gpu")]
        if let Some((g, _)) = self.sc.anim.as_ref().and_then(|a| a.gpu.as_ref()) {
            return g.anim.as_ref().map(|b| b.fallbacks);
        }
        None
    }

    /// GPU 动画场景里跟着动画的效果组数与效果图集画过的次数（测试用）。
    pub fn gpu_animation_fx(&self) -> Option<(usize, usize)> {
        #[cfg(feature = "gpu")]
        if let Some((g, _)) = self.sc.anim.as_ref().and_then(|a| a.gpu.as_ref()) {
            return g.anim.as_ref().map(|b| (b.fx_groups, g.fx_renders()));
        }
        None
    }

    /// GPU 动画场景里交叉淡化的像素场层数（测试用）。
    pub fn gpu_animation_field_layers(&self) -> Option<usize> {
        #[cfg(feature = "gpu")]
        if let Some((g, _)) = self.sc.anim.as_ref().and_then(|a| a.gpu.as_ref()) {
            return g.anim.as_ref().map(|b| b.field_layers.len());
        }
        None
    }

    /// 把动画时钟钉在 `ms`（测试、截图；`None` 恢复真实时间）。
    pub fn pin_animation(&mut self, ms: Option<f32>) {
        self.anim.pin = ms;
    }

    /// 正在播放的动画（场景接口或同步接口；测试、诊断用）。
    pub fn animation(&self) -> Option<&Arc<AnimIr>> {
        self.sc
            .anim
            .as_ref()
            .map(|a| &a.ir)
            .or(self.sync_anim.as_ref())
    }

    /// 同步接口（`paint` / `frame_shapes`）的动画要用的排版上下文（离屏渲染、测试；`show` 会自动设）。
    pub fn set_anim_fonts(&mut self, fonts: Arc<dyn Fonts + Send + Sync>) {
        self.sync_fonts = Some(fonts);
    }
}

/// 场景接口：布局与细分在后台（或小图同帧）构建，UI 线程只画已有场景。见 [`crate::build`]。
impl Chart {
    fn note_missing(&mut self, missing: Vec<String>) {
        for src in missing {
            if !self.sc.missing_images.contains(&src) {
                self.sc.missing_images.push(src);
            }
        }
    }

    /// 记一次完整构建的耗时（估计下次构建用）。第一次构建有冷缓存（字体排版、图片），不超过按行数的
    /// 默认估计；之后变快立即采信，变慢按一半平滑（后台构建可能和 UI 线程争 CPU）。
    fn learn_build_time(&mut self, took: Duration, rows: usize) {
        let measured = took.as_nanos() as f64;
        let ns = match self.sc.last_build {
            None => measured.min(BASE_NS + DEFAULT_NS_PER_ROW * rows as f64),
            Some((old, old_rows)) => {
                let old = old * rows.max(1) as f64 / old_rows.max(1) as f64;
                if measured < old {
                    measured
                } else {
                    (old + measured) / 2.0
                }
            }
        };
        self.sc.last_build = Some((ns, rows));
    }

    /// 同步预算（默认 [`DEFAULT_SYNC_BUDGET`]）：估计耗时不超过它的构建在 UI 线程同帧完成。
    /// `Duration::ZERO` = 全部交给后台；`Duration::MAX` = 全部同步。
    pub fn set_sync_budget(&mut self, budget: Duration) {
        self.sc.sync_budget = budget;
    }

    /// 设 GPU 后端（feature `gpu`）。`Some` 时场景在构建时编译成 GPU buffer（点 SDF、线段、网格），
    /// UI 线程用 egui-wgpu paint 回调画；`None`（默认）走 CPU 路径。换后端后下一帧重建场景。
    #[cfg(feature = "gpu")]
    pub fn set_gpu(&mut self, gpu: Option<crate::gpu::ChartGpu>) {
        let same = match (&self.sc.gpu, &gpu) {
            (Some(a), Some(b)) => a.device == b.device,
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.sc.gpu_disabled = None;
            self.sc.failures = None;
            self.sc.build_error = None;
            // 旧后端的场景、动画（buffer 属于旧 device，丢失时已经不能画）：释放，按新后端重建（布局复用）。
            self.release_gpu();
        }
        self.sc.gpu = gpu;
    }

    /// 构建用的 GPU 后端（给了后端、且这张图没有退回 CPU 路径时）。
    #[cfg(feature = "gpu")]
    fn active_gpu(&self) -> Option<crate::gpu::ChartGpu> {
        self.sc
            .gpu
            .clone()
            .filter(|g| self.sc.gpu_disabled.is_none() && !g.is_lost())
    }

    /// 给了 GPU 后端、这张图却走 CPU 路径的原因（buffer 超过设备上限、GPU 构建反复失败）。
    pub fn gpu_fallback(&self) -> Option<&str> {
        self.sc.gpu_disabled.as_deref()
    }

    /// 构建反复失败、不再重试时的错误（画在图表区域里）。
    pub fn build_error(&self) -> Option<&str> {
        self.sc.build_error.as_ref().map(|(_, e, _)| e.as_str())
    }

    /// 是否用 GPU 后端。
    pub fn uses_gpu(&self) -> bool {
        #[cfg(feature = "gpu")]
        {
            self.active_gpu().is_some()
        }
        #[cfg(not(feature = "gpu"))]
        {
            false
        }
    }

    /// 交互状态走 GPU 状态 buffer（P7）：GPU 后端，且这张图的状态样式 GPU 表达得了（像素场、效果组、
    /// 渐变状态样式的图退回烘焙状态，见 [`Chart::state_baked`]）。
    pub fn uses_gpu_state(&self) -> bool {
        self.uses_gpu() && !self.sc.state_baked
    }

    /// 这张图的交互状态烘焙进场景（状态变化时重建；GPU 状态表达不了时）。
    pub fn state_baked(&self) -> bool {
        self.sc.state_baked
    }

    /// 当前场景。
    pub fn scene(&self) -> Option<&Arc<ChartScene>> {
        self.sc.scene.as_ref()
    }

    /// 是否有场景正在后台构建。
    pub fn is_building(&self) -> bool {
        self.sc.building.is_some()
    }

    fn scene_key(
        &self,
        prepared: &Arc<Prepared>,
        size: Vec2,
        state: &ChartState,
        ppp: f32,
    ) -> SceneKey {
        build::scene_key(
            prepared,
            size,
            state,
            self.options,
            ppp,
            self.sc.images_version,
            self.uses_gpu(),
            self.uses_gpu_state(),
        )
    }

    /// 按上一次 [`Chart::show_scene`] 的位置、尺寸与 ppp 取场景构建参数（还没显示过时为 `None`）。
    /// 数据在后台 prepare 的宿主（Live Panel 追加）用它在同一个后台任务里接着构建场景。
    pub fn scene_params(&self, state: &ChartState) -> Option<SceneParams> {
        let (rect, ppp) = self.sc.last_view?;
        Some(SceneParams {
            rect,
            ppp,
            state: state.clone(),
            options: self.options,
            images: self.inner.images().clone(),
            images_version: self.sc.images_version,
            #[cfg(feature = "gpu")]
            gpu: self.active_gpu(),
            anim_source: self.wants_anim(),
            anim: None,
            gpu_state: self.uses_gpu_state(),
        })
    }

    /// [`Chart::scene_params`]，并带上数据更新的动画（宿主马上要在后台换数据时用：Live Panel 的追加）。
    /// 正在播放的动画在此刻冻结，新动画从此刻的样子出发。
    pub fn scene_params_update(&mut self, state: &ChartState, now: Instant) -> Option<SceneParams> {
        let mut p = self.scene_params(state)?;
        p.anim = self.update_input(now);
        Some(p)
    }

    /// 开了动画（enter 或 update）：场景要留下动画来源。
    fn wants_anim(&self) -> bool {
        self.animate_updates || self.animate_enter || self.sc.replay_enter
    }

    /// 数据更新的动画输入（当前场景有动画来源时）。
    fn update_input(&mut self, now: Instant) -> Option<AnimInput> {
        if !self.animate_updates {
            return None;
        }
        let src = self.sc.scene.as_ref()?.anim_src.clone()?;
        Some(self.anim.input(Some(src), false, now))
    }

    /// 当前场景过期（数据、尺寸、交互状态、ppp、图片变了）时给出构建任务；不过期、或已有构建在后台进行
    /// （结果回来后再看，相当于只保留最新请求）时返回 `None`。egui 一帧多次调用（multipass）安全：只推进关键帧时钟、
    /// 冻结动画此刻的样子（同一时刻重复调用结果相同），[`Chart::play_enter`] 的请求在宿主接下任务（[`Chart::begin_build`]）
    /// 或换入它的场景时才清掉，丢弃的 pass 里给出的任务不会丢掉 enter 动画。
    pub fn scene_job(
        &mut self,
        rect: Rect,
        state: &ChartState,
        ppp: f32,
        now: Instant,
    ) -> Option<SceneJob> {
        let size = rect.size();
        self.inner.advance_keyframes(now);
        let prepared = self.prepared_now()?;
        let key = self.scene_key(&prepared, size, state, ppp);
        if let Some(scene) = &self.sc.scene
            && scene.key == key
            && (!scene.pending_images || scene.image_epoch == crate::image::decode_epoch())
            && !self.sc.replay_enter
        {
            return None;
        }
        if self.sc.building.is_some() {
            return None;
        }
        if self
            .sc
            .build_error
            .as_ref()
            .is_some_and(|(k, _, _)| *k == key)
        {
            return None;
        }
        if let Some(f) = &self.sc.failures
            && f.key == key
            && now < f.retry_at
        {
            return None;
        }
        let reuse_plan = match &self.sc.scene {
            Some(s) => s.key.same_layout(&key).then(|| s.plan.clone()),
            None => self
                .sc
                .released
                .filter(|k| k.same_layout(&key))
                .and(self.plan.clone()),
        };
        let rows = build::rows(&prepared);
        let data_changed = self
            .sc
            .scene
            .as_ref()
            .is_some_and(|s| s.key.prepared != key.prepared);
        let anim = if (self.first && self.animate_enter && self.sc.scene.is_none())
            || self.sc.replay_enter
        {
            // `replay_enter` 不在这里清：egui 丢弃的 pass 里给出的任务宿主不会构建，清掉就丢了这次 enter 动画。
            // 宿主接下任务（`begin_build`）或换入它的场景时才清。
            Some(self.anim.input(None, true, now))
        } else if data_changed {
            self.update_input(now)
        } else {
            None
        };
        let estimate_ns = match self.sc.last_build {
            Some((ns, last_rows)) => ns * rows.max(1) as f64 / last_rows.max(1) as f64,
            None => BASE_NS + DEFAULT_NS_PER_ROW * rows as f64,
        };
        Some(SceneJob {
            prepared,
            size,
            origin: rect.min,
            state: state.clone(),
            options: self.options,
            images: self.inner.images().clone(),
            ppp,
            key,
            generation: build::next_generation(),
            reuse_plan,
            record_ir: false,
            rows,
            estimate: Duration::from_nanos(estimate_ns as u64),
            #[cfg(feature = "gpu")]
            gpu: self.active_gpu(),
            anim_source: self.wants_anim(),
            anim,
            gpu_state: key.gpu_state,
            replays_enter: self.sc.replay_enter,
        })
    }

    /// 构建场景（[`SceneJob::build`] 的别名；在后台线程调用）。
    pub fn build_scene(job: SceneJob, fonts: &dyn Fonts) -> ChartScene {
        job.build(fonts)
    }

    /// 当前场景与正在播放的动画占用的 GPU buffer 字节数（没有 GPU 场景时 0；层缓存纹理另有全局预算）。
    pub fn gpu_bytes(&self) -> u64 {
        #[cfg(feature = "gpu")]
        {
            let scene = self
                .sc
                .scene
                .as_ref()
                .and_then(|s| s.gpu.as_ref())
                .map_or(0, |g| g.bytes);
            let anim = self
                .sc
                .anim
                .as_ref()
                .and_then(|a| a.gpu.as_ref())
                .map_or(0, |(g, _)| g.bytes);
            scene + anim
        }
        #[cfg(not(feature = "gpu"))]
        0
    }

    /// 释放 GPU 侧（滚出可见区很远的图：实例 buffer、层缓存、像素场）；布局保留，再显示时
    /// [`Chart::show_scene`] / [`Chart::scene_job`] 只重做记录、编译、上传（后台）。没有 GPU 场景时什么也不做，
    /// 返回释放的 buffer 字节数。旧场景在后台线程释放。
    pub fn release_gpu(&mut self) -> u64 {
        let bytes = self.gpu_bytes();
        if bytes == 0 {
            return 0;
        }
        let old = self.sc.scene.take();
        self.sc.released = old.as_ref().map(|s| s.key);
        let placed = self.sc.placed.take();
        // 正在播放的动画也有一整套 GPU buffer（起点、终点、记录）：一起释放，再显示时直接画终点。
        let anim = self.sc.anim.take();
        if anim.is_some() {
            self.anim.stop();
        }
        build::drop_in_background((old, placed, anim));
        bytes
    }

    /// 宿主准备在后台构建 `job`（事件处理里调用）。已有构建在进行时返回 `false`（宿主丢弃这个任务；
    /// 进行中的结果回来后 [`Chart::show_scene`] 会按最新输入再给一次）。
    pub fn begin_build(&mut self, job: &SceneJob) -> bool {
        if self.sc.building.is_some() {
            return false;
        }
        self.sc.building = Some(job.generation);
        self.sc.building_key = Some((job.key, job.prepared.clone()));
        if job.replays_enter {
            self.sc.replay_enter = false;
        }
        true
    }

    /// 后台构建失败（任务被取消、崩溃）：清掉进行中的标记，按失败计数退避后重新请求。
    /// [`SceneJob::try_build_progressive`] 捕获的 panic 信息在这里取回。
    pub fn abandon_build(&mut self, generation: u64) {
        let error = build::take_failure(generation)
            .unwrap_or_else(|| "background chart build failed".to_owned());
        self.fail_build(generation, error);
    }

    /// 后台构建失败，带原因。同一输入连续失败时退避（第一次立即重试，之后 100 ms 起翻倍，最多 5 s）；失败 [`MAX_BUILD_FAILURES`] 次后
    /// GPU 后端的图退回 CPU 路径（重新计数），CPU 路径的图不再重试、画错误文字（换数据 / spec 后重试）。
    /// 之前失败后下一帧立即重发同一个任务，崩溃的构建无限循环。
    pub fn fail_build(&mut self, generation: u64, error: String) {
        if self.sc.building != Some(generation) {
            return;
        }
        self.sc.building = None;
        self.anim.thaw();
        let Some((key, prepared)) = self.sc.building_key.take() else {
            return;
        };
        let count = match &self.sc.failures {
            Some(f) if f.key == key => f.count + 1,
            _ => 1,
        };
        // 第一次失败（常见是任务被取消）立即重试，之后 100 ms 起翻倍。
        let backoff = match count {
            1 => Duration::ZERO,
            n => BUILD_BACKOFF
                .saturating_mul(1 << (n - 2).min(16))
                .min(BUILD_BACKOFF_MAX),
        };
        eprintln!("eguichart: scene build failed ({count}/{MAX_BUILD_FAILURES}): {error}");
        if count >= MAX_BUILD_FAILURES {
            self.sc.failures = None;
            if self.uses_gpu() {
                self.sc.gpu_disabled =
                    Some(format!("GPU scene build failed {count} times: {error}"));
            } else {
                self.sc.build_error = Some((key, error, prepared));
            }
            return;
        }
        self.sc.failures = Some(BuildFailures {
            key,
            _prepared: prepared,
            count,
            retry_at: Instant::now() + backoff,
            error,
        });
    }

    /// 最近一次构建失败的原因（还在退避重试时）。
    pub fn last_build_failure(&self) -> Option<&str> {
        self.sc.failures.as_ref().map(|f| f.error.as_str())
    }

    /// 换入构建好的场景（O(1)；事件处理里调用）。比当前场景旧的丢弃，返回是否换入。
    /// 数据变了且开启了 update 动画、并且这张图足够小（逐帧插值的细分在同步预算内）时播放动画。
    pub fn accept_scene(&mut self, scene: ChartScene, now: Instant) -> bool {
        // 渐进绘制的粗略场景：只在它的完整场景还在构建、且没有更新的场景时先画上（不改构建状态、不学耗时、
        // 不触发动画）。
        if scene.coarse {
            if self.sc.building != Some(scene.generation)
                || self
                    .sc
                    .scene
                    .as_ref()
                    .is_some_and(|s| s.generation >= scene.generation)
            {
                return false;
            }
            self.first = false;
            let old_plan = self.plan.replace(scene.plan.clone());
            self.plan_key = None;
            let old_cache = self.cache.take();
            let old_scene = self.sc.scene.replace(Arc::new(scene));
            let old_placed = self.sc.placed.take();
            build::drop_in_background((old_scene, old_plan, old_placed, old_cache));
            return true;
        }
        if self.sc.building == Some(scene.generation) {
            self.sc.building = None;
            self.sc.building_key = None;
        }
        self.sc.failures = None;
        if scene.replays_enter {
            self.sc.replay_enter = false;
        }
        if let Some(reason) = &scene.gpu_fallback
            && self.sc.gpu_disabled.is_none()
        {
            eprintln!("eguichart: chart uses the CPU path: {reason}");
            self.sc.gpu_disabled = Some(reason.clone());
        }
        if self
            .sc
            .scene
            .as_ref()
            .is_some_and(|s| s.generation > scene.generation)
        {
            return false;
        }
        if scene.timings.layout > Duration::ZERO {
            self.learn_build_time(scene.timings.total(), scene.rows);
        }
        if scene.key.gpu && !scene.key.gpu_state && self.uses_gpu_state() {
            // 按 GPU 状态构建、但这张图表达不了（像素场、效果组）：之后烘焙状态。
            self.sc.state_baked = true;
        }
        self.note_missing(scene.missing_images.clone());
        // GPU 场景的动画每帧只写时间（与数据量无关）；CPU 路径每帧要细分，只在小图上播放。
        let cpu_ok = scene.timings.record + scene.timings.tessellate <= self.sc.sync_budget;
        let data_changed = self
            .sc
            .scene
            .as_ref()
            .is_some_and(|s| s.key.prepared != scene.key.prepared);
        let mut scene = scene;
        let anim = scene.anim.take().filter(|a| {
            #[cfg(feature = "gpu")]
            if a.gpu.is_some() {
                return true;
            }
            let _ = a;
            cpu_ok
        });
        let old_plan = self.plan.replace(scene.plan.clone());
        // 同步接口（`paint` / `show`）的缓存基于旧布局：作废。
        self.plan_key = None;
        let old_cache = self.cache.take();
        self.first = false;
        let old_anim = if anim.is_some() || data_changed {
            self.anim.start(anim.as_ref().map(|a| a.ir.clone()), now);
            std::mem::replace(&mut self.sc.anim, anim)
        } else {
            None
        };
        let old_scene = self.sc.scene.replace(Arc::new(scene));
        self.sc.released = None;
        let old_placed = self.sc.placed.take();
        // 大图的旧网格 / 旧布局有几十 MB：在后台释放，事件处理保持 O(1)。
        build::drop_in_background((old_scene, old_plan, old_placed, old_cache, old_anim));
        true
    }

    /// 当前场景平移到 `origin` 的形状（原点不变时复用；GPU 场景的文字形状，量小）。
    #[cfg(feature = "gpu")]
    fn placed_output(&mut self, origin: Pos2) -> Option<Arc<Output>> {
        let scene = self.sc.scene.as_ref()?;
        if origin == scene.origin {
            return Some(scene.output.clone());
        }
        if let Some((o, generation, out)) = &self.sc.placed
            && *o == origin
            && *generation == scene.generation
        {
            return Some(out.clone());
        }
        let out = Arc::new(build::translate(
            &scene.output,
            (origin - scene.origin).to_pos2(),
        ));
        self.sc.placed = Some((origin, scene.generation, out.clone()));
        Some(out)
    }

    /// 在 egui 里显示（场景版）：分配区域、处理输入、画当前场景。
    ///
    /// - 场景过期且估计耗时在同步预算内：同帧构建（小图 resize 没有延迟）；
    /// - 否则 [`ChartResponse::build`] 给出任务，宿主在后台构建后 [`Chart::accept_scene`]；
    ///   期间继续画旧场景（大图 resize 时文字、轴晚 1～2 帧）；
    /// - UI 线程每帧只做 `Arc` 克隆和 `painter.add`（原点变了时平移一次）。动画进行中的帧仍在
    ///   UI 线程插值细分（只对小图开启，GPU 化在 P6）。
    pub fn show_scene(
        &mut self,
        ui: &mut egui::Ui,
        size: Vec2,
        state: &ChartState,
    ) -> ChartResponse {
        let (rect, response, keys) = allocate(ui, size);
        let now = Instant::now();
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        self.sc.last_view = Some((rect, ppp));
        let mut build = None;
        if let Some(job) = self.scene_job(rect, state, ppp, now) {
            if job.estimate <= self.sc.sync_budget {
                let generation = job.generation;
                self.begin_build(&job);
                match job.try_build(&ctx) {
                    Ok(scene) => {
                        self.accept_scene(scene, now);
                    }
                    Err(e) => self.fail_build(generation, e),
                }
            } else {
                build = Some(job);
            }
        }
        let painter = ui.painter_at(rect);
        // 动画：播完（且没有冻结）时丢掉动画数据（后台释放）。
        let ms = self.anim.ms(now);
        if ms.is_none() && self.anim.freeze.is_none() && self.sc.anim.is_some() {
            self.anim.stop();
            build::drop_in_background(self.sc.anim.take());
        }
        let anim = ms.zip(self.sc.anim.as_ref().map(|a| a.ir.clone()));
        #[cfg(feature = "gpu")]
        self.sync_gpu_state(state);
        #[cfg(feature = "gpu")]
        if let Some((ms, _)) = &anim
            && self.paint_gpu_anim(&painter, rect, *ms)
        {
            return self.finish_show(ui, ctx, ppp, rect, (response, keys), state, now, build);
        }
        #[cfg(feature = "gpu")]
        if anim.is_none() && self.paint_gpu_scene(&painter, rect) {
            return self.finish_show(ui, ctx, ppp, rect, (response, keys), state, now, build);
        }
        let out = match anim {
            Some((ms, ir)) => {
                // CPU 路径的动画帧：逐图元插值后细分（不重新布局、不克隆图元列表；只在小图上播放）。
                let mut out = build::replay_frame(
                    &ir,
                    ms,
                    &ctx,
                    &self.options,
                    self.inner.images(),
                    ppp,
                    size,
                );
                build::translate_in_place(&mut out, rect.min);
                Some(Arc::new(out))
            }
            None => {
                // CPU 路径的静止场景：原点变了（滚动）时不平移整份网格（大图每帧要克隆、改写几十 MB），
                // 按构建时的原点画，再在细分之后整体平移（§2.20）。
                if let Some(scene) = self.sc.scene.clone() {
                    paint_placed(&painter, rect, &scene.output, scene.origin, ppp);
                    return self.finish_show(
                        ui,
                        ctx,
                        ppp,
                        rect,
                        (response, keys),
                        state,
                        now,
                        build,
                    );
                }
                None
            }
        };
        match out {
            Some(out) => {
                for (clip, shape) in out.iter() {
                    painter
                        .with_clip_rect(clip.intersect(rect))
                        .add(shape.clone());
                }
            }
            None if self.inner.error().is_some() || self.sc.build_error.is_some() => {
                for (clip, shape) in self.error_output(&ctx, rect) {
                    painter.with_clip_rect(clip.intersect(rect)).add(shape);
                }
            }
            None => {}
        }
        self.finish_show(ui, ctx, ppp, rect, (response, keys), state, now, build)
    }

    /// GPU 交互状态（P7）：把高亮 / 选中 / 图例 / 区域高亮 / 缩放窗口同步到当前场景的状态 buffer（动画场景共用）。
    /// 状态没变时只做几次比较；变了只写变化的字（UI 线程 O(变化量)）。
    #[cfg(feature = "gpu")]
    fn sync_gpu_state(&self, state: &ChartState) {
        let (Some(gpu), Some(scene)) = (&self.sc.gpu, &self.sc.scene) else {
            return;
        };
        if gpu.is_lost() {
            return;
        }
        let Some(st) = scene.gpu.as_ref().and_then(|g| g.state.as_ref()) else {
            return;
        };
        let zoom = crate::gpu::state::current_windows(&st.meta, state);
        st.sync(state, &zoom);
    }

    /// GPU 场景：按层交替提交 paint 回调（GPU 层）与 egui 形状（文字、图片）。没有 GPU 场景时返回 `false`。
    #[cfg(feature = "gpu")]
    fn paint_gpu_scene(&mut self, painter: &egui::Painter, rect: Rect) -> bool {
        if self.sc.gpu.as_ref().is_some_and(|g| g.is_lost()) {
            return false;
        }
        let Some(scene) = self.sc.scene.clone() else {
            return false;
        };
        let Some(gpu) = scene.gpu.clone() else {
            return false;
        };
        let Some(out) = self.placed_output(rect.min) else {
            return false;
        };
        let scale = if scene.size.x > 0.0 && scene.size.y > 0.0 {
            rect.size() / scene.size
        } else {
            Vec2::splat(1.0)
        };
        for (index, layer) in gpu.layers.iter().enumerate() {
            match layer {
                crate::gpu::scene::SceneLayer::Gpu(items) => {
                    painter.add(crate::gpu::egui_wgpu::Callback::new_paint_callback(
                        rect,
                        crate::gpu::scene::ScenePaint::new(
                            gpu.clone(),
                            items.clone(),
                            index,
                            rect.size(),
                            rect.min.to_vec2(),
                            scale,
                            None,
                            painter.ctx().cumulative_pass_nr(),
                        ),
                    ));
                }
                crate::gpu::scene::SceneLayer::Shapes(range) => {
                    for (clip, shape) in out.get(range.clone()).unwrap_or(&[]) {
                        painter
                            .with_clip_rect(clip.intersect(rect))
                            .add(shape.clone());
                    }
                }
            }
        }
        true
    }

    /// GPU 动画帧：动画场景的每个 GPU 层带上毫秒数（回调里插值实例），文字形状按时间移动 / 淡入淡出。
    /// UI 线程 O(层数 + 动画中的文字数)，与数据量无关。没有 GPU 动画场景时返回 `false`。
    #[cfg(feature = "gpu")]
    fn paint_gpu_anim(&mut self, painter: &egui::Painter, rect: Rect, ms: f32) -> bool {
        if self.sc.gpu.as_ref().is_some_and(|g| g.is_lost()) {
            return false;
        }
        let Some(a) = &self.sc.anim else { return false };
        let Some((gpu, shapes)) = &a.gpu else {
            return false;
        };
        let Some(scene) = &self.sc.scene else {
            return false;
        };
        let scale = if scene.size.x > 0.0 && scene.size.y > 0.0 {
            rect.size() / scene.size
        } else {
            Vec2::splat(1.0)
        };
        let texts = gpu.anim.as_ref().map_or(&[][..], |b| &b.texts[..]);
        let delta = rect.min.to_vec2();
        for (index, layer) in gpu.layers.iter().enumerate() {
            match layer {
                crate::gpu::scene::SceneLayer::Gpu(items) => {
                    painter.add(crate::gpu::egui_wgpu::Callback::new_paint_callback(
                        rect,
                        crate::gpu::scene::ScenePaint::new(
                            gpu.clone(),
                            items.clone(),
                            index,
                            rect.size(),
                            delta,
                            scale,
                            Some(ms),
                            painter.ctx().cumulative_pass_nr(),
                        ),
                    ));
                }
                crate::gpu::scene::SceneLayer::Shapes(range) => {
                    for j in range.clone() {
                        let Some((clip, shape)) = shapes.get(j) else {
                            continue;
                        };
                        let mut shape = shape.clone();
                        if let Ok(k) = texts.binary_search_by_key(&j, |t| t.shape) {
                            let t = &texts[k];
                            a.ir.text_at(t.slot, t.from, t.to, t.tween.as_deref(), ms, &mut shape);
                        }
                        shape.translate(delta);
                        painter
                            .with_clip_rect(clip.translate(delta).intersect(rect))
                            .add(shape);
                    }
                }
            }
        }
        true
    }

    /// `show_scene` 的收尾：输入 → 动作、tooltip 浮层、下一帧时间。
    #[allow(clippy::too_many_arguments)]
    fn finish_show(
        &mut self,
        ui: &mut egui::Ui,
        ctx: egui::Context,
        ppp: f32,
        rect: Rect,
        (response, keys): (egui::Response, KeyMode),
        state: &ChartState,
        now: Instant,
        build: Option<SceneJob>,
    ) -> ChartResponse {
        let painter = ui.painter_at(rect);
        let actions = match &self.plan {
            Some(plan) => {
                crate::interact::from_egui(plan, state, &response, rect, ui, keys.escaped)
            }
            None => Vec::new(),
        };
        if let Some(plan) = &self.plan {
            // tooltip 的文字走跨帧的排版缓存（数字串按字符拼，见 `tip_text`）。
            let tip_fonts = crate::tip_text::TipFonts::new(&ctx);
            // 只在静止、指针不在图上的帧预热（动画帧本身就忙）。
            if state.pointer.is_none() && self.anim.next_frame(now).is_none() {
                tip_fonts.warm();
            }
            let mut overlay = Canvas::new(&tip_fonts, self.options.metrics, ppp, rect);
            crate::tooltip::paint_overlay(plan, state, &mut overlay, rect.min.to_vec2());
            for (clip, shape) in overlay.finish() {
                painter.with_clip_rect(clip).add(shape);
            }
        }
        paint_keys_badge(&painter, &response, keys);
        let next_frame = self.next_frame(now);
        ChartResponse {
            response,
            actions,
            next_frame,
            build,
        }
    }
}

/// 分配图表区域并跑一帧键盘模式（`show` / `show_scene` 共用）：点 / 拖图表只交互（tooltip、图例、刷选），不改
/// 焦点；键盘模式只经右上角的 `keys` 徽标进入 / 退出（Esc、点别处也退出），与 G6 / mermaid 图示共用 egui-kit
/// 的实现。键盘模式里方向键 / Esc 锁在图表上，不拿去切换 egui 焦点。
///
/// 示例：单击图表 -> `response.clicked()`、焦点不变；按徽标 -> 图表取得焦点，之后方向键移动 tooltip。
fn allocate(ui: &mut egui::Ui, size: Vec2) -> (Rect, egui::Response, KeyMode) {
    let before = keys_badge::focus_before(ui);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let keys = keys_badge::update(
        ui,
        &response,
        before == Some(response.id),
        &vizcomp::keys_badge::LABELS,
        egui::EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
            tab: false,
        },
    );
    (rect, response, keys)
}

/// 画键盘模式徽标（显示时；在 tooltip 浮层之上）。示例：有焦点 -> 右上角蓝底 "keys · Esc"。
fn paint_keys_badge(painter: &egui::Painter, response: &egui::Response, keys: KeyMode) {
    if let Some(r) = keys.badge {
        keys_badge::paint(
            painter,
            r,
            response.has_focus(),
            &vizcomp::keys_badge::LABELS,
        );
    }
}
