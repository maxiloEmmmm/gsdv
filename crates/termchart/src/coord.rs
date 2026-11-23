//! 坐标系：一串作用在 [0,1]² 归一化空间上的变换，最后映射到绘图区（格坐标）。
//!
//! 与 G2（`src/coordinate`，底层 `@antv/coord`）一样，transpose / polar / theta / radial / radar /
//! helix 都是变换列表。终端特有：格子宽高比（默认 0.5，宽:高 = 1:2）。含极坐标时最终映射是
//! "等比"的：在视觉空间取最大的正方形，圆才是圆。

use crate::opts::Opt;
use std::f64::consts::PI;

/// 单个变换。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    /// 平移。
    Translate(f64, f64),
    /// 翻转（x、y）。
    Reflect(bool, bool),
    /// 交换 x、y。
    Transpose,
    /// 极坐标：起止角（弧度，屏幕坐标系下顺时针为正），内外半径（0..1）。
    Polar(f64, f64, f64, f64),
    /// 螺旋：起止角、内外半径。
    Helix(f64, f64, f64, f64),
    /// 鱼眼：焦点（0..1）、x/y 畸变强度。
    Fisheye(f64, f64, f64, f64),
}

/// 坐标系。
#[derive(Debug, Clone, PartialEq)]
pub struct Coordinate {
    ops: Vec<Op>,
    /// 绘图区左上角（格）。
    pub x: f64,
    /// 绘图区左上角（行）。
    pub y: f64,
    /// 绘图区宽（格）。
    pub width: f64,
    /// 绘图区高（行）。
    pub height: f64,
    /// 格子宽高比（宽 / 高）。
    pub aspect: f64,
    isotropic: bool,
    /// 等比映射时要放进绘图区的归一化区域（u0, v0, u1, v1）：整圆是 [0, 1]²；不满一圈的极坐标
    /// （仪表盘的 270° 弧、半圆）只取弧与圆心的包围盒，空出来的部分不占绘图区。
    fit: (f64, f64, f64, f64),
    /// cartesian3D 的投影（布局时按相机与绘图区建立）。
    pub three: Option<std::sync::Arc<crate::three::Projection>>,
}

/// 坐标系类型摘要（决定组件和 mark 的绘制方式）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CoordKind {
    /// 含极坐标（polar / theta / radial / radar / helix）。
    pub polar: bool,
    /// 含转置（条形图、theta、radial）。
    pub transposed: bool,
    /// theta（饼、环）。
    pub theta: bool,
    /// radial（径向条形）。
    pub radial: bool,
    /// radar。
    pub radar: bool,
    /// parallel。
    pub parallel: bool,
    /// helix。
    pub helix: bool,
    /// cartesian3D（3D mark，见 [`crate::three`]）。
    pub three: bool,
}

fn angle(o: &Opt, key: &str, default: f64) -> f64 {
    o.get(key).num().unwrap_or(default)
}

/// 由 spec（`{type, transform: [...], ...}`）生成变换列表与类型摘要。
pub fn parse(spec: &Opt) -> (Vec<Op>, CoordKind) {
    let mut ops = Vec::new();
    let mut kind = CoordKind::default();
    let polar = |o: &Opt| {
        Op::Polar(
            angle(o, "startAngle", -PI / 2.0),
            angle(o, "endAngle", PI * 3.0 / 2.0),
            o.get("innerRadius").num().unwrap_or(0.0),
            o.get("outerRadius").num().unwrap_or(1.0),
        )
    };
    let transpose = [
        Op::Transpose,
        Op::Translate(0.5, 0.5),
        Op::Reflect(true, false),
        Op::Translate(-0.5, -0.5),
    ];
    let polar_prefix = [
        Op::Translate(0.0, 0.5),
        Op::Reflect(false, true),
        Op::Translate(0.0, -0.5),
    ];
    let push = |o: &Opt, ops: &mut Vec<Op>, kind: &mut CoordKind| match o
        .get("type")
        .str()
        .unwrap_or("cartesian")
    {
        "polar" => {
            ops.extend(polar_prefix);
            ops.push(polar(o));
            kind.polar = true;
        }
        "theta" => {
            ops.extend(transpose);
            ops.extend(polar_prefix);
            ops.push(polar(o));
            kind.polar = true;
            kind.theta = true;
            kind.transposed = true;
        }
        "radial" => {
            ops.extend([
                Op::Transpose,
                Op::Translate(0.5, 0.5),
                Op::Reflect(true, true),
                Op::Translate(-0.5, -0.5),
            ]);
            ops.extend(polar_prefix);
            ops.push(polar(o));
            kind.polar = true;
            kind.radial = true;
            kind.transposed = true;
        }
        "cartesian3D" => kind.three = true,
        "radar" => {
            ops.extend(polar_prefix);
            ops.push(polar(o));
            kind.polar = true;
            kind.radar = true;
            kind.parallel = true;
        }
        "parallel" => kind.parallel = true,
        "helix" => {
            ops.extend([
                Op::Translate(0.5, 0.5),
                Op::Reflect(false, true),
                Op::Translate(-0.5, -0.5),
            ]);
            ops.push(Op::Helix(
                angle(o, "startAngle", 0.0),
                angle(o, "endAngle", PI * 6.0),
                o.get("innerRadius").num().unwrap_or(0.0),
                o.get("outerRadius").num().unwrap_or(1.0),
            ));
            kind.polar = true;
            kind.helix = true;
        }
        "transpose" => {
            ops.extend(transpose);
            kind.transposed = !kind.transposed;
        }
        "fisheye" => ops.push(Op::Fisheye(
            o.get("focusX").num().unwrap_or(0.5),
            o.get("focusY").num().unwrap_or(0.5),
            o.get("distortionX").num().unwrap_or(2.0),
            o.get("distortionY").num().unwrap_or(2.0),
        )),
        _ => {}
    };
    // 与 G2 `coordinate2Transform` 一样：主坐标系在前，附加 transform 在后。
    let transforms = spec.get("transform").arr().to_vec();
    push(spec, &mut ops, &mut kind);
    for t in &transforms {
        push(t, &mut ops, &mut kind);
    }
    (matrix_runs_reversed(ops), kind)
}

/// `@antv/coord` 把连续的矩阵变换（平移、翻转）乘成一个矩阵 `M1·M2·…·Mn`，作用于列向量时
/// 实际顺序是从后往前；transpose、polar 等函数变换打断矩阵段。这里把每段矩阵变换反序，
/// 之后就能按列表顺序逐个作用。
fn matrix_runs_reversed(ops: Vec<Op>) -> Vec<Op> {
    let is_matrix = |op: &Op| matches!(op, Op::Translate(..) | Op::Reflect(..));
    let mut out = Vec::with_capacity(ops.len());
    let mut run: Vec<Op> = Vec::new();
    for op in ops {
        if is_matrix(&op) {
            run.push(op);
        } else {
            out.extend(run.drain(..).rev());
            out.push(op);
        }
    }
    out.extend(run.drain(..).rev());
    out
}

/// 不满一圈的极坐标里弧（外半径按 1 算，与整圆的正方形一致）与圆心的归一化包围盒；
/// 其他坐标系返回 [0, 1]²。
fn arc_bounds(ops: &[Op]) -> (f64, f64, f64, f64) {
    let full = (0.0, 0.0, 1.0, 1.0);
    let Some((a0, a1)) = ops.iter().find_map(|op| match *op {
        Op::Polar(a0, a1, _, _) => Some((a0, a1)),
        _ => None,
    }) else {
        return full;
    };
    // 极坐标之后还有变换（平移、翻转）时不知道最终朝向，按整圆处理。
    let after_polar = ops
        .iter()
        .skip_while(|op| !matches!(op, Op::Polar(..)))
        .skip(1)
        .count();
    if after_polar > 0 || (a1 - a0).abs() >= 2.0 * PI - 1e-6 {
        return full;
    }
    let (mut u0, mut v0, mut u1, mut v1) = (0.5_f64, 0.5_f64, 0.5_f64, 0.5_f64);
    let mut add = |theta: f64| {
        let (u, v) = (0.5 + theta.cos() / 2.0, 0.5 + theta.sin() / 2.0);
        (u0, v0, u1, v1) = (u0.min(u), v0.min(v), u1.max(u), v1.max(v));
    };
    add(a0);
    add(a1);
    // 弧经过的 0°、90°、180°、270° 是包围盒的边。
    let (lo, hi) = (a0.min(a1), a0.max(a1));
    let mut k = (lo / (PI / 2.0)).ceil();
    while k * PI / 2.0 <= hi {
        add(k * PI / 2.0);
        k += 1.0;
    }
    (u0, v0, u1, v1)
}

fn apply(op: Op, (x, y): (f64, f64)) -> (f64, f64) {
    match op {
        Op::Translate(dx, dy) => (x + dx, y + dy),
        Op::Reflect(rx, ry) => (if rx { -x } else { x }, if ry { -y } else { y }),
        Op::Transpose => (y, x),
        Op::Polar(a0, a1, r0, r1) => {
            let theta = a0 + x * (a1 - a0);
            let r = r0 + y * (r1 - r0);
            (0.5 + r * theta.cos() / 2.0, 0.5 + r * theta.sin() / 2.0)
        }
        Op::Helix(a0, a1, r0, r1) => {
            // 阿基米德螺线 r = a + b·θ（@antv/coord helix）：θ 从 0 起算圈数，保证整条螺线在包围盒里；
            // y 在一圈的环宽 d 里偏移（0.99 防止和下一圈重合）。
            let (d, b) = helix_pitch(a1, r0, r1);
            let theta = a0 + x * (a1 - a0);
            let r = b * theta + r0 + y * d * 0.99;
            (0.5 + r * theta.cos() / 2.0, 0.5 + r * theta.sin() / 2.0)
        }
        Op::Fisheye(fx, fy, dx, dy) => (fisheye(x, fx, dx), fisheye(y, fy, dy)),
    }
}

/// 螺线一圈的环宽 d 与系数 b（r = a + b·θ）。
fn helix_pitch(a1: f64, r0: f64, r1: f64) -> (f64, f64) {
    let count = (a1 / (2.0 * PI) + 1.0).max(1e-9);
    let d = (r1 - r0) / count;
    (d, d / (2.0 * PI))
}

fn fisheye(v: f64, focus: f64, distortion: f64) -> f64 {
    let left = v < focus;
    let span = if left { focus } else { 1.0 - focus };
    if span <= 0.0 {
        return v;
    }
    let d = (v - focus).abs() / span;
    let g = (distortion + 1.0) * d / (distortion * d + 1.0);
    if left {
        focus - g * span
    } else {
        focus + g * span
    }
}

fn unapply(op: Op, (x, y): (f64, f64)) -> (f64, f64) {
    match op {
        Op::Translate(dx, dy) => (x - dx, y - dy),
        Op::Reflect(rx, ry) => (if rx { -x } else { x }, if ry { -y } else { y }),
        Op::Transpose => (y, x),
        Op::Helix(a0, a1, r0, r1) => {
            let (dx, dy) = ((x - 0.5) * 2.0, (y - 0.5) * 2.0);
            let (d, b) = helix_pitch(a1, r0, r1);
            let r = (dx * dx + dy * dy).sqrt();
            // 方向角移到 [a0, a0 + 2π)，再按半径找圈数：每圈半径增加 d。
            let mut theta = dy.atan2(dx);
            while theta < a0 {
                theta += 2.0 * PI;
            }
            while theta >= a0 + 2.0 * PI {
                theta -= 2.0 * PI;
            }
            if d.abs() > 1e-12 {
                theta += ((r - r0 - b * theta) / d).floor().max(0.0) * 2.0 * PI;
            }
            let tx = if a1 == a0 {
                0.0
            } else {
                (theta - a0) / (a1 - a0)
            };
            (tx, (r - b * theta - r0) / (d * 0.99))
        }
        Op::Polar(a0, a1, r0, r1) => {
            let (dx, dy) = ((x - 0.5) * 2.0, (y - 0.5) * 2.0);
            let r = (dx * dx + dy * dy).sqrt();
            let mut theta = dy.atan2(dx);
            // 把角度移到 [a0, a0 + 2π)。
            while theta < a0.min(a1) {
                theta += 2.0 * PI;
            }
            while theta >= a0.min(a1) + 2.0 * PI {
                theta -= 2.0 * PI;
            }
            let tx = if a1 == a0 {
                0.0
            } else {
                (theta - a0) / (a1 - a0)
            };
            let ty = if r1 == r0 { 0.0 } else { (r - r0) / (r1 - r0) };
            (tx, ty)
        }
        Op::Fisheye(fx, fy, dx, dy) => (invert_fisheye(x, fx, dx), invert_fisheye(y, fy, dy)),
    }
}

fn invert_fisheye(v: f64, focus: f64, distortion: f64) -> f64 {
    let left = v < focus;
    let span = if left { focus } else { 1.0 - focus };
    if span <= 0.0 {
        return v;
    }
    let g = (v - focus).abs() / span;
    let d = g / (distortion + 1.0 - distortion * g);
    if left {
        focus - d * span
    } else {
        focus + d * span
    }
}

impl Coordinate {
    /// 由 spec 与绘图区创建。
    pub fn new(
        spec: &Opt,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        aspect: f64,
    ) -> (Coordinate, CoordKind) {
        let (ops, kind) = parse(spec);
        let isotropic = kind.polar;
        let fit = arc_bounds(&ops);
        (
            Coordinate {
                ops,
                x,
                y,
                width: width.max(0.0),
                height: height.max(0.0),
                aspect: aspect.max(0.05),
                isotropic,
                fit,
                three: None,
            },
            kind,
        )
    }

    /// 直角坐标系（测试用）。
    pub fn cartesian(x: f64, y: f64, width: f64, height: f64) -> Coordinate {
        Coordinate {
            ops: Vec::new(),
            x,
            y,
            width,
            height,
            aspect: 0.5,
            isotropic: false,
            fit: (0.0, 0.0, 1.0, 1.0),
            three: None,
        }
    }

    /// 极坐标按整圆内切绘图区（G2 / @antv/coord 的做法；像素后端用）。默认（终端）把不满一圈的弧
    /// 与圆心的包围盒放大填满绘图区。
    pub fn fit_full_circle(&mut self) {
        self.fit = (0.0, 0.0, 1.0, 1.0);
    }

    /// 是否等比（含极坐标）。
    pub fn is_isotropic(&self) -> bool {
        self.isotropic
    }

    /// 等比映射时使用的正方形（格坐标）：左上角、宽（格）、高（行）。
    pub fn square(&self) -> (f64, f64, f64, f64) {
        // 归一化区域 fit 按等比放大到正好放进绘图区并居中；整圆时就是绘图区里最大的正方形。
        let (u0, v0, u1, v1) = self.fit;
        let (fw, fh) = ((u1 - u0).max(1e-9), (v1 - v0).max(1e-9));
        let side = (self.width / fw).min(self.height / self.aspect / fh);
        let w = side;
        let h = side * self.aspect;
        (
            self.x + (self.width - w * fw) / 2.0 - w * u0,
            self.y + (self.height - h * fh) / 2.0 - h * v0,
            w,
            h,
        )
    }

    /// 归一化点 → 格坐标。
    pub fn map(&self, p: (f64, f64)) -> (f64, f64) {
        let (u, v) = self.ops.iter().fold(p, |acc, &op| apply(op, acc));
        if self.isotropic {
            let (x, y, w, h) = self.square();
            (x + u * w, y + v * h)
        } else {
            (self.x + u * self.width, self.y + v * self.height)
        }
    }

    /// 格坐标 → 归一化点。
    pub fn invert(&self, p: (f64, f64)) -> (f64, f64) {
        let (u, v) = if self.isotropic {
            let (x, y, w, h) = self.square();
            ((p.0 - x) / w.max(1e-9), (p.1 - y) / h.max(1e-9))
        } else {
            (
                (p.0 - self.x) / self.width.max(1e-9),
                (p.1 - self.y) / self.height.max(1e-9),
            )
        };
        self.ops
            .iter()
            .rev()
            .fold((u, v), |acc, &op| unapply(op, acc))
    }

    /// 极坐标内半径（`innerRadius`，与 [`Coordinate::center`] 的半径同单位：列）。
    pub fn inner_radius(&self) -> f64 {
        let (_, _, w, _) = self.square();
        self.ops
            .iter()
            .find_map(|op| match op {
                Op::Polar(_, _, r0, _) | Op::Helix(_, _, r0, _) => Some(r0.abs()),
                _ => None,
            })
            .unwrap_or(0.0)
            * w
            / 2.0
    }

    /// 极坐标的圆心（格坐标）与外半径（格，水平方向；含 `outerRadius`）。
    pub fn center(&self) -> ((f64, f64), f64) {
        let (x, y, w, h) = self.square();
        let outer = self
            .ops
            .iter()
            .find_map(|op| match op {
                Op::Polar(_, _, _, r1) | Op::Helix(_, _, _, r1) => Some(r1.abs()),
                _ => None,
            })
            .unwrap_or(1.0);
        ((x + w / 2.0, y + h / 2.0), w / 2.0 * outer)
    }

    /// 极坐标的角度范围是否正好一整圈（闭合路径首尾相接）。
    pub fn full_turn(&self) -> bool {
        self.ops.iter().any(
            |op| matches!(op, Op::Polar(a0, a1, _, _) if ((a1 - a0).abs() - 2.0 * PI).abs() < 1e-6),
        )
    }

    /// 变换列表。
    pub fn ops(&self) -> &[Op] {
        &self.ops
    }

    /// 映射一条归一化线段，按曲率细分（极坐标下直线会变成弧）。
    pub fn map_segment(&self, a: (f64, f64), b: (f64, f64), out: &mut Vec<(f64, f64)>) {
        if !self.isotropic && !self.ops.iter().any(|op| matches!(op, Op::Fisheye(..))) {
            out.push(self.map(a));
            out.push(self.map(b));
            return;
        }
        let pa = self.map(a);
        let pb = self.map(b);
        // 弧长估计：按两端映射距离与归一化距离取较大的细分数。
        let chord = ((pa.0 - pb.0).powi(2) + ((pa.1 - pb.1) / self.aspect).powi(2)).sqrt();
        let (_, radius) = self.center();
        let norm = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
        let steps = ((chord.max(norm * radius * PI) * 2.0).ceil() as usize).clamp(1, 512);
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            out.push(self.map((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)));
        }
    }

    /// 映射一个归一化多边形（每条边细分）。
    pub fn map_polygon(&self, points: &[(f64, f64)]) -> Vec<(f64, f64)> {
        let mut out = Vec::with_capacity(points.len() * 4);
        for i in 0..points.len() {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            let start = out.len();
            self.map_segment(a, b, &mut out);
            // 去掉每段末点，避免和下一段起点重复。
            if out.len() > start + 1 {
                out.pop();
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "coord_test.rs"]
mod tests;
