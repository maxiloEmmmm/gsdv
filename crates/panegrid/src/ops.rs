//! 作用在任意 [`GridRow`]/[`GridColumn`] 上的权重、折叠、焦点与拖拽操作。

use crate::model::{Direction, GridColumn, GridPos, GridRow};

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
