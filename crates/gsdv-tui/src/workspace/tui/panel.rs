//! TUI Live Panel：right / bottom 分屏（可拖动分隔条）、modal 弹窗、多面板标签与块渲染。
//!
//! 只读 app 的 [`WorkspacePanels`]；用户操作以 `AppEvent::Workspace(WorkspaceEvent::Panel(Ui(..)))` 回到 app。
//! 图表在后台构建（`TuiChartBuilt`，key 以 [`PANEL_CHART_PREFIX`] 开头），流式数据在
//! batch_end 里 `push_rows`，渲染按尺寸 + 数据版本缓存。

use super::*;
use crate::workspace::panel::canvas::{
    CanvasMetrics, LayoutViewports, PanelViewport, PanelViewports,
};
use crate::workspace::panel::host::{PanelAppEvent, PanelUiCommand};
use crate::workspace::panel::model::{
    BlockBuffer, Panel, PanelBlock, StateTone, state_tone, status_label,
};
use crate::workspace::panel::protocol::{BlockKind, PanelLayout, StepState, Tone};
use crate::workspace::panel::sync::{
    DEFAULT_CHART_WINDOW, PanelChartInput, adopt_or_new, block_key, chart_row, hash_value,
    markdown_text, walk_blocks,
};
use std::collections::HashMap;
use std::sync::Arc;

/// 面板图表构建请求的 workbench key 前缀。
pub(super) const PANEL_CHART_PREFIX: &str = "panel\u{1f}";
/// 默认面板占比。
const DEFAULT_SPLIT: f32 = 0.42;
/// Columns and rows a docked panel leaves to the view beside or above it: one usable agent.
pub(super) const REST_MIN: (u16, u16) = (nmk_edge::CENTER_MIN, 8);
/// Columns and rows of the smallest docked panel.
const PANEL_MIN: (u16, u16) = (24, 6);
/// auto 布局：宽于此值放右侧。
const AUTO_RIGHT_MIN_WIDTH: u16 = 110;
/// 块之间的空行。
const BLOCK_GAP: u16 = 1;
/// row 子块之间的空列。
const COLUMN_GAP: u16 = 2;
/// 画布度量：8 spec px = 1 列（与 ```chart 的 `width` 换算相同）；块最少 1 列。
const CANVAS: CanvasMetrics = CanvasMetrics {
    units_per_px: 1.0 / crate::workspace::panel::canvas::PX_PER_COLUMN as f32,
    gap: COLUMN_GAP as f32,
    min_flex: 1.0,
};
/// 鼠标横向滚动一格移动的列数。
const SCROLL_X_STEP: i32 = 8;
/// 未声明高度的图表行数。
const DEFAULT_CHART_ROWS: u16 = 12;
/// 不定进度条每步的毫秒数（运行中且可见时按它唤醒）。
const INDETERMINATE_STEP_MS: usize = 120;

/// 不定进度条的时钟：相对进程内固定起点（`now.elapsed()` 恒为 0，进度条不会动）。
fn progress_clock(now: Instant) -> Duration {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    now.saturating_duration_since(*EPOCH.get_or_init(Instant::now))
}

/// 面板里有不定进度条（需要按步唤醒）。
fn has_indeterminate_progress(blocks: &[PanelBlock]) -> bool {
    blocks.iter().any(|block| {
        matches!(&block.kind, BlockKind::Progress(progress) if progress.fraction().is_none())
            || has_indeterminate_progress(&block.children)
    })
}

const ACCENT: (u8, u8, u8) = (37, 99, 235);
const GOOD: (u8, u8, u8) = (34, 197, 94);
const BAD: (u8, u8, u8) = (248, 113, 113);
const WARN: (u8, u8, u8) = (251, 191, 36);
const TAB_BG: (u8, u8, u8) = (30, 41, 59);

/// 实际摆放方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PlacementKind {
    Right,
    Bottom,
    Modal,
}

/// 面板摆放：面板矩形、分隔条、留给 Agent pane 的剩余区域。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PanelPlacement {
    pub kind: PlacementKind,
    pub rect: TuiRect,
    pub splitter: Option<TuiRect>,
    /// 分屏后 pane 可用区域（modal 时等于 `area`）。
    pub rest: TuiRect,
    /// 分屏前的区域（拖动换算比例用）。
    pub area: TuiRect,
    /// A frame around it (a modal); a full-screen figure has none.
    pub border: bool,
}

/// auto 按宽度落到 right / bottom。
pub(super) fn resolve_kind(layout: PanelLayout, area: TuiRect) -> PlacementKind {
    match layout {
        PanelLayout::Right => PlacementKind::Right,
        PanelLayout::Bottom => PlacementKind::Bottom,
        PanelLayout::Modal => PlacementKind::Modal,
        PanelLayout::Auto if area.width >= AUTO_RIGHT_MIN_WIDTH => PlacementKind::Right,
        PanelLayout::Auto => PlacementKind::Bottom,
    }
}

/// Resolve a split request against the terminal size; `rest` is what the view beside the panel
/// keeps ([`TuiState::panel_rest_min`]). Example: too narrow for both side by side -> below; too
/// short for that too -> a modal.
fn placement_kind(layout: PanelLayout, area: TuiRect, rest: (u16, u16)) -> PlacementKind {
    let kind = resolve_kind(layout, area);
    let kind = if kind == PlacementKind::Right && area.width < rest.0 + 1 + PANEL_MIN.0 {
        PlacementKind::Bottom
    } else {
        kind
    };
    if kind == PlacementKind::Bottom && area.height < rest.1 + 1 + PANEL_MIN.1 {
        PlacementKind::Modal
    } else {
        kind
    }
}

/// 计算面板摆放。`area` 是 Agent 视图主体，`screen` 是整个终端（modal 居中用）。
pub(super) fn placement(
    panel: &Panel,
    area: TuiRect,
    screen: (u16, u16),
    rest: (u16, u16),
) -> PanelPlacement {
    if panel.full {
        return PanelPlacement {
            kind: PlacementKind::Modal,
            rect: TuiRect::new(0, 0, screen.0, screen.1),
            splitter: None,
            rest: area,
            area,
            border: false,
        };
    }
    placement_for(panel.layout(), panel.user_split, area, screen, rest)
}

/// 按 layout 与分栏比例计算摆放（面板可以还不存在：回执视口用）。
///
/// The view beside the panel keeps `rest` columns or rows whatever share the user dragged to; the
/// share itself is left as it is. 示例：`Right`、无比例、200 列 -> 宽 84 列的右侧面板；0.85、rest 61 列 ->
/// 宽 138 列。
fn placement_for(
    layout: PanelLayout,
    user_split: Option<f32>,
    area: TuiRect,
    screen: (u16, u16),
    rest: (u16, u16),
) -> PanelPlacement {
    let kind = placement_kind(layout, area, rest);
    let fraction = user_split.unwrap_or(DEFAULT_SPLIT);
    match kind {
        PlacementKind::Right => {
            let width = ((f32::from(area.width) * fraction).round() as u16)
                .clamp(PANEL_MIN.0, area.width - 1 - rest.0);
            let rest_width = area.width - width - 1;
            PanelPlacement {
                kind,
                rect: TuiRect::new(area.x + rest_width + 1, area.y, width, area.height),
                splitter: Some(TuiRect::new(area.x + rest_width, area.y, 1, area.height)),
                rest: TuiRect::new(area.x, area.y, rest_width, area.height),
                area,
                border: true,
            }
        }
        PlacementKind::Bottom => {
            let height = ((f32::from(area.height) * fraction).round() as u16)
                .clamp(PANEL_MIN.1, area.height - 1 - rest.1);
            let rest_height = area.height - height - 1;
            PanelPlacement {
                kind,
                rect: TuiRect::new(area.x, area.y + rest_height + 1, area.width, height),
                splitter: Some(TuiRect::new(area.x, area.y + rest_height, area.width, 1)),
                rest: TuiRect::new(area.x, area.y, area.width, rest_height),
                area,
                border: true,
            }
        }
        PlacementKind::Modal => {
            let width = (screen.0.saturating_mul(4) / 5).clamp(20.min(screen.0), 120);
            let height = (screen.1.saturating_mul(4) / 5).max(6.min(screen.1));
            PanelPlacement {
                kind,
                rect: TuiRect::new(
                    (screen.0 - width) / 2,
                    (screen.1 - height) / 2,
                    width,
                    height,
                ),
                splitter: None,
                rest: area,
                area,
                border: true,
            }
        }
    }
}

/// 分屏后留给 pane 的区域：没有可见面板或面板是 modal 时不变。
pub(super) fn split_area(
    panels: Option<&crate::workspace::panel::model::WorkspacePanels>,
    area: TuiRect,
    screen: (u16, u16),
    rest: (u16, u16),
) -> TuiRect {
    panels
        .and_then(|panels| panels.visible())
        .map_or(area, |panel| placement(panel, area, screen, rest).rest)
}

/// 面板上的鼠标目标。
#[derive(Debug, Clone, PartialEq)]
pub(super) enum PanelHit {
    Tab(String),
    Close(String),
    Layout(String),
    Splitter,
    /// 正文边缘的横向指示列：-1 = 左侧 `‹`，1 = 右侧 `›`；点击向该方向翻一屏。
    PageX(i32),
    /// A button or reference of the document shown, e.g. EditDocument("shop#p1/t1").
    Command(PanelUiCommand),
}

/// 下一个布局：right -> bottom -> modal -> right。
pub(super) fn next_layout(kind: PlacementKind) -> PanelLayout {
    match kind {
        PlacementKind::Right => PanelLayout::Bottom,
        PlacementKind::Bottom => PanelLayout::Modal,
        PlacementKind::Modal => PanelLayout::Right,
    }
}

/// 图表渲染缓存：(宽, 高, 数据版本, 是否动画中, ANSI 行)。
type RenderedPanelChart = (u16, u16, u64, bool, Vec<Arc<str>>);

/// 流式图表块的 TUI 状态。
struct PanelChart {
    spec_hash: u64,
    generation: u64,
    seen_total: u64,
    requested: Option<(u64, u64)>,
    chart: Option<Box<termchart::Chart>>,
    error: Option<String>,
    window: usize,
    /// 数据版本：push / 重建时递增，渲染缓存按它失效。
    version: u64,
    cache: Option<RenderedPanelChart>,
    state: termchart::ChartState,
    alive: bool,
    /// 上一帧画过（只为画出的图表块安排动画出帧）。
    visible: bool,
}

/// md 块的 TUI 状态。
#[derive(Default)]
struct PanelMarkdown {
    cache: termframe::markdown::MarkdownCache,
    charts: ChartBlocks,
    alive: bool,
}

/// 面板拖动。
#[derive(Debug, Clone)]
struct PanelDrag {
    id: String,
    kind: PlacementKind,
    area: TuiRect,
}

/// TUI 面板视图状态（滚动、图表、命中区）。
#[derive(Default)]
pub(super) struct PanelView {
    /// 上次同步的 (workspace, rev)：没变时 `sync` 只处理计时（不遍历块、不克隆文本）。
    seen: Option<(String, u64)>,
    scroll: HashMap<String, usize>,
    /// 横向滚动列数（画布宽于视口时）。
    scroll_x: HashMap<String, usize>,
    /// 每个面板已应用的 `scroll` 请求序号（`Panel::scroll_to`）：序号变了才滚一次，之后归用户滚动。
    scrolled_to: HashMap<String, u64>,
    charts: HashMap<String, PanelChart>,
    markdown: HashMap<String, PanelMarkdown>,
    pub hits: Vec<(TuiRect, PanelHit)>,
    drag: Option<PanelDrag>,
    /// 上一帧的摆放与前台面板 id。
    pub drawn: Option<(PanelPlacement, String)>,
    /// 上一帧内容总行数与可视行数（滚动夹取）。
    content_rows: usize,
    view_rows: usize,
    /// 上一帧画布总列数与可视列数（横向滚动夹取）。
    content_cols: usize,
    view_cols: usize,
    /// 画布宽于视口时的离屏行缓冲（复用内存）。
    scratch: Vec<RenderLine>,
    last_tick: Option<Instant>,
    /// md 块里 mermaid 图待派发的后台构建：(workbench key, 请求, `file=` 起点；面板没有，恒为 `None`)。
    diagram_requests: Vec<(
        String,
        super::diagram::DiagramRequest,
        Option<termchart::source::Origin>,
    )>,
    /// 获得焦点的 md 块图（与预览共用 `ChartPointer` 的焦点；绘制前从它复制，用来画焦点提示）。
    pub focused_chart: Option<(String, u64)>,
    /// The panel shown is one figure over the whole screen.
    pub full: bool,
    /// 指针所在的 md 块图（绘制前从 `ChartPointer` 复制，图块据此画键盘模式徽标）。
    pub hovered_chart: Option<(String, u64)>,
}

/// md 块里 ```chart 的后台构建请求：(workbench key, 请求)。
pub(super) type ChartRequest = (String, super::chart::ChartRequest);
/// 面板图表块的后台构建请求：(workbench key, generation, 输入)。
pub(super) type PanelChartRequest = (String, u64, PanelChartInput);

/// 块的视图状态 key：与 GUI 相同的树路径 key（有 id 用 id，没有 id 用位置）。
fn panel_block_key(workspace: &str, panel: &str, block: &PanelBlock, path: &str) -> String {
    block_key(
        &format!("{PANEL_CHART_PREFIX}{workspace}"),
        panel,
        block,
        path,
    )
}

/// 本帧块地址 -> 树路径 key（绘制递归不带路径；地址只在同一帧内用来查表）。
fn panel_block_keys(workspace: &str, panel: &Panel) -> HashMap<*const PanelBlock, String> {
    walk_blocks(&panel.blocks)
        .into_iter()
        .map(|(path, block)| {
            (
                block as *const PanelBlock,
                panel_block_key(workspace, &panel.id, block, &path),
            )
        })
        .collect()
}

/// Where files named by the figures of `panel` are looked up: from the document it shows. Example: a
/// document of /w/app -> that file, workspace /w; an agent's panel -> None.
fn origin_of(panel: &Panel, workspace: &str) -> Option<termchart::source::Origin> {
    let document = panel.document.as_ref()?;
    Some(termchart::source::Origin {
        file: document.path.clone(),
        workspace: Some(PathBuf::from(workspace)),
    })
}

impl PanelView {
    /// 面板模型变化 / 时钟跳秒 / 流式数据：返回是否需要重绘，并收集图表构建请求。
    pub(super) fn sync(
        &mut self,
        rev: u64,
        workspace: &str,
        panel: Option<&Panel>,
        now: Instant,
        requests: &mut Vec<ChartRequest>,
        builds: &mut Vec<PanelChartRequest>,
    ) -> bool {
        // 运行中的面板每秒刷新时长（与内容同步分开：版本没变也要走表）。
        let mut dirty = false;
        if let Some(panel) = panel
            && !panel.finished()
            && self
                .last_tick
                .is_none_or(|tick| now.duration_since(tick) >= Duration::from_secs(1))
        {
            self.last_tick = Some(now);
            dirty = true;
        }
        if self
            .seen
            .as_ref()
            .is_some_and(|(seen_workspace, seen_rev)| {
                seen_workspace == workspace && *seen_rev == rev
            })
        {
            // Folding a graph's node lays it out again though the panel's content is the same.
            let origin = panel.and_then(|panel| origin_of(panel, workspace));
            for (key, entry) in &mut self.markdown {
                for request in entry.charts.diagrams.take_requests() {
                    let origin = origin.clone();
                    self.diagram_requests.push((key.clone(), request, origin));
                }
            }
            return dirty;
        }
        self.seen = Some((workspace.to_string(), rev));
        dirty = true;
        for chart in self.charts.values_mut() {
            chart.alive = false;
        }
        for markdown in self.markdown.values_mut() {
            markdown.alive = false;
        }
        if let Some(panel) = panel {
            for (path, block) in walk_blocks(&panel.blocks) {
                let key = panel_block_key(workspace, &panel.id, block, &path);
                match (&block.kind, &block.buffer) {
                    (BlockKind::Chart(spec), BlockBuffer::Chart(rows)) => {
                        dirty |= self.sync_chart(key, spec, rows, builds);
                    }
                    (BlockKind::Md(md), _) => {
                        let text = markdown_text(md, block);
                        let entry = self.markdown.entry(key.clone()).or_default();
                        entry.alive = true;
                        dirty |= entry.charts.sync(&text);
                        for request in entry.charts.take_build_requests() {
                            requests.push((key.clone(), request));
                        }
                        // 面板没有 Markdown 路径（它显示一份文档时有）：`file=` 报与 chart 相同的错误。
                        let origin = origin_of(panel, workspace);
                        for request in entry.charts.diagrams.take_requests() {
                            let origin = origin.clone();
                            self.diagram_requests.push((key.clone(), request, origin));
                        }
                    }
                    _ => {}
                }
            }
        }
        self.charts.retain(|_, chart| chart.alive);
        self.markdown.retain(|_, markdown| markdown.alive);
        dirty
    }

    fn sync_chart(
        &mut self,
        key: String,
        spec: &crate::workspace::panel::protocol::ChartBlock,
        rows: &crate::workspace::panel::model::ChartRows,
        builds: &mut Vec<PanelChartRequest>,
    ) -> bool {
        let spec_hash = hash_value(&spec.spec);
        let window = spec.window.unwrap_or(DEFAULT_CHART_WINDOW).max(1);
        let entry = self
            .charts
            .entry(key.clone())
            .or_insert_with(|| PanelChart {
                spec_hash,
                generation: u64::MAX,
                seen_total: 0,
                requested: None,
                chart: None,
                error: None,
                window,
                version: 0,
                cache: None,
                state: termchart::ChartState::default(),
                alive: true,
                visible: false,
            });
        entry.alive = true;
        entry.window = window;
        let spec_changed = entry.spec_hash != spec_hash;
        let generation_changed = entry.generation != rows.generation;
        let pending = !spec_changed
            && entry.requested.map(|(generation, _)| generation) == Some(rows.generation);
        if (spec_changed || generation_changed) && !pending {
            // 整体重建：spec + 当前窗口数据（共享引用），后台序列化 + prepare。
            entry.spec_hash = spec_hash;
            entry.requested = Some((rows.generation, rows.total));
            builds.push((
                key,
                rows.generation,
                PanelChartInput::new(&spec.spec, rows, Some(window)),
            ));
            return false;
        }
        if generation_changed {
            return false;
        }
        // 增量：只推新行（窗口外的旧行由 Chart 的窗口裁掉）。
        let Some(chart) = entry.chart.as_mut() else {
            return false;
        };
        if rows.total <= entry.seen_total {
            return false;
        }
        let fresh = ((rows.total - entry.seen_total) as usize).min(rows.rows.len());
        chart.push_rows(
            rows.rows
                .iter()
                .skip(rows.rows.len() - fresh)
                .map(chart_row),
        );
        entry.seen_total = rows.total;
        entry.version += 1;
        true
    }

    /// 后台图表构建完成。返回是否属于面板（无论是否仍需要）。
    pub(super) fn apply_built(
        &mut self,
        workbench: &str,
        id: u64,
        result: Result<termchart::Chart, String>,
        now: Instant,
    ) -> bool {
        if let Some(entry) = self.charts.get_mut(workbench) {
            let Some((generation, total)) = entry.requested else {
                return true;
            };
            if generation != id {
                return true;
            }
            entry.requested = None;
            entry.generation = generation;
            entry.seen_total = total;
            entry.version += 1;
            entry.cache = None;
            // 构建期间可能追加了行：下一次 sync 重新比较（版本号没变也要走一遍）。
            self.seen = None;
            match result {
                Ok(chart) => {
                    // 与 GUI 一致：已有图表时在原图表上换入（update 动画 / morph，稳定颜色延续）。
                    let current = entry.chart.as_deref_mut().filter(|_| entry.error.is_none());
                    if let Some(mut chart) = adopt_or_new(current, chart, entry.window) {
                        chart.set_animate_updates(true);
                        chart.animate_enter(now);
                        entry.chart = Some(Box::new(chart));
                    }
                    entry.error = None;
                }
                Err(error) => {
                    entry.chart = None;
                    entry.error = Some(error);
                }
            }
            return true;
        }
        if let Some(markdown) = self.markdown.get_mut(workbench) {
            markdown.charts.apply_built(id, result);
        }
        true
    }

    /// 面板 md 块里的 mermaid 图排好了。返回是否需要重绘。
    pub(super) fn apply_diagram_built(
        &mut self,
        workbench: &str,
        id: u64,
        result: super::diagram::DiagramBuild,
    ) -> bool {
        self.markdown
            .get_mut(workbench)
            .is_some_and(|markdown| markdown.charts.apply_diagram_built(id, result))
    }

    /// 面板 md 块里还有这个围栏块（焦点 / 拖动引用不悬空）。
    ///
    /// 示例：面板关掉之后 -> `false`。
    pub(super) fn has_markdown_block(&self, workbench: &str, id: u64) -> bool {
        self.markdown
            .get(workbench)
            .is_some_and(|markdown| markdown.charts.contains(id))
    }

    /// 面板 md 块的围栏块状态（焦点路由把 mermaid 浏览输入交给它）。
    ///
    /// 示例：`panel\u{1f}/ws\u{1f}p\u{1f}0` -> 这个 md 块的 `ChartBlocks`；块已消失 -> `None`。
    pub(super) fn markdown_charts_mut(&mut self, workbench: &str) -> Option<&mut ChartBlocks> {
        self.markdown
            .get_mut(workbench)
            .map(|markdown| &mut markdown.charts)
    }

    /// 面板 md 块里的 ```chart：上一帧出现在屏幕上、还没播 enter 动画的从现在开始（`batch_end` 调用）。
    pub(super) fn start_visible_enters(&mut self, now: Instant) -> bool {
        let mut started = false;
        for markdown in self.markdown.values_mut() {
            started |= markdown.charts.start_visible_enters(now);
        }
        started
    }

    /// 新一帧开始前清 md 块里图表的可见标记（绘制时重新标记）。
    pub(super) fn begin_frame(&mut self) {
        for chart in self.charts.values_mut() {
            chart.visible = false;
        }
        for markdown in self.markdown.values_mut() {
            markdown.charts.begin_frame();
        }
    }

    /// 面板里的图表停在动画中间帧（图表块或 md 块里的 ```chart）：需要再画一帧。
    ///
    /// 只安排唤醒（[`next_frame`](Self::next_frame)）不够：唤醒后没有标脏会跳过出帧，
    /// update 动画就停在第一帧，直到下一次数据变化才显示上一次的结果。
    pub(super) fn animating(&self) -> bool {
        self.charts
            .values()
            .any(|entry| entry.visible && entry.cache.as_ref().is_some_and(|cache| cache.3))
            || self
                .markdown
                .values()
                .any(|markdown| markdown.charts.animating())
    }

    /// 可见图表最早的动画帧。
    pub(super) fn next_frame(&self, now: Instant) -> Option<Instant> {
        let charts = self
            .charts
            .values()
            .filter_map(|entry| entry.chart.as_ref()?.next_frame(now));
        let markdown = self
            .markdown
            .values()
            .filter_map(|entry| entry.charts.next_frame(now));
        charts.chain(markdown).min()
    }

    /// 滚动前台面板（行数，可负）。
    pub(super) fn scroll_by(&mut self, panel: &str, delta: i32) -> bool {
        let max = self.content_rows.saturating_sub(self.view_rows);
        let scroll = self.scroll.entry(panel.to_string()).or_default();
        let next = (*scroll as i64 + i64::from(delta)).clamp(0, max as i64) as usize;
        let changed = next != *scroll;
        *scroll = next;
        changed
    }

    /// 横向滚动前台面板（列数，可负）。
    ///
    /// 适用场景：Shift+滚轮、横向滚轮、modal 里的 ← / →。示例：画布 160 列、视口 80 -> 最多滚 80。
    pub(super) fn scroll_x_by(&mut self, panel: &str, delta: i32) -> bool {
        let max = self.content_cols.saturating_sub(self.view_cols);
        let scroll = self.scroll_x.entry(panel.to_string()).or_default();
        let next = (*scroll as i64 + i64::from(delta)).clamp(0, max as i64) as usize;
        let changed = next != *scroll;
        *scroll = next;
        changed
    }

    /// 面板命中。
    pub(super) fn hit_at(&self, x: u16, y: u16) -> Option<&PanelHit> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| hit)
    }
}

/// 一行内容：样式片段或原始 ANSI。
enum PanelRow {
    Styled(Vec<(String, termframe::Style)>),
    Raw(Arc<str>),
}

fn style(fg: (u8, u8, u8), bold: bool) -> termframe::Style {
    let background = tui_markdown_palette().background;
    termframe::Style::new()
        .fg(fg)
        .bg(background)
        .attr(termframe::Style::BOLD, bold)
}

/// 绘制上下文：视口裁剪（虚拟行 -> 屏幕行）。
struct DrawCtx<'a> {
    frame: &'a mut [RenderLine],
    top: u16,
    scroll: usize,
    view_rows: usize,
    now: Instant,
    images: &'a local_image::LocalImageStore,
    hit_regions: &'a mut Vec<HitRegion>,
    /// The file of the document shown; references in it are looked up from there.
    document: Option<&'a Path>,
}

impl DrawCtx<'_> {
    /// 虚拟行在屏幕上的 y（不可见返回 None）。
    fn screen_y(&self, virtual_y: usize) -> Option<u16> {
        (virtual_y >= self.scroll && virtual_y < self.scroll + self.view_rows)
            .then(|| self.top + (virtual_y - self.scroll) as u16)
    }

    fn put_row(&mut self, x: u16, virtual_y: usize, width: u16, row: &PanelRow) {
        let Some(y) = self.screen_y(virtual_y) else {
            return;
        };
        match row {
            PanelRow::Styled(segments) => {
                let mut column = 0_u16;
                for (text, style) in segments {
                    if column >= width {
                        break;
                    }
                    let text = clip_text(text, width - column);
                    termframe::frame::styled_text(self.frame, y, x + column, &text, *style);
                    column += termframe::text::display_width(&text) as u16;
                }
            }
            PanelRow::Raw(text) => {
                if let Some(line) = self.frame.get_mut(usize::from(y)) {
                    line.push_raw_with_width(x, width, text.clone());
                }
            }
        }
    }
}

/// 按宽度裁剪 ANSI 文本：只保留 SGR，去掉其他控制序列，末尾 reset。
pub(super) fn sanitize_ansi(text: &str, width: u16, base: &str) -> String {
    let mut out = String::from(base);
    let mut used = 0_usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\u{1b}' => match chars.peek() {
                Some('[') => {
                    chars.next();
                    let mut sequence = String::new();
                    for next in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&next) {
                            if next == 'm' {
                                if sequence.is_empty() || sequence == "0" {
                                    out.push_str("\u{1b}[0m");
                                    out.push_str(base);
                                } else {
                                    out.push_str("\u{1b}[");
                                    out.push_str(&sequence);
                                    out.push('m');
                                }
                            }
                            break;
                        }
                        sequence.push(next);
                    }
                }
                Some(']') => {
                    // OSC：跳到 BEL 或 ST。
                    while let Some(next) = chars.next() {
                        if next == '\u{7}'
                            || (next == '\u{1b}' && chars.next_if_eq(&'\\').is_some())
                        {
                            break;
                        }
                    }
                }
                _ => {
                    chars.next();
                }
            },
            '\t' => {
                let spaces = (4 - used % 4).min(usize::from(width).saturating_sub(used));
                out.push_str(&" ".repeat(spaces));
                used += spaces;
            }
            ch if ch.is_control() => {}
            ch => {
                let char_width = UnicodeWidthChar::width(ch).unwrap_or(0);
                if used + char_width > usize::from(width) {
                    break;
                }
                used += char_width;
                out.push(ch);
            }
        }
        if used >= usize::from(width) {
            break;
        }
    }
    out.push_str("\u{1b}[0m");
    out
}

fn base_sgr() -> String {
    let palette = tui_markdown_palette();
    let (fr, fg, fb) = palette.body;
    let (br, bg, bb) = palette.background;
    format!("\u{1b}[38;2;{fr};{fg};{fb}m\u{1b}[48;2;{br};{bg};{bb}m")
}

fn tone_color(tone: Tone) -> (u8, u8, u8) {
    match tone {
        Tone::Good => GOOD,
        Tone::Bad => BAD,
        Tone::Neutral => tui_markdown_palette().heading,
    }
}

/// stat delta 颜色：按 tone（neutral 用弱化色），不按正负号。
fn stat_delta_color(tone: Tone, muted: (u8, u8, u8)) -> (u8, u8, u8) {
    match tone {
        Tone::Neutral => muted,
        tone => tone_color(tone),
    }
}

fn chart_rows_for(height: Option<u32>) -> u16 {
    match height {
        // 大于 40 视为像素（与 GUI 共用 spec），约 16px 一行。
        Some(height) if height > 40 => (height / 16).clamp(4, 40) as u16,
        Some(height) => (height as u16).max(3),
        None => DEFAULT_CHART_ROWS,
    }
}

/// 块高度（行）。
fn measure(
    view: &mut PanelView,
    key_of: &dyn Fn(&PanelBlock) -> String,
    block: &PanelBlock,
    width: u16,
    viewport: u16,
    images: &local_image::LocalImageStore,
) -> u16 {
    let width = block_columns(block, width);
    let full = view.full;
    match (&block.kind, &block.buffer) {
        (BlockKind::Md(md), _) => {
            let key = key_of(block);
            let text = markdown_text(md, block);
            let entry = view.markdown.entry(key.clone()).or_default();
            entry.charts.full = full;
            let mut hits = Vec::new();
            let renderer = TuiChartRenderer {
                workbench: &key,
                charts: &mut entry.charts,
                viewport_rows: viewport,
                focused: None,
                hovered: None,
                hit_regions: &mut hits,
                now: Instant::now(),
            };
            let lines = entry
                .cache
                .document(&text, width.max(1), &renderer)
                .lines
                .len();
            u16::try_from(lines).unwrap_or(u16::MAX).max(1)
        }
        (BlockKind::Chart(chart), _) => chart_rows_for(chart.height),
        (BlockKind::Progress(progress), _) => 1 + u16::from(progress.label.is_some()),
        (BlockKind::Stat(stat), _) => 1 + u16::from(stat.label.is_some()),
        (BlockKind::Log(log), BlockBuffer::Log(lines)) => {
            (lines.len().min(log.lines).min(12) as u16).max(1)
        }
        (BlockKind::Table(_), BlockBuffer::Table(rows)) => 2 + rows.len() as u16,
        (BlockKind::Steps(steps), _) => (steps.items.len() as u16).max(1),
        (BlockKind::Image(image), _) => {
            let ready = block
                .image_path
                .as_deref()
                .and_then(|path| images.ready(path))
                .is_some();
            if ready {
                image
                    .height
                    .map_or(12, |height| (height as u16).clamp(3, 40))
            } else {
                1
            }
        }
        (BlockKind::Row(_), _) => {
            let widths = child_widths(block, width);
            block
                .children
                .iter()
                .zip(widths)
                .map(|(child, (_, child_width))| {
                    measure(view, key_of, child, child_width, viewport, images)
                })
                .max()
                .unwrap_or(1)
        }
        (BlockKind::Col(_), _) => {
            let count = block.children.len() as u16;
            block
                .children
                .iter()
                .map(|child| measure(view, key_of, child, width, viewport, images))
                .sum::<u16>()
                + count.saturating_sub(1) * BLOCK_GAP
        }
        _ => 1,
    }
}

/// 块实际占用的列数：声明了 `width` 时按 8px 一列换算，否则取父级给的宽度（不窄于块的最小宽度）。
///
/// 适用场景：测量与绘制每个块。示例：`width: 640` -> 80 列；父级 30 列、表格最小 50 列 -> 50。
fn block_columns(block: &PanelBlock, available: u16) -> u16 {
    CANVAS
        .block_width(block, f32::from(available))
        .min(f32::from(u16::MAX)) as u16
}

/// row 子块的 (x 偏移, 宽度)：按 core 的规则（声明宽度原样，其余不窄于最小宽度、按 weights
/// 分多出的列），子块之间留 2 列；取整剩下的列给最后一个未声明宽度的子块。
/// 宽度之和超过 row 时向右延伸。
///
/// 适用场景：测量与绘制 row。示例：60 列、两个未声明子块 -> `[(0, 29), (31, 29)]`。
fn child_widths(block: &PanelBlock, width: u16) -> Vec<(u16, u16)> {
    let mut widths = CANVAS
        .row_widths(block, f32::from(width))
        .into_iter()
        .map(|width| width.min(f32::from(u16::MAX)) as u16)
        .collect::<Vec<_>>();
    let gaps = COLUMN_GAP.saturating_mul(widths.len().saturating_sub(1) as u16);
    let used = widths
        .iter()
        .fold(gaps, |sum, width| sum.saturating_add(*width));
    if used < width
        && let Some(last) = block
            .children
            .iter()
            .rposition(|child| child.width.is_none())
    {
        widths[last] += width - used;
    }
    let mut offset = 0_u16;
    widths
        .into_iter()
        .map(|child| {
            let at = offset;
            offset = offset.saturating_add(child).saturating_add(COLUMN_GAP);
            (at, child)
        })
        .collect()
}

/// 表格列宽压缩到 `budget` 列（水位线）：窄列（编号、状态）保持原宽，只截最宽的几列到同一上限，
/// 取整余下的列给靠前的被截列。每列至少 1 列。
///
/// 适用场景：table 块比内容窄时。示例：`[4, 40, 6, 30]`、预算 40 -> `[4, 15, 6, 15]`；预算够时原样。
fn fit_columns(widths: &[usize], budget: usize) -> Vec<usize> {
    if widths.iter().sum::<usize>() <= budget {
        return widths.to_vec();
    }
    let mut sorted = widths.to_vec();
    sorted.sort_unstable();
    // 从窄到宽放进预算：放不下的列（及更宽的）平分剩下的预算。
    let mut remaining = budget;
    let mut cap = 1;
    for (index, width) in sorted.iter().enumerate() {
        let left = sorted.len() - index;
        if width * left > remaining {
            cap = (remaining / left).max(1);
            break;
        }
        remaining -= width;
    }
    let mut spare = budget.saturating_sub(widths.iter().map(|width| (*width).min(cap)).sum());
    widths
        .iter()
        .map(|width| {
            if *width <= cap {
                return *width;
            }
            let extra = usize::from(spare > 0);
            spare -= extra;
            cap + extra
        })
        .collect()
}

/// 叶子块的行内容。
fn leaf_rows(block: &PanelBlock, width: u16, height: u16, now: Instant) -> Vec<PanelRow> {
    let palette = tui_markdown_palette();
    match (&block.kind, &block.buffer) {
        (BlockKind::Progress(progress), _) => {
            let mut rows = Vec::new();
            let fraction = progress.fraction();
            if let Some(label) = &progress.label {
                let percent = fraction.map_or(String::new(), |f| format!("{:>4.0}%", f * 100.0));
                let gap = usize::from(width)
                    .saturating_sub(termframe::text::display_width(label) + percent.len());
                rows.push(PanelRow::Styled(vec![
                    (label.clone(), style(palette.body, false)),
                    (" ".repeat(gap), style(palette.body, false)),
                    (percent, style(palette.muted, false)),
                ]));
            }
            let bar = match fraction {
                Some(fraction) => {
                    let filled = (f64::from(width) * fraction).round() as usize;
                    vec![
                        ("█".repeat(filled), style(ACCENT, false)),
                        (
                            "░".repeat(usize::from(width).saturating_sub(filled)),
                            style(TAB_BG, false),
                        ),
                    ]
                }
                None => {
                    // 不定进度：按时间移动的一段。
                    let span = usize::from((width / 5).max(3));
                    let period = usize::from(width) + span;
                    let tick = (progress_clock(now).as_millis() as usize / INDETERMINATE_STEP_MS)
                        % period.max(1);
                    let start = tick.saturating_sub(span);
                    let end = tick.min(usize::from(width));
                    vec![
                        ("░".repeat(start), style(TAB_BG, false)),
                        ("█".repeat(end - start), style(ACCENT, false)),
                        (
                            "░".repeat(usize::from(width).saturating_sub(end)),
                            style(TAB_BG, false),
                        ),
                    ]
                }
            };
            rows.push(PanelRow::Styled(bar));
            rows
        }
        (BlockKind::Stat(stat), _) => {
            let mut rows = Vec::new();
            if let Some(label) = &stat.label {
                rows.push(PanelRow::Styled(vec![(
                    label.clone(),
                    style(palette.muted, false),
                )]));
            }
            let mut value = vec![(stat.value.clone(), style(tone_color(stat.tone), true))];
            if let Some(delta) = &stat.delta {
                // 与 GUI 一致按 tone 着色（下降也可能是好事，例如延迟变低）。
                value.push((
                    format!("  {delta}"),
                    style(stat_delta_color(stat.tone, palette.muted), false),
                ));
            }
            rows.push(PanelRow::Styled(value));
            rows
        }
        (BlockKind::Log(_), BlockBuffer::Log(lines)) => {
            let base = base_sgr();
            let skip = lines.len().saturating_sub(usize::from(height));
            lines
                .iter()
                .skip(skip)
                .map(|line| PanelRow::Raw(Arc::from(sanitize_ansi(line, width, &base))))
                .collect()
        }
        (BlockKind::Table(table), BlockBuffer::Table(rows)) => {
            let columns = table
                .columns
                .len()
                .max(rows.iter().map(Vec::len).max().unwrap_or(0));
            if columns == 0 {
                return vec![PanelRow::Styled(vec![(
                    "(empty table)".into(),
                    style(palette.muted, false),
                )])];
            }
            // 列宽来自 model 缓存的内容宽度；块比内容窄（声明宽度或 `autoFit`）时从最宽的列截起。
            let mut widths = (0..columns)
                .map(|index| {
                    block
                        .measure
                        .columns
                        .get(index)
                        .map_or(1, |width| usize::from(*width))
                })
                .collect::<Vec<_>>();
            let total = widths.iter().sum::<usize>() + 2 * (columns - 1);
            if total > usize::from(width) {
                let budget = usize::from(width)
                    .saturating_sub(2 * (columns - 1))
                    .max(columns);
                widths = fit_columns(&widths, budget);
            }
            let render = |cells: &[String], cell_style: termframe::Style| {
                let mut segments = Vec::new();
                for (index, cell_width) in widths.iter().enumerate() {
                    let text = cells.get(index).map_or("", String::as_str);
                    let text = termframe::text::pad_to_width(
                        &clip_text(text, *cell_width as u16),
                        *cell_width as u16,
                    );
                    segments.push((text, cell_style));
                    if index + 1 < widths.len() {
                        segments.push(("  ".to_string(), cell_style));
                    }
                }
                PanelRow::Styled(segments)
            };
            let mut out = vec![render(&table.columns, style(palette.heading, true))];
            out.push(PanelRow::Styled(vec![(
                "─".repeat(usize::from(width)),
                style(palette.rule, false),
            )]));
            out.extend(
                rows.iter()
                    .map(|row| render(row, style(palette.body, false))),
            );
            out
        }
        (BlockKind::Steps(steps), _) => steps
            .items
            .iter()
            .map(|item| {
                let (icon, color) = match item.state {
                    StepState::Todo => ("○", palette.muted),
                    StepState::Doing => ("◐", ACCENT),
                    StepState::Done => ("✓", GOOD),
                    StepState::Failed => ("✗", BAD),
                    StepState::Skipped => ("–", palette.muted),
                };
                let text_color = match item.state {
                    StepState::Done | StepState::Skipped => palette.muted,
                    _ => palette.body,
                };
                PanelRow::Styled(vec![
                    (format!("{icon} "), style(color, true)),
                    (
                        item.text.clone(),
                        style(text_color, item.state == StepState::Doing),
                    ),
                ])
            })
            .collect(),
        (BlockKind::Image(image), _) => vec![PanelRow::Styled(vec![(
            format!(
                "🖼 {}",
                image
                    .path
                    .as_ref()
                    .map_or("image".to_string(), |path| path.display().to_string())
            ),
            style(palette.muted, false),
        )])],
        _ => Vec::new(),
    }
}

/// 绘制一个块（含容器）于虚拟行 `vy`。
fn draw_block(
    view: &mut PanelView,
    ctx: &mut DrawCtx<'_>,
    key_of: &dyn Fn(&PanelBlock) -> String,
    block: &PanelBlock,
    x: u16,
    vy: usize,
    width: u16,
    height: u16,
) {
    let width = block_columns(block, width);
    let visible_start = vy.max(ctx.scroll);
    let visible_end = (vy + usize::from(height)).min(ctx.scroll + ctx.view_rows);
    if visible_start >= visible_end {
        return;
    }
    match (&block.kind, &block.buffer) {
        (BlockKind::Row(_), _) => {
            for (child, (offset, child_width)) in
                block.children.iter().zip(child_widths(block, width))
            {
                let child_height = measure(
                    view,
                    key_of,
                    child,
                    child_width,
                    ctx.view_rows as u16,
                    ctx.images,
                );
                draw_block(
                    view,
                    ctx,
                    key_of,
                    child,
                    x + offset,
                    vy,
                    child_width,
                    child_height,
                );
            }
        }
        (BlockKind::Col(_), _) => {
            let mut y = vy;
            for child in &block.children {
                let child_height =
                    measure(view, key_of, child, width, ctx.view_rows as u16, ctx.images);
                draw_block(view, ctx, key_of, child, x, y, width, child_height);
                y += usize::from(child_height + BLOCK_GAP);
            }
        }
        (BlockKind::Md(md), _) => {
            let key = key_of(block);
            let text = markdown_text(md, block);
            let focused = view
                .focused_chart
                .as_ref()
                .filter(|(focused, _)| *focused == key)
                .map(|(_, id)| *id);
            let hovered = view
                .hovered_chart
                .as_ref()
                .filter(|(hovered, _)| *hovered == key)
                .map(|(_, id)| *id);
            let full = view.full;
            let entry = view.markdown.entry(key.clone()).or_default();
            entry.charts.full = full;
            let screen_y = ctx.top + (visible_start - ctx.scroll) as u16;
            let mut scroll = visible_start - vy;
            let mut renderer = TuiChartRenderer {
                workbench: &key,
                charts: &mut entry.charts,
                viewport_rows: ctx.view_rows as u16,
                focused,
                hovered,
                hit_regions: ctx.hit_regions,
                now: ctx.now,
            };
            let links = termframe::markdown::draw_with(
                ctx.frame,
                &mut entry.cache,
                &text,
                TuiRect::new(x, screen_y, width, (visible_end - visible_start) as u16),
                &mut scroll,
                &tui_markdown_palette().to_termframe(),
                &mut renderer,
            );
            let document = ctx.document.map(Path::to_path_buf);
            ctx.hit_regions
                .extend(links.into_iter().map(|area| HitRegion {
                    rect: area.rect,
                    left: Some(HitAction::OpenReference {
                        document: document.clone(),
                        link: area.target,
                    }),
                    right: None,
                }));
        }
        (BlockKind::Chart(_), _) => {
            let key = key_of(block);
            let Some(entry) = view.charts.get_mut(&key) else {
                ctx.put_row(
                    x,
                    vy,
                    width,
                    &PanelRow::Styled(vec![(
                        "preparing chart…".into(),
                        style(tui_markdown_palette().muted, false),
                    )]),
                );
                return;
            };
            entry.visible = true;
            let rows: Vec<PanelRow> = if let Some(chart) = entry.chart.as_mut() {
                let fresh = entry
                    .cache
                    .as_ref()
                    .is_some_and(|(w, h, version, animating, _)| {
                        *w == width && *h == height && *version == entry.version && !animating
                    });
                if !fresh {
                    let raster = chart.render(width, height, &entry.state, ctx.now);
                    let rows = raster_rows(raster, tui_markdown_palette().background);
                    let animating = chart.next_frame(ctx.now).is_some();
                    entry.cache = Some((width, height, entry.version, animating, rows));
                }
                entry
                    .cache
                    .as_ref()
                    .map(|cache| {
                        cache
                            .4
                            .iter()
                            .map(|row| PanelRow::Raw(row.clone()))
                            .collect()
                    })
                    .unwrap_or_default()
            } else if let Some(error) = &entry.error {
                termframe::markdown::wrap_display_text(&format!("✗ {error}"), width.max(1))
                    .into_iter()
                    .map(|line| PanelRow::Styled(vec![(line, style(BAD, false))]))
                    .collect()
            } else {
                vec![PanelRow::Styled(vec![(
                    "preparing chart…".into(),
                    style(tui_markdown_palette().muted, false),
                )])]
            };
            for (index, row) in rows.iter().enumerate().take(usize::from(height)) {
                ctx.put_row(x, vy + index, width, row);
            }
            let top = vy.max(ctx.scroll);
            let bottom = (vy + usize::from(height)).min(ctx.scroll + ctx.view_rows);
            if top < bottom {
                let y = ctx.top + (top - ctx.scroll) as u16;
                let figure = super::figure_click::FigureRef::Chart(block.rev);
                ctx.hit_regions.push(HitRegion {
                    rect: TuiRect::new(x, y, width, (bottom - top) as u16),
                    left: Some(HitAction::StillFigure(figure)),
                    right: None,
                });
            }
        }
        (BlockKind::Image(_), _) => {
            let ready = block
                .image_path
                .as_deref()
                .and_then(|path| ctx.images.ready(path));
            match ready {
                // 图片只在顶部可见时整体绘制（半格字符不支持部分滚动）。
                Some(image) if vy >= ctx.scroll => {
                    let y = ctx.top + (vy - ctx.scroll) as u16;
                    let rows = (visible_end - visible_start) as u16;
                    draw_decoded_image(ctx.frame, TuiRect::new(x, y, width, rows), image);
                }
                Some(_) => {}
                None => {
                    for (index, row) in leaf_rows(block, width, height, ctx.now).iter().enumerate()
                    {
                        ctx.put_row(x, vy + index, width, row);
                    }
                }
            }
        }
        _ => {
            for (index, row) in leaf_rows(block, width, height, ctx.now).iter().enumerate() {
                ctx.put_row(x, vy + index, width, row);
            }
        }
    }
}

/// 状态点颜色：core 的语义色映射到终端色。
///
/// 示例：Interrupted -> `WARN`；无状态的 Static -> `muted`（Markdown 调色板的弱化色）。
fn state_color(panel: &Panel, muted: (u8, u8, u8)) -> (u8, u8, u8) {
    match state_tone(panel) {
        StateTone::Primary => ACCENT,
        StateTone::Success => GOOD,
        StateTone::Warning => WARN,
        StateTone::Danger => BAD,
        StateTone::Muted => muted,
    }
}

/// 绘制前台面板（标签栏、状态行、块；画布宽于视口时加横向边缘指示）。`hit_regions` 供 md 内图表使用。
///
/// 适用场景：每帧绘制停靠 / modal 面板。示例：画布 102 列、视口 53、滚动 0 -> 正文左 53 列 + 右缘一列 `›`。
pub(super) fn draw_panel(
    view: &mut PanelView,
    frame: &mut [RenderLine],
    panels: &crate::workspace::panel::model::WorkspacePanels,
    workspace: &str,
    place: PanelPlacement,
    hovered_splitter: bool,
    images: &local_image::LocalImageStore,
    hit_regions: &mut Vec<HitRegion>,
    now: Instant,
) {
    view.hits.clear();
    let Some(panel) = panels.visible() else {
        view.drawn = None;
        return;
    };
    view.drawn = Some((place, panel.id.clone()));
    let palette = tui_markdown_palette();
    let background = termframe::Style::new()
        .fg(palette.body)
        .bg(palette.background);
    if let Some(splitter) = place.splitter {
        let dragging = view.drag.is_some();
        let color = if dragging || hovered_splitter {
            ACCENT
        } else {
            palette.rule
        };
        let glyph = if place.kind == PlacementKind::Right {
            "│"
        } else {
            "─"
        };
        for y in splitter.y..splitter.y + splitter.height {
            for x in splitter.x..splitter.x + splitter.width {
                termframe::frame::styled_text(frame, y, x, glyph, style(color, false));
            }
        }
        view.hits.push((splitter, PanelHit::Splitter));
    }
    termframe::frame::fill(frame, place.rect, background);
    if place.kind == PlacementKind::Modal && place.border {
        termframe::frame::draw_box(
            frame,
            place.rect,
            &format!(" {} ", panel.title),
            style(ACCENT, false),
        );
    }
    let inner = panel_inner(&place);
    let Some(body) = panel_body(&place) else {
        return;
    };
    let x = body.x;
    let width = body.width;
    // 标签栏。
    let close = "[×]";
    let layout_label = match panel.full {
        true => String::new(),
        false => format!(
            "[{}]",
            match place.kind {
                PlacementKind::Right => "⇥ right",
                PlacementKind::Bottom => "⤓ bottom",
                PlacementKind::Modal => "▣ modal",
            }
        ),
    };
    let buttons_width = (termframe::text::display_width(&layout_label) + 1 + 3) as u16;
    let tabs_width = width.saturating_sub(buttons_width + 1);
    let mut column = 0_u16;
    // 标签放不下时从靠后的位置开始，保证前台面板的标签可见。
    let tabs = panels.tabs();
    // One title may take the whole line, several share it.
    let title_width = if tabs.len() == 1 {
        tabs_width.saturating_sub(4)
    } else {
        22
    };
    let tab_width = |tab: &Panel| {
        termframe::text::display_width(&clip_text(&tab.title, title_width)) as u16 + 4
    };
    let active_index = tabs.iter().position(|tab| tab.id == panel.id).unwrap_or(0);
    let mut first = 0;
    while first < active_index
        && tabs[first..=active_index]
            .iter()
            .map(tab_width)
            .sum::<u16>()
            > tabs_width
    {
        first += 1;
    }
    for tab in &tabs[first..] {
        if column >= tabs_width {
            break;
        }
        let active = tab.id == panel.id;
        let title = clip_text(&tab.title, title_width);
        let label = format!(" {title} ");
        let label_width =
            (termframe::text::display_width(&label) as u16 + 1).min(tabs_width - column);
        let bg = if active { ACCENT } else { TAB_BG };
        let fg = if active {
            (255, 255, 255)
        } else {
            palette.body
        };
        let dot_style = termframe::Style::new()
            .fg(if active {
                (255, 255, 255)
            } else {
                state_color(tab, palette.muted)
            })
            .bg(bg);
        termframe::frame::styled_text(frame, inner.y, x + column, "●", dot_style);
        let text = clip_text(&label, label_width.saturating_sub(1));
        termframe::frame::styled_text(
            frame,
            inner.y,
            x + column + 1,
            &text,
            termframe::Style::new()
                .fg(fg)
                .bg(bg)
                .attr(termframe::Style::BOLD, active),
        );
        view.hits.push((
            TuiRect::new(x + column, inner.y, label_width, 1),
            PanelHit::Tab(tab.id.clone()),
        ));
        column += label_width + 1;
    }
    let buttons_x = x + width - buttons_width;
    termframe::frame::styled_text(
        frame,
        inner.y,
        buttons_x,
        &layout_label,
        style(palette.muted, false),
    );
    let layout_width = termframe::text::display_width(&layout_label) as u16;
    view.hits.push((
        TuiRect::new(buttons_x, inner.y, layout_width, 1),
        PanelHit::Layout(panel.id.clone()),
    ));
    let close_x = buttons_x + layout_width + 1;
    termframe::frame::styled_text(frame, inner.y, close_x, close, style(BAD, false));
    view.hits.push((
        TuiRect::new(close_x, inner.y, 3, 1),
        PanelHit::Close(panel.id.clone()),
    ));
    // 状态行。
    let status = status_label(panel, now);
    let mut status_segments = vec![(status, style(state_color(panel, palette.muted), false))];
    if panel.invalid_updates > 0 {
        let error = panel.last_error.as_deref().unwrap_or("");
        status_segments.push((
            format!(
                "  ⚠ {} invalid update{}: {error}",
                panel.invalid_updates,
                if panel.invalid_updates == 1 { "" } else { "s" }
            ),
            style(WARN, false),
        ));
    }
    // Buttons of a document stand where another panel has its state.
    if let Some(document) = &panel.document {
        let mut at = x;
        for (label, command) in &document.buttons {
            let label = format!("[{label}]");
            let taken = termframe::text::display_width(&label) as u16;
            if at + taken > x + width {
                break;
            }
            let button = TuiRect::new(at, inner.y + 1, taken, 1);
            view.hits.push((button, PanelHit::Command(command.clone())));
            status_segments.push((label, style(palette.heading, false)));
            status_segments.push((" ".into(), style(palette.muted, false)));
            at += taken + 1;
        }
    }
    let header_row = PanelRow::Styled(status_segments);
    // 正文：双向延伸的画布。纵向按行滚动；块的最小宽度（或声明宽度）超出视口时画布向右延伸，横向滚动查看。
    let body_top = body.y;
    let view_rows = usize::from(body.height);
    let scroll = view.scroll.get(&panel.id).copied().unwrap_or(0);
    let keys = panel_block_keys(workspace, panel);
    let key_of = |block: &PanelBlock| -> String {
        keys.get(&(block as *const PanelBlock))
            .cloned()
            .unwrap_or_default()
    };
    let heights = panel
        .blocks
        .iter()
        .map(|block| measure(view, &key_of, block, width, view_rows as u16, images))
        .collect::<Vec<_>>();
    let mut heights = heights;
    let total = heights.iter().map(|h| usize::from(*h)).sum::<usize>()
        + usize::from(BLOCK_GAP) * heights.len().saturating_sub(1);
    // 最后一个 log 块填满剩余空间。
    if total < view_rows
        && let Some(last) = panel.blocks.last()
        && let (BlockKind::Log(log), BlockBuffer::Log(lines)) = (&last.kind, &last.buffer)
    {
        let extra = (view_rows - total) as u16;
        let wanted = lines.len().min(log.lines) as u16;
        if let Some(height) = heights.last_mut() {
            *height = (*height + extra).min(wanted.max(*height));
        }
    }
    let content_rows = heights.iter().map(|h| usize::from(*h)).sum::<usize>()
        + usize::from(BLOCK_GAP) * heights.len().saturating_sub(1);
    let content_cols = CANVAS
        .canvas_width(&panel.blocks, f32::from(width))
        .min(f32::from(u16::MAX)) as usize;
    view.content_rows = content_rows;
    view.view_rows = view_rows;
    view.content_cols = content_cols;
    view.view_cols = usize::from(width);
    // 新的 `scroll` 请求：把它点名的顶层块滚到视口顶端，只应用一次。
    let mut scroll = scroll;
    if let Some((seq, target)) = &panel.scroll_to
        && view.scrolled_to.get(&panel.id) != Some(seq)
    {
        let mut vy = 0_usize;
        for (block, height) in panel.blocks.iter().zip(&heights) {
            if block.id.as_deref() == Some(target.as_str()) {
                scroll = vy;
                break;
            }
            vy += usize::from(*height + BLOCK_GAP);
        }
        view.scrolled_to.insert(panel.id.clone(), *seq);
        view.scroll.insert(
            panel.id.clone(),
            scroll.min(content_rows.saturating_sub(view_rows)),
        );
    }
    let scroll = scroll.min(content_rows.saturating_sub(view_rows));
    let scroll_x = view
        .scroll_x
        .get(&panel.id)
        .copied()
        .unwrap_or(0)
        .min(content_cols.saturating_sub(usize::from(width))) as u16;
    let document = panel.document.as_ref().map(|one| one.path.as_path());
    // 状态行不滚动。
    DrawCtx {
        frame: &mut *frame,
        top: inner.y + 1,
        scroll: 0,
        view_rows: 1,
        now,
        images,
        hit_regions: &mut *hit_regions,
        document,
    }
    .put_row(x, 0, width, &header_row);
    // A small figure on its own stands in the middle of the screen.
    let middle = match panel.full {
        true => view_rows.saturating_sub(content_rows) / 2,
        false => 0,
    };
    let empty = PanelRow::Styled(vec![(
        "(no blocks yet)".into(),
        style(palette.muted, false),
    )]);
    if content_cols <= usize::from(width) {
        // 画布不比视口宽：直接画到屏幕。
        let mut ctx = DrawCtx {
            frame: &mut *frame,
            top: body_top,
            scroll,
            view_rows,
            now,
            images,
            hit_regions: &mut *hit_regions,
            document,
        };
        if panel.blocks.is_empty() {
            ctx.put_row(x, 0, width, &empty);
        }
        let mut vy = middle;
        for (block, height) in panel.blocks.iter().zip(heights) {
            draw_block(view, &mut ctx, &key_of, block, x, vy, width, height);
            vy += usize::from(height + BLOCK_GAP);
        }
    } else {
        // 画布更宽：先画到离屏行（画布坐标，x 从 0 起），再把可见列贴到屏幕。
        let mut scratch = std::mem::take(&mut view.scratch);
        scratch.iter_mut().for_each(RenderLine::clear);
        scratch.resize_with(frame.len(), RenderLine::default);
        let mut hits = Vec::new();
        let mut ctx = DrawCtx {
            frame: &mut scratch,
            top: body_top,
            scroll,
            view_rows,
            now,
            images,
            hit_regions: &mut hits,
            document,
        };
        let mut vy = middle;
        for (block, height) in panel.blocks.iter().zip(heights) {
            draw_block(view, &mut ctx, &key_of, block, 0, vy, width, height);
            vy += usize::from(height + BLOCK_GAP);
        }
        for y in body_top..body_top + body.height {
            if let (Some(source), Some(target)) =
                (scratch.get(usize::from(y)), frame.get_mut(usize::from(y)))
            {
                source.blit_columns(scroll_x, width, target, x);
            }
        }
        hit_regions.extend(
            hits.into_iter()
                .filter_map(|hit| shift_hit(hit, scroll_x, x, width)),
        );
        view.scratch = scratch;
        draw_edge_indicators(view, frame, body, usize::from(scroll_x), content_cols);
    }
    let mut indicators = Vec::new();
    if content_rows > view_rows {
        indicators.push(format!(
            "{}/{}",
            scroll + view_rows.min(content_rows),
            content_rows
        ));
    }
    if content_cols > usize::from(width) {
        indicators.push(format!(
            "↔ {}-{}/{}",
            usize::from(scroll_x) + 1,
            usize::from(scroll_x) + usize::from(width),
            content_cols
        ));
    }
    if !indicators.is_empty() {
        // 滚动指示。
        let indicator = format!(" {} ", indicators.join(" · "));
        let ix = inner.x + inner.width - termframe::text::display_width(&indicator) as u16;
        termframe::frame::styled_text(
            frame,
            inner.y + inner.height - 1,
            ix,
            &indicator,
            style(palette.muted, false),
        );
    }
}

/// 横向边缘指示：画布左侧还有内容时正文最左列整列画 `‹`，右侧还有时最右列整列画 `›`（覆盖内容，不改排版），
/// 并登记点击区（向该方向翻一屏）。只读本帧的横向滚动与画布宽度，不另存状态。
///
/// 适用场景：画布宽于视口、贴完可见列之后。示例：画布 102 列、视口 53：滚动 0 -> 只有右侧 `›`；
/// 滚动 49（到底）-> 只有左侧 `‹`；滚动 8 -> 两侧都有。
fn draw_edge_indicators(
    view: &mut PanelView,
    frame: &mut [RenderLine],
    body: TuiRect,
    scroll_x: usize,
    content_cols: usize,
) {
    if body.width < 2 || body.height == 0 {
        return;
    }
    let muted = style(tui_markdown_palette().muted, false);
    let edges = [
        (scroll_x > 0, body.x, "‹", -1),
        (
            scroll_x + usize::from(body.width) < content_cols,
            body.x + body.width - 1,
            "›",
            1,
        ),
    ];
    for (more, column, glyph, direction) in edges {
        if !more {
            continue;
        }
        for y in body.y..body.y + body.height {
            termframe::frame::styled_text(frame, y, column, glyph, muted);
        }
        view.hits.push((
            TuiRect::new(column, body.y, 1, body.height),
            PanelHit::PageX(direction),
        ));
    }
}

/// 面板内框：modal 去掉边框。
///
/// 适用场景：绘制标签栏与计算正文。示例：modal 100x30 -> 98x28。
fn panel_inner(place: &PanelPlacement) -> TuiRect {
    if place.kind != PlacementKind::Modal || !place.border {
        return place.rect;
    }
    TuiRect::new(
        place.rect.x + 1,
        place.rect.y + 1,
        place.rect.width.saturating_sub(2),
        place.rect.height.saturating_sub(2),
    )
}

/// 正文区域（标签栏与状态行之下、左右各留 1 列）；面板太小时为 `None`。
///
/// 适用场景：绘制正文与回执视口。示例：右侧 60x40 -> 58x38。
fn panel_body(place: &PanelPlacement) -> Option<TuiRect> {
    let inner = panel_inner(place);
    (inner.width >= 8 && inner.height >= 3).then(|| {
        TuiRect::new(
            inner.x + 1,
            inner.y + 2,
            inner.width.saturating_sub(2),
            inner.height - 2,
        )
    })
}

/// 离屏画布上的命中区换到屏幕：按横向滚动平移并裁到可见列，图表区记下左侧被裁掉的列。
///
/// 适用场景：画布宽于视口时贴图后。示例：画布第 90..100 列、滚动 80、视口从 x=10 起 -> 屏幕 20..30。
fn shift_hit(mut hit: HitRegion, scroll_x: u16, view_x: u16, view_width: u16) -> Option<HitRegion> {
    let visible = |from: u16, width: u16| {
        let lo = from.max(scroll_x);
        let hi = from
            .saturating_add(width)
            .min(scroll_x.saturating_add(view_width));
        (lo < hi).then_some((lo, hi))
    };
    let (lo, hi) = visible(hit.rect.x, hit.rect.width)?;
    hit.rect.x = view_x + (lo - scroll_x);
    hit.rect.width = hi - lo;
    for action in [&mut hit.left, &mut hit.right].into_iter().flatten() {
        if let HitAction::ChartArea(region) = action {
            let (lo, hi) = visible(region.x, region.width).unwrap_or((scroll_x, scroll_x));
            region.skip_x += lo.saturating_sub(region.x);
            region.x = view_x + (lo - scroll_x);
            region.width = hi - lo;
        }
    }
    Some(hit)
}

/// 面板键盘：modal 可见时接管键盘；否则只处理 F3 / F4 / F6。
pub(super) enum PanelKey {
    Ui(PanelUiCommand),
    Scroll(i32),
    /// 横向滚动（列，正数向右）。
    ScrollX(i32),
    /// 被面板吞掉但不产生动作。
    Consumed,
}

pub(super) fn panel_key(
    key: &KeyEvent,
    active: Option<&Panel>,
    kind: Option<PlacementKind>,
    view_rows: usize,
) -> Option<PanelKey> {
    let panel = active?;
    let modal = !panel.hidden && kind == Some(PlacementKind::Modal);
    let page = view_rows.max(2) as i32 - 1;
    match key.code {
        KeyCode::F(3) => Some(PanelKey::Ui(if panel.hidden {
            PanelUiCommand::Show
        } else {
            PanelUiCommand::Hide(panel.id.clone())
        })),
        KeyCode::F(4) => Some(PanelKey::Ui(PanelUiCommand::SetLayout {
            id: panel.id.clone(),
            layout: next_layout(kind.unwrap_or(PlacementKind::Right)),
        })),
        KeyCode::F(6) => Some(PanelKey::Ui(PanelUiCommand::Cycle { forward: true })),
        _ if !modal => None,
        KeyCode::Esc => Some(PanelKey::Ui(PanelUiCommand::Hide(panel.id.clone()))),
        KeyCode::Tab => Some(PanelKey::Ui(PanelUiCommand::Cycle { forward: true })),
        KeyCode::BackTab => Some(PanelKey::Ui(PanelUiCommand::Cycle { forward: false })),
        KeyCode::Char('x') => Some(PanelKey::Ui(PanelUiCommand::Close(panel.id.clone()))),
        KeyCode::Char('l') => Some(PanelKey::Ui(PanelUiCommand::SetLayout {
            id: panel.id.clone(),
            layout: next_layout(PlacementKind::Modal),
        })),
        KeyCode::Left => Some(PanelKey::ScrollX(-SCROLL_X_STEP)),
        KeyCode::Right => Some(PanelKey::ScrollX(SCROLL_X_STEP)),
        KeyCode::Up | KeyCode::Char('k') => Some(PanelKey::Scroll(-1)),
        KeyCode::Down | KeyCode::Char('j') => Some(PanelKey::Scroll(1)),
        KeyCode::PageUp => Some(PanelKey::Scroll(-page)),
        KeyCode::PageDown | KeyCode::Char(' ') => Some(PanelKey::Scroll(page)),
        KeyCode::Home => Some(PanelKey::Scroll(i32::MIN / 2)),
        KeyCode::End => Some(PanelKey::Scroll(i32::MAX / 2)),
        _ => Some(PanelKey::Consumed),
    }
}

impl PanelView {
    /// 面板鼠标：返回是否消费，以及需要投递的 UI 命令。
    ///
    /// 示例：Shift+滚轮下 -> 右移 8 列、`(true, true)`；点右缘 `›`（视口 53）-> 右移 53 列；点标签 -> `Select` 命令。
    pub(super) fn handle_mouse(
        &mut self,
        event: &MouseEvent,
        commands: &mut Vec<PanelUiCommand>,
    ) -> (bool, bool) {
        // (consumed, dirty)
        if let Some(drag) = self.drag.clone() {
            match event.kind {
                MouseEventKind::Drag(MouseButton::Left) => {
                    let area = drag.area;
                    let fraction = match drag.kind {
                        PlacementKind::Right => {
                            f32::from((area.x + area.width).saturating_sub(event.column + 1))
                                / f32::from(area.width.max(1))
                        }
                        _ => {
                            f32::from((area.y + area.height).saturating_sub(event.row + 1))
                                / f32::from(area.height.max(1))
                        }
                    };
                    commands.push(PanelUiCommand::SetSplit {
                        id: drag.id,
                        fraction,
                    });
                    return (true, true);
                }
                MouseEventKind::Up(MouseButton::Left) => {
                    self.drag = None;
                    return (true, true);
                }
                _ => {}
            }
        }
        let Some((place, id)) = self.drawn.clone() else {
            return (false, false);
        };
        let inside = place.rect.contains(event.column, event.row)
            || place
                .splitter
                .is_some_and(|s| s.contains(event.column, event.row));
        if !inside {
            return (false, false);
        }
        // 横向：横向滚轮，或 Shift+滚轮（与目录选择器相同）。
        let shift = event.modifiers.contains(KeyModifiers::SHIFT);
        match event.kind {
            MouseEventKind::ScrollLeft => return (true, self.scroll_x_by(&id, -SCROLL_X_STEP)),
            MouseEventKind::ScrollRight => return (true, self.scroll_x_by(&id, SCROLL_X_STEP)),
            MouseEventKind::ScrollUp if shift => {
                return (true, self.scroll_x_by(&id, -SCROLL_X_STEP));
            }
            MouseEventKind::ScrollDown if shift => {
                return (true, self.scroll_x_by(&id, SCROLL_X_STEP));
            }
            MouseEventKind::ScrollUp => return (true, self.scroll_by(&id, -3)),
            MouseEventKind::ScrollDown => return (true, self.scroll_by(&id, 3)),
            MouseEventKind::Down(MouseButton::Left) => {
                match self.hit_at(event.column, event.row).cloned() {
                    Some(PanelHit::Tab(tab)) => commands.push(PanelUiCommand::Select(tab)),
                    Some(PanelHit::Close(panel)) => commands.push(PanelUiCommand::Close(panel)),
                    Some(PanelHit::Command(command)) => commands.push(command),
                    Some(PanelHit::Layout(panel)) => commands.push(PanelUiCommand::SetLayout {
                        id: panel,
                        layout: next_layout(place.kind),
                    }),
                    Some(PanelHit::PageX(direction)) => {
                        // 翻一屏：步长是上一帧的可视列数（与夹取同一份度量）。
                        let page = i32::try_from(self.view_cols).unwrap_or(i32::MAX);
                        return (true, self.scroll_x_by(&id, direction.saturating_mul(page)));
                    }
                    Some(PanelHit::Splitter) => {
                        self.drag = Some(PanelDrag {
                            id,
                            kind: place.kind,
                            area: place.area,
                        });
                        return (true, true);
                    }
                    None => {}
                }
            }
            _ => {}
        }
        (true, !commands.is_empty())
    }
}

/// 把面板 UI 命令投递到唯一事件队列。
pub(super) fn queue_panel_commands(app: &WorkspaceApp, commands: Vec<PanelUiCommand>) {
    for command in commands {
        app.queue_frontend_event(AppEvent::Workspace(
            shared::WorkspaceController::live_panel_command_event(
                app.ctl.layer_id(LayerKind::LivePanel),
                command,
            ),
        ));
    }
}

impl TuiState {
    /// Agent 视图主体（侧栏右侧、状态栏上方），面板在这里分屏。
    ///
    /// The one area the view and the panel share. Example: 160 by 45 with a lone N:M:K workspace, which
    /// has no rail -> 160 by 44 from column 0.
    fn live_panel_area(&self, app: &WorkspaceApp) -> TuiRect {
        let (width, height) = self.size;
        let sidebar = self.workspace_sidebar_width(app);
        let separator = u16::from(sidebar > 0);
        TuiRect::new(
            sidebar + separator,
            0,
            width.saturating_sub(sidebar + separator),
            height.saturating_sub(1),
        )
    }

    /// What a docked panel leaves to the view: one agent; in the N:M:K view beside the list too, at
    /// its present width as far as the smallest panel allows. Example: list 40 columns, 180 for
    /// both -> (71, 8).
    fn panel_rest_min(&self, app: &WorkspaceApp) -> (u16, u16) {
        if !app.tui_nmk_active() {
            return REST_MIN;
        }
        let most = self.live_panel_area(app).width;
        let most = most.saturating_sub(1 + PANEL_MIN.0);
        let workspace = app.ctl.current_workspace();
        let dragged = workspace.and_then(|one| one.nmk_settings.place.side_width);
        (nmk_edge::view_min(most, dragged), REST_MIN.1)
    }

    /// pane 布局用的主体：右 / 下分屏时让出面板区域。
    pub(super) fn panel_split_body(&self, app: &WorkspaceApp) -> TuiRect {
        let rest = self.panel_rest_min(app);
        let body = self.live_panel_area(app);
        split_area(app.ctl.active_workspace_panels(), body, self.size, rest)
    }

    fn active_workspace_key(app: &WorkspaceApp) -> String {
        app.ctl
            .workspace
            .slots
            .get(app.ctl.active_workspace())
            .map(|slot| &slot.data)
            .map(|workspace| workspace.path.display().to_string())
            .unwrap_or_default()
    }

    /// batch_end：模型变化、流式图表、时长时钟。
    pub(super) fn sync_live_panel(&mut self, app: &mut WorkspaceApp) {
        let area = self.live_panel_area(app);
        let rest = self.panel_rest_min(app);
        let modal = |layout| placement_kind(layout, area, rest) == PlacementKind::Modal;
        app.ctl.panel_modal_fit = shared::panel_actions::PanelModalFit {
            auto: modal(PanelLayout::Auto),
            right: modal(PanelLayout::Right),
            bottom: modal(PanelLayout::Bottom),
        };
        app.ctl.sync_live_panel_overlay();
        let viewports = self.live_panel_viewports(app, area);
        if *app.ctl.panels.viewports() != viewports {
            app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Panel(
                PanelAppEvent::Viewports(viewports),
            )));
        }
        let workspace = Self::active_workspace_key(app);
        let panel = app
            .ctl
            .active_workspace_panels()
            .and_then(|panels| panels.visible());
        // Every batch, so that a figure that was closed no longer takes the keys.
        self.panel_view.full = panel.is_some_and(|panel| panel.full);
        let mut requests = Vec::new();
        let mut builds = Vec::new();
        if self.panel_view.sync(
            app.ctl.panels.rev(),
            &workspace,
            panel,
            Instant::now(),
            &mut requests,
            &mut builds,
        ) {
            self.dirty = true;
        }
        super::diagram::spawn_diagram_builds(
            app,
            std::mem::take(&mut self.panel_view.diagram_requests),
        );
        if requests.is_empty() && builds.is_empty() {
            return;
        }
        let background = {
            let (r, g, b) = tui_markdown_palette().background;
            format!("#{r:02x}{g:02x}{b:02x}")
        };
        // 图表块：与 GUI 共用的构建（稳定颜色、窗口），换入时 morph。
        for (workbench, id, input) in builds {
            let tx = app.app_event_tx.clone();
            let background = background.clone();
            gsdv_core::task::spawn_on(&app.ctl.workspace.background_runtime, async move {
                let result = gsdv_core::task::spawn_blocking(move || {
                    crate::workspace::panel::sync::build_panel_chart(&input, Some(&background))
                })
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
                let _ = tx.send(AppEvent::TuiChartBuilt(TuiChartBuilt {
                    workbench,
                    id,
                    result,
                    meta: Default::default(),
                }));
            });
        }
        let origin = app
            .ctl
            .active_workspace_panels()
            .and_then(|panels| panels.visible())
            .and_then(|panel| origin_of(panel, &workspace));
        for (workbench, request) in requests {
            let origin = origin.clone();
            let tx = app.app_event_tx.clone();
            let background = background.clone();
            let id = request.id;
            gsdv_core::task::spawn_on(&app.ctl.workspace.background_runtime, async move {
                // 面板的块没有 Markdown 文件（它显示一份文档时有）：`file=` / fetch 引用报出可读错误。
                let (result, meta) = gsdv_core::task::spawn_blocking(move || {
                    request.build(origin.as_ref(), &background)
                })
                .await
                .unwrap_or_else(|error| (Err(error.to_string()), Default::default()));
                let _ = tx.send(AppEvent::TuiChartBuilt(TuiChartBuilt {
                    meta,
                    workbench,
                    id,
                    result,
                }));
            });
        }
    }

    /// 面板正文视口（spec px：8px 一列、16px 一行），与绘制用同一套摆放计算。
    ///
    /// 适用场景：batch_end 与已报告的视口比较，变化时投递给回执。示例：右侧 60 列面板 -> 宽 464px。
    fn live_panel_viewports(&self, app: &WorkspaceApp, area: TuiRect) -> PanelViewports {
        let rest = self.panel_rest_min(app);
        let body = |layout: PanelLayout, split: Option<f32>| {
            let place = placement_for(layout, split, area, self.size, rest);
            panel_body(&place).map(|body| PanelViewport::from_cells(body.width, body.height))
        };
        let panels = app.ctl.active_workspace_panels();
        PanelViewports {
            workspace: app
                .ctl
                .workspace
                .slots
                .get(app.ctl.active_workspace())
                .map(|slot| &slot.data)
                .map(|workspace| workspace.path.clone()),
            layouts: LayoutViewports {
                auto: body(PanelLayout::Auto, None),
                right: body(PanelLayout::Right, None),
                bottom: body(PanelLayout::Bottom, None),
                modal: body(PanelLayout::Modal, None),
            },
            panels: panels
                .map(|panels| panels.panels())
                .unwrap_or_default()
                .iter()
                .filter_map(|panel| {
                    body(panel.layout(), panel.user_split).map(|size| (panel.id.clone(), size))
                })
                .collect(),
        }
    }

    /// 面板下一次需要出帧的时刻（图表动画、运行时长）。
    pub(super) fn next_live_panel_frame(&self, app: &WorkspaceApp) -> Option<Instant> {
        let now = Instant::now();
        let panel = app
            .ctl
            .active_workspace_panels()
            .and_then(|panels| panels.visible())?;
        let mut next = self.panel_view.next_frame(now);
        if !panel.finished() {
            let step = if has_indeterminate_progress(&panel.blocks) {
                Duration::from_millis(INDETERMINATE_STEP_MS as u64)
            } else {
                Duration::from_secs(1)
            };
            let tick = now + step;
            next = Some(next.map_or(tick, |at| at.min(tick)));
        }
        next
    }

    /// Paint the docked panel below the overlay stack. Example: a right-hand chart beside Agent.
    pub(super) fn draw_live_panel(&mut self, frame: &mut [RenderLine], app: &WorkspaceApp) {
        self.draw_panel_placement(frame, app, false);
    }

    /// Paint a live panel at its position in the overlay stack, e.g. below a confirmation.
    pub(super) fn draw_live_panel_modal(&mut self, frame: &mut [RenderLine], app: &WorkspaceApp) {
        self.draw_panel_placement(frame, app, true);
    }

    /// Render the matching placement pass, using the stack as modal owner.
    fn draw_panel_placement(&mut self, frame: &mut [RenderLine], app: &WorkspaceApp, modal: bool) {
        if modal != app.ctl.layer(LayerKind::LivePanel).is_some() {
            return;
        }
        let visible = app
            .ctl
            .active_workspace_panels()
            .and_then(|panels| panels.visible().map(|panel| (panels, panel)));
        let Some((panels, panel)) = visible else {
            self.panel_view.drawn = None;
            self.panel_view.hits.clear();
            return;
        };
        let rest = self.panel_rest_min(app);
        let place = placement(panel, self.live_panel_area(app), self.size, rest);
        if place.kind != PlacementKind::Modal && app.tui_page() != Page::Agents {
            self.panel_view.drawn = None;
            self.panel_view.hits.clear();
            return;
        }
        let workspace = Self::active_workspace_key(app);
        self.panel_view.focused_chart = self.markdown_workbenches.chart_pointer.focused.clone();
        self.panel_view.hovered_chart = self.markdown_workbenches.chart_pointer.hovered.clone();
        draw_panel(
            &mut self.panel_view,
            frame,
            panels,
            &workspace,
            place,
            false,
            &app.ctl.local_images,
            &mut self.hit_regions,
            Instant::now(),
        );
    }

    /// 面板键盘；返回是否消费。
    pub(super) fn handle_live_panel_key(&mut self, key: &KeyEvent, app: &WorkspaceApp) -> bool {
        self.focus_full_figure();
        // 面板里获得焦点的图（md 块的 mermaid）先拿按键：与预览同一套焦点路由，Esc 释放。
        let panel_focus = self
            .markdown_workbenches
            .chart_pointer
            .focused
            .as_ref()
            .is_some_and(|(workbench, _)| workbench.starts_with(PANEL_CHART_PREFIX));
        if self.panel_view.full && key.code == KeyCode::Esc {
            // One Esc leaves the full screen, whatever is selected in the figure.
            self.markdown_workbenches.chart_pointer.focused = None;
        } else if panel_focus && self.route_chart_key(key) {
            return true;
        }
        let active = app
            .ctl
            .active_workspace_panels()
            .and_then(|panels| panels.active());
        let rest = self.panel_rest_min(app);
        let area = self.live_panel_area(app);
        let kind = active.map(|panel| placement_kind(panel.layout(), area, rest));
        let Some(action) = panel_key(key, active, kind, self.panel_view.view_rows) else {
            return false;
        };
        match action {
            PanelKey::Ui(command) => queue_panel_commands(app, vec![command]),
            PanelKey::Scroll(delta) => {
                if let Some(panel) = active
                    && self.panel_view.scroll_by(&panel.id, delta)
                {
                    self.dirty = true;
                }
            }
            PanelKey::ScrollX(delta) => {
                if let Some(panel) = active
                    && self.panel_view.scroll_x_by(&panel.id, delta)
                {
                    self.dirty = true;
                }
            }
            PanelKey::Consumed => {}
        }
        true
    }

    /// 面板鼠标；返回是否消费。边缘指示列上的事件不交给下面的图。
    ///
    /// 适用场景：TUI 鼠标路由。示例：点右缘 `›` -> 画布右移一屏、`true`；面板外 -> `false`。
    pub(super) fn handle_live_panel_mouse(
        &mut self,
        event: &MouseEvent,
        app: &WorkspaceApp,
    ) -> bool {
        self.focus_full_figure();
        // 面板 md 块里的图：按下、拖动、焦点滚轮交给与预览相同的图表指针路由；点面板别处释放焦点。
        let inside = self
            .panel_view
            .drawn
            .as_ref()
            .is_some_and(|(place, _)| place.rect.contains(event.column, event.row));
        // 边缘指示列压在内容上：指针在它上面时事件归面板（点击翻页），不交给下面的图。
        let on_edge = matches!(
            self.panel_view.hit_at(event.column, event.row),
            Some(PanelHit::PageX(_))
        );
        let inside = inside && !on_edge;
        let panel_drag = self
            .markdown_workbenches
            .chart_pointer
            .dragging
            .as_ref()
            .is_some_and(|(region, _, _)| region.key.starts_with(PANEL_CHART_PREFIX));
        if (inside || panel_drag) && self.route_chart_mouse(event) {
            return true;
        }
        if inside && event.kind == MouseEventKind::Down(MouseButton::Left) {
            match self.hit_regions.left_at(event.column, event.row).cloned() {
                Some(HitAction::StillFigure(figure)) => {
                    self.figure_click.press(figure, event.column, event.row);
                    return true;
                }
                Some(HitAction::OpenReference { document, link }) => {
                    app.ctl.open_reference(document, &link);
                    return true;
                }
                _ => {}
            }
        }
        let mut commands = Vec::new();
        let (consumed, dirty) = self.panel_view.handle_mouse(event, &mut commands);
        if dirty {
            self.dirty = true;
        }
        queue_panel_commands(app, commands);
        consumed
    }
}

#[cfg(test)]
#[path = "panel_test.rs"]
mod tests;
