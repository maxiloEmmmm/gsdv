//! TUI Markdown 预览（与 Live Panel md 块）里的 ```` ```mermaid ```` 与 ```` ```g6 ```` 块。
//!
//! 事件流（与 ```` ```chart ```` 共用 `ChartBlocks` 的同步、绘制钩子、焦点与指针路由 `ChartPointer`）：
//! - `batch_end` 同步预览文本里的 mermaid 块（[`DiagramBlocks::sync`]），新块派发到后台：先按 chart 的
//!   引用规则读 `file=`（`termchart::source::resolve_file_block`），再解析并算好全部几档终端排版（舒展 →
//!   紧凑 → 标签折行，`diagram::term::TermDiagram`），完成后投递 `AppEvent::TuiDiagramBuilt`，drain 里只换入
//!   结果、登记读过的文件（`chart_watch`，改动后重建）。UI 线程从不解析、布局或读文件。
//! - 测量（Markdown 解析缓存）按块宽度挑第一档放得下的排版；都放不下时用正常间距的第一档（与
//!   `TermDiagram::render` 相同）。块高度是图高，最多 [`max_view_rows`]（预览可见行数的四分之三）；图比这个
//!   视口大时下面多一行浏览提示。
//! - 放得下的图直接把字符格拷进帧里（居中）。放不下时用 `termdiagram::view` 浏览：点击取得焦点（焦点、
//!   拖动、Esc 释放与图表相同），然后方向键 / `hjkl` 平移、PgUp / PgDn 翻页、Home / End、滚轮纵向 /
//!   Shift + 滚轮横向、拖动；`m` 开关小地图；时序图滚过参与者行时把它钉在视口顶部。没有焦点时滚轮照常
//!   滚动预览，图滚到头时也把滚轮交还预览。
//! - g6 块总是可交互（`termdiagram::interact`，状态机与命中索引与 GUI 共用 `vizcomp::graph`）：点击选中、
//!   再点一次（400ms 内同一格）折叠 / 展开、指针悬停高亮邻居；有焦点时 Tab / Shift+Tab 在节点间移光标、
//!   空格 / 回车选中、`c` 折叠 / 展开光标处，Esc 清空选中并释放焦点。折叠 / 展开带覆盖在后台重排
//!   （`g6::toggle_collapse` + `g6::parse_state`）。终端里不拖元素（拖动总是平移）。
//! - 解析错误画内联错误框（块内行列与改法建议）；警告不显示（`validate` / chart-check 报告）。

use super::*;
use crate::workspace::diagram::{DiagramError, DiagramLang};
use crate::workspace::markdown_diagram::is_diagram_fence;

use ::diagram::term::TermDiagram;
use std::collections::HashMap;
use std::sync::Arc;
use termchart::source::{Dep, Origin};
use termchart::{Input as ChartInput, Key as ChartKey};
use termdiagram::grid::{CONTINUATION, Grid};
use termdiagram::interact::{self as tinteract, GraphBrowse, GraphInput};
use termdiagram::view::{self as tview, Browse};
use vizcomp::graph::{Action, Behaviors, GraphKey};

/// 后台排好的图：全部几档终端排版，g6 图另带交互配置（`behaviors` / `plugins`）。
pub(in crate::workspace) struct BuiltDiagram {
    /// 终端排版。
    pub diagram: TermDiagram,
    /// g6 的交互配置（mermaid 为 `None`）。
    pub interaction: Option<g6::Interaction>,
}

/// 后台构建结果：排好的图或错误框正文。
pub(in crate::workspace) type DiagramBuild = Result<Box<BuiltDiagram>, String>;

/// 后台构建完成的图，经唯一 AppEvent 队列回到 TUI 循环。
pub(in crate::workspace) struct TuiDiagramBuilt {
    /// 所属工作台 key（面板 md 块以 `PANEL_CHART_PREFIX` 开头）。
    pub workbench: String,
    /// 围栏块标识。
    pub id: u64,
    /// 排好的图或错误框正文。
    pub result: DiagramBuild,
    /// `file=` 读过（或尝试读）的文件：登记观察，改动后重建。
    pub deps: Vec<Dep>,
}

/// 一个待构建的块（[`DiagramBlocks::take_requests`]）。
pub(in crate::workspace) struct DiagramRequest {
    /// 围栏块标识。
    pub id: u64,
    /// 块内源码。
    pub source: Arc<str>,
    /// 围栏 info（`mermaid file=d/a.mmd`）。
    pub info: Arc<str>,
    /// 语言。
    pub lang: DiagramLang,
    /// g6 的折叠覆盖（折叠 / 展开后重排）。
    pub overrides: g6::Overrides,
}

/// 后台：解析 mermaid 源码并算好全部几档排版（同 [`build_lang`]）。
///
/// 示例：`flowchart LR\nA-->B` -> Ok；`flowchart LR\nA[x` -> `Err("line 2:2 · …\nhint: …")`。
pub(in crate::workspace) fn build_diagram(source: &str) -> DiagramBuild {
    build_lang(DiagramLang::Mermaid, source, &g6::Overrides::default())
}

/// 后台：解析并算好全部几档排版（只在后台线程调用）；g6 带折叠覆盖解析，另外留下交互配置。
///
/// 示例：`(G6, "{\"data\":{\"nodes\":[{\"id\":\"a\"}]}}", 空)` -> Ok；`(G6, "{")` -> `Err("line 1:2 · invalid JSON…")`。
pub(in crate::workspace) fn build_lang(
    lang: DiagramLang,
    source: &str,
    overrides: &g6::Overrides,
) -> DiagramBuild {
    let text = |error: ::diagram::diag::Error| DiagramError::from_termdiagram(&error).text();
    let (parsed, interaction) = match lang {
        DiagramLang::Mermaid => (mermaid::parse(source), None),
        DiagramLang::G6 => {
            // TUI 只有深色配色：没写 `theme` 的 g6 图按 G6 暗色主题解析（浅色主题的黑字在深色终端里看不见）。
            let overrides = g6::Overrides {
                default_dark: true,
                ..overrides.clone()
            };
            (
                g6::parse_state(source, &g6::Limits::default(), &overrides),
                Some(g6::interaction(source)),
            )
        }
    };
    let mut diagram = parsed.map(TermDiagram::new).map_err(text)?;
    diagram.geometry(0).map_err(text)?;
    for attempt in 1..::diagram::term::ATTEMPT_COUNT {
        let _ = diagram.geometry(attempt);
    }
    Ok(Box::new(BuiltDiagram {
        diagram,
        interaction,
    }))
}

/// 后台：先解析 `file=`（同步 IO），再 [`build_lang`]。返回结果与读过的文件。
///
/// 示例：`mermaid file=d/a.mmd` + `origin` -> 读文件构建；Live Panel（`origin = None`）-> 与 chart 相同的错误。
pub(in crate::workspace) fn build_diagram_resolved(
    request: &DiagramRequest,
    origin: Option<&Origin>,
) -> (DiagramBuild, Vec<Dep>) {
    let build = |text: &str| build_lang(request.lang, text, &request.overrides);
    match termchart::source::resolve_file_block(&request.source, &request.info, origin) {
        None => (build(&request.source), Vec::new()),
        Some(resolution) => (
            resolution.result.and_then(|text| build(&text)),
            resolution.deps,
        ),
    }
}

/// 派发后台构建（`requests` 来自 [`DiagramBlocks::take_requests`]，带所属工作台与 `file=` 的解析起点）。
pub(in crate::workspace) fn spawn_diagram_builds(
    app: &WorkspaceApp,
    requests: Vec<(String, DiagramRequest, Option<Origin>)>,
) {
    for (workbench, request, origin) in requests {
        let tx = app.app_event_tx.clone();
        let id = request.id;
        app.common.workspace.background_runtime.spawn(async move {
            let (result, deps) = tokio::task::spawn_blocking(move || {
                build_diagram_resolved(&request, origin.as_ref())
            })
            .await
            .unwrap_or_else(|error| (Err(error.to_string()), Vec::new()));
            let _ = tx.send(AppEvent::TuiDiagramBuilt(TuiDiagramBuilt {
                workbench,
                id,
                result,
                deps,
            }));
        });
    }
}

/// 终端配色：TUI 预览的深色表面。
fn diagram_theme() -> termdiagram::render::Theme {
    let palette = tui_markdown_palette();
    let rgb = |(r, g, b): (u8, u8, u8)| vizshape::style::Rgb(r, g, b);
    termdiagram::render::Theme {
        text: Some(rgb(palette.body)),
        background: Some(rgb(palette.background)),
        ..termdiagram::render::Theme::default()
    }
}

/// 浏览选项：方向键横向 8 列（与原来的横向滚动步长相同）、纵向 2 行；小地图由块的开关决定。
fn view_options(minimap: bool) -> tview::Options {
    tview::Options {
        key_cols: 8,
        minimap,
        ..tview::Options::default()
    }
}

/// 块视口最多占多少行：预览可见行数的四分之三（至少 8 行），留出上下文让人知道这是页面里的一幅图，
/// 页面也还能滚动。
///
/// 示例：预览 40 行 -> 30；预览 6 行 -> 8。
pub(super) fn max_view_rows(viewport_rows: u16) -> u16 {
    (viewport_rows.saturating_mul(3) / 4).max(8)
}

/// 交给图块的输入（焦点路由 `ChartPointer` 产生）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DiagramInput {
    /// 浏览输入（按键、滚轮、按下 / 拖动 / 松开）。g6 块里按下后没移动就松开算单击（选中）。
    View(tview::Input),
    /// `m`：开关小地图。
    ToggleMinimap,
    /// 指针移到视口里的格（g6：悬停高亮）。
    Hover(u16, u16),
    /// 指针离开图（g6：清掉悬停）。
    Leave,
    /// g6 图操作键：Tab / Shift+Tab 移光标、空格 / 回车选中、`c` 折叠 / 展开。
    Graph(GraphKey),
    /// Esc：释放焦点（g6 同时清空选中与光标）。
    Escape,
}

/// 双击判定：两次单击间隔。
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// g6 块的交互状态。
struct GraphEntry {
    /// 交互配置（`behaviors` / `plugins`）。
    interaction: g6::Interaction,
    /// 折叠覆盖（折叠 / 展开后带它重排）。
    overrides: g6::Overrides,
    /// 浏览 + 交互状态（画过一次之后才有；换档、重排后重建）。
    browse: Option<GraphBrowse>,
    /// 按下的格与是否移动过（松开时没移动算单击）。
    press: Option<((u16, u16), bool)>,
    /// 上一次单击（时间、格）：双击判定。
    last_click: Option<(Instant, (u16, u16))>,
    /// 重排前的视图与按 id 迁移过的选中 / 光标：下一次建浏览状态时接上（折叠后不跳回起点、不丢光标）。
    carry: Option<(vizcomp::pan_zoom::View, vizcomp::graph::State)>,
}

impl GraphEntry {
    fn new(interaction: g6::Interaction) -> Self {
        Self {
            interaction,
            overrides: g6::Overrides::default(),
            browse: None,
            press: None,
            last_click: None,
            carry: None,
        }
    }

    /// 行为（没写 `behaviors` 时用浏览默认）。示例：没写 -> 单击选中、悬停高亮邻居、双击折叠。
    fn behaviors(&self) -> Behaviors {
        if self.interaction.has_behaviors {
            self.interaction.behaviors
        } else {
            Behaviors::browse()
        }
    }
}

enum Body {
    Pending,
    Ready {
        diagram: Box<BuiltDiagram>,
        /// 各档排版的字符格尺寸（失败的档为 `None`）。
        sizes: Vec<Option<(u16, u16)>>,
    },
    Failed(String),
}

/// 画好的一档排版。
struct Raster {
    /// 档位。
    attempt: usize,
    /// 字符格。
    grid: Grid,
    /// 时序图参与者行 `[起, 止)`（冻结表头用）。
    header: Option<(usize, usize)>,
    /// 图的起点（第一个节点 / 参与者，格），初始视图横向对准它。
    start: Option<(f64, f64)>,
}

/// 一个图块。
pub(super) struct DiagramEntry {
    source: Arc<str>,
    info: Arc<str>,
    /// 语言。
    lang: DiagramLang,
    /// g6 的交互状态（mermaid 为 `None`）。
    graph: Option<GraphEntry>,
    body: Body,
    requested: bool,
    /// 栅格缓存（按档位）。
    raster: Option<Raster>,
    /// 浏览状态（图比视口大、画过一次之后才有）。
    browse: Option<Browse>,
    /// 上次绘制的视口（列，行）：输入按它迁移。
    viewport: (u16, u16),
    /// 小地图开关（`m`）。
    minimap: bool,
}

impl DiagramEntry {
    fn new(source: Arc<str>, info: Arc<str>) -> Self {
        Self {
            lang: DiagramLang::of_fence(&info).unwrap_or(DiagramLang::Mermaid),
            graph: None,
            source,
            info,
            body: Body::Pending,
            requested: false,
            raster: None,
            browse: None,
            viewport: (0, 0),
            minimap: false,
        }
    }
}

/// 挑排版：第一档放得下的；都放不下时取第一档（正常间距，交给浏览，与 `TermDiagram::render` 同规则）。
///
/// 示例：档宽 `[120, 90, 70]`、宽 100 -> 第 1 档（放得下）；宽 50 -> 第 0 档（`fits = false`）。
fn pick(sizes: &[Option<(u16, u16)>], width: u16) -> Option<(usize, (u16, u16), bool)> {
    for (i, size) in sizes.iter().enumerate() {
        if let Some(size) = *size
            && size.0 <= width
        {
            return Some((i, size, true));
        }
    }
    sizes
        .iter()
        .enumerate()
        .find_map(|(i, size)| size.map(|size| (i, size, false)))
}

/// 一个工作台里的全部 mermaid 块。
#[derive(Default)]
pub(super) struct DiagramBlocks {
    order: Vec<u64>,
    entries: HashMap<u64, DiagramEntry>,
}

impl DiagramBlocks {
    /// 按文档里的围栏块同步：新块等待构建，消失的丢弃；同一位置被改动的块沿用旧图与浏览状态直到新结果
    /// 到达（编辑时不闪）。返回块集合是否变化。
    pub(super) fn sync(&mut self, sources: &[termframe::markdown::FencedSource]) -> bool {
        let blocks: Vec<_> = sources
            .iter()
            .filter(|block| is_diagram_fence(&block.info))
            .collect();
        let order: Vec<u64> = blocks.iter().map(|block| block.id).collect();
        if order == self.order {
            return false;
        }
        for (index, block) in blocks.into_iter().enumerate() {
            if self.entries.contains_key(&block.id) {
                continue;
            }
            let source: Arc<str> = Arc::from(block.source.as_str());
            let info: Arc<str> = Arc::from(block.info.trim());
            let replaced = self
                .order
                .get(index)
                .filter(|old| !order.contains(old))
                .and_then(|old| self.entries.remove(old));
            let entry = match replaced {
                Some(mut entry) => {
                    // 内容变了：g6 的折叠覆盖与选中作废（元素可能变了），浏览位置随新图重建。
                    entry.lang = DiagramLang::of_fence(&info).unwrap_or(DiagramLang::Mermaid);
                    entry.graph = None;
                    entry.source = source;
                    entry.info = info;
                    entry.requested = false;
                    if !matches!(entry.body, Body::Ready { .. }) {
                        entry.body = Body::Pending;
                    }
                    entry
                }
                None => DiagramEntry::new(source, info),
            };
            self.entries.insert(block.id, entry);
        }
        self.entries.retain(|id, _| order.contains(id));
        self.order = order;
        true
    }

    /// 块是否还在。
    pub(super) fn contains(&self, id: u64) -> bool {
        self.entries.contains_key(&id)
    }

    /// 块引用的文件变了：沿用旧图，重新派发构建。块已消失时返回 `false`。
    pub(super) fn files_changed(&mut self, id: u64) -> bool {
        self.entries
            .get_mut(&id)
            .map(|entry| entry.requested = false)
            .is_some()
    }

    /// 取出尚未派发的构建请求。
    pub(super) fn take_requests(&mut self) -> Vec<DiagramRequest> {
        let mut out = Vec::new();
        for id in &self.order {
            if let Some(entry) = self.entries.get_mut(id)
                && !entry.requested
            {
                entry.requested = true;
                out.push(DiagramRequest {
                    id: *id,
                    source: entry.source.clone(),
                    info: entry.info.clone(),
                    lang: entry.lang,
                    overrides: entry
                        .graph
                        .as_ref()
                        .map(|g| g.overrides.clone())
                        .unwrap_or_default(),
                });
            }
        }
        out
    }

    /// 换入后台结果；块已消失时丢弃。返回块高度是否可能变化。
    pub(super) fn apply_built(&mut self, id: u64, result: DiagramBuild) -> bool {
        let Some(entry) = self.entries.get_mut(&id) else {
            return false;
        };
        entry.raster = None;
        entry.body = match result {
            Ok(mut built) => {
                if let Some(interaction) = built.interaction.clone() {
                    // 新结果（首次、折叠 / 展开后、文件改了）：交互状态按新图重建，折叠覆盖保留；视图与选中 / 光标
                    // 按元素 id 接到新图上。
                    let old = entry.graph.take();
                    let carry = match (&entry.body, old.as_ref().and_then(|g| g.browse.as_ref())) {
                        (Body::Ready { diagram, .. }, Some(gb)) => {
                            let net = |d: &BuiltDiagram| match &d.diagram.parsed().diagram {
                                ::diagram::Diagram::Network(n) => Some(n.clone()),
                                _ => None,
                            };
                            match (net(diagram), net(&built)) {
                                (Some(from), Some(to)) => {
                                    let map = |e| g6::migrate(&from, &to, e);
                                    let state = vizcomp::graph::State {
                                        selected: gb
                                            .state
                                            .selected
                                            .iter()
                                            .filter_map(|e| map(*e))
                                            .collect(),
                                        cursor: gb.state.cursor.and_then(map),
                                        ..Default::default()
                                    };
                                    Some((gb.browse.view, state))
                                }
                                _ => None,
                            }
                        }
                        _ => None,
                    };
                    let mut graph = GraphEntry::new(interaction);
                    graph.overrides = old.map(|g| g.overrides).unwrap_or_default();
                    graph.carry = carry;
                    entry.graph = Some(graph);
                }
                let diagram = &mut built.diagram;
                diagram.set_theme(diagram_theme());
                let sizes = (0..::diagram::term::ATTEMPT_COUNT)
                    .map(|i| {
                        diagram.geometry(i).ok().map(|g| {
                            let (w, h) = termdiagram::render::grid_size(g);
                            (
                                u16::try_from(w).unwrap_or(u16::MAX),
                                u16::try_from(h).unwrap_or(u16::MAX),
                            )
                        })
                    })
                    .collect();
                Body::Ready {
                    diagram: built,
                    sizes,
                }
            }
            Err(message) => Body::Failed(message),
        };
        true
    }

    /// 测量：块在 `width` 列宽、视口最多 `max_rows` 行时占的行数（图比视口大时加一行提示）。
    ///
    /// 示例：图 60×12、宽 100、上限 30 -> 12；图 60×80 -> 31（30 行视口 + 提示）。
    pub(super) fn rows(&self, id: u64, width: u16, max_rows: u16) -> u16 {
        match self.entries.get(&id).map(|entry| &entry.body) {
            Some(Body::Failed(message)) => {
                u16::try_from(titled_error_box(&self.error_title(id), message, width).len())
                    .unwrap_or(u16::MAX)
            }
            Some(Body::Ready { sizes, .. }) => match pick(sizes, width) {
                Some((_, (_, h), fits)) => {
                    let browse = !fits || h > max_rows;
                    h.clamp(1, max_rows.max(1)) + u16::from(browse)
                }
                None => 1,
            },
            // 等待构建：占一行，结果到达后重新测量。
            Some(Body::Pending) | None => 1,
        }
    }

    /// 是否画得出（已构建且没出错）。
    pub(super) fn is_ready(&self, id: u64) -> bool {
        matches!(
            self.entries.get(&id).map(|e| &e.body),
            Some(Body::Ready { .. })
        )
    }

    /// 图表风格的输入（测试与旧路由）：←→↑↓ 平移，按下 / 拖动 / 松开拖动平移；滚轮不归图。
    /// 返回（是否消费，是否需要重绘）。
    pub(super) fn handle_input(&mut self, id: u64, input: ChartInput) -> (bool, bool) {
        let view = match input {
            ChartInput::Key(ChartKey::Left) => tview::Input::Key(tview::Key::Left),
            ChartInput::Key(ChartKey::Right) => tview::Input::Key(tview::Key::Right),
            ChartInput::Key(ChartKey::Up) => tview::Input::Key(tview::Key::Up),
            ChartInput::Key(ChartKey::Down) => tview::Input::Key(tview::Key::Down),
            ChartInput::DragStart(x, y) => tview::Input::Press(x, y),
            ChartInput::Drag(x, y) => tview::Input::Drag(x, y),
            ChartInput::DragEnd(..) | ChartInput::Click(..) => tview::Input::Release,
            ChartInput::Move(x, y) => {
                let changed = self.handle(id, DiagramInput::Hover(x, y));
                return (changed, changed);
            }
            ChartInput::Leave => {
                let changed = self.handle(id, DiagramInput::Leave);
                return (changed, changed);
            }
            _ => return (false, false),
        };
        let changed = self.handle(id, DiagramInput::View(view));
        (self.entries.contains_key(&id), changed)
    }

    /// 是否是 g6 块（焦点路由把 Tab / 空格 / `c` 交给它）。
    pub(super) fn is_graph(&self, id: u64) -> bool {
        self.entries
            .get(&id)
            .is_some_and(|entry| entry.lang == DiagramLang::G6)
    }

    /// 浏览输入。返回视图是否变了（`false` 时宿主可以把滚轮交给预览）。
    ///
    /// 示例：画布 200×60、视口 80×24、`View(Key(Char('j')))` -> `true`；放得下的图 -> `false`。
    pub(super) fn handle(&mut self, id: u64, input: DiagramInput) -> bool {
        let Some(entry) = self.entries.get_mut(&id) else {
            return false;
        };
        if entry.graph.is_some() {
            return handle_graph(entry, input);
        }
        let (Some(raster), Some(browse)) = (entry.raster.as_ref(), entry.browse.as_mut()) else {
            return false;
        };
        match input {
            DiagramInput::ToggleMinimap => {
                entry.minimap = !entry.minimap;
                true
            }
            DiagramInput::View(ev) => browse.apply(
                &raster.grid,
                entry.viewport,
                ev,
                &view_options(entry.minimap),
            ),
            DiagramInput::Escape => browse.apply(
                &raster.grid,
                entry.viewport,
                tview::Input::Release,
                &view_options(entry.minimap),
            ),
            DiagramInput::Hover(..) | DiagramInput::Leave | DiagramInput::Graph(_) => false,
        }
    }

    /// 画块的可见部分：`area` 是屏幕上的可见矩形，`skip` 是顶部滚出的行数，`width` 是块宽度，
    /// `max_rows` 是视口行数上限。返回可交互区域（图比视口大时）。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &mut self,
        lines: &mut [RenderLine],
        id: u64,
        area: TuiRect,
        skip: u16,
        width: u16,
        max_rows: u16,
        focused: bool,
    ) -> Option<TuiRect> {
        let palette = tui_markdown_palette();
        let entry = self.entries.get_mut(&id)?;
        match &mut entry.body {
            Body::Pending => None,
            Body::Failed(message) => {
                for (row, (text, color)) in
                    titled_error_box(&error_title(entry.lang, &entry.info), message, area.width)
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
                None
            }
            Body::Ready { diagram, sizes } => {
                let (attempt, (w, h), fits) = pick(sizes, width)?;
                if entry.raster.as_ref().is_none_or(|r| r.attempt != attempt) {
                    let geom = diagram.diagram.geometry(attempt).ok()?;
                    entry.raster = Some(Raster {
                        attempt,
                        grid: termdiagram::render::draw(geom, &diagram_theme()),
                        header: tview::header_rows(geom),
                        start: vizcomp::pan_zoom::start_point(geom),
                    });
                    // 换了档位（宽度变了、新结果）：坐标系变了，重新初始化视图。
                    entry.browse = None;
                    if let Some(graph) = entry.graph.as_mut() {
                        graph.browse = None;
                        graph.press = None;
                    }
                }
                let raster = entry.raster.as_ref()?;
                let vw = area.width.min(width);
                let vh = h.clamp(1, max_rows.max(1));
                if let Some(graph) = entry.graph.as_mut() {
                    // g6：总是可交互（放得下时视口就是整张图）。
                    // 树图可折叠；折叠着的节点可展开（命中索引按它们判断双击 / `c` 的含义）。
                    let (trees, folded) = match &diagram.diagram.parsed().diagram {
                        ::diagram::Diagram::Network(net) => {
                            (g6::collapsible_trees(net), net.folded.clone())
                        }
                        _ => (false, Vec::new()),
                    };
                    let geom = diagram.diagram.geometry(attempt).ok()?;
                    let viewport = if fits && h <= max_rows {
                        (w.min(vw), h)
                    } else {
                        (vw, vh)
                    };
                    let pad = (vw - viewport.0.min(vw)) / 2;
                    match graph.browse.as_mut() {
                        None => {
                            let mut gb = GraphBrowse::new(
                                &raster.grid,
                                geom,
                                viewport,
                                graph.behaviors(),
                                trees,
                            );
                            gb.index.folded = folded;
                            if let Some((view, state)) = graph.carry.take() {
                                gb.browse.view = view;
                                gb.browse.resize(&raster.grid, viewport);
                                gb.state = state;
                            }
                            graph.browse = Some(gb);
                        }
                        Some(gb) if entry.viewport != viewport => {
                            gb.browse.resize(&raster.grid, viewport);
                        }
                        Some(_) => {}
                    }
                    entry.viewport = viewport;
                    let gb = graph.browse.as_ref()?;
                    let mut painted = tview::paint(
                        &raster.grid,
                        &gb.browse.view,
                        viewport,
                        raster.header,
                        &view_options(entry.minimap),
                    );
                    tinteract::decorate(&mut painted, gb.offset(), geom, &gb.state);
                    let browsing = !(fits && h <= max_rows);
                    for row in 0..area.height {
                        let r = skip + row;
                        let y = area.y + row;
                        if r < viewport.1 {
                            draw_grid_row(
                                lines,
                                &painted,
                                usize::from(r),
                                (area.x + pad, y),
                                0,
                                usize::from(viewport.0),
                                palette.body,
                                palette.background,
                            );
                        } else if browsing {
                            let hint = browse_hint(&gb.browse.view, viewport, (w, h), focused);
                            let hint = clip_text(&hint, vw);
                            styled_overlay_text(
                                lines,
                                y,
                                area.x,
                                &hint,
                                if focused {
                                    (255, 255, 255)
                                } else {
                                    palette.muted
                                },
                                if focused {
                                    (37, 99, 235)
                                } else {
                                    palette.background
                                },
                                false,
                            );
                        }
                    }
                    return Some(TuiRect {
                        x: area.x + pad,
                        y: area.y,
                        width: viewport.0,
                        height: area.height,
                    });
                }
                if fits && h <= max_rows {
                    // 放得下：居中（与 GUI 一致），不浏览。
                    entry.browse = None;
                    let pad = (vw - w.min(vw)) / 2;
                    for row in 0..area.height {
                        let r = skip + row;
                        if r < h {
                            draw_grid_row(
                                lines,
                                &raster.grid,
                                usize::from(r),
                                (area.x + pad, area.y + row),
                                0,
                                usize::from(vw - pad),
                                palette.body,
                                palette.background,
                            );
                        }
                    }
                    return None;
                }
                let viewport = (vw, vh);
                match entry.browse.as_mut() {
                    None => entry.browse = Some(Browse::new(&raster.grid, viewport, raster.start)),
                    Some(browse) if entry.viewport != viewport => {
                        browse.resize(&raster.grid, viewport);
                    }
                    Some(_) => {}
                }
                entry.viewport = viewport;
                let browse = entry.browse.as_ref()?;
                let painted = tview::paint(
                    &raster.grid,
                    &browse.view,
                    viewport,
                    raster.header,
                    &view_options(entry.minimap),
                );
                for row in 0..area.height {
                    let r = skip + row;
                    let y = area.y + row;
                    if r < vh {
                        draw_grid_row(
                            lines,
                            &painted,
                            usize::from(r),
                            (area.x, y),
                            0,
                            usize::from(vw),
                            palette.body,
                            palette.background,
                        );
                    } else {
                        let hint = browse_hint(&browse.view, viewport, (w, h), focused);
                        let hint = clip_text(&hint, vw);
                        styled_overlay_text(
                            lines,
                            y,
                            area.x,
                            &hint,
                            if focused {
                                (255, 255, 255)
                            } else {
                                palette.muted
                            },
                            if focused {
                                (37, 99, 235)
                            } else {
                                palette.background
                            },
                            false,
                        );
                    }
                }
                Some(TuiRect {
                    x: area.x,
                    y: area.y,
                    width: vw,
                    height: area.height,
                })
            }
        }
    }

    /// 横向滚动列数（测试用）。
    #[cfg(test)]
    pub(super) fn scroll_x(&self, id: u64) -> Option<u16> {
        let entry = self.entries.get(&id)?;
        Some(entry.browse.map_or(0, |b| b.view.x.max(0.0).round() as u16))
    }

    /// 块的错误框标题（没有这个块时是内联源码的标题）。
    fn error_title(&self, id: u64) -> String {
        match self.entries.get(&id) {
            Some(entry) => error_title(entry.lang, &entry.info),
            None => error_title(DiagramLang::Mermaid, "mermaid"),
        }
    }
}

/// g6 块的输入：浏览输入照常（拖动平移），按下后没移动就松开算单击（选中；400ms 内同一格再点一次是双击：
/// 折叠 / 展开），悬停高亮，图操作键交给状态机，Esc 清空选中并松开拖动。折叠 / 展开记下覆盖、作废已派发的构建，
/// `batch_end` 取请求在后台重排。返回是否需要重画。
///
/// 示例：在节点上按下、松开 -> 选中它，`true`；再在同一格按下、松开 -> 折叠，下一次 `take_requests` 带覆盖。
fn handle_graph(entry: &mut DiagramEntry, input: DiagramInput) -> bool {
    let (Some(raster), Some(graph)) = (entry.raster.as_ref(), entry.graph.as_mut()) else {
        return false;
    };
    let Some(gb) = graph.browse.as_mut() else {
        return false;
    };
    let opts = view_options(entry.minimap);
    let viewport = entry.viewport;
    let graph_input =
        |gb: &mut GraphBrowse, ev: GraphInput| gb.apply(&raster.grid, viewport, ev, &opts);
    let (mut redraw, actions) = match input {
        DiagramInput::ToggleMinimap => {
            entry.minimap = !entry.minimap;
            return true;
        }
        DiagramInput::View(tview::Input::Press(x, y)) => {
            graph.press = Some(((x, y), false));
            graph_input(gb, GraphInput::View(tview::Input::Press(x, y)))
        }
        DiagramInput::View(tview::Input::Drag(x, y)) => {
            if let Some((at, moved)) = graph.press.as_mut() {
                *moved |= *at != (x, y);
            }
            graph_input(gb, GraphInput::View(tview::Input::Drag(x, y)))
        }
        DiagramInput::View(tview::Input::Release) => {
            let (mut redraw, mut actions) =
                graph_input(gb, GraphInput::View(tview::Input::Release));
            if let Some((at, false)) = graph.press.take() {
                let now = Instant::now();
                let double = graph
                    .last_click
                    .is_some_and(|(t, p)| p == at && now.duration_since(t) <= DOUBLE_CLICK);
                let ev = if double {
                    graph.last_click = None;
                    GraphInput::DoubleClick(at.0, at.1)
                } else {
                    graph.last_click = Some((now, at));
                    GraphInput::Click(at.0, at.1, false)
                };
                let (r, a) = graph_input(gb, ev);
                redraw |= r;
                actions.extend(a);
            }
            (redraw, actions)
        }
        DiagramInput::View(ev) => graph_input(gb, GraphInput::View(ev)),
        DiagramInput::Hover(x, y) => graph_input(gb, GraphInput::Move(x, y)),
        DiagramInput::Leave => {
            let had = gb.state.hover.is_some() || !gb.state.active.is_empty();
            gb.state.hover = None;
            gb.state.active.clear();
            (had, Vec::new())
        }
        DiagramInput::Graph(key) => graph_input(gb, GraphInput::Key(key)),
        DiagramInput::Escape => {
            graph.press = None;
            let (a, _) = graph_input(gb, GraphInput::View(tview::Input::Release));
            let (b, actions) = graph_input(gb, GraphInput::Key(GraphKey::Clear));
            (a | b, actions)
        }
    };
    for action in actions {
        let Action::ToggleCollapse(e) = action else {
            continue;
        };
        let Body::Ready { diagram, .. } = &entry.body else {
            continue;
        };
        if let ::diagram::Diagram::Network(net) = &diagram.diagram.parsed().diagram
            && g6::toggle_collapse(net, e, &mut graph.overrides)
        {
            // 带覆盖重排（后台）；结果到达前照常显示旧图。
            entry.requested = false;
            redraw = true;
        }
    }
    redraw
}

/// 错误框标题：写明是哪种图、哪个块（`file=` 的文件名或内联源码），与 GUI 相同。
///
/// 示例：`(Mermaid, "mermaid file=d/a.mmd")` -> ` mermaid error · d/a.mmd `；`(G6, "g6")` -> ` g6 error `。
fn error_title(lang: DiagramLang, info: &str) -> String {
    format!(
        " {} ",
        crate::workspace::markdown_diagram::error_title(
            lang,
            termchart::source::fence_attrs(info).file.as_deref()
        )
    )
}

/// 浏览提示：可见范围（溢出的方向）与操作。没有焦点时提示点击，有焦点时列出按键。
///
/// 示例：宽图、没焦点 -> ` ◂▸ 1–30/120 · click, ←/→ `；有焦点 -> ` ◂▸ 9–38/120 · Esc · ←→↑↓ hjkl … `。
fn browse_hint(
    view: &vizcomp::pan_zoom::View,
    (vw, vh): (u16, u16),
    (w, h): (u16, u16),
    focused: bool,
) -> String {
    let range = |at: f64, span: u16, total: u16| {
        let start = (at.max(0.0).round() as u16).min(total.saturating_sub(span));
        (start + 1, (start + span).min(total))
    };
    let mut spans = Vec::new();
    if w > vw {
        let (a, b) = range(view.x, vw, w);
        let left = if a > 1 { "◂" } else { " " };
        let right = if b < w { "▸" } else { " " };
        spans.push(format!("{left}{right} {a}–{b}/{w}"));
    }
    if h > vh {
        let (a, b) = range(view.y, vh, h);
        let up = if a > 1 { "▴" } else { " " };
        let down = if b < h { "▾" } else { " " };
        spans.push(format!("{up}{down} {a}–{b}/{h}"));
    }
    let span = spans.join("  ");
    if focused {
        format!(" {span} · Esc · ←→↑↓ hjkl PgUp/PgDn Home/End drag · m map ")
    } else {
        format!(" {span} · click, ←/→ ↑/↓ ")
    }
}

/// 把字符格第 `row` 行从第 `from` 列起的 `cols` 列画到屏幕 (`x`, `y`)，同样式的连续格合成一段。
#[allow(clippy::too_many_arguments)]
fn draw_grid_row(
    lines: &mut [RenderLine],
    grid: &Grid,
    row: usize,
    (x, y): (u16, u16),
    from: usize,
    cols: usize,
    body: (u8, u8, u8),
    background: (u8, u8, u8),
) {
    let end = (from + cols).min(grid.width());
    let mut segments: Vec<(usize, String, termframe::Style)> = Vec::new();
    let mut col = from;
    while col < end {
        let cell = grid.cell(col, row);
        let mut ch = cell.ch;
        if ch == CONTINUATION {
            // 从宽字符的后半格开始：补空格；否则跳过（前半格已经占了两列）。
            if col != from {
                col += 1;
                continue;
            }
            ch = ' ';
        }
        if unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1) > 1 && col + 1 >= end {
            ch = ' ';
        }
        let fg = cell.fg.map_or(body, |c| (c.0, c.1, c.2));
        let bg = cell.bg.map_or(background, |c| (c.0, c.1, c.2));
        let style = termframe::Style::new().fg(fg).bg(bg);
        let style = termframe::Style {
            attrs: cell.attrs,
            ..style
        };
        match segments.last_mut() {
            Some((_, text, last)) if *last == style => text.push(ch),
            _ => segments.push((col, ch.to_string(), style)),
        }
        col += 1;
    }
    for (start, text, style) in segments {
        termframe::frame::styled_text(lines, y, x + (start - from) as u16, &text, style);
    }
}

#[cfg(test)]
#[path = "diagram_test.rs"]
mod tests;
