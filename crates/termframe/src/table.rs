//! 表格排版：列宽分配与单元格折行。Markdown 表格与面板的 table 块共用。
//!
//! 规则：放得下时各列取内容宽度；放不下时窄列（编号、时间、数字）保持原宽，长列按文字多少分剩下的
//! 宽度，单元格折成多行，文字一个不丢；连每列的最小可读宽度都放不下时由调用方逐行列成 `表头: 值`。

use crate::markdown::{carry_marks, wrap_words};
use crate::text::display_width;
use unicode_width::UnicodeWidthChar;

/// 最小可读列宽的上限，断不开的一段（长路径、哈希）比它长时在列内硬断：先试宽的，让较长的单词保持完整，
/// 放不下再用窄的。
const READABLE_COLUMNS: [usize; 2] = [16, 8];
/// 处处能断的文字（中文）也至少留这么宽，不排成一列一个字；内容更短的列只要内容宽度。
const TEXT_COLUMNS: usize = 6;

/// 一列对宽度的要求：终端里是显示列数，桌面版是点，单位由调用方定，几列用同一个。
/// 示例：编号列 `{natural: 2, minimum: 2}`；长句 `{natural: 90, minimum: 6}`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Need {
    /// 内容宽度：最长的单元格。
    pub natural: usize,
    /// 最小可读宽度：最长的断不开的一段。
    pub minimum: usize,
}

/// 把 `budget` 列（不含分隔符）分给表格各列；连最小可读宽度都放不下时返回 `None`。
///
/// 适用场景：画表格前定列宽。示例：两列内容宽 `[4, 90]`、预算 40 -> `[4, 36]`；
/// 12 列长文字、预算 30 -> `None`。
pub fn column_widths(rows: &[&[String]], budget: usize) -> Option<Vec<usize>> {
    let columns = rows.iter().map(|row| row.len()).max().unwrap_or(0);
    let mut needs = vec![
        Need {
            natural: 1,
            minimum: 1,
        };
        columns
    ];
    for row in rows {
        for (need, cell) in needs.iter_mut().zip(*row) {
            for line in cell.split('\n') {
                need.natural = need.natural.max(display_width(line));
            }
            need.minimum = need.minimum.max(longest_piece(cell));
        }
    }
    share_readable(needs, budget, 1.0)
}

/// 按各列要求分 `budget`，最小可读宽度先按 16 列、放不下再按 8 列封顶，文字列至少 6 列；`unit` 是一列合多少个单位（终端 1，
/// 桌面版约 7.5 点）。还放不下时返回 `None`。
///
/// 适用场景：两个前端共用一套分宽规则。示例：`[{5, 5}, {200, 6}]`、预算 85、`unit` 1 -> `[5, 80]`；
/// 同样两列、预算 12 -> `None`。
pub fn share_readable(mut needs: Vec<Need>, budget: usize, unit: f32) -> Option<Vec<usize>> {
    READABLE_COLUMNS.iter().find_map(|&cap| {
        for need in &mut needs {
            let text = need.natural.min((TEXT_COLUMNS as f32 * unit) as usize);
            need.minimum = need.minimum.max(text).min((cap as f32 * unit) as usize);
        }
        share(&needs, budget)
    })
}

/// 按各列要求分宽度，见 [`column_widths`]。
///
/// 示例：内容 `[5, 60, 180]`、最小 `[5, 8, 8]`、预算 85 -> `[5, 23, 57]`。
fn share(needs: &[Need], budget: usize) -> Option<Vec<usize>> {
    let mut widths: Vec<usize> = needs.iter().map(|need| need.natural).collect();
    if widths.iter().sum::<usize>() <= budget {
        return Some(widths);
    }
    // 还没定宽的列的最小宽度之和。
    let mut minimum = needs.iter().map(|need| need.minimum).sum::<usize>();
    if minimum > budget {
        return None;
    }
    // 从窄到宽：不超过平均份、且其余列仍有最小宽度时保持原宽；第一个放不下的起都是长列。
    let mut order: Vec<usize> = (0..needs.len()).collect();
    order.sort_by_key(|&index| needs[index].natural);
    let mut remaining = budget;
    let mut long = order.as_slice();
    while let [index, rest @ ..] = long {
        let need = needs[*index];
        let others = minimum - need.minimum;
        if need.natural * long.len() > remaining || need.natural + others > remaining {
            break;
        }
        remaining -= need.natural;
        minimum = others;
        long = rest;
    }
    // 长列各得最小宽度，余下的按还差多少文字分；取整剩下的给靠前的长列。
    let spare = remaining - minimum;
    let missing = |index: usize| needs[index].natural - needs[index].minimum;
    let total = long.iter().map(|&index| missing(index)).sum::<usize>();
    let mut left = spare;
    for &index in long {
        let extra = spare * missing(index) / total.max(1);
        widths[index] = needs[index].minimum + extra;
        left -= extra;
    }
    for &index in long {
        if left > 0 && widths[index] < needs[index].natural {
            widths[index] += 1;
            left -= 1;
        }
    }
    Some(widths)
}

/// 最长的断不开的一段的显示宽度，数到最大的可读宽度为止；空格与宽字符处可以断。
///
/// 示例：`"p95 延迟"` -> 3；`"crates/termframe/src"` -> 16。
fn longest_piece(text: &str) -> usize {
    let (mut longest, mut run) = (0, 0);
    for ch in text.chars() {
        let width = UnicodeWidthChar::width(ch).unwrap_or(0);
        run = if matches!(ch, ' ' | '\n') {
            0
        } else {
            run + width
        };
        if width == 2 {
            run = 0;
            longest = longest.max(2);
        }
        longest = longest.max(run);
        if longest >= READABLE_COLUMNS[0] {
            return READABLE_COLUMNS[0];
        }
    }
    longest
}

/// 单元格折成不宽于 `width` 的若干行，续行缩进 `hang` 列；样式与引用标记在每一行里各自成对，
/// 不会带进隔壁的列。空单元格是一个空行。
///
/// 示例：`("alpha beta", 6, 0)` -> `["alpha", "beta"]`；`("", 6, 0)` -> `[""]`。
pub fn cell_lines(text: &str, width: usize, hang: usize) -> Vec<String> {
    if display_width(text) <= width && !text.contains('\n') {
        return vec![text.to_string()];
    }
    let limit = u16::try_from(width).unwrap_or(u16::MAX);
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let wrapped = wrap_words(line, limit, hang);
        // 单元格里自己写的空行保留。
        lines.extend(if wrapped.is_empty() {
            vec![String::new()]
        } else {
            wrapped
        });
    }
    carry_marks(lines)
}
