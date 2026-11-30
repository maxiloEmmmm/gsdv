//! 小地图：图比视口大时的位置指示。两种形态（[`layout`] 按长宽比选）：
//!
//! - [`Minimap::Thumbnail`]：视口一角的缩略图——整张图的轮廓（节点 / 参与者框）和当前可见区域的框。
//! - [`Minimap::Bars`]：极端长宽比（很长的时序图、很宽的树）时等比缩略图细成一条线，看不出位置，
//!   改成贴着视口右边 / 下边的细滚动条（只画溢出的方向），几乎不挡内容。
//!
//! 点击 / 拖动小地图跳到那里（[`Minimap::to_content`] + [`crate::pan_zoom::Nav::Center`]）。
//!
//! 只算位置与 vizshape 图形（[`Minimap::shapes`]），不绘制：egui 画家把图形画成半透明矢量并按指针
//! 远近 / 是否在浏览自动隐藏，终端画家按格画（内容字形优先，小地图只染底色）。
//! 单位与 [`crate::pan_zoom`] 相同：屏幕坐标是视口内偏移（egui px、终端格）。
//!
//! 示例：内容 2000×1000、视口 800×600、`max (160, 120)`、右下角、边距 8 -> 缩略图 `160×80`，
//! 位于 `(632, 512)`；视口在内容左上 `(0, 0, 800, 600)` 时窗口框是 `(632, 512, 64, 48)`。
//! 内容 1000×6000、视口 800×600 -> 竖条：轨道 `(794, 2, 4, 596)`，滑块 `(794, 2, 4, 59.6)`。

use crate::pan_zoom::{Frame, View};
use vizshape::geom::{Paint, Prim, Rect, Role, ShapeKind, Symbol};
use vizshape::style::Rgb;

/// 缩略图放在视口哪个角。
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
    /// 缩略图最大宽度（屏幕单位）。
    pub max_w: f64,
    /// 缩略图最大高度。
    pub max_h: f64,
    /// 缩略图与视口边的距离。
    pub margin: f64,
    /// 角。
    pub corner: Corner,
    /// 视口比缩略图大不了多少时不显示（视口宽或高小于缩略图的 `min_ratio` 倍）。
    pub min_ratio: f64,
    /// 等比缩略图的短边小于它时改用滚动条（[`Minimap::Bars`]）。
    pub min_side: f64,
    /// 滚动条的粗细（屏幕单位）。
    pub bar_width: f64,
    /// 滚动条与视口边的距离。
    pub bar_margin: f64,
    /// 颜色：底、内容块、可见区域框。
    pub colors: Colors,
}

/// 小地图的颜色。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    /// 底色（滚动条的轨道也用它）。
    pub background: Rgb,
    /// 底的描边。
    pub border: Rgb,
    /// 内容块（节点、参与者）。
    pub item: Rgb,
    /// 可见区域框（滚动条的滑块也用它）。
    pub window: Rgb,
}

impl Default for Options {
    /// 默认：160×120、右下角、边距 8、短边不足 32 改滚动条（粗 4、离边 2）、浅色底与 `#2563EB` 可见区域框。
    /// 示例：`Options::default().max_w` -> `160.0`。
    fn default() -> Self {
        Options {
            max_w: 160.0,
            max_h: 120.0,
            margin: 8.0,
            corner: Corner::BottomRight,
            min_ratio: 2.5,
            min_side: 32.0,
            bar_width: 4.0,
            bar_margin: 2.0,
            colors: Colors {
                background: Rgb(248, 250, 252),
                border: Rgb(203, 213, 225),
                item: Rgb(148, 163, 184),
                window: Rgb(37, 99, 235),
            },
        }
    }
}

/// 等比缩略图（屏幕坐标，视口内）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thumbnail {
    /// 缩略图矩形。
    pub rect: Rect,
    /// 每个内容单位在缩略图上的横向长度。
    pub kx: f64,
    /// 每个内容单位在缩略图上的纵向长度（等比，与 `kx` 相同）。
    pub ky: f64,
    /// 当前可见区域在缩略图上的框（已夹进 `rect`）。
    pub window: Rect,
    /// 颜色。
    pub colors: Colors,
}

/// 一根滚动条。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    /// 轨道（整张图在这个方向上的长度）。
    pub track: Rect,
    /// 滑块（可见部分）。
    pub thumb: Rect,
}

/// 极端长宽比时的滚动条：只有溢出的方向才有。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bars {
    /// 竖条（贴右边，纵向位置）。
    pub vertical: Option<Bar>,
    /// 横条（贴下边，横向位置）。
    pub horizontal: Option<Bar>,
    /// 内容尺寸（换算点击位置用）。
    pub content: (f64, f64),
    /// 当前可见区域的中心（内容坐标）：点竖条只改纵向，横向保持它。
    pub center: (f64, f64),
    /// 颜色。
    pub colors: Colors,
}

/// 小地图布局（屏幕坐标，视口内）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Minimap {
    /// 角上的等比缩略图。
    Thumbnail(Thumbnail),
    /// 贴边的细滚动条。
    Bars(Bars),
}

/// 布局：内容在当前缩放下放得下视口、或视口太小时返回 `None`（不显示）；等比缩略图的短边不足
/// `min_side` 时返回 [`Minimap::Bars`]。
///
/// 为什么极端长宽比不再拉伸缩略图：拉伸后仍是一条贴边的长条（时序图 32px 宽、整个视口高），盖住
/// 右侧的消息箭头，又看不出形状；滚动条只占 `bar_width`，同样指示位置。
///
/// 示例：见模块文档；内容 300×200、视口 800×600、缩放 1 -> `None`。
pub fn layout(view: &View, frame: &Frame, opts: &Options) -> Option<Minimap> {
    let (cw, ch) = frame.content;
    let (vw, vh) = frame.viewport;
    if !frame.overflows(view.scale) || cw <= 0.0 || ch <= 0.0 {
        return None;
    }
    let k = (opts.max_w / cw).min(opts.max_h / ch);
    let (w, h) = (cw * k, ch * k);
    let min_side = opts.min_side.min(opts.max_w).min(opts.max_h);
    if w.min(h) < min_side {
        return bars(view, frame, opts);
    }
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
    let x0 = (x + vx * k).clamp(x, x + w);
    let y0 = (y + vy * k).clamp(y, y + h);
    let x1 = (x + (vx + vww) * k).clamp(x, x + w);
    let y1 = (y + (vy + vhh) * k).clamp(y, y + h);
    Some(Minimap::Thumbnail(Thumbnail {
        rect,
        kx: k,
        ky: k,
        window: Rect::new(x0, y0, x1 - x0, y1 - y0),
        colors: opts.colors,
    }))
}

/// 滚动条布局：每个溢出的方向一根，贴右边 / 下边；两根都有时竖条让出右下角。滑块至少两倍粗细长，
/// 免得很长的图上缩成一个点。视口装不下一根滚动条时返回 `None`。
///
/// 示例：内容 1000×6000、视口 800×600、缩放 1、`y = 0`、粗 4 离边 2 -> 只有竖条，轨道
/// `(794, 2, 4, 596)`、滑块 `(794, 2, 4, 59.6)`。
fn bars(view: &View, frame: &Frame, opts: &Options) -> Option<Minimap> {
    let (cw, ch) = frame.content;
    let (vw, vh) = frame.viewport;
    let (vx, vy, vww, vhh) = view.visible(frame);
    let (t, m) = (opts.bar_width, opts.bar_margin);
    let over_y = ch * view.scale > vh + 0.5;
    let over_x = cw * view.scale > vw + 0.5;
    // 两根都有时，竖条底部让出横条的位置。
    let corner = if over_x && over_y { t + m } else { 0.0 };
    // 一段可见区间 `[a, a + len)`（内容单位）在长 `size` 的轨道上的滑块 `(起点, 长度)`。
    let thumb = |a: f64, len: f64, total: f64, size: f64| {
        let l = (len / total * size).clamp((2.0 * t).min(size), size);
        let s = (a / total * size).clamp(0.0, size - l);
        (s, l)
    };
    let vertical = (over_y && vh - 2.0 * m - corner > 2.0 * t).then(|| {
        let track = Rect::new(vw - m - t, m, t, vh - 2.0 * m - corner);
        let (s, l) = thumb(vy, vhh, ch, track.h);
        Bar {
            track,
            thumb: Rect::new(track.x, track.y + s, t, l),
        }
    });
    let horizontal = (over_x && vw - 2.0 * m - corner > 2.0 * t).then(|| {
        let track = Rect::new(m, vh - m - t, vw - 2.0 * m - corner, t);
        let (s, l) = thumb(vx, vww, cw, track.w);
        Bar {
            track,
            thumb: Rect::new(track.x + s, track.y, l, t),
        }
    });
    if vertical.is_none() && horizontal.is_none() {
        return None;
    }
    Some(Minimap::Bars(Bars {
        vertical,
        horizontal,
        content: (cw, ch),
        center: (vx + vww / 2.0, vy + vhh / 2.0),
        colors: opts.colors,
    }))
}

/// 点 `p` 到矩形的距离（在矩形里为 0）。
///
/// 示例：`(0, 0, 10, 10)`、`(13, 4)` -> `3`。
fn distance(r: &Rect, p: (f64, f64)) -> f64 {
    let dx = (r.x - p.0).max(p.0 - r.right()).max(0.0);
    let dy = (r.y - p.1).max(p.1 - r.bottom()).max(0.0);
    dx.hypot(dy)
}

impl Minimap {
    /// 小地图上的一点（屏幕坐标）-> 内容坐标（夹进内容范围）。滚动条：取离 `p` 近的那根，只换算它的
    /// 方向，另一个方向保持当前可见中心（拖动时指针离开细条也照样跟随）。
    ///
    /// 示例：缩略图 `rect (632, 512, 160, 80)`、`k = 0.08`：`(712, 552)` -> `(1000, 500)`；
    /// 竖条轨道 `(794, 2, 4, 596)`、内容 1000×6000、中心 `(500, 300)`：`(796, 300)` -> `(500, ≈3000)`。
    pub fn to_content(&self, p: (f64, f64)) -> (f64, f64) {
        match self {
            Minimap::Thumbnail(t) => {
                let x = (p.0 - t.rect.x).clamp(0.0, t.rect.w) / t.kx;
                let y = (p.1 - t.rect.y).clamp(0.0, t.rect.h) / t.ky;
                (x, y)
            }
            Minimap::Bars(b) => {
                let (cw, ch) = b.content;
                let along = |pos: f64, start: f64, len: f64, total: f64| {
                    ((pos - start) / len.max(1e-9)).clamp(0.0, 1.0) * total
                };
                let near_v = match (b.vertical, b.horizontal) {
                    (Some(v), Some(h)) => distance(&v.track, p) <= distance(&h.track, p),
                    (v, _) => v.is_some(),
                };
                match (near_v, b.vertical, b.horizontal) {
                    (true, Some(v), _) => (b.center.0, along(p.1, v.track.y, v.track.h, ch)),
                    (false, _, Some(h)) => (along(p.0, h.track.x, h.track.w, cw), b.center.1),
                    _ => b.center,
                }
            }
        }
    }

    /// 点是否在小地图上。滚动条很细，命中范围向外放宽到 3 倍粗细（指针点得中）。
    ///
    /// 示例：缩略图 `rect (632, 512, 160, 80)`：`(700, 520)` -> `true`；`(10, 10)` -> `false`。
    pub fn contains(&self, p: (f64, f64)) -> bool {
        match self {
            Minimap::Thumbnail(t) => t.rect.contains(vizshape::geom::Point::new(p.0, p.1)),
            Minimap::Bars(b) => [b.vertical, b.horizontal]
                .into_iter()
                .flatten()
                .any(|bar| distance(&bar.track, p) <= bar.track.w.min(bar.track.h) * 3.0),
        }
    }

    /// 外接矩形（屏幕坐标）：宿主据此判断指针是否靠近、要不要显示。
    ///
    /// 示例：缩略图 `rect (632, 512, 160, 80)` -> 同一个矩形；只有竖条 -> 竖条轨道。
    pub fn bounds(&self) -> Rect {
        match self {
            Minimap::Thumbnail(t) => t.rect,
            Minimap::Bars(b) => {
                let mut it = [b.vertical, b.horizontal].into_iter().flatten();
                let first = it.next().map_or(Rect::new(0.0, 0.0, 0.0, 0.0), |v| v.track);
                it.fold(first, |a, v| {
                    let (x0, y0) = (a.x.min(v.track.x), a.y.min(v.track.y));
                    let x1 = a.right().max(v.track.right());
                    let y1 = a.bottom().max(v.track.bottom());
                    Rect::new(x0, y0, x1 - x0, y1 - y0)
                })
            }
        }
    }

    /// 颜色。示例：`Options::default()` 布出来的小地图 -> `Options::default().colors`。
    pub fn colors(&self) -> Colors {
        match self {
            Minimap::Thumbnail(t) => t.colors,
            Minimap::Bars(b) => b.colors,
        }
    }

    /// 图形，角色都是 [`Role::Decoration`]。缩略图：底、内容块（`items` 是内容坐标里的矩形，如节点框；
    /// 小于 1 个单位的块放大到 1，免得消失）、可见区域框。滚动条：每根一个轨道、一个滑块（忽略 `items`）。
    ///
    /// 示例：缩略图、一个内容块 `(0, 0, 100, 50)`、`k = 0.08` -> 3 个图形：底、`(rect.x, rect.y, 8, 4)`
    /// 的块、窗口框；只有竖条 -> 2 个图形：轨道、滑块。
    pub fn shapes(&self, items: &[Rect]) -> Vec<Prim> {
        let shape = |rect: Rect, paint: Paint| Prim::Shape {
            rect,
            kind: ShapeKind::Node(Symbol::Rect),
            paint,
            role: Role::Decoration,
        };
        let solid = |c: Rgb| Paint {
            fill: Some(c),
            stroke: Some(c),
            stroke_width: Some(0.0),
            ..Paint::default()
        };
        let t = match self {
            Minimap::Thumbnail(t) => t,
            Minimap::Bars(b) => {
                let mut out = Vec::with_capacity(4);
                for bar in [b.vertical, b.horizontal].into_iter().flatten() {
                    out.push(shape(bar.track, solid(b.colors.border)));
                    out.push(shape(bar.thumb, solid(b.colors.window)));
                }
                return out;
            }
        };
        let mut out = Vec::with_capacity(items.len() + 2);
        out.push(shape(
            t.rect,
            Paint {
                fill: Some(t.colors.background),
                stroke: Some(t.colors.border),
                stroke_width: Some(1.0),
                ..Paint::default()
            },
        ));
        for r in items {
            let rect = Rect::new(
                t.rect.x + r.x * t.kx,
                t.rect.y + r.y * t.ky,
                (r.w * t.kx).max(1.0),
                (r.h * t.ky).max(1.0),
            );
            out.push(shape(rect, solid(t.colors.item)));
        }
        out.push(shape(
            t.window,
            Paint {
                no_fill: true,
                stroke: Some(t.colors.window),
                stroke_width: Some(1.5),
                ..Paint::default()
            },
        ));
        out
    }
}
