//! 连接桩（G6 `ports`）：边端点落在桩上，非简单桩（半径 > 0）画成节点框上的小圆。
//!
//! 选桩与 G6 `findPort` 一致：边指定了桩就用它；没指定时，在本节点的桩与对端的连接点（对端有桩时是
//! 它所有的桩，否则是它的中心）之间取最近的一对。只在矢量后端生效：字符格里桩比一格还小，
//! 端点仍裁到节点框上。

use super::{End, NetNode, NetPort};
use vizshape::geom::{Point, Prim, Rect, Role, ShapeKind, Symbol};

/// 桩的位置（节点框里按比例）。示例：框 `(0,0,40,40)`、`at = (1, 0.5)` -> `(40, 20)`。
fn at(r: Rect, p: &NetPort) -> Point {
    Point::new(r.x + r.w * p.at.0, r.y + r.h * p.at.1)
}

/// 端点换成桩的几何：选中的桩（`port`，没给时取离对端最近的）的小圆；简单桩或 `linkToCenter` 是一个点。
/// 端点不是节点、节点没有桩时返回 `None`（用节点轮廓）。
///
/// 示例：节点框 `(0,0,40,40)`、桩 `left`（`at = (0, 0.5)`、半径 4）-> `((-4,16,8,8), Circle)`。
pub fn geom(
    nodes: &[NetNode],
    end: End,
    port: Option<usize>,
    rect: Rect,
    other: End,
    other_rect: Rect,
) -> Option<(Rect, Symbol)> {
    let End::Node(n) = end else { return None };
    let ports = &nodes.get(n)?.ports;
    if ports.is_empty() {
        return None;
    }
    let k = match port.filter(|&k| k < ports.len()) {
        Some(k) => k,
        None => {
            let opposite: Vec<Point> = match other {
                End::Node(m) if nodes.get(m).is_some_and(|o| !o.ports.is_empty()) => {
                    nodes[m].ports.iter().map(|p| at(other_rect, p)).collect()
                }
                _ => vec![other_rect.center()],
            };
            let d2 = |a: Point, b: Point| (a.x - b.x).powi(2) + (a.y - b.y).powi(2);
            let near = |k: usize| {
                opposite
                    .iter()
                    .map(|&o| d2(at(rect, &ports[k]), o))
                    .fold(f64::MAX, f64::min)
            };
            (0..ports.len())
                .min_by(|&a, &b| near(a).total_cmp(&near(b)))
                .unwrap_or(0)
        }
    };
    let p = &ports[k];
    let c = at(rect, p);
    let r = if p.link_to_center || !p.r.is_finite() {
        0.0
    } else {
        p.r.clamp(0.0, 100.0)
    };
    Some((
        Rect::new(c.x - r, c.y - r, 2.0 * r, 2.0 * r),
        Symbol::Circle,
    ))
}

/// 节点 `i` 的非简单桩画成小圆（角色 `Node(i)`）。示例：一个半径 4 的桩 -> 一个 8×8 的圆。
pub fn prims(i: usize, node: &NetNode, rect: Rect) -> Vec<Prim> {
    node.ports
        .iter()
        .filter(|p| p.r.is_finite() && p.r > 0.0)
        .map(|p| {
            let c = at(rect, p);
            let r = p.r.min(100.0);
            Prim::Shape {
                rect: Rect::new(c.x - r, c.y - r, 2.0 * r, 2.0 * r),
                kind: ShapeKind::Node(Symbol::Circle),
                paint: p.paint,
                role: Role::Node(i),
            }
        })
        .collect()
}
