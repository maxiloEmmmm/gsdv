//! 地图投影：d3-geo 的投影原函数、`projectionMutator`（缩放、平移、中心、旋转、裁剪、
//! 自适应重采样）、`albersUsa` 复合投影与 fit。移植自 d3-geo（ISC，Copyright Mike Bostock）
//! `src/projection/*.js`，polyconic 与 rectangularPolyconic 移植自 d3-geo-projection（ISC）。
//!
//! G2 `geoView` 的 `coordinate.type` 对应这里的投影名（`geoXxx` 去掉前缀、首字母小写）。

use super::clip::{Clip, ClipKind};
use super::math::*;
use super::rect::RectClip;
use super::stream::{Geometry, P2, PathSink, Stream, walk};
use crate::opts::Opt;

/// 投影原函数（输入、输出都是弧度 / 单位球坐标）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Raw {
    Equirectangular,
    Mercator,
    TransverseMercator,
    NaturalEarth1,
    EqualEarth,
    Orthographic,
    Stereographic,
    Gnomonic,
    AzimuthalEqualArea,
    AzimuthalEquidistant,
    CylindricalEqualArea { cos_phi0: f64 },
    ConicEqualArea { n: f64, c: f64, r0: f64 },
    ConicConformal { n: f64, f: f64 },
    ConicEquidistant { n: f64, g: f64 },
    Polyconic,
    RectangularPolyconic { phi0: f64, sin_phi0: f64 },
}

const EE_A1: f64 = 1.340264;
const EE_A2: f64 = -0.081106;
const EE_A3: f64 = 0.000893;
const EE_A4: f64 = 0.003796;

fn tany(y: f64) -> f64 {
    ((HALF_PI + y) / 2.0).tan()
}

impl Raw {
    /// d3 `conicEqualAreaRaw`。
    pub fn conic_equal_area(y0: f64, y1: f64) -> Raw {
        let sy0 = y0.sin();
        let n = (sy0 + y1.sin()) / 2.0;
        if n.abs() < EPSILON {
            return Raw::CylindricalEqualArea { cos_phi0: y0.cos() };
        }
        let c = 1.0 + sy0 * (2.0 * n - sy0);
        Raw::ConicEqualArea {
            n,
            c,
            r0: c.sqrt() / n,
        }
    }

    /// d3 `conicConformalRaw`。
    pub fn conic_conformal(y0: f64, y1: f64) -> Raw {
        let cy0 = y0.cos();
        let n = if y0 == y1 {
            y0.sin()
        } else {
            (cy0 / y1.cos()).ln() / (tany(y1) / tany(y0)).ln()
        };
        if n == 0.0 || n.is_nan() {
            return Raw::Mercator;
        }
        let f = cy0 * tany(y0).powf(n) / n;
        Raw::ConicConformal { n, f }
    }

    /// d3 `conicEquidistantRaw`。
    pub fn conic_equidistant(y0: f64, y1: f64) -> Raw {
        let cy0 = y0.cos();
        let n = if y0 == y1 {
            y0.sin()
        } else {
            (cy0 - y1.cos()) / (y1 - y0)
        };
        if n.abs() < EPSILON {
            return Raw::Equirectangular;
        }
        Raw::ConicEquidistant { n, g: cy0 / n + y0 }
    }

    /// 正向投影。
    pub fn forward(&self, lambda: f64, phi: f64) -> (f64, f64) {
        match *self {
            Raw::Equirectangular => (lambda, phi),
            Raw::Mercator => (lambda, ((HALF_PI + phi) / 2.0).tan().ln()),
            Raw::TransverseMercator => (((HALF_PI + phi) / 2.0).tan().ln(), -lambda),
            Raw::NaturalEarth1 => {
                let phi2 = phi * phi;
                let phi4 = phi2 * phi2;
                (
                    lambda
                        * (0.8707 - 0.131979 * phi2
                            + phi4 * (-0.013791 + phi4 * (0.003971 * phi2 - 0.001529 * phi4))),
                    phi * (1.007226
                        + phi2
                            * (0.015085 + phi4 * (-0.044475 + 0.028874 * phi2 - 0.005916 * phi4))),
                )
            }
            Raw::EqualEarth => {
                let m = 3f64.sqrt() / 2.0;
                let l = asin(m * phi.sin());
                let l2 = l * l;
                let l6 = l2 * l2 * l2;
                (
                    lambda * l.cos()
                        / (m * (EE_A1 + 3.0 * EE_A2 * l2 + l6 * (7.0 * EE_A3 + 9.0 * EE_A4 * l2))),
                    l * (EE_A1 + EE_A2 * l2 + l6 * (EE_A3 + EE_A4 * l2)),
                )
            }
            Raw::Orthographic => (phi.cos() * lambda.sin(), phi.sin()),
            Raw::Stereographic => {
                let cy = phi.cos();
                let k = 1.0 + lambda.cos() * cy;
                (cy * lambda.sin() / k, phi.sin() / k)
            }
            Raw::Gnomonic => {
                let cy = phi.cos();
                let k = lambda.cos() * cy;
                (cy * lambda.sin() / k, phi.sin() / k)
            }
            Raw::AzimuthalEqualArea | Raw::AzimuthalEquidistant => {
                let (cx, cy) = (lambda.cos(), phi.cos());
                let cxcy = cx * cy;
                let k = if *self == Raw::AzimuthalEqualArea {
                    (2.0 / (1.0 + cxcy)).sqrt()
                } else {
                    let c = acos(cxcy);
                    if c == 0.0 { 0.0 } else { c / c.sin() }
                };
                if k.is_infinite() {
                    return (2.0, 0.0);
                }
                (k * cy * lambda.sin(), k * phi.sin())
            }
            Raw::CylindricalEqualArea { cos_phi0 } => (lambda * cos_phi0, phi.sin() / cos_phi0),
            Raw::ConicEqualArea { n, c, r0 } => {
                let r = (c - 2.0 * n * phi.sin()).sqrt() / n;
                let x = lambda * n;
                (r * x.sin(), r0 - r * x.cos())
            }
            Raw::ConicConformal { n, f } => {
                let mut y = phi;
                if f > 0.0 {
                    if y < -HALF_PI + EPSILON {
                        y = -HALF_PI + EPSILON;
                    }
                } else if y > HALF_PI - EPSILON {
                    y = HALF_PI - EPSILON;
                }
                let r = f / tany(y).powf(n);
                (r * (n * lambda).sin(), f - r * (n * lambda).cos())
            }
            Raw::ConicEquidistant { n, g } => {
                let gy = g - phi;
                let nx = n * lambda;
                (gy * nx.sin(), g - gy * nx.cos())
            }
            Raw::Polyconic => {
                if phi.abs() < EPSILON {
                    return (lambda, 0.0);
                }
                let tan_phi = phi.tan();
                let k = lambda * phi.sin();
                (k.sin() / tan_phi, phi + (1.0 - k.cos()) / tan_phi)
            }
            Raw::RectangularPolyconic { phi0, sin_phi0 } => {
                let a = if sin_phi0 != 0.0 {
                    (lambda * sin_phi0 / 2.0).tan() / sin_phi0
                } else {
                    lambda / 2.0
                };
                if phi == 0.0 {
                    return (2.0 * a, -phi0);
                }
                let e = 2.0 * (a * phi.sin()).atan();
                let cot_phi = 1.0 / phi.tan();
                (e.sin() * cot_phi, phi + (1.0 - e.cos()) * cot_phi - phi0)
            }
        }
    }
}

/// 缩放、平移、平面旋转、翻转（d3 `scaleTranslateRotate`）。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Affine {
    a: f64,
    b: f64,
    dx: f64,
    dy: f64,
    sx: f64,
    sy: f64,
}

impl Affine {
    fn new(k: f64, dx: f64, dy: f64, sx: f64, sy: f64, alpha: f64) -> Affine {
        Affine {
            a: alpha.cos() * k,
            b: alpha.sin() * k,
            dx,
            dy,
            sx,
            sy,
        }
    }

    fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let (x, y) = (x * self.sx, y * self.sy);
        (
            self.a * x - self.b * y + self.dx,
            self.dy - self.b * x - self.a * y,
        )
    }
}

/// 单个投影（d3 `projectionMutator` 的状态）。
#[derive(Debug, Clone, PartialEq)]
pub struct Single {
    raw: Raw,
    k: f64,
    x: f64,
    y: f64,
    lambda: f64,
    phi: f64,
    rotate3: [f64; 3],
    alpha: f64,
    sx: f64,
    sy: f64,
    theta: Option<f64>,
    extent: Option<[f64; 4]>,
    delta2: f64,
    /// mercator / transverseMercator 自动按缩放设置方形裁剪范围（d3 `mercatorProjection`）。
    mercator: bool,
    user_extent: Option<[f64; 4]>,
    rotation: Rotation,
    transform: Affine,
}

impl Single {
    fn new(raw: Raw) -> Single {
        let mut p = Single {
            raw,
            k: 150.0,
            x: 480.0,
            y: 250.0,
            lambda: 0.0,
            phi: 0.0,
            rotate3: [0.0; 3],
            alpha: 0.0,
            sx: 1.0,
            sy: 1.0,
            theta: None,
            extent: None,
            delta2: 0.5,
            mercator: false,
            user_extent: None,
            rotation: Rotation::Identity,
            transform: Affine::new(150.0, 0.0, 0.0, 1.0, 1.0, 0.0),
        };
        p.recenter();
        p
    }

    fn recenter(&mut self) {
        let (cx, cy) = self.raw.forward(self.lambda, self.phi);
        let center = Affine::new(self.k, 0.0, 0.0, self.sx, self.sy, self.alpha).apply(cx, cy);
        self.transform = Affine::new(
            self.k,
            self.x - center.0,
            self.y - center.1,
            self.sx,
            self.sy,
            self.alpha,
        );
        self.rotation = Rotation::new(self.rotate3[0], self.rotate3[1], self.rotate3[2]);
        if self.mercator {
            self.reclip();
        }
    }

    fn reclip(&mut self) {
        let k = PI * self.k;
        let (l, p) = self.rotation.invert(0.0, 0.0);
        let (tx, ty) = self.project_rotate_transform(l, p);
        self.extent = Some(match self.user_extent {
            None => [tx - k, ty - k, tx + k, ty + k],
            Some(u) if self.raw == Raw::Mercator => {
                [(tx - k).max(u[0]), u[1], (tx + k).min(u[2]), u[3]]
            }
            Some(u) => [u[0], (ty - k).max(u[1]), u[2], (ty + k).min(u[3])],
        });
    }

    fn set_scale(&mut self, k: f64) -> &mut Self {
        self.k = k;
        self.recenter();
        self
    }

    fn set_translate(&mut self, x: f64, y: f64) -> &mut Self {
        self.x = x;
        self.y = y;
        self.recenter();
        self
    }

    fn set_center(&mut self, lon: f64, lat: f64) -> &mut Self {
        self.lambda = lon % 360.0 * RADIANS;
        self.phi = lat % 360.0 * RADIANS;
        self.recenter();
        self
    }

    fn set_rotate(&mut self, r: [f64; 3]) -> &mut Self {
        self.rotate3 = [
            r[0] % 360.0 * RADIANS,
            r[1] % 360.0 * RADIANS,
            r[2] % 360.0 * RADIANS,
        ];
        self.recenter();
        self
    }

    fn set_clip_angle(&mut self, angle: Option<f64>) -> &mut Self {
        self.theta = angle.filter(|a| *a != 0.0).map(|a| a * RADIANS);
        self
    }

    fn set_clip_extent(&mut self, e: Option<[f64; 4]>) -> &mut Self {
        if self.mercator {
            self.user_extent = e;
            self.reclip();
        } else {
            self.extent = e;
        }
        self
    }

    /// 投影 + 平面变换（弧度输入，已旋转）。
    fn project_transform(&self, lambda: f64, phi: f64) -> (f64, f64) {
        let (x, y) = self.raw.forward(lambda, phi);
        self.transform.apply(x, y)
    }

    fn project_rotate_transform(&self, lambda: f64, phi: f64) -> (f64, f64) {
        let (l, p) = self.rotation.forward(lambda, phi);
        self.project_transform(l, p)
    }

    /// 投影一个点（度），不裁剪（d3 `projection(point)`）。
    pub fn project(&self, lon: f64, lat: f64) -> (f64, f64) {
        self.project_rotate_transform(lon * RADIANS, lat * RADIANS)
    }

    /// 投影几何到接收者。
    pub fn stream(&self, g: &Geometry, sink: &mut dyn Stream) {
        match self.extent {
            Some(e) => {
                let mut post = RectClip::new(e, sink);
                self.stream_pre(g, &mut post);
            }
            None => self.stream_pre(g, sink),
        }
    }

    fn stream_pre(&self, g: &Geometry, post: &mut dyn Stream) {
        let mut resample = Resample::new(self, post);
        let kind = match self.theta {
            Some(t) => ClipKind::circle(t),
            None => ClipKind::Antimeridian,
        };
        let mut clip = Clip::new(kind, &mut resample);
        let mut front = RotateRadians {
            rotation: self.rotation,
            next: &mut clip,
        };
        walk(g, &mut front);
    }
}

/// 度 → 弧度并旋转（d3 `transformRadians` + `transformRotate`）。
struct RotateRadians<'a> {
    rotation: Rotation,
    next: &'a mut dyn Stream,
}

impl Stream for RotateRadians<'_> {
    fn point(&mut self, x: f64, y: f64, m: u8) {
        let (l, p) = self.rotation.forward(x * RADIANS, y * RADIANS);
        self.next.point(l, p, m);
    }
    fn line_start(&mut self) {
        self.next.line_start();
    }
    fn line_end(&mut self) {
        self.next.line_end();
    }
    fn polygon_start(&mut self) {
        self.next.polygon_start();
    }
    fn polygon_end(&mut self) {
        self.next.polygon_end();
    }
    fn sphere(&mut self) {
        self.next.sphere();
    }
}

const MAX_DEPTH: i32 = 16;

#[derive(Clone, Copy, PartialEq)]
enum RMode {
    Point,
    Line,
    RingFirst,
}

/// 自适应重采样 + 投影（d3 `resample`）：投影后弯曲的边按精度细分。
struct Resample<'a> {
    proj: &'a Single,
    next: &'a mut dyn Stream,
    mode: RMode,
    in_polygon: bool,
    ring: bool,
    first: (f64, f64, f64, f64, f64, f64),
    prev: (f64, f64, f64, f64, f64, f64),
}

impl<'a> Resample<'a> {
    fn new(proj: &'a Single, next: &'a mut dyn Stream) -> Resample<'a> {
        let nan6 = (f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN);
        Resample {
            proj,
            next,
            mode: RMode::Point,
            in_polygon: false,
            ring: false,
            first: nan6,
            prev: nan6,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line_to(
        &mut self,
        (x0, y0, lambda0, a0, b0, c0): (f64, f64, f64, f64, f64, f64),
        (x1, y1, lambda1, a1, b1, c1): (f64, f64, f64, f64, f64, f64),
        depth: i32,
    ) {
        let delta2 = self.proj.delta2;
        let (dx, dy) = (x1 - x0, y1 - y0);
        let d2 = dx * dx + dy * dy;
        if d2 > 4.0 * delta2 && depth > 0 {
            let depth = depth - 1;
            let (a, b, c) = (a0 + a1, b0 + b1, c0 + c1);
            let m = (a * a + b * b + c * c).sqrt();
            let c = c / m;
            let phi2 = asin(c);
            let lambda2 =
                if ((c.abs() - 1.0).abs() < EPSILON) || (lambda0 - lambda1).abs() < EPSILON {
                    (lambda0 + lambda1) / 2.0
                } else {
                    b.atan2(a)
                };
            let (x2, y2) = self.proj.project_transform(lambda2, phi2);
            let (dx2, dy2) = (x2 - x0, y2 - y0);
            let dz = dy * dx2 - dx * dy2;
            if dz * dz / d2 > delta2
                || ((dx * dx2 + dy * dy2) / d2 - 0.5).abs() > 0.3
                || a0 * a1 + b0 * b1 + c0 * c1 < COS_MIN_DISTANCE
            {
                let mid = (x2, y2, lambda2, a / m, b / m, c);
                self.line_to((x0, y0, lambda0, a0, b0, c0), mid, depth);
                self.next.point(x2, y2, 0);
                self.line_to(mid, (x1, y1, lambda1, a1, b1, c1), depth);
            }
        }
    }

    fn line_point(&mut self, lambda: f64, phi: f64) {
        let c = cartesian(lambda, phi);
        let (x, y) = self.proj.project_transform(lambda, phi);
        let cur = (x, y, lambda, c[0], c[1], c[2]);
        if self.proj.delta2 > 0.0 {
            let prev = self.prev;
            self.line_to(prev, cur, MAX_DEPTH);
        }
        self.prev = cur;
        self.next.point(x, y, 0);
    }
}

/// cos(30°)：相邻采样点的最小角距离。
const COS_MIN_DISTANCE: f64 = 0.866_025_403_784_438_6;

impl Stream for Resample<'_> {
    fn point(&mut self, lambda: f64, phi: f64, _m: u8) {
        match self.mode {
            RMode::Point => {
                let (x, y) = self.proj.project_transform(lambda, phi);
                self.next.point(x, y, 0);
            }
            RMode::Line => self.line_point(lambda, phi),
            RMode::RingFirst => {
                self.line_point(lambda, phi);
                self.first = self.prev;
                self.mode = RMode::Line;
            }
        }
    }

    fn line_start(&mut self) {
        self.prev.0 = f64::NAN;
        self.next.line_start();
        if self.in_polygon {
            self.mode = RMode::RingFirst;
            self.ring = true;
        } else {
            self.mode = RMode::Line;
        }
    }

    fn line_end(&mut self) {
        if self.ring {
            self.ring = false;
            if self.proj.delta2 > 0.0 && self.mode == RMode::Line {
                let (prev, first) = (self.prev, self.first);
                self.line_to(prev, first, MAX_DEPTH);
            }
        }
        self.mode = RMode::Point;
        self.next.line_end();
    }

    fn polygon_start(&mut self) {
        self.next.polygon_start();
        self.in_polygon = true;
    }

    fn polygon_end(&mut self) {
        self.next.polygon_end();
        self.in_polygon = false;
    }

    fn sphere(&mut self) {
        self.next.sphere();
    }
}

/// 投影：单个或 albersUsa 复合投影。
#[derive(Debug, Clone, PartialEq)]
pub enum Projection {
    /// 单个投影。
    Single(Box<Single>),
    /// 美国本土 + 阿拉斯加 + 夏威夷（d3 `geoAlbersUsa`）。
    AlbersUsa(Box<[Single; 3]>),
}

fn albers() -> Single {
    let mut p = Single::new(Raw::conic_equal_area(29.5 * RADIANS, 45.5 * RADIANS));
    p.set_scale(1070.0)
        .set_translate(480.0, 250.0)
        .set_rotate([96.0, 0.0, 0.0])
        .set_center(-0.6, 38.7);
    p
}

fn conic(raw: Raw) -> Single {
    Single::new(raw)
}

/// 已知投影名（G2 `coordinate.type`，即 d3 `geoXxx` 去掉前缀）。
pub fn named(name: &str) -> Option<Projection> {
    let single = |p: Single| Some(Projection::Single(Box::new(p)));
    let with = |raw: Raw, k: f64| {
        let mut p = Single::new(raw);
        p.set_scale(k);
        p
    };
    let azimuthal = |raw: Raw, k: f64, angle: f64| {
        let mut p = with(raw, k);
        p.set_clip_angle(Some(angle));
        p
    };
    let default_parallels = (0.0, PI / 3.0);
    match name {
        "equirectangular" => single(with(Raw::Equirectangular, 152.63)),
        "mercator" => {
            let mut p = Single::new(Raw::Mercator);
            p.mercator = true;
            p.set_scale(961.0 / TAU);
            single(p)
        }
        "transverseMercator" => {
            let mut p = Single::new(Raw::TransverseMercator);
            p.mercator = true;
            p.set_rotate([0.0, 0.0, 90.0]).set_scale(159.155);
            single(p)
        }
        "naturalEarth1" | "naturalEarth" => single(with(Raw::NaturalEarth1, 175.295)),
        "equalEarth" => single(with(Raw::EqualEarth, 177.158)),
        "orthographic" => single(azimuthal(Raw::Orthographic, 249.5, 90.0 + EPSILON)),
        "stereographic" => single(azimuthal(Raw::Stereographic, 250.0, 142.0)),
        "gnomonic" => single(azimuthal(Raw::Gnomonic, 144.049, 60.0)),
        "azimuthalEqualArea" => single(azimuthal(Raw::AzimuthalEqualArea, 124.75, 180.0 - 1e-3)),
        "azimuthalEquidistant" => {
            single(azimuthal(Raw::AzimuthalEquidistant, 79.4188, 180.0 - 1e-3))
        }
        "conicEqualArea" => {
            let mut p = conic(Raw::conic_equal_area(
                default_parallels.0,
                default_parallels.1,
            ));
            p.set_scale(155.424).set_center(0.0, 33.6442);
            single(p)
        }
        "albers" => single(albers()),
        "conicConformal" => {
            let mut p = conic(Raw::conic_conformal(30.0 * RADIANS, 30.0 * RADIANS));
            p.set_scale(109.5);
            single(p)
        }
        "conicEquidistant" => {
            let mut p = conic(Raw::conic_equidistant(
                default_parallels.0,
                default_parallels.1,
            ));
            p.set_scale(131.154).set_center(0.0, 13.9389);
            single(p)
        }
        "polyconic" => single(with(Raw::Polyconic, 103.74)),
        "rectangularPolyconic" => single(with(
            Raw::RectangularPolyconic {
                phi0: 0.0,
                sin_phi0: 0.0,
            },
            131.215,
        )),
        "albersUsa" => {
            let lower48 = albers();
            let mut alaska = conic(Raw::conic_equal_area(55.0 * RADIANS, 65.0 * RADIANS));
            alaska.set_rotate([154.0, 0.0, 0.0]).set_center(-2.0, 58.5);
            let mut hawaii = conic(Raw::conic_equal_area(8.0 * RADIANS, 18.0 * RADIANS));
            hawaii.set_rotate([157.0, 0.0, 0.0]).set_center(-3.0, 19.9);
            let mut p = Projection::AlbersUsa(Box::new([lower48, alaska, hawaii]));
            p.set_scale(1070.0);
            Some(p)
        }
        _ => None,
    }
}

/// 从 G2 `coordinate.type` 解析投影名。支持字符串，以及示例里 `{expr: "projection(polyconicRaw)…"}`
/// 这样的 d3 构造表达式（按里面出现的投影名识别）。
pub fn projection_name(ty: &Opt) -> Option<String> {
    let text = match ty {
        Opt::Str(s) => s.to_string(),
        Opt::Obj(_) => ty
            .get("expr")
            .str()
            .or_else(|| ty.get("__unsupported_fn").str())?
            .to_string(),
        _ => return None,
    };
    let names = [
        "rectangularPolyconic",
        "polyconic",
        "transverseMercator",
        "mercator",
        "naturalEarth1",
        "equalEarth",
        "orthographic",
        "stereographic",
        "gnomonic",
        "azimuthalEqualArea",
        "azimuthalEquidistant",
        "conicEqualArea",
        "conicConformal",
        "conicEquidistant",
        "albersUsa",
        "albers",
        "equirectangular",
    ];
    let lower = text.to_ascii_lowercase();
    let plain = lower.trim_start_matches("geo");
    names
        .iter()
        .find(|n| plain == n.to_ascii_lowercase())
        .or_else(|| {
            names
                .iter()
                .find(|n| lower.contains(&n.to_ascii_lowercase()))
        })
        .map(|n| n.to_string())
}

fn nums(o: &Opt) -> Vec<f64> {
    o.arr().iter().filter_map(Opt::num).collect()
}

impl Projection {
    /// 由 G2 `coordinate` 选项创建（默认 equalEarth，与 G2 `geoView` 一致）。缩放与平移由
    /// fit 决定，选项里的 `scale` / `translate` 不使用；其余选项（`rotate`、`center`、
    /// `parallels`、`clipAngle`、`clipExtent`、`precision`、`reflectX/Y`、`angle`）照 d3 设置。
    pub fn from_opt(coord: &Opt) -> Projection {
        let name = projection_name(coord.get("type")).unwrap_or_else(|| "equalEarth".into());
        let mut p = named(&name).unwrap_or_else(|| named("equalEarth").expect("equalEarth"));
        if let Projection::Single(s) = &mut p {
            let par = nums(coord.get("parallels"));
            if par.len() == 2 {
                let (a, b) = (par[0] * RADIANS, par[1] * RADIANS);
                let raw = match s.raw {
                    Raw::ConicEqualArea { .. } | Raw::CylindricalEqualArea { .. } => {
                        Some(Raw::conic_equal_area(a, b))
                    }
                    Raw::ConicConformal { .. } => Some(Raw::conic_conformal(a, b)),
                    Raw::ConicEquidistant { .. } => Some(Raw::conic_equidistant(a, b)),
                    _ => None,
                };
                if let Some(raw) = raw {
                    s.raw = raw;
                    s.recenter();
                }
            }
            if let (Some(par), Raw::RectangularPolyconic { .. }) =
                (coord.get("parallel").num(), s.raw)
            {
                s.raw = Raw::RectangularPolyconic {
                    phi0: par * RADIANS,
                    sin_phi0: (par * RADIANS).sin(),
                };
                s.recenter();
            }
            let r = nums(coord.get("rotate"));
            if r.len() >= 2 {
                let gamma = r.get(2).copied().unwrap_or(0.0);
                let gamma = if name == "transverseMercator" {
                    gamma + 90.0
                } else {
                    gamma
                };
                s.set_rotate([r[0], r[1], gamma]);
            }
            let c = nums(coord.get("center"));
            if c.len() == 2 {
                s.set_center(c[0], c[1]);
            }
            if let Some(a) = coord.get("angle").num() {
                s.alpha = a % 360.0 * RADIANS;
                s.recenter();
            }
            if coord.get("reflectX").bool() == Some(true) {
                s.sx = -1.0;
                s.recenter();
            }
            if coord.get("reflectY").bool() == Some(true) {
                s.sy = -1.0;
                s.recenter();
            }
            if let Some(a) = coord.get("clipAngle").num() {
                s.set_clip_angle(Some(a));
            }
            let e: Vec<Vec<f64>> = coord.get("clipExtent").arr().iter().map(nums).collect();
            if e.len() == 2 && e[0].len() == 2 && e[1].len() == 2 {
                s.set_clip_extent(Some([e[0][0], e[0][1], e[1][0], e[1][1]]));
            }
        }
        if let Some(pr) = coord.get("precision").num() {
            p.set_precision(pr);
        }
        p
    }

    /// 设置缩放（albersUsa 同步三个子投影）。
    pub fn set_scale(&mut self, k: f64) {
        match self {
            Projection::Single(s) => {
                s.set_scale(k);
            }
            Projection::AlbersUsa(ps) => {
                let t = (ps[0].x, ps[0].y);
                ps[0].set_scale(k);
                ps[1].set_scale(k * 0.35);
                ps[2].set_scale(k);
                self.set_translate(t.0, t.1);
            }
        }
    }

    /// 当前缩放。
    pub fn scale(&self) -> f64 {
        match self {
            Projection::Single(s) => s.k,
            Projection::AlbersUsa(ps) => ps[0].k,
        }
    }

    /// 设置平移。
    pub fn set_translate(&mut self, x: f64, y: f64) {
        match self {
            Projection::Single(s) => {
                s.set_translate(x, y);
            }
            Projection::AlbersUsa(ps) => {
                let k = ps[0].k;
                ps[0].set_translate(x, y).set_clip_extent(Some([
                    x - 0.455 * k,
                    y - 0.238 * k,
                    x + 0.455 * k,
                    y + 0.238 * k,
                ]));
                ps[1]
                    .set_translate(x - 0.307 * k, y + 0.201 * k)
                    .set_clip_extent(Some([
                        x - 0.425 * k + EPSILON,
                        y + 0.120 * k + EPSILON,
                        x - 0.214 * k - EPSILON,
                        y + 0.234 * k - EPSILON,
                    ]));
                ps[2]
                    .set_translate(x - 0.205 * k, y + 0.212 * k)
                    .set_clip_extent(Some([
                        x - 0.214 * k + EPSILON,
                        y + 0.166 * k + EPSILON,
                        x - 0.115 * k - EPSILON,
                        y + 0.234 * k - EPSILON,
                    ]));
            }
        }
    }

    /// 重采样精度（像素）。
    pub fn set_precision(&mut self, precision: f64) {
        let d2 = precision * precision;
        match self {
            Projection::Single(s) => s.delta2 = d2,
            Projection::AlbersUsa(ps) => {
                for s in ps.iter_mut() {
                    s.delta2 = d2;
                }
            }
        }
    }

    /// 投影一个点（度）。albersUsa 不在任何分区里时返回 `None`。
    pub fn project(&self, lon: f64, lat: f64) -> Option<P2> {
        match self {
            Projection::Single(s) => {
                let (x, y) = s.project(lon, lat);
                (x.is_finite() && y.is_finite()).then_some([x, y])
            }
            // 点经过整条流水线只剩投影 + 分区矩形的可见性判断，直接算。
            Projection::AlbersUsa(ps) => ps.iter().find_map(|s| {
                let (x, y) = s.project(lon, lat);
                let e = s.extent?;
                (e[0] <= x && x <= e[2] && e[1] <= y && y <= e[3]).then_some([x, y])
            }),
        }
    }

    /// 投影几何，返回屏幕坐标的路径段。
    pub fn path(&self, g: &Geometry) -> Vec<super::stream::Part> {
        let mut sink = PathSink::default();
        match self {
            Projection::Single(s) => s.stream(g, &mut sink),
            Projection::AlbersUsa(ps) => {
                for s in ps.iter() {
                    s.stream(g, &mut sink);
                }
            }
        }
        sink.parts
    }

    /// d3 `fitExtent`：缩放、平移使对象落在 `[x0, y0, x1, y1]` 内并居中。
    pub fn fit_extent(&mut self, extent: [f64; 4], object: &[Geometry]) {
        self.set_scale(150.0);
        self.set_translate(0.0, 0.0);
        let parts: Vec<_> = object.iter().flat_map(|g| self.path(g)).collect();
        let Some(b) = super::stream::bounds(&parts) else {
            return;
        };
        let (w, h) = (extent[2] - extent[0], extent[3] - extent[1]);
        let k = (w / (b[2] - b[0])).min(h / (b[3] - b[1]));
        let x = extent[0] + (w - k * (b[2] + b[0])) / 2.0;
        let y = extent[1] + (h - k * (b[3] + b[1])) / 2.0;
        self.set_scale(150.0 * k);
        self.set_translate(x, y);
    }
}

#[cfg(test)]
#[path = "projection_test.rs"]
mod tests;
