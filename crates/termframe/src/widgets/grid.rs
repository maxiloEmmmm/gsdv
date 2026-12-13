//! 行列 pane 网格的格子布局：把 [`panegrid`] 的行列模型（权重、折叠）排成屏幕矩形、
//! 恢复条与分隔条。模型、焦点与权重操作在 `panegrid` crate。

use crate::geom::{Rect, weighted_lengths_into};
use panegrid::{GridColumn, GridPos, GridRow};

/// 布局尺寸参数（字符格）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridMetrics {
    /// 相邻可见行/列之间分隔条的宽度。
    pub splitter: u16,
    /// 折叠行的恢复条高度。
    pub collapsed_row: u16,
    /// 折叠列的恢复条宽度。
    pub collapsed_column: u16,
}

impl Default for GridMetrics {
    fn default() -> Self {
        Self {
            splitter: 1,
            collapsed_row: 1,
            collapsed_column: 3,
        }
    }
}

/// 一个可见 pane 的位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridPane {
    /// 网格坐标。
    pub pos: GridPos,
    /// 屏幕矩形。
    pub rect: Rect,
}

/// 折叠项的恢复条。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripTarget {
    /// 折叠的整行。
    Row(usize),
    /// 折叠的某列。
    Column(GridPos),
}

/// 恢复条区域。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreStrip {
    /// 屏幕矩形。
    pub rect: Rect,
    /// 点击后恢复的对象。
    pub target: StripTarget,
}

/// 分隔条拖拽对象。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitterKind {
    /// 同一行内相邻两列。
    Columns {
        /// 行下标。
        row: usize,
        /// 左列。
        left: usize,
        /// 右列。
        right: usize,
        /// 本行可分配给列的总宽度。
        content: u16,
    },
    /// 相邻两行。
    Rows {
        /// 上行。
        top: usize,
        /// 下行。
        bottom: usize,
        /// 可分配给行的总高度。
        content: u16,
    },
}

/// 分隔条区域。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSplitter {
    /// 屏幕矩形。
    pub rect: Rect,
    /// 拖拽对象。
    pub kind: SplitterKind,
}

/// 布局结果；跨帧复用以免分配。
#[derive(Debug, Clone, Default)]
pub struct GridLayout {
    /// 可见 pane。
    pub panes: Vec<GridPane>,
    /// 恢复条。
    pub restore: Vec<RestoreStrip>,
    /// 分隔条。
    pub splitters: Vec<GridSplitter>,
    weights: Vec<f32>,
    lengths: Vec<u16>,
    column_lengths: Vec<u16>,
}

/// 计算网格布局，结果写入 `out`（复用其内存）。
pub fn layout<R: GridRow>(rows: &[R], body: Rect, metrics: GridMetrics, out: &mut GridLayout) {
    out.panes.clear();
    out.restore.clear();
    out.splitters.clear();
    let collapsed_rows = rows.iter().filter(|row| row.collapsed()).count() as u16;
    let row_splitters = rows
        .windows(2)
        .filter(|pair| !pair[0].collapsed() && !pair[1].collapsed())
        .count() as u16;
    let row_content = body
        .height
        .saturating_sub(collapsed_rows.saturating_mul(metrics.collapsed_row))
        .saturating_sub(row_splitters.saturating_mul(metrics.splitter));
    out.weights.clear();
    out.weights.extend(
        rows.iter()
            .filter(|row| !row.collapsed())
            .map(GridRow::height_weight),
    );
    weighted_lengths_into(row_content, &out.weights, &mut out.lengths);
    let mut heights = 0;
    let mut y = body.y;
    let bottom = body.bottom();
    for (row_index, row) in rows.iter().enumerate() {
        if row.collapsed() {
            let height = metrics.collapsed_row.min(bottom.saturating_sub(y));
            if height > 0 {
                out.restore.push(RestoreStrip {
                    rect: Rect::new(body.x, y, body.width, height),
                    target: StripTarget::Row(row_index),
                });
            }
            y = y.saturating_add(height);
            continue;
        }
        let row_height = out.lengths.get(heights).copied().unwrap_or_default();
        heights += 1;
        layout_row(
            row,
            row_index,
            Rect::new(body.x, y, body.width, row_height),
            metrics,
            out,
        );
        y = y.saturating_add(row_height);
        if rows
            .get(row_index + 1)
            .is_some_and(|next| !next.collapsed())
        {
            if metrics.splitter > 0 {
                let top_index = row_index;
                let bottom_index = row_index + 1;
                out.splitters.push(GridSplitter {
                    rect: Rect::new(body.x, y, body.width, metrics.splitter),
                    kind: SplitterKind::Rows {
                        top: top_index,
                        bottom: bottom_index,
                        content: row_content,
                    },
                });
            }
            y = y.saturating_add(metrics.splitter);
        }
    }
}

/// 布局一行内的列。
fn layout_row<R: GridRow>(
    row: &R,
    row_index: usize,
    rect: Rect,
    metrics: GridMetrics,
    out: &mut GridLayout,
) {
    let columns = row.columns();
    let collapsed = columns.iter().filter(|column| column.collapsed()).count() as u16;
    let splitters = columns
        .windows(2)
        .filter(|pair| !pair[0].collapsed() && !pair[1].collapsed())
        .count() as u16;
    let content = rect
        .width
        .saturating_sub(collapsed.saturating_mul(metrics.collapsed_column))
        .saturating_sub(splitters.saturating_mul(metrics.splitter));
    out.weights.clear();
    out.weights.extend(
        columns
            .iter()
            .filter(|column| !column.collapsed())
            .map(GridColumn::width_weight),
    );
    weighted_lengths_into(content, &out.weights, &mut out.column_lengths);
    let mut widths = 0;
    let mut x = rect.x;
    let right = rect.right();
    for (column_index, column) in columns.iter().enumerate() {
        let pos = GridPos {
            row: row_index,
            column: column_index,
        };
        if column.collapsed() {
            let width = metrics.collapsed_column.min(right.saturating_sub(x));
            if width > 0 && rect.height > 0 {
                out.restore.push(RestoreStrip {
                    rect: Rect::new(x, rect.y, width, rect.height),
                    target: StripTarget::Column(pos),
                });
            }
            x = x.saturating_add(width);
            continue;
        }
        let width = out.column_lengths.get(widths).copied().unwrap_or_default();
        widths += 1;
        out.panes.push(GridPane {
            pos,
            rect: Rect::new(x, rect.y, width, rect.height),
        });
        x = x.saturating_add(width);
        if columns
            .get(column_index + 1)
            .is_some_and(|next| !next.collapsed())
        {
            if metrics.splitter > 0 {
                out.splitters.push(GridSplitter {
                    rect: Rect::new(x, rect.y, metrics.splitter, rect.height),
                    kind: SplitterKind::Columns {
                        row: row_index,
                        left: column_index,
                        right: column_index + 1,
                        content,
                    },
                });
            }
            x = x.saturating_add(metrics.splitter);
        }
    }
}

#[cfg(test)]
#[path = "grid_test.rs"]
mod tests;
