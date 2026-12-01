//! 蛇形（G6 `SnakeLayout`，`layouts/snake.ts`）：按拓扑序把节点排进 `cols` 列的网格，奇数行反向，
//! 像蛇一样来回（`clockwise` 关时第一行就从右往左）。
//!
//! G6 只接受一条路径（一个源、一个汇、中间节点一进一出），否则不排（节点都在原点）；这里总按拓扑序
//! （Kahn，与 G6 相同的队列顺序）排，环上剩下的节点按下标接在后面。

use crate::geom::Point;
use crate::graph::{Graph, Layout, LayoutError, Positions};
use crate::place::{finite, from_centers};

/// 蛇形的参数（字段名对应 G6 选项）。
#[derive(Debug, Clone, PartialEq)]
pub struct SnakeLayout {
    /// 列数（`cols`，默认 5）。
    pub cols: usize,
    /// 四周留白（`padding`，上右下左）。
    pub padding: [f64; 4],
    /// 行间距（`rowGap`；默认按视口高均分）。
    pub row_gap: Option<f64>,
    /// 列间距（`colGap`；默认按视口宽均分）。
    pub col_gap: Option<f64>,
    /// 顺时针（`clockwise`，默认真：第一行从左往右）。
    pub clockwise: bool,
    /// 节点尺寸（`nodeSize`；默认用图里最大的节点框）。
    pub node_size: Option<(f64, f64)>,
    /// 视口宽。
    pub width: f64,
    /// 视口高。
    pub height: f64,
    /// 终端适配：行列间距至少这么多 px（`None` 与 G6 一致）。
    pub fit: Option<f64>,
}

/// 默认值同 G6（5 列、顺时针、无留白），视口 640×480。
impl Default for SnakeLayout {
    fn default() -> SnakeLayout {
        SnakeLayout {
            cols: 5,
            padding: [0.0; 4],
            row_gap: None,
            col_gap: None,
            clockwise: true,
            node_size: None,
            width: 640.0,
            height: 480.0,
            fit: None,
        }
    }
}

impl Layout for SnakeLayout {
    /// 蛇形布局。示例：7 个节点连成一条链、3 列 -> 第一行 0 1 2（左到右）、第二行 3 4 5（右到左）、第三行 6。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        graph.validate()?;
        let n = graph.nodes.len();
        let cols = self.cols.clamp(1, 10_000);
        let fit = self.fit.map(|g| finite(g).max(0.0));
        let (nw, nh) = match self.node_size {
            Some((w, h)) if fit.is_none() => (finite(w), finite(h)),
            other => graph.nodes.iter().fold(
                other.map_or((0.0f64, 0.0f64), |(w, h)| (finite(w), finite(h))),
                |a, nd| (a.0.max(finite(nd.width)), a.1.max(finite(nd.height))),
            ),
        };
        let (nw, nh) = (nw.clamp(0.0, 1.0e5), nh.clamp(0.0, 1.0e5));
        let [top, right, bottom, left] = self.padding.map(|v| finite(v).clamp(-1.0e5, 1.0e5));
        let rows = n.div_ceil(cols).max(1);
        // G6：没给间距（或给 0）时按视口均分；无穷、负数、NaN 都当 0。
        let sep = |given: Option<f64>, span: f64, pad: f64, count: usize, size: f64| {
            let v = match given.map(finite) {
                Some(g) if g != 0.0 => g,
                _ => (span - pad - count as f64 * size) / (count as f64 - 1.0),
            };
            if v.is_finite() && v >= 0.0 {
                v.min(1.0e5)
            } else {
                0.0
            }
        };
        let mut col_sep = sep(self.col_gap, finite(self.width), left + right, cols, nw);
        let mut row_sep = sep(self.row_gap, finite(self.height), top + bottom, rows, nh);
        if let Some(g) = fit {
            col_sep = col_sep.max(g);
            row_sep = row_sep.max(g);
        }
        let mut centers = vec![Point::default(); n];
        for (k, v) in topo_order(graph).into_iter().enumerate() {
            let (row, col) = (k / cols, k % cols);
            let forward = (row % 2 == 0) == self.clockwise;
            let c = if forward { col } else { cols - 1 - col };
            centers[v] = Point::new(
                left + c as f64 * (nw + col_sep) + nw / 2.0,
                top + row as f64 * (nh + row_sep) + nh / 2.0,
            );
        }
        Ok(from_centers(graph, &centers))
    }
}

/// 拓扑序（Kahn：入度 0 的节点按下标入队，出边按边的顺序）；环上剩下的按下标接在后面。
///
/// 示例：边 `2 → 0`、`0 → 1` -> `[2, 0, 1]`；边 `0 → 1`、`1 → 0` -> `[0, 1]`（环，按下标）。
pub(crate) fn topo_order(graph: &Graph) -> Vec<usize> {
    let n = graph.nodes.len();
    let mut indeg = vec![0usize; n];
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in &graph.edges {
        indeg[e.target] += 1;
        adj[e.source].push(e.target);
    }
    let mut out: Vec<usize> = (0..n).filter(|&i| indeg[i] == 0).collect();
    let mut head = 0;
    while head < out.len() {
        let v = out[head];
        head += 1;
        for &t in &adj[v] {
            indeg[t] -= 1;
            if indeg[t] == 0 {
                out.push(t);
            }
        }
    }
    if out.len() < n {
        let mut seen = vec![false; n];
        for &v in &out {
            seen[v] = true;
        }
        out.extend((0..n).filter(|&i| !seen[i]));
    }
    out
}
