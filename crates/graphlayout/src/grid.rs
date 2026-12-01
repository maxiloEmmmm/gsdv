//! 网格布局（@antv/layout `grid`）：按顺序逐行填格子，行列数按视口长宽比自动定。

use crate::geom::Point;
use crate::graph::{Graph, Layout, LayoutError, Positions};
use crate::order::{Order, arrange};
use crate::place::{finite, from_centers};

/// 网格布局的参数（字段名对应 G6 的选项）。
#[derive(Debug, Clone, PartialEq)]
pub struct GridLayout {
    /// 视口宽（G6 画布宽，`width`）。
    pub width: f64,
    /// 视口高（`height`）。
    pub height: f64,
    /// 左上角（`begin`）。
    pub begin: Point,
    /// 行数（`rows`）；与 `cols` 都不给时按视口长宽比自动算。
    pub rows: Option<usize>,
    /// 列数（`cols`）。
    pub cols: Option<usize>,
    /// 格子至少放得下节点（`preventOverlap`，默认开）。
    pub prevent_overlap: bool,
    /// 格子只按节点尺寸，不按视口均分（`condense`）。
    pub condense: bool,
    /// 统一的节点尺寸（`nodeSize`）；`None` 用每个节点自己的尺寸。
    pub node_size: Option<(f64, f64)>,
    /// 节点四周的间距（`nodeSpacing`，加在尺寸上）。
    pub node_spacing: f64,
    /// 顺序（`sortBy`，默认度数从大到小）。
    pub order: Order,
    /// 手动指定的格子（`position` 回调的结果：行、列，缺一个时找空位）。
    pub positions: Vec<Option<(Option<usize>, Option<usize>)>>,
}

/// 默认：300×300 视口、防重叠、按度数排、间距 10（@antv/layout 的默认值）。
impl Default for GridLayout {
    fn default() -> GridLayout {
        GridLayout {
            width: 300.0,
            height: 300.0,
            begin: Point::default(),
            rows: None,
            cols: None,
            prevent_overlap: true,
            condense: false,
            node_size: None,
            node_spacing: 10.0,
            order: Order::Degree,
            positions: Vec::new(),
        }
    }
}

impl GridLayout {
    /// 行列数（@antv/layout 的取整与增减规则）。
    ///
    /// 示例：9 个节点、300×300 视口 -> `(3, 3)`；10 个 -> `(3, 4)`；`rows = 2` -> `(2, 5)`。
    pub fn rows_cols(&self, cells: usize) -> (usize, usize) {
        let cells = cells.max(1);
        let (mut rows, mut cols) = match (self.rows, self.cols) {
            (Some(r), Some(c)) => (r, c),
            (Some(r), None) => (r, cells.div_ceil(r.max(1))),
            (None, Some(c)) => (cells.div_ceil(c.max(1)), c),
            (None, None) => {
                let (w, h) = (pos_or(self.width, 300.0), pos_or(self.height, 300.0));
                let splits = (cells as f64 * h / w).sqrt();
                (splits.round() as usize, (w / h * splits).round() as usize)
            }
        };
        rows = rows.max(1);
        cols = cols.max(1);
        // 小的一边、大的一边（相等时 rows 算小也算大，与 JS 版本一样先改 rows）。
        let small_is_rows = rows <= cols;
        let large_is_rows = rows >= cols;
        if rows * cols > cells {
            let (sm, lg) = (rows.min(cols), rows.max(cols));
            if (sm - 1) * lg >= cells {
                set(&mut rows, &mut cols, small_is_rows, sm - 1);
            } else if (lg - 1) * sm >= cells {
                set(&mut rows, &mut cols, large_is_rows, lg - 1);
            }
        } else {
            while rows * cols < cells {
                let (sm, lg) = (rows.min(cols), rows.max(cols));
                let small_is_rows = rows <= cols;
                let large_is_rows = rows >= cols;
                if (lg + 1) * sm >= cells {
                    set(&mut rows, &mut cols, large_is_rows, lg + 1);
                } else {
                    set(&mut rows, &mut cols, small_is_rows, sm + 1);
                }
            }
        }
        (rows.max(1), cols.max(1))
    }
}

/// 改行数或列数。示例：`set(r, c, true, 4)` -> `r = 4`。
fn set(rows: &mut usize, cols: &mut usize, is_rows: bool, v: usize) {
    if is_rows {
        *rows = v.max(1);
    } else {
        *cols = v.max(1);
    }
}

/// 正的有限数，否则默认值。示例：`pos_or(0.0, 300.0) -> 300.0`；`pos_or(500.0, 300.0) -> 500.0`。
pub(crate) fn pos_or(v: f64, default: f64) -> f64 {
    if v.is_finite() && v > 0.0 { v } else { default }
}

impl Layout for GridLayout {
    /// 网格布局。示例：4 个 30×30 节点、300×300 视口 -> 2×2 网格，格子 150×150，中心在格子中央。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        graph.validate()?;
        let n = graph.nodes.len();
        let mut centers = vec![Point::new(finite(self.begin.x), finite(self.begin.y)); n];
        if n <= 1 {
            return Ok(from_centers(graph, &centers));
        }
        let (rows, cols) = self.rows_cols(n);
        let (mut cw, mut ch) = if self.condense {
            (0.0, 0.0)
        } else {
            (
                pos_or(self.width, 300.0) / cols as f64,
                pos_or(self.height, 300.0) / rows as f64,
            )
        };
        if self.prevent_overlap {
            let sp = finite(self.node_spacing);
            for node in &graph.nodes {
                let (w, h) = self.node_size.unwrap_or((node.width, node.height));
                cw = f64::max(cw, finite(w) + sp);
                ch = f64::max(ch, finite(h) + sp);
            }
        }
        let order = arrange(graph, &self.order);
        // 手动格子先占位，其余节点按顺序跳过已占的格子。
        let mut used = std::collections::HashSet::new();
        let mut manual: Vec<Option<(usize, usize)>> = vec![None; n];
        let (mut row, mut col) = (0usize, 0usize);
        let cell = |r: usize, c: usize| {
            Point::new(
                c as f64 * cw + cw / 2.0 + finite(self.begin.x),
                r as f64 * ch + ch / 2.0 + finite(self.begin.y),
            )
        };
        for &v in &order {
            if let Some(Some((r, c))) = self.positions.get(v)
                && (r.is_some() || c.is_some())
            {
                // 缺列时在该行找空列，缺行时在该列找空行（上限防止病态输入卡住）。
                let (mut r, mut c) = (r.unwrap_or(0), c.unwrap_or(0));
                let mut guard = 0;
                while used.contains(&(r, c)) && guard < n + 1 {
                    if self.positions[v].is_some_and(|(pr, _)| pr.is_none()) {
                        r += 1;
                    } else {
                        c += 1;
                    }
                    guard += 1;
                }
                used.insert((r, c));
                manual[v] = Some((r, c));
            }
            if let Some((r, c)) = manual[v] {
                centers[v] = cell(r, c);
                continue;
            }
            while used.contains(&(row, col)) {
                col += 1;
                if col >= cols {
                    col = 0;
                    row += 1;
                }
            }
            centers[v] = cell(row, col);
            used.insert((row, col));
            col += 1;
            if col >= cols {
                col = 0;
                row += 1;
            }
        }
        Ok(from_centers(graph, &centers))
    }
}
