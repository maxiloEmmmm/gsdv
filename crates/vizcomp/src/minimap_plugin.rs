//! G6 `minimap` 插件（`plugins: [{type: "minimap", …}]`，G6 v5 `plugins/minimap`）：常显、固定尺寸的整图缩略图，
//! 上面一个可拖动的遮罩表示主视图的可见区域。与 [`crate::minimap`]（浏览自带、图放不下时才出现、自动隐藏）不同，
//! 写了这个插件就总是显示。
//!
//! 只算位置与状态迁移（单位同 [`crate::pan_zoom`]：屏幕坐标是视口内偏移），不绘制：
//!
//! - 容器：`size` 大小，按 `position`（G6 `parsePlacement`）放在视口里：`x = 比例 × (视口宽 − 宽)`。
//!   视口装不下 `size` 时等比缩小到放得下（G6 不缩，会伸出画布；这里视口是页面里的一块，伸出去就被裁掉）。
//! - 缩略图：整张图（不含留白）按 `padding` 内缩后等比适应，图的中心对着容器中心（G6 `setCamera`）。
//! - 遮罩：主视图可见区域换到缩略图上，夹进容器（G6 `calculateMaskBBox`）。
//! - 拖遮罩（[`Layout::drag`]）：遮罩跟着指针移动、夹在容器里，主视图按遮罩实际移动的量平移（G6 `onMaskDrag`）。
//!   点容器的其余地方不做任何事（G6 的容器是盖在画布上的 DOM，事件到不了画布）。
//!
//! 示例：内容 2016×1016（图 2000×1000、留白 8）、视口 800×600、缩放 1、默认选项 ->
//! 容器 `(560, 440, 240, 160)`、`k = 0.11`（宽 220 / 2000）、视图在左上时遮罩 `(569.12, 464.12, 88, 66)`。

use crate::pan_zoom::{Frame, Nav, View};
use vizshape::geom::{Point, Rect};
use vizshape::style::Rgb;

/// 带不透明度的颜色（`rgba(0, 0, 0, 0.1)` -> `(Rgb(0, 0, 0), 0.1)`）。
pub type Color = (Rgb, f32);

/// 一个盒子（容器或遮罩）的样式：G6 的 `containerStyle` / `maskStyle` 是 CSS，这里只取画得出的
/// `background` 与 `border`。字段是 `None` 时不画那一项。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BoxStyle {
    /// 底色。
    pub background: Option<Color>,
    /// 边框：（宽度 px，颜色）。
    pub border: Option<(f64, Color)>,
}

/// 插件选项（G6 `MinimapOptions` 里与外观、位置有关的项）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plugin {
    /// 容器宽高（`size`，默认 `[240, 160]`）。
    pub size: (f64, f64),
    /// 缩略图内边距：上、右、下、左（`padding`，默认 10）。
    pub padding: [f64; 4],
    /// 容器位置的比例（`position`，`right-bottom` -> `(1, 1)`，`[x, y]` 比例原样）。
    pub placement: (f64, f64),
    /// 容器样式；`None` = 没写 `containerStyle`，用 G6 默认（[`Plugin::container_style`]）。
    pub container: Option<BoxStyle>,
    /// 遮罩样式；`None` = 没写 `maskStyle`，用 G6 默认（[`Plugin::mask_style`]）。
    pub mask: Option<BoxStyle>,
}

impl Default for Plugin {
    /// G6 默认：240×160、内边距 10、右下角、默认样式。示例：`Plugin::default().size` -> `(240.0, 160.0)`。
    fn default() -> Self {
        Plugin {
            size: (240.0, 160.0),
            padding: [10.0; 4],
            placement: (1.0, 1.0),
            container: None,
            mask: None,
        }
    }
}

/// G6 默认边框色 `#ddd`。
const G6_BORDER: Rgb = Rgb(0xDD, 0xDD, 0xDD);

impl Plugin {
    /// 容器样式：写了 `containerStyle` 就原样用（G6 选项是浅合并，写了就整个替换默认）；没写时浅色是 G6 默认
    /// （白底、1px `#ddd`），深色主题用图的底色 `bg` 与稍亮的边（白底在深色图上刺眼，与标题插件的暗色处理一致）。
    ///
    /// 示例：没写、浅色 -> `background (#fff, 1)`、`border (1, #ddd)`；深色、`bg #141414` -> 底 `#141414`。
    pub fn container_style(&self, dark: bool, bg: Rgb) -> BoxStyle {
        if let Some(s) = self.container {
            return s;
        }
        if dark {
            BoxStyle {
                background: Some((bg, 1.0)),
                border: Some((1.0, (bg.mix(Rgb(255, 255, 255), 0.25), 1.0))),
            }
        } else {
            BoxStyle {
                background: Some((Rgb(255, 255, 255), 1.0)),
                border: Some((1.0, (G6_BORDER, 1.0))),
            }
        }
    }

    /// 遮罩样式：写了 `maskStyle` 就原样用；没写时浅色是 G6 默认（`rgba(0, 0, 0, 0.1)` 底、1px `#ddd`），
    /// 深色主题用白色 0.12 的底与容器同色的边。
    ///
    /// 示例：没写、浅色 -> `background (#000, 0.1)`、`border (1, #ddd)`。
    pub fn mask_style(&self, dark: bool, bg: Rgb) -> BoxStyle {
        if let Some(s) = self.mask {
            return s;
        }
        if dark {
            BoxStyle {
                background: Some((Rgb(255, 255, 255), 0.12)),
                border: Some((1.0, (bg.mix(Rgb(255, 255, 255), 0.4), 1.0))),
            }
        } else {
            BoxStyle {
                background: Some((Rgb(0, 0, 0), 0.1)),
                border: Some((1.0, (G6_BORDER, 1.0))),
            }
        }
    }
}

/// 这一帧的插件布局（视口内屏幕坐标）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// 容器。
    pub rect: Rect,
    /// 内容单位 -> 缩略图像素。
    pub k: f64,
    /// 内容坐标原点（含留白的内容左上角）在视口里的位置：内容点 `p` 画在 `origin + p × k`。
    pub origin: (f64, f64),
    /// 遮罩（主视图的可见区域，已夹进容器）。
    pub mask: Rect,
}

/// 布局：`bounds` 是图本身在内容坐标里的范围（不含留白，G6 的 `getBounds('elements')`）。视口太小（放不下
/// 一个 16×16 的容器）、图是空的或内边距吃掉了整个容器时返回 `None`（不画）。
///
/// 示例：见模块文档；视口 10×10 -> `None`。
pub fn layout(view: &View, frame: &Frame, bounds: Rect, plugin: &Plugin) -> Option<Layout> {
    const MIN_SIDE: f64 = 16.0;
    let (vw, vh) = frame.viewport;
    let (w0, h0) = plugin.size;
    if vw < MIN_SIDE || vh < MIN_SIDE || w0 <= 0.0 || h0 <= 0.0 {
        return None;
    }
    // 视口装不下时等比缩小（内边距跟着缩）。
    let shrink = (vw / w0).min(vh / h0).min(1.0);
    let (w, h) = (w0 * shrink, h0 * shrink);
    let [top, right, bottom, left] = plugin.padding.map(|p| p.max(0.0) * shrink);
    let (px, py) = plugin.placement;
    let rect = Rect::new(px * (vw - w), py * (vh - h), w, h);
    let (aw, ah) = (w - left - right, h - top - bottom);
    if aw <= 0.0 || ah <= 0.0 || bounds.w <= 0.0 || bounds.h <= 0.0 {
        return None;
    }
    let k = (aw / bounds.w).min(ah / bounds.h);
    // G6 的相机对准图的中心：图心落在容器中心（与内边距是否对称无关）。
    let c = bounds.center();
    let origin = (rect.x + w / 2.0 - c.x * k, rect.y + h / 2.0 - c.y * k);
    let (x, y, vww, vhh) = view.visible(frame);
    let full = Rect::new(origin.0 + x * k, origin.1 + y * k, vww * k, vhh * k);
    Some(Layout {
        rect,
        k,
        origin,
        mask: clamp_mask(full, rect),
    })
}

/// 把遮罩夹进容器（G6 `calculateMaskBBox`：伸出去的部分截掉，宽高不为负）。
///
/// 示例：容器 `(0, 0, 240, 160)`、遮罩 `(-20, 10, 100, 60)` -> `(0, 10, 80, 60)`。
fn clamp_mask(m: Rect, c: Rect) -> Rect {
    let (mut x, mut y, mut w, mut h) = (m.x - c.x, m.y - c.y, m.w, m.h);
    if x < 0.0 {
        w = (w + x).min(c.w);
        x = 0.0;
    }
    if y < 0.0 {
        h = (h + y).min(c.h);
        y = 0.0;
    }
    if x + w > c.w {
        w = (c.w - x).max(0.0);
    }
    if y + h > c.h {
        h = (c.h - y).max(0.0);
    }
    Rect::new(c.x + x.min(c.w), c.y + y.min(c.h), w.max(0.0), h.max(0.0))
}

impl Layout {
    /// 点是否在容器上（指针在它上面时事件归小地图，不到图上）。
    ///
    /// 示例：容器 `(560, 440, 240, 160)`：`(600, 500)` -> `true`；`(10, 10)` -> `false`。
    pub fn contains(&self, p: (f64, f64)) -> bool {
        self.rect.contains(Point::new(p.0, p.1))
    }

    /// 遮罩被拖动 `d`（屏幕位移）：遮罩夹在容器里移动，主视图按遮罩实际移动的量平移（内容单位 = 位移 / `k`，
    /// 换回主视图的屏幕单位再乘 `scale`）。遮罩没动（已经贴边）时返回 `None`。
    ///
    /// 示例：`k = 0.1`、`scale 1`、遮罩离右边还有 5px、`d = (20, 0)` -> 遮罩只能移 5 ->
    /// `Some(Nav::Scroll { dx: 50, dy: 0 })`。
    pub fn drag(&self, d: (f64, f64), scale: f64) -> Option<Nav> {
        let c = self.rect;
        let m = self.mask;
        let x = (m.x + d.0).min(c.right() - m.w).max(c.x);
        let y = (m.y + d.1).min(c.bottom() - m.h).max(c.y);
        let (mx, my) = (x - m.x, y - m.y);
        if mx == 0.0 && my == 0.0 || self.k <= 0.0 {
            return None;
        }
        Some(Nav::Scroll {
            dx: mx / self.k * scale,
            dy: my / self.k * scale,
        })
    }
}
