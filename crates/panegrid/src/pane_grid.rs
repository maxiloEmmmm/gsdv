//! 现成的网格模型 [`PaneGrid`]：每列装一组 tab。

use crate::model::{Direction, GridColumn, GridPos, GridRow};
use crate::ops::{move_focus, normalize_column_weights, normalize_focus, normalize_row_weights};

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
}
