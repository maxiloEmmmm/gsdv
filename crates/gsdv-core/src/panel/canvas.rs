//! Live Panel 画布几何：块宽度单位、最小宽度、row 子块分配、画布延伸宽度与面板视口。
//!
//! 单位统一用 spec px（与 ```` ```chart ```` 的 `width` / `height` 相同）：终端里 8px = 1 列、
//! 16px = 1 行；GUI 里宽 1px = 1pt、高 1px = 1.5pt（与 Markdown 图表一致）。
//! 前端把 px 换成自己的单位后调用这里的分配函数，保证 TUI 与 GUI 排版规则相同。
//! 块的固有宽度由 [`super::measure`] 在内容变化时测好缓存在块上，这里只做算术。

use super::model::{PanelBlock, WorkspacePanels};
use super::protocol::{BlockKind, PanelLayout};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// 终端一列对应的 spec px。
pub const PX_PER_COLUMN: u32 = crate::chart_block::PX_PER_COLUMN as u32;
/// 终端一行对应的 spec px。
pub const PX_PER_ROW: u32 = crate::chart_block::PX_PER_ROW as u32;
/// 块声明宽度下限（px）：再窄放不下一个词。
pub const MIN_BLOCK_WIDTH_PX: u32 = 40;
/// 块声明宽度上限（px）：防止写错的值撑出巨大画布。
pub const MAX_BLOCK_WIDTH_PX: u32 = 8192;

/// 一个前端的画布度量：px 换算与 row 间距。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasMetrics {
    /// 每 spec px 对应的前端单位（GUI 1.0 pt，TUI 1/8 列）。
    pub units_per_px: f32,
    /// row 子块之间的间距（前端单位）。
    pub gap: f32,
    /// 任何块最少分到的宽度（前端单位）：没有内容的块也不缩成 0。
    pub min_flex: f32,
    /// 文字类块（md、table、log、steps）最小宽度的上限（spec px）：前端把宽的代码、图、日志放在块内各自横向
    /// 滚动、步骤文字折行时，块只要一行可读文字的宽度（GUI 240）；随画布一起滚动的前端不设限（TUI
    /// `u32::MAX`）。
    pub text_max_px: u32,
}

impl CanvasMetrics {
    /// 块声明的宽度（前端单位）；没声明返回 `None`。
    ///
    /// 适用场景：绘制 / 测量前决定块宽。示例：TUI、`width: 640` -> `Some(80.0)`。
    pub fn declared(&self, block: &PanelBlock) -> Option<f32> {
        block
            .width
            .map(|px| (px as f32 * self.units_per_px).floor().max(1.0))
    }

    /// 块不被压缩所需的最小宽度（前端单位）：声明宽度优先；`autoFit` 的块只要 `min_flex`（内容在块内压缩）；
    /// row 为子块之和加间距，col 为最宽的子块，叶子块为 model 缓存的固有宽度。
    ///
    /// 适用场景：分配 row 与决定画布宽度。示例：TUI、row `[日志 480px, md 320px]`、间距 2 -> 102；
    /// `autoFit` 的日志 -> `min_flex`。
    pub fn min_width(&self, block: &PanelBlock) -> f32 {
        if let Some(width) = self.declared(block) {
            return width;
        }
        if block.fit {
            return self.min_flex;
        }
        let width = match &block.kind {
            BlockKind::Row(_) => {
                block
                    .children
                    .iter()
                    .map(|child| self.min_width(child))
                    .sum::<f32>()
                    + self.gap * block.children.len().saturating_sub(1) as f32
            }
            BlockKind::Col(_) => block
                .children
                .iter()
                .map(|child| self.min_width(child))
                .fold(0.0, f32::max),
            BlockKind::Md(_) | BlockKind::Table(_) | BlockKind::Log(_) | BlockKind::Steps(_) => {
                let natural = block.measure.natural.min(self.text_max_px);
                (natural as f32 * self.units_per_px).ceil()
            }
            _ => (block.measure.natural as f32 * self.units_per_px).ceil(),
        };
        width.max(self.min_flex)
    }

    /// 块实际使用的宽度：声明宽度优先；否则取父级给的宽度，但不窄于块的最小宽度
    /// （放不下时超出父级，画布横向延伸；`autoFit` 的块最小宽度只是 `min_flex`，不延伸）。
    ///
    /// 适用场景：递归绘制每个块。示例：未声明、父级 400、日志最小 600 -> 600；同一日志带 `autoFit` -> 400。
    pub fn block_width(&self, block: &PanelBlock, available: f32) -> f32 {
        self.declared(block)
            .unwrap_or_else(|| available.max(self.min_width(block)))
    }

    /// row 子块宽度：声明宽度原样保留；其余子块先保证各自的最小宽度，多出的宽度按 `weights`
    /// 分配（按比例分到的份额低于最小宽度的子块固定在最小宽度，剩余再分给其他子块）。
    /// 宽度之和超过 row 时 row 向右延伸，由画布横向滚动查看。
    ///
    /// 适用场景：绘制 / 测量 row。示例：GUI row 600、子块 `[200px, 最小 40]`、间距 8 -> `[200, 392]`；
    /// row 400、子块最小 `[480, 320]` -> `[480, 320]`（总宽 808，超出视口）。
    pub fn row_widths(&self, block: &PanelBlock, width: f32) -> Vec<f32> {
        let count = block.children.len();
        if count == 0 {
            return Vec::new();
        }
        let weights = match &block.kind {
            BlockKind::Row(container) | BlockKind::Col(container) => container.weights.as_slice(),
            _ => &[],
        };
        let weight = |index: usize| {
            weights
                .get(index)
                .copied()
                .filter(|weight| weight.is_finite() && *weight > 0.0)
                .unwrap_or(1.0)
        };
        let mut widths = Vec::with_capacity(count);
        let mut flex = Vec::with_capacity(count);
        let mut remaining = width - self.gap * (count - 1) as f32;
        for (index, child) in block.children.iter().enumerate() {
            let width = self.min_width(child);
            match self.declared(child) {
                Some(_) => remaining -= width,
                None => flex.push(index),
            }
            widths.push(width);
        }
        // 按权重注水：份额不够最小宽度的子块固定在最小宽度，退出后重新分配剩余宽度。
        loop {
            let total = flex.iter().map(|index| weight(*index)).sum::<f32>();
            if flex.is_empty() || total <= 0.0 {
                break;
            }
            let share = |index: usize| (remaining * weight(index) / total).floor();
            let (pinned, free): (Vec<usize>, Vec<usize>) = flex
                .iter()
                .partition(|index| share(**index) < widths[**index]);
            if pinned.is_empty() {
                for index in free {
                    widths[index] = share(index);
                }
                break;
            }
            remaining -= pinned.iter().map(|index| widths[*index]).sum::<f32>();
            flex = free;
        }
        widths
    }

    /// 块在画布上占用的宽度（含子块溢出）：用于决定画布能横向滚动多远。
    ///
    /// 适用场景：每帧计算画布宽度。示例：视口 400、row 子块声明 `[480px, 480px]`、间距 8 -> 968。
    pub fn extent(&self, block: &PanelBlock, available: f32) -> f32 {
        let width = self.block_width(block, available);
        match &block.kind {
            BlockKind::Row(_) => {
                let children = self
                    .row_widths(block, width)
                    .into_iter()
                    .zip(&block.children)
                    .map(|(child_width, child)| self.extent(child, child_width))
                    .sum::<f32>();
                let gaps = self.gap * block.children.len().saturating_sub(1) as f32;
                width.max(children + gaps)
            }
            BlockKind::Col(_) => block
                .children
                .iter()
                .map(|child| self.extent(child, width))
                .fold(width, f32::max),
            _ => width,
        }
    }

    /// 整个画布宽度：至少是视口宽度，块的最小宽度超出视口时向右延伸。
    ///
    /// 适用场景：设置滚动区内容宽度。示例：视口 400、所有块最小宽度都不超过 400 -> 400。
    pub fn canvas_width(&self, blocks: &[PanelBlock], viewport: f32) -> f32 {
        blocks
            .iter()
            .map(|block| self.extent(block, viewport))
            .fold(viewport, f32::max)
    }
}

/// 显示面板的前端：能画什么由它决定（桌面有公式、图片、TikZ、Typst，终端没有）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelSurface {
    /// `gsdv tui`。
    Terminal,
    /// 桌面窗口。
    Desktop,
}

impl PanelSurface {
    /// 回执和命令输出里的词。示例：`Desktop` -> `"desktop"`。
    pub fn word(self) -> &'static str {
        match self {
            Self::Terminal => "terminal",
            Self::Desktop => "desktop",
        }
    }

    /// 从回执里的词解析；不认识的词返回 `None`。示例：`"terminal"` -> `Terminal`。
    fn from_word(word: &str) -> Option<Self> {
        [Self::Terminal, Self::Desktop]
            .into_iter()
            .find(|surface| surface.word() == word)
    }
}

/// 面板正文的可见尺寸（spec px），和显示它的前端。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelViewport {
    /// 可见宽度（px）。
    pub width: u32,
    /// 可见高度（px）。
    pub height: u32,
    /// 谁量的；旧版 gsdv 的回执里没有，为 `None`。
    pub surface: Option<PanelSurface>,
}

/// 命令输出里的写法。示例：桌面 640 x 480 -> `640x480 px (desktop)`；不知道前端 -> `640x480 px`。
impl std::fmt::Display for PanelViewport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{} px", self.width, self.height)?;
        match self.surface {
            Some(surface) => write!(f, " ({})", surface.word()),
            None => Ok(()),
        }
    }
}

impl PanelViewport {
    /// 终端格子换算：8px 一列、16px 一行。
    ///
    /// 适用场景：TUI 面板正文。示例：80 列 x 30 行 -> 640 x 480。
    pub fn from_cells(columns: u16, rows: u16) -> Self {
        Self {
            width: u32::from(columns) * PX_PER_COLUMN,
            height: u32::from(rows) * PX_PER_ROW,
            surface: Some(PanelSurface::Terminal),
        }
    }

    /// GUI points 换算：宽 1pt = 1px，高按 `points_per_height_px`。
    ///
    /// 适用场景：GUI 面板正文。示例：`(600, 720)`、1.5 -> 600 x 480。
    pub fn from_points(width: f32, height: f32, points_per_height_px: f32) -> Self {
        let px = |value: f32| value.max(0.0).round() as u32;
        Self {
            width: px(width),
            height: px(height / points_per_height_px.max(f32::EPSILON)),
            surface: Some(PanelSurface::Desktop),
        }
    }

    /// 回执里的 JSON。示例：`{"width":640,"height":480,"surface":"desktop"}`。
    pub fn to_value(self) -> Value {
        let mut value = json!({"width": self.width, "height": self.height});
        if let Some(surface) = self.surface {
            value["surface"] = surface.word().into();
        }
        value
    }

    /// 从回执 JSON 解析；缺宽或高返回 `None`，`surface` 可以没有。
    pub fn from_value(value: &Value) -> Option<Self> {
        let field = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
        };
        Some(Self {
            width: field("width")?,
            height: field("height")?,
            surface: value
                .get("surface")
                .and_then(Value::as_str)
                .and_then(PanelSurface::from_word),
        })
    }
}

/// 每种 `layout` 新开面板（默认分栏）时的正文视口。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LayoutViewports {
    /// `auto`。
    pub auto: Option<PanelViewport>,
    /// `right`。
    pub right: Option<PanelViewport>,
    /// `bottom`。
    pub bottom: Option<PanelViewport>,
    /// `modal`。
    pub modal: Option<PanelViewport>,
}

impl LayoutViewports {
    /// 按 layout 取视口。示例：`Right` -> `self.right`。
    pub fn get(&self, layout: PanelLayout) -> Option<PanelViewport> {
        match layout {
            PanelLayout::Auto => self.auto,
            PanelLayout::Right => self.right,
            PanelLayout::Bottom => self.bottom,
            PanelLayout::Modal => self.modal,
        }
    }
}

/// 前端按当前窗口算出的面板视口（只在变化时经 `AppEvent` 投递）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PanelViewports {
    /// `panels` 所属的 workspace（当前 active）。
    pub workspace: Option<PathBuf>,
    /// 新面板按 layout 的视口。
    pub layouts: LayoutViewports,
    /// 已有面板各自的视口（含用户拖动的分栏）。
    pub panels: Vec<(String, PanelViewport)>,
}

impl PanelViewports {
    /// 面板的可见视口：已算过的面板用自己的；否则按它的 layout（不存在时按 `auto`）。
    ///
    /// 适用场景：单次命令回执。示例：新开的 right 面板 -> `layouts.right`。
    pub fn lookup(
        &self,
        workspace: &Path,
        panels: Option<&WorkspacePanels>,
        id: &str,
    ) -> Option<PanelViewport> {
        if self.workspace.as_deref() == Some(workspace)
            && let Some((_, viewport)) = self.panels.iter().find(|(panel, _)| panel == id)
        {
            return Some(*viewport);
        }
        let layout = panels
            .and_then(|panels| panels.panel(id))
            .map_or(PanelLayout::Auto, |panel| panel.layout());
        self.layouts.get(layout).or(self.layouts.auto)
    }
}
