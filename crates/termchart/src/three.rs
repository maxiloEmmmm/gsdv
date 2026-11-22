//! 3D：`cartesian3D` 坐标系与 point3D / line3D / interval3D / surface3D（G2 `@antv/g2-extension-3d`，MIT）。
//!
//! 模型与 G2 相同：x、y、z 三个位置通道各自归一化到 [0, 1]，x 向右、y 向上、z 朝向观察者，
//! 场景尺寸为绘图区宽 × 高 × `depth`（px，按画布宽折算）。相机按 G 的相机调用设置
//! （spec 根节点的 `camera`：`rotate` 方位角 / 仰角 / 滚转、`dolly`、`setPerspective` / `setOrthographic`，
//! 转换工具从示例里记录），默认是 G 的正面正交相机。
//!
//! 终端做法：
//! - 投影后的场景包围盒等比缩放、居中放进绘图区（终端尺寸各不相同，不按像素摆放）。
//! - 画家算法：图元按到相机的距离从远到近画（远的先画、近的盖住远的），一个立方体只画朝向相机的面；
//!   每个面按法线与光线的夹角调亮度（Lambert），三个可见面的明暗是终端里唯一的立体线索。
//! - 坐标轴：三面"后墙"（离相机远的那一侧的 x 墙、z 墙与地面）画网格，刻度标签沿外沿的棱写。
//! - 拖动绘图区旋转相机（G 的 orbit 控件），见 [`crate::Action::Rotate3D`]。

use crate::canvas::{Canvas, Paint, Resolution};
use crate::color::Rgb;
use crate::coord::{CoordKind, Coordinate};
use crate::mark::{
    ChannelDesc, DrawCtx, GeomCtx, Mark, MarkProps, Registry, TooltipMode, point_glyph_sized,
};
use crate::model::{Element, Geom, ViewPlan};
use crate::opts::Opt;
use crate::raster::{Raster, Style};
use crate::scale::{Kind, Scale};
use crate::theme::Theme;

/// 三维向量。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct V3(pub f64, pub f64, pub f64);

impl V3 {
    fn add(self, o: V3) -> V3 {
        V3(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
    fn sub(self, o: V3) -> V3 {
        V3(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
    fn mul(self, k: f64) -> V3 {
        V3(self.0 * k, self.1 * k, self.2 * k)
    }
    fn dot(self, o: V3) -> f64 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    fn cross(self, o: V3) -> V3 {
        V3(
            self.1 * o.2 - self.2 * o.1,
            self.2 * o.0 - self.0 * o.2,
            self.0 * o.1 - self.1 * o.0,
        )
    }
    fn norm(self) -> V3 {
        let l = self.dot(self).sqrt();
        if l <= 1e-12 { self } else { self.mul(1.0 / l) }
    }
}

/// 相机（G 的 camera API 的子集）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// 方位角（度，绕 y 轴；负值从左侧看）。
    pub yaw: f64,
    /// 仰角（度，正值从上往下看）。
    pub pitch: f64,
    /// 滚转（度）。
    pub roll: f64,
    /// 透视投影（否则正交）。
    pub perspective: bool,
    /// 相机到焦点的距离（px，G 默认 500）。
    pub distance: f64,
}

impl Default for Camera {
    fn default() -> Self {
        // G 的默认相机：正面、正交、距离 500。
        Camera {
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            perspective: false,
            distance: 500.0,
        }
    }
}

impl Camera {
    /// 由 spec 的 `camera` 设置：按记录的调用顺序重放（`calls`），否则读汇总字段。
    pub fn from_opt(o: &Opt) -> Camera {
        let mut c = Camera::default();
        let num = |v: &Opt| v.num().unwrap_or(0.0);
        let calls = o.get("calls").arr();
        if !calls.is_empty() {
            for call in calls {
                let a = call.arr();
                let arg = |i: usize| a.get(i).map_or(0.0, num);
                match a.first().and_then(Opt::str) {
                    Some("setPerspective") => c.perspective = true,
                    Some("setOrthographic") => c.perspective = false,
                    Some("rotate") => {
                        c.yaw += arg(1);
                        c.pitch += arg(2);
                        c.roll += arg(3);
                    }
                    Some("dolly") => c.distance += arg(1) * c.distance / 100.0,
                    Some("setDistance") => c.distance = arg(1).max(1.0),
                    Some("setAzimuth") => c.yaw = arg(1),
                    Some("setElevation") => c.pitch = arg(1),
                    Some("setRoll") => c.roll = arg(1),
                    _ => {}
                }
            }
            return c;
        }
        match o.get("projection").str() {
            Some("perspective") => c.perspective = true,
            Some("orthographic") => c.perspective = false,
            _ => {}
        }
        if let [a, b, rest @ ..] = o.get("rotate").arr() {
            c.yaw = num(a);
            c.pitch = num(b);
            c.roll = rest.first().map_or(0.0, num);
        }
        if let Some(d) = o.get("dolly").num() {
            c.distance += d * c.distance / 100.0;
        }
        c
    }
}

/// 3D 投影：归一化 (x, y, z) → 格坐标与深度。
#[derive(Debug, Clone, PartialEq)]
pub struct Projection {
    half: V3,
    right: V3,
    up: V3,
    fwd: V3,
    eye: V3,
    eye_dist: f64,
    perspective: bool,
    scale: f64,
    center: (f64, f64),
    origin: (f64, f64),
    aspect: f64,
    light: V3,
}

impl Projection {
    /// 由视图选项（`_three`：`camera`、`depth`、`width`、`light`）、交互旋转（度）与绘图区创建。
    pub fn new(
        three: &Opt,
        rotation: (f64, f64),
        plot: (f64, f64, f64, f64),
        aspect: f64,
    ) -> Projection {
        let camera = Camera::from_opt(three.get("camera"));
        let (px, py, pw, ph) = plot;
        let aspect = aspect.max(0.05);
        // 场景尺寸（视觉单位：一格宽为 1，一行高为 1 / aspect）。深度按 G 画布宽折算。
        let w = pw.max(1.0);
        let h = ph.max(1.0) / aspect;
        let canvas_w = three.get("width").num().unwrap_or(640.0).max(1.0);
        let depth_px = three.get("depth").num().unwrap_or(0.0).max(0.0);
        let d = depth_px * w / canvas_w;
        let half = V3(w / 2.0, h / 2.0, d / 2.0);
        // G 的方位角为负时相机转到场景左侧（G2 立方体示例 `rotate(-40, 30)` 从左前上方看：
        // x 向右后方延伸、z 朝右前方，最高的柱在左边）。
        let yaw = (camera.yaw + rotation.0).to_radians();
        let pitch = (camera.pitch + rotation.1).clamp(-89.0, 89.0).to_radians();
        let dir = V3(
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        );
        let fwd = dir.mul(-1.0);
        let mut right = fwd.cross(V3(0.0, 1.0, 0.0)).norm();
        let mut up = right.cross(fwd).norm();
        if camera.roll != 0.0 {
            let (s, c) = camera.roll.to_radians().sin_cos();
            let (r, u) = (right, up);
            right = r.mul(c).add(u.mul(s));
            up = u.mul(c).sub(r.mul(s));
        }
        let eye_dist = camera.distance * w / canvas_w;
        // 光线：G2 示例的平行光（`direction` 指向光源）从左前方水平照射（`[-1, 0, 1]`）：朝前的面亮、
        // 朝右的面与顶面只有环境光。终端加一点向上的分量，顶面与右侧面亮度不同，三个可见面才分得开。
        let l = three.get("light").get("direction").arr();
        let light = match l {
            [a, b, c] => V3(
                a.num().unwrap_or(-1.0),
                b.num().unwrap_or(0.0),
                c.num().unwrap_or(1.0),
            ),
            _ => V3(-1.0, 0.0, 1.0),
        }
        .norm()
        .add(V3(0.0, 0.35, 0.0))
        .norm();
        let mut p = Projection {
            half,
            right,
            up,
            fwd,
            eye: dir.mul(eye_dist),
            eye_dist,
            perspective: camera.perspective,
            scale: 1.0,
            center: (0.0, 0.0),
            origin: (px + pw / 2.0, py + ph / 2.0),
            aspect,
            light,
        };
        // 场景包围盒的投影等比缩放、居中放进绘图区（四周给刻度标签留边）。
        let (mut x0, mut x1, mut y0, mut y1) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        for i in 0..8 {
            let n = (
                f64::from(i & 1),
                f64::from((i >> 1) & 1),
                f64::from((i >> 2) & 1),
            );
            let (sx, sy, _) = p.screen(p.world(n));
            x0 = x0.min(sx);
            x1 = x1.max(sx);
            y0 = y0.min(sy);
            y1 = y1.max(sy);
        }
        // 左右各留约 9 列（刻度标签 + 轴标题），上下各留约两行。
        let avail_w = (pw - 18.0).max(pw * 0.6).max(1.0);
        let avail_h = (ph / aspect - 8.0).max(ph / aspect * 0.6).max(1.0);
        p.scale = (avail_w / (x1 - x0).max(1e-9)).min(avail_h / (y1 - y0).max(1e-9));
        p.center = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        p
    }

    /// 归一化坐标（G2 位置比例尺的输出：y 向下增长）→ 世界坐标（y 向上）。
    pub fn world(&self, (x, y, z): (f64, f64, f64)) -> V3 {
        V3(
            (x - 0.5) * 2.0 * self.half.0,
            (0.5 - y) * 2.0 * self.half.1,
            (z - 0.5) * 2.0 * self.half.2,
        )
    }

    /// 世界坐标 → 屏幕平面（视觉单位，y 向上）与深度（到相机的距离）。
    fn screen(&self, p: V3) -> (f64, f64, f64) {
        let rel = p.sub(self.eye);
        let depth = rel.dot(self.fwd);
        let (mut sx, mut sy) = (p.dot(self.right), p.dot(self.up));
        if self.perspective {
            let f = self.eye_dist / depth.max(self.eye_dist * 0.05);
            sx *= f;
            sy *= f;
        }
        (sx, sy, depth)
    }

    /// 世界坐标 → 格坐标与深度。
    pub fn project_world(&self, p: V3) -> (f64, f64, f64) {
        let (sx, sy, depth) = self.screen(p);
        (
            self.origin.0 + (sx - self.center.0) * self.scale,
            self.origin.1 - (sy - self.center.1) * self.scale * self.aspect,
            depth,
        )
    }

    /// 归一化坐标 → 格坐标与深度。
    pub fn project(&self, n: (f64, f64, f64)) -> (f64, f64, f64) {
        self.project_world(self.world(n))
    }

    /// 世界长度（视觉单位）在某个位置投影到屏幕上的长度（格）：透视时远小近大。
    pub fn screen_len(&self, at: V3, len: f64) -> f64 {
        let f = if self.perspective {
            self.eye_dist / at.sub(self.eye).dot(self.fwd).max(self.eye_dist * 0.05)
        } else {
            1.0
        };
        len * f * self.scale
    }

    /// 法线为 `normal`（世界坐标、指向外侧）、过点 `at` 的面是否朝向相机。
    pub fn facing(&self, normal: V3, at: V3) -> bool {
        let to_eye = if self.perspective {
            self.eye.sub(at)
        } else {
            self.fwd.mul(-1.0)
        };
        normal.dot(to_eye) > 1e-9
    }

    /// 面的亮度系数（环境光 + 漫反射）。
    pub fn shade(&self, normal: V3) -> f64 {
        0.45 + 0.55 * normal.norm().dot(self.light).max(0.0)
    }

    /// 相机朝向（从眼睛指向焦点）。
    pub fn forward(&self) -> V3 {
        self.fwd
    }

    /// 某条轴（0 = x、1 = y、2 = z）上离相机远的那一端（归一化 0 或 1）。
    pub fn far_end(&self, axis: usize) -> f64 {
        let at = |v: f64| {
            let mut n = [0.5, 0.5, 0.5];
            n[axis] = v;
            self.world((n[0], n[1], n[2])).sub(self.eye).dot(self.fwd)
        };
        if at(0.0) >= at(1.0) { 0.0 } else { 1.0 }
    }
}

/// 颜色按亮度系数调整（< 1 变暗，> 1 变亮）。
pub fn shaded(color: Rgb, k: f64) -> Rgb {
    if k >= 1.0 {
        color.lerp(Rgb(255, 255, 255), (k - 1.0).min(1.0))
    } else {
        color.lerp(Rgb(0, 0, 0), (1.0 - k).clamp(0.0, 1.0))
    }
}

/// jet 色带（G2 surface3D 的默认着色）。
pub fn jet(t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let f = |x: f64| ((1.5 - (4.0 * t - x).abs()).clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgb(f(3.0), f(2.0), f(1.0))
}

/// 注册 3D mark。
pub fn register(r: &mut Registry) {
    r.register("point3D", Point3D);
    r.register("line3D", Line3D);
    r.register("interval3D", Interval3D);
    r.register("surface3D", Surface3D);
}

fn channels_3d(band: bool) -> Vec<ChannelDesc> {
    let pos = |name: &'static str| {
        let c = ChannelDesc::new(name).required();
        if band { c.scale(Kind::Band) } else { c }
    };
    vec![
        pos("x"),
        ChannelDesc::new("y").required(),
        pos("z"),
        ChannelDesc::new("color"),
        ChannelDesc::new("opacity"),
        ChannelDesc::new("shape"),
        ChannelDesc::new("size"),
        ChannelDesc::new("series").scale(Kind::Band),
        ChannelDesc::new("key"),
    ]
}

/// 投影：画布上的 3D 图元先投影，再按深度排序（远的先画）。排序后图元 id 重新编号。
fn project_elements(elements: &mut [Element], coord: &Coordinate, sort: bool) {
    let Some(proj) = coord.three.as_deref() else {
        return;
    };
    let first_id = elements.first().map_or(0, |e| e.id);
    let mut depth: Vec<f64> = Vec::with_capacity(elements.len());
    for el in elements.iter_mut() {
        let mut pts = Vec::with_capacity(el.norm.len());
        let mut sum = 0.0;
        for (i, &(x, y)) in el.norm.iter().enumerate() {
            let z = el.z.get(i).copied().unwrap_or(0.5);
            let (cx, cy, d) = proj.project((x, y, z));
            sum += d;
            pts.push((cx, cy));
        }
        let n = pts.len().max(1) as f64;
        depth.push(sum / n);
        el.bbox = pts
            .iter()
            .filter(|p| p.0.is_finite() && p.1.is_finite())
            .fold(
                (
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ),
                |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)),
            );
        el.points = pts;
    }
    if !sort || elements.len() < 2 {
        return;
    }
    let mut order: Vec<usize> = (0..elements.len()).collect();
    order.sort_by(|&a, &b| depth[b].total_cmp(&depth[a]));
    let sorted: Vec<Element> = order.iter().map(|&i| elements[i].clone()).collect();
    for (i, (slot, mut el)) in elements.iter_mut().zip(sorted).enumerate() {
        el.id = first_id + i as u32;
        *slot = el;
    }
}

/// 一个多边形面（世界坐标），按亮度画；`edges` 为真时描出面的轮廓（比面暗）。
/// 返回是否朝向相机（画了）。
fn fill_face(
    ctx: &mut DrawCtx<'_>,
    proj: &Projection,
    el: &Element,
    face: &[V3],
    normal: V3,
    edges: bool,
) -> bool {
    let center = face
        .iter()
        .fold(V3::default(), |a, &p| a.add(p))
        .mul(1.0 / face.len().max(1) as f64);
    if !proj.facing(normal, center) {
        return false;
    }
    let color = shaded(ctx.fill, proj.shade(normal));
    ctx.canvas
        .set_paint(Paint::opaque(color, ctx.priority, el.id).with_opacity(ctx.opacity));
    let poly: Vec<(f64, f64)> = face
        .iter()
        .map(|&p| {
            let (x, y, _) = proj.project_world(p);
            (x, y)
        })
        .collect();
    ctx.canvas.fill_polygon(&poly);
    if edges {
        // 终端里没有抗锯齿和细腻的明暗，相邻的柱、同一根柱的两个面常常连成一片：描出棱。
        ctx.canvas
            .set_paint(Paint::opaque(shaded(color, 0.55), ctx.priority, el.id));
        let mut closed = poly.clone();
        closed.push(poly[0]);
        ctx.canvas.polyline(&closed);
    }
    true
}

/// 轴对齐长方体（世界坐标的两个对角），只画朝向相机的面。
fn draw_box(ctx: &mut DrawCtx<'_>, proj: &Projection, el: &Element, a: V3, b: V3) {
    let (lo, hi) = (
        V3(a.0.min(b.0), a.1.min(b.1), a.2.min(b.2)),
        V3(a.0.max(b.0), a.1.max(b.1), a.2.max(b.2)),
    );
    let c = |x: bool, y: bool, z: bool| {
        V3(
            if x { hi.0 } else { lo.0 },
            if y { hi.1 } else { lo.1 },
            if z { hi.2 } else { lo.2 },
        )
    };
    let faces: [([V3; 4], V3); 6] = [
        (
            [
                c(false, false, false),
                c(false, true, false),
                c(false, true, true),
                c(false, false, true),
            ],
            V3(-1.0, 0.0, 0.0),
        ),
        (
            [
                c(true, false, false),
                c(true, false, true),
                c(true, true, true),
                c(true, true, false),
            ],
            V3(1.0, 0.0, 0.0),
        ),
        (
            [
                c(false, false, false),
                c(false, false, true),
                c(true, false, true),
                c(true, false, false),
            ],
            V3(0.0, -1.0, 0.0),
        ),
        (
            [
                c(false, true, false),
                c(true, true, false),
                c(true, true, true),
                c(false, true, true),
            ],
            V3(0.0, 1.0, 0.0),
        ),
        (
            [
                c(false, false, false),
                c(true, false, false),
                c(true, true, false),
                c(false, true, false),
            ],
            V3(0.0, 0.0, -1.0),
        ),
        (
            [
                c(false, false, true),
                c(false, true, true),
                c(true, true, true),
                c(true, false, true),
            ],
            V3(0.0, 0.0, 1.0),
        ),
    ];
    for (face, n) in faces {
        fill_face(ctx, proj, el, &face, n, true);
    }
}

/// 竖直的棱柱 / 棱锥（圆柱、圆锥用 24 边形近似）：底面中心 `base`、高 `height`、
/// 底面半径 `(rx, rz)`、顶面半径比例 `top`（圆柱 1、圆锥 0）。
fn draw_round(
    ctx: &mut DrawCtx<'_>,
    proj: &Projection,
    el: &Element,
    base: V3,
    height: f64,
    (rx, rz): (f64, f64),
    top: f64,
) {
    const N: usize = 24;
    let ring = |y: f64, k: f64| -> Vec<V3> {
        (0..N)
            .map(|i| {
                let t = i as f64 / N as f64 * std::f64::consts::TAU;
                V3(base.0 + rx * k * t.cos(), y, base.2 + rz * k * t.sin())
            })
            .collect()
    };
    let (y0, y1) = (base.1, base.1 + height);
    let (bottom, upper) = (ring(y0, 1.0), ring(y1, top));
    // 侧面：先画远的再画近的（凸体只画朝向相机的面即可，顺序不影响）。
    for i in 0..N {
        let j = (i + 1) % N;
        let t = (i as f64 + 0.5) / N as f64 * std::f64::consts::TAU;
        let slope = (1.0 - top) * rx.max(rz) / height.abs().max(1e-9);
        let normal = V3(t.cos(), slope * height.signum(), t.sin());
        let face: Vec<V3> = if top > 1e-9 {
            vec![bottom[i], bottom[j], upper[j], upper[i]]
        } else {
            vec![bottom[i], bottom[j], V3(base.0, y1, base.2)]
        };
        fill_face(ctx, proj, el, &face, normal, false);
    }
    if top > 1e-9 {
        fill_face(ctx, proj, el, &upper, V3(0.0, height.signum(), 0.0), true);
    }
    let mut under = bottom;
    under.reverse();
    fill_face(ctx, proj, el, &under, V3(0.0, -height.signum(), 0.0), false);
}

/// 点（G2 point3D）。
pub struct Point3D;

impl Mark for Point3D {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: channels_3d(false),
            pre: vec![],
            post: vec![],
            default_shape: "cube",
            tooltip: TooltipMode::TwoD,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys), Some(zs)) = (ctx.v("x"), ctx.v("y"), ctx.v("z")) else {
            return;
        };
        let half = |name: &str| ctx.bandwidth(name) / 2.0;
        let (hx, hy, hz) = (half("x"), half("y"), half("z"));
        for &i in &ctx.state.index {
            let r = i as usize;
            if xs[r].is_nan() || ys[r].is_nan() || zs[r].is_nan() {
                continue;
            }
            out.push(Geom {
                index: i,
                points: vec![(xs[r] + hx, ys[r] + hy)],
                series: Vec::new(),
                z: vec![zs[r] + hz],
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, shape: &str) -> Resolution {
        // 立体（立方体、球）按两色块画面的明暗；平面符号与 2D 点一样用盲文。
        if matches!(shape, "cube" | "sphere") {
            Resolution::Quadrant
        } else {
            Resolution::Braille
        }
    }

    fn fit(&self, elements: &mut [Element], coord: &Coordinate, _kind: CoordKind, _fixed: bool) {
        project_elements(elements, coord, true);
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let Some(proj) = ctx.coord.three.clone() else {
            return;
        };
        let (Some(&(nx, ny)), Some(&nz)) = (el.norm.first(), el.z.first()) else {
            return;
        };
        let center = proj.world((nx, ny, nz));
        // G2：size 是半径（px），立方体的半边长、球的半径；横向约 8px 一格。
        let r = el.size / 8.0;
        let screen_r = proj.screen_len(center, r);
        let (cx, cy, _) = proj.project_world(center);
        let shape = &*el.shape;
        match shape {
            "cube" | "sphere" if screen_r >= 0.9 => {
                if shape == "cube" {
                    let d = V3(r, r, r);
                    draw_box(ctx, &proj, el, center.sub(d), center.add(d));
                } else {
                    draw_sphere(ctx, &proj, el, (cx, cy), screen_r);
                }
            }
            _ => {
                // 其他形状是始终朝向相机的平面符号（G 的 billboard），与 2D 点一样画。
                if screen_r < 0.9 {
                    let glyph = match shape {
                        "cube" => '■',
                        "sphere" => '●',
                        s => point_glyph_sized(s, el.size),
                    };
                    ctx.glyph(cx.floor() as i32, cy.floor() as i32, glyph, el);
                    return;
                }
                let mut flat = el.clone();
                flat.norm = vec![ctx.coord.invert((cx, cy))];
                flat.size = screen_r * 8.0;
                crate::mark::Point.draw(&flat, ctx);
            }
        }
    }
}

/// 球：屏幕上的圆，按到左上方光源的方向做明暗（中心偏左上最亮）。
fn draw_sphere(
    ctx: &mut DrawCtx<'_>,
    proj: &Projection,
    el: &Element,
    (cx, cy): (f64, f64),
    r: f64,
) {
    let (sx, sy) = ctx.canvas.sub();
    let (sxf, syf) = (f64::from(sx), f64::from(sy));
    let ry = r * ctx.coord.aspect;
    let (x0, x1) = (
        ((cx - r) * sxf).floor() as i64,
        ((cx + r) * sxf).ceil() as i64,
    );
    let (y0, y1) = (
        ((cy - ry) * syf).floor() as i64,
        ((cy + ry) * syf).ceil() as i64,
    );
    // 光源方向投影到屏幕（右、上）。
    let l = proj.light;
    let (lx, ly, lz) = (l.dot(proj.right), l.dot(proj.up), -l.dot(proj.fwd));
    let fill = ctx.fill;
    for py in y0..y1 {
        for px in x0..x1 {
            let u = ((px as f64 + 0.5) / sxf - cx) / r;
            let v = ((py as f64 + 0.5) / syf - cy) / ry;
            let d2 = u * u + v * v;
            if d2 > 1.0 {
                continue;
            }
            // 明暗按格中心取一次：四分块一格只有两种颜色，逐像素取色时三四种相近的颜色被量化
            // 丢掉一部分，球碎成竖条（sphere-shape）。
            let cu = ((px.div_euclid(i64::from(sx)) as f64 + 0.5) - cx) / r;
            let cv = ((py.div_euclid(i64::from(sy)) as f64 + 0.5) - cy) / ry;
            let (cu, cv) = {
                let n = (cu * cu + cv * cv).sqrt();
                if n > 1.0 { (cu / n, cv / n) } else { (cu, cv) }
            };
            let w = (1.0 - cu * cu - cv * cv).max(0.0).sqrt();
            // 球面法线（屏幕空间：右 u、上 -v、朝向观察者 w）。
            let k = 0.45 + 0.55 * (cu * lx - cv * ly + w * lz).max(0.0);
            ctx.canvas.set_paint(
                Paint::opaque(shaded(fill, k), ctx.priority, el.id).with_opacity(ctx.opacity),
            );
            ctx.canvas.plot(px, py);
        }
    }
}

/// 折线（G2 line3D）。
pub struct Line3D;

impl Mark for Line3D {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: channels_3d(false),
            pre: vec![],
            post: vec![],
            default_shape: "line",
            tooltip: TooltipMode::TwoD,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys), Some(zs)) = (ctx.v("x"), ctx.v("y"), ctx.v("z")) else {
            return;
        };
        let half = |name: &str| ctx.bandwidth(name) / 2.0;
        let (hx, hy, hz) = (half("x"), half("y"), half("z"));
        for rows in ctx.series_groups() {
            let rows: Vec<u32> = rows
                .into_iter()
                .filter(|&i| {
                    let r = i as usize;
                    !(xs[r].is_nan() || ys[r].is_nan() || zs[r].is_nan())
                })
                .collect();
            let Some(&first) = rows.first() else { continue };
            out.push(Geom {
                index: first,
                points: rows
                    .iter()
                    .map(|&i| (xs[i as usize] + hx, ys[i as usize] + hy))
                    .collect(),
                z: rows.iter().map(|&i| zs[i as usize] + hz).collect(),
                series: rows,
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn fit(&self, elements: &mut [Element], coord: &Coordinate, _kind: CoordKind, _fixed: bool) {
        // 系列图元的 tooltip 按图元 id 记录，不重排。
        project_elements(elements, coord, false);
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        if el.points.len() < 2 {
            return;
        }
        ctx.paint(el);
        let pts: Vec<(f64, f64)> = match ctx.coord.three.as_deref() {
            Some(proj) => el
                .norm
                .iter()
                .zip(&el.z)
                .map(|(&(x, y), &z)| {
                    let (cx, cy, _) = proj.project((x, y, z));
                    (cx, cy)
                })
                .collect(),
            None => el.points.clone(),
        };
        ctx.canvas.polyline(&pts);
        // size 是线宽（px）：比 1px 粗的线每段沿与它垂直的方向（按主方向取横 / 竖）多画几遍，
        // 至少两个子像素宽（盲文一个子像素已是半格宽：4px 的线和 1px 的线否则一样细）。
        let extra = if el.size >= 6.0 {
            2
        } else {
            usize::from(el.size >= 2.0)
        };
        let (sx, sy) = ctx.canvas.sub();
        let (px, py) = (1.0 / f64::from(sx), 1.0 / f64::from(sy));
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let horizontal =
                ((b.0 - a.0) * f64::from(sx)).abs() >= ((b.1 - a.1) * f64::from(sy)).abs();
            for k in 1..=extra {
                let s = if k % 2 == 1 { 1.0 } else { -1.0 } * k.div_ceil(2) as f64;
                let (ox, oy) = if horizontal {
                    (0.0, s * py)
                } else {
                    (s * px, 0.0)
                };
                ctx.canvas.line(a.0 + ox, a.1 + oy, b.0 + ox, b.1 + oy);
            }
        }
    }
}

/// 柱（G2 interval3D）：x、z 是带比例尺，y 是高度。形状 cube / cylinder / cone。
pub struct Interval3D;

impl Mark for Interval3D {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: channels_3d(true),
            pre: vec!["maybeZeroY1"],
            post: vec![],
            default_shape: "cube",
            tooltip: TooltipMode::OneD,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys), Some(zs)) = (ctx.v("x"), ctx.v("y"), ctx.v("z")) else {
            return;
        };
        let y1s = ctx.v("y1");
        // G2 源码里 z 方向的带宽误用了 x 比例尺；这里用 z 自己的带宽。
        let (bx, bz) = (ctx.bandwidth("x"), ctx.bandwidth("z"));
        for &i in &ctx.state.index {
            let r = i as usize;
            if xs[r].is_nan() || ys[r].is_nan() || zs[r].is_nan() {
                continue;
            }
            let y1 = y1s.map_or(1.0, |v| v[r]);
            out.push(Geom {
                index: i,
                points: vec![(xs[r], ys[r]), (xs[r] + bx, y1)],
                series: Vec::new(),
                z: vec![zs[r], zs[r] + bz],
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Quadrant
    }

    fn fit(&self, elements: &mut [Element], coord: &Coordinate, _kind: CoordKind, _fixed: bool) {
        project_elements(elements, coord, true);
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let Some(proj) = ctx.coord.three.clone() else {
            return;
        };
        let (Some(&(x0, y0)), Some(&(x1, y1))) = (el.norm.first(), el.norm.get(1)) else {
            return;
        };
        let (Some(&z0), Some(&z1)) = (el.z.first(), el.z.get(1)) else {
            return;
        };
        let a = proj.world((x0, y0, z0));
        let b = proj.world((x1, y1, z1));
        match &*el.shape {
            "cylinder" | "cone" => {
                let base = V3((a.0 + b.0) / 2.0, b.1, (a.2 + b.2) / 2.0);
                let radius = ((a.0 - b.0).abs() / 2.0, (a.2 - b.2).abs() / 2.0);
                let top = if &*el.shape == "cone" { 0.0 } else { 1.0 };
                draw_round(ctx, &proj, el, base, a.1 - b.1, radius, top);
            }
            _ => draw_box(ctx, &proj, el, a, b),
        }
    }
}

/// 曲面（G2 surface3D）：数据是规则网格（x 外层、y 内层），按 z 用 jet 色带着色。
pub struct Surface3D;

impl Mark for Surface3D {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: channels_3d(false),
            pre: vec![],
            post: vec![],
            default_shape: "surface",
            tooltip: TooltipMode::None,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys), Some(zs)) = (ctx.v("x"), ctx.v("y"), ctx.v("z")) else {
            return;
        };
        let rows: Vec<u32> = ctx
            .state
            .index
            .iter()
            .copied()
            .filter(|&i| {
                let r = i as usize;
                !(xs[r].is_nan() || ys[r].is_nan() || zs[r].is_nan())
            })
            .collect();
        let Some(&first) = rows.first() else { return };
        out.push(Geom {
            index: first,
            points: rows
                .iter()
                .map(|&i| (xs[i as usize], ys[i as usize]))
                .collect(),
            z: rows.iter().map(|&i| zs[i as usize]).collect(),
            series: rows,
        });
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::HalfBlock
    }

    fn fit(&self, elements: &mut [Element], coord: &Coordinate, _kind: CoordKind, _fixed: bool) {
        project_elements(elements, coord, false);
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let Some(proj) = ctx.coord.three.clone() else {
            return;
        };
        let n = el.norm.len();
        // 网格尺寸：x 相同的连续一段是一列（G2 要求 x 外层、y 内层）。
        let rows = el
            .norm
            .iter()
            .take_while(|p| (p.0 - el.norm[0].0).abs() < 1e-12)
            .count()
            .max(1);
        let cols = n / rows;
        if rows < 2 || cols < 2 {
            return;
        }
        let (zmin, zmax) =
            el.z.iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |a, &z| {
                    (a.0.min(z), a.1.max(z))
                });
        let span = (zmax - zmin).max(1e-12);
        let idx = |c: usize, r: usize| c * rows + r;
        let mut quads: Vec<(f64, [(f64, f64); 4], f64)> =
            Vec::with_capacity((rows - 1) * (cols - 1));
        let projected: Vec<(f64, f64, f64)> = (0..cols * rows)
            .map(|i| {
                let (x, y) = el.norm[i];
                proj.project((x, y, el.z[i]))
            })
            .collect();
        for c in 0..cols - 1 {
            for r in 0..rows - 1 {
                let ids = [idx(c, r), idx(c + 1, r), idx(c + 1, r + 1), idx(c, r + 1)];
                let depth = ids.iter().map(|&i| projected[i].2).sum::<f64>() / 4.0;
                let t = ids.iter().map(|&i| el.z[i]).sum::<f64>() / 4.0;
                let poly = ids.map(|i| (projected[i].0, projected[i].1));
                quads.push((depth, poly, (t - zmin) / span));
            }
        }
        quads.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, poly, t) in quads {
            ctx.canvas
                .set_paint(Paint::opaque(jet(t), ctx.priority, el.id).with_opacity(ctx.opacity));
            ctx.canvas.fill_polygon(&poly);
            // 很窄的四边形（侧对相机）按像素中心取样会漏掉：补一条对角线。
            ctx.canvas.polyline(&[poly[0], poly[2]]);
        }
    }
}

/// 画 3D 视图的坐标轴：后墙与地面的网格、三条轴的刻度标签与标题。
pub fn draw_axes(view: &ViewPlan, theme: &Theme, raster: &mut Raster, canvas: &mut Canvas) {
    let Some(proj) = view.coord.three.as_deref() else {
        return;
    };
    let scale = |name: &str| -> Option<&Scale> {
        view.scale_by_name
            .get(name)
            .and_then(|&i| view.scales.get(i))
    };
    let (sx, sy, sz) = (scale("x"), scale("y"), scale("z"));
    let ticks = |s: Option<&Scale>| -> Vec<(f64, String)> {
        s.map(|s| {
            crate::layout::tick_labels(s, &Opt::Null, 10)
                .into_iter()
                .map(|(_, p, l)| (p, l))
                .collect()
        })
        .unwrap_or_default()
    };
    let (tx, ty, tz) = (ticks(sx), ticks(sy), ticks(sz));
    // 远侧的墙：x 墙、z 墙；地面在 y 的底部（归一化 y = 1）。
    let (fx, fz) = (proj.far_end(0), proj.far_end(2));
    let (nx, nz) = (1.0 - fx, 1.0 - fz);
    let floor = 1.0;
    canvas.reset(
        Resolution::Braille,
        u32::from(raster.width()),
        u32::from(raster.height()),
    );
    let grid = theme.grid.fg.unwrap_or(Rgb(90, 90, 90));
    canvas.set_paint(Paint::opaque(grid, 0, crate::raster::NO_ELEMENT));
    let mut seg = |a: (f64, f64, f64), b: (f64, f64, f64)| {
        let (pa, pb) = (proj.project(a), proj.project(b));
        canvas.line(pa.0, pa.1, pb.0, pb.1);
    };
    // 地面（xz）：x 刻度线沿 z，z 刻度线沿 x。
    for &(p, _) in &tx {
        seg((p, floor, 0.0), (p, floor, 1.0));
        seg((p, 0.0, fz), (p, 1.0, fz));
    }
    for &(p, _) in &tz {
        seg((0.0, floor, p), (1.0, floor, p));
        seg((fx, 0.0, p), (fx, 1.0, p));
    }
    for &(p, _) in &ty {
        seg((0.0, p, fz), (1.0, p, fz));
        seg((fx, p, 0.0), (fx, p, 1.0));
    }
    // 墙的边框。
    for (a, b) in [
        ((0.0, floor, 0.0), (1.0, floor, 0.0)),
        ((0.0, floor, 1.0), (1.0, floor, 1.0)),
        ((0.0, floor, 0.0), (0.0, floor, 1.0)),
        ((1.0, floor, 0.0), (1.0, floor, 1.0)),
        ((fx, 0.0, fz), (fx, 1.0, fz)),
        ((nx, 0.0, fz), (nx, 1.0, fz)),
        ((fx, 0.0, nz), (fx, 1.0, nz)),
        ((0.0, 0.0, fz), (1.0, 0.0, fz)),
        ((fx, 0.0, 0.0), (fx, 0.0, 1.0)),
    ] {
        seg(a, b);
    }
    canvas.composite(raster, 0, 0);
    // 标签：沿外沿的棱（地面靠近相机的两条边、x 墙靠近相机的竖棱），从场景中心往外推一格。
    let mid = proj.project((0.5, 0.5, 0.5));
    let style: Style = theme.axis;
    let mut taken: Vec<(i32, i32, i32)> = Vec::new();
    let (rw, rh) = (i32::from(raster.width()), i32::from(raster.height()));
    // 标签整块收进画布（贴边的刻度不被截成 "150"），与已放的标签重叠时不画；成功返回 true。
    let mut put = |raster: &mut Raster, at: (f64, f64, f64), text: &str, push: f64| -> bool {
        let (x, y, _) = proj.project(at);
        let (dx, dy) = (x - mid.0, (y - mid.1) / proj.aspect);
        let len = (dx * dx + dy * dy).sqrt().max(1e-9);
        let (ox, oy) = (x + dx / len * push, y + dy / len * push * proj.aspect);
        let w = unicode_width::UnicodeWidthStr::width(text) as i32;
        let left = if dx < -0.5 {
            ox.round() as i32 - w
        } else if dx > 0.5 {
            ox.round() as i32
        } else {
            (ox - f64::from(w) / 2.0).round() as i32
        };
        let left = left.clamp(0, (rw - w).max(0));
        let row = (oy.round() as i32).clamp(0, rh - 1);
        if taken
            .iter()
            .any(|&(r, a, b)| r == row && left < b + 1 && left + w + 1 > a)
        {
            return false;
        }
        taken.push((row, left, left + w));
        raster.text(left, row, text, style, rw);
        true
    };
    let title = |s: Option<&Scale>| s.and_then(|s| s.title.as_deref().map(str::to_string));
    // 轴标题先放（刻度多、标题只有一个，标题让位会整个丢掉）；被占时换一个推出距离再试。
    let titles = [
        (title(sx), (0.5, floor, nz), [3.0, 2.5, 4.0, 5.0]),
        (title(sz), (nx, floor, 0.5), [3.0, 2.5, 4.0, 5.0]),
        (title(sy), (fx, 0.0, nz), [1.5, 2.5, 3.5, 1.0]),
    ];
    for (t, at, pushes) in &titles {
        if let Some(t) = t {
            let _ = pushes.iter().any(|&p| put(raster, *at, t, p));
        }
    }
    for (p, l) in &tx {
        put(raster, (*p, floor, nz), l, 1.5);
    }
    for (p, l) in &tz {
        put(raster, (nx, floor, *p), l, 1.5);
    }
    for (p, l) in &ty {
        put(raster, (fx, *p, nz), l, 1.5);
    }
}

#[cfg(test)]
#[path = "three_test.rs"]
mod tests;
