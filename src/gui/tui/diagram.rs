//! TUI Markdown 预览（与 Live Panel md 块）里的 ```` ```mermaid ```` 块。
//!
//! 事件流（与 ```` ```chart ```` 共用 `ChartBlocks` 的同步与绘制钩子）：
//! - `batch_end` 同步预览文本里的 mermaid 块（[`DiagramBlocks::sync`]），新块派发到后台：解析并算好
//!   全部几档终端排版（舒展 → 紧凑 → 标签折行，`diagram::term::TermDiagram`），完成后投递
//!   `AppEvent::TuiDiagramBuilt`，drain 里只换入结果。UI 线程从不解析或布局。
//! - 测量（Markdown 解析缓存）按块宽度挑第一档放得下的排版，行数就是它的高度；都放不下时用最窄的
//!   一档，下面多一行横向滚动提示。
//! - 绘制只把可见行从字符格（按（档位）缓存的栅格）拷进帧里；图比预览宽时点击获得焦点，
//!   `←` / `→` 或拖动横向滚动（复用图表的焦点 / 指针路由），滚轮照常滚动预览。
//! - 解析错误画内联错误框（块内行列与改法建议）；警告不显示（`validate` / chart-check 报告）。

use super::*;
use crate::gui::diagram::DiagramError;
use crate::gui::markdown_diagram::is_mermaid_fence;
use ::diagram::term::TermDiagram;
use std::collections::HashMap;
use std::sync::Arc;
use termchart::{Input as ChartInput, Key as ChartKey};
use termdiagram::grid::{CONTINUATION, Grid};

/// 后台构建完成的图，经唯一 AppEvent 队列回到 TUI 循环。
pub(in crate::gui) struct TuiDiagramBuilt {
    /// 所属工作台 key（面板 md 块以 `PANEL_CHART_PREFIX` 开头）。
    pub workbench: String,
    /// 围栏块标识。
    pub id: u64,
    /// 排好的图或错误框正文。
    pub result: Result<Box<TermDiagram>, String>,
}

/// 后台：解析并算好全部几档排版（只在后台线程调用）。
///
/// 示例：`flowchart LR\nA-->B` -> Ok；`flowchart LR\nA[x` -> `Err("line 2:2 · …\nhint: …")`。
pub(in crate::gui) fn build_diagram(source: &str) -> Result<Box<TermDiagram>, String> {
    let text = |error: ::diagram::diag::Error| DiagramError::from_termdiagram(&error).text();
    let mut diagram = mermaid::parse(source).map(TermDiagram::new).map_err(text)?;
    diagram.geometry(0).map_err(text)?;
    for attempt in 1..::diagram::term::ATTEMPT_COUNT {
        let _ = diagram.geometry(attempt);
    }
    Ok(Box::new(diagram))
}

/// 派发后台构建（`requests` 来自 [`DiagramBlocks::take_requests`]）。
pub(in crate::gui) fn spawn_diagram_builds(
    app: &GsdvGuiApp,
    requests: Vec<(String, u64, Arc<str>)>,
) {
    for (workbench, id, source) in requests {
        let tx = app.app_event_tx.clone();
        app.background_runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || build_diagram(&source))
                .await
                .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::TuiDiagramBuilt(TuiDiagramBuilt {
                workbench,
                id,
                result,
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

enum Body {
    Pending,
    Ready {
        diagram: Box<TermDiagram>,
        /// 各档排版的字符格尺寸（失败的档为 `None`）。
        sizes: Vec<Option<(u16, u16)>>,
    },
    Failed(String),
}

/// 一个 mermaid 块。
pub(super) struct DiagramEntry {
    source: Arc<str>,
    body: Body,
    requested: bool,
    /// 栅格缓存：（档位，字符格）。
    raster: Option<(usize, Grid)>,
    /// 横向滚动列数。
    pub scroll_x: u16,
    /// 拖动起点（指针列、当时的滚动）。
    drag: Option<(u16, u16)>,
    /// 上次绘制的可见宽度与图宽（滚动上限）。
    view: (u16, u16),
}

impl DiagramEntry {
    fn new(source: Arc<str>) -> Self {
        Self {
            source,
            body: Body::Pending,
            requested: false,
            raster: None,
            scroll_x: 0,
            drag: None,
            view: (0, 0),
        }
    }
}

/// 挑排版：第一档放得下的；都放不下时取最窄的（`fits = false`）。与 `TermDiagram::render` 同规则。
fn pick(sizes: &[Option<(u16, u16)>], width: u16) -> Option<(usize, (u16, u16), bool)> {
    let mut best: Option<(usize, (u16, u16))> = None;
    for (i, size) in sizes.iter().enumerate() {
        let Some(size) = *size else { continue };
        if size.0 <= width {
            return Some((i, size, true));
        }
        if best.is_none_or(|(_, b)| size.0 < b.0) {
            best = Some((i, size));
        }
    }
    best.map(|(i, size)| (i, size, false))
}

/// 一个工作台里的全部 mermaid 块。
#[derive(Default)]
pub(super) struct DiagramBlocks {
    order: Vec<u64>,
    entries: HashMap<u64, DiagramEntry>,
}

impl DiagramBlocks {
    /// 按文档里的围栏块同步：新块等待构建，消失的丢弃；同一位置被改动的块沿用旧图直到新结果到达
    /// （编辑时不闪）。返回块集合是否变化。
    pub(super) fn sync(&mut self, sources: &[termframe::markdown::FencedSource]) -> bool {
        let blocks: Vec<_> = sources
            .iter()
            .filter(|block| is_mermaid_fence(&block.info))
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
            let replaced = self
                .order
                .get(index)
                .filter(|old| !order.contains(old))
                .and_then(|old| self.entries.remove(old));
            let entry = match replaced {
                Some(mut entry) => {
                    entry.source = source;
                    entry.requested = false;
                    if !matches!(entry.body, Body::Ready { .. }) {
                        entry.body = Body::Pending;
                    }
                    entry
                }
                None => DiagramEntry::new(source),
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

    /// 取出尚未派发的构建请求（块标识、源码）。
    pub(super) fn take_requests(&mut self) -> Vec<(u64, Arc<str>)> {
        let mut out = Vec::new();
        for id in &self.order {
            if let Some(entry) = self.entries.get_mut(id)
                && !entry.requested
            {
                entry.requested = true;
                out.push((*id, entry.source.clone()));
            }
        }
        out
    }

    /// 换入后台结果；块已消失时丢弃。返回块高度是否可能变化。
    pub(super) fn apply_built(
        &mut self,
        id: u64,
        result: Result<Box<TermDiagram>, String>,
    ) -> bool {
        let Some(entry) = self.entries.get_mut(&id) else {
            return false;
        };
        entry.raster = None;
        entry.body = match result {
            Ok(mut diagram) => {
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
                Body::Ready { diagram, sizes }
            }
            Err(message) => Body::Failed(message),
        };
        true
    }

    /// 测量：块在 `width` 列宽下占的行数。
    pub(super) fn rows(&self, id: u64, width: u16) -> u16 {
        match self.entries.get(&id).map(|entry| &entry.body) {
            Some(Body::Failed(message)) => {
                u16::try_from(titled_error_box(ERROR_TITLE, message, width).len())
                    .unwrap_or(u16::MAX)
            }
            Some(Body::Ready { sizes, .. }) => match pick(sizes, width) {
                Some((_, (_, h), fits)) => h.max(1) + u16::from(!fits),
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

    /// 横向滚动 / 拖动。返回（是否消费，是否需要重绘）。
    pub(super) fn handle_input(&mut self, id: u64, input: ChartInput) -> (bool, bool) {
        let Some(entry) = self.entries.get_mut(&id) else {
            return (false, false);
        };
        let (view, content) = entry.view;
        let max = content.saturating_sub(view);
        let before = entry.scroll_x;
        let consumed = match input {
            ChartInput::DragStart(x, _) => {
                entry.drag = Some((x, entry.scroll_x));
                true
            }
            ChartInput::Drag(x, _) => {
                if let Some((start, scroll)) = entry.drag {
                    let target = i32::from(scroll) + i32::from(start) - i32::from(x);
                    entry.scroll_x = target.clamp(0, i32::from(max)) as u16;
                }
                true
            }
            ChartInput::DragEnd(..) | ChartInput::Click(..) => {
                entry.drag = None;
                true
            }
            ChartInput::Key(ChartKey::Left) => {
                entry.scroll_x = entry.scroll_x.saturating_sub(8);
                true
            }
            ChartInput::Key(ChartKey::Right) => {
                entry.scroll_x = (entry.scroll_x + 8).min(max);
                true
            }
            _ => false,
        };
        (consumed, entry.scroll_x != before)
    }

    /// 画块的可见部分：`area` 是屏幕上的可见矩形，`skip` 是顶部滚出的行数，`width` 是块宽度。
    /// 返回可交互区域（图比视口宽时）。
    pub(super) fn draw(
        &mut self,
        lines: &mut [RenderLine],
        id: u64,
        area: TuiRect,
        skip: u16,
        width: u16,
        focused: bool,
    ) -> Option<TuiRect> {
        let palette = tui_markdown_palette();
        let entry = self.entries.get_mut(&id)?;
        match &mut entry.body {
            Body::Pending => None,
            Body::Failed(message) => {
                for (row, (text, color)) in titled_error_box(ERROR_TITLE, message, area.width)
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
                if entry.raster.as_ref().is_none_or(|(a, _)| *a != attempt) {
                    let geom = diagram.geometry(attempt).ok()?;
                    let grid = termdiagram::render::draw(geom, &diagram_theme());
                    entry.raster = Some((attempt, grid));
                }
                let (_, grid) = entry.raster.as_ref()?;
                let view = area.width.min(width);
                entry.view = (view, w);
                entry.scroll_x = entry.scroll_x.min(w.saturating_sub(view));
                // 放得下时居中（与 GUI 一致）。
                let pad = if fits { (view - w.min(view)) / 2 } else { 0 };
                for row in 0..area.height {
                    let r = skip + row;
                    let y = area.y + row;
                    if r < h {
                        draw_grid_row(
                            lines,
                            grid,
                            usize::from(r),
                            (area.x + pad, y),
                            usize::from(entry.scroll_x),
                            usize::from(view - pad),
                            palette.body,
                            palette.background,
                        );
                    } else if !fits {
                        let hint = scroll_hint(entry.scroll_x, view, w, focused);
                        let hint = clip_text(&hint, view);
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
                (!fits).then_some(TuiRect {
                    x: area.x,
                    y: area.y,
                    width: view,
                    height: area.height,
                })
            }
        }
    }

    /// 源码（测试用）。
    #[cfg(test)]
    pub(super) fn source(&self, id: u64) -> Option<&str> {
        self.entries.get(&id).map(|e| e.source.as_ref())
    }

    /// 横向滚动（测试用）。
    #[cfg(test)]
    pub(super) fn scroll_x(&self, id: u64) -> Option<u16> {
        self.entries.get(&id).map(|e| e.scroll_x)
    }
}

/// 错误框标题。
const ERROR_TITLE: &str = " mermaid error ";

/// 横向滚动提示：位置与操作。
fn scroll_hint(scroll: u16, view: u16, width: u16, focused: bool) -> String {
    let left = if scroll > 0 { "◂" } else { " " };
    let right = if scroll + view < width { "▸" } else { " " };
    let end = (scroll + view).min(width);
    let span = format!("{left}{right} {}–{end}/{width}", scroll + 1);
    if focused {
        format!(" {span} · ←/→ drag · Esc ")
    } else {
        format!(" {span} · click, ←/→ ")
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
