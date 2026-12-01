//! 同心圆布局（@antv/layout `concentric`）：按排序值分层，值大的在内圈；相邻两层的半径差是两层
//! 最大节点尺寸的平均值。

use crate::geom::Point;
use crate::graph::{Graph, Layout, LayoutError, Positions};
use crate::grid::pos_or;
use crate::order::{Order, SortKey, arrange, degrees};
use crate::place::{finite, from_centers};

/// 同心圆布局的参数（字段名对应 G6 的选项）。
#[derive(Debug, Clone, PartialEq)]
pub struct ConcentricLayout {
    /// 视口宽。
    pub width: f64,
    /// 视口高。
    pub height: f64,
    /// 圆心（`center`）；`None` 是视口中心。
    pub center: Option<Point>,
    /// 每个节点的排序值（`sortBy` 字段的值；`None` 按度数）。
    pub values: Option<Vec<f64>>,
    /// 同一层里排序值的最大差（`maxLevelDiff`）；`None` 取最大值的 1/4。
    pub max_level_diff: Option<f64>,
    /// 每层占的弧度（`sweep`）；`None` 是 `2π - 2π / 层内节点数`。
    pub sweep: Option<f64>,
    /// 顺时针（`clockwise`）。
    pub clockwise: bool,
    /// 各层等间距（`equidistant`）。
    pub equidistant: bool,
    /// 防重叠（`preventOverlap`）：半径至少让同层相邻节点不重叠；否则缩到视口里。
    pub prevent_overlap: bool,
    /// 起始角（`startAngle`，默认 3π/2，即正上方）。
    pub start_angle: f64,
    /// 统一的节点尺寸（`nodeSize`）；`None` 用节点自己的尺寸（取较大者）。
    pub node_size: Option<f64>,
    /// 节点间距（`nodeSpacing`，加在尺寸上）。
    pub node_spacing: f64,
}

/// 默认：300×300 视口，按度数分层，从正上方顺时针，间距 10（@antv/layout 的默认值）。
impl Default for ConcentricLayout {
    fn default() -> ConcentricLayout {
        ConcentricLayout {
            width: 300.0,
            height: 300.0,
            center: None,
            values: None,
            max_level_diff: None,
            sweep: None,
            clockwise: true,
            equidistant: false,
            prevent_overlap: false,
            start_angle: 1.5 * std::f64::consts::PI,
            node_size: None,
            node_spacing: 10.0,
        }
    }
}

/// 一层：节点（按顺序）、半径、相邻节点的角度差、节点尺寸。
struct Level {
    /// 节点下标。
    nodes: Vec<usize>,
    /// 半径。
    r: f64,
    /// 相邻节点的角度差。
    d_theta: f64,
    /// 每个节点的尺寸（含间距）。
    sizes: Vec<f64>,
    /// 最大尺寸。
    max_size: f64,
}

impl Layout for ConcentricLayout {
    /// 同心圆布局。示例：星形图（中心度数 4）-> 中心在圆心，4 个叶子在外圈。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        graph.validate()?;
        let n = graph.nodes.len();
        let (w, h) = (pos_or(self.width, 300.0), pos_or(self.height, 300.0));
        let c = self
            .center
            .map(|p| Point::new(finite(p.x), finite(p.y)))
            .unwrap_or(Point::new(w / 2.0, h / 2.0));
        let mut centers = vec![c; n];
        if n <= 1 {
            return Ok(from_centers(graph, &centers));
        }
        let keys: Vec<f64> = match &self.values {
            Some(v) if v.len() == n => v.iter().map(|x| finite(*x)).collect(),
            _ => degrees(graph).into_iter().map(|d| d as f64).collect(),
        };
        let order = arrange(
            graph,
            &Order::KeysDesc(keys.iter().map(|&k| SortKey::Num(k)).collect()),
        );
        let first = keys[order[0]];
        let max_diff = self
            .max_level_diff
            .filter(|v| v.is_finite() && *v != 0.0)
            .unwrap_or(first / 4.0);
        let size = |v: usize| {
            let nd = &graph.nodes[v];
            finite(self.node_size.unwrap_or(nd.width.max(nd.height))) + finite(self.node_spacing)
        };
        let mut levels: Vec<Level> = Vec::new();
        for &v in &order {
            let new_level = match levels.last() {
                None => true,
                Some(l) => max_diff != 0.0 && (keys[l.nodes[0]] - keys[v]).abs() >= max_diff,
            };
            if new_level {
                levels.push(Level {
                    nodes: Vec::new(),
                    r: 0.0,
                    d_theta: 0.0,
                    sizes: Vec::new(),
                    max_size: 0.0,
                });
            }
            if let Some(l) = levels.last_mut() {
                l.nodes.push(v);
                let s = size(v);
                l.sizes.push(s);
                l.max_size = l.max_size.max(s);
            }
        }
        let tau = 2.0 * std::f64::consts::PI;
        for l in &mut levels {
            let k = l.nodes.len() as f64;
            let sweep = self.sweep.map(finite).unwrap_or(tau - tau / k);
            l.d_theta = sweep / (k - 1.0).max(1.0);
        }
        if self.prevent_overlap {
            let mut r: f64 = 0.0;
            for i in 0..levels.len() {
                if levels[i].nodes.len() > 1 {
                    let l = &levels[i];
                    let need = l
                        .sizes
                        .windows(2)
                        .map(|p| (p[0] + p[1]) / 2.0)
                        .fold(0.0, f64::max);
                    let (dc, ds) = (l.d_theta.cos() - 1.0, l.d_theta.sin());
                    let denom = (dc * dc + ds * ds).sqrt();
                    r = r.max(if denom > 0.0 { need / denom } else { 0.0 });
                }
                levels[i].r = r;
                if i + 1 < levels.len() {
                    r += ((levels[i].max_size + levels[i + 1].max_size) / 2.0).max(0.0);
                }
            }
        } else {
            let mut r: f64 = 0.0;
            for i in 0..levels.len().saturating_sub(1) {
                r += ((levels[i].max_size + levels[i + 1].max_size) / 2.0).max(0.0);
                levels[i + 1].r = r;
            }
            // 缩到视口里（不保证不重叠）。
            let max_half = w.min(h) / 2.0;
            let mut scale: f64 = 1.0;
            for l in &levels {
                if l.r <= 0.0 {
                    continue;
                }
                let allowed = max_half - l.max_size;
                if allowed <= 0.0 {
                    scale = 0.0;
                    break;
                }
                scale = scale.min(allowed / l.r);
            }
            let scale = scale.clamp(0.0, 1.0);
            for l in &mut levels {
                l.r *= scale;
            }
        }
        if self.equidistant {
            let mut prev = 0.0;
            let mut delta: f64 = 0.0;
            for l in &levels {
                delta = delta.max(l.r - prev);
            }
            for (i, l) in levels.iter_mut().enumerate() {
                if i == 0 {
                    prev = l.r;
                }
                l.r = prev;
                prev += delta;
            }
        }
        let a0 = finite(self.start_angle);
        let sign = if self.clockwise { 1.0 } else { -1.0 };
        for l in &levels {
            for (j, &v) in l.nodes.iter().enumerate() {
                let theta = a0 + sign * l.d_theta * j as f64;
                centers[v] = Point::new(c.x + l.r * theta.cos(), c.y + l.r * theta.sin());
            }
        }
        Ok(from_centers(graph, &centers))
    }
}
