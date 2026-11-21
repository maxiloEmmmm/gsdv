//! 投影后的矩形裁剪（albersUsa 的分区、mercator 的方形范围、`clipExtent`）。
//! 移植自 d3-geo（ISC，Copyright Mike Bostock）`src/clip/rectangle.js`、`src/clip/line.js`。

use super::clip::{ClipBuffer, P3, rejoin};
use super::math::EPSILON;
use super::stream::{P2, Stream};

const CLIP_MAX: f64 = 1e9;

/// Liang–Barsky 线段裁剪（d3 `clipLine`），成功时就地修改 a、b。
fn clip_line(a: &mut P2, b: &mut P2, r: &RectGeom) -> bool {
    let (ax, ay) = (a[0], a[1]);
    let (dx, dy) = (b[0] - ax, b[1] - ay);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    // lower：下界（x0、y0），否则上界。
    let mut edge = |r: f64, d: f64, lower: bool| -> bool {
        if d == 0.0 {
            return if lower { r <= 0.0 } else { r >= 0.0 };
        }
        let r = r / d;
        if lower ^ (d < 0.0) {
            if r > t1 {
                return false;
            }
            if r > t0 {
                t0 = r;
            }
        } else {
            if r < t0 {
                return false;
            }
            if r < t1 {
                t1 = r;
            }
        }
        true
    };
    if !edge(r.x0 - ax, dx, true)
        || !edge(r.x1 - ax, dx, false)
        || !edge(r.y0 - ay, dy, true)
        || !edge(r.y1 - ay, dy, false)
    {
        return false;
    }
    if t0 > 0.0 {
        *a = [ax + t0 * dx, ay + t0 * dy];
    }
    if t1 < 1.0 {
        *b = [ax + t1 * dx, ay + t1 * dy];
    }
    true
}

/// 裁剪矩形的几何（角点编号、沿边插值）。
#[derive(Debug, Clone, Copy)]
struct RectGeom {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl RectGeom {
    fn visible(&self, x: f64, y: f64) -> bool {
        self.x0 <= x && x <= self.x1 && self.y0 <= y && y <= self.y1
    }

    fn corner(&self, p: &P3, direction: i32) -> i32 {
        let fwd = direction > 0;
        if (p[0] - self.x0).abs() < EPSILON {
            if fwd { 0 } else { 3 }
        } else if (p[0] - self.x1).abs() < EPSILON {
            if fwd { 2 } else { 1 }
        } else if (p[1] - self.y0).abs() < EPSILON {
            if fwd { 1 } else { 0 }
        } else if fwd {
            3
        } else {
            2
        }
    }

    fn compare_point(&self, a: &P3, b: &P3) -> f64 {
        let (ca, cb) = (self.corner(a, 1), self.corner(b, 1));
        if ca != cb {
            f64::from(ca - cb)
        } else {
            match ca {
                0 => b[1] - a[1],
                1 => a[0] - b[0],
                2 => a[1] - b[1],
                _ => b[0] - a[0],
            }
        }
    }

    fn interpolate(&self, from: Option<&P3>, to: Option<&P3>, direction: i32, s: &mut dyn Stream) {
        let (mut a, mut a1) = (0, 0);
        let walk = match (from, to) {
            (Some(f), Some(t)) => {
                a = self.corner(f, direction);
                a1 = self.corner(t, direction);
                a != a1 || ((self.compare_point(f, t) < 0.0) ^ (direction > 0))
            }
            _ => true,
        };
        if walk {
            loop {
                s.point(
                    if a == 0 || a == 3 { self.x0 } else { self.x1 },
                    if a > 1 { self.y1 } else { self.y0 },
                    0,
                );
                a = (a + direction + 4) % 4;
                if a == a1 {
                    break;
                }
            }
        } else if let Some(t) = to {
            s.point(t[0], t[1], 0);
        }
    }
}

/// 投影后的矩形裁剪流，坐标为屏幕坐标。
pub struct RectClip<'a> {
    r: RectGeom,
    next: &'a mut dyn Stream,
    buffer: ClipBuffer,
    buffering: bool,
    line_mode: bool,
    segments: Option<Vec<Vec<P3>>>,
    polygon: Option<Vec<Vec<P2>>>,
    first_point: (f64, f64, bool),
    prev: (f64, f64, bool),
    first: bool,
    clean: bool,
}

impl<'a> RectClip<'a> {
    /// 裁剪到 `[x0, y0, x1, y1]`。
    pub fn new(extent: [f64; 4], next: &'a mut dyn Stream) -> RectClip<'a> {
        RectClip {
            r: RectGeom {
                x0: extent[0],
                y0: extent[1],
                x1: extent[2],
                y1: extent[3],
            },
            next,
            buffer: ClipBuffer::default(),
            buffering: false,
            line_mode: false,
            segments: None,
            polygon: None,
            first_point: (f64::NAN, f64::NAN, false),
            prev: (f64::NAN, f64::NAN, false),
            first: true,
            clean: true,
        }
    }

    fn active(&mut self) -> &mut dyn Stream {
        if self.buffering {
            &mut self.buffer
        } else {
            &mut *self.next
        }
    }

    fn polygon_inside(&self) -> i32 {
        let mut winding = 0;
        let (x0, y1) = (self.r.x0, self.r.y1);
        for ring in self.polygon.iter().flatten() {
            let Some(first) = ring.first() else { continue };
            let (mut b0, mut b1) = (first[0], first[1]);
            for p in &ring[1..] {
                let (a0, a1) = (b0, b1);
                b0 = p[0];
                b1 = p[1];
                if a1 <= y1 {
                    if b1 > y1 && (b0 - a0) * (y1 - a1) > (b1 - a1) * (x0 - a0) {
                        winding += 1;
                    }
                } else if b1 <= y1 && (b0 - a0) * (y1 - a1) < (b1 - a1) * (x0 - a0) {
                    winding -= 1;
                }
            }
        }
        winding
    }

    fn line_point(&mut self, x: f64, y: f64) {
        let (mut x, mut y) = (x, y);
        let v = self.r.visible(x, y);
        if let Some(ring) = self.polygon.as_mut().and_then(|p| p.last_mut()) {
            ring.push([x, y]);
        }
        if self.first {
            self.first_point = (x, y, v);
            self.first = false;
            if v {
                let s = self.active();
                s.line_start();
                s.point(x, y, 0);
            }
        } else {
            let (px, py, pv) = self.prev;
            if v && pv {
                self.active().point(x, y, 0);
            } else {
                let mut a = [
                    px.clamp(-CLIP_MAX, CLIP_MAX),
                    py.clamp(-CLIP_MAX, CLIP_MAX),
                ];
                x = x.clamp(-CLIP_MAX, CLIP_MAX);
                y = y.clamp(-CLIP_MAX, CLIP_MAX);
                let mut b = [x, y];
                let r = self.r;
                if clip_line(&mut a, &mut b, &r) {
                    let s = self.active();
                    if !pv {
                        s.line_start();
                        s.point(a[0], a[1], 0);
                    }
                    s.point(b[0], b[1], 0);
                    if !v {
                        s.line_end();
                    }
                    self.clean = false;
                } else if v {
                    let s = self.active();
                    s.line_start();
                    s.point(x, y, 0);
                    self.clean = false;
                }
            }
        }
        self.prev = (x, y, v);
    }
}

impl Stream for RectClip<'_> {
    fn point(&mut self, x: f64, y: f64, _m: u8) {
        if self.line_mode {
            self.line_point(x, y);
        } else if self.r.visible(x, y) {
            self.active().point(x, y, 0);
        }
    }

    fn line_start(&mut self) {
        self.line_mode = true;
        if let Some(p) = self.polygon.as_mut() {
            p.push(Vec::new());
        }
        self.first = true;
        self.prev = (f64::NAN, f64::NAN, false);
    }

    fn line_end(&mut self) {
        if self.segments.is_some() {
            let (x, y, _) = self.first_point;
            self.line_point(x, y);
            if self.first_point.2 && self.prev.2 {
                self.buffer.rejoin();
            }
            let result = self.buffer.result();
            if let Some(s) = self.segments.as_mut() {
                s.extend(result);
            }
        }
        self.line_mode = false;
        if self.prev.2 {
            self.active().line_end();
        }
    }

    fn polygon_start(&mut self) {
        self.buffering = true;
        self.segments = Some(Vec::new());
        self.polygon = Some(Vec::new());
        self.clean = true;
    }

    fn polygon_end(&mut self) {
        let start_inside = self.polygon_inside();
        let clean_inside = self.clean && start_inside != 0;
        let segments = self.segments.take().unwrap_or_default();
        let visible = !segments.is_empty();
        self.buffering = false;
        let r = self.r;
        if clean_inside || visible {
            self.next.polygon_start();
            if clean_inside {
                self.next.line_start();
                r.interpolate(None, None, 1, self.next);
                self.next.line_end();
            }
            if visible {
                rejoin(
                    segments,
                    &|a, b| r.compare_point(a, b),
                    start_inside != 0,
                    &|f, t, d, s| r.interpolate(f, t, d, s),
                    self.next,
                );
            }
            self.next.polygon_end();
        }
        self.polygon = None;
    }
}
