//! TUI Markdown 预览里的 ```` ```chart ```` 块。
//!
//! 事件流：
//! - `batch_end` 同步预览文本里的 chart 块（文本哈希不变时不扫描），把新块派发到后台
//!   解析 + prepare，完成后投递 `AppEvent::TuiChartBuilt`，由 TUI 循环在 drain 里装入；
//! - 绘制时经 termframe Markdown 的围栏块钩子只画可见行；图表画布按（尺寸、交互状态、动画）缓存，
//!   缓存命中时直接复用编码好的行；
//! - 鼠标与键盘在 drain 里翻译成 `termchart::Input`，`Chart::handle` 产生的动作由宿主
//!   `ChartState::apply`；动画用 `Chart::next_frame` 交给循环的 `wake_at`。

use super::*;
use crate::workspace::chart_block;
use std::sync::Arc;
use termchart::{Chart, ChartState, Input as ChartInput, Key as ChartKey};
use termframe::markdown::{FencedBlock, FencedBlockRenderer};

/// 后台构建完成的图表，经唯一 AppEvent 队列回到 TUI 循环。
pub(in crate::workspace) struct TuiChartBuilt {
    /// 所属 Markdown 工作台 key。
    pub workbench: String,
    /// 围栏块标识。
    pub id: u64,
    /// 已 prepare 的图表或可读错误。
    pub result: Result<Chart, String>,
    /// 解析外部文件得到的信息（没有引用时为默认值）。
    pub meta: ChartBuildMeta,
}

/// 解析块引用的外部文件（`file=`、fetch 数据）得到的信息。
#[derive(Debug, Default)]
pub(in crate::workspace) struct ChartBuildMeta {
    /// 读过的文件：登记到 `chart_deps`，改动后重建。
    pub deps: Vec<termchart::source::Dep>,
    /// 用了 `file=` 时合成 spec 的尺寸。
    pub size: Option<chart_block::SpecSizeHint>,
    /// 合成 spec 文本长度（morph 上限）；`None` 时按块内容长度。
    pub spec_len: Option<usize>,
}

/// 一个待派发的后台构建。
#[derive(Debug, Clone)]
pub(in crate::workspace) struct ChartRequest {
    /// 围栏块标识。
    pub id: u64,
    /// 块内容。
    pub source: Arc<str>,
    /// 围栏 info（`chart file=charts/a.json`）。
    pub info: Arc<str>,
}

impl ChartRequest {
    /// 后台构建（解析外部文件 + prepare；只在后台线程调用）。`origin` 为 `None`（面板）时引用报错。
    pub(in crate::workspace) fn build(
        &self,
        origin: Option<&termchart::source::Origin>,
        background: &str,
    ) -> (Result<Chart, String>, ChartBuildMeta) {
        let resolved =
            chart_block::build_chart_resolved(&self.source, &self.info, origin, Some(background));
        let meta = ChartBuildMeta {
            deps: resolved.deps,
            size: resolved.size,
            spec_len: Some(resolved.spec_len),
        };
        (resolved.result, meta)
    }
}

/// 图表块当前内容。
enum ChartBody {
    /// 等待后台构建。
    Pending,
    /// 可渲染的图表。
    Ready(Box<Chart>),
    /// spec 错误。
    Failed(String),
}

/// 一次渲染的缓存：尺寸与交互状态不变、且没有动画时直接复用。
struct RenderedChart {
    width: u16,
    height: u16,
    state: ChartState,
    animating: bool,
    rows: Vec<Arc<str>>,
}

/// 单个 chart 块的状态。
pub(super) struct ChartEntry {
    /// spec 原文。
    source: Arc<str>,
    /// 围栏 info（解析 `file=`）。
    info: Arc<str>,
    /// 合成 spec 的尺寸（`file=` 块，构建后才知道）；`None` 时用块内容里的尺寸。
    size: Option<chart_block::SpecSizeHint>,
    /// 合成 spec 文本长度（morph 上限）。
    spec_len: usize,
    body: ChartBody,
    /// 已派发后台构建。
    requested: bool,
    /// 原文在同一位置被改动：保留旧图表，新结果到达时做 update 动画。
    updating: bool,
    /// 交互状态（悬停、图例过滤、缩放……），归宿主所有。
    pub state: ChartState,
    rendered: Option<RenderedChart>,
    /// 上一帧是否画出（只为可见图表安排动画唤醒）。
    visible: bool,
    /// enter 动画等到图表第一次出现在屏幕上再开始（文档打开时屏幕外的图表也能看到动画）。
    enter_pending: bool,
}

impl markdoc::fence::BlockEntry for ChartEntry {
    /// （原文，围栏 info）。
    type Block = (Arc<str>, Arc<str>);

    /// 新块等待构建。示例：`fresh((spec, "chart"))` -> `ChartBody::Pending`、未派发。
    fn fresh((source, info): Self::Block) -> Self {
        Self {
            spec_len: source.len(),
            source,
            info,
            size: None,
            body: ChartBody::Pending,
            requested: false,
            updating: false,
            state: ChartState::default(),
            rendered: None,
            visible: false,
            enter_pending: false,
        }
    }

    /// 原文在同一位置被改动：保留旧图表与交互状态，新结果到达时播放 update 动画。
    ///
    /// 示例：已画出的块改了数据 -> `updating = true`、重新派发构建；还没画出的 -> 回到 Pending。
    fn renew(&mut self, (source, info): Self::Block) {
        self.updating = matches!(self.body, ChartBody::Ready(_));
        if !self.updating {
            self.body = ChartBody::Pending;
        }
        self.source = source;
        self.info = info;
        self.requested = false;
    }
}

impl ChartEntry {
    fn chart(&self) -> Option<&Chart> {
        match &self.body {
            ChartBody::Ready(chart) => Some(chart),
            ChartBody::Pending | ChartBody::Failed(_) => None,
        }
    }
}

/// 一个 Markdown 工作台里的全部 chart 块。
#[derive(Default)]
pub(super) struct ChartBlocks {
    /// 上次同步的文本哈希。
    text_hash: Option<u64>,
    /// 文档顺序的 chart 块及其状态。
    pub blocks: markdoc::fence::BlockSet<ChartEntry>,
    /// 影响块高度的状态（源码视图、错误）变化计数，参与 Markdown 解析缓存键。
    layout_generation: u64,
    /// 同一文档里的 ```` ```mermaid ```` 块（共用同步、绘制钩子与指针路由）。
    pub diagrams: super::diagram::DiagramBlocks,
    /// The one figure of the full-screen view: it takes all rows and columns there are.
    pub full: bool,
    /// Of the line in place of a figure that only the GUI draws; set where the text is drawn.
    pub language: AppLanguage,
}

impl std::fmt::Debug for ChartBlocks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChartBlocks")
            .field("order", &self.blocks.order)
            .field("layout_generation", &self.layout_generation)
            .finish_non_exhaustive()
    }
}

impl ChartBlocks {
    /// Info string and source of block `id`, e.g. ("mermaid", "flowchart LR …").
    pub(super) fn figure(&self, id: u64) -> Option<(String, String)> {
        let chart = self.blocks.entries.get(&id);
        chart
            .map(|entry| (entry.info.to_string(), entry.source.to_string()))
            .or_else(|| self.diagrams.figure(id))
    }

    /// 文本变化时重新识别 chart 块。
    ///
    /// 新块等待构建、消失的块丢弃；同一位置的块原文被改动时沿用旧图表与交互状态，
    /// 新结果到达后播放 update 动画。返回是否有变化。
    pub(super) fn sync(&mut self, markdown: &str) -> bool {
        let hash = xxhash_rust::xxh3::xxh3_64(markdown.as_bytes());
        if self.text_hash == Some(hash) {
            return false;
        }
        self.text_hash = Some(hash);
        let all = markdoc::fence::fenced_sources(markdown);
        let diagrams_changed = self.diagrams.sync(&all);
        if diagrams_changed {
            self.layout_generation = self.layout_generation.wrapping_add(1);
        }
        let sources: Vec<_> = all
            .into_iter()
            .filter(|block| chart_block::is_chart_fence(&block.info))
            .collect();
        let order: Vec<u64> = sources.iter().map(|block| block.id).collect();
        let pairs = markdoc::fence::pair_by_position(&self.blocks.order, &order);
        let blocks = sources
            .into_iter()
            .map(|block| {
                let info: Arc<str> = Arc::from(block.info.trim());
                (block.id, (Arc::from(block.source), info))
            })
            .collect();
        if !self.blocks.sync(blocks, &pairs) {
            return diagrams_changed;
        }
        self.layout_generation = self.layout_generation.wrapping_add(1);
        true
    }

    /// 取出尚未派发的后台构建请求（块标识与内容；测试用）。
    #[cfg(test)]
    pub(super) fn take_requests(&mut self) -> Vec<(u64, Arc<str>)> {
        self.take_build_requests()
            .into_iter()
            .map(|request| (request.id, request.source))
            .collect()
    }

    /// 取出尚未派发的后台构建请求。
    pub(super) fn take_build_requests(&mut self) -> Vec<ChartRequest> {
        let mut requests = Vec::new();
        for id in &self.blocks.order {
            if let Some(entry) = self.blocks.entries.get_mut(id)
                && !entry.requested
            {
                entry.requested = true;
                requests.push(ChartRequest {
                    id: *id,
                    source: entry.source.clone(),
                    info: entry.info.clone(),
                });
            }
        }
        requests
    }

    /// 块引用的外部文件变了：沿用旧图表，重新派发构建，结果到达时播放 update 动画（与编辑原文相同）。
    /// 块已消失时返回 `false`。
    pub(super) fn files_changed(&mut self, id: u64) -> bool {
        let Some(entry) = self.blocks.entries.get_mut(&id) else {
            // mermaid 块的 `file=`：沿用旧图，重新派发构建。
            return self.diagrams.files_changed(id);
        };
        entry.updating = matches!(entry.body, ChartBody::Ready(_));
        entry.requested = false;
        true
    }

    /// 装入后台构建结果；块已消失时丢弃。返回是否需要重绘。
    pub(super) fn apply_built(&mut self, id: u64, result: Result<Chart, String>) -> bool {
        self.apply_built_meta(id, result, &ChartBuildMeta::default())
    }

    /// 同 [`apply_built`](Self::apply_built)，并装入解析外部文件得到的尺寸与 spec 长度。
    pub(super) fn apply_built_meta(
        &mut self,
        id: u64,
        result: Result<Chart, String>,
        meta: &ChartBuildMeta,
    ) -> bool {
        let Some(entry) = self.blocks.entries.get_mut(&id) else {
            return false;
        };
        let was_failed = matches!(entry.body, ChartBody::Failed(_));
        if result.is_ok() {
            if entry.size != meta.size {
                entry.size = meta.size;
                self.layout_generation = self.layout_generation.wrapping_add(1);
            }
            entry.spec_len = meta.spec_len.unwrap_or(entry.source.len());
        }
        match result {
            Ok(mut chart) => {
                let morphed = match &mut entry.body {
                    ChartBody::Ready(old)
                        if entry.updating
                            && entry.spec_len <= chart_block::MORPH_SOURCE_LIMIT
                            && old.keyframe_step().is_none()
                            && chart.keyframe_step().is_none() =>
                    {
                        match chart.prepare().map(Arc::clone) {
                            Ok(prepared) => {
                                old.set_animate_updates(true);
                                old.set_spec(chart.spec().clone());
                                old.set_prepared(prepared);
                                true
                            }
                            Err(_) => false,
                        }
                    }
                    _ => false,
                };
                if !morphed {
                    entry.enter_pending = !chart.spec().get("animate").is_false();
                    // timingKeyframe：其余关键帧在后台 prepare，换帧时渲染线程只取缓存。
                    chart.set_keyframe_prefetch(true);
                    entry.body = ChartBody::Ready(Box::new(chart));
                }
            }
            Err(message) => entry.body = ChartBody::Failed(message),
        }
        let failed = matches!(entry.body, ChartBody::Failed(_));
        if failed != was_failed {
            self.layout_generation = self.layout_generation.wrapping_add(1);
        }
        entry.updating = false;
        entry.rendered = None;
        true
    }

    /// 装入后台排好的 mermaid 图；块已消失时丢弃。返回是否需要重绘。
    pub(super) fn apply_diagram_built(
        &mut self,
        id: u64,
        result: super::diagram::DiagramBuild,
    ) -> bool {
        let applied = self.diagrams.apply_built(id, result, Instant::now());
        if applied {
            self.layout_generation = self.layout_generation.wrapping_add(1);
        }
        applied
    }

    /// chart 或 mermaid 块是否还在。
    pub(super) fn contains(&self, id: u64) -> bool {
        self.blocks.entries.contains_key(&id) || self.diagrams.contains(id)
    }

    /// 把输入交给图表并应用产生的动作（mermaid 块：横向滚动）。返回 (是否产生了动作, 状态是否变化)。
    pub(super) fn handle_input(&mut self, id: u64, input: ChartInput) -> (bool, bool) {
        let Some(entry) = self.blocks.entries.get_mut(&id) else {
            return self.diagrams.handle_input(id, input);
        };
        let ChartBody::Ready(chart) = &entry.body else {
            return (false, false);
        };
        let actions = chart.handle(&entry.state, input);
        let reacted = !actions.is_empty();
        let mut changed = false;
        for action in actions {
            changed |= entry.state.apply(action);
        }
        (reacted, changed)
    }

    /// 是否是图块（mermaid / g6：焦点路由按它选浏览输入映射）。
    pub(super) fn is_diagram(&self, id: u64) -> bool {
        self.diagrams.contains(id)
    }

    /// 是否是 g6 块（焦点路由另外把 Tab / 空格 / `c` 交给它）。
    pub(super) fn is_graph(&self, id: u64) -> bool {
        self.diagrams.is_graph(id)
    }

    /// mermaid 块的浏览输入。返回视图是否变了。
    pub(super) fn handle_diagram(&mut self, id: u64, input: super::diagram::DiagramInput) -> bool {
        self.diagrams.handle(id, input)
    }

    /// 宿主直接修改交互状态（例如取消单击产生的零长度框选）。
    pub(super) fn apply_action(&mut self, id: u64, action: termchart::Action) -> bool {
        self.blocks
            .entries
            .get_mut(&id)
            .is_some_and(|entry| entry.state.apply(action))
    }

    /// 可见图表与图块（mermaid / g6 的过渡、循环动效）里最早的动画帧时间。
    pub(super) fn next_frame(&self, now: Instant) -> Option<Instant> {
        self.blocks
            .entries
            .values()
            .filter(|entry| entry.visible)
            .filter_map(|entry| entry.chart()?.next_frame(now))
            .chain(self.diagrams.next_frame(now))
            .min()
    }

    /// 可见图表是否停在动画中间帧（包括刚结束、还没画最后一帧的动画）：需要再画一帧。
    ///
    /// 唤醒时间由 [`next_frame`](Self::next_frame) 交给循环；出帧频率受 `--fps` 上限约束。
    pub(super) fn animating(&self) -> bool {
        self.blocks.entries.values().any(|entry| {
            entry.visible
                && entry
                    .rendered
                    .as_ref()
                    .is_some_and(|rendered| rendered.animating)
        }) || self.diagrams.animating()
    }

    /// 上一帧出现在屏幕上、还没播 enter 动画的图表从现在开始播放。返回是否有图表开始。
    ///
    /// 在 `batch_end` 调用（不在绘制路径里改动画时钟）；等待期间图表内容区留空一帧。
    pub(super) fn start_visible_enters(&mut self, now: Instant) -> bool {
        let mut started = false;
        for entry in self.blocks.entries.values_mut() {
            if entry.visible
                && entry.enter_pending
                && let ChartBody::Ready(chart) = &mut entry.body
            {
                chart.animate_enter(now);
                entry.enter_pending = false;
                entry.rendered = None;
                started = true;
            }
        }
        // g6 图块同样等到第一次出现在屏幕上再播 enter。
        started |= self.diagrams.start_visible_enters(now);
        started
    }

    /// 新一帧开始前清可见标记（绘制时重新标记）。
    pub(super) fn begin_frame(&mut self) {
        for entry in self.blocks.entries.values_mut() {
            entry.visible = false;
        }
        self.diagrams.begin_frame();
    }
}

/// 图表在屏幕上的可见区域：鼠标坐标换算成画布坐标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChartRegion {
    /// 所属 Markdown 工作台。
    pub key: String,
    /// 围栏块标识。
    pub id: u64,
    /// 可见区域左上角（屏幕坐标）。
    pub x: u16,
    /// 可见区域左上角（屏幕坐标）。
    pub y: u16,
    /// 可见宽度。
    pub width: u16,
    /// 可见高度。
    pub height: u16,
    /// 画布顶部被滚出的行数：屏幕 `y` 对应画布第 `skip` 行。
    pub skip: u16,
    /// 画布左侧被横向滚出的列数：屏幕 `x` 对应画布第 `skip_x` 列（面板画布横向滚动时）。
    pub skip_x: u16,
}

impl ChartRegion {
    /// 屏幕坐标 -> 画布坐标（区域外的点夹到边缘，拖动出界时使用）。
    fn local(&self, column: u16, row: u16) -> (u16, u16) {
        let column = column.clamp(self.x, self.x + self.width.saturating_sub(1));
        let row = row.clamp(self.y, self.y + self.height.saturating_sub(1));
        (column - self.x + self.skip_x, row - self.y + self.skip)
    }
}

/// 在命中区里找鼠标下最上层的区域；它是图表时返回图表区域。
pub(super) fn chart_region_at(
    hit_regions: &[HitRegion],
    column: u16,
    row: u16,
) -> Option<ChartRegion> {
    let region = hit_regions
        .iter()
        .rev()
        .find(|region| region.rect.contains(column, row))?;
    match region.left.as_ref() {
        Some(HitAction::ChartArea(chart)) => Some(chart.clone()),
        _ => None,
    }
}

/// 路由给图表的一条命令。
#[derive(Debug, Clone, PartialEq)]
pub(super) enum ChartCommand {
    /// 交给图表的输入。
    Input {
        /// 工作台。
        key: String,
        /// 块标识。
        id: u64,
        /// 输入。
        input: ChartInput,
    },
    /// 单击没有拖动：撤销按下时开始的零长度框选。
    CancelBrush {
        /// 工作台。
        key: String,
        /// 块标识。
        id: u64,
    },
    /// 交给 mermaid 块的浏览输入。
    Diagram {
        /// 工作台（面板 md 块以 `PANEL_CHART_PREFIX` 开头）。
        key: String,
        /// 块标识。
        id: u64,
        /// 输入。
        input: super::diagram::DiagramInput,
    },
}

/// 鼠标路由结果。
#[derive(Debug, Clone, PartialEq)]
pub(super) enum ChartRoute {
    /// 与图表无关，按原有预览逻辑处理（可能先执行离开、释放焦点等命令）。
    PassThrough(Vec<ChartCommand>),
    /// 图表消费了事件。
    Consumed(Vec<ChartCommand>),
    /// 滚轮交给图表试一试：图表有反应（缩放）才算消费，否则继续滚动预览。
    Wheel(ChartCommand),
}

/// 预览里的指针状态：悬停、焦点、拖动。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ChartPointer {
    /// 指针所在图表。
    pub hovered: Option<(String, u64)>,
    /// 处于键盘模式（获得焦点）的图：接收滚轮与按键。只经图右上角的 `keys` 徽标进入（[`Self::press_keys_badge`]），
    /// 再点徽标、点别处或 Esc 退出；点 / 拖图本身不改它。
    pub focused: Option<(String, u64)>,
    /// 正在拖动（按下时的区域、起点、是否移动过）。
    pub dragging: Option<(ChartRegion, (u16, u16), bool)>,
}

impl ChartPointer {
    /// 路由一个鼠标事件；`hit` 是鼠标下最上层的图表区域。
    ///
    /// 优先级：拖动中的图表捕获全部拖动；普通滚轮始终滚动预览，只有键盘模式的图表（或按住 Ctrl）才把滚轮交给
    /// 图表，且图表没有反应时仍滚动预览；点 / 拖图表只交互（tooltip、图例、刷选），焦点只经 `keys` 徽标切换。
    ///
    /// 示例：在图表上按下 -> `Consumed([Input(DragStart)])`，焦点不变；按徽标 -> `Consumed([])` 且进入键盘模式。
    pub(super) fn route(&mut self, event: &MouseEvent, hit: Option<ChartRegion>) -> ChartRoute {
        let input = |region: &ChartRegion, input: ChartInput| ChartCommand::Input {
            key: region.key.clone(),
            id: region.id,
            input,
        };
        match event.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                let Some((region, start, moved)) = self.dragging.as_mut() else {
                    return ChartRoute::PassThrough(Vec::new());
                };
                let (x, y) = region.local(event.column, event.row);
                *moved |= (x, y) != *start;
                ChartRoute::Consumed(vec![input(region, ChartInput::Drag(x, y))])
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let Some((region, _, moved)) = self.dragging.take() else {
                    return ChartRoute::PassThrough(Vec::new());
                };
                let (x, y) = region.local(event.column, event.row);
                if moved {
                    ChartRoute::Consumed(vec![input(&region, ChartInput::DragEnd(x, y))])
                } else {
                    ChartRoute::Consumed(vec![
                        ChartCommand::CancelBrush {
                            key: region.key.clone(),
                            id: region.id,
                        },
                        input(&region, ChartInput::Click(x, y)),
                    ])
                }
            }
            MouseEventKind::Moved => {
                let mut commands = Vec::new();
                let target = hit.as_ref().map(|region| (region.key.clone(), region.id));
                if self.hovered != target
                    && let Some((key, id)) = self.hovered.take()
                {
                    commands.push(ChartCommand::Input {
                        key,
                        id,
                        input: ChartInput::Leave,
                    });
                }
                let Some(region) = hit else {
                    return ChartRoute::PassThrough(commands);
                };
                let (x, y) = region.local(event.column, event.row);
                commands.push(input(&region, ChartInput::Move(x, y)));
                self.hovered = target;
                ChartRoute::Consumed(commands)
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let Some(region) = hit else {
                    // 点击图表以外：释放焦点，事件继续交给原有逻辑。
                    self.focused = None;
                    return ChartRoute::PassThrough(Vec::new());
                };
                if self.press_keys_badge(event, &region) {
                    return ChartRoute::Consumed(Vec::new());
                }
                let (x, y) = region.local(event.column, event.row);
                let command = input(&region, ChartInput::DragStart(x, y));
                self.dragging = Some((region, (x, y), false));
                ChartRoute::Consumed(vec![command])
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                // 预览滚动会把图表移出指针下方：先让悬停的图表收起 tooltip。
                let leave = |pointer: &mut Self| {
                    pointer
                        .hovered
                        .take()
                        .map(|(key, id)| ChartCommand::Input {
                            key,
                            id,
                            input: ChartInput::Leave,
                        })
                        .into_iter()
                        .collect::<Vec<_>>()
                };
                let Some(region) = hit else {
                    return ChartRoute::PassThrough(leave(self));
                };
                let focused = self.focused.as_ref() == Some(&(region.key.clone(), region.id));
                if !focused && !event.modifiers.contains(KeyModifiers::CONTROL) {
                    return ChartRoute::PassThrough(leave(self));
                }
                let (x, y) = region.local(event.column, event.row);
                let delta = if event.kind == MouseEventKind::ScrollUp {
                    1
                } else {
                    -1
                };
                ChartRoute::Wheel(input(&region, ChartInput::Wheel(x, y, delta)))
            }
            _ => ChartRoute::PassThrough(Vec::new()),
        }
    }

    /// 按下落在图（`region`）上时的焦点规则（图表与图块共用；键盘模式只在这里切换）：按在 `keys` 徽标上进入 /
    /// 退出这幅图的键盘模式并返回 `true`（事件到此为止）；按在图的其他地方时，键盘模式在别的图上就退出，在这幅图上
    /// 不变，返回 `false`（照常交互）。
    ///
    /// 示例：没进入、按徽标 -> `true`，`focused` 变成这幅图；键盘模式在块 7、按块 9 的正文 -> `false`，`focused` 清空。
    fn press_keys_badge(&mut self, event: &MouseEvent, region: &ChartRegion) -> bool {
        let target = (region.key.clone(), region.id);
        let focused = self.focused.as_ref() == Some(&target);
        let (x, y, w) = (region.x, region.y, region.width);
        if super::keys_badge::hit(x, y, w, focused, event.column, event.row) {
            self.focused = if focused { None } else { Some(target) };
            return true;
        }
        if !focused {
            self.focused = None;
        }
        false
    }

    /// 键盘模式的图表接收的按键：←→ 沿图元移动 tooltip、↑↓ 切换同一位置的系列、Enter 选中、`+` / `-` 缩放；
    /// Esc 清掉焦点、选中与视口并退出键盘模式。不在键盘模式或按键无关时返回 `None`（交给终端 / 编辑区）。
    ///
    /// 示例：键盘模式里 `→` -> `Input(Key(Right))`；`x` -> `None`。
    pub(super) fn route_key(&mut self, key: &KeyEvent) -> Option<ChartCommand> {
        let (workbench, id) = self.focused.clone()?;
        let chart_key = match key.code {
            KeyCode::Left => ChartKey::Left,
            KeyCode::Right => ChartKey::Right,
            KeyCode::Up => ChartKey::Up,
            KeyCode::Down => ChartKey::Down,
            KeyCode::Enter => ChartKey::Enter,
            KeyCode::Esc => {
                self.focused = None;
                ChartKey::Escape
            }
            KeyCode::Char('+') | KeyCode::Char('=') => ChartKey::ZoomIn,
            KeyCode::Char('-') => ChartKey::ZoomOut,
            _ => return None,
        };
        Some(ChartCommand::Input {
            key: workbench,
            id,
            input: ChartInput::Key(chart_key),
        })
    }

    /// 图块（mermaid / g6）的鼠标路由（同一套焦点 / 拖动状态，宿主按目标块是图块时调用）：按下开始拖动（g6
    /// 松开没移动算单击），拖动平移、松开结束；焦点（键盘模式）只经右上角的键盘模式徽标（[`Self::press_keys_badge`]）
    /// 进入 / 退出，按在图的其他地方不改焦点，按在别的块或块外释放焦点；有焦点时滚轮纵向、Shift + 滚轮（或横向
    /// 滚轮）横向，图没有动时交还预览；其余事件（悬停、离开）按图表规则。
    ///
    /// 示例：在图上按下 -> `Consumed([Diagram(Press)])`，焦点不变；按徽标 -> `Consumed([])` 且取得焦点；
    /// 没焦点的滚轮 -> `PassThrough`。
    pub(super) fn route_diagram(
        &mut self,
        event: &MouseEvent,
        hit: Option<ChartRegion>,
    ) -> ChartRoute {
        use super::diagram::DiagramInput;
        use termdiagram::view::Input as View;
        let command = |region: &ChartRegion, input: View| ChartCommand::Diagram {
            key: region.key.clone(),
            id: region.id,
            input: DiagramInput::View(input),
        };
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let Some(region) = hit else {
                    return self.route(event, None);
                };
                if self.press_keys_badge(event, &region) {
                    return ChartRoute::Consumed(Vec::new());
                }
                let (x, y) = region.local(event.column, event.row);
                let input = command(&region, View::Press(x, y));
                self.dragging = Some((region, (x, y), false));
                ChartRoute::Consumed(vec![input])
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let Some((region, start, moved)) = self.dragging.as_mut() else {
                    return ChartRoute::PassThrough(Vec::new());
                };
                let (x, y) = region.local(event.column, event.row);
                *moved |= (x, y) != *start;
                ChartRoute::Consumed(vec![command(region, View::Drag(x, y))])
            }
            MouseEventKind::Up(MouseButton::Left) => match self.dragging.take() {
                Some((region, _, _)) => ChartRoute::Consumed(vec![command(&region, View::Release)]),
                None => ChartRoute::PassThrough(Vec::new()),
            },
            // 悬停（g6：高亮邻居；mermaid 不变）。
            MouseEventKind::Moved if hit.is_some() => {
                let Some(region) = hit else {
                    return ChartRoute::PassThrough(Vec::new());
                };
                let (x, y) = region.local(event.column, event.row);
                let target = (region.key.clone(), region.id);
                let mut commands = Vec::new();
                if self.hovered.as_ref() != Some(&target)
                    && let Some((key, id)) = self.hovered.take()
                {
                    commands.push(ChartCommand::Input {
                        key,
                        id,
                        input: ChartInput::Leave,
                    });
                }
                self.hovered = Some(target);
                commands.push(ChartCommand::Diagram {
                    key: region.key.clone(),
                    id: region.id,
                    input: DiagramInput::Hover(x, y),
                });
                ChartRoute::Consumed(commands)
            }
            MouseEventKind::ScrollUp
            | MouseEventKind::ScrollDown
            | MouseEventKind::ScrollLeft
            | MouseEventKind::ScrollRight => {
                let Some(region) = hit else {
                    return ChartRoute::PassThrough(Vec::new());
                };
                if self.focused.as_ref() != Some(&(region.key.clone(), region.id)) {
                    return ChartRoute::PassThrough(Vec::new());
                }
                let shift = event.modifiers.contains(KeyModifiers::SHIFT)
                    || matches!(
                        event.kind,
                        MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight
                    );
                let down = matches!(
                    event.kind,
                    MouseEventKind::ScrollDown | MouseEventKind::ScrollRight
                );
                ChartRoute::Wheel(command(&region, View::Wheel { down, shift }))
            }
            _ => self.route(event, hit),
        }
    }

    /// 获得焦点的图块接收的按键：方向键 / `hjkl` 平移，PgUp / PgDn 翻页，Home / End，`m` 开关
    /// 小地图；Esc 释放焦点。`graph`（g6 块）另外接收 Tab / Shift+Tab（移光标）、空格 / 回车（选中）、`c`（折叠 /
    /// 展开）。没有焦点或按键无关时返回 `None`（交给页面）。
    ///
    /// 示例：`j` -> `Diagram(View(Key(Char('j'))))`；g6 块的 Tab -> `Diagram(Graph(Next))`；`x` -> `None`。
    pub(super) fn route_diagram_key(
        &mut self,
        key: &KeyEvent,
        graph: bool,
    ) -> Option<ChartCommand> {
        use super::diagram::DiagramInput;
        use termdiagram::view::{Input as View, Key};
        let (workbench, id) = self.focused.clone()?;
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
        {
            return None;
        }
        let input = match key.code {
            KeyCode::Left => DiagramInput::View(View::Key(Key::Left)),
            KeyCode::Right => DiagramInput::View(View::Key(Key::Right)),
            KeyCode::Up => DiagramInput::View(View::Key(Key::Up)),
            KeyCode::Down => DiagramInput::View(View::Key(Key::Down)),
            KeyCode::PageUp => DiagramInput::View(View::Key(Key::PageUp)),
            KeyCode::PageDown => DiagramInput::View(View::Key(Key::PageDown)),
            KeyCode::Home => DiagramInput::View(View::Key(Key::Home)),
            KeyCode::End => DiagramInput::View(View::Key(Key::End)),
            KeyCode::Char(c @ ('h' | 'j' | 'k' | 'l')) => {
                DiagramInput::View(View::Key(Key::Char(c)))
            }
            KeyCode::Char('m') => DiagramInput::ToggleMinimap,
            KeyCode::Esc => {
                self.focused = None;
                DiagramInput::Escape
            }
            KeyCode::BackTab if graph => DiagramInput::Graph(vizcomp::graph::GraphKey::Prev),
            KeyCode::Tab if graph && key.modifiers.contains(KeyModifiers::SHIFT) => {
                DiagramInput::Graph(vizcomp::graph::GraphKey::Prev)
            }
            KeyCode::Tab if graph => DiagramInput::Graph(vizcomp::graph::GraphKey::Next),
            KeyCode::Char(' ') | KeyCode::Enter if graph => {
                DiagramInput::Graph(vizcomp::graph::GraphKey::Toggle)
            }
            KeyCode::Char('c') if graph => DiagramInput::Graph(vizcomp::graph::GraphKey::Collapse),
            _ => return None,
        };
        Some(ChartCommand::Diagram {
            key: workbench,
            id,
            input,
        })
    }

    /// 工作台或块消失后清掉悬空引用。
    pub(super) fn retain(&mut self, alive: impl Fn(&str, u64) -> bool) {
        if self
            .hovered
            .as_ref()
            .is_some_and(|(key, id)| !alive(key, *id))
        {
            self.hovered = None;
        }
        if self
            .focused
            .as_ref()
            .is_some_and(|(key, id)| !alive(key, *id))
        {
            self.focused = None;
        }
        if self
            .dragging
            .as_ref()
            .is_some_and(|(region, _, _)| !alive(&region.key, region.id))
        {
            self.dragging = None;
        }
    }
}

/// 预览绘制时的 chart 渲染器（termframe Markdown 围栏块钩子）。
pub(super) struct TuiChartRenderer<'a> {
    /// 工作台 key。
    pub workbench: &'a str,
    /// 该工作台的 chart 块。
    pub charts: &'a mut ChartBlocks,
    /// 预览可见行数：图表高度不超过它。
    pub viewport_rows: u16,
    /// 处于键盘模式（获得焦点）的块。
    pub focused: Option<u64>,
    /// 指针所在的块（图表与图块据此显示键盘模式徽标）。
    pub hovered: Option<u64>,
    /// 命中区（按钮与图表区域）。
    pub hit_regions: &'a mut Vec<HitRegion>,
    /// 动画时钟。
    pub now: Instant,
}

/// 键盘模式的按键提示（只在图表处于键盘模式时画在 `keys · Esc` 徽标左边；块本身没有标题栏）。
const FOCUS_HINT: &str = " wheel zoom · ←→↑↓ · Enter ";

impl TuiChartRenderer<'_> {
    fn content_rows(&self, id: u64, source: &str, width: u16) -> u16 {
        let max_rows = self.viewport_rows;
        if self.charts.full {
            return max_rows.max(1);
        }
        match self.charts.blocks.entries.get(&id) {
            Some(ChartEntry {
                body: ChartBody::Failed(message),
                info,
                ..
            }) => u16::try_from(error_box(info, message, width).len())
                .unwrap_or(u16::MAX)
                .clamp(1, max_rows.max(3)),
            Some(ChartEntry {
                size: Some(size), ..
            }) => chart_block::chart_rows(*size, max_rows),
            _ => chart_block::chart_rows(chart_block::spec_size_hint(source), max_rows),
        }
    }

    /// 画内容区第 `skip` 行起的 `area.height` 行：图表、错误框，或等待构建时的空白。
    fn draw_body(
        &mut self,
        lines: &mut [RenderLine],
        block: &FencedBlock,
        area: TuiRect,
        skip: u16,
    ) {
        let palette = tui_markdown_palette();
        let blank = " ".repeat(usize::from(area.width));
        for row in 0..area.height {
            styled_overlay_text(
                lines,
                area.y + row,
                area.x,
                &blank,
                palette.body,
                palette.background,
                false,
            );
        }
        let content_height = block.height;
        let focused = self.focused == Some(block.id);
        let full = self.charts.full;
        let Some(entry) = self.charts.blocks.entries.get_mut(&block.id) else {
            return;
        };
        match &mut entry.body {
            ChartBody::Pending => {}
            ChartBody::Failed(message) => {
                for (row, (text, color)) in error_box(&entry.info, message, area.width)
                    .into_iter()
                    .skip(usize::from(skip))
                    .take(usize::from(area.height))
                    .enumerate()
                {
                    styled_overlay_text(
                        lines,
                        area.y + row as u16,
                        area.x,
                        &text,
                        color,
                        palette.background,
                        false,
                    );
                }
            }
            ChartBody::Ready(_) if entry.enter_pending => {}
            ChartBody::Ready(chart) => {
                let width = match full {
                    true => area.width,
                    false => chart_block::chart_columns(
                        chart_block::spec_size_hint(&entry.source),
                        area.width,
                    ),
                };
                let height = content_height.max(1);
                let rendered = render_cached(
                    chart,
                    &mut entry.rendered,
                    &entry.state,
                    width,
                    height,
                    self.now,
                    palette.background,
                );
                for row in 0..area.height {
                    if let Some(text) = rendered.rows.get(usize::from(skip + row))
                        && let Some(line) = lines.get_mut(usize::from(area.y + row))
                    {
                        line.push_raw_with_width(area.x, width, text.clone());
                    }
                }
                // 键盘模式徽标（指针在图上或已进入时，可见区域第一行右侧；点它进入 / 退出，见 `route`），
                // 进入后左边列出按键。
                let hovered = self.hovered == Some(block.id);
                if area.height > 0
                    && let Some((badge_x, _, _)) =
                        super::keys_badge::draw(lines, (area.x, area.y, width), focused, hovered)
                {
                    let hint_width = display_width(FOCUS_HINT) as u16;
                    if focused && badge_x >= area.x + hint_width + 8 {
                        styled_overlay_text(
                            lines,
                            area.y,
                            badge_x - hint_width,
                            FOCUS_HINT,
                            (255, 255, 255),
                            (37, 99, 235),
                            false,
                        );
                    }
                }
                self.hit_regions.push(HitRegion {
                    rect: TuiRect {
                        x: area.x,
                        y: area.y,
                        width,
                        height: area.height,
                    },
                    left: Some(HitAction::ChartArea(ChartRegion {
                        key: self.workbench.to_string(),
                        id: block.id,
                        x: area.x,
                        y: area.y,
                        width,
                        height: area.height,
                        skip,
                        skip_x: 0,
                    })),
                    right: None,
                });
            }
        }
    }
}

impl TuiChartRenderer<'_> {
    /// 图块：先铺背景，再画可见行；可交互时登记区域（拖动滚动、`keys` 徽标进入键盘模式）。
    fn draw_diagram(
        &mut self,
        lines: &mut [RenderLine],
        block: &FencedBlock,
        area: TuiRect,
        skip: u16,
    ) {
        let palette = tui_markdown_palette();
        let blank = " ".repeat(usize::from(area.width));
        for row in 0..area.height {
            styled_overlay_text(
                lines,
                area.y + row,
                area.x,
                &blank,
                palette.body,
                palette.background,
                false,
            );
        }
        let focused = self.focused == Some(block.id);
        let window = super::diagram::FigureWindow::of(self.viewport_rows, self.charts.full);
        if let Some(rect) = self.charts.diagrams.draw(
            lines,
            block.id,
            area,
            skip,
            block.width,
            window,
            focused,
            self.now,
        ) {
            // 键盘模式徽标：指针在图上或已进入时画在可见区域第一行右侧（点它进入 / 退出，见 `route_diagram`）。
            if rect.height > 0 {
                let hovered = self.hovered == Some(block.id);
                super::keys_badge::draw(lines, (rect.x, rect.y, rect.width), focused, hovered);
            }
            self.hit_regions.push(HitRegion {
                rect,
                left: Some(HitAction::ChartArea(ChartRegion {
                    key: self.workbench.to_string(),
                    id: block.id,
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                    skip,
                    skip_x: 0,
                })),
                right: None,
            });
        } else if !self.charts.full && self.charts.diagrams.drawn(block.id) {
            // A diagram that fits has nothing to browse: only the click on it.
            self.hit_regions.push(HitRegion {
                rect: area,
                left: Some(HitAction::StillFigure(
                    super::figure_click::FigureRef::Fence {
                        key: self.workbench.to_string(),
                        id: block.id,
                    },
                )),
                right: None,
            });
        }
    }
}

impl FencedBlockRenderer for TuiChartRenderer<'_> {
    fn measure(&self, info: &str, source: &str, id: u64, width: u16) -> Option<u16> {
        if crate::workspace::markdown_diagram::is_diagram_fence(info) {
            let window = super::diagram::FigureWindow::of(self.viewport_rows, self.charts.full);
            return Some(self.charts.diagrams.rows(id, width, window));
        }
        chart_block::is_chart_fence(info).then(|| self.content_rows(id, source, width))
    }

    fn gui_only(&self) -> &str {
        i18n::text(self.charts.language, markdoc::fence::GUI_ONLY)
    }

    fn layout_key(&self) -> u64 {
        (u64::from(self.viewport_rows) << 48)
            ^ ((self.charts.language as u64) << 40)
            ^ self.charts.layout_generation
    }

    fn draw(&mut self, lines: &mut [RenderLine], block: &FencedBlock, area: TuiRect, skip: u16) {
        if self.charts.diagrams.contains(block.id) {
            self.draw_diagram(lines, block, area, skip);
            return;
        }
        if let Some(entry) = self.charts.blocks.entries.get_mut(&block.id) {
            entry.visible = true;
        }
        if area.height > 0 {
            self.draw_body(lines, block, area, skip);
        }
    }
}

/// 渲染（必要时）并返回缓存：尺寸、交互状态都没变且不在动画中时复用上次的行。
fn render_cached<'a>(
    chart: &mut Chart,
    cache: &'a mut Option<RenderedChart>,
    state: &ChartState,
    width: u16,
    height: u16,
    now: Instant,
    background: (u8, u8, u8),
) -> &'a RenderedChart {
    let fresh = cache.as_ref().is_some_and(|rendered| {
        rendered.width == width
            && rendered.height == height
            && !rendered.animating
            && rendered.state == *state
    });
    if !fresh {
        let raster = chart.render(width, height, state, now);
        let rows = raster_rows(raster, background);
        let animating = chart.next_frame(now).is_some();
        *cache = Some(RenderedChart {
            width,
            height,
            state: state.clone(),
            animating,
            rows,
        });
    }
    cache.as_ref().expect("刚刚渲染")
}

/// 画布编码成 ANSI 行：同样式连续格合成一段；没有背景的格用预览背景，和正文一致。
pub(super) fn raster_rows(raster: &termchart::Raster, background: (u8, u8, u8)) -> Vec<Arc<str>> {
    let background = termframe::Rgb(background.0, background.1, background.2);
    let convert = |style: termchart::raster::Style| {
        let to = |color: Option<termchart::color::Rgb>| {
            color.map(|color| termframe::Rgb(color.0, color.1, color.2))
        };
        termframe::Style {
            fg: to(style.fg),
            bg: to(style.bg).or(Some(background)),
            attrs: style.attrs,
        }
    };
    let mut rows = Vec::with_capacity(usize::from(raster.height()));
    let mut run = String::new();
    for y in 0..raster.height() {
        let mut out = String::new();
        let mut current: Option<termchart::raster::Style> = None;
        run.clear();
        for x in 0..raster.width() {
            let cell = raster.cell(x, y);
            if cell.ch == termchart::raster::CONTINUATION {
                continue;
            }
            let style = cell.style();
            if current != Some(style) {
                if let Some(previous) = current {
                    convert(previous).paint_into(&run, &mut out);
                }
                run.clear();
                current = Some(style);
            }
            run.push(cell.ch);
        }
        if let Some(previous) = current {
            convert(previous).paint_into(&run, &mut out);
        }
        rows.push(Arc::from(out));
    }
    rows
}

/// 错误框边框色与文字色。
const ERROR_BORDER: (u8, u8, u8) = (185, 80, 80);
const ERROR_TEXT: (u8, u8, u8) = (252, 165, 165);

/// spec 错误画成内联错误框：上边框写明是哪个块（`file=` 的文件名或内联 spec），框内是折行的错误原因。
///
/// 示例：`chart file=charts/a.json`、`charts/a.json: file not found`、宽 40 ->
/// `╭ chart error · charts/a.json ──…╮`、`│ ✗ charts/a.json: file not found │`、`╰──…╯`。
fn error_box(info: &str, message: &str, width: u16) -> Vec<(String, (u8, u8, u8))> {
    let title = match chart_block::fence_file(info) {
        Some(file) => format!(" chart error · {file} "),
        None => " chart spec error ".to_string(),
    };
    titled_error_box(&title, message, width)
}

/// 内联错误框（chart 与 mermaid 块共用）：标题写明是哪个块，正文按宽度折行（保留换行）。
pub(super) fn titled_error_box(
    title: &str,
    message: &str,
    width: u16,
) -> Vec<(String, (u8, u8, u8))> {
    let width = usize::from(width.max(8));
    let inner = width - 4;
    let title = clip_text(title, (width - 3) as u16);
    let fill = width.saturating_sub(2 + display_width(&title));
    let mut rows = vec![(format!("╭{title}{}╮", "─".repeat(fill)), ERROR_BORDER)];
    let message = format!("✗ {message}");
    for line in message
        .split('\n')
        .flat_map(|part| termframe::markdown::wrap_display_text(part, inner as u16))
    {
        let pad = inner.saturating_sub(display_width(&line));
        rows.push((format!("│ {line}{} │", " ".repeat(pad)), ERROR_TEXT));
    }
    rows.push((format!("╰{}╯", "─".repeat(width - 2)), ERROR_BORDER));
    rows
}

#[cfg(test)]
#[path = "chart_test.rs"]
mod tests;

#[cfg(test)]
#[path = "layout_test.rs"]
mod layout_tests;
