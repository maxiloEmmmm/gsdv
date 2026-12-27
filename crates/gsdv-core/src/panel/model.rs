//! Live Panel 运行时模型：每个 workspace 一组面板，块树 + 每块有界缓冲。
//!
//! 只做内存合并（AppEvent drain 里调用），与渲染后端无关：TUI 与 GUI 读同一份状态。
//! 需要慢工作（读文件、解码图片）时返回 [`PanelWork`]，由 app 派发到后台，结果再以事件回来。

use super::measure::{self, BlockMeasure};
use super::protocol::{
    AppendData, Block, BlockData, BlockKind, InsertAnchor, PanelEvent, PanelLayout, PanelOp,
    RunState, StepItem, display_text, split_block_object, table_row,
};
use crate::data::AppLanguage;
use crate::i18n;
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// 事件被拒绝：错误消息 + 可选提示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyError {
    pub message: String,
    pub hint: Option<String>,
}

/// 资源上限：每块缓冲、每 workspace 面板数等。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelLimits {
    pub max_panels: usize,
    pub max_blocks: usize,
    pub max_log_lines: usize,
    pub max_line_chars: usize,
    pub max_chart_rows: usize,
    pub default_chart_window: usize,
    pub max_table_rows: usize,
    pub max_steps: usize,
    pub max_md_bytes: usize,
}

impl Default for PanelLimits {
    fn default() -> Self {
        Self {
            max_panels: 8,
            max_blocks: 256,
            max_log_lines: 2000,
            max_line_chars: 2000,
            max_chart_rows: 5000,
            default_chart_window: 600,
            max_table_rows: 1000,
            max_steps: 500,
            max_md_bytes: 512 * 1024,
        }
    }
}

/// 面板生命周期。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lifecycle {
    /// 有生产者连接，或单次命令打开后尚未结束。
    Live,
    /// 生产者正常结束。
    Ended,
    /// 生产者异常断开（watch 被杀、崩溃）。
    Interrupted,
    /// 只被单次命令（`gsdv panel open/set ...`）写过：静态内容，不显示运行中、不需要计时。
    Static,
}

/// 需要派发到后台的慢工作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelWork {
    /// 监听 Markdown 文件并把内容送回 `apply_file_text`。
    WatchFile { panel: String, path: PathBuf },
    /// 停止监听面板的全部文件（面板关闭）。
    UnwatchPanel { panel: String },
    /// 停止监听单个文件（块被替换 / 删除后不再引用）。
    UnwatchFile { panel: String, path: PathBuf },
    /// 释放 data URL 图片（纹理 + 私有目录里的落盘文件）。`PanelHost` 会过滤仍被引用的。
    ReleaseImage { path: PathBuf },
    /// 解码本地图片。
    LoadImage { path: PathBuf },
    /// data URL 写入临时文件后解码。
    MaterializeImage { data: String, path: PathBuf },
    /// 后台整篇解析 md 测固有宽度，结果送回 `apply_markdown_measure`（`rev` 是块当时的版本）。
    MeasureMarkdown {
        panel: String,
        rev: u64,
        text: String,
    },
}

/// 块的有界缓冲。
#[derive(Debug, Clone, PartialEq, Default)]
pub enum BlockBuffer {
    #[default]
    None,
    Log(VecDeque<String>),
    Chart(ChartRows),
    Table(VecDeque<Vec<String>>),
}

/// 图表滑动窗口：渲染端用 `generation` + `total` 判断是增量追加还是整体替换。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartRows {
    /// 共享给后台构建（`Arc`，UI 线程不复制）；修改时写时复制。
    pub rows: std::sync::Arc<VecDeque<Value>>,
    /// 整体替换（set data / 换 spec）时递增。
    pub generation: u64,
    /// 本 generation 内累计追加的行数。
    pub total: u64,
}

/// 模型里的块。
#[derive(Debug, Clone, PartialEq)]
pub struct PanelBlock {
    pub id: Option<String>,
    pub kind: BlockKind,
    pub children: Vec<PanelBlock>,
    pub buffer: BlockBuffer,
    /// md `file` 已读到的内容（后台读取）。
    pub file_text: Option<String>,
    /// image 块解析后的本地路径（`path` 或 data URL 落盘位置）。
    pub image_path: Option<PathBuf>,
    /// 内容版本：任何变化递增，渲染缓存按它失效。
    pub rev: u64,
    /// 声明宽度（spec px）；`None` 时取父级宽度，但不窄于 `measure` 的固有宽度。
    pub width: Option<u32>,
    /// `autoFit`：块宽就是父级宽度，不按固有宽度延伸画布（容器的 `autoFit` 建块时传给全部子块）。
    pub fit: bool,
    /// 内容的固有宽度：内容变化时测量，排版只读。
    pub measure: BlockMeasure,
}

/// 容器的 `autoFit` 传给子块（递归）：容器按父级宽度排，子块也不能再按固有宽度把它撑宽。
///
/// 适用场景：建块与 `set` 打开容器的 `autoFit`。示例：`row(autoFit)[stat, stat]` -> 两个 stat 的 `fit` 都为 `true`。
fn inherit_fit(children: &mut [PanelBlock]) {
    for child in children {
        child.fit = true;
        inherit_fit(&mut child.children);
    }
}
/// 一个面板。
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub id: String,
    pub title: String,
    /// agent 请求的位置。
    pub agent_layout: PanelLayout,
    /// 用户改过的位置：优先于 agent。
    pub user_layout: Option<PanelLayout>,
    /// 用户拖动过的分栏比例（面板占比，0.15..=0.85）。
    pub user_split: Option<f32>,
    /// modal 被 Esc 收起（不关闭）。
    pub hidden: bool,
    pub blocks: Vec<PanelBlock>,
    pub lifecycle: Lifecycle,
    pub status: Option<(RunState, Option<String>)>,
    pub started_at: Instant,
    pub ended_at: Option<Instant>,
    /// 无效更新计数（未知 id、类型不匹配、解析失败）。
    pub invalid_updates: u32,
    pub last_error: Option<String>,
    /// 内容版本。
    pub rev: u64,
    /// 最近一次 `scroll` 请求：(序号, 顶层块 id)。前端记下已应用的序号，序号变了才滚一次，
    /// 滚动位置仍归前端。示例：(3, "d-7")。
    pub scroll_to: Option<(u64, String)>,
    /// The terminal whose process last wrote it, from its `GSDV_PANEL_SCOPE`; None for panels
    /// gsdv writes itself. Example: Some("agent:k13") for a panel an NMK K opened.
    pub terminal: Option<String>,
    /// When it was last written, counted over the panels of its workspace: the highest one of an
    /// agent is its latest. 0 for one brought back from disk.
    written: u64,
    /// The document this panel shows, e.g. after a click on a row of the 文档 tab.
    pub document: Option<ShownDocument>,
    /// Its document took the place of a panel: the agent in the center has none of its own. With
    /// the next agent a panel shows again, not another document.
    stands_in: bool,
    /// One figure over the whole screen, opened by a click on it.
    pub full: bool,
    producers: usize,
    next_rev: u64,
}

impl Panel {
    fn new(id: &str, now: Instant) -> Self {
        Self {
            id: id.to_string(),
            title: id.to_string(),
            agent_layout: PanelLayout::Auto,
            user_layout: None,
            user_split: None,
            hidden: false,
            blocks: Vec::new(),
            lifecycle: Lifecycle::Live,
            status: None,
            started_at: now,
            ended_at: None,
            invalid_updates: 0,
            last_error: None,
            rev: 0,
            scroll_to: None,
            terminal: None,
            written: 0,
            document: None,
            stands_in: false,
            full: false,
            producers: 0,
            next_rev: 0,
        }
    }

    /// 实际位置：用户优先。
    pub fn layout(&self) -> PanelLayout {
        self.user_layout.unwrap_or(self.agent_layout)
    }

    /// 是否已结束（生产者断开或报告了终态）。
    pub fn finished(&self) -> bool {
        match self.lifecycle {
            Lifecycle::Live => matches!(self.status, Some((RunState::Ok | RunState::Failed, _))),
            // 静态面板只有显式报告 running 时才计时。
            Lifecycle::Static => !matches!(self.status, Some((RunState::Running, _))),
            Lifecycle::Ended | Lifecycle::Interrupted => true,
        }
    }

    /// 运行时长（结束后冻结）。
    pub fn elapsed(&self, now: Instant) -> std::time::Duration {
        self.ended_at
            .unwrap_or(now)
            .saturating_duration_since(self.started_at)
    }

    /// The block with content revision `rev`, e.g. the chart under a click.
    pub fn block_of(&self, rev: u64) -> Option<&PanelBlock> {
        fn find(blocks: &[PanelBlock], rev: u64) -> Option<&PanelBlock> {
            let mut each = blocks.iter();
            each.find_map(|block| match block.rev == rev {
                true => Some(block),
                false => find(&block.children, rev),
            })
        }
        find(&self.blocks, rev)
    }

    /// 按 id 查找块（深度优先）。
    pub fn block(&self, id: &str) -> Option<&PanelBlock> {
        find_block(&self.blocks, id)
    }

    fn touch(&mut self) -> u64 {
        self.next_rev += 1;
        self.rev = self.next_rev;
        self.rev
    }

    fn invalid(&mut self, message: String) {
        self.invalid_updates = self.invalid_updates.saturating_add(1);
        self.last_error = Some(message);
        self.touch();
    }

    fn end(&mut self, lifecycle: Lifecycle, now: Instant) {
        self.lifecycle = lifecycle;
        if self.ended_at.is_none() {
            self.ended_at = Some(now);
        }
        self.touch();
    }
}

/// The document of a panel gsdv opened for it.
#[derive(Debug, Clone, PartialEq)]
pub struct ShownDocument {
    /// The node of the document tree it is, e.g. Some("shop#p1/t1"); None for any other Markdown
    /// file, e.g. one of a `docs/` folder.
    pub node: Option<String>,
    /// Its file; references in the text are looked up from here.
    pub path: PathBuf,
    /// Buttons under the title: label and what a click does, e.g. ("编辑", EditDocument(node)).
    pub buttons: Vec<(String, super::host::PanelUiCommand)>,
}

impl ShownDocument {
    /// Whether both are the same document, whatever their buttons. Example: a step and its task,
    /// both in one file -> false.
    fn same(&self, other: &Self) -> bool {
        self.path == other.path && self.node == other.node
    }
}

/// ID of the full-screen panel.
const FIGURE_PANEL: &str = "figure";
/// ID of the block with a document's text.
const DOCUMENT_BLOCK: &str = "document";

/// 一个 workspace 的全部面板。
#[derive(Debug, Clone, Default)]
pub struct WorkspacePanels {
    panels: Vec<Panel>,
    active: Option<String>,
    limits: PanelLimits,
    /// What the user opened over the front panel, the last one in front: a document, a panel a
    /// document refers to. Each takes the place and size of the one below until it is closed. No
    /// tabs, no files, not counted by the limit.
    over: Vec<Panel>,
    /// Content revision the next covering panel goes on from, so what a front end cached of an
    /// earlier one under the same ID is not taken for it.
    over_rev: u64,
    /// Place and size the user gave the last covering panel, for one with nothing below.
    over_place: (Option<PanelLayout>, Option<f32>),
    /// Writes of its panels so far, the source of [`Panel::written`].
    writes: u64,
}

/// What the panels did when the user opened another agent ([`WorkspacePanels::follow`]).
#[derive(Debug, PartialEq, Eq)]
pub enum Followed {
    /// What shows stays, or nothing shows.
    Stays,
    /// The agent's own panel is in front now; the background work of what went.
    Panel(Vec<PanelWork>),
    /// The agent's document is to be shown; `stands_in`: in the place of a panel.
    Document { stands_in: bool },
}

impl WorkspacePanels {
    pub fn with_limits(limits: PanelLimits) -> Self {
        Self {
            limits,
            ..Self::default()
        }
    }

    pub fn panels(&self) -> &[Panel] {
        &self.panels
    }

    pub fn is_empty(&self) -> bool {
        self.panels.is_empty() && self.over.is_empty()
    }

    pub fn panel(&self, id: &str) -> Option<&Panel> {
        self.all().find(|panel| panel.id == id)
    }

    fn panel_mut(&mut self, id: &str) -> Option<&mut Panel> {
        let mut all = self.panels.iter_mut().chain(&mut self.over);
        all.find(|panel| panel.id == id)
    }

    /// The open panels and those covering them, e.g. for what they still use.
    pub fn all(&self) -> impl Iterator<Item = &Panel> {
        self.panels.iter().chain(&self.over)
    }

    /// The tabs to draw: the open panels, or only the one covering them. Example: a document's
    /// panel over [plan, bench] -> that one.
    pub fn tabs(&self) -> &[Panel] {
        self.over
            .last()
            .map_or(self.panels.as_slice(), std::slice::from_ref)
    }

    /// ID of the panel covering the others, e.g. Some("panel:0b8e…").
    pub fn over_id(&self) -> Option<&str> {
        self.over.last().map(|panel| panel.id.as_str())
    }

    /// 前台面板 id。
    pub fn active_id(&self) -> Option<&str> {
        self.active.as_deref()
    }

    /// 前台面板：盖在上面的那个优先。
    pub fn active(&self) -> Option<&Panel> {
        self.over
            .last()
            .or_else(|| self.active.as_deref().and_then(|id| self.panel(id)))
    }

    /// 前台且未收起的面板（应当绘制的那个）。
    pub fn visible(&self) -> Option<&Panel> {
        self.active().filter(|panel| !panel.hidden)
    }

    /// 切换前台面板（同时取消收起）。
    pub fn select(&mut self, id: &str) -> bool {
        let Some(panel) = self.panels.iter_mut().find(|panel| panel.id == id) else {
            // A covering panel is in front already; the one below stays the front tab.
            return false;
        };
        panel.hidden = false;
        self.active = Some(id.to_string());
        true
    }

    /// 前台面板按顺序切到下一个 / 上一个。
    pub fn cycle(&mut self, forward: bool) -> bool {
        if self.panels.len() < 2 {
            return false;
        }
        let index = self
            .active
            .as_deref()
            .and_then(|id| self.panels.iter().position(|panel| panel.id == id))
            .unwrap_or(0);
        let len = self.panels.len();
        let next = if forward {
            (index + 1) % len
        } else {
            (index + len - 1) % len
        };
        let id = self.panels[next].id.clone();
        self.select(&id)
    }

    /// 用户关闭面板。返回需要停止的后台工作。
    pub fn close(&mut self, id: &str) -> Vec<PanelWork> {
        if let Some(at) = self.over.iter().position(|panel| panel.id == id) {
            return self.uncover_at(at);
        }
        let Some(index) = self.panels.iter().position(|panel| panel.id == id) else {
            return Vec::new();
        };
        let panel = self.panels.remove(index);
        let mut work = vec![PanelWork::UnwatchPanel {
            panel: id.to_string(),
        }];
        let mut images = BTreeSet::new();
        collect_data_images(&panel.blocks, &mut images);
        work.extend(
            images
                .into_iter()
                .map(|path| PanelWork::ReleaseImage { path }),
        );
        if self.active.as_deref() == Some(id) {
            self.active = self
                .panels
                .get(index.saturating_sub(1))
                .or_else(|| self.panels.first())
                .map(|panel| panel.id.clone());
        }
        work
    }

    /// 全部面板 id（workspace 关闭时逐个关闭）。
    pub fn panel_ids(&self) -> Vec<String> {
        self.all().map(|panel| panel.id.clone()).collect()
    }

    /// 只被单次命令写过的面板变为静态（没有流式生产者时）。
    pub fn mark_static(&mut self, id: &str) {
        if let Some(panel) = self.panel_mut(id)
            && panel.producers == 0
            && panel.lifecycle == Lifecycle::Live
        {
            panel.lifecycle = Lifecycle::Static;
            panel.touch();
        }
    }

    /// Record the terminal whose process wrote the panel, so a front end can show an agent its
    /// own panels. Example: ("report", "agent:k13") -> panel "report" belongs to k13's terminal.
    pub fn set_terminal(&mut self, id: &str, terminal: &str) {
        self.writes += 1;
        let written = self.writes;
        let Some(panel) = self.panel_mut(id) else {
            return;
        };
        panel.written = written;
        if panel.terminal.as_deref() != Some(terminal) {
            panel.terminal = Some(terminal.to_owned());
        }
    }

    /// The user opened the agent of `terminal`, whose document is `node`: what shows beside it
    /// becomes its own, a document for a document, a panel for a panel; one without a panel shows
    /// its document instead. Nothing opens by itself, and what the user put away stays away.
    /// Example: plan of agent:n5 shows, ("agent:n6", Some("shop#p1/t2")) with panel "ask" of n6 ->
    /// ask in front; without one -> Document {stands_in: true}; nothing shown -> Stays.
    pub fn follow(&mut self, terminal: &str, node: Option<&str>) -> Followed {
        let Some(front) = self.visible() else {
            return Followed::Stays;
        };
        let covered = !self.over.is_empty() && !front.stands_in;
        let own = front.terminal.as_deref() == Some(terminal);
        let shows_node = node.is_some()
            && front
                .document
                .as_ref()
                .is_some_and(|one| one.node.as_deref() == node);
        if own || shows_node {
            return Followed::Stays;
        }
        if covered && node.is_some() {
            return Followed::Document { stands_in: false };
        }
        let latest = self
            .panels
            .iter()
            .filter(|panel| !panel.hidden && panel.terminal.as_deref() == Some(terminal))
            .max_by_key(|panel| panel.written)
            .map(|panel| panel.id.clone());
        match latest {
            Some(id) => {
                let work = self.uncover();
                self.select(&id);
                Followed::Panel(work)
            }
            None if node.is_some() => Followed::Document { stands_in: true },
            None => Followed::Stays,
        }
    }

    /// The document in front took the place of a panel ([`Panel::stands_in`]). Example: after
    /// `follow` answered Document {stands_in: true} and it was shown.
    pub fn stand_in(&mut self) {
        if let Some(panel) = self.over.last_mut() {
            panel.stands_in = true;
        }
    }

    /// The refused updates noted on panel `id`: how many and the last reason. Example: a watch sent
    /// a bad chart row -> (1, Some("append: …")).
    pub fn faults(&self, id: &str) -> (u32, Option<String>) {
        self.panel(id).map_or((0, None), |panel| {
            (panel.invalid_updates, panel.last_error.clone())
        })
    }

    /// Note `faults` on panel `id` instead of what it has. Example: ("plan", (0, None)) -> the line
    /// 「⚠ 1 invalid update」 goes.
    pub fn set_faults(&mut self, id: &str, faults: (u32, Option<String>)) {
        if self.faults(id) != faults
            && let Some(panel) = self.panel_mut(id)
        {
            (panel.invalid_updates, panel.last_error) = faults;
            panel.touch();
        }
    }

    /// 用户改位置：之后 agent 的 layout 不再覆盖。
    pub fn set_user_layout(&mut self, id: &str, layout: PanelLayout) -> bool {
        let Some(panel) = self.panel_mut(id) else {
            return false;
        };
        panel.user_layout = Some(layout);
        panel.hidden = false;
        panel.touch();
        true
    }

    /// 用户拖动分栏。
    pub fn set_user_split(&mut self, id: &str, fraction: f32) -> bool {
        let Some(panel) = self.panel_mut(id) else {
            return false;
        };
        let fraction = fraction.clamp(0.15, 0.85);
        if panel.user_split == Some(fraction) {
            return false;
        }
        panel.user_split = Some(fraction);
        true
    }

    /// 收起 / 展开（modal 的 Esc）。
    pub fn set_hidden(&mut self, id: &str, hidden: bool) -> bool {
        let Some(panel) = self.panel_mut(id) else {
            return false;
        };
        if panel.hidden == hidden {
            return false;
        }
        panel.hidden = hidden;
        true
    }

    /// 生产者连接开始向面板写入。
    pub fn producer_attached(&mut self, id: &str) {
        if let Some(panel) = self.panel_mut(id) {
            panel.producers += 1;
            if panel.lifecycle != Lifecycle::Live {
                panel.lifecycle = Lifecycle::Live;
                panel.ended_at = None;
                panel.status = None;
                panel.started_at = Instant::now();
            }
            panel.touch();
        }
    }

    /// 生产者断开：`clean` 为正常结束，否则标记中断。
    pub fn producer_detached(&mut self, id: &str, clean: bool, now: Instant) {
        let Some(panel) = self.panel_mut(id) else {
            return;
        };
        panel.producers = panel.producers.saturating_sub(1);
        if panel.producers > 0 {
            return;
        }
        panel.end(
            if clean {
                Lifecycle::Ended
            } else {
                Lifecycle::Interrupted
            },
            now,
        );
    }

    /// 后台读到 md 文件内容。返回是否有变化与需要派发的后台测量。
    ///
    /// 示例：绑定 `plan.md` 的块读到新内容 -> `(true, [MeasureMarkdown { .. }])`。
    pub fn apply_file_text(
        &mut self,
        id: &str,
        path: &Path,
        text: String,
    ) -> (bool, Vec<PanelWork>) {
        let max = self.limits.max_md_bytes;
        let mut work = Vec::new();
        let Some(panel) = self.panel_mut(id) else {
            return (false, work);
        };
        let text = truncate_bytes(text, max);
        let mut changed = false;
        let mut rev = panel.next_rev;
        visit_blocks_mut(&mut panel.blocks, &mut |block| {
            if let BlockKind::Md(md) = &block.kind
                && md.file.as_deref() == Some(path)
                && block.file_text.as_deref() != Some(text.as_str())
            {
                // 宽度保持上一次的，等后台测量。
                block.file_text = Some(text.clone());
                rev += 1;
                block.rev = rev;
                queue_markdown_measure(&panel.id, block, &mut work);
                changed = true;
            }
        });
        if changed {
            panel.next_rev = rev;
            panel.touch();
        }
        (changed, work)
    }

    /// 后台测好的 md 固有宽度：块还是测量时的版本才写回（之后又变过的块有新的测量在路上）。
    ///
    /// 示例：块 rev 7 测得 632px、块仍是 rev 7 -> 写回并返回 `true`；块已是 rev 9 -> `false`。
    pub fn apply_markdown_measure(&mut self, id: &str, rev: u64, natural: u32) -> bool {
        let Some(panel) = self.panel_mut(id) else {
            return false;
        };
        let mut changed = false;
        visit_blocks_mut(&mut panel.blocks, &mut |block| {
            if block.rev == rev
                && matches!(block.kind, BlockKind::Md(_))
                && block.measure.natural != natural
            {
                block.measure.natural = natural;
                changed = true;
            }
        });
        if changed {
            // 只改排版：面板版本变化让前端重排，块版本不变（渲染缓存不失效）。
            panel.touch();
        }
        changed
    }

    /// 应用一个事件并报告结果（单次命令的回执用）。
    ///
    /// `require_existing` 时除 `layout` 外的操作不自动创建面板：目标面板不存在直接拒绝，
    /// 提示列出本 workspace 现有的面板。其他错误沿用面板“无效更新”的消息；目标块不存在时
    /// 提示列出面板的块 id（或最接近的一个）。
    pub fn apply_checked(
        &mut self,
        event: PanelEvent,
        default_panel: &str,
        base_dir: Option<&Path>,
        now: Instant,
        require_existing: bool,
    ) -> (Vec<PanelWork>, Result<(), ApplyError>) {
        let id = event
            .panel
            .clone()
            .unwrap_or_else(|| default_panel.to_string());
        if require_existing
            && !matches!(event.op, PanelOp::Layout { .. })
            && self.panel(&id).is_none()
        {
            let existing = self
                .panels
                .iter()
                .map(|panel| panel.id.as_str())
                .collect::<Vec<_>>();
            let error = ApplyError {
                message: format!("{}: unknown panel id `{id}`", event.op.name()),
                hint: Some(super::ack::unknown_panel_hint(&id, &existing)),
            };
            return (Vec::new(), Err(error));
        }
        let target_block = event.op.target_block().map(str::to_string);
        let before = self.panel(&id).map_or(0, |panel| panel.invalid_updates);
        let work = self.apply(event, default_panel, base_dir, now);
        let Some(panel) = self.panel(&id) else {
            return (work, Ok(()));
        };
        if panel.invalid_updates == before {
            return (work, Ok(()));
        }
        let hint = target_block
            .filter(|block| panel.block(block).is_none())
            .map(|block| {
                let mut ids = Vec::new();
                collect_ids_ordered(&panel.blocks, &mut ids);
                super::ack::unknown_block_hint(&id, &block, &ids)
            });
        let message = panel
            .last_error
            .clone()
            .unwrap_or_else(|| "invalid update".into());
        (work, Err(ApplyError { message, hint }))
    }

    /// 应用一个协议事件。`default_panel` 是连接的默认面板 id，`base_dir` 解析相对路径。
    pub fn apply(
        &mut self,
        event: PanelEvent,
        default_panel: &str,
        base_dir: Option<&Path>,
        now: Instant,
    ) -> Vec<PanelWork> {
        let id = event.panel.unwrap_or_else(|| default_panel.to_string());
        if matches!(event.op, PanelOp::Close) {
            return self.close(&id);
        }
        let mut work = Vec::new();
        if self.panel(&id).is_none() {
            work.extend(self.evict_for_new_panel());
            self.panels.push(Panel::new(&id, now));
            self.active = Some(id.clone());
        }
        let limits = self.limits;
        let Some(panel) = self.panel_mut(&id) else {
            return work;
        };
        // 结构性变化前后对比引用的文件 / 图片：不再引用的停止监听、释放。
        let structural = matches!(
            event.op,
            PanelOp::Layout {
                blocks: Some(_),
                ..
            } | PanelOp::Set { .. }
                | PanelOp::Remove { .. }
        );
        let before = structural.then(|| panel_resources(&panel.blocks));
        let raise = apply_op(panel, event.op, &limits, base_dir, now, &mut work);
        if let Some((files, images)) = before {
            let (files_after, images_after) = panel_resources(&panel.blocks);
            for path in files.difference(&files_after) {
                work.push(PanelWork::UnwatchFile {
                    panel: id.clone(),
                    path: path.clone(),
                });
            }
            for path in images.difference(&images_after) {
                work.push(PanelWork::ReleaseImage { path: path.clone() });
            }
        }
        if raise {
            // 失败自动切到前台。
            self.active = Some(id);
        }
        work
    }

    /// Close the covering panel at `at`; the one below takes over where the user moved it.
    fn uncover_at(&mut self, at: usize) -> Vec<PanelWork> {
        let over = self.over.remove(at);
        let front = self.active.clone();
        let below = match at.checked_sub(1) {
            Some(below) => self.over.get_mut(below),
            None => front.and_then(|id| self.panel_mut(&id)),
        };
        // A figure fills the screen: where it was says nothing about the one below.
        if let Some(below) = below.filter(|_| !over.full) {
            if over.layout() != below.layout() {
                below.user_layout = over.user_layout;
            }
            below.user_split = over.user_split;
        }
        if !over.full {
            self.over_place = (over.user_layout, over.user_split);
        }
        self.over_rev = self.over_rev.max(over.next_rev);
        let mut images = BTreeSet::new();
        collect_data_images(&over.blocks, &mut images);
        let release = |path| PanelWork::ReleaseImage { path };
        images.into_iter().map(release).collect()
    }

    /// Close everything that covers the open panels. Example: a document with a panel of it over
    /// "plan" -> plan shows.
    pub fn uncover(&mut self) -> Vec<PanelWork> {
        let mut work = Vec::new();
        while let Some(at) = self.over.len().checked_sub(1) {
            work.extend(self.uncover_at(at));
        }
        work
    }

    /// Put `panel` over what shows, in its place. Example: plan docked right at 60% -> `panel`
    /// there; nothing open -> where the user had the last covering one.
    fn put_over(&mut self, mut panel: Panel) {
        (panel.user_layout, panel.user_split) = match self.active() {
            Some(below) => (Some(below.layout()), below.user_split),
            None => self.over_place,
        };
        self.over.push(panel);
    }

    /// The open panel a document's file was saved from. Under another title it is about something
    /// else by now, e.g. a question panel at its next question. Example: file {from: "plan",
    /// title: "Upload flow"} with plan "Upload flow" open -> "plan"; plan titled "Login" -> None.
    fn open_source(&self, one: &super::saved::SavedPanel) -> Option<String> {
        self.panels
            .iter()
            .find(|panel| {
                panel.title == one.title && one.from.as_ref().is_none_or(|from| *from == panel.id)
            })
            .map(|panel| panel.id.clone())
    }

    /// Show a panel a document refers to: the open one it was saved from comes to the front;
    /// otherwise the file covers what shows, an earlier one of these goes and the document stays
    /// below. Example: a click on `panel:0b8e…` -> plan's tab, or that panel in plan's place.
    pub fn cover(&mut self, one: super::saved::SavedPanel, now: Instant) -> Vec<PanelWork> {
        if let Some(id) = self.open_source(&one) {
            let work = self.uncover();
            self.select(&id);
            return work;
        }
        let event = match one.event() {
            Ok(event) => event,
            Err(error) => {
                log::warn!("saved panel {} is not readable: {error}", one.id);
                return Vec::new();
            }
        };
        let mut work = match self.over.last() {
            Some(top) if top.document.is_none() => self.uncover_at(self.over.len() - 1),
            _ => Vec::new(),
        };
        let mut panel = Panel::new(&one.id, now);
        panel.next_rev = self.over_rev;
        let limits = self.limits;
        apply_op(&mut panel, event.op, &limits, None, now, &mut work);
        panel.title = format!("↗ {}", one.title);
        panel.lifecycle = one.lifecycle;
        panel.status = one.status;
        panel.ended_at = panel.finished().then_some(now);
        let elapsed = std::time::Duration::from_millis(one.elapsed_ms);
        panel.started_at = now.checked_sub(elapsed).unwrap_or(now);
        self.put_over(panel);
        work
    }

    /// Show a document over the front panel, in place of whatever covered it. Example: a click on
    /// 导出 in the 文档 tab -> a panel "shop / 导出" with its text.
    pub fn show_document(
        &mut self,
        document: ShownDocument,
        title: String,
        text: String,
        now: Instant,
    ) -> Vec<PanelWork> {
        let mut work = self.uncover();
        work.extend(self.add_document(document, title, text, now));
        work
    }

    /// Show a document another one refers to over that one; one already open below comes back to
    /// the front. Example: root.md > docs/a.md, a click on docs/b.md -> it over both; from there a
    /// click on docs/a.md -> b.md goes, a.md shows.
    pub fn cover_with_document(
        &mut self,
        document: ShownDocument,
        title: String,
        text: String,
        now: Instant,
    ) -> Vec<PanelWork> {
        let same = |panel: &Panel| {
            panel
                .document
                .as_ref()
                .is_some_and(|one| one.same(&document))
        };
        let Some(at) = self.over.iter().position(same) else {
            return self.add_document(document, title, text, now);
        };
        let mut work = Vec::new();
        while self.over.len() > at + 1 {
            work.extend(self.uncover_at(self.over.len() - 1));
        }
        work.extend(
            self.update_document(&document, &text, now)
                .unwrap_or_default(),
        );
        work
    }

    /// Put a document's panel over everything. Example: docs/a.md -> panel "document:/w/…/a.md".
    fn add_document(
        &mut self,
        document: ShownDocument,
        title: String,
        text: String,
        now: Instant,
    ) -> Vec<PanelWork> {
        let mut work = Vec::new();
        let id = match &document.node {
            Some(node) => format!("document:{node}"),
            None => format!("document:{}", document.path.display()),
        };
        let mut panel = self.markdown_panel(&id, title, text, now, &mut work);
        panel.document = Some(document);
        self.put_over(panel);
        work
    }

    /// Show one figure over the whole screen, whatever else is open. Example: a click on a diagram
    /// -> it alone; closing it leads back to where it was clicked.
    pub fn show_figure(&mut self, title: String, markdown: String, now: Instant) -> Vec<PanelWork> {
        let mut work = Vec::new();
        if let Some(at) = self.over.iter().position(|panel| panel.full) {
            work = self.uncover_at(at);
        }
        let mut panel = self.markdown_panel(FIGURE_PANEL, title, markdown, now, &mut work);
        panel.agent_layout = PanelLayout::Modal;
        panel.full = true;
        self.over.push(panel);
        work
    }

    /// A panel gsdv fills with one Markdown block. Example: ("figure", "```mermaid …") -> static.
    fn markdown_panel(
        &self,
        id: &str,
        title: String,
        text: String,
        now: Instant,
        work: &mut Vec<PanelWork>,
    ) -> Panel {
        let mut panel = Panel::new(id, now);
        panel.next_rev = self.over_rev;
        let block = super::protocol::Block {
            id: Some(DOCUMENT_BLOCK.to_owned()),
            kind: BlockKind::Md(super::protocol::MdBlock { text, file: None }),
            children: Vec::new(),
            data: BlockData::None,
            width: None,
            fit: false,
        };
        let layout = PanelOp::Layout {
            title: Some(title),
            layout: None,
            blocks: Some(vec![block]),
        };
        let limits = self.limits;
        apply_op(&mut panel, layout, &limits, None, now, work);
        panel.lifecycle = Lifecycle::Static;
        panel
    }

    /// The documents shown over the panels, the front one last.
    pub fn shown_documents(&self) -> impl Iterator<Item = &ShownDocument> {
        self.over.iter().filter_map(|panel| panel.document.as_ref())
    }

    /// Bring a shown document to its newest text; the reader stays where they are. Example: the
    /// N added a step -> it appears; the same text, or no longer shown -> nothing happens (None).
    pub fn update_document(
        &mut self,
        document: &ShownDocument,
        text: &str,
        now: Instant,
    ) -> Option<Vec<PanelWork>> {
        let limits = self.limits;
        let mut over = self.over.iter_mut();
        let panel = over.find(|panel| {
            panel
                .document
                .as_ref()
                .is_some_and(|one| one.same(document))
        })?;
        let shown = panel.block(DOCUMENT_BLOCK)?;
        if matches!(&shown.kind, BlockKind::Md(md) if md.text == text) {
            return None;
        }
        let set = PanelOp::Set {
            id: DOCUMENT_BLOCK.to_owned(),
            fields: Map::from_iter([("text".to_owned(), text.into())]),
            replace: false,
        };
        let mut work = Vec::new();
        apply_op(panel, set, &limits, None, now, &mut work);
        Some(work)
    }

    /// Open one panel from its file, in front. Example: "plan" as it was when gsdv last ran.
    fn open_saved(&mut self, one: super::saved::SavedPanel, now: Instant) -> Vec<PanelWork> {
        let event = match one.event() {
            Ok(event) => event,
            Err(error) => {
                log::warn!("saved panel {} is not readable: {error}", one.id);
                return Vec::new();
            }
        };
        let work = self.apply(event, &one.id, None, now);
        if let Some(panel) = self.panel_mut(&one.id) {
            panel.user_layout = one.user_layout;
            panel.user_split = one.user_split;
            panel.hidden = one.hidden;
            panel.lifecycle = one.lifecycle;
            panel.status = one.status;
            panel.terminal = one.terminal;
            let elapsed = std::time::Duration::from_millis(one.elapsed_ms);
            panel.started_at = now.checked_sub(elapsed).unwrap_or(now);
            panel.ended_at = panel.finished().then_some(now);
        }
        self.active = Some(one.id);
        work
    }

    /// Bring panels back from disk behind the ones open now; a panel an agent opened again
    /// meanwhile stays the agent's, and what is over the limit stays away. The saved front panel
    /// shows unless one is open already. Example: saved [plan, bench], front plan, nothing open ->
    /// both back, plan in front.
    pub fn restore(&mut self, saved: super::saved::SavedPanels, now: Instant) -> Vec<PanelWork> {
        let mut work = Vec::new();
        let front = self.active.clone().or(saved.active);
        for one in saved.panels {
            let room = self.panels.len() < self.limits.max_panels.max(1);
            // An earlier gsdv kept a document's panel among the open ones.
            let of_document = super::refs::uuid_of(&one.id).is_some();
            if self.panel(&one.id).is_none() && room && !of_document {
                work.extend(self.open_saved(one, now));
            }
        }
        self.active = front
            .filter(|id| self.panel(id).is_some())
            .or_else(|| self.panels.first().map(|panel| panel.id.clone()));
        work
    }

    /// 记录一条解析失败的事件（面板角落显示计数）。
    pub fn record_invalid(&mut self, panel_id: &str, message: String) {
        if let Some(panel) = self.panel_mut(panel_id) {
            panel.invalid(message);
        }
    }

    /// 面板数到上限时关闭最旧的已结束面板（没有已结束的就关最旧的）。
    fn evict_for_new_panel(&mut self) -> Vec<PanelWork> {
        if self.panels.len() < self.limits.max_panels.max(1) {
            return Vec::new();
        }
        let victim = self
            .panels
            .iter()
            .find(|panel| panel.finished())
            .or_else(|| self.panels.first())
            .map(|panel| panel.id.clone());
        victim.map(|id| self.close(&id)).unwrap_or_default()
    }
}

/// 把一个操作应用到面板上（不含关闭）。返回是否需要切到前台（失败状态）。
fn apply_op(
    panel: &mut Panel,
    op: PanelOp,
    limits: &PanelLimits,
    base_dir: Option<&Path>,
    now: Instant,
    work: &mut Vec<PanelWork>,
) -> bool {
    let limits = *limits;
    match op {
        PanelOp::Layout {
            title,
            layout,
            blocks,
        } => {
            if let Some(title) = title {
                panel.title = title;
            }
            if let Some(layout) = layout {
                panel.agent_layout = layout;
            }
            if let Some(blocks) = blocks {
                let mut old = HashMap::new();
                drain_blocks_by_id(std::mem::take(&mut panel.blocks), &mut old);
                let mut build = BuildCtx {
                    limits: &limits,
                    base_dir,
                    old: &mut old,
                    count: 0,
                    seen: HashSet::new(),
                    work,
                };
                let mut new_blocks = Vec::with_capacity(blocks.len());
                for block in blocks {
                    if let Some(block) = build_block(panel, block, &mut build) {
                        new_blocks.push(block);
                    }
                }
                let count = build.count;
                panel.blocks = new_blocks;
                if count > limits.max_blocks {
                    panel.invalid(format!("too many blocks (limit {})", limits.max_blocks));
                }
            }
            panel.touch();
        }
        PanelOp::Set {
            id: block_id,
            fields,
            replace,
        } => apply_set(panel, &block_id, fields, replace, &limits, base_dir, work),
        PanelOp::Append { id: block_id, data } => {
            apply_append(panel, &block_id, data, &limits, work)
        }
        PanelOp::Insert { anchor, block } => {
            let mut old = HashMap::new();
            let mut seen = HashSet::new();
            collect_ids(&panel.blocks, &mut seen);
            // 插入成功才派发块的后台工作（失败不留下孤立的 WatchFile）。
            let mut block_work = Vec::new();
            let mut build = BuildCtx {
                limits: &limits,
                base_dir,
                old: &mut old,
                count: count_blocks(&panel.blocks),
                seen,
                work: &mut block_work,
            };
            let built = build_block(panel, block, &mut build);
            let count = build.count;
            let Some(block) = built else {
                return false;
            };
            if count > limits.max_blocks {
                panel.invalid(format!("too many blocks (limit {})", limits.max_blocks));
                return false;
            }
            if let Err(message) = insert_block(&mut panel.blocks, anchor, block) {
                panel.invalid(message);
            } else {
                work.extend(block_work);
                panel.touch();
            }
        }
        PanelOp::Remove { id: block_id } => {
            if remove_block(&mut panel.blocks, &block_id) {
                panel.touch();
            } else {
                panel.invalid(format!("remove: unknown block id `{block_id}`"));
            }
        }
        PanelOp::Status { state, text } => {
            panel.status = Some((state, text));
            match state {
                RunState::Running => {
                    panel.ended_at = None;
                }
                RunState::Ok | RunState::Failed => {
                    if panel.ended_at.is_none() {
                        panel.ended_at = Some(now);
                    }
                }
            }
            panel.touch();
            if state == RunState::Failed {
                // 失败自动切到前台（调用方切 active）。
                panel.hidden = false;
                return true;
            }
        }
        PanelOp::Scroll { block } => {
            if panel
                .blocks
                .iter()
                .any(|top| top.id.as_deref() == Some(block.as_str()))
            {
                let seq = panel.touch();
                panel.scroll_to = Some((seq, block));
            } else {
                panel.invalid(format!("scroll: unknown top-level block id `{block}`"));
            }
        }
        PanelOp::Action(_) => {
            panel.invalid("actions are reserved and not supported in protocol v1".into());
        }
        // The host saves it (only for `gsdv panel save`, which waits for the answer).
        PanelOp::Close | PanelOp::Save { .. } => {}
    }
    false
}

fn truncate_bytes(mut text: String, max: usize) -> String {
    if text.len() > max {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// 保留末尾不超过 `max` 字节（追加型 md：丢最旧的内容），尽量从整行开始。
fn keep_tail_bytes(text: String, max: usize) -> String {
    if text.len() <= max {
        return text;
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    if let Some(newline) = text[start..].find('\n')
        && newline + 1 < text.len() - start
    {
        start += newline + 1;
    }
    text[start..].to_string()
}

fn truncate_chars(text: String, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => {
            let mut text = text;
            text.truncate(end);
            text
        }
        None => text,
    }
}

fn find_block<'a>(blocks: &'a [PanelBlock], id: &str) -> Option<&'a PanelBlock> {
    for block in blocks {
        if block.id.as_deref() == Some(id) {
            return Some(block);
        }
        if let Some(found) = find_block(&block.children, id) {
            return Some(found);
        }
    }
    None
}

fn find_block_mut<'a>(blocks: &'a mut [PanelBlock], id: &str) -> Option<&'a mut PanelBlock> {
    for block in blocks {
        if block.id.as_deref() == Some(id) {
            return Some(block);
        }
        if let Some(found) = find_block_mut(&mut block.children, id) {
            return Some(found);
        }
    }
    None
}

fn visit_blocks_mut(blocks: &mut [PanelBlock], visit: &mut impl FnMut(&mut PanelBlock)) {
    for block in blocks {
        visit(block);
        visit_blocks_mut(&mut block.children, visit);
    }
}

fn count_blocks(blocks: &[PanelBlock]) -> usize {
    blocks
        .iter()
        .map(|block| 1 + count_blocks(&block.children))
        .sum()
}

fn drain_blocks_by_id(blocks: Vec<PanelBlock>, out: &mut HashMap<String, PanelBlock>) {
    for mut block in blocks {
        drain_blocks_by_id(std::mem::take(&mut block.children), out);
        if let Some(id) = block.id.clone() {
            out.insert(id, block);
        }
    }
}

/// [`build_block`] 递归共享的上下文。
struct BuildCtx<'a> {
    limits: &'a PanelLimits,
    base_dir: Option<&'a Path>,
    /// 旧块（按 id）：同 id 同类型复用缓冲。
    old: &'a mut HashMap<String, PanelBlock>,
    count: usize,
    /// 本面板已用的 id：重复的记为无效并跳过。
    seen: HashSet<String>,
    work: &'a mut Vec<PanelWork>,
}

/// 协议块 -> 模型块：同 id 同类型的旧块保留缓冲（重排不丢日志）。
fn build_block(panel: &mut Panel, block: Block, ctx: &mut BuildCtx<'_>) -> Option<PanelBlock> {
    if let Some(id) = &block.id
        && !ctx.seen.insert(id.clone())
    {
        panel.invalid(format!("duplicate block id `{id}` (block skipped)"));
        return None;
    }
    ctx.count += 1;
    if ctx.count > ctx.limits.max_blocks {
        return None;
    }
    let limits = ctx.limits;
    let Block {
        id,
        kind,
        children,
        data,
        width,
        fit,
    } = block;
    let previous = id
        .as_ref()
        .and_then(|id| ctx.old.remove(id))
        .filter(|previous| previous.kind.type_name() == kind.type_name());
    // 同 id 的 md 块在新测量回来之前沿用上一次的宽度。
    let previous_measure = previous
        .as_ref()
        .filter(|previous| matches!(previous.kind, BlockKind::Md(_)))
        .map(|previous| previous.measure.clone());
    let mut children_out = Vec::with_capacity(children.len());
    for child in children {
        if let Some(child) = build_block(panel, child, ctx) {
            children_out.push(child);
        }
    }
    let mut block = PanelBlock {
        id,
        kind,
        children: children_out,
        buffer: BlockBuffer::None,
        file_text: None,
        image_path: None,
        rev: panel.touch(),
        width,
        fit,
        measure: BlockMeasure::default(),
    };
    if fit {
        inherit_fit(&mut block.children);
    }
    resolve_paths(&mut block.kind, ctx.base_dir);
    block.buffer = empty_buffer(&block.kind);
    if let Some(previous) = previous {
        block.buffer = previous.buffer;
        if let (BlockKind::Md(new), BlockKind::Md(old)) = (&block.kind, &previous.kind)
            && new.file == old.file
        {
            block.file_text = previous.file_text;
        }
        if let (BlockKind::Chart(new), BlockKind::Chart(old)) = (&block.kind, &previous.kind)
            && new.spec != old.spec
            && let BlockBuffer::Chart(rows) = &mut block.buffer
        {
            rows.generation += 1;
            rows.total = rows.rows.len() as u64;
        }
    }
    replace_data(&mut block, data, limits);
    enforce_capacity(&mut block, limits);
    block.measure = previous_measure.unwrap_or_else(|| measure::measure(&block));
    queue_markdown_measure(&panel.id, &block, ctx.work);
    queue_block_work(panel, &mut block, ctx.work);
    Some(block)
}

/// 块 id（文档顺序）。
fn collect_ids_ordered<'a>(blocks: &'a [PanelBlock], out: &mut Vec<&'a str>) {
    for block in blocks {
        if let Some(id) = &block.id {
            out.push(id);
        }
        collect_ids_ordered(&block.children, out);
    }
}

fn collect_ids(blocks: &[PanelBlock], out: &mut HashSet<String>) {
    for block in blocks {
        if let Some(id) = &block.id {
            out.insert(id.clone());
        }
        collect_ids(&block.children, out);
    }
}

/// 面板引用的 md 文件与 data URL 图片（落盘路径）。
fn panel_resources(blocks: &[PanelBlock]) -> (BTreeSet<PathBuf>, BTreeSet<PathBuf>) {
    fn walk(blocks: &[PanelBlock], files: &mut BTreeSet<PathBuf>) {
        for block in blocks {
            if let BlockKind::Md(md) = &block.kind
                && let Some(path) = &md.file
            {
                files.insert(path.clone());
            }
            walk(&block.children, files);
        }
    }
    let mut files = BTreeSet::new();
    walk(blocks, &mut files);
    let mut images = BTreeSet::new();
    collect_data_images(blocks, &mut images);
    (files, images)
}

/// data URL 图片的落盘路径（只有这些归面板所有，关闭时释放）。
pub fn collect_data_images(blocks: &[PanelBlock], out: &mut BTreeSet<PathBuf>) {
    for block in blocks {
        if let BlockKind::Image(image) = &block.kind
            && image.data.is_some()
            && let Some(path) = &block.image_path
        {
            out.insert(path.clone());
        }
        collect_data_images(&block.children, out);
    }
}

fn empty_buffer(kind: &BlockKind) -> BlockBuffer {
    match kind {
        BlockKind::Log(_) => BlockBuffer::Log(VecDeque::new()),
        BlockKind::Chart(_) => BlockBuffer::Chart(ChartRows::default()),
        BlockKind::Table(_) => BlockBuffer::Table(VecDeque::new()),
        _ => BlockBuffer::None,
    }
}

/// 相对路径按事件来源目录解析。
fn resolve_paths(kind: &mut BlockKind, base_dir: Option<&Path>) {
    let resolve = |path: &mut PathBuf| {
        if path.is_relative()
            && let Some(base) = base_dir
        {
            *path = base.join(&*path);
        }
    };
    match kind {
        BlockKind::Md(md) => {
            if let Some(path) = md.file.as_mut() {
                resolve(path);
            }
        }
        BlockKind::Image(image) => {
            if let Some(path) = image.path.as_mut() {
                resolve(path);
            }
        }
        _ => {}
    }
}

/// md 块内容变了：派发后台测量（块的 `rev` 必须已是最终值）。
///
/// 示例：`text: "# Plan"`、rev 5 -> `MeasureMarkdown { panel, rev: 5, text: "# Plan" }`。
fn queue_markdown_measure(panel: &str, block: &PanelBlock, work: &mut Vec<PanelWork>) {
    if let Some(text) = measure::markdown_job(block) {
        work.push(PanelWork::MeasureMarkdown {
            panel: panel.to_string(),
            rev: block.rev,
            text,
        });
    }
}

/// md 文件监听、图片解码。
fn queue_block_work(panel: &Panel, block: &mut PanelBlock, work: &mut Vec<PanelWork>) {
    match &block.kind {
        BlockKind::Md(md) => {
            if let Some(path) = &md.file {
                work.push(PanelWork::WatchFile {
                    panel: panel.id.clone(),
                    path: path.clone(),
                });
            }
        }
        BlockKind::Image(image) => {
            if let Some(path) = &image.path {
                block.image_path = Some(path.clone());
                work.push(PanelWork::LoadImage { path: path.clone() });
            } else if let Some(data) = &image.data {
                let hash = xxhash_rust::xxh3::xxh3_64(data.as_bytes());
                // 私有运行时目录（0700、属主校验），不是共享的 /tmp/gsdv。
                let path =
                    crate::hook::app_hook_socket_dir().join(format!("panel-image-{hash:016x}.img"));
                block.image_path = Some(path.clone());
                work.push(PanelWork::MaterializeImage {
                    data: data.clone(),
                    path,
                });
            }
        }
        _ => {}
    }
}

/// 用初始 / set 数据整体替换缓冲。
fn replace_data(block: &mut PanelBlock, data: BlockData, limits: &PanelLimits) {
    match (data, &mut block.buffer) {
        (BlockData::None, _) => {}
        (BlockData::LogLines(lines), BlockBuffer::Log(buffer)) => {
            buffer.clear();
            buffer.extend(
                lines
                    .into_iter()
                    .map(|line| truncate_chars(line, limits.max_line_chars)),
            );
        }
        (BlockData::ChartRows(rows), BlockBuffer::Chart(buffer)) => {
            buffer.rows = std::sync::Arc::new(rows.into_iter().filter(Value::is_object).collect());
            buffer.generation += 1;
            buffer.total = buffer.rows.len() as u64;
        }
        (BlockData::TableRows(rows), BlockBuffer::Table(buffer)) => {
            buffer.clear();
            buffer.extend(rows);
        }
        _ => {}
    }
}

/// 缓冲按块声明与全局上限截断（保留最新）。
fn enforce_capacity(block: &mut PanelBlock, limits: &PanelLimits) {
    match (&block.kind, &mut block.buffer) {
        (BlockKind::Log(log), BlockBuffer::Log(buffer)) => {
            let cap = log.lines.clamp(1, limits.max_log_lines);
            while buffer.len() > cap {
                buffer.pop_front();
            }
        }
        (BlockKind::Chart(chart), BlockBuffer::Chart(buffer)) => {
            let cap = chart
                .window
                .unwrap_or(limits.default_chart_window)
                .clamp(1, limits.max_chart_rows);
            if buffer.rows.len() > cap {
                let rows = std::sync::Arc::make_mut(&mut buffer.rows);
                let excess = rows.len() - cap;
                rows.drain(..excess);
            }
        }
        (BlockKind::Table(table), BlockBuffer::Table(buffer)) => {
            let cap = table.max_rows.clamp(1, limits.max_table_rows);
            while buffer.len() > cap {
                buffer.pop_front();
            }
        }
        (BlockKind::Steps(steps), _) if steps.items.len() > limits.max_steps => {
            if let BlockKind::Steps(steps) = &mut block.kind {
                let excess = steps.items.len() - limits.max_steps;
                steps.items.drain(..excess);
            }
        }
        (BlockKind::Md(md), _) if md.text.len() > limits.max_md_bytes => {
            if let BlockKind::Md(md) = &mut block.kind {
                md.text = keep_tail_bytes(std::mem::take(&mut md.text), limits.max_md_bytes);
            }
        }
        _ => {}
    }
}

fn apply_set(
    panel: &mut Panel,
    block_id: &str,
    mut fields: Map<String, Value>,
    replace: bool,
    limits: &PanelLimits,
    base_dir: Option<&Path>,
    work: &mut Vec<PanelWork>,
) {
    let rev = panel.next_rev + 1;
    let Some(block) = find_block_mut(&mut panel.blocks, block_id) else {
        panel.invalid(format!("set: unknown block id `{block_id}`"));
        return;
    };
    let current_type = block.kind.type_name();
    let type_name = match fields.remove("type") {
        Some(Value::String(type_name)) if replace => type_name,
        Some(Value::String(type_name)) if type_name != current_type => {
            panel.invalid(format!(
                "set `{block_id}`: cannot change type {current_type} -> {type_name} without `replace: true`"
            ));
            return;
        }
        _ => current_type.to_string(),
    };
    let patch = fields.remove("patch");
    let at = format!("set `{block_id}`");
    // `width` 是所有块共有的排版字段：不进类型属性，缺省时保留（replace 时清空）。
    let width = match fields.remove("width") {
        Some(value) => match super::protocol::parse_width(Some(&value), &at) {
            Ok(width) => width,
            Err(error) => {
                panel.invalid(error.0);
                return;
            }
        },
        None if replace => None,
        None => block.width,
    };
    // `autoFit` 同样是排版字段：缺省时保留（容器传下来的也保留）。
    let fit = match super::protocol::parse_fit(fields.remove("autoFit").as_ref(), &at) {
        Ok(fit) => fit.unwrap_or(block.fit),
        Err(error) => {
            panel.invalid(error.0);
            return;
        }
    };
    let (props, data) = match split_block_object(&type_name, &fields, &at) {
        Ok(split) => split,
        Err(error) => {
            panel.invalid(error.0);
            return;
        }
    };
    let merged = if replace {
        props
    } else {
        let mut merged = block.kind.props();
        merged.extend(props);
        merged
    };
    let mut kind = match BlockKind::from_props(&type_name, &merged, &at) {
        Ok(kind) => kind,
        Err(error) => {
            panel.invalid(error.0);
            return;
        }
    };
    if let (Some(patch), BlockKind::Steps(steps)) = (patch, &mut kind)
        && let Err(message) = patch_steps(&mut steps.items, &patch)
    {
        panel.invalid(format!("{at}: {message}"));
        return;
    }
    // 直接给出 `text` 时解除文件绑定（显式文本优先）。
    if let BlockKind::Md(md) = &mut kind
        && fields.contains_key("text")
        && !fields.contains_key("file")
    {
        md.file = None;
    }
    resolve_paths(&mut kind, base_dir);
    let type_changed = kind.type_name() != current_type;
    let file_changed = match (&kind, &block.kind) {
        (BlockKind::Md(new), BlockKind::Md(old)) => new.file != old.file,
        (BlockKind::Md(new), _) => new.file.is_some(),
        _ => false,
    };
    // 同路径重新 set 也刷新（文件可能被覆盖），后台按 mtime + 长度判断。
    let image_changed = matches!(kind, BlockKind::Image(_));
    let spec_changed = matches!(
        (&kind, &block.kind),
        (BlockKind::Chart(new), BlockKind::Chart(old)) if new.spec != old.spec
    );
    block.kind = kind;
    block.width = width;
    block.fit = fit;
    if fit {
        inherit_fit(&mut block.children);
    }
    if type_changed || replace {
        block.buffer = empty_buffer(&block.kind);
        block.file_text = None;
        block.image_path = None;
    }
    if spec_changed && let BlockBuffer::Chart(rows) = &mut block.buffer {
        rows.generation += 1;
        rows.total = rows.rows.len() as u64;
    }
    if file_changed {
        block.file_text = None;
    }
    replace_data(block, data, limits);
    enforce_capacity(block, limits);
    // md 改内容时沿用上一次的宽度，等后台测量；换类型 / replace 时从下限开始。
    if type_changed || replace || !matches!(block.kind, BlockKind::Md(_)) {
        block.measure = measure::measure(block);
    }
    block.rev = rev;
    queue_markdown_measure(&panel.id, block, work);
    let mut block_work = Vec::new();
    if file_changed || image_changed || type_changed {
        let snapshot = panel_shell(panel);
        let block = find_block_mut(&mut panel.blocks, block_id).expect("block exists");
        queue_block_work(&snapshot, block, &mut block_work);
    }
    work.extend(block_work);
    panel.touch();
}

/// 只带 id 的面板壳，用于在借用块时生成后台工作。
fn panel_shell(panel: &Panel) -> Panel {
    Panel::new(&panel.id, panel.started_at)
}

/// steps `patch`：键是下标或条目 id，值浅合并进条目。
fn patch_steps(items: &mut [StepItem], patch: &Value) -> Result<(), String> {
    let Some(patch) = patch.as_object() else {
        return Err("`patch` must be an object keyed by item index or id".into());
    };
    for (key, value) in patch {
        let index = key
            .parse::<usize>()
            .ok()
            .filter(|index| *index < items.len())
            .or_else(|| {
                items
                    .iter()
                    .position(|item| item.id.as_deref() == Some(key))
            });
        let Some(index) = index else {
            return Err(format!("patch: no step `{key}`"));
        };
        let mut merged = match serde_json::to_value(&items[index]) {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        };
        match value {
            Value::Object(fields) => merged.extend(fields.clone()),
            Value::String(state) => {
                merged.insert("state".into(), Value::String(state.clone()));
            }
            _ => return Err(format!("patch `{key}` must be an object")),
        }
        items[index] = serde_json::from_value(Value::Object(merged))
            .map_err(|error| format!("patch `{key}`: {error}"))?;
    }
    Ok(())
}

fn apply_append(
    panel: &mut Panel,
    block_id: &str,
    data: AppendData,
    limits: &PanelLimits,
    work: &mut Vec<PanelWork>,
) {
    let rev = panel.next_rev + 1;
    let Some(block) = find_block_mut(&mut panel.blocks, block_id) else {
        panel.invalid(format!("append: unknown block id `{block_id}`"));
        return;
    };
    // 追加的条数：增量加宽固有宽度（log / table 只测新行）。
    let appended = match (&mut block.kind, &mut block.buffer) {
        (BlockKind::Log(_), BlockBuffer::Log(buffer)) if !data.lines.is_empty() => {
            let count = data.lines.len();
            buffer.extend(
                data.lines
                    .into_iter()
                    .map(|line| truncate_chars(line, limits.max_line_chars)),
            );
            count
        }
        (BlockKind::Chart(_), BlockBuffer::Chart(buffer)) if !data.rows.is_empty() => {
            let rows = std::sync::Arc::make_mut(&mut buffer.rows);
            let before = rows.len();
            rows.extend(data.rows.into_iter().filter(Value::is_object));
            buffer.total += (rows.len() - before) as u64;
            rows.len() - before
        }
        (BlockKind::Table(table), BlockBuffer::Table(buffer)) if !data.rows.is_empty() => {
            buffer.extend(data.rows.iter().map(|row| table_row(row, &table.columns)));
            data.rows.len()
        }
        (BlockKind::Steps(steps), _) if !data.items.is_empty() => {
            let count = data.items.len();
            steps.items.extend(data.items);
            count
        }
        (BlockKind::Md(md), _) if !data.lines.is_empty() => {
            let count = data.lines.len();
            for line in data.lines {
                if !md.text.is_empty() && !md.text.ends_with('\n') {
                    md.text.push('\n');
                }
                md.text.push_str(&line);
            }
            count
        }
        (kind, _) => {
            let type_name = kind.type_name();
            panel.invalid(format!(
                "append `{block_id}`: {type_name} block does not accept this data"
            ));
            return;
        }
    };
    enforce_capacity(block, limits);
    measure::widen_after_append(block, appended);
    block.rev = rev;
    queue_markdown_measure(&panel.id, block, work);
    panel.touch();
}

fn insert_block(
    blocks: &mut Vec<PanelBlock>,
    anchor: InsertAnchor,
    block: PanelBlock,
) -> Result<(), String> {
    fn place(
        blocks: &mut Vec<PanelBlock>,
        target: &str,
        offset: usize,
        block: &mut Option<PanelBlock>,
    ) -> bool {
        if let Some(index) = blocks
            .iter()
            .position(|candidate| candidate.id.as_deref() == Some(target))
        {
            blocks.insert(index + offset, block.take().expect("placed once"));
            return true;
        }
        blocks
            .iter_mut()
            .any(|candidate| place(&mut candidate.children, target, offset, block))
    }
    let mut slot = Some(block);
    match anchor {
        InsertAnchor::End => {
            blocks.push(slot.take().expect("block"));
            Ok(())
        }
        InsertAnchor::After(target) => place(blocks, &target, 1, &mut slot)
            .then_some(())
            .ok_or_else(|| format!("insert: unknown block id `{target}`")),
        InsertAnchor::Before(target) => place(blocks, &target, 0, &mut slot)
            .then_some(())
            .ok_or_else(|| format!("insert: unknown block id `{target}`")),
        InsertAnchor::Parent(target) => match find_block_mut(blocks, &target) {
            Some(parent) if parent.kind.is_container() => {
                parent.children.push(slot.take().expect("block"));
                Ok(())
            }
            Some(_) => Err(format!("insert: `{target}` is not a row/col container")),
            None => Err(format!("insert: unknown block id `{target}`")),
        },
    }
}

fn remove_block(blocks: &mut Vec<PanelBlock>, id: &str) -> bool {
    if let Some(index) = blocks
        .iter()
        .position(|block| block.id.as_deref() == Some(id))
    {
        blocks.remove(index);
        return true;
    }
    blocks
        .iter_mut()
        .any(|block| remove_block(&mut block.children, id))
}

/// 面板状态点的语义色；前端只把它映射成自己的颜色，语义只在 [`state_tone`] 决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateTone {
    /// 运行中（有运行状态或仍有生产者）。
    Primary,
    /// 正常结束：`status ok`，或生产者正常退出。
    Success,
    /// 生产者异常断开（watch 被杀、崩溃）。
    Warning,
    /// `status failed`。
    Danger,
    /// 没有运行状态的静态内容。
    Muted,
}

/// 面板状态 -> 状态点语义色，TUI 与 GUI 共用。
///
/// 示例：Interrupted -> `Warning`；`status failed` -> `Danger`；`status ok` 或 Ended -> `Success`；
/// `status running` 或 Live -> `Primary`；无状态的 Static -> `Muted`。
pub fn state_tone(panel: &Panel) -> StateTone {
    match (&panel.status, panel.lifecycle) {
        (_, Lifecycle::Interrupted) => StateTone::Warning,
        (Some((RunState::Failed, _)), _) => StateTone::Danger,
        (Some((RunState::Ok, _)), _) | (_, Lifecycle::Ended) => StateTone::Success,
        (Some((RunState::Running, _)), _) | (None, Lifecycle::Live) => StateTone::Primary,
        (None, Lifecycle::Static) => StateTone::Muted,
    }
}

/// 面板标题栏状态文字，按界面语言：运行中 / 已结束 · 成功 / 失败 · 用时。
/// 示例：英文、失败、`exit 1` -> `failed · exit 1 · 4.2s`；中文 -> `失败 · exit 1 · 4.2s`。
pub fn status_label(panel: &Panel, language: AppLanguage, now: Instant) -> String {
    if panel.lifecycle == Lifecycle::Static && panel.status.is_none() {
        // 单次命令打开的静态内容：没有运行状态，也不计时。
        return String::new();
    }
    let elapsed = format_elapsed(panel.elapsed(now));
    let word = |word| i18n::text(language, word);
    let with = |state, text: &Option<String>| match text {
        Some(text) => format!("{} · {text}", word(state)),
        None => word(state).to_string(),
    };
    let state = match (&panel.status, panel.lifecycle) {
        (_, Lifecycle::Interrupted) => word("interrupted").to_string(),
        (Some((RunState::Ok, text)), _) => with("done", text),
        (Some((RunState::Failed, text)), _) => with("failed", text),
        (Some((RunState::Running, Some(text))), _) => text.clone(),
        (_, Lifecycle::Ended) => word("ended").to_string(),
        _ => word("running").to_string(),
    };
    format!("{state} · {elapsed}")
}

/// 时长显示：`4.2s`、`3m05s`、`1h02m`。
pub fn format_elapsed(elapsed: std::time::Duration) -> String {
    let secs = elapsed.as_secs();
    if secs < 60 {
        format!("{:.1}s", elapsed.as_secs_f64())
    } else if secs < 3600 {
        format!("{}m{:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h{:02}m", secs / 3600, (secs % 3600) / 60)
    }
}

/// 表格单元格 / stat 文本（供渲染端复用）。
pub fn cell_text(value: &Value) -> String {
    display_text(value)
}

#[cfg(test)]
#[path = "model_test.rs"]
mod tests;
