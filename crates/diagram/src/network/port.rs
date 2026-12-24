//! 连接桩（G6 `ports`）：边端点落在桩上，非简单桩（半径 > 0）画成节点框上的小圆。
//!
//! 选桩与 G6 `findPort` 一致：边指定了桩就用它；没指定时，在本节点的桩与对端的连接点（对端有桩时是
//! 它所有的桩，否则是它的中心）之间取最近的一对。字符格里一个桩占边框上的一格（[`cells`]），边从那一格
//! 垂直离开框；框太小（不到 3×3 格）时没有桩，端点仍裁到框上。

use super::{End, NetNode, NetPort};
use vizshape::geom::{Point, Prim, Rect, Role, ShapeKind, Symbol};

/// 桩的位置（节点框里按比例）。示例：框 `(0,0,40,40)`、`at = (1, 0.5)` -> `(40, 20)`。
fn at(r: Rect, p: &NetPort) -> Point {
    Point::new(r.x + r.w * p.at.0, r.y + r.h * p.at.1)
}

/// 边的一端用哪个桩：给了 `port` 就是它，否则离对端最近的。端点不是节点、节点没有桩时返回 `None`。
///
/// 示例：节点框 `(0,0,40,40)`、桩 `left` 与 `right`、对端在右边 -> `right` 的下标。
pub fn pick(
    nodes: &[NetNode],
    end: End,
    port: Option<usize>,
    rect: Rect,
    other: End,
    other_rect: Rect,
) -> Option<usize> {
    let End::Node(n) = end else { return None };
    let ports = &nodes.get(n)?.ports;
    if let Some(k) = port.filter(|&k| k < ports.len()) {
        return Some(k);
    }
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
    (0..ports.len()).min_by(|&a, &b| near(a).total_cmp(&near(b)))
}

/// 端点换成桩的几何：选中的桩（见 [`pick`]）的小圆；简单桩或 `linkToCenter` 是一个点。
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
    let k = pick(nodes, end, port, rect, other, other_rect)?;
    let End::Node(n) = end else { return None };
    let ports = &nodes.get(n)?.ports;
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

/// 字符格里的一个桩。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellPort {
    /// 画桩的那一格（边框上）的中心。
    pub cell: Point,
    /// 边接上去的点：那一格朝外的一边的中点。
    pub attach: Point,
}

/// 桩所在的边（0 左、1 右、2 上、3 下）与沿这条边的位置。示例：`(1, 0.25)` -> `(1, 0.25)`；`(0.5, 0)` -> `(2, 0.5)`。
fn side(p: &NetPort) -> (usize, f64) {
    let (x, y) = (p.at.0.clamp(0.0, 1.0), p.at.1.clamp(0.0, 1.0));
    let far = [x, 1.0 - x, y, 1.0 - y];
    let side = (0..4)
        .min_by(|&a, &b| far[a].total_cmp(&far[b]))
        .unwrap_or(0);
    (side, if side < 2 { y } else { x })
}

/// 放得下全部桩的最小框（列, 行）：同一条边上的桩各占一格，再加两个角。没有桩时是 `(0, 0)`。
/// 示例：左边两个、右边一个 -> `(3, 4)`。
pub fn cell_room(ports: &[NetPort]) -> (f64, f64) {
    if ports.is_empty() {
        return (0.0, 0.0);
    }
    let mut count = [0usize; 4];
    for p in ports {
        count[side(p).0] += 1;
    }
    let room = |a: usize, b: usize| (count[a].max(count[b]).max(1) + 2) as f64;
    (room(2, 3), room(0, 1))
}

/// 节点的桩在字符格里的位置，与 `ports` 一一对应：各落在最近的那条边上，同一条边上的桩按位置排开、
/// 各占一格、不占角。框不到 3×3 格时返回空。
///
/// 示例：框 `(0,0,10,4)`、桩 `(0, 0.25)` 与 `(0, 0.75)` -> 左边框的第 1 行与第 2 行。
pub fn cells(rect: Rect, ports: &[NetPort]) -> Vec<CellPort> {
    if ports.is_empty() || rect.w < 3.0 || rect.h < 3.0 {
        return Vec::new();
    }
    let sides: Vec<(usize, f64)> = ports.iter().map(side).collect();
    let mut out = vec![
        CellPort {
            cell: rect.center(),
            attach: rect.center(),
        };
        ports.len()
    ];
    for edge in 0..4 {
        let mut on: Vec<usize> = (0..ports.len()).filter(|&k| sides[k].0 == edge).collect();
        on.sort_by(|&a, &b| sides[a].1.total_cmp(&sides[b].1));
        let len = if edge < 2 { rect.h } else { rect.w };
        let last = len - 2.0;
        // 先从头到尾不重叠地排，再从尾到头推回框里。
        let mut spots: Vec<f64> = Vec::with_capacity(on.len());
        for &k in &on {
            let want = (sides[k].1 * len).floor().clamp(1.0, last);
            spots.push(spots.last().map_or(want, |before| want.max(before + 1.0)));
        }
        let mut limit = last;
        for spot in spots.iter_mut().rev() {
            *spot = spot.min(limit).max(1.0);
            limit = *spot - 1.0;
        }
        for (&k, spot) in on.iter().zip(spots) {
            let (x, y) = (rect.x + spot + 0.5, rect.y + spot + 0.5);
            let (cell, attach) = match edge {
                0 => ((rect.x + 0.5, y), (rect.x, y)),
                1 => ((rect.right() - 0.5, y), (rect.right(), y)),
                2 => ((x, rect.y + 0.5), (x, rect.y)),
                _ => ((x, rect.bottom() - 0.5), (x, rect.bottom())),
            };
            out[k] = CellPort {
                cell: Point::new(cell.0, cell.1),
                attach: Point::new(attach.0, attach.1),
            };
        }
    }
    out
}

/// 字符格里节点 `i` 的非简单桩：边框上的实心圆点，颜色取填充色。示例：一个半径 4 的桩 -> 一格 `●`。
pub fn cell_prims(i: usize, node: &NetNode, cells: &[CellPort]) -> Vec<Prim> {
    node.ports
        .iter()
        .zip(cells)
        .filter(|(p, _)| p.r.is_finite() && p.r > 0.0)
        .map(|(p, c)| {
            let mut paint = p.paint;
            // 一格只有一种颜色：圆点用填充色，不铺底色。
            paint.stroke = paint.fill.or(paint.stroke);
            paint.fill = None;
            Prim::Shape {
                rect: Rect::new(c.cell.x - 0.5, c.cell.y - 0.5, 1.0, 1.0),
                kind: ShapeKind::Node(Symbol::FilledCircle),
                paint,
                role: Role::Node(i),
            }
        })
        .collect()
}
