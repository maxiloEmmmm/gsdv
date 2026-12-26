//! TUI Markdown 预览（与 Live Panel md 块）里的 ```` ```mermaid ```` 与 ```` ```g6 ```` 块。
//!
//! 事件流（与 ```` ```chart ```` 共用 `ChartBlocks` 的同步、绘制钩子、焦点与指针路由 `ChartPointer`）：
//! - `batch_end` 同步预览文本里的 mermaid 块（[`DiagramBlocks::sync`]），新块派发到后台：先按 chart 的
//!   引用规则读 `file=`（`termchart::source::resolve_file_block`），再解析并算好全部几档终端排版（舒展 →
//!   紧凑 → 标签折行，`diagram::term::TermDiagram`），完成后投递 `AppEvent::TuiDiagramBuilt`，drain 里只换入
//!   结果、登记读过的文件（`chart_deps`，改动后重建）。UI 线程从不解析、布局或读文件。
//! - 测量（Markdown 解析缓存）按块宽度挑第一档放得下的排版；都放不下时用正常间距的第一档（与
//!   `TermDiagram::render` 相同）。带 G6 `autoFit` 的图在用户还没折叠 / 展开过时另排一份概览（顶层 combo
//!   全折叠，[`Overview`]），排在展开各档之后：展开的图每档都放不下块宽时显示概览（终端不能缩放，概览是
//!   `autoFit: 'view'` 的对应），宽的块照常显示展开的图；在概览上双击 combo 从概览的折叠状态展开它。
//!   块高度是图高，最多 [`FigureWindow`]（预览可见行数的四分之三）；图比这个
//!   视口大时下面多一行浏览提示，只高出这一行时整张画出来，不要提示。
//! - 放得下的图直接把字符格拷进帧里（居中）。放不下时用 `termdiagram::view` 浏览：拖动平移不需要焦点；
//!   键盘模式只经右上角的 `keys` 徽标（`keys_badge.rs`，与 chart 块共用）进入（指针在可交互的图上或已进入时
//!   显示；再点徽标、Esc、点别处退出），之后方向键 / `hjkl` 平移、PgUp / PgDn 翻页、Home / End、滚轮纵向 /
//!   Shift + 滚轮横向；`m` 开关小地图；时序图在正文和面板里整张移动，只有全屏时滚过参与者行把它钉在视口顶部。没有焦点时滚轮照常滚动预览，图滚到头时也把滚轮交还预览。
//!   点 / 拖图本身不改焦点：键盘留给原来的输入目标（终端、编辑区）。
//! - g6 块总是可交互（`termdiagram::interact`，状态机与命中索引与 GUI 共用 `vizcomp::graph`）：点击选中、
//!   再点一次（400ms 内同一格）折叠 / 展开、指针悬停高亮邻居，图例项按 legend 的 `trigger` 悬停 / 单击；
//!   键盘模式里 Tab / Shift+Tab 在节点与图例项间移光标、空格 / 回车选中（图例项上是单击它）、`c` 折叠 / 展开
//!   光标处，Esc 清空选中并退出。折叠 / 展开带覆盖在后台重排（`g6::toggle_collapse` + `g6::parse_state`）。
//!   终端里不拖元素（拖动总是平移）。
//! - 解析错误画内联错误框（块内行列与改法建议）；警告不显示（`validate` / chart-check 报告）。
//!
//! 动画（`termdiagram::anim::Animator`，每个画过的块一个；放得下与浏览两条路径都按它每帧画视口，命中、
//! 浏览、`decorate` 按它的目标几何）：
//! - 首次显示：几何的 `motion.initial_enter` 为真（G6 默认）时等块第一次出现在屏幕上（`batch_end` 的
//!   [`DiagramBlocks::start_visible_enters`]）再播 enter，等待的那一帧留空；mermaid 不播。
//! - 同一块重写（编辑器 / Live Panel 内容 / `file=` 文件变了）按 [`Change::Data`]，g6 折叠 / 展开按
//!   [`Change::Collapse`] / [`Change::Expand`]：派发构建时取当前画面（`Animator::current`）作起点，后台排好
//!   新图后按同一块宽度挑档、建好过渡一起送回，drain 里只 `set_tween`。起点过期（期间换了档或又换过一次
//!   几何）时，新旧几何都在 [`SYNC_TWEEN_PRIMS`] 个图元以内的小图在 UI 线程重建过渡，大图直接换。
//! - 块身份：围栏块 id 由内容决定，改了内容 id 就变。新旧块按"锚点分段内、同语言的第 k 个未配对块"配对
//!   （[`markdoc::fence::pair_blocks`]），配上的沿用旧状态与动画器。
//! - 时钟：块在上一帧画出才算可见（`begin_frame` 清、绘制时标），[`DiagramBlocks::next_frame`] 只为可见块
//!   安排唤醒；滚出视口、面板收起、切走预览 / 工作台后不推进、不唤醒。没有动画时零额外帧，帧率受 `--fps`。
//!   宽度变了换档时直接换成新档的静态画面（不做 Layout 过渡）。

use super::*;
use crate::workspace::diagram::{DiagramError, DiagramLang};
use crate::workspace::markdown_diagram::is_diagram_fence;

use ::diagram::term::TermDiagram;
use std::collections::HashMap;
use std::sync::Arc;
use termchart::source::{Dep, Origin};
use termchart::{Input as ChartInput, Key as ChartKey};
use termdiagram::anim::{self as tanim, Animator};
use termdiagram::grid::{CONTINUATION, Grid};
use termdiagram::interact::{self as tinteract, GraphBrowse, GraphInput};
use termdiagram::view::{self as tview, Browse};
use vizcomp::graph::{Action, Behaviors, Elem, GraphKey};
use vizshape::geom::Geometry;
use vizshape::tween::{Cause, Tween};

/// UI 线程最多为多少个图元同帧重建过渡（只在后台建好的过渡过期时用；约 1 µs / 图元，≈ 2 ms）。
/// 更大的图直接换成新几何，不在 UI 线程建过渡。
pub(super) const SYNC_TWEEN_PRIMS: usize = 2_000;

/// 后台排好的图：全部几档终端排版，g6 图另带交互配置（`behaviors` / `plugins`）与 `autoFit` 的概览，
/// 重写时另带建好的过渡。档位 `0..ATTEMPT_COUNT` 是 `diagram` 的各档，之后是概览的各档（[`BuiltDiagram::layer`]）。
pub(in crate::workspace) struct BuiltDiagram {
    /// 终端排版。
    pub diagram: TermDiagram,
    /// g6 的交互配置（mermaid 为 `None`）。
    pub interaction: Option<g6::Interaction>,
    /// `autoFit` g6 图的概览（没有用户折叠覆盖、图有顶层 combo 时才有）。
    pub overview: Option<Overview>,
    /// 从派发时的画面到新图的过渡（请求带了起点时）。
    pub morph: Option<Morphed>,
}

/// `autoFit` g6 图的概览：顶层 combo（多仓库图的仓库框）全部折叠的排版。终端不能缩放，展开的图每一档都
/// 放不下块宽时显示它（G6 `autoFit: 'view'` 的对应：先看整张图的最上层，双击展开）。
pub(in crate::workspace) struct Overview {
    /// 概览的全部几档排版。
    pub diagram: TermDiagram,
    /// 概览的折叠覆盖（顶层 combo 都是 `true`）：在概览上折叠 / 展开时从它开始改。
    pub overrides: g6::Overrides,
}

impl BuiltDiagram {
    /// 全局档位所在的排版与档内序号：`0..ATTEMPT_COUNT` 是展开的图，之后是概览（没有概览时夹回展开的图）。
    ///
    /// 示例：`ATTEMPT_COUNT = 5`、有概览 -> `layer(6)` 是概览的第 1 档；`layer(2)` 是展开的第 2 档。
    fn layer(&mut self, attempt: usize) -> (&mut TermDiagram, usize) {
        let n = ::diagram::term::ATTEMPT_COUNT;
        match self.overview.as_mut() {
            Some(overview) if attempt >= n => (&mut overview.diagram, attempt - n),
            _ => (&mut self.diagram, attempt.min(n - 1)),
        }
    }

    /// 全局档位所在排版的 g6 模型（mermaid 为 `None`）。
    ///
    /// 示例：有概览、`net(ATTEMPT_COUNT)` -> 顶层 combo 都画成节点的模型；`net(0)` -> 展开的模型。
    fn net(&self, attempt: usize) -> Option<&::diagram::network::Network> {
        let diagram = match self.overview.as_ref() {
            Some(overview) if attempt >= ::diagram::term::ATTEMPT_COUNT => &overview.diagram,
            _ => &self.diagram,
        };
        match &diagram.parsed().diagram {
            ::diagram::Diagram::Network(net) => Some(net),
            _ => None,
        }
    }

    /// 全局档位上显示的图的折叠覆盖（概览各档是概览的覆盖，展开各档是 `base`）。
    ///
    /// 示例：在概览档、`base` 为空 -> 顶层 combo 都是 `true` 的覆盖；展开档 -> `base` 原样。
    fn overrides_at(&self, attempt: usize, base: &g6::Overrides) -> g6::Overrides {
        match self.overview.as_ref() {
            Some(overview) if attempt >= ::diagram::term::ATTEMPT_COUNT => {
                overview.overrides.clone()
            }
            _ => base.clone(),
        }
    }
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

/// 块为什么要重建（决定过渡的阶段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::workspace) enum Change {
    /// 同一块重写（编辑、Live Panel 更新、`file=` 文件变了）：`Cause::Data`。
    Data,
    /// 折叠了这个元素（g6 节点 / combo id）：`Cause::Collapse`，目标按新几何找。
    Collapse(String),
    /// 展开了这个元素：`Cause::Expand`，目标按旧几何找。
    Expand(String),
}

/// 过渡起点：派发构建时的画面，后台排好新图后从它建过渡。
pub(in crate::workspace) struct MorphFrom {
    /// 派发时块的几何代数（`DiagramEntry::seq`）：回来时不相等说明起点过期。
    seq: u64,
    /// 重建原因。
    change: Change,
    /// 当前画面的几何（`Animator::current`）。
    from: Geometry,
    /// 块宽度（列）：后台按它挑档，与绘制时相同。
    width: u16,
}

/// 后台建好的过渡：新图里挑中的档、它的几何与过渡。
pub(in crate::workspace) struct Morphed {
    /// 起点的几何代数。
    seq: u64,
    /// 重建原因（起点过期时 UI 线程按它重建小图的过渡）。
    change: Change,
    /// 挑中的档位。
    attempt: usize,
    /// 这一档的几何。
    geometry: Geometry,
    /// 过渡（几何没有 `motion` 或没有差异时为 `None`）。
    tween: Option<Tween>,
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
    /// 过渡起点（块画过、这次是重写 / 折叠 / 展开时）。
    pub morph: Option<MorphFrom>,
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
    // TUI 只有深色配色：没写 `theme` 的 g6 图按 G6 暗色主题解析（浅色主题的黑字在深色终端里看不见）。
    let dark = g6::Overrides {
        default_dark: true,
        ..overrides.clone()
    };
    let (parsed, interaction) = match lang {
        DiagramLang::Mermaid => (mermaid::parse(source), None),
        DiagramLang::G6 => (
            g6::parse_state(source, &g6::Limits::default(), &dark),
            Some(g6::interaction(source)),
        ),
    };
    let mut diagram = parsed.map(TermDiagram::new).map_err(text)?;
    diagram.geometry(0).map_err(text)?;
    for attempt in 1..::diagram::term::ATTEMPT_COUNT {
        let _ = diagram.geometry(attempt);
    }
    // 用户还没折叠 / 展开过（覆盖为空）时才排概览；之后折叠状态归用户的覆盖。
    let overview = if overrides.collapsed.is_empty() {
        build_overview(source, &diagram, &dark)
    } else {
        None
    };
    Ok(Box::new(BuiltDiagram {
        diagram,
        interaction,
        overview,
        morph: None,
    }))
}

/// 后台：`autoFit` g6 图的概览（[`Overview`]）——顶层 combo 全部折叠后重新解析、排好全部几档。
/// 不是 g6 图、没有 `autoFit`、没有顶层 combo、或概览排不出时为 `None`。
///
/// 示例：两个仓库 combo 的 autoFit 图 -> 覆盖 `{repo:a: true, repo:b: true}` 的概览；没有 combo 的图 -> `None`。
fn build_overview(source: &str, expanded: &TermDiagram, dark: &g6::Overrides) -> Option<Overview> {
    let ::diagram::Diagram::Network(net) = &expanded.parsed().diagram else {
        return None;
    };
    if !net.canvas.auto_fit {
        return None;
    }
    let collapsed: HashMap<String, bool> = net
        .combos
        .iter()
        .filter(|combo| combo.parent.is_none())
        .map(|combo| (combo.id.clone(), true))
        .collect();
    if collapsed.is_empty() {
        return None;
    }
    let overrides = g6::Overrides {
        collapsed,
        ..g6::Overrides::default()
    };
    let parsed = g6::parse_state(
        source,
        &g6::Limits::default(),
        &g6::Overrides {
            collapsed: overrides.collapsed.clone(),
            ..dark.clone()
        },
    )
    .ok()?;
    let mut diagram = TermDiagram::new(parsed);
    diagram.geometry(0).ok()?;
    for attempt in 1..::diagram::term::ATTEMPT_COUNT {
        let _ = diagram.geometry(attempt);
    }
    Some(Overview { diagram, overrides })
}

/// 后台：先解析 `file=`（同步 IO），再 [`build_lang`]；请求带了过渡起点时接着建过渡（[`build_morph`]）。
/// 返回结果与读过的文件。
///
/// 示例：`mermaid file=d/a.mmd` + `origin` -> 读文件构建；Live Panel（`origin = None`）-> 与 chart 相同的错误。
pub(in crate::workspace) fn build_diagram_resolved(
    request: DiagramRequest,
    origin: Option<&Origin>,
) -> (DiagramBuild, Vec<Dep>) {
    let build = |text: &str| build_lang(request.lang, text, &request.overrides);
    let (result, deps) =
        match termchart::source::resolve_file_block(&request.source, &request.info, origin) {
            None => (build(&request.source), Vec::new()),
            Some(resolution) => (
                resolution.result.and_then(|text| build(&text)),
                resolution.deps,
            ),
        };
    let result = result.map(|mut built| {
        if let Some(from) = request.morph {
            built.morph = build_morph(&mut built, from);
        }
        built
    });
    (result, deps)
}

/// 后台：按起点的块宽度挑新图的档（与绘制同规则），从起点画面建到这一档的过渡。
///
/// 示例：mermaid 加了一个节点、宽 100 -> `Some(Morphed { attempt: 0, tween: Some(..), .. })`；新图排不出 -> `None`。
fn build_morph(built: &mut BuiltDiagram, from: MorphFrom) -> Option<Morphed> {
    let (attempt, _, _) = pick(&sizes_of(built), from.width)?;
    let (diagram, local) = built.layer(attempt);
    let geometry = diagram.geometry(local).ok()?.clone();
    let cause = cause_of(&from.change, &from.from, &geometry);
    let tween = vizshape::tween::tween(&from.from, &geometry, cause, tanim::TERM_TWEEN);
    Some(Morphed {
        seq: from.seq,
        change: from.change,
        attempt,
        geometry,
        tween,
    })
}

/// 重建原因 -> 过渡阶段：折叠的目标按新几何找、展开的按旧几何找；找不到元素时按数据变化。
///
/// 示例：`Collapse("ui")`、新几何里 `ui` 是 `Node(1)` -> `Cause::Collapse { target: Node(1) }`；`Data` -> `Cause::Data`。
fn cause_of(change: &Change, from: &Geometry, to: &Geometry) -> Cause {
    match change {
        Change::Data => None,
        Change::Collapse(id) => tanim::role_of(to, id).map(|target| Cause::Collapse { target }),
        Change::Expand(id) => tanim::role_of(from, id).map(|target| Cause::Expand { target }),
    }
    .unwrap_or(Cause::Data)
}

/// 一张图各档排版的尺寸与挑档规则。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Sizes {
    /// 各档的字符格尺寸（列，行），失败的档为 `None`；有概览时概览各档接在展开各档之后。
    attempts: Vec<Option<(u16, u16)>>,
    /// G6 `autoFit`：开始时适应画布。终端不能缩放：都放不下时取最窄的一档（最接近适应），而不是第一档。
    auto_fit: bool,
}

/// 各档排版的字符格尺寸与 `autoFit`（有概览时概览各档接在后面）。
///
/// 示例：五档都成功的 g6 图（带 `"autoFit": "view"`）->
/// `Sizes { attempts: [Some((60, 12)), Some((48, 12)), ..], auto_fit: true }`；带概览 -> 十档，后五档更窄。
fn sizes_of(built: &mut BuiltDiagram) -> Sizes {
    let n = ::diagram::term::ATTEMPT_COUNT;
    let count = if built.overview.is_some() { 2 * n } else { n };
    let attempts = (0..count)
        .map(|i| {
            let (diagram, local) = built.layer(i);
            diagram.geometry(local).ok().map(|g| {
                let (w, h) = termdiagram::render::grid_size(g);
                (
                    u16::try_from(w).unwrap_or(u16::MAX),
                    u16::try_from(h).unwrap_or(u16::MAX),
                )
            })
        })
        .collect();
    let auto_fit = built.net(0).is_some_and(|net| net.canvas.auto_fit);
    Sizes { attempts, auto_fit }
}

/// 几何首次显示时要不要播 enter（`motion.initial_enter`）。示例：g6 图 -> `true`；mermaid 图 -> `false`。
fn initial_enter(built: &mut BuiltDiagram) -> bool {
    built
        .diagram
        .geometry(0)
        .ok()
        .and_then(|g| g.motion.as_ref())
        .is_some_and(|m| m.initial_enter)
}

/// 折叠 / 展开了哪个元素（`toggle_collapse` 之后调用，按覆盖里的新值判断方向）。
///
/// 示例：节点 `ui` 的覆盖变成 `true` -> `Some(Collapse("ui"))`；变成 `false` -> `Some(Expand("ui"))`；边、图例项 -> `None`。
fn fold_change(
    net: &::diagram::network::Network,
    e: Elem,
    overrides: &g6::Overrides,
) -> Option<Change> {
    let id = match e {
        Elem::Combo(c) => &net.combos.get(c)?.id,
        Elem::Node(i) => &net.nodes.get(i)?.id,
        Elem::Edge(_) | Elem::Legend(_) => return None,
    };
    Some(if overrides.collapsed.get(id).copied().unwrap_or(false) {
        Change::Collapse(id.clone())
    } else {
        Change::Expand(id.clone())
    })
}

/// 派发后台构建（`requests` 来自 [`DiagramBlocks::take_requests`]，带所属工作台与 `file=` 的解析起点）。
pub(in crate::workspace) fn spawn_diagram_builds(
    app: &WorkspaceApp,
    requests: Vec<(String, DiagramRequest, Option<Origin>)>,
) {
    for (workbench, request, origin) in requests {
        let tx = app.app_event_tx.clone();
        let id = request.id;
        gsdv_core::task::spawn_on(&app.ctl.workspace.background_runtime, async move {
            let (result, deps) = gsdv_core::task::spawn_blocking(move || {
                build_diagram_resolved(request, origin.as_ref())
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

/// 浏览选项：方向键横向 8 列（与原来的横向滚动步长相同）、纵向 2 行。小地图：`m` 切换（`toggled`）；写了 G6
/// `minimap` 插件的块默认打开，尺寸、角与写明的颜色按插件（[`tview::g6_minimap_options`]）。The names of a
/// sequence diagram stay at the top only over the full screen (see [`FigureWindow`]).
///
/// 示例：`view_options(false, None).minimap` -> `false`；插件、没按 `m` -> `true`；插件、按过 `m` -> `false`。
fn view_options(toggled: bool, plugin: Option<&vizcomp::minimap_plugin::Plugin>) -> tview::Options {
    let base = tview::Options::default();
    tview::Options {
        key_cols: 8,
        minimap: plugin.is_some() != toggled,
        minimap_options: plugin.map_or(base.minimap_options, |p| {
            tview::g6_minimap_options(&base.minimap_options, p)
        }),
        frozen_header: false,
        ..base
    }
}

/// How a figure stands in its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FigureWindow {
    /// The most rows its window has.
    rows: u16,
    /// Alone over the whole screen: the participants of a sequence diagram stay at its top. In a
    /// text or panel the figure moves as one picture.
    full: bool,
}

impl FigureWindow {
    /// 块视口最多占多少行：预览可见行数的四分之三（至少 8 行），留出上下文让人知道这是页面里的一幅图，
    /// 页面也还能滚动。全屏（`full`）时用满，只留一行浏览提示。
    ///
    /// 示例：预览 40 行 -> 30，全屏 -> 39；预览 6 行 -> 8。
    pub(super) fn of(viewport_rows: u16, full: bool) -> Self {
        let rows = match full {
            true => viewport_rows.saturating_sub(1).max(1),
            false => (viewport_rows.saturating_mul(3) / 4).max(8),
        };
        Self { rows, full }
    }

    /// The rows a figure of `height` rows gets for itself, and whether it is browsed there, with one
    /// more row for the hint. One that is whole in the hint's row needs no hint. `fits`: it is no
    /// wider than its block. Example: at most 30 rows: 30 -> (30, false); 31 -> (31, false); 32 ->
    /// (30, true); 12, too wide -> (12, true).
    fn place(self, height: u16, fits: bool) -> (u16, bool) {
        if fits && height <= self.rows.saturating_add(1) {
            return (height.max(1), false);
        }
        (height.clamp(1, self.rows.max(1)), true)
    }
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
    /// 按下后没移动就松开、单击另有用处（正文里单击是全屏）：放开指针，不选中。
    Cancel,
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
    /// 新图的交互状态（没有覆盖、没有浏览状态）。示例：`GraphEntry::new(interaction).browse.is_none()`。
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

    /// 行为（没写 `behaviors` 时用浏览默认；图例的 `trigger` 跟着 legend 插件）。
    /// 示例：没写 -> 单击选中、悬停高亮邻居、双击折叠。
    fn behaviors(&self) -> Behaviors {
        self.interaction.effective()
    }
}

/// 块的内容。
enum Body {
    /// 等待后台构建。
    Pending,
    /// 排好的图。
    Ready {
        /// 全部几档排版。
        diagram: Box<BuiltDiagram>,
        /// 各档排版的字符格尺寸（失败的档为 `None`）。
        sizes: Sizes,
    },
    /// 错误框正文。
    Failed(String),
}

/// 正在显示的一档排版与它的动画器。
struct Raster {
    /// 档位。
    attempt: usize,
    /// 动画器：目标几何、目标画布、进行中的过渡与循环动效。
    animator: Animator,
    /// 时序图参与者行 `[起, 止)`（冻结表头用，按目标几何）。
    header: Option<(usize, usize)>,
    /// 图的起点（第一个节点 / 参与者，格），初始视图横向对准它。
    start: Option<(f64, f64)>,
}

impl Raster {
    /// 静态包装一档几何（不播动画）。示例：`Raster::new(0, geom).animator.transitioning(now) == false`。
    fn new(attempt: usize, geom: Geometry) -> Self {
        Self {
            attempt,
            header: tview::header_rows(&geom),
            start: vizcomp::pan_zoom::start_point(&geom),
            animator: Animator::new(geom, diagram_theme()),
        }
    }

    /// 换成新几何并按 `tween` 过渡（`None` 直接换）。返回是否开始了过渡。
    ///
    /// 示例：后台建好的 `Morphed` -> `retarget(m.attempt, m.geometry, m.tween, now) == true`。
    fn retarget(
        &mut self,
        attempt: usize,
        geom: Geometry,
        tween: Option<Tween>,
        now: Instant,
    ) -> bool {
        self.attempt = attempt;
        self.header = tview::header_rows(&geom);
        self.start = vizcomp::pan_zoom::start_point(&geom);
        self.animator.set_tween(geom, tween, now)
    }

    /// 后台过渡的起点过期时：新旧几何都是小图（[`SYNC_TWEEN_PRIMS`] 以内）就在 UI 线程从当前画面重建过渡；
    /// 大图不建，返回 `false`（宿主直接换成新图）。
    ///
    /// 示例：20 个图元的 mermaid 图、`Change::Data` -> `true`（开始过渡）；5000 节点的图 -> `false`。
    fn retarget_sync(
        &mut self,
        built: &mut BuiltDiagram,
        sizes: &Sizes,
        width: u16,
        change: &Change,
        now: Instant,
    ) -> bool {
        let Some((attempt, _, _)) = pick(sizes, width) else {
            return false;
        };
        let (diagram, local) = built.layer(attempt);
        let Ok(geom) = diagram.geometry(local) else {
            return false;
        };
        if geom.prims.len() > SYNC_TWEEN_PRIMS
            || self.animator.target().prims.len() > SYNC_TWEEN_PRIMS
        {
            return false;
        }
        let geom = geom.clone();
        let from = self.animator.current(now);
        let cause = cause_of(change, &from, &geom);
        let tween = vizshape::tween::tween(&from, &geom, cause, tanim::TERM_TWEEN);
        self.retarget(attempt, geom, tween, now);
        true
    }
}

/// 一个图块。
pub(super) struct DiagramEntry {
    /// 块内源码。
    source: Arc<str>,
    /// 围栏 info。
    info: Arc<str>,
    /// 语言。
    lang: DiagramLang,
    /// g6 的交互状态（mermaid 为 `None`）。
    graph: Option<GraphEntry>,
    /// 内容。
    body: Body,
    /// 已派发后台构建。
    requested: bool,
    /// 下一次派发构建的原因（重写 / 折叠 / 展开；首次构建为 `None`）：决定过渡阶段。
    change: Option<Change>,
    /// 正在显示的排版与动画器（画过一次之后才有）。
    raster: Option<Raster>,
    /// 几何代数：动画器换了几何（新结果、换档）就加一，后台过渡的起点据此判断是否过期。
    seq: u64,
    /// 等块出现在屏幕上再播 enter（g6 首次显示）。
    enter_pending: bool,
    /// 上一帧画出了这个块（只为可见块安排动画唤醒）。
    visible: bool,
    /// 上次绘制的块宽度（列）：后台建过渡时按它挑档。
    width: u16,
    /// 浏览状态（图比视口大、画过一次之后才有）。
    browse: Option<Browse>,
    /// 上次绘制的视口（列，行）：输入按它迁移。
    viewport: (u16, u16),
    /// 按过 `m` 的奇偶：小地图的显示是"插件默认 XOR 它"（没写 G6 minimap 插件时默认关）。
    minimap: bool,
}

impl DiagramEntry {
    /// 新块：等待构建。示例：`DiagramEntry::new("graph TD\nA-->B".into(), "mermaid".into())`。
    fn new(source: Arc<str>, info: Arc<str>) -> Self {
        Self {
            lang: DiagramLang::of_fence(&info).unwrap_or(DiagramLang::Mermaid),
            graph: None,
            source,
            info,
            body: Body::Pending,
            requested: false,
            change: None,
            raster: None,
            seq: 0,
            enter_pending: false,
            visible: false,
            width: 0,
            browse: None,
            viewport: (0, 0),
            minimap: false,
        }
    }
}

/// 挑排版：第一档放得下的；都放不下时取第一档（正常间距，交给浏览，与 `TermDiagram::render` 同规则），
/// 带 G6 `autoFit` 的图取最窄的一档（终端不能缩放，最窄的最接近适应画布），再交给浏览。概览各档排在展开
/// 各档之后：展开的图有一档放得下就用它，都放不下才轮到概览（概览更窄）。
///
/// 示例：档宽 `[120, 90, 70]`、宽 100 -> 第 1 档（放得下）；宽 50 -> 第 0 档（`fits = false`）；
/// 宽 50 且 `autoFit` -> 第 2 档（`fits = false`）。
fn pick(sizes: &Sizes, width: u16) -> Option<(usize, (u16, u16), bool)> {
    let available = || {
        sizes
            .attempts
            .iter()
            .enumerate()
            .filter_map(|(i, size)| size.map(|size| (i, size)))
    };
    if let Some((i, size)) = available().find(|(_, size)| size.0 <= width) {
        return Some((i, size, true));
    }
    let (i, size) = if sizes.auto_fit {
        // 同宽时取靠前的（间距更舒展）。
        available().min_by_key(|(i, size)| (size.0, *i))?
    } else {
        available().next()?
    };
    Some((i, size, false))
}

/// 一个工作台里的全部图块。
#[derive(Default)]
pub(super) struct DiagramBlocks {
    /// 文档顺序的块标识。
    order: Vec<u64>,
    /// 标识 -> 块。
    entries: HashMap<u64, DiagramEntry>,
}

impl DiagramBlocks {
    /// 按文档里的围栏块同步：新块等待构建，消失的丢弃；内容被改动的块按 [`markdoc::fence::pair_blocks`] 认回旧块，沿用旧图、
    /// 浏览状态与动画器直到新结果到达（编辑时不闪），新结果从当前画面过渡过去。返回块集合是否变化。
    pub(super) fn sync(&mut self, sources: &[markdoc::fence::FencedSource]) -> bool {
        let blocks: Vec<_> = sources
            .iter()
            .filter(|block| is_diagram_fence(&block.info))
            .collect();
        let order: Vec<u64> = blocks.iter().map(|block| block.id).collect();
        if order == self.order {
            return false;
        }
        let lang_of = |info: &str| DiagramLang::of_fence(info).unwrap_or(DiagramLang::Mermaid);
        let old: Vec<(u64, DiagramLang)> = self
            .order
            .iter()
            .filter_map(|id| Some((*id, self.entries.get(id)?.lang)))
            .collect();
        let new: Vec<(u64, DiagramLang)> = blocks
            .iter()
            .map(|block| (block.id, lang_of(&block.info)))
            .collect();
        let pairs: HashMap<u64, u64> = markdoc::fence::pair_blocks(&old, &new)
            .into_iter()
            .collect();
        for block in blocks {
            if self.entries.contains_key(&block.id) {
                continue;
            }
            let source: Arc<str> = Arc::from(block.source.as_str());
            let info: Arc<str> = Arc::from(block.info.trim());
            let replaced = pairs
                .get(&block.id)
                .and_then(|old| self.entries.remove(old));
            let entry = match replaced {
                Some(mut entry) => {
                    // 内容变了：g6 的折叠覆盖与选中作废（元素可能变了），浏览位置随新图重建；画面从当前帧过渡。
                    entry.graph = None;
                    entry.source = source;
                    entry.info = info;
                    entry.requested = false;
                    entry.change = Some(Change::Data);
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

    /// 块引用的文件变了：沿用旧图，重新派发构建（结果从当前画面过渡）。块已消失时返回 `false`。
    pub(super) fn files_changed(&mut self, id: u64) -> bool {
        self.entries
            .get_mut(&id)
            .map(|entry| {
                entry.requested = false;
                entry.change = Some(Change::Data);
            })
            .is_some()
    }

    /// 取出尚未派发的构建请求。画过的块带上过渡起点（当前画面），后台排好新图后一起建过渡。
    pub(super) fn take_requests(&mut self) -> Vec<DiagramRequest> {
        let now = Instant::now();
        let mut out = Vec::new();
        for id in &self.order {
            if let Some(entry) = self.entries.get_mut(id)
                && !entry.requested
            {
                entry.requested = true;
                let morph = match (entry.change.take(), entry.raster.as_ref(), &entry.body) {
                    (Some(change), Some(raster), Body::Ready { .. }) => Some(MorphFrom {
                        seq: entry.seq,
                        change,
                        from: raster.animator.current(now),
                        width: entry.width,
                    }),
                    _ => None,
                };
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
                    morph,
                });
            }
        }
        out
    }

    /// 换入后台结果；块已消失时丢弃。带了过渡且起点没过期时从当前画面过渡到新图（`now` 起计时），
    /// 过期时小图在这里重建过渡、大图直接换；首次显示的 g6 图等出现在屏幕上再播 enter。
    /// 返回块高度是否可能变化。
    pub(super) fn apply_built(&mut self, id: u64, result: DiagramBuild, now: Instant) -> bool {
        let Some(entry) = self.entries.get_mut(&id) else {
            return false;
        };
        let mut built = match result {
            Ok(built) => built,
            Err(message) => {
                entry.body = Body::Failed(message);
                entry.raster = None;
                entry.enter_pending = false;
                entry.seq += 1;
                return true;
            }
        };
        built.diagram.set_theme(diagram_theme());
        if let Some(overview) = built.overview.as_mut() {
            overview.diagram.set_theme(diagram_theme());
        }
        let sizes = sizes_of(&mut built);
        if let Some(interaction) = built.interaction.clone() {
            // 新结果（首次、折叠 / 展开后、文件改了）：交互状态按新图重建，折叠覆盖保留；视图与选中 / 光标
            // 按元素 id 接到新图上（旧图取正在显示的档，新图取按同一块宽度会挑的档：展开的图或概览）。
            let old = entry.graph.take();
            let shown = entry.raster.as_ref().map_or(0, |raster| raster.attempt);
            let next = pick(&sizes, entry.width).map_or(0, |(attempt, _, _)| attempt);
            let carry = match (&entry.body, old.as_ref().and_then(|g| g.browse.as_ref())) {
                (Body::Ready { diagram, .. }, Some(gb)) => {
                    match (diagram.net(shown).cloned(), built.net(next).cloned()) {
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
                                // 被点的图例项按分类名接上（折叠可能让分类消失、下标前移）。
                                legend: gb
                                    .state
                                    .legend
                                    .iter()
                                    .filter_map(|k| g6::migrate_legend(&from, &to, *k))
                                    .collect(),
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
        let first = entry.raster.is_none();
        let morphed = match (entry.raster.as_mut(), built.morph.take()) {
            (Some(raster), Some(m)) if m.seq == entry.seq => {
                raster.retarget(m.attempt, m.geometry, m.tween, now);
                true
            }
            (Some(raster), Some(m)) => {
                raster.retarget_sync(&mut built, &sizes, entry.width, &m.change, now)
            }
            _ => false,
        };
        // 动画器换了几何（或马上要按新档重建）：之前派发的过渡起点都作废。
        entry.seq += 1;
        if morphed {
            // 画布尺寸可能变了：浏览视图夹回新画布（g6 的浏览状态随新交互状态重建）。
            if let (Some(raster), Some(browse)) = (entry.raster.as_ref(), entry.browse.as_mut()) {
                browse.resize(raster.animator.grid(), entry.viewport);
            }
        } else {
            entry.raster = None;
            entry.enter_pending = first && initial_enter(&mut built);
        }
        entry.body = Body::Ready {
            diagram: built,
            sizes,
        };
        true
    }

    /// 测量：块在 `width` 列宽、页面里的窗口是 `window` 时占的行数（图比窗口大时加一行提示）。
    ///
    /// 示例：图 60×12、宽 100、上限 30 -> 12；图 60×80 -> 31（30 行视口 + 提示）。
    pub(super) fn rows(&self, id: u64, width: u16, window: FigureWindow) -> u16 {
        match self.entries.get(&id).map(|entry| &entry.body) {
            Some(Body::Failed(message)) => {
                u16::try_from(titled_error_box(&self.error_title(id), message, width).len())
                    .unwrap_or(u16::MAX)
            }
            Some(Body::Ready { sizes, .. }) => match pick(sizes, width) {
                Some((_, (_, h), fits)) => {
                    let (rows, browsing) = window.place(h, fits);
                    rows + u16::from(browsing)
                }
                None => 1,
            },
            // 等待构建：占一行，结果到达后重新测量。
            Some(Body::Pending) | None => 1,
        }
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

    /// Info string and source of block `id`, e.g. ("g6", "{\"data\": …").
    pub(super) fn figure(&self, id: u64) -> Option<(String, String)> {
        let entry = self.entries.get(&id)?;
        Some((entry.info.to_string(), entry.source.to_string()))
    }

    /// Whether the mouse button went down on the minimap of block `id`: such a click moves the view.
    pub(super) fn on_minimap(&self, id: u64) -> bool {
        self.entries.get(&id).is_some_and(|entry| {
            let graph = entry.graph.as_ref().and_then(|graph| graph.browse.as_ref());
            let browse = graph.map(|graph| &graph.browse).or(entry.browse.as_ref());
            browse.is_some_and(Browse::pressed_on_minimap)
        })
    }

    /// Whether block `id` is a diagram (not an error box or one still being built).
    pub(super) fn drawn(&self, id: u64) -> bool {
        let entry = self.entries.get(&id);
        entry.is_some_and(|entry| matches!(entry.body, Body::Ready { .. }))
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
        let grid = raster.animator.grid();
        match input {
            DiagramInput::ToggleMinimap => {
                entry.minimap = !entry.minimap;
                true
            }
            DiagramInput::View(ev) => {
                browse.apply(grid, entry.viewport, ev, &view_options(entry.minimap, None))
            }
            DiagramInput::Escape | DiagramInput::Cancel => browse.apply(
                grid,
                entry.viewport,
                tview::Input::Release,
                &view_options(entry.minimap, None),
            ),
            DiagramInput::Hover(..) | DiagramInput::Leave | DiagramInput::Graph(_) => false,
        }
    }

    /// 新一帧开始前清可见标记（绘制时重新标记）。
    pub(super) fn begin_frame(&mut self) {
        for entry in self.entries.values_mut() {
            entry.visible = false;
        }
    }

    /// 可见块里最早的动画帧时间（过渡 16 ms、循环动效 33 ms 一帧；不可见、没有动画时 `None`）。
    ///
    /// 示例：可见块有流动的边 -> `Some(now + 33ms)`；同一块滚出视口 -> `None`。
    pub(super) fn next_frame(&self, now: Instant) -> Option<Instant> {
        self.entries
            .values()
            .filter_map(|entry| {
                let visible = entry.visible && !entry.enter_pending;
                entry.raster.as_ref()?.animator.next_frame(now, visible)
            })
            .min()
    }

    /// 可见块是否在动（过渡还没画到最后一帧，或有循环动效）：需要再出一帧。
    ///
    /// 只安排唤醒不够：唤醒后没有标脏会跳过出帧。示例：过渡刚结束、还没画终帧 -> `true`。
    pub(super) fn animating(&self) -> bool {
        self.entries.values().any(|entry| {
            entry.visible
                && entry.raster.as_ref().is_some_and(|raster| {
                    raster.animator.transition().is_some() || raster.animator.looping()
                })
        })
    }

    /// 上一帧出现在屏幕上、还没播 enter 的块从现在开始播。返回是否有块开始。
    ///
    /// 在 `batch_end` 调用（绘制路径不碰动画时钟）；等待的那一帧块内留空。
    pub(super) fn start_visible_enters(&mut self, now: Instant) -> bool {
        let mut started = false;
        for entry in self.entries.values_mut() {
            if entry.visible
                && entry.enter_pending
                && let Some(raster) = entry.raster.as_mut()
            {
                raster.animator.enter(now);
                entry.enter_pending = false;
                started = true;
            }
        }
        started
    }

    /// 画块的可见部分：`area` 是屏幕上的可见矩形，`skip` 是顶部滚出的行数，`width` 是块宽度，
    /// `window` 是图在页面里的窗口，`now` 是这一帧的动画时刻。返回可交互区域（图比视口大时）。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &mut self,
        lines: &mut [RenderLine],
        id: u64,
        area: TuiRect,
        skip: u16,
        width: u16,
        window: FigureWindow,
        focused: bool,
        now: Instant,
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
                entry.width = width;
                if entry.raster.as_ref().is_none_or(|r| r.attempt != attempt) {
                    let (layer, local) = diagram.layer(attempt);
                    let geom = layer.geometry(local).ok()?.clone();
                    entry.raster = Some(Raster::new(attempt, geom));
                    // 换了档位（宽度变了、新结果）：坐标系变了，重新初始化视图；派发中的过渡起点作废。
                    entry.seq += 1;
                    entry.browse = None;
                    if let Some(graph) = entry.graph.as_mut() {
                        graph.browse = None;
                        graph.press = None;
                    }
                }
                entry.visible = area.height > 0;
                if entry.enter_pending {
                    // 等 `batch_end` 开始 enter：这一帧块内留空（背景已铺好）。
                    return None;
                }
                let raster = entry.raster.as_mut()?;
                let vw = area.width.min(width);
                let (vh, browsing) = window.place(h, fits);
                if let Some(graph) = entry.graph.as_mut() {
                    // g6：总是可交互（放得下时视口就是整张图）。
                    // 树图可折叠；折叠着的节点可展开（命中索引按它们判断双击 / `c` 的含义）。
                    let (trees, folded) = diagram.net(attempt).map_or((false, Vec::new()), |net| {
                        (g6::collapsible_trees(net), net.folded.clone())
                    });
                    let viewport = if browsing { (vw, vh) } else { (w.min(vw), h) };
                    let pad = (vw - viewport.0.min(vw)) / 2;
                    let grid = raster.animator.grid();
                    match graph.browse.as_mut() {
                        None => {
                            let mut gb = GraphBrowse::new(
                                grid,
                                raster.animator.target(),
                                viewport,
                                graph.behaviors(),
                                trees,
                            );
                            gb.index.folded = folded;
                            if let Some((view, state)) = graph.carry.take() {
                                gb.browse.view = view;
                                gb.browse.resize(grid, viewport);
                                gb.state = state;
                            }
                            graph.browse = Some(gb);
                        }
                        Some(gb) if entry.viewport != viewport => {
                            gb.browse.resize(grid, viewport);
                        }
                        Some(_) => {}
                    }
                    entry.viewport = viewport;
                    let gb = graph.browse.as_ref()?;
                    // 过渡中画插值帧；交互上色按目标几何（坐标系一开始就是终点的）。
                    let mut painted = raster.animator.paint(
                        now,
                        &gb.browse.view,
                        viewport,
                        raster.header,
                        &tview::Options {
                            frozen_header: window.full,
                            ..view_options(
                                entry.minimap,
                                graph.interaction.plugins.minimap.as_ref(),
                            )
                        },
                    );
                    tinteract::decorate(
                        &mut painted,
                        gb.offset(),
                        raster.animator.target(),
                        &gb.state,
                    );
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
                            draw_hint(lines, (area.x, y), &clip_text(&hint, vw), focused);
                        }
                    }
                    return Some(TuiRect {
                        x: area.x + pad,
                        y: area.y,
                        width: viewport.0,
                        height: area.height,
                    });
                }
                if !browsing {
                    // 放得下：居中（与 GUI 一致），不浏览；每帧按动画时刻画整张图。
                    entry.browse = None;
                    let pad = (vw - w.min(vw)) / 2;
                    let painted = raster.animator.draw_window(now, (0, 0), (w.min(vw), h));
                    for row in 0..area.height {
                        let r = skip + row;
                        if r < h {
                            draw_grid_row(
                                lines,
                                &painted,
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
                let grid = raster.animator.grid();
                match entry.browse.as_mut() {
                    None => entry.browse = Some(Browse::new(grid, viewport, raster.start)),
                    Some(browse) if entry.viewport != viewport => {
                        browse.resize(grid, viewport);
                    }
                    Some(_) => {}
                }
                entry.viewport = viewport;
                let browse = entry.browse.as_ref()?;
                let painted = raster.animator.paint(
                    now,
                    &browse.view,
                    viewport,
                    raster.header,
                    &tview::Options {
                        frozen_header: window.full,
                        ..view_options(entry.minimap, None)
                    },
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
                        draw_hint(lines, (area.x, y), &clip_text(&hint, vw), focused);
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

    /// 块的动画器在 `now` 是否在过渡中（测试用）。
    #[cfg(test)]
    pub(super) fn transitioning(&self, id: u64, now: Instant) -> bool {
        self.entries
            .get(&id)
            .and_then(|entry| entry.raster.as_ref())
            .is_some_and(|raster| raster.animator.transitioning(now))
    }

    /// 块是否在等出现在屏幕上再播 enter（测试用）。
    #[cfg(test)]
    pub(super) fn enter_pending(&self, id: u64) -> bool {
        self.entries
            .get(&id)
            .is_some_and(|entry| entry.enter_pending)
    }

    /// 块的错误框标题（没有这个块时是内联源码的标题）。
    fn error_title(&self, id: u64) -> String {
        match self.entries.get(&id) {
            Some(entry) => error_title(entry.lang, &entry.info),
            None => error_title(DiagramLang::Mermaid, "mermaid"),
        }
    }
}

/// 浏览提示行：有焦点时白字蓝底，否则弱化色。示例：`draw_hint(lines, (0, 5), " ◂▸ 1–30/120 · drag ", false)`。
fn draw_hint(lines: &mut [RenderLine], (x, y): (u16, u16), hint: &str, focused: bool) {
    let palette = tui_markdown_palette();
    let (fg, bg) = if focused {
        ((255, 255, 255), (37, 99, 235))
    } else {
        (palette.muted, palette.background)
    };
    styled_overlay_text(lines, y, x, hint, fg, bg, false);
}

/// g6 块的输入：浏览输入照常（拖动平移），按下后没移动就松开算单击（选中；400ms 内同一格再点一次是双击：
/// 折叠 / 展开），悬停高亮，图操作键交给状态机，Esc 清空选中并松开拖动。折叠 / 展开记下覆盖与过渡原因、
/// 作废已派发的构建，`batch_end` 取请求在后台重排。返回是否需要重画。
///
/// 示例：在节点上按下、松开 -> 选中它，`true`；再在同一格按下、松开 -> 折叠，下一次 `take_requests` 带覆盖。
fn handle_graph(entry: &mut DiagramEntry, input: DiagramInput) -> bool {
    let (Some(raster), Some(graph)) = (entry.raster.as_ref(), entry.graph.as_mut()) else {
        return false;
    };
    let Some(gb) = graph.browse.as_mut() else {
        return false;
    };
    let opts = view_options(entry.minimap, graph.interaction.plugins.minimap.as_ref());
    let viewport = entry.viewport;
    let grid = raster.animator.grid();
    let graph_input = |gb: &mut GraphBrowse, ev: GraphInput| gb.apply(grid, viewport, ev, &opts);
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
            // 按在小地图上的单击只移动视图，不点到小地图下面的元素。
            let on_map = gb.browse.pressed_on_minimap();
            let (mut redraw, mut actions) =
                graph_input(gb, GraphInput::View(tview::Input::Release));
            if let Some((at, false)) = graph.press.take()
                && !on_map
            {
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
        // 离开走状态机：清掉悬停与 active，悬停触发的图例也恢复。
        DiagramInput::Leave => graph_input(gb, GraphInput::Leave),
        DiagramInput::Graph(key) => graph_input(gb, GraphInput::Key(key)),
        DiagramInput::Cancel => {
            graph.press = None;
            graph_input(gb, GraphInput::View(tview::Input::Release))
        }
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
        // 在显示的那份图上折叠 / 展开：概览上从概览的折叠状态（顶层 combo 全折叠）开始改，之后不再排概览。
        let shown = raster.attempt;
        let mut overrides = diagram.overrides_at(shown, &graph.overrides);
        if let Some(net) = diagram.net(shown)
            && g6::toggle_collapse(net, e, &mut overrides)
        {
            graph.overrides = overrides;
            // 带覆盖重排（后台）；结果到达前照常显示旧图，到达后按折叠 / 展开过渡。
            entry.change = fold_change(net, e, &graph.overrides).or(Some(Change::Data));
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

/// 浏览提示：可见范围（溢出的方向）与操作。没有焦点时提示拖动与右上角的键盘模式徽标，有焦点时列出按键。
///
/// 示例：宽图、没焦点 -> ` ◂▸ 1–30/120 · drag · keys ↗ `；有焦点 -> ` ◂▸ 9–38/120 · Esc · ←→↑↓ hjkl … `。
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
        format!(" {span} · drag · keys ↗ ")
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
