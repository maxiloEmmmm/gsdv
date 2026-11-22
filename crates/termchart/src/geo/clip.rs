//! 裁剪：投影前的球面裁剪（沿反子午线切开、小圆裁剪）与投影后的矩形裁剪，以及把被切开的
//! 多边形沿裁剪边重新连接的 rejoin 算法。移植自 d3-geo（ISC，Copyright Mike Bostock）
//! `src/clip/{index,buffer,rejoin,antimeridian,circle,rectangle,line}.js` 与 `src/polygonContains.js`。

use super::math::*;
use super::stream::{P2, Stream};

/// 带端点标记的点（d3 的 `[x, y, m]`）。
pub type P3 = [f64; 3];

fn point_equal(a: &[f64], b: &[f64]) -> bool {
    (a[0] - b[0]).abs() < EPSILON && (a[1] - b[1]).abs() < EPSILON
}

/// 裁剪缓冲：把裁剪出的线段先存起来（d3 `clipBuffer`）。
#[derive(Debug, Default)]
pub struct ClipBuffer {
    lines: Vec<Vec<P3>>,
}

impl Stream for ClipBuffer {
    fn point(&mut self, x: f64, y: f64, m: u8) {
        if let Some(line) = self.lines.last_mut() {
            line.push([x, y, f64::from(m)]);
        }
    }

    fn line_start(&mut self) {
        self.lines.push(Vec::new());
    }

    fn line_end(&mut self) {}
}

impl ClipBuffer {
    pub(super) fn rejoin(&mut self) {
        if self.lines.len() > 1 {
            let mut last = self.lines.pop().unwrap_or_default();
            let first = self.lines.remove(0);
            last.extend(first);
            self.lines.push(last);
        }
    }

    pub(super) fn result(&mut self) -> Vec<Vec<P3>> {
        std::mem::take(&mut self.lines)
    }
}

struct Inter {
    x: P3,
    /// 所属线段（subject 节点才有）。
    z: Option<usize>,
    o: usize,
    e: bool,
    v: bool,
    n: usize,
    p: usize,
}

fn link(nodes: &mut [Inter], ids: &[usize]) {
    let n = ids.len();
    if n == 0 {
        return;
    }
    for i in 0..n {
        let (a, b) = (ids[i], ids[(i + 1) % n]);
        nodes[a].n = b;
        nodes[b].p = a;
    }
}

/// 插值回调：沿裁剪边从 `from` 走到 `to`（`None` 表示整个裁剪边界）。
pub type Interpolate<'a> = &'a dyn Fn(Option<&P3>, Option<&P3>, i32, &mut dyn Stream);

/// 把切开的多边形线段沿裁剪边重新连接（d3 `clipRejoin`）。
#[allow(clippy::needless_range_loop)]
pub fn rejoin(
    mut segments: Vec<Vec<P3>>,
    compare: &dyn Fn(&P3, &P3) -> f64,
    mut start_inside: bool,
    interpolate: Interpolate<'_>,
    stream: &mut dyn Stream,
) {
    let mut nodes: Vec<Inter> = Vec::new();
    let mut subject: Vec<usize> = Vec::new();
    let mut clip: Vec<usize> = Vec::new();
    for si in 0..segments.len() {
        let n = segments[si].len();
        if n < 2 {
            continue;
        }
        let n = n - 1;
        let p0 = segments[si][0];
        let p1 = segments[si][n];
        if point_equal(&p0, &p1) {
            if p0[2] == 0.0 && p1[2] == 0.0 {
                stream.line_start();
                for p in &segments[si][..n] {
                    stream.point(p[0], p[1], 0);
                }
                stream.line_end();
                continue;
            }
            // 退化情况：把终点挪开一点。
            segments[si][n][0] += 2.0 * EPSILON;
        }
        let p1 = segments[si][n];
        let base = nodes.len();
        let mk = |x: P3, z: Option<usize>, o: usize, e: bool| Inter {
            x,
            z,
            o,
            e,
            v: false,
            n: 0,
            p: 0,
        };
        nodes.push(mk(p0, Some(si), base + 1, true));
        nodes.push(mk(p0, None, base, false));
        nodes.push(mk(p1, Some(si), base + 3, false));
        nodes.push(mk(p1, None, base + 2, true));
        subject.push(base);
        clip.push(base + 1);
        subject.push(base + 2);
        clip.push(base + 3);
    }
    if subject.is_empty() {
        return;
    }
    clip.sort_by(|&a, &b| {
        compare(&nodes[a].x, &nodes[b].x)
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    link(&mut nodes, &subject);
    link(&mut nodes, &clip);
    for &c in &clip {
        start_inside = !start_inside;
        nodes[c].e = start_inside;
    }
    let start = subject[0];
    let mut guard = 0usize;
    let limit = nodes.len() * 4 + 16;
    loop {
        let mut current = start;
        let mut is_subject = true;
        while nodes[current].v {
            current = nodes[current].n;
            if current == start {
                return;
            }
        }
        let mut points = nodes[current].z;
        stream.line_start();
        loop {
            guard += 1;
            if guard > limit {
                stream.line_end();
                return;
            }
            nodes[current].v = true;
            let o = nodes[current].o;
            nodes[o].v = true;
            if nodes[current].e {
                if is_subject {
                    if let Some(si) = points {
                        for p in &segments[si] {
                            stream.point(p[0], p[1], 0);
                        }
                    }
                } else {
                    let next = nodes[current].n;
                    interpolate(Some(&nodes[current].x), Some(&nodes[next].x), 1, stream);
                }
                current = nodes[current].n;
            } else {
                if is_subject {
                    points = nodes[nodes[current].p].z;
                    if let Some(si) = points {
                        for p in segments[si].iter().rev() {
                            stream.point(p[0], p[1], 0);
                        }
                    }
                } else {
                    let prev = nodes[current].p;
                    interpolate(Some(&nodes[current].x), Some(&nodes[prev].x), -1, stream);
                }
                current = nodes[current].p;
            }
            current = nodes[current].o;
            points = nodes[current].z;
            is_subject = !is_subject;
            if nodes[current].v {
                break;
            }
        }
        stream.line_end();
    }
}

fn longitude(p: &P2) -> f64 {
    if p[0].abs() <= PI {
        p[0]
    } else {
        sign(p[0]) * ((p[0].abs() + PI) % TAU - PI)
    }
}

/// 球面多边形是否包含点（弧度，d3 `polygonContains`）。
pub fn polygon_contains(polygon: &[Vec<P2>], point: P2) -> bool {
    let lambda = longitude(&point);
    let mut phi = point[1];
    let sin_phi = phi.sin();
    let normal = [lambda.sin(), -lambda.cos(), 0.0];
    let mut angle = 0.0;
    let mut winding: i32 = 0;
    let mut sum = Adder::default();
    if sin_phi == 1.0 {
        phi = HALF_PI + EPSILON;
    } else if sin_phi == -1.0 {
        phi = -HALF_PI - EPSILON;
    }
    for ring in polygon {
        let m = ring.len();
        if m == 0 {
            continue;
        }
        let mut point0 = ring[m - 1];
        let mut lambda0 = longitude(&point0);
        let phi0 = point0[1] / 2.0 + QUARTER_PI;
        let mut sin_phi0 = phi0.sin();
        let mut cos_phi0 = phi0.cos();
        for &point1 in ring {
            let lambda1 = longitude(&point1);
            let phi1 = point1[1] / 2.0 + QUARTER_PI;
            let sin_phi1 = phi1.sin();
            let cos_phi1 = phi1.cos();
            let delta = lambda1 - lambda0;
            let sgn = if delta >= 0.0 { 1.0 } else { -1.0 };
            let abs_delta = sgn * delta;
            let antimeridian = abs_delta > PI;
            let k = sin_phi0 * sin_phi1;
            sum.add((k * sgn * abs_delta.sin()).atan2(cos_phi0 * cos_phi1 + k * abs_delta.cos()));
            angle += if antimeridian {
                delta + sgn * TAU
            } else {
                delta
            };
            if antimeridian ^ (lambda0 >= lambda) ^ (lambda1 >= lambda) {
                let arc = normalize(cross(
                    cartesian(point0[0], point0[1]),
                    cartesian(point1[0], point1[1]),
                ));
                let inter = normalize(cross(normal, arc));
                let dir = antimeridian ^ (delta >= 0.0);
                let phi_arc = if dir { -1.0 } else { 1.0 } * asin(inter[2]);
                if phi > phi_arc || (phi == phi_arc && (arc[0] != 0.0 || arc[1] != 0.0)) {
                    winding += if dir { 1 } else { -1 };
                }
            }
            lambda0 = lambda1;
            sin_phi0 = sin_phi1;
            cos_phi0 = cos_phi1;
            point0 = point1;
        }
    }
    let south = angle < -EPSILON || (angle < EPSILON && sum.value() < -EPSILON2);
    south ^ ((winding & 1) != 0)
}

/// 小圆裁剪参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    radius: f64,
    cr: f64,
    small_radius: bool,
    not_hemisphere: bool,
    delta: f64,
}

/// 投影前裁剪的种类。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClipKind {
    /// 沿反子午线切开（默认）。
    Antimeridian,
    /// 以投影中心为圆心的小圆（clipAngle）。
    Circle(Circle),
}

impl ClipKind {
    /// 小圆裁剪，半径为弧度。
    pub fn circle(radius: f64) -> ClipKind {
        let cr = radius.cos();
        ClipKind::Circle(Circle {
            radius,
            cr,
            small_radius: cr > 0.0,
            not_hemisphere: cr.abs() > EPSILON,
            delta: 2.0 * RADIANS,
        })
    }

    fn visible(&self, lambda: f64, phi: f64) -> bool {
        match self {
            ClipKind::Antimeridian => true,
            ClipKind::Circle(c) => lambda.cos() * phi.cos() > c.cr,
        }
    }

    fn start(&self) -> P2 {
        match self {
            ClipKind::Antimeridian => [-PI, -HALF_PI],
            ClipKind::Circle(c) => {
                if c.small_radius {
                    [0.0, -c.radius]
                } else {
                    [-PI, c.radius - PI]
                }
            }
        }
    }

    fn interpolate(&self, from: Option<&P3>, to: Option<&P3>, direction: i32, s: &mut dyn Stream) {
        match self {
            ClipKind::Antimeridian => antimeridian_interpolate(from, to, direction, s),
            ClipKind::Circle(c) => circle_stream(s, c.radius, c.delta, direction, from, to),
        }
    }

    fn line(&self) -> LineClip {
        match self {
            ClipKind::Antimeridian => LineClip::Anti(AntiLine {
                lambda0: f64::NAN,
                phi0: f64::NAN,
                sign0: f64::NAN,
                clean: 0,
            }),
            ClipKind::Circle(c) => LineClip::Circle(CircleLine {
                c: *c,
                point0: None,
                c0: 0,
                v0: false,
                v00: false,
                clean: 0,
            }),
        }
    }
}

/// 两种球面裁剪共用的交点排序（沿裁剪边）。
fn compare_intersection(a: &P3, b: &P3) -> f64 {
    let f = |p: &P3| {
        if p[0] < 0.0 {
            p[1] - HALF_PI - EPSILON
        } else {
            HALF_PI - p[1]
        }
    };
    f(a) - f(b)
}

fn antimeridian_interpolate(
    from: Option<&P3>,
    to: Option<&P3>,
    direction: i32,
    s: &mut dyn Stream,
) {
    match (from, to) {
        (Some(from), Some(to)) => {
            if (from[0] - to[0]).abs() > EPSILON {
                let lambda = if from[0] < to[0] { PI } else { -PI };
                let phi = f64::from(direction) * lambda / 2.0;
                s.point(-lambda, phi, 0);
                s.point(0.0, phi, 0);
                s.point(lambda, phi, 0);
            } else {
                s.point(to[0], to[1], 0);
            }
        }
        _ => {
            let phi = f64::from(direction) * HALF_PI;
            for (x, y) in [
                (-PI, phi),
                (0.0, phi),
                (PI, phi),
                (PI, 0.0),
                (PI, -phi),
                (0.0, -phi),
                (-PI, -phi),
                (-PI, 0.0),
                (-PI, phi),
            ] {
                s.point(x, y, 0);
            }
        }
    }
}

/// 以 [0°, 0°] 为圆心的圆（d3 `circleStream`）。
fn circle_stream(
    s: &mut dyn Stream,
    radius: f64,
    delta: f64,
    direction: i32,
    t0: Option<&P3>,
    t1: Option<&P3>,
) {
    if delta == 0.0 {
        return;
    }
    let dir = f64::from(direction);
    let (cos_r, sin_r) = (radius.cos(), radius.sin());
    let step = dir * delta;
    let (mut t, end) = match (t0, t1) {
        (Some(a), Some(b)) => {
            let mut t0 = circle_radius(cos_r, a);
            let t1 = circle_radius(cos_r, b);
            if (direction > 0 && t0 < t1) || (direction < 0 && t0 > t1) {
                t0 += dir * TAU;
            }
            (t0, t1)
        }
        _ => (radius + dir * TAU, radius - step / 2.0),
    };
    let mut guard = 0;
    while ((direction > 0 && t > end) || (direction < 0 && t < end)) && guard < 100_000 {
        let p = spherical([cos_r, -sin_r * t.cos(), -sin_r * t.sin()]);
        s.point(p[0], p[1], 0);
        t -= step;
        guard += 1;
    }
}

fn circle_radius(cos_r: f64, point: &P3) -> f64 {
    let mut p = cartesian(point[0], point[1]);
    p[0] -= cos_r;
    let p = normalize(p);
    let radius = acos(-p[1]);
    ((if -p[2] < 0.0 { -radius } else { radius }) + TAU - EPSILON) % TAU
}

/// 线裁剪器：把一条线切成可见的若干段。
enum LineClip {
    Anti(AntiLine),
    Circle(CircleLine),
}

impl LineClip {
    fn line_start(&mut self, out: &mut dyn Stream) {
        match self {
            LineClip::Anti(a) => {
                out.line_start();
                a.clean = 1;
            }
            LineClip::Circle(c) => {
                c.v00 = false;
                c.v0 = false;
                c.clean = 1;
            }
        }
    }

    fn point(&mut self, out: &mut dyn Stream, lambda: f64, phi: f64) {
        match self {
            LineClip::Anti(a) => a.point(out, lambda, phi),
            LineClip::Circle(c) => c.point(out, lambda, phi),
        }
    }

    fn line_end(&mut self, out: &mut dyn Stream) {
        match self {
            LineClip::Anti(a) => {
                out.line_end();
                a.lambda0 = f64::NAN;
                a.phi0 = f64::NAN;
            }
            LineClip::Circle(c) => {
                if c.v0 {
                    out.line_end();
                }
                c.point0 = None;
            }
        }
    }

    /// 0：有交点或空线；1：无交点；2：有交点且首尾两段应连接。
    fn clean(&self) -> i32 {
        match self {
            LineClip::Anti(a) => 2 - a.clean,
            LineClip::Circle(c) => c.clean | (i32::from(c.v00 && c.v0) << 1),
        }
    }
}

struct AntiLine {
    lambda0: f64,
    phi0: f64,
    sign0: f64,
    clean: i32,
}

impl AntiLine {
    fn point(&mut self, out: &mut dyn Stream, mut lambda1: f64, phi1: f64) {
        let sign1 = if lambda1 > 0.0 { PI } else { -PI };
        let delta = (lambda1 - self.lambda0).abs();
        if (delta - PI).abs() < EPSILON {
            // 线穿过极点。
            self.phi0 = if (self.phi0 + phi1) / 2.0 > 0.0 {
                HALF_PI
            } else {
                -HALF_PI
            };
            out.point(self.lambda0, self.phi0, 0);
            out.point(self.sign0, self.phi0, 0);
            out.line_end();
            out.line_start();
            out.point(sign1, self.phi0, 0);
            out.point(lambda1, self.phi0, 0);
            self.clean = 0;
        } else if self.sign0 != sign1 && delta >= PI {
            // 线穿过反子午线。
            if (self.lambda0 - self.sign0).abs() < EPSILON {
                self.lambda0 -= self.sign0 * EPSILON;
            }
            if (lambda1 - sign1).abs() < EPSILON {
                lambda1 -= sign1 * EPSILON;
            }
            self.phi0 = antimeridian_intersect(self.lambda0, self.phi0, lambda1, phi1);
            out.point(self.sign0, self.phi0, 0);
            out.line_end();
            out.line_start();
            out.point(sign1, self.phi0, 0);
            self.clean = 0;
        }
        self.lambda0 = lambda1;
        self.phi0 = phi1;
        out.point(lambda1, phi1, 0);
        self.sign0 = sign1;
    }
}

fn antimeridian_intersect(lambda0: f64, phi0: f64, lambda1: f64, phi1: f64) -> f64 {
    let s = (lambda0 - lambda1).sin();
    if s.abs() > EPSILON {
        let (cos_phi0, cos_phi1) = (phi0.cos(), phi1.cos());
        ((phi0.sin() * cos_phi1 * lambda1.sin() - phi1.sin() * cos_phi0 * lambda0.sin())
            / (cos_phi0 * cos_phi1 * s))
            .atan()
    } else {
        (phi0 + phi1) / 2.0
    }
}

struct CircleLine {
    c: Circle,
    point0: Option<P2>,
    c0: i32,
    v0: bool,
    v00: bool,
    clean: i32,
}

impl CircleLine {
    fn code(&self, lambda: f64, phi: f64) -> i32 {
        let r = if self.c.small_radius {
            self.c.radius
        } else {
            PI - self.c.radius
        };
        let mut code = 0;
        if lambda < -r {
            code |= 1;
        } else if lambda > r {
            code |= 2;
        }
        if phi < -r {
            code |= 4;
        } else if phi > r {
            code |= 8;
        }
        code
    }

    fn point(&mut self, out: &mut dyn Stream, lambda: f64, phi: f64) {
        let c = self.c;
        let point1 = [lambda, phi];
        let v = lambda.cos() * phi.cos() > c.cr;
        let code = if c.small_radius {
            if v { 0 } else { self.code(lambda, phi) }
        } else if v {
            self.code(lambda + if lambda < 0.0 { PI } else { -PI }, phi)
        } else {
            0
        };
        if self.point0.is_none() {
            self.v00 = v;
            self.v0 = v;
            if v {
                out.line_start();
            }
        }
        if v != self.v0 {
            self.clean = 0;
            let p0 = self.point0.unwrap_or(point1);
            let point2 = if v {
                // 从外到内。
                out.line_start();
                let p2 = intersect(&c, point1, p0).unwrap_or(point1);
                out.point(p2[0], p2[1], 0);
                p2
            } else {
                // 从内到外。
                let p2 = intersect(&c, p0, point1).unwrap_or(p0);
                out.point(p2[0], p2[1], 2);
                out.line_end();
                p2
            };
            self.point0 = Some(point2);
        } else if c.not_hemisphere
            && self.point0.is_some()
            && (c.small_radius ^ v)
            && (code & self.c0) == 0
            && let Some((t0, t1)) = intersect2(&c, point1, self.point0.unwrap_or(point1))
        {
            self.clean = 0;
            if c.small_radius {
                out.line_start();
                out.point(t0[0], t0[1], 0);
                out.point(t1[0], t1[1], 0);
                out.line_end();
            } else {
                out.point(t1[0], t1[1], 0);
                out.line_end();
                out.line_start();
                out.point(t0[0], t0[1], 3);
            }
        }
        if v && self.point0.is_none_or(|p0| !point_equal(&p0, &point1)) {
            out.point(point1[0], point1[1], 0);
        }
        self.point0 = Some(point1);
        self.v0 = v;
        self.c0 = code;
    }
}

/// 过 a、b 的大圆与裁剪小圆的交线参数（d3 circle `intersect` 的公共部分）。
fn intersect_line(c: &Circle, a: P2, b: P2) -> Option<(V3, V3, f64, f64, f64)> {
    let pa = cartesian(a[0], a[1]);
    let pb = cartesian(b[0], b[1]);
    let n1 = [1.0, 0.0, 0.0];
    let n2 = cross(pa, pb);
    let n2n2 = dot(n2, n2);
    let n1n2 = n2[0];
    let determinant = n2n2 - n1n2 * n1n2;
    if determinant == 0.0 {
        return None;
    }
    let c1 = c.cr * n2n2 / determinant;
    let c2 = -c.cr * n1n2 / determinant;
    let n1xn2 = cross(n1, n2);
    let a_ = add(scale(n1, c1), scale(n2, c2));
    let u = n1xn2;
    let w = dot(a_, u);
    let uu = dot(u, u);
    let t2 = w * w - uu * (dot(a_, a_) - 1.0);
    if t2 < 0.0 {
        return None;
    }
    Some((a_, u, w, uu, t2.sqrt()))
}

fn intersect(c: &Circle, a: P2, b: P2) -> Option<P2> {
    let pa = cartesian(a[0], a[1]);
    let pb = cartesian(b[0], b[1]);
    let n2 = cross(pa, pb);
    if dot(n2, n2) - n2[0] * n2[0] == 0.0 {
        // 两个极点：返回 a。
        return Some(a);
    }
    let (a_, u, w, uu, t) = intersect_line(c, a, b)?;
    Some(spherical(add(scale(u, (-w - t) / uu), a_)))
}

fn intersect2(c: &Circle, a: P2, b: P2) -> Option<(P2, P2)> {
    let (a_, u, w, uu, t) = intersect_line(c, a, b)?;
    let q = spherical(add(scale(u, (-w - t) / uu), a_));
    let (mut lambda0, mut lambda1) = (a[0], b[0]);
    let (mut phi0, mut phi1) = (a[1], b[1]);
    if lambda1 < lambda0 {
        std::mem::swap(&mut lambda0, &mut lambda1);
    }
    let delta = lambda1 - lambda0;
    let polar = (delta - PI).abs() < EPSILON;
    let meridian = polar || delta < EPSILON;
    if !polar && phi1 < phi0 {
        std::mem::swap(&mut phi0, &mut phi1);
    }
    let between = if meridian {
        if polar {
            (phi0 + phi1 > 0.0)
                ^ (q[1]
                    < if (q[0] - lambda0).abs() < EPSILON {
                        phi0
                    } else {
                        phi1
                    })
        } else {
            phi0 <= q[1] && q[1] <= phi1
        }
    } else {
        (delta > PI) ^ (lambda0 <= q[0] && q[0] <= lambda1)
    };
    if between {
        let q1 = spherical(add(scale(u, (-w + t) / uu), a_));
        Some((q, q1))
    } else {
        None
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Point,
    Line,
    Ring,
}

/// 投影前的球面裁剪流（d3 `clip`）。输入为旋转后的弧度坐标。
pub struct Clip<'a> {
    kind: ClipKind,
    sink: &'a mut dyn Stream,
    line: LineClip,
    ring_line: LineClip,
    ring_buffer: ClipBuffer,
    mode: Mode,
    in_polygon: bool,
    polygon_started: bool,
    polygon: Vec<Vec<P2>>,
    segments: Vec<Vec<P3>>,
    ring: Vec<P2>,
}

impl<'a> Clip<'a> {
    /// 创建。
    pub fn new(kind: ClipKind, sink: &'a mut dyn Stream) -> Clip<'a> {
        Clip {
            kind,
            sink,
            line: kind.line(),
            ring_line: kind.line(),
            ring_buffer: ClipBuffer::default(),
            mode: Mode::Point,
            in_polygon: false,
            polygon_started: false,
            polygon: Vec::new(),
            segments: Vec::new(),
            ring: Vec::new(),
        }
    }

    fn ensure_polygon(&mut self) {
        if !self.polygon_started {
            self.sink.polygon_start();
            self.polygon_started = true;
        }
    }

    fn point_ring(&mut self, lambda: f64, phi: f64) {
        self.ring.push([lambda, phi]);
        self.ring_line.point(&mut self.ring_buffer, lambda, phi);
    }

    fn ring_end(&mut self) {
        let Some(&first) = self.ring.first() else {
            self.ring_line.line_end(&mut self.ring_buffer);
            self.ring_buffer.result();
            return;
        };
        self.point_ring(first[0], first[1]);
        self.ring_line.line_end(&mut self.ring_buffer);
        let clean = self.ring_line.clean();
        let mut ring_segments = self.ring_buffer.result();
        let mut ring = std::mem::take(&mut self.ring);
        ring.pop();
        self.polygon.push(ring);
        if ring_segments.is_empty() {
            return;
        }
        // 没有交点。
        if clean & 1 != 0 {
            let segment = &ring_segments[0];
            if segment.len() > 1 {
                let m = segment.len() - 1;
                self.ensure_polygon();
                self.sink.line_start();
                for p in &ring_segments[0][..m] {
                    self.sink.point(p[0], p[1], 0);
                }
                self.sink.line_end();
            }
            return;
        }
        // 连接首尾两段。
        if ring_segments.len() > 1 && clean & 2 != 0 {
            let mut last = ring_segments.pop().unwrap_or_default();
            let first = ring_segments.remove(0);
            last.extend(first);
            ring_segments.push(last);
        }
        self.segments
            .extend(ring_segments.into_iter().filter(|s| s.len() > 1));
    }
}

impl Stream for Clip<'_> {
    fn point(&mut self, x: f64, y: f64, _m: u8) {
        match self.mode {
            Mode::Point => {
                if self.kind.visible(x, y) {
                    self.sink.point(x, y, 0);
                }
            }
            Mode::Line => self.line.point(self.sink, x, y),
            Mode::Ring => self.point_ring(x, y),
        }
    }

    fn line_start(&mut self) {
        if self.in_polygon {
            self.ring_line.line_start(&mut self.ring_buffer);
            self.ring.clear();
            self.mode = Mode::Ring;
        } else {
            self.mode = Mode::Line;
            self.line.line_start(self.sink);
        }
    }

    fn line_end(&mut self) {
        if self.in_polygon {
            self.ring_end();
        } else {
            self.mode = Mode::Point;
            self.line.line_end(self.sink);
        }
    }

    fn polygon_start(&mut self) {
        self.in_polygon = true;
        self.segments.clear();
        self.polygon.clear();
    }

    fn polygon_end(&mut self) {
        self.in_polygon = false;
        self.mode = Mode::Point;
        let segments = std::mem::take(&mut self.segments);
        let start_inside = polygon_contains(&self.polygon, self.kind.start());
        let kind = self.kind;
        if !segments.is_empty() {
            self.ensure_polygon();
            rejoin(
                segments,
                &compare_intersection,
                start_inside,
                &|from, to, dir, s| kind.interpolate(from, to, dir, s),
                self.sink,
            );
        } else if start_inside {
            self.ensure_polygon();
            self.sink.line_start();
            kind.interpolate(None, None, 1, self.sink);
            self.sink.line_end();
        }
        if self.polygon_started {
            self.sink.polygon_end();
            self.polygon_started = false;
        }
        self.polygon.clear();
    }

    fn sphere(&mut self) {
        self.sink.polygon_start();
        self.sink.line_start();
        self.kind.interpolate(None, None, 1, self.sink);
        self.sink.line_end();
        self.sink.polygon_end();
    }
}
