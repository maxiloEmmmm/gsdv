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

/// 边标签的框：中心在 `at`（路径上的点）加偏移。示例：`at (50,0)`、标签 20×10 -> `(40,-5,20,10)`。
pub fn on_edge(at: Point, size: (f64, f64), offset: (f64, f64)) -> Rect {
    Rect::new(
        at.x - size.0 / 2.0 + offset.0,
        at.y - size.1 / 2.0 + offset.1,
        size.0,
        size.1,
    )
}
