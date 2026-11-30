//! 小地图：图比视口大时，视口一角的缩略图——整张图的轮廓（节点 / 参与者框）和当前可见区域的框。
//! 点击 / 拖动小地图跳到那里（[`Minimap::to_content`] + [`crate::pan_zoom::Nav::Center`]）。
//!
//! 只算位置与 vizshape 图形（[`Minimap::shapes`]），不绘制：egui 画家把图形画成矢量，终端画家按格画。
//! 单位与 [`crate::pan_zoom`] 相同：屏幕坐标是视口内偏移（egui px、终端格）。
//!
//! 示例：内容 2000×1000、视口 800×600、`max (160, 120)`、右下角、边距 8 -> 小地图 `160×80`，
//! 位于 `(632, 512)`；视口在内容左上 `(0, 0, 800, 600)` 时窗口框是 `(632, 512, 64, 48)`。

use crate::pan_zoom::{Frame, View};
use vizshape::geom::{Paint, Prim, Rect, Role, ShapeKind, Symbol};
use vizshape::style::Rgb;

/// 放在视口哪个角。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Corner {
    /// 右上。
    TopRight,
    /// 右下。
    #[default]
    BottomRight,
    /// 左下。
    BottomLeft,
    /// 左上。
    TopLeft,
}

/// 小地图选项。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// 最大宽度（屏幕单位）。
    pub max_w: f64,
    /// 最大高度。
    pub max_h: f64,
    /// 与视口边的距离。
    pub margin: f64,
    /// 角。
    pub corner: Corner,
    /// 视口比小地图大不了多少时不显示（视口宽或高小于小地图的 `min_ratio` 倍）。
    pub min_ratio: f64,
    /// 小地图短边的最小长度（屏幕单位）。
    pub min_side: f64,
    /// 颜色：底、内容块、可见区域框。
    pub colors: Colors,
}

/// 小地图的颜色。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    /// 底色。
    pub background: Rgb,
    /// 底的描边。
    pub border: Rgb,
    /// 内容块（节点、参与者）。
    pub item: Rgb,
    /// 可见区域框。
    pub window: Rgb,
}

impl Default for Options {
    /// 默认：160×120、右下角、边距 8、浅色底与 `#2563EB` 可见区域框。示例：`Options::default().max_w` -> `160.0`。
    fn default() -> Self {
        Options {
            max_w: 160.0,
            max_h: 120.0,
            margin: 8.0,
            corner: Corner::BottomRight,
            min_ratio: 2.5,
            min_side: 32.0,
            colors: Colors {
                background: Rgb(248, 250, 252),
                border: Rgb(203, 213, 225),
                item: Rgb(148, 163, 184),
                window: Rgb(37, 99, 235),
            },
        }
    }
}

/// 小地图布局（屏幕坐标，视口内）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Minimap {
    /// 小地图矩形。
    pub rect: Rect,
    /// 每个内容单位在小地图上的横向长度。
    pub kx: f64,
    /// 每个内容单位在小地图上的纵向长度（极端长宽比时与 `kx` 不同，见 [`layout`]）。
    pub ky: f64,
    /// 当前可见区域在小地图上的框（已夹进 `rect`）。
    pub window: Rect,
    /// 颜色。
    pub colors: Colors,
}

/// 布局：内容在当前缩放下放得下视口、或视口太小时返回 `None`（不显示）。
///
/// 示例：见模块文档；内容 300×200、视口 800×600、缩放 1 -> `None`。
pub fn layout(view: &View, frame: &Frame, opts: &Options) -> Option<Minimap> {
    let (cw, ch) = frame.content;
    let (vw, vh) = frame.viewport;
    if !frame.overflows(view.scale) || cw <= 0.0 || ch <= 0.0 {
        return None;
    }
    let k = (opts.max_w / cw).min(opts.max_h / ch);
    // 极端长宽比（很宽的树、很长的时序图）：等比缩略图细成一条线，看不出位置。短边至少
    // `min_side`，那个方向单独放大（缩略图变形，但只用来指示位置）。
    let min_side = opts.min_side.min(opts.max_w).min(opts.max_h);
    let kx = k.max(min_side / cw);
    let ky = k.max(min_side / ch);
    let (w, h) = (cw * kx, ch * ky);
    if vw < w * opts.min_ratio || vh < h * opts.min_ratio {
        return None;
    }
    let x = match opts.corner {
        Corner::TopLeft | Corner::BottomLeft => opts.margin,
        Corner::TopRight | Corner::BottomRight => vw - opts.margin - w,
    };
    let y = match opts.corner {
        Corner::TopLeft | Corner::TopRight => opts.margin,
        Corner::BottomLeft | Corner::BottomRight => vh - opts.margin - h,
    };
    let rect = Rect::new(x, y, w, h);
    let (vx, vy, vww, vhh) = view.visible(frame);
    let x0 = (x + vx * kx).clamp(x, x + w);
    let y0 = (y + vy * ky).clamp(y, y + h);
    let x1 = (x + (vx + vww) * kx).clamp(x, x + w);
    let y1 = (y + (vy + vhh) * ky).clamp(y, y + h);
    Some(Minimap {
        rect,
        kx,
        ky,
        window: Rect::new(x0, y0, x1 - x0, y1 - y0),
        colors: opts.colors,
    })
}

impl Minimap {
    /// 小地图上的一点（屏幕坐标）-> 内容坐标（夹进内容范围）。
    ///
    /// 示例：`rect (632, 512, 160, 80)`、`kx = ky = 0.08`：`(712, 552)` -> `(1000, 500)`。
    pub fn to_content(&self, p: (f64, f64)) -> (f64, f64) {
        let x = (p.0 - self.rect.x).clamp(0.0, self.rect.w) / self.kx;
        let y = (p.1 - self.rect.y).clamp(0.0, self.rect.h) / self.ky;
        (x, y)
    }

    /// 点是否在小地图上。
    ///
    /// 示例：`rect (632, 512, 160, 80)`：`(700, 520)` -> `true`；`(10, 10)` -> `false`。
    pub fn contains(&self, p: (f64, f64)) -> bool {
        self.rect.contains(vizshape::geom::Point::new(p.0, p.1))
    }

    /// 图形：底、内容块（`items` 是内容坐标里的矩形，如节点框）、可见区域框。小于 1 个单位的块
    /// 放大到 1，免得消失。角色都是 [`Role::Decoration`]。
    ///
    /// 示例：一个内容块 `(0, 0, 100, 50)`、`kx = ky = 0.08` -> 3 个图形：底、`(rect.x, rect.y, 8, 4)` 的块、窗口框。
    pub fn shapes(&self, items: &[Rect]) -> Vec<Prim> {
        let shape = |rect: Rect, paint: Paint| Prim::Shape {
            rect,
            kind: ShapeKind::Node(Symbol::Rect),
            paint,
            role: Role::Decoration,
        };
        let mut out = Vec::with_capacity(items.len() + 2);
        out.push(shape(
            self.rect,
            Paint {
                fill: Some(self.colors.background),
                stroke: Some(self.colors.border),
                stroke_width: Some(1.0),
                ..Paint::default()
            },
        ));
        for r in items {
            let rect = Rect::new(
                self.rect.x + r.x * self.kx,
                self.rect.y + r.y * self.ky,
                (r.w * self.kx).max(1.0),
                (r.h * self.ky).max(1.0),
            );
            out.push(shape(
                rect,
                Paint {
                    fill: Some(self.colors.item),
                    stroke: Some(self.colors.item),
                    stroke_width: Some(0.0),
                    ..Paint::default()
                },
            ));
        }
        out.push(shape(
            self.window,
            Paint {
                no_fill: true,
                stroke: Some(self.colors.window),
                stroke_width: Some(1.5),
                ..Paint::default()
            },
        ));
        out
    }
}
