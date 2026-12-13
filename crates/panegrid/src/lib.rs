//! 行列 pane 网格模型：可增删、折叠、按权重分配、拖拽分隔条、焦点移动。与前端无关（只依赖 std）。
//!
//! 模型基于 trait（"自带数据"）：应用为自己的行/列类型实现 [`GridRow`]/[`GridColumn`]，
//! 操作函数直接作用在应用数据上，不需要转换，也不改变应用的持久化格式。
//! 不想自己建模的项目可直接使用 [`PaneGrid`]。把模型排成屏幕矩形由前端负责
//! （TUI：`termframe::widgets::grid::layout`）。

#![warn(missing_docs)]

mod model;
mod ops;
mod pane_grid;

pub use model::{Direction, GridColumn, GridPos, GridRow};
pub use ops::{
    collapse_other_columns, collapse_other_rows, drag_columns, drag_rows, equalize_columns,
    equalize_rows, expand_all, first_visible, is_visible, move_focus, normalize_column_weights,
    normalize_focus, normalize_row_weights, transfer_weight,
};
pub use pane_grid::{PaneColumn, PaneGrid, PaneRow};

#[cfg(test)]
#[path = "panegrid_test.rs"]
mod tests;
