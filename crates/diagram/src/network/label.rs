//! 标签的框：节点 / combo 标签按九宫格放在框外（或正中），边标签放在路径上的比例位置。

use super::Placement;
use vizshape::geom::{Point, Rect};

/// 节点 / combo 标签的框（G6 `getTextStyleByPlacement`）：`bottom` 时文字顶边贴框底、水平居中；
/// `top` 时文字底边贴框顶；`left` / `right` 时贴左 / 右边、垂直居中；角上的贴两条边；
/// `center` 在正中。`offset` 加在最后。
///
/// 示例：框 `(0,0,32,32)`、标签 40×16、`Bottom`、偏移 `(0,2)` -> `(-4, 34, 40, 16)`。
pub fn around(b: Rect, size: (f64, f64), placement: Placement, offset: (f64, f64)) -> Rect {
    let (w, h) = size;
    let c = b.center();
    let (x, y) = match placement {
        Placement::Center | Placement::Ratio(_) => (c.x - w / 2.0, c.y - h / 2.0),
        Placement::Top => (c.x - w / 2.0, b.y - h),
        Placement::Bottom => (c.x - w / 2.0, b.bottom()),
        Placement::Left => (b.x - w, c.y - h / 2.0),
        Placement::Right => (b.right(), c.y - h / 2.0),
        Placement::TopLeft => (b.x, b.y - h),
        Placement::TopRight => (b.right() - w, b.y - h),
        Placement::BottomLeft => (b.x, b.bottom()),
        Placement::BottomRight => (b.right() - w, b.bottom()),
    };
    Rect::new(x + offset.0, y + offset.1, w, h)
}

/// 标签框贴着元素的那一点（G6 文字的锚点：`right` 时左对齐、锚点在框的左边中点，`bottom` 时在上边中点，
/// 角上的取贴着元素的那个角，`center` 取中心）。`labelTransform` 绕它转。
///
/// 示例：框 `(34,10,40,16)`、`Right` -> `(34,18)`；`Bottom` -> `(54,10)`。
pub fn anchor(r: Rect, placement: Placement) -> Point {
    let c = r.center();
    match placement {
        Placement::Center | Placement::Ratio(_) => c,
        Placement::Top => Point::new(c.x, r.bottom()),
        Placement::Bottom => Point::new(c.x, r.y),
        Placement::Left => Point::new(r.right(), c.y),
        Placement::Right => Point::new(r.x, c.y),
        Placement::TopLeft => Point::new(r.x, r.bottom()),
        Placement::TopRight => Point::new(r.right(), r.bottom()),
        Placement::BottomLeft => Point::new(r.x, r.y),
        Placement::BottomRight => Point::new(r.right(), r.y),
    }
}

/// 把框绕 `pivot` 转 `angle`（弧度，顺时针），再沿转过的坐标轴平移 `shift`：返回同样大小、中心移过去的框
/// （转角另由文字图元带着，框本身仍是水平的）。
///
/// 示例：框 `(0,-5,20,10)`（中心 `(10,0)`）绕 `(0,0)` 转 π/2 -> 中心 `(0,10)` 的框 `(-10,5,20,10)`。
pub fn turn_about(r: Rect, pivot: Point, angle: f64, shift: (f64, f64)) -> Rect {
    let (s, c) = angle.sin_cos();
    let rot = |x: f64, y: f64| (x * c - y * s, x * s + y * c);
    let m = r.center();
    let (dx, dy) = rot(m.x - pivot.x + shift.0, m.y - pivot.y + shift.1);
    Rect::new(pivot.x + dx - r.w / 2.0, pivot.y + dy - r.h / 2.0, r.w, r.h)
}

/// 沿方向 `(dx, dy)` 读的文字角：朝左时转半圈（G6 `labelAutoRotate` 的 `isRevert`），横着的为 0。
///
/// 示例：`(1, 1)` -> π/4；`(-1, 1)` -> -π/4；`(-1, 0)` -> 0。
pub fn upright(dx: f64, dy: f64) -> f64 {
    if dy.abs() < 1e-9 || !(dx.is_finite() && dy.is_finite()) {
        return 0.0;
    }
    let a = dy.atan2(dx);
    let a = if dx < 0.0 {
        a + std::f64::consts::PI
    } else {
        a
    };
    // 归一到 (-π, π]。
    if a > std::f64::consts::PI {
        a - 2.0 * std::f64::consts::PI
    } else {
        a
    }
}

/// 径向标签（G6 `place-radial-labels`）：方向是 `root → 节点中心`，锚点离节点中心 `半宽 + offset`（叶子朝外、
/// 其余朝里），文字从锚点往外（叶子）/ 往里排，左半边转半圈不倒读。返回标签框（水平、中心已就位）与转角。
///
/// 示例：节点 `(90,-10,20,20)`（中心 `(100,0)`）、根 `(0,0)`、标签 30×12、offset 5、叶子 -> 框中心 `(130,0)`、
/// 角 0（锚点 `(115,0)`，文字往右排）。
pub fn radial(node: Rect, size: (f64, f64), root: Point, offset: f64, leaf: bool) -> (Rect, f64) {
    let c = node.center();
    let rad = (c.y - root.y).atan2(c.x - root.x);
    let left = rad.abs() > std::f64::consts::FRAC_PI_2;
    let (s, k) = rad.sin_cos();
    let dist = (if leaf { 1.0 } else { -1.0 }) * (node.w / 2.0 + offset);
    let at = Point::new(c.x + dist * k, c.y + dist * s);
    let angle = if left {
        rad + std::f64::consts::PI
    } else {
        rad
    };
    // 文字沿转过的 x 轴从锚点排开：G6 的 `textAlign` 是 `isLeft === isLeaf ? right : left`。
    let sign = if left == leaf { -1.0 } else { 1.0 };
    let (sa, ca) = angle.sin_cos();
    let half = sign * size.0 / 2.0;
    let m = Point::new(at.x + half * ca, at.y + half * sa);
    (
        Rect::new(m.x - size.0 / 2.0, m.y - size.1 / 2.0, size.0, size.1),
        angle,
    )
}

/// 转过 `angle` 的框的外接矩形（算整图边界、combo 内容框用）。
///
/// 示例：`(0,0,20,10)` 转 π/2 -> `(5,-5,10,20)`。
pub fn turned_bounds(r: Rect, angle: f64) -> Rect {
    if angle == 0.0 || !angle.is_finite() {
        return r;
    }
    let (s, c) = angle.sin_cos();
    let (w, h) = (
        (r.w * c).abs() + (r.h * s).abs(),
        (r.w * s).abs() + (r.h * c).abs(),
    );
    let m = r.center();
    Rect::new(m.x - w / 2.0, m.y - h / 2.0, w, h)
}

/// 边标签的框：中心在 `at`（路径上的点）加偏移。示例：`at (50,0)`、标签 20×10 -> `(40,-5,20,10)`。
pub fn on_edge(at: Point, size: (f64, f64), offset: (f64, f64)) -> Rect {
    Rect::new(
        at.x - size.0 / 2.0 + offset.0,
        at.y - size.1 / 2.0 + offset.1,
        size.0,
        size.1,
    )
}
