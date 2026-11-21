//! 行列 pane 网格：可增删、折叠、按权重分配、拖拽分隔条、焦点移动。
//!
//! 模型基于 trait（"自带数据"）：应用为自己的行/列类型实现 [`GridRow`]/[`GridColumn`]，
//! 布局与操作函数直接作用在应用数据上，不需要转换，也不改变应用的持久化格式。
//! 不想自己建模的项目可直接使用 [`PaneGrid`]。

use crate::geom::{Rect, weighted_lengths_into};

/// 网格中的一列。
pub trait GridColumn {
    /// 宽度权重。
    fn width_weight(&self) -> f32;
    /// 设置宽度权重。
    fn set_width_weight(&mut self, weight: f32);
    /// 是否折叠成恢复条。
    fn collapsed(&self) -> bool;
    /// 设置折叠。
    fn set_collapsed(&mut self, collapsed: bool);
}

/// 网格中的一行。
pub trait GridRow {
    /// 列类型。
    type Column: GridColumn;
    /// 本行的列。
    fn columns(&self) -> &[Self::Column];
    /// 本行的列（可变）。
    fn columns_mut(&mut self) -> &mut [Self::Column];
    /// 高度权重。
    fn height_weight(&self) -> f32;
    /// 设置高度权重。
    fn set_height_weight(&mut self, weight: f32);
    /// 是否折叠成恢复条。
    fn collapsed(&self) -> bool;
    /// 设置折叠。
    fn set_collapsed(&mut self, collapsed: bool);
}

/// 网格坐标。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GridPos {
    /// 行下标。
    pub row: usize,
    /// 列下标。
    pub column: usize,
}

/// 焦点移动方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// 左。
    Left,
    /// 右。
    Right,
    /// 上。
    Up,
    /// 下。
    Down,
}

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

/// 归一化列宽权重（非法值视为 1，总和为 1）。
pub fn normalize_column_weights<C: GridColumn>(columns: &mut [C]) {
    let valid = |weight: f32| {
        if weight.is_finite() && weight > 0.0 {
            weight
        } else {
            1.0
        }
    };
    let total = columns
        .iter()
        .map(|column| valid(column.width_weight()))
        .sum::<f32>();
    for column in columns {
        let weight = valid(column.width_weight());
        column.set_width_weight(if total > f32::EPSILON {
            weight / total
        } else {
            1.0
        });
    }
}

/// 归一化行高权重（非法值视为 1，总和为 1）。
pub fn normalize_row_weights<R: GridRow>(rows: &mut [R]) {
    let valid = |weight: f32| {
        if weight.is_finite() && weight > 0.0 {
            weight
        } else {
            1.0
        }
    };
    let total = rows
        .iter()
        .map(|row| valid(row.height_weight()))
        .sum::<f32>();
    for row in rows {
        let weight = valid(row.height_weight());
        row.set_height_weight(if total > f32::EPSILON {
            weight / total
        } else {
            1.0
        });
    }
}

/// 平均分配一行内的列宽。
pub fn equalize_columns<C: GridColumn>(columns: &mut [C]) {
    for column in columns.iter_mut() {
        column.set_width_weight(1.0);
    }
    normalize_column_weights(columns);
}

/// 平均分配行高。
pub fn equalize_rows<R: GridRow>(rows: &mut [R]) {
    for row in rows.iter_mut() {
        row.set_height_weight(1.0);
    }
    normalize_row_weights(rows);
}

/// 折叠除 `keep` 之外的所有列。
pub fn collapse_other_columns<C: GridColumn>(columns: &mut [C], keep: usize) {
    for (index, column) in columns.iter_mut().enumerate() {
        if index != keep {
            column.set_collapsed(true);
        }
    }
}

/// 折叠除 `keep` 之外的所有行。
pub fn collapse_other_rows<R: GridRow>(rows: &mut [R], keep: usize) {
    for (index, row) in rows.iter_mut().enumerate() {
        if index != keep {
            row.set_collapsed(true);
        }
    }
}

/// 展开所有行与列。
pub fn expand_all<R: GridRow>(rows: &mut [R]) {
    for row in rows {
        row.set_collapsed(false);
        for column in row.columns_mut() {
            column.set_collapsed(false);
        }
    }
}

/// 坐标是否指向一个可见 pane。
pub fn is_visible<R: GridRow>(rows: &[R], pos: GridPos) -> bool {
    rows.get(pos.row).is_some_and(|row| !row.collapsed())
        && rows
            .get(pos.row)
            .and_then(|row| row.columns().get(pos.column))
            .is_some_and(|column| !column.collapsed())
}

/// 第一个可见 pane。
pub fn first_visible<R: GridRow>(rows: &[R]) -> Option<GridPos> {
    rows.iter().enumerate().find_map(|(row_index, row)| {
        (!row.collapsed())
            .then(|| {
                row.columns()
                    .iter()
                    .position(|column| !column.collapsed())
                    .map(|column| GridPos {
                        row: row_index,
                        column,
                    })
            })
            .flatten()
    })
}

/// 焦点仍可见则保留，否则回到第一个可见 pane。
pub fn normalize_focus<R: GridRow>(rows: &[R], focus: Option<GridPos>) -> Option<GridPos> {
    match focus {
        Some(pos) if is_visible(rows, pos) => Some(pos),
        _ => first_visible(rows),
    }
}

/// 向指定方向移动焦点，跳过折叠项；上下移动时选列下标最近的可见列。
pub fn move_focus<R: GridRow>(rows: &[R], focus: GridPos, direction: Direction) -> Option<GridPos> {
    let row = rows.get(focus.row)?;
    let visible = |column: usize| row.columns().get(column).is_some_and(|c| !c.collapsed());
    match direction {
        Direction::Left => (0..focus.column).rev().find(|column| visible(*column)),
        Direction::Right => {
            ((focus.column + 1)..row.columns().len()).find(|column| visible(*column))
        }
        Direction::Up | Direction::Down => {
            let candidates: Box<dyn Iterator<Item = usize>> = if direction == Direction::Down {
                Box::new((focus.row + 1)..rows.len())
            } else {
                Box::new((0..focus.row).rev())
            };
            for row_index in candidates {
                let Some(target) = rows.get(row_index).filter(|row| !row.collapsed()) else {
                    continue;
                };
                if let Some(column) = nearest_visible_column(target, focus.column) {
                    return Some(GridPos {
                        row: row_index,
                        column,
                    });
                }
            }
            return None;
        }
    }
    .map(|column| GridPos {
        row: focus.row,
        column,
    })
}

/// 与首选列下标最近的可见列。
fn nearest_visible_column<R: GridRow>(row: &R, preferred: usize) -> Option<usize> {
    if row
        .columns()
        .get(preferred)
        .is_some_and(|column| !column.collapsed())
    {
        return Some(preferred);
    }
    row.columns()
        .iter()
        .enumerate()
        .filter(|(_, column)| !column.collapsed())
        .min_by_key(|(index, _)| index.abs_diff(preferred))
        .map(|(index, _)| index)
}

/// 在两个相邻权重之间转移 `delta`，两者都不低于 `min`；返回是否有变化。
pub fn transfer_weight(first: &mut f32, second: &mut f32, delta: f32, min: f32) -> bool {
    let applied = delta.clamp(min - *first, *second - min);
    if applied.abs() <= f32::EPSILON || !applied.is_finite() {
        return false;
    }
    *first += applied;
    *second -= applied;
    true
}

/// 按字符格拖动列分隔条：`delta` 为列数变化，`content` 为可分配宽度，`min_cells` 为最小宽度。
///
/// 权重按当前可见列的权重总和换算成格子，最后归一化。返回是否有变化。
pub fn drag_columns<R: GridRow>(
    row: &mut R,
    left: usize,
    right: usize,
    delta: i16,
    content: u16,
    min_cells: u16,
) -> bool {
    let columns = row.columns_mut();
    if left >= right || right >= columns.len() || content <= 1 {
        return false;
    }
    let visible = columns
        .iter()
        .filter(|column| !column.collapsed())
        .map(|column| column.width_weight().max(0.01))
        .sum::<f32>();
    let scale = visible / f32::from(content);
    let mut first = columns[left].width_weight();
    let mut second = columns[right].width_weight();
    let min = f32::from(min_cells.min(content / 2)) * scale;
    if !transfer_weight(&mut first, &mut second, f32::from(delta) * scale, min) {
        return false;
    }
    columns[left].set_width_weight(first);
    columns[right].set_width_weight(second);
    normalize_column_weights(columns);
    true
}

/// 按字符格拖动行分隔条；语义同 [`drag_columns`]。
pub fn drag_rows<R: GridRow>(
    rows: &mut [R],
    top: usize,
    bottom: usize,
    delta: i16,
    content: u16,
    min_cells: u16,
) -> bool {
    if top >= bottom || bottom >= rows.len() || content <= 1 {
        return false;
    }
    let visible = rows
        .iter()
        .filter(|row| !row.collapsed())
        .map(|row| row.height_weight().max(0.01))
        .sum::<f32>();
    let scale = visible / f32::from(content);
    let mut first = rows[top].height_weight();
    let mut second = rows[bottom].height_weight();
    let min = f32::from(min_cells.min(content / 2)) * scale;
    if !transfer_weight(&mut first, &mut second, f32::from(delta) * scale, min) {
        return false;
    }
    rows[top].set_height_weight(first);
    rows[bottom].set_height_weight(second);
    normalize_row_weights(rows);
    true
}

/// 现成的网格模型：每列装一组 tab。
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PaneGrid<T> {
    /// 行。
    pub rows: Vec<PaneRow<T>>,
    /// 焦点。
    pub focus: Option<GridPos>,
}

/// [`PaneGrid`] 的行。
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PaneRow<T> {
    /// 列。
    pub columns: Vec<PaneColumn<T>>,
    /// 高度权重。
    pub height_weight: f32,
    /// 是否折叠。
    pub collapsed: bool,
}

/// [`PaneGrid`] 的列。
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PaneColumn<T> {
    /// 列里的 tab。
    pub tabs: Vec<T>,
    /// 当前 tab 下标。
    pub active: usize,
    /// 宽度权重。
    pub width_weight: f32,
    /// 是否折叠。
    pub collapsed: bool,
}

impl<T> GridColumn for PaneColumn<T> {
    fn width_weight(&self) -> f32 {
        self.width_weight
    }
    fn set_width_weight(&mut self, weight: f32) {
        self.width_weight = weight;
    }
    fn collapsed(&self) -> bool {
        self.collapsed
    }
    fn set_collapsed(&mut self, collapsed: bool) {
        self.collapsed = collapsed;
    }
}

impl<T> GridRow for PaneRow<T> {
    type Column = PaneColumn<T>;
    fn columns(&self) -> &[PaneColumn<T>] {
        &self.columns
    }
    fn columns_mut(&mut self) -> &mut [PaneColumn<T>] {
        &mut self.columns
    }
    fn height_weight(&self) -> f32 {
        self.height_weight
    }
    fn set_height_weight(&mut self, weight: f32) {
        self.height_weight = weight;
    }
    fn collapsed(&self) -> bool {
        self.collapsed
    }
    fn set_collapsed(&mut self, collapsed: bool) {
        self.collapsed = collapsed;
    }
}

impl<T> PaneColumn<T> {
    /// 只有一个 tab 的列。
    pub fn new(tab: T) -> Self {
        Self {
            tabs: vec![tab],
            active: 0,
            width_weight: 1.0,
            collapsed: false,
        }
    }

    /// 当前 tab。
    pub fn active_tab(&self) -> Option<&T> {
        self.tabs.get(self.active)
    }
}

impl<T> PaneGrid<T> {
    /// 只有一个 pane 的网格。
    pub fn new(tab: T) -> Self {
        Self {
            rows: vec![PaneRow {
                columns: vec![PaneColumn::new(tab)],
                height_weight: 1.0,
                collapsed: false,
            }],
            focus: Some(GridPos { row: 0, column: 0 }),
        }
    }

    /// 在 `after_row` 之后插入一行（一个 pane），返回新行下标。
    pub fn add_row_after(&mut self, after_row: usize, tab: T) -> usize {
        let index = (after_row + 1).min(self.rows.len());
        self.rows.insert(
            index,
            PaneRow {
                columns: vec![PaneColumn::new(tab)],
                height_weight: 1.0,
                collapsed: false,
            },
        );
        normalize_row_weights(&mut self.rows);
        index
    }

    /// 在某行末尾追加一列，返回新列坐标。
    pub fn add_column(&mut self, row: usize, tab: T) -> Option<GridPos> {
        let target = self.rows.get_mut(row)?;
        target.columns.push(PaneColumn::new(tab));
        normalize_column_weights(&mut target.columns);
        Some(GridPos {
            row,
            column: target.columns.len() - 1,
        })
    }

    /// 移除一列（行空了就移除整行），焦点移到仍然可见的 pane。返回被移除的列。
    pub fn remove_column(&mut self, pos: GridPos) -> Option<PaneColumn<T>> {
        let row = self.rows.get_mut(pos.row)?;
        if pos.column >= row.columns.len() {
            return None;
        }
        let removed = row.columns.remove(pos.column);
        normalize_column_weights(&mut row.columns);
        if row.columns.is_empty() {
            self.rows.remove(pos.row);
            normalize_row_weights(&mut self.rows);
        }
        self.focus = normalize_focus(&self.rows, self.focus);
        Some(removed)
    }

    /// 移除整行，焦点移到仍然可见的 pane。
    pub fn remove_row(&mut self, row: usize) -> Option<PaneRow<T>> {
        if row >= self.rows.len() {
            return None;
        }
        let removed = self.rows.remove(row);
        normalize_row_weights(&mut self.rows);
        self.focus = normalize_focus(&self.rows, self.focus);
        Some(removed)
    }

    /// 移动焦点，返回是否移动。
    pub fn move_focus(&mut self, direction: Direction) -> bool {
        let Some(focus) = self.focus else {
            return false;
        };
        match move_focus(&self.rows, focus, direction) {
            Some(next) => {
                self.focus = Some(next);
                true
            }
            None => false,
        }
    }

    /// 计算布局。
    pub fn layout(&self, body: Rect, metrics: GridMetrics, out: &mut GridLayout) {
        layout(&self.rows, body, metrics, out);
    }
}

#[cfg(test)]
#[path = "grid_test.rs"]
mod tests;
