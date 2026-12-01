//! 折线的正交路由（G6 `router: {type: 'orth'}`，移植自 G6 5.1.1 `utils/router/orth.ts`，X6 式）。
//!
//! 输入是两端的连接点（节点中心或连接桩位置）、两端节点的框与数据里的控制点；输出是让整条折线只有横竖段的
//! 拐点（不含两端），调用方再把端点裁到节点轮廓上（G6 `getEndpoints(…, true, controlPoints)`）。
//! 比较全按 G6 的精确相等（`fx === tx`），数值运算顺序也照搬，结果与 G6 一致。

use vizshape::geom::{Point, Rect};

/// 方向（G6 `Direction`）：上、下、左、右。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dir {
    /// 向上（y 减小）。
    N,
    /// 向下。
    S,
    /// 向左。
    W,
    /// 向右。
    E,
}

impl Dir {
    /// 反方向。示例：`N` -> `S`。
    fn opposite(self) -> Dir {
        match self {
            Dir::N => Dir::S,
            Dir::S => Dir::N,
            Dir::W => Dir::E,
            Dir::E => Dir::W,
        }
    }

    /// 方向角（弧度，屏幕坐标 y 向下）。示例：`S` -> π/2。
    fn radians(self) -> f64 {
        match self {
            Dir::N => -std::f64::consts::FRAC_PI_2,
            Dir::S => std::f64::consts::FRAC_PI_2,
            Dir::E => 0.0,
            Dir::W => std::f64::consts::PI,
        }
    }
}

/// 轴对齐包围盒（G6 的 `AABB`，只用 x / y）。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bbox {
    /// 左。
    x0: f64,
    /// 上。
    y0: f64,
    /// 右。
    x1: f64,
    /// 下。
    y1: f64,
}

impl Bbox {
    /// 矩形四周加内边距（上右下左）。示例：`(0,0,10,10)`、`[1;4]` -> `(-1,-1)..(11,11)`。
    fn padded(r: Rect, p: [f64; 4]) -> Bbox {
        Bbox {
            x0: r.x - p[3],
            y0: r.y - p[0],
            x1: r.x + r.w + p[1],
            y1: r.y + r.h + p[2],
        }
    }

    /// 一个点加内边距的盒子（G6 `getNodeBBox(point, padding)`）。示例：`(5,5)`、`[1;4]` -> `(4,4)..(6,6)`。
    fn around(p: Point, pad: [f64; 4]) -> Bbox {
        Bbox::padded(Rect::new(p.x, p.y, 0.0, 0.0), pad)
    }

    /// 中心。示例：`(0,0)..(10,4)` -> `(5,2)`。
    fn center(&self) -> Point {
        Point::new((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0)
    }

    /// 宽。示例：`(0,0)..(10,4)` -> 10。
    fn width(&self) -> f64 {
        self.x1 - self.x0
    }

    /// 高。示例：`(0,0)..(10,4)` -> 4。
    fn height(&self) -> f64 {
        self.y1 - self.y0
    }

    /// 两个盒子相交（含边界接触，G6 `AABB.intersects`）。示例：`(0,0)..(1,1)` 与 `(1,1)..(2,2)` -> true。
    fn intersects(&self, o: &Bbox) -> bool {
        self.x1 >= o.x0 && self.x0 <= o.x1 && self.y1 >= o.y0 && self.y0 <= o.y1
    }

    /// 合并（G6 `getCombinedBBox`）。示例：`(0,0)..(1,1)` ∪ `(2,2)..(3,3)` -> `(0,0)..(3,3)`。
    fn union(&self, o: &Bbox) -> Bbox {
        Bbox {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    /// 点在盒子里（含边界，G6 `isPointInBBox`）。示例：`(0,0)..(2,2)` 含 `(2,1)` -> true。
    fn contains(&self, p: Point) -> bool {
        p.x >= self.x0 && p.x <= self.x1 && p.y >= self.y0 && p.y <= self.y1
    }

    /// 点在边界线或其延长线上（G6 `isPointOnBBoxBoundary(p, bbox, true)`）。
    ///
    /// 示例：`(0,0)..(2,2)`，`(5,0)` -> true（上边的延长线）；`(1,1)` -> false。
    fn on_boundary_extended(&self, p: Point) -> bool {
        p.y == self.y0 || p.y == self.y1 || p.x == self.x0 || p.x == self.x1
    }

    /// 点在中心（G6 `isPointBBoxCenter`）。G6 用精确相等区分"从节点中心出发"与"从连接桩出发"；
    /// 这里的中心由矩形与留白重新算出，会差一个舍入误差，所以容差 1e-6。
    ///
    /// 示例：`(0,0)..(2,2)`，`(1,1)` -> true；`(1,0)` -> false。
    fn is_center(&self, p: Point) -> bool {
        let c = self.center();
        (p.x - c.x).abs() <= 1e-6 && (p.y - c.y).abs() <= 1e-6
    }

    /// 离点最近的边（G6 `getNearestBoundarySide`，并列时按左、右、上、下）。示例：`(0,0)..(10,10)`，`(1,5)` -> 左。
    fn nearest_side(&self, p: Point) -> Side {
        let left = p.x - self.x0;
        let right = self.x1 - p.x;
        let top = p.y - self.y0;
        let bottom = self.y1 - p.y;
        let min = left.min(right).min(top).min(bottom);
        if min == left {
            Side::Left
        } else if min == right {
            Side::Right
        } else if min == top {
            Side::Top
        } else if min == bottom {
            Side::Bottom
        } else {
            Side::Left
        }
    }

    /// 边界上离点最近的点（G6 `getNearestBoundaryPoint`）：盒内的点推到最近的边上，盒外的点夹到盒子上。
    ///
    /// 示例：`(0,0)..(10,10)`，`(1,5)` -> `(0,5)`；`(20,5)` -> `(10,5)`。
    fn nearest_point(&self, p: Point) -> Point {
        let mut r = p;
        if self.contains(p) {
            match self.nearest_side(p) {
                Side::Left => r.x = self.x0,
                Side::Right => r.x = self.x1,
                Side::Top => r.y = self.y0,
                Side::Bottom => r.y = self.y1,
            }
        } else {
            let between = |v: f64, lo: f64, hi: f64| v >= lo && v <= hi;
            r.x = if between(p.x, self.x0, self.x1) {
                p.x
            } else if p.x < self.x0 {
                self.x0
            } else {
                self.x1
            };
            r.y = if between(p.y, self.y0, self.y1) {
                p.y
            } else if p.y < self.y0 {
                self.y0
            } else {
                self.y1
            };
        }
        r
    }

    /// 按方向取尺寸（G6 `getBBoxSize`：上下取高，其余取宽）。示例：`(0,0)..(10,4)`，`Some(N)` -> 4。
    fn size(&self, d: Option<Dir>) -> f64 {
        match d {
            Some(Dir::N | Dir::S) => self.height(),
            _ => self.width(),
        }
    }
}

/// 盒子的一条边。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// 左边。
    Left,
    /// 右边。
    Right,
    /// 上边。
    Top,
    /// 下边。
    Bottom,
}

/// 一段路由：新增的拐点与最后一段的方向。
struct Route {
    /// 拐点。
    points: Vec<Point>,
    /// 最后一段的方向（不是横竖时 `None`）。
    direction: Option<Dir>,
}

/// 从 `a` 到 `b` 的方向（G6 `getDirection`）：同列时上 / 下（重合算下），同行时左 / 右，否则 `None`。
///
/// 示例：`(0,0)` → `(0,5)` -> `S`；`(0,0)` → `(3,4)` -> `None`。
fn direction(a: Point, b: Point) -> Option<Dir> {
    if a.x == b.x {
        return Some(if a.y > b.y { Dir::N } else { Dir::S });
    }
    if a.y == b.y {
        return Some(if a.x > b.x { Dir::W } else { Dir::E });
    }
    None
}

/// 把 `p` 沿 `p → r` 方向移动 `d`（G6 `moveTo`；重合时不动）。示例：`(0,0)` 朝 `(10,0)` 移 3 -> `(3,0)`。
fn move_to(p: Point, r: Point, d: f64) -> Point {
    if p.x == r.x && p.y == r.y {
        return p;
    }
    let (vx, vy) = (r.x - p.x, r.y - p.y);
    let len = (vx * vx + vy * vy).sqrt();
    Point::new(p.x + vx / len * d, p.y + vy / len * d)
}

/// 按小数位四舍五入（G6 `round`，`toFixed` 的半值向远离零取整）。示例：`(1.005, 2.4)`、0 -> `(1, 2)`。
fn round(p: Point, digits: i32) -> Point {
    let k = 10f64.powi(digits);
    Point::new((p.x * k).round() / k, (p.y * k).round() / k)
}

/// 两点距离。示例：`(0,0)`、`(3,4)` -> 5。
fn dist(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// 一个拐点 `p`，使 `p-a` 与 `p-b` 互相垂直、尽量不在盒子里（G6 `freeJoin`）。
///
/// 示例：`a (0,0)`、`b (10,10)`、盒子 `(-1,-1)..(1,1)` -> `(0,10)`。
fn free_join(a: Point, b: Point, bbox: &Bbox) -> Point {
    let p = Point::new(a.x, b.y);
    if bbox.contains(p) {
        Point::new(b.x, a.y)
    } else {
        p
    }
}

/// 点到点（G6 `pointToPoint`）：一个拐点，优先延续上一段的方向、不走回头路。
///
/// 示例：`(0,0)` → `(10,10)`，上一段向右 -> 拐点 `(10,0)`。
fn point_to_point(from: Point, to: Point, dir: Option<Dir>) -> Route {
    let p1 = Point::new(from.x, to.y);
    let p2 = Point::new(to.x, from.y);
    let d1 = direction(from, p1);
    let d2 = direction(from, p2);
    let opposite = dir.map(Dir::opposite);
    let p = if d1 == dir || (d1 != opposite && d2 != dir) {
        p1
    } else {
        p2
    };
    Route {
        points: vec![p],
        direction: direction(p, to),
    }
}

/// 节点到点（G6 `nodeToPoint`）：从中心出发时随便拐（`freeJoin`），否则从最近的边垂直离开。
///
/// 示例：中心 `(0,0)`、盒子 `(-5,-5)..(5,5)` → `(20,20)` -> 拐点 `(0,20)`。
fn node_to_point(from: Point, to: Point, from_box: &Bbox) -> Route {
    let p = if from_box.is_center(from) {
        free_join(from, to, from_box)
    } else {
        let fp = from_box.nearest_point(from);
        let horizontal = matches!(from_box.nearest_side(from), Side::Left | Side::Right);
        if horizontal {
            Point::new(to.x, fp.y)
        } else {
            Point::new(fp.x, to.y)
        }
    };
    Route {
        points: vec![p],
        direction: direction(p, to),
    }
}

/// 点到节点（G6 `pointToNode`）：一个不在目标盒子里、不走回头路的拐点；都不行时先绕出盒子再接上。
///
/// 示例：`(0,0)` → 中心 `(20,20)`、盒子 `(15,15)..(25,25)`、上一段向右 -> 拐点 `(20,0)`。
fn point_to_node(from: Point, to: Point, to_box: &Bbox, dir: Option<Dir>) -> Route {
    let tp = if to_box.is_center(to) {
        to
    } else {
        to_box.nearest_point(to)
    };
    let points = [Point::new(tp.x, from.y), Point::new(from.x, tp.y)];
    let free: Vec<usize> = (0..2)
        .filter(|&i| !to_box.contains(points[i]) && !to_box.on_boundary_extended(points[i]))
        .collect();
    let free_dir: Vec<usize> = free
        .iter()
        .copied()
        .filter(|&i| direction(points[i], from) != dir)
        .collect();
    if let Some(&first) = free_dir.first() {
        let i = free_dir
            .iter()
            .copied()
            .find(|&i| direction(from, points[i]) == dir)
            .unwrap_or(first);
        let p = points[i];
        return Route {
            points: vec![p],
            direction: direction(p, to),
        };
    }
    // 两个候选点要么在目标盒子里、要么会走回头路：取盒子里的那个，沿路由方向推出盒子，再用 freeJoin 接回来。
    // G6 在两个都"自由"但都走回头路时取不到点（undefined）；这里退到第一个候选。
    let p = (0..2)
        .find(|i| !free.contains(i))
        .map_or(points[0], |i| points[i]);
    let p2 = move_to(to, p, to_box.size(dir) / 2.0);
    let p1 = free_join(p2, from, to_box);
    Route {
        points: vec![p1, p2],
        direction: direction(p2, to),
    }
}

/// 节点到节点（G6 `nodeToNode`）：先按源节点拐，拐点落进目标盒子时反过来按目标拐，还不行时经两盒中点。
///
/// 示例：中心 `(0,0)` → 中心 `(100,100)`，两个 20px 的盒子 -> 拐点 `(0,100)`。
fn node_to_node(from: Point, to: Point, from_box: &Bbox, to_box: &Bbox) -> Route {
    let mut route = node_to_point(from, to, from_box);
    let p1 = route.points[0];
    if to_box.contains(p1) {
        route = node_to_point(to, from, to_box);
        let p2 = route.points[0];
        if from_box.contains(p2) {
            let from_border = move_to(from, p1, from_box.size(direction(from, p1)) / 2.0);
            let to_border = move_to(to, p2, to_box.size(direction(to, p2)) / 2.0);
            let mid = Point::new(
                (from_border.x + to_border.x) / 2.0,
                (from_border.y + to_border.y) / 2.0,
            );
            let start = node_to_point(from, mid, from_box);
            let end = point_to_node(mid, to, to_box, start.direction);
            route.points = vec![start.points[0], end.points[0]];
            route.direction = end.direction;
        }
    }
    route
}

/// 两个盒子相交（或点在盒子里）时的绕行（G6 `insideNode`）：从合并盒子的边界外绕过去。
///
/// 示例：两个重叠的盒子 -> 两三个落在合并盒子边界外 0.01px 处的拐点。
fn inside_node(from: Point, to: Point, from_box: &Bbox, to_box: &Bbox, dir: Option<Dir>) -> Route {
    const OFFSET: f64 = 0.01;
    let boundary = from_box.union(to_box);
    let reversed = dist(to, boundary.center()) > dist(from, boundary.center());
    let (start, end) = if reversed { (to, from) } else { (from, to) };
    let half_perimeter = boundary.height() + boundary.width();
    let p1 = match dir {
        Some(d) => {
            let r = Point::new(
                start.x + half_perimeter * d.radians().cos(),
                start.y + half_perimeter * d.radians().sin(),
            );
            move_to(boundary.nearest_point(r), r, OFFSET)
        }
        None => move_to(boundary.nearest_point(start), start, -OFFSET),
    };
    let p2 = free_join(p1, end, &boundary);
    let mut points = vec![round(p1, 2), round(p2, 2)];
    let mut last = p2;
    if round(p1, 0) == round(p2, 0) {
        // p1 与 p2 重合：从 p1 相对起点的方向转 90° 再找一个边界外的点。
        let (vx, vy) = (p1.x - start.x, p1.y - start.y);
        let len = (vx * vx + vy * vy).sqrt();
        let cos = if len > 0.0 {
            (vx / len).clamp(-1.0, 1.0)
        } else {
            1.0
        };
        let rad = cos.acos() + std::f64::consts::FRAC_PI_2;
        let q = Point::new(
            end.x + half_perimeter * rad.cos(),
            end.y + half_perimeter * rad.sin(),
        );
        let q = round(move_to(boundary.nearest_point(q), end, -OFFSET), 2);
        let p3 = free_join(p1, q, &boundary);
        points = vec![p1, p3, q];
        last = q;
    }
    if reversed {
        points.reverse();
    }
    Route {
        points,
        direction: if reversed {
            direction(p1, to)
        } else {
            direction(last, to)
        },
    }
}

/// 正交路由（G6 `orth`）：`source` / `target` 是两端的连接点（中心或桩），`sbox` / `tbox` 是两端节点的框，
/// `ctrl` 是数据里的控制点（路由会经过它们），`padding` 是节点框四周的留白（上右下左，G6 默认 10）。
/// 返回拐点（不含两端）；有非有限值时返回 `ctrl` 原样（不可信输入）。
///
/// 示例：中心 `(0,0)` 的 20px 节点 → 中心 `(100,100)` 的 20px 节点，无控制点 -> `[(0,100)]`
/// （先竖着离开源节点、再横着进目标节点）。
pub fn orth(
    source: Point,
    target: Point,
    sbox: Rect,
    tbox: Rect,
    ctrl: &[Point],
    padding: [f64; 4],
) -> Vec<Point> {
    let sbox = Bbox::padded(sbox, padding);
    let tbox = Bbox::padded(tbox, padding);
    let mut points = Vec::with_capacity(ctrl.len() + 2);
    points.push(source);
    points.extend_from_slice(ctrl);
    points.push(target);
    let len = points.len();
    let mut dir: Option<Dir> = None;
    let mut result: Vec<Point> = Vec::new();
    for from_idx in 0..len - 1 {
        let to_idx = from_idx + 1;
        let (from, to) = (points[from_idx], points[to_idx]);
        let is_orth = from.x == to.x || from.y == to.y;
        let route = if from_idx == 0 {
            if to_idx == len - 1 {
                // 源 → 目标。
                if sbox.intersects(&tbox) {
                    Some(inside_node(from, to, &sbox, &tbox, None))
                } else if !sbox.is_center(from) && !tbox.is_center(to) {
                    let fp = sbox.nearest_point(from);
                    let tp = tbox.nearest_point(to);
                    let mut r = point_to_point(fp, tp, direction(fp, tp));
                    r.points.insert(0, fp);
                    r.points.push(tp);
                    Some(r)
                } else if !is_orth {
                    Some(node_to_node(from, to, &sbox, &tbox))
                } else {
                    None
                }
            } else if sbox.contains(to) {
                // 源 → 控制点。
                Some(inside_node(
                    from,
                    to,
                    &sbox,
                    &Bbox::around(to, padding),
                    dir,
                ))
            } else if !is_orth {
                Some(node_to_point(from, to, &sbox))
            } else {
                None
            }
        } else if to_idx == len - 1 {
            // 控制点 → 目标。
            if tbox.contains(from) {
                Some(inside_node(
                    from,
                    to,
                    &Bbox::around(from, padding),
                    &tbox,
                    dir,
                ))
            } else if !is_orth {
                Some(point_to_node(from, to, &tbox, dir))
            } else {
                None
            }
        } else if !is_orth {
            // 控制点 → 控制点。
            Some(point_to_point(from, to, dir))
        } else {
            None
        };
        match route {
            Some(r) => {
                result.extend(r.points);
                dir = r.direction;
            }
            // 本来就是横竖段：方向留给下一段。
            None => dir = direction(from, to),
        }
        if to_idx < len - 1 {
            result.push(to);
        }
    }
    if result.iter().all(|p| p.x.is_finite() && p.y.is_finite()) {
        result
    } else {
        ctrl.to_vec()
    }
}
