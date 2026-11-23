//! 面向使用者的入口：持有 spec 与数据，按需 prepare / layout / render，并缓存各阶段结果。

use crate::color::Rgb;
use crate::data::{Table, Value};
use crate::interaction::{self, Input};
use crate::layout::{LayoutOptions, Plan, layout};
use crate::mark::Registry;
use crate::model::{Element, Prepared};
use crate::opts::Opt;
use crate::prepare::{SpecError, prepare};
use crate::raster::Raster;
use crate::render::{Frame, TooltipContent, render_with, tooltip};
use crate::state::{Action, ChartState};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 图表。
///
/// ```
/// use termchart::{Chart, ChartState};
/// let mut chart = Chart::from_json(r#"{
///   "type": "interval",
///   "data": [{"genre": "Sports", "sold": 275}, {"genre": "Strategy", "sold": 115}],
///   "encode": {"x": "genre", "y": "sold"}
/// }"#).unwrap();
/// let raster = chart.render(40, 12, &ChartState::default(), std::time::Instant::now());
/// assert!(raster.to_plain().contains("Sports"));
/// ```
pub struct Chart {
    spec: Opt,
    registry: Arc<Registry>,
    prepared: Option<Arc<Prepared>>,
    error: Option<SpecError>,
    plan: Option<Plan>,
    plan_key: Option<(u16, u16, u64, u64)>,
    previous: Option<Plan>,
    version: u64,
    raster: Raster,
    options: LayoutOptions,
    window: Option<usize>,
    animation: Option<(Instant, Duration)>,
    /// 当前动画的基准时长（没有单独指定时长的图元用它）。
    anim_base: Duration,
    /// 动画刚开始：渲染前按图元的延迟、时长重新算整段时长。
    extent_dirty: bool,
    animate_updates: bool,
    pending_animation: bool,
    stable_colors: bool,
    color_memory: std::collections::HashMap<(Arc<str>, Arc<str>), Vec<Value>>,
    x_window: Option<(String, f64)>,
    keyframes: Option<crate::keyframe::Clock>,
    images: crate::image::ImageStore,
    /// 上次看到的图片后台解码次数。
    image_generation: u64,
    /// 跨帧复用的子像素画布。
    canvas: crate::canvas::Canvas,
    /// 宿主知道的终端背景色（见 [`Chart::set_terminal_background`]）。
    terminal_background: Option<Rgb>,
}

impl Chart {
    /// 由 spec 创建。
    pub fn new(spec: Opt) -> Chart {
        Chart {
            registry: Arc::new(Registry::default()),
            prepared: None,
            error: None,
            plan: None,
            plan_key: None,
            previous: None,
            version: 0,
            raster: Raster::default(),
            options: LayoutOptions::default(),
            window: None,
            animation: None,
            anim_base: Duration::ZERO,
            extent_dirty: false,
            animate_updates: false,
            pending_animation: false,
            stable_colors: true,
            color_memory: std::collections::HashMap::new(),
            x_window: None,
            keyframes: crate::keyframe::Clock::new(&spec),
            images: crate::image::ImageStore::default(),
            image_generation: 0,
            canvas: crate::canvas::Canvas::default(),
            terminal_background: None,
            spec,
        }
    }

    /// 由 JSON 创建（G2 兼容写法）。JSON 不合法时返回错误。
    #[cfg(feature = "json")]
    pub fn from_json(text: &str) -> Result<Chart, SpecError> {
        let spec = crate::json::parse(text).map_err(|e| SpecError {
            path: "$".into(),
            message: format!("JSON 解析失败：{e}"),
        })?;
        let mut chart = Chart::new(spec);
        chart.prepare()?;
        Ok(chart)
    }

    /// 使用自定义注册表（自定义 mark）。
    pub fn with_registry(mut self, registry: Registry) -> Chart {
        self.registry = Arc::new(registry);
        self.invalidate();
        self
    }

    /// 格子宽高比（默认 0.5）。
    pub fn set_aspect(&mut self, aspect: f64) {
        self.options.aspect = aspect;
        self.plan_key = None;
    }

    /// 数据更新时是否播放 update 动画（morph）。
    pub fn set_animate_updates(&mut self, on: bool) {
        self.animate_updates = on;
    }

    /// 分类颜色跨数据更新保持稳定（默认开启）：同一类别始终同色，即使排名或出现顺序变化。
    pub fn set_stable_colors(&mut self, on: bool) {
        self.stable_colors = on;
        self.color_memory.clear();
        self.invalidate();
    }

    /// 按字段的时间窗口：只保留 `field` 值在 `[最大值 - span, 最大值]` 内的行（例如最近 60 秒）。
    pub fn set_x_window(&mut self, field: &str, span: Option<f64>) {
        self.x_window = span.map(|s| (field.to_string(), s));
        self.trim_window();
        self.invalidate();
    }

    /// 只保留最近 `rows` 行（流式数据的滑动窗口）。
    pub fn set_window(&mut self, rows: Option<usize>) {
        self.window = rows;
        self.trim_window();
    }

    /// 当前的行窗口（[`Chart::set_window`]）。
    pub fn window(&self) -> Option<usize> {
        self.window
    }

    /// 后台 prepare 用的副本：spec（数据表共享，追加时写时复制）、注册表、行 / 时间窗口、
    /// 稳定颜色的记忆、终端背景。副本可以送到其他线程 `push_rows` + `prepare`，再用
    /// [`Chart::adopt_prepared`] 换回本图表，宿主线程只做复制与交换，不做 prepare。
    /// 关键帧图表（timingKeyframe）的缓存属于本图表，返回 `None`。
    pub fn fork(&self) -> Option<Chart> {
        if self.keyframes.is_some() {
            return None;
        }
        let mut fork = Chart::new(self.spec.clone());
        fork.registry = self.registry.clone();
        fork.window = self.window;
        fork.x_window = self.x_window.clone();
        fork.stable_colors = self.stable_colors;
        fork.color_memory = self.color_memory.clone();
        fork.terminal_background = self.terminal_background;
        Some(fork)
    }

    /// 换入 [`Chart::fork`] 副本的数据、prepare 结果（或错误）与颜色记忆，效果等同于在本图表上
    /// 追加同样的行再 prepare：版本号递增，开启 update 动画时播放。图片、布局缓存与动画状态保留。
    pub fn adopt_prepared(&mut self, fork: Chart) {
        self.spec = fork.spec;
        self.color_memory = fork.color_memory;
        self.prepared = fork.prepared;
        self.error = fork.error;
        self.version += 1;
        if self.animate_updates {
            self.pending_animation = true;
        }
    }

    /// spec。
    pub fn spec(&self) -> &Opt {
        &self.spec
    }

    /// 替换 spec。
    pub fn set_spec(&mut self, spec: Opt) {
        self.keyframes = crate::keyframe::Clock::new(&spec);
        self.spec = spec;
        self.invalidate();
    }

    /// 注册表。
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    fn invalidate(&mut self) {
        // 不清 plan_key：版本号变化本身就让缓存失效，而 layout 需要旧 key 判断"数据变了"来触发 morph。
        self.prepared = None;
        self.error = None;
        self.version += 1;
        if let Some(k) = &mut self.keyframes {
            k.cache.iter_mut().for_each(|c| *c = None);
        }
        if self.animate_updates {
            self.pending_animation = true;
        }
    }

    /// 根数据表（不存在时创建空表）。
    fn root_table(&mut self) -> &mut Table {
        if !matches!(self.spec.get("data"), Opt::Table(_)) {
            let table = crate::opts::table_of(self.spec.get("data"))
                .map(|t| (*t).clone())
                .unwrap_or_default();
            self.spec.obj_mut().set("data", Opt::Table(Arc::new(table)));
        }
        match self
            .spec
            .obj_mut()
            .0
            .iter_mut()
            .find(|(k, _)| &**k == "data")
        {
            Some((_, Opt::Table(t))) => Arc::make_mut(t),
            _ => unreachable!("刚刚设置过表"),
        }
    }

    /// 替换根数据（整体更新，例如 Top N 每秒刷新）。
    pub fn set_data(&mut self, table: Table) {
        self.spec.obj_mut().set("data", Opt::Table(Arc::new(table)));
        self.trim_window();
        self.invalidate();
    }

    /// 追加一行（流式数据）。
    pub fn push_row<R, K>(&mut self, row: R)
    where
        R: IntoIterator<Item = (K, Value)>,
        K: AsRef<str>,
    {
        self.root_table().push_row(row);
        self.trim_window();
        self.invalidate();
    }

    /// 追加多行。
    pub fn push_rows<I, R, K>(&mut self, rows: I)
    where
        I: IntoIterator<Item = R>,
        R: IntoIterator<Item = (K, Value)>,
        K: AsRef<str>,
    {
        let table = self.root_table();
        for row in rows {
            table.push_row(row);
        }
        self.trim_window();
        self.invalidate();
    }

    fn trim_window(&mut self) {
        if let Some(limit) = self.window
            && let Opt::Table(t) = self.spec.get("data")
            && t.len() > limit
        {
            let excess = t.len() - limit;
            self.root_table().drain_front(excess);
        }
        if let Some((field, span)) = self.x_window.clone()
            && let Opt::Table(t) = self.spec.get("data")
            && let Some(col) = t.column(&field)
        {
            // 数据按到达顺序追加：从头数出落在窗口外的行。
            let max = (0..t.len())
                .map(|r| col.num(r))
                .filter(|v| !v.is_nan())
                .fold(f64::NEG_INFINITY, f64::max);
            let cut = (0..t.len())
                .take_while(|&r| col.num(r) < max - span)
                .count();
            if cut > 0 {
                self.root_table().drain_front(cut);
            }
        }
    }

    /// 稳定颜色：把记住的类别顺序写进颜色比例尺，并记住新出现的类别。
    /// 终端的背景色（宿主查询到的，例如 termframe 的 `Capabilities::background`，即 OSC 11）。
    /// 主题没有背景色（默认的 `terminal` 主题）时用它：半透明颜色按真实背景混合（而不是弱化属性的
    /// 近似），对比度调整也按它算（浅色终端上把浅色调暗，而不是假定深色底）。主题自带背景时不变。
    pub fn set_terminal_background(&mut self, background: Option<Rgb>) {
        if self.terminal_background == background {
            return;
        }
        self.terminal_background = background;
        self.prepared = None;
        if let Some(k) = &mut self.keyframes {
            k.cache.iter_mut().for_each(|c| *c = None);
        }
        self.plan_key = None;
    }

    /// prepare 结果的宿主侧调整：终端背景、稳定的分类颜色。
    fn adjust(&mut self, prepared: &mut Prepared) {
        if let Some(bg) = self.terminal_background {
            prepared.theme.background.get_or_insert(bg);
            for view in &mut prepared.views {
                view.theme.background.get_or_insert(bg);
            }
        }
        self.pin_colors(prepared);
    }

    fn pin_colors(&mut self, prepared: &mut Prepared) {
        if !self.stable_colors {
            return;
        }
        for view in &mut prepared.views {
            for desc in &mut view.scales {
                if !(desc.name.starts_with("color") && desc.kind == crate::scale::Kind::Ordinal)
                    || !desc.opts.get("domain").is_null()
                {
                    continue;
                }
                let memory = self
                    .color_memory
                    .entry((view.key.clone(), desc.key.clone()))
                    .or_default();
                if let crate::scale::Domain::Cat(cats) = &desc.domain {
                    for c in cats {
                        if !memory.contains(c) {
                            memory.push(c.clone());
                        }
                    }
                }
                desc.pinned = memory.clone();
            }
        }
    }

    /// 执行 prepare（如已缓存则直接返回）。
    pub fn prepare(&mut self) -> Result<&Arc<Prepared>, SpecError> {
        if self.prepared.is_none() {
            // timingKeyframe：prepare 当前关键帧（每帧结果缓存）。
            let frame = self.keyframes.as_ref().map(|k| k.frame());
            if let Some(cached) = frame.and_then(|f| self.keyframes.as_ref()?.cache[f].clone()) {
                self.prepared = Some(cached);
                return Ok(self.prepared.as_ref().expect("刚刚设置"));
            }
            let frame_spec =
                frame.and_then(|f| crate::keyframe::Timeline::frame_spec(&self.spec, f));
            match prepare(frame_spec.as_ref().unwrap_or(&self.spec), &self.registry) {
                Ok(mut p) => {
                    if let Some(f) = frame {
                        crate::keyframe::unify_keys(&mut p);
                        self.adjust(&mut p);
                        let p = Arc::new(p);
                        if let Some(k) = &mut self.keyframes {
                            k.cache[f] = Some(p.clone());
                        }
                        self.prepared = Some(p);
                        return Ok(self.prepared.as_ref().expect("刚刚设置"));
                    }
                    self.adjust(&mut p);
                    self.prepared = Some(Arc::new(p));
                    self.error = None;
                }
                Err(e) => {
                    self.error = Some(e.clone());
                    return Err(e);
                }
            }
        }
        Ok(self.prepared.as_ref().expect("刚刚设置"))
    }

    /// 交给后台线程算好的 prepare 结果（见 [`Chart::prepare_spec`]）。
    pub fn set_prepared(&mut self, prepared: Arc<Prepared>) {
        let mut prepared = prepared;
        if self.stable_colors || self.terminal_background.is_some() {
            let mut p = (*prepared).clone();
            self.adjust(&mut p);
            prepared = Arc::new(p);
        }
        self.prepared = Some(prepared);
        self.error = None;
        // 不清 plan_key：版本号变化已让布局缓存失效，保留旧 key 才能判断"数据变了"并播放 update 动画。
        self.version += 1;
        if self.animate_updates {
            self.pending_animation = true;
        }
    }

    /// 在任意线程执行 prepare（不需要 `Chart`）。
    pub fn prepare_spec(spec: &Opt, registry: &Registry) -> Result<Prepared, SpecError> {
        prepare(spec, registry)
    }

    /// 提供一张图片（G2 image mark 的 `src`）：远程 URL、本地文件由宿主读取后交给图表
    /// （库不做 IO）。PNG 会解码出像素（字符格里按半块显示）；其他格式只有终端图片协议能显示。
    pub fn provide_image(
        &mut self,
        src: &str,
        bytes: Vec<u8>,
    ) -> Result<(), crate::image::ImageError> {
        let image = crate::image::LoadedImage::from_bytes(bytes)?;
        self.images.insert(src, image);
        self.invalidate_masks(src);
        Ok(())
    }

    /// 词云遮罩在布局时取样：遮罩图片到了要重新布局（图片 mark 在绘制时取图，不用）。
    fn invalidate_masks(&mut self, src: &str) {
        let uses = self.plan.as_ref().is_some_and(|p| {
            p.marks.iter().flatten().any(|(_, opts, kind)| {
                &**kind == "wordCloud" && opts.at("layout.imageMask").str() == Some(src)
            })
        });
        if uses {
            self.plan_key = None;
        }
    }

    /// 提供已经在宿主后台线程建好的图片（[`crate::image::LoadedImage::from_bytes`] 在后台解码 PNG，
    /// UI 线程只做插入）。
    pub fn provide_loaded_image(&mut self, src: &str, image: crate::image::LoadedImage) {
        self.images.insert(src, image);
        self.invalidate_masks(src);
    }

    /// 提供宿主自己解码好的图片（RGBA8，行优先）。
    pub fn provide_image_rgba(
        &mut self,
        src: &str,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<(), crate::image::ImageError> {
        let image = crate::image::LoadedImage::from_rgba(width, height, rgba)?;
        self.images.insert(src, image);
        self.invalidate_masks(src);
        Ok(())
    }

    /// 宿主提供的图片（像素后端按地址取图片数据）。
    pub fn images(&self) -> &crate::image::ImageStore {
        &self.images
    }

    /// 当前布局里还缺的图片地址（不是 `data:` URI、也还没提供）。宿主读取后调用
    /// [`Chart::provide_image`]，再重绘。
    pub fn image_sources(&self) -> Vec<String> {
        let Some(plan) = &self.plan else {
            return Vec::new();
        };
        let mut out: Vec<String> = Vec::new();
        // 词云的 `layout.imageMask`（布局时取样成遮罩）。
        for (_, opts, kind) in plan.marks.iter().flatten() {
            if &**kind == "wordCloud"
                && let Some(src) = opts.at("layout.imageMask").str()
                && crate::image::needs_host(src)
                && !self.images.has(src)
                && !out.iter().any(|s| s == src)
            {
                out.push(src.to_string());
            }
        }
        // 图片图案（`p(a)url`）。
        for el in &plan.elements {
            for src in el.texture.iter().flat_map(|t| t.image_sources()) {
                if crate::image::needs_host(src)
                    && !self.images.has(src)
                    && !out.iter().any(|s| s == src)
                {
                    out.push(src.to_string());
                }
            }
        }
        for el in &plan.elements {
            let image_mark = plan
                .marks
                .get(el.view)
                .and_then(|m| m.get(el.mark))
                .is_some_and(|(_, _, kind)| &**kind == "image");
            if !image_mark {
                continue;
            }
            let src = el.text.clone().or_else(|| {
                plan.marks[el.view][el.mark]
                    .1
                    .at("style.src")
                    .str()
                    .map(str::to_string)
            });
            if let Some(src) = src
                && crate::image::needs_host(&src)
                && !self.images.has(&src)
                && !out.contains(&src)
            {
                out.push(src);
            }
        }
        out
    }

    /// 最近一次 prepare 的错误。
    pub fn error(&self) -> Option<&SpecError> {
        self.error.as_ref()
    }

    /// 不影响渲染的警告（例如 encode 里像是拼错的字段名，按 G2 语义当常量渲染）。
    /// 没有 prepare 过、或 prepare 失败时为空；需要时先调用 `render` / `layout`。
    pub fn warnings(&self) -> Vec<SpecError> {
        self.prepared
            .as_ref()
            .map(|p| {
                p.views
                    .iter()
                    .flat_map(|v| v.marks.iter().flat_map(|m| m.warnings.iter().cloned()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 布局（按尺寸与影响布局的状态缓存）。
    pub fn layout(&mut self, width: u16, height: u16, state: &ChartState) -> Option<&Plan> {
        self.layout_at(width, height, state, Instant::now())
    }

    /// 布局；`now` 是动画时钟（与 `render` 收到的时间一致）。
    fn layout_at(
        &mut self,
        width: u16,
        height: u16,
        state: &ChartState,
        now: Instant,
    ) -> Option<&Plan> {
        let key = (width, height, state.layout_key(), self.version);
        if self.plan_key != Some(key) {
            let mut prepared = self.prepare().ok()?.clone();
            crate::mark::attach_image_masks(&mut prepared, &self.images);
            let plan = layout(&prepared, width, height, state, self.options);
            let old = self.plan.replace(plan);
            // 数据变化（版本号变了）才做 morph；尺寸或状态变化不动画。
            if self.pending_animation && self.plan_key.is_some_and(|k| k.3 != self.version) {
                // 上一段动画还没播完：从画面上此刻的样子出发，而不是从上一段的终点跳过去。
                let clock = self.clock(now);
                self.previous = match (old, self.previous.take()) {
                    (Some(target), Some(from)) if clock.progress < 1.0 => {
                        Some(crate::animate::snapshot(&target, &from, clock))
                    }
                    (old, _) => old,
                };
                self.start_animation(now, self.duration());
            }
            // timingKeyframe 换帧：上一帧按 key / groupKey 配对后做 morph。
            if let Some(k) = &mut self.keyframes
                && let Some(t0) = k.transition.take()
            {
                let next = self.plan.as_ref().expect("刚刚设置");
                self.previous = match (self.previous.take(), k.previous.take()) {
                    (Some(p), Some(pp)) => Some(crate::keyframe::bridge(&p, next, &pp, &prepared)),
                    _ => None,
                };
                let d = k.timeline.duration;
                self.start_animation(t0, d);
            }
            self.pending_animation = false;
            self.plan_key = Some(key);
        }
        self.plan.as_ref()
    }

    fn duration(&self) -> Duration {
        let ms = self
            .spec
            .at("animate.update.duration")
            .num()
            .or_else(|| self.spec.at("animate.duration").num())
            .unwrap_or(400.0);
        crate::animate::duration_ms(ms.trunc())
    }

    /// 播放 enter 动画（首次出现时调用）。
    pub fn animate_enter(&mut self, now: Instant) {
        let ms = self
            .spec
            .at("animate.enter.duration")
            .num()
            .unwrap_or(600.0);
        self.previous = None;
        self.start_animation(now, crate::animate::duration_ms(ms.trunc()));
    }

    /// 开始一段动画：`base` 是没有单独指定时长的图元所用的时长；整段时长在渲染前按图元的
    /// 延迟、时长（`enterDelay` 等通道、mark 的 `animate`）补算。
    fn start_animation(&mut self, start: Instant, base: Duration) {
        self.animation = Some((start, base));
        self.anim_base = base;
        self.extent_dirty = true;
    }

    fn clock(&self, now: Instant) -> crate::animate::Clock {
        match self.animation {
            Some((start, d)) => {
                let elapsed = now.saturating_duration_since(start).as_secs_f64() * 1e3;
                let total = d.as_secs_f64() * 1e3;
                crate::animate::Clock {
                    elapsed,
                    progress: if total > 0.0 {
                        (elapsed / total).min(1.0)
                    } else {
                        1.0
                    },
                    base: self.anim_base.as_secs_f64() * 1e3,
                }
            }
            None => crate::animate::Clock::DONE,
        }
    }

    /// 渲染到内部画布并返回它。spec 有错时画出错误信息。
    pub fn render(&mut self, width: u16, height: u16, state: &ChartState, now: Instant) -> &Raster {
        self.advance_keyframes(now);
        // 后台解码完的 `data:` 图片：词云遮罩在布局时取样，要重新布局。
        let generation = self.images.generation();
        if generation != self.image_generation {
            self.image_generation = generation;
            let masks = self.plan.as_ref().is_some_and(|p| {
                p.marks.iter().flatten().any(|(_, opts, kind)| {
                    &**kind == "wordCloud" && opts.at("layout.imageMask").str().is_some()
                })
            });
            if masks {
                self.plan_key = None;
            }
        }
        if self.layout_at(width, height, state, now).is_none() {
            self.raster.reset(width, height, None);
            if let Some(e) = &self.error {
                let msg = format!("图表配置错误 {e}");
                for (i, line) in wrap(&msg, width).iter().enumerate() {
                    self.raster.text(
                        0,
                        i as i32,
                        line,
                        crate::raster::Style::fg(crate::color::Rgb(220, 80, 80)),
                        i32::from(width),
                    );
                }
            }
            return &self.raster;
        }
        if self.extent_dirty
            && let (Some((start, base)), Some(plan)) = (self.animation, self.plan.as_ref())
        {
            let base_ms = base.as_secs_f64() * 1e3;
            let total = crate::animate::extent(plan, self.previous.as_ref(), base_ms).max(base_ms);
            self.animation = Some((start, crate::animate::duration_ms(total)));
            self.extent_dirty = false;
        }
        let clock = self.clock(now);
        if clock.progress >= 1.0 {
            self.animation = None;
            self.previous = None;
        }
        let plan = self.plan.as_ref().expect("已布局");
        render_with(
            plan,
            state,
            Frame {
                previous: self.previous.as_ref(),
                progress: clock.progress,
                images: Some(&self.images),
                elapsed: clock.elapsed,
                base: clock.base,
            },
            &mut self.raster,
            &mut self.canvas,
        );
        &self.raster
    }

    /// 推进 timingKeyframe 时间线（`render` 会自动调用）。换帧时切换到新关键帧的 prepare 结果，
    /// 下一次布局接上过渡动画。
    pub fn advance_keyframes(&mut self, now: Instant) {
        let Some(k) = &mut self.keyframes else {
            return;
        };
        if k.advance(now) {
            k.previous = self.prepared.take();
            self.version += 1;
            self.pending_animation = true;
        }
    }

    /// 从头播放 timingKeyframe 序列。
    pub fn restart_keyframes(&mut self, now: Instant) {
        if let Some(k) = &mut self.keyframes {
            if k.step != 0 {
                k.previous = None;
                self.prepared = None;
                self.version += 1;
            }
            k.restart(now);
            self.animation = None;
            self.previous = None;
        }
    }

    /// timingKeyframe 的进度：（当前步，总步数）；不是关键帧动画时为 `None`。
    pub fn keyframe_step(&self) -> Option<(usize, usize)> {
        self.keyframes
            .as_ref()
            .map(|k| (k.step, k.timeline.sequence.len()))
    }

    /// 动画进行中时返回下一帧时间（交给 uiloop 的 `wake_at`）。
    pub fn next_frame(&self, now: Instant) -> Option<Instant> {
        // `data:` 图片还在后台解码：解码完要重绘。
        if self.images.pending() {
            return Some(now + Duration::from_millis(16));
        }
        if let Some(t) = self.keyframes.as_ref().and_then(|k| k.next_frame(now)) {
            return Some(t);
        }
        let (start, d) = self.animation?;
        let end = start.checked_add(d)?;
        (now < end).then(|| now + Duration::from_millis(16))
    }

    /// 最近一次渲染的画布。
    pub fn raster(&self) -> &Raster {
        &self.raster
    }

    /// 最近一次布局。
    pub fn plan(&self) -> Option<&Plan> {
        self.plan.as_ref()
    }

    /// 某格命中的图元。
    pub fn pick(&self, x: u16, y: u16) -> Option<&Element> {
        let id = self.raster.hit(x, y)?;
        self.plan.as_ref()?.elements.get(id as usize)
    }

    /// 当前 tooltip 内容（宿主可以自己画）。
    pub fn tooltip(&self, state: &ChartState) -> Option<TooltipContent> {
        tooltip(self.plan.as_ref()?, state, &self.raster)
    }

    /// 处理输入，返回交给宿主 `state.apply` 的动作。
    pub fn handle(&self, state: &ChartState, input: Input) -> Vec<Action> {
        match &self.plan {
            Some(plan) => interaction::handle(plan, &self.raster, state, input),
            None => Vec::new(),
        }
    }
}

fn wrap(text: &str, width: u16) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    let mut w = 0;
    for ch in text.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as u16;
        if w + cw > width.max(1) {
            out.push(std::mem::take(&mut line));
            w = 0;
        }
        line.push(ch);
        w += cw;
    }
    out.push(line);
    out
}
