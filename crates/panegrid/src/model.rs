//! 网格的行列 trait（"自带数据"）、坐标与焦点方向。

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
