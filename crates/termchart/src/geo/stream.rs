//! 几何流：d3-geo 的 stream 协议（`point / lineStart / lineEnd / polygonStart / polygonEnd /
//! sphere`），以及 GeoJSON 几何、遍历与路径收集。移植自 d3-geo（ISC）`src/stream.js`。

/// 经纬度点（度）。
pub type P2 = [f64; 2];

/// GeoJSON 几何（坐标为经纬度，单位度）。
#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    /// 整个球面（G2 `sphere` 数据）。
    Sphere,
    /// 点。
    Point(P2),
    /// 多点。
    MultiPoint(Vec<P2>),
    /// 折线。
    LineString(Vec<P2>),
    /// 多折线。
    MultiLineString(Vec<Vec<P2>>),
    /// 多边形（第一个环是外环）。
    Polygon(Vec<Vec<P2>>),
    /// 多多边形。
    MultiPolygon(Vec<Vec<Vec<P2>>>),
    /// 几何集合。
    Collection(Vec<Geometry>),
}

/// 流接收者。`m` 是裁剪缓冲用的端点标记（d3 的 `point[2]`），其余接收者忽略它。
pub trait Stream {
    fn point(&mut self, x: f64, y: f64, m: u8);
    fn line_start(&mut self);
    fn line_end(&mut self);
    fn polygon_start(&mut self) {}
    fn polygon_end(&mut self) {}
    fn sphere(&mut self) {}
}

fn stream_line(coords: &[P2], s: &mut dyn Stream, closed: bool) {
    let n = coords.len() - usize::from(closed && !coords.is_empty());
    s.line_start();
    for p in &coords[..n] {
        s.point(p[0], p[1], 0);
    }
    s.line_end();
}

fn stream_polygon(rings: &[Vec<P2>], s: &mut dyn Stream) {
    s.polygon_start();
    for ring in rings {
        stream_line(ring, s, true);
    }
    s.polygon_end();
}

/// 把几何送入流（d3 `geoStream`）。
pub fn walk(g: &Geometry, s: &mut dyn Stream) {
    match g {
        Geometry::Sphere => s.sphere(),
        Geometry::Point(p) => s.point(p[0], p[1], 0),
        Geometry::MultiPoint(ps) => {
            for p in ps {
                s.point(p[0], p[1], 0);
            }
        }
        Geometry::LineString(l) => stream_line(l, s, false),
        Geometry::MultiLineString(ls) => {
            for l in ls {
                stream_line(l, s, false);
            }
        }
        Geometry::Polygon(rings) => stream_polygon(rings, s),
        Geometry::MultiPolygon(polys) => {
            for p in polys {
                stream_polygon(p, s);
            }
        }
        Geometry::Collection(gs) => {
            for g in gs {
                walk(g, s);
            }
        }
    }
}

/// 投影后的一段路径（屏幕坐标）。
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// 是否闭合（多边形的环）。
    pub closed: bool,
    /// 顶点。
    pub points: Vec<P2>,
}

/// 收集投影结果（d3 `PathContext` 的数据版）。
#[derive(Debug, Default)]
pub struct PathSink {
    /// 路径段。
    pub parts: Vec<Part>,
    in_polygon: bool,
    in_line: bool,
    current: Vec<P2>,
}

impl Stream for PathSink {
    fn point(&mut self, x: f64, y: f64, _m: u8) {
        if !(x.is_finite() && y.is_finite()) {
            return;
        }
        if self.in_line {
            self.current.push([x, y]);
        } else {
            self.parts.push(Part {
                closed: false,
                points: vec![[x, y]],
            });
        }
    }

    fn line_start(&mut self) {
        self.in_line = true;
        self.current.clear();
    }

    fn line_end(&mut self) {
        self.in_line = false;
        if !self.current.is_empty() {
            self.parts.push(Part {
                closed: self.in_polygon,
                points: std::mem::take(&mut self.current),
            });
        }
    }

    fn polygon_start(&mut self) {
        self.in_polygon = true;
    }

    fn polygon_end(&mut self) {
        self.in_polygon = false;
    }
}

/// 一组路径段的包围盒：`[x0, y0, x1, y1]`，没有点时为 `None`。
pub fn bounds<'a>(parts: impl IntoIterator<Item = &'a Part>) -> Option<[f64; 4]> {
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for part in parts {
        for p in &part.points {
            b[0] = b[0].min(p[0]);
            b[1] = b[1].min(p[1]);
            b[2] = b[2].max(p[0]);
            b[3] = b[3].max(p[1]);
        }
    }
    (b[0] <= b[2]).then_some(b)
}
