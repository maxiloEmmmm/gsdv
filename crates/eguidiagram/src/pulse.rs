//! 节点循环动效（[`Pulse`]：呼吸光晕、涟漪）的几何。CPU 每帧按时间画环（[`ring_shape`]），GPU 把每个环编成
//! 起止两份实例 + 循环记录（`gpu::compile`，vizgpu `anim_mix` 的循环模式按时间插值）。两边共用 [`rings`] 与
//! [`progress`]，所以同一时刻画出的环相同。
//!
//! - 呼吸（G6 `breathing-circle`）：光晕是节点轮廓外的一圈描边，宽度在 0 与 `width / 2` 之间往返（G6 的光晕
//!   居中于轮廓、画在节点下面，露出的是外侧一半），颜色是节点填充色 × 0.25（G6 `haloStrokeOpacity`）。
//! - 涟漪（G6 `ripple-circle`）：`rings` 个实心环从节点轮廓外扩 `spread`、透明度 0.5 → 0，依次错开
//!   `period / rings`，画在节点下面（看起来是一圈圈外扩的环）。
//!
//! 圆节点画圆；其他形状画外接框的圆角矩形。

use crate::style::{Palette, rgb};
use egui::{Color32, CornerRadius, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use std::collections::HashMap;
use vizshape::geom::{Geometry, Prim, Role, ShapeKind, Symbol};
use vizshape::motion::{Ease, Pulse};

/// 环贴着的节点轮廓（内容坐标）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outline {
    /// 圆节点。
    Circle {
        /// 圆心。
        center: Pos2,
        /// 半径。
        radius: f32,
    },
    /// 其他形状：外接框的圆角矩形。
    Rect {
        /// 外接框。
        rect: Rect,
        /// 圆角半径。
        corner: f32,
    },
}

/// 环在一端的状态（内容单位）：轮廓外扩 `grow` 后实心填 `fill`，再向外画宽 `band` 的描边 `stroke`。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RingEnd {
    /// 填充部分的外扩。
    pub grow: f32,
    /// 外侧描边宽（0 = 没有描边）。
    pub band: f32,
    /// 填充色（预乘）。
    pub fill: Color32,
    /// 描边色（预乘）。
    pub stroke: Color32,
}

/// 一个循环的环：时序 + 起止状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ring {
    /// 延迟（毫秒；涟漪各环错开）。
    pub delay: f32,
    /// 周期（毫秒；往返时是单程）。
    pub period: f32,
    /// 往返（奇数次反向）。
    pub alternate: bool,
    /// 缓动。
    pub ease: Ease,
    /// 起点。
    pub from: RingEnd,
    /// 终点。
    pub to: RingEnd,
}

/// 一个有循环动效的节点：轮廓 + 它的环。
#[derive(Debug, Clone, PartialEq)]
pub struct Pulsing {
    /// 节点下标。
    pub node: usize,
    /// 轮廓（内容坐标）。
    pub outline: Outline,
    /// 环。
    pub rings: Vec<Ring>,
}

/// 一种动效的环（`fill` 是节点填充色，`Pulse` 没给颜色时用它）。
///
/// 示例：`Ripple { rings: 5, period: 5000, .. }` -> 5 个环，延迟 0、1000、…、4000；`Breathe` -> 1 个往返的环。
pub fn rings(pulse: &Pulse, fill: Color32) -> Vec<Ring> {
    match *pulse {
        Pulse::Breathe {
            period,
            width,
            color,
        } => {
            let c = color.map_or(fill, rgb).gamma_multiply(0.25);
            let end = |band: f32| RingEnd {
                grow: 0.0,
                band,
                fill: Color32::TRANSPARENT,
                stroke: c,
            };
            vec![Ring {
                delay: 0.0,
                period,
                alternate: true,
                ease: Ease::Linear,
                from: end(0.0),
                to: end(width.max(0.0) / 2.0),
            }]
        }
        Pulse::Ripple {
            period,
            rings,
            spread,
            color,
        } => {
            let c = color.map_or(fill, rgb).gamma_multiply(0.5);
            let n = rings.max(1);
            let ease = Ease::parse("ease-cubic").unwrap_or(Ease::Linear);
            (0..n)
                .map(|k| Ring {
                    delay: period * f32::from(k) / f32::from(n),
                    period,
                    alternate: false,
                    ease,
                    from: RingEnd {
                        grow: 0.0,
                        band: 0.0,
                        fill: c,
                        stroke: Color32::TRANSPARENT,
                    },
                    to: RingEnd {
                        grow: spread,
                        band: 0.0,
                        fill: Color32::TRANSPARENT,
                        stroke: Color32::TRANSPARENT,
                    },
                })
                .collect()
        }
    }
}

/// 时刻 `t_ms`（循环时间，毫秒）的缓动进度：`(t − 延迟) / 周期` 取小数（往返时按两倍周期折返），再缓动。
/// 与 vizgpu `anim_mix` 的循环模式相同。
///
/// 示例：周期 1000、往返：`progress(250) -> 0.25`、`progress(1500) -> 0.5`；不往返：`progress(1250) -> 0.25`。
pub fn progress(ring: &Ring, t_ms: f32) -> f32 {
    if ring.period <= 0.0 {
        return 1.0;
    }
    let x = (t_ms - ring.delay) / ring.period;
    let raw = if ring.alternate {
        let h = (x * 0.5).rem_euclid(1.0) * 2.0;
        1.0 - (h - 1.0).abs()
    } else {
        x.rem_euclid(1.0)
    };
    ring.ease.at(raw)
}

/// 预乘颜色逐字节插值（与 `anim_mix.wgsl` 的 `mix_color` 相同的取整）。示例：`lerp(黑, 白, 0.5)` -> 灰 128。
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let ch = |x: u8, y: u8| {
        let v = (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round();
        v.clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_premultiplied(
        ch(a.r(), b.r()),
        ch(a.g(), b.g()),
        ch(a.b(), b.b()),
        ch(a.a(), b.a()),
    )
}

/// 两端之间 `t` 处的状态。示例：`grow 0 → 10`、`t 0.5` -> `grow 5`。
pub fn lerp_end(a: &RingEnd, b: &RingEnd, t: f32) -> RingEnd {
    RingEnd {
        grow: a.grow + (b.grow - a.grow) * t,
        band: a.band + (b.band - a.band) * t,
        fill: lerp_color(a.fill, b.fill, t),
        stroke: lerp_color(a.stroke, b.stroke, t),
    }
}

/// 节点形状 → 轮廓（圆类符号是圆，其余是外接框的圆角矩形）。示例：`Circle`、`(0,0,20,20)` -> 圆心 (10,10)、半径 10。
pub fn outline(rect: vizshape::geom::Rect, sym: Symbol) -> Outline {
    let r = Rect::from_min_size(
        pos2(rect.x as f32, rect.y as f32),
        vec2(rect.w as f32, rect.h as f32),
    );
    match sym {
        Symbol::Circle
        | Symbol::SmallCircle
        | Symbol::FilledCircle
        | Symbol::FramedCircle
        | Symbol::CrossCircle
        | Symbol::DoubleCircle
        | Symbol::Donut => Outline::Circle {
            center: r.center(),
            radius: r.width().min(r.height()) / 2.0,
        },
        Symbol::Stadium | Symbol::Ellipse => Outline::Rect {
            rect: r,
            corner: r.height().min(r.width()) / 2.0,
        },
        Symbol::Round => Outline::Rect {
            rect: r,
            corner: (r.height() * 0.2).min(8.0),
        },
        _ => Outline::Rect {
            rect: r,
            corner: 0.0,
        },
    }
}

/// 几何里有循环动效的节点（轮廓取节点的第一个形状；节点不存在的动效丢掉）。
///
/// 示例：`pulses [(1, Breathe)]`、节点 1 是圆 -> 一个 `Pulsing { node: 1, outline: Circle, rings: [1 个] }`。
pub fn pulsing(geom: &Geometry, pal: &Palette) -> Vec<Pulsing> {
    if geom.pulses.is_empty() {
        return Vec::new();
    }
    let want: HashMap<usize, &Pulse> = geom.pulses.iter().map(|(i, p)| (*i, p)).collect();
    let mut found: HashMap<usize, Pulsing> = HashMap::new();
    for p in &geom.prims {
        if let Prim::Shape {
            rect,
            kind: ShapeKind::Node(sym),
            paint,
            role: Role::Node(i),
        } = p
            && let Some(pulse) = want.get(i)
            && !found.contains_key(i)
        {
            let fill = paint.fill.map_or(pal.node_fill, rgb);
            found.insert(
                *i,
                Pulsing {
                    node: *i,
                    outline: outline(*rect, *sym),
                    rings: rings(pulse, fill),
                },
            );
        }
    }
    let mut out: Vec<Pulsing> = found.into_values().collect();
    out.sort_by_key(|p| p.node);
    out
}

/// 一个环在状态 `e` 时的 egui 形状（`origin` / `scale`：内容坐标 → 屏幕）。圆：半径 = 轮廓 + 外扩，描边在外侧；
/// 矩形：外扩后的圆角矩形，描边在外侧（与 GPU 的点 / 矩形实例一致）。
///
/// 示例：圆半径 10、`grow 5`、`band 0` -> 半径 15 的实心圆。
pub fn ring_shape(o: &Outline, e: &RingEnd, origin: Pos2, scale: f32) -> Shape {
    let stroke = Stroke::new(e.band * scale, e.stroke);
    match *o {
        Outline::Circle { center, radius } => Shape::Circle(egui::epaint::CircleShape {
            center: origin + center.to_vec2() * scale,
            radius: (radius + e.grow) * scale,
            fill: e.fill,
            stroke,
        }),
        Outline::Rect { rect, corner } => {
            let r = Rect::from_min_size(origin + rect.min.to_vec2() * scale, rect.size() * scale)
                .expand(e.grow * scale);
            let c = ((corner + e.grow) * scale).round().clamp(0.0, 255.0) as u8;
            Shape::Rect(egui::epaint::RectShape::new(
                r,
                CornerRadius::same(c),
                e.fill,
                stroke,
                StrokeKind::Outside,
            ))
        }
    }
}

/// CPU：全部节点在循环时间 `t_ms` 的环（追加到 `out`，按节点、环的顺序）。
///
/// 示例：一个呼吸节点、`t_ms = 周期 / 2` -> 一个描边宽 `width / 4 × scale` 的环。
pub fn shapes_at(pulses: &[Pulsing], t_ms: f32, origin: Pos2, scale: f32, out: &mut Vec<Shape>) {
    for p in pulses {
        for ring in &p.rings {
            let e = lerp_end(&ring.from, &ring.to, progress(ring, t_ms));
            out.push(ring_shape(&p.outline, &e, origin, scale));
        }
    }
}

#[cfg(test)]
#[path = "pulse_test.rs"]
mod tests;
