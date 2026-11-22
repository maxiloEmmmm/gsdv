//! TopoJSON 解码：`feature`（拓扑对象 → GeoJSON 要素）与 `mesh`（共享边界的折线）。
//! 移植自 topojson-client（ISC，Copyright Mike Bostock）`src/{feature,mesh,transform}.js`。
//! G2 示例里用 `register('data.feature', …)` 注册的 `feature` 数据变换就是它。

use super::feature::{Feature, props_of};
use super::stream::{Geometry, P2};
use crate::data::Value;
use crate::opts::Opt;

/// 解码后的拓扑：弧已按 transform 反量化、反差分。
pub struct Topology<'a> {
    arcs: Vec<Vec<P2>>,
    objects: &'a Opt,
}

fn point_of(o: &Opt) -> Option<P2> {
    let a = o.arr();
    Some([a.first()?.num()?, a.get(1)?.num()?])
}

impl<'a> Topology<'a> {
    /// 解析 `{type: "Topology", arcs, objects, transform}`；不是拓扑时返回 `None`。
    pub fn parse(topo: &'a Opt) -> Option<Topology<'a>> {
        if topo.get("type").str() != Some("Topology") {
            return None;
        }
        let t = topo.get("transform");
        let scale: Vec<f64> = t.get("scale").arr().iter().filter_map(Opt::num).collect();
        let translate: Vec<f64> = t
            .get("translate")
            .arr()
            .iter()
            .filter_map(Opt::num)
            .collect();
        let quantized = scale.len() == 2 && translate.len() == 2;
        let arcs = topo
            .get("arcs")
            .arr()
            .iter()
            .map(|arc| {
                let (mut x0, mut y0) = (0.0, 0.0);
                arc.arr()
                    .iter()
                    .filter_map(point_of)
                    .map(|p| {
                        if quantized {
                            x0 += p[0];
                            y0 += p[1];
                            [x0 * scale[0] + translate[0], y0 * scale[1] + translate[1]]
                        } else {
                            p
                        }
                    })
                    .collect()
            })
            .collect();
        Some(Topology {
            arcs,
            objects: topo.get("objects"),
        })
    }

    fn transform_point(&self, p: P2, t: &Opt) -> P2 {
        // 点坐标也是量化的（不差分）。
        let scale: Vec<f64> = t.get("scale").arr().iter().filter_map(Opt::num).collect();
        let translate: Vec<f64> = t
            .get("translate")
            .arr()
            .iter()
            .filter_map(Opt::num)
            .collect();
        if scale.len() == 2 && translate.len() == 2 {
            [
                p[0] * scale[0] + translate[0],
                p[1] * scale[1] + translate[1],
            ]
        } else {
            p
        }
    }

    fn arc(&self, i: i64, points: &mut Vec<P2>) {
        points.pop();
        let index = if i < 0 { !i } else { i } as usize;
        let Some(a) = self.arcs.get(index) else {
            return;
        };
        let start = points.len();
        points.extend_from_slice(a);
        if i < 0 {
            points[start..].reverse();
        }
    }

    fn line(&self, arcs: &Opt) -> Vec<P2> {
        let mut points = Vec::new();
        for a in arcs.arr() {
            if let Some(i) = a.num() {
                self.arc(i as i64, &mut points);
            }
        }
        if points.len() < 2
            && let Some(&p) = points.first()
        {
            points.push(p);
        }
        points
    }

    fn ring(&self, arcs: &Opt) -> Vec<P2> {
        let mut points = self.line(arcs);
        while !points.is_empty() && points.len() < 4 {
            points.push(points[0]);
        }
        points
    }

    fn polygon(&self, arcs: &Opt) -> Vec<Vec<P2>> {
        arcs.arr().iter().map(|r| self.ring(r)).collect()
    }

    /// 拓扑几何对象 → GeoJSON 几何（topojson `object`）。
    fn geometry(&self, o: &Opt, transform: &Opt) -> Option<Geometry> {
        let arcs = o.get("arcs");
        Some(match o.get("type").str()? {
            "GeometryCollection" => Geometry::Collection(
                o.get("geometries")
                    .arr()
                    .iter()
                    .filter_map(|g| self.geometry(g, transform))
                    .collect(),
            ),
            "Point" => {
                Geometry::Point(self.transform_point(point_of(o.get("coordinates"))?, transform))
            }
            "MultiPoint" => Geometry::MultiPoint(
                o.get("coordinates")
                    .arr()
                    .iter()
                    .filter_map(point_of)
                    .map(|p| self.transform_point(p, transform))
                    .collect(),
            ),
            "LineString" => Geometry::LineString(self.line(arcs)),
            "MultiLineString" => {
                Geometry::MultiLineString(arcs.arr().iter().map(|l| self.line(l)).collect())
            }
            "Polygon" => Geometry::Polygon(self.polygon(arcs)),
            "MultiPolygon" => {
                Geometry::MultiPolygon(arcs.arr().iter().map(|p| self.polygon(p)).collect())
            }
            _ => return None,
        })
    }

    /// topojson `feature(topology, objects[name])`：几何集合展开成多个要素。
    pub fn features(&self, name: &str, transform: &Opt) -> Option<Vec<Feature>> {
        let o = self.objects.get(name);
        if o.is_null() {
            return None;
        }
        let one = |g: &Opt| Feature {
            id: g.get("id").to_value_raw(),
            props: props_of(g.get("properties")),
            geometry: self.geometry(g, transform),
        };
        Some(if o.get("type").str() == Some("GeometryCollection") {
            o.get("geometries").arr().iter().map(one).collect()
        } else {
            vec![one(o)]
        })
    }

    /// topojson `mesh(topology, objects[name])`：对象用到的每条弧各取一次（不做首尾拼接，
    /// 对绘制结果没有影响）。没有名字时取全部弧。
    pub fn mesh(&self, name: Option<&str>) -> Feature {
        let mut used: Vec<bool> = vec![name.is_none(); self.arcs.len()];
        fn collect(o: &Opt, used: &mut [bool]) {
            match o {
                Opt::Num(n) => {
                    let i = *n as i64;
                    let i = if i < 0 { !i } else { i } as usize;
                    if let Some(u) = used.get_mut(i) {
                        *u = true;
                    }
                }
                Opt::Arr(a) => a.iter().for_each(|x| collect(x, used)),
                _ => {}
            }
        }
        fn walk(o: &Opt, used: &mut [bool]) {
            if o.get("type").str() == Some("GeometryCollection") {
                o.get("geometries").arr().iter().for_each(|g| walk(g, used));
            } else {
                collect(o.get("arcs"), used);
            }
        }
        if let Some(n) = name {
            walk(self.objects.get(n), &mut used);
        }
        let lines = self
            .arcs
            .iter()
            .zip(&used)
            .filter(|(a, u)| **u && a.len() > 1)
            .map(|(a, _)| a.clone())
            .collect();
        Feature {
            id: Value::Null,
            props: Vec::new(),
            geometry: Some(Geometry::MultiLineString(lines)),
        }
    }
}

trait RawValue {
    fn to_value_raw(&self) -> Value;
}

impl RawValue for Opt {
    /// 与 `Opt::to_value` 相同，但字符串不尝试解析为时间（要素 id 如 "716" 保持原样）。
    fn to_value_raw(&self) -> Value {
        match self {
            Opt::Str(s) => Value::Str(s.clone()),
            other => other.to_value(),
        }
    }
}
