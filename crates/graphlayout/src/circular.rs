//! 环形布局（@antv/layout `circular`）：节点按顺序等角度放在一个圆上；给了起止半径时是螺旋，
//! `divisions` 把圆分成几段。

use crate::geom::Point;
use crate::graph::{Graph, Layout, LayoutError, Positions};
use crate::grid::pos_or;
use crate::order::{Order, arrange};
use crate::place::{finite, from_centers};

/// 环形布局的参数（字段名对应 G6 的选项）。
#[derive(Debug, Clone, PartialEq)]
pub struct CircularLayout {
    /// 视口宽（决定默认半径与圆心）。
    pub width: f64,
    /// 视口高。
    pub height: f64,
    /// 圆心（`center`）；`None` 是视口中心。
    pub center: Option<Point>,
    /// 半径（`radius`）；不给且没有起止半径时取视口短边的一半。
    pub radius: Option<f64>,
    /// 螺旋的起始半径（`startRadius`）。
    pub start_radius: Option<f64>,
    /// 螺旋的结束半径（`endRadius`）。
    pub end_radius: Option<f64>,
    /// 起始角（弧度，`startAngle`，0 在右边，顺时针为正——屏幕 y 向下）。
    pub start_angle: f64,
    /// 结束角（`endAngle`，默认 2π）。
    pub end_angle: f64,
    /// 顺时针（`clockwise`，默认是）。
    pub clockwise: bool,
    /// 分段数（`divisions`）。
    pub divisions: usize,
    /// 角度间隔的比例（`angleRatio`）。
    pub angle_ratio: f64,
    /// 节点间距（`nodeSpacing`）：给了时半径按周长 = Σ(节点尺寸 + 间距) 算。
    pub node_spacing: Option<f64>,
    /// 统一的节点尺寸（`nodeSize`）；`None` 用节点自己的尺寸（取宽高较大者）。
    pub node_size: Option<f64>,
    /// 顺序（`ordering`：默认输入顺序，`topology`，`degree`）。
    pub order: Order,
}

/// 默认：300×300 视口，整圆，顺时针，一段（@antv/layout 的默认值）。
impl Default for CircularLayout {
    fn default() -> CircularLayout {
        CircularLayout {
            width: 300.0,
            height: 300.0,
            center: None,
            radius: None,
            start_radius: None,
            end_radius: None,
            start_angle: 0.0,
            end_angle: 2.0 * std::f64::consts::PI,
            clockwise: true,
            divisions: 1,
            angle_ratio: 1.0,
            node_spacing: None,
            node_size: None,
            order: Order::Input,
        }
    }
}

impl Layout for CircularLayout {
    /// 环形布局。示例：4 个节点、300×300 视口 -> 半径 150 的圆上，角度 0、90°、180°、270°。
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
        let order = arrange(graph, &self.order);
        let positive = |v: Option<f64>| v.filter(|v| v.is_finite() && *v > 0.0);
        let mut radius = positive(self.radius);
        let mut start_r = positive(self.start_radius);
        let mut end_r = positive(self.end_radius);
        if let Some(sp) = self.node_spacing.filter(|v| v.is_finite() && *v != 0.0) {
            let perimeter: f64 = graph
                .nodes
                .iter()
                .map(|nd| {
                    let s = self.node_size.unwrap_or(nd.width.max(nd.height));
                    finite(s) + sp
                })
                .sum();
            radius = Some(perimeter / (2.0 * std::f64::consts::PI));
        } else if radius.is_none() && start_r.is_none() && end_r.is_none() {
            radius = Some(w.min(h) / 2.0);
        } else if start_r.is_none() && end_r.is_some() {
            start_r = end_r;
        } else if start_r.is_some() && end_r.is_none() {
            end_r = start_r;
        }
        let (a0, a1) = (finite(self.start_angle), finite(self.end_angle));
        let step = (a1 - a0) / n as f64 * finite(self.angle_ratio);
        let divisions = self.divisions.clamp(1, n);
        let per_div = n.div_ceil(divisions);
        let div_angle = 2.0 * std::f64::consts::PI / divisions as f64;
        for (i, &v) in order.iter().enumerate() {
            let r = match (radius, start_r, end_r) {
                (Some(r), _, _) => r,
                (None, Some(s), Some(e)) => s + i as f64 * (e - s) / (n - 1) as f64,
                _ => 10.0 + i as f64 * 100.0 / (n - 1) as f64,
            };
            let theta = (i % per_div) as f64 * step + div_angle * (i / per_div) as f64;
            let angle = if self.clockwise {
                a0 + theta
            } else {
                a1 - theta
            };
            centers[v] = Point::new(c.x + angle.cos() * r, c.y + angle.sin() * r);
        }
        Ok(from_centers(graph, &centers))
    }
}
