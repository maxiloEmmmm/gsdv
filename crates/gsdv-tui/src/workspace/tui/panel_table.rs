//! table 块排版：列宽与折行归 [`termframe::table`]，与 Markdown 表格同一套规则，文字不截断。

use super::*;

/// 列间空列数。
const GAP: usize = 2;

/// 把 table 块排成不宽于 `width` 的行：表头、分隔线、表体；放不下的单元格折行，有折行时行间加分隔线；
/// 连最小可读宽度都放不下时逐行列成 `列名: 值`。
///
/// 示例：列 `["name", "ms"]`、一行 `["a", "3"]`、宽 10 -> `name  ms`、10 列分隔线、`a     3`。
pub(super) fn layout(
    columns: &[String],
    rows: &VecDeque<Vec<String>>,
    width: u16,
) -> Vec<PanelRow> {
    let palette = tui_markdown_palette();
    let body = style(palette.body, false);
    let width = usize::from(width.max(1));
    let cells: Vec<&[String]> = std::iter::once(columns)
        .chain(rows.iter().map(Vec::as_slice))
        .collect();
    let count = cells.iter().map(|row| row.len()).max().unwrap_or(0);
    if count == 0 {
        let empty = ("(empty table)".to_string(), style(palette.muted, false));
        return vec![PanelRow::Styled(vec![empty])];
    }
    let rule = || PanelRow::Styled(vec![("─".repeat(width), style(palette.rule, false))]);
    let widths = width
        .checked_sub(GAP * (count - 1))
        .and_then(|budget| termframe::table::column_widths(&cells, budget));
    let Some(widths) = widths else {
        return records(columns, rows, width, rule);
    };
    // 表头单独成组：它折行时表体不必加分隔线。
    let header = row_lines(columns, &widths, style(palette.heading, true));
    let groups: Vec<Vec<PanelRow>> = rows
        .iter()
        .map(|row| row_lines(row, &widths, body))
        .collect();
    let tall = groups.iter().any(|group| group.len() > 1);
    let mut out = header;
    out.push(rule());
    for (index, group) in groups.into_iter().enumerate() {
        if tall && index > 0 {
            out.push(rule());
        }
        out.extend(group);
    }
    out
}

/// 一行单元格折好、补齐后的各行，行数是最高的一格。
///
/// 示例：`["1", "alpha beta"]`、列宽 `[1, 5]` -> `1  alpha`、`   beta `。
fn row_lines(cells: &[String], widths: &[usize], style: termframe::Style) -> Vec<PanelRow> {
    let wrapped: Vec<Vec<String>> = cells
        .iter()
        .zip(widths)
        .map(|(cell, &width)| termframe::table::cell_lines(cell, width, 0))
        .collect();
    let height = wrapped.iter().map(Vec::len).max().unwrap_or(1);
    (0..height)
        .map(|at| {
            let mut text = String::new();
            for (column, &width) in widths.iter().enumerate() {
                if column > 0 {
                    text.push_str(&" ".repeat(GAP));
                }
                let line = wrapped.get(column).and_then(|cell| cell.get(at));
                let line = line.map_or("", String::as_str);
                text.push_str(&termframe::text::pad_to_width(line, width as u16));
            }
            PanelRow::Styled(vec![(text, style)])
        })
        .collect()
}

/// 列太多的表格：每行列成若干 `列名: 值`（续行缩进 2 列，空单元格不写），行间一条分隔线；没有行时列出列名。
///
/// 示例：列 `["a", "b"]`、一行 `["1", "2"]` -> `a: 1`、`b: 2`（列名用表头色）。
fn records(
    columns: &[String],
    rows: &VecDeque<Vec<String>>,
    width: usize,
    rule: impl Fn() -> PanelRow,
) -> Vec<PanelRow> {
    let palette = tui_markdown_palette();
    let (heading, body) = (style(palette.heading, true), style(palette.body, false));
    let mut out = Vec::new();
    if rows.is_empty() {
        for name in columns {
            let lines = termframe::table::cell_lines(name, width, 2);
            out.extend(
                lines
                    .into_iter()
                    .map(|line| PanelRow::Styled(vec![(line, heading)])),
            );
        }
    }
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            out.push(rule());
        }
        for (column, cell) in row.iter().enumerate().filter(|(_, cell)| !cell.is_empty()) {
            let name = columns.get(column).filter(|name| !name.is_empty());
            let name = name.map_or(String::new(), |name| format!("{name}:"));
            let text = format!("{name} {cell}");
            for line in termframe::table::cell_lines(text.trim_start(), width, 2) {
                // 第一行开头的列名用表头色；列名自己折行时整行按正文画。
                let at = if line.starts_with(&name) {
                    name.len()
                } else {
                    0
                };
                let (name, value) = line.split_at(at);
                out.push(PanelRow::Styled(vec![
                    (name.to_string(), heading),
                    (value.to_string(), body),
                ]));
            }
        }
    }
    out
}
