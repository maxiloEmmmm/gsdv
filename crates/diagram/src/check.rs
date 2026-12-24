//! 布局结果的自检：测试与 `gallery` 用它确认"框不重叠、子图包住成员、边接在边框上"。

use crate::flowchart::{EndRef, Flowchart};
use crate::geom::{Geometry, Point, Prim, Rect, Role, ShapeKind};

const EPS: f64 = 1e-6;

/// 与图类型无关的检查：图元都在画布里；节点之间、参与者之间、便签之间、边标签与节点之间
/// 互不重叠；子图框要么嵌套要么分开，节点要么在子图框里要么在框外。
pub fn geometry_issues(geom: &Geometry) -> Vec<String> {
    let mut out = Vec::new();
    let bounds = Rect::new(0.0, 0.0, geom.width, geom.height);
    let mut nodes: Vec<(Role, Rect)> = Vec::new();
    // 没有填色的节点是透的：别的边和文字从里面透出来，不算压住。
    let mut clear: Vec<Role> = Vec::new();
    let mut clusters: Vec<(Role, Rect)> = Vec::new();
    let mut labels: Vec<(Role, Rect)> = Vec::new();
    let mut boxes: Vec<(Role, Rect)> = Vec::new();
    for p in &geom.prims {
        match p {
            Prim::Shape {
                rect,
                kind,
                role,
                paint,
            } => {
                if !bounds.contains_rect(rect) {
                    out.push(format!("{role:?} {rect:?} is outside the canvas"));
                }
                match kind {
                    ShapeKind::Node(_) if matches!(role, Role::Node(_)) => {
                        nodes.push((*role, *rect));
                        if paint.no_fill {
                            clear.push(*role);
                        }
                    }
                    ShapeKind::Cluster => clusters.push((*role, *rect)),
                    ShapeKind::Note => boxes.push((*role, *rect)),
                    _ if matches!(role, Role::Participant { .. }) => boxes.push((*role, *rect)),
                    _ => {}
                }
            }
            Prim::Text { rect, role, .. } => {
                if !bounds.contains_rect(rect) {
                    out.push(format!("text of {role:?} {rect:?} is outside the canvas"));
                }
                if matches!(role, Role::EdgeLabel(_)) {
                    labels.push((*role, *rect));
                }
            }
            Prim::Path { points, role, .. } | Prim::Polygon { points, role, .. } => {
                for pt in points {
                    if !bounds.contains(*pt) {
                        out.push(format!("{role:?} point {pt:?} is outside the canvas"));
                        break;
                    }
                }
            }
        }
    }
    // 同一个节点的连接桩落在它自己的框上，不算压住。
    for (list, parts) in [(&nodes, true), (&boxes, false)] {
        for i in 0..list.len() {
            for j in i + 1..list.len() {
                if parts && list[i].0 == list[j].0 {
                    continue;
                }
                if list[i].1.overlaps(&list[j].1) {
                    out.push(format!("{:?} overlaps {:?}", list[i].0, list[j].0));
                }
            }
        }
    }
    for (r, l) in &labels {
        for (nr, n) in &nodes {
            if l.overlaps(n) && !clear.contains(nr) {
                out.push(format!("label of {r:?} overlaps {nr:?}"));
            }
        }
    }
    for i in 0..clusters.len() {
        for j in i + 1..clusters.len() {
            let (a, b) = (&clusters[i].1, &clusters[j].1);
            if a.overlaps(b) && !a.contains_rect(b) && !b.contains_rect(a) {
                out.push(format!(
                    "{:?} partly overlaps {:?}",
                    clusters[i].0, clusters[j].0
                ));
            }
        }
        for (nr, n) in &nodes {
            let c = &clusters[i].1;
            if c.overlaps(n) && !c.contains_rect(n) {
                out.push(format!(
                    "{nr:?} straddles the border of {:?}",
                    clusters[i].0
                ));
            }
        }
    }
    out
}

/// 字符格几何的对齐检查：形状矩形是整数，折线的横线 / 竖线落在格子中心（`k + 0.5`），
/// 只有端点可以落在格子边界上（接边框）。
pub fn grid_issues(geom: &Geometry) -> Vec<String> {
    let mut out = Vec::new();
    let int = |v: f64| (v - v.round()).abs() < EPS;
    let mid = |v: f64| ((v - 0.5) - (v - 0.5).round()).abs() < EPS;
    for p in &geom.prims {
        match p {
            Prim::Shape { rect, role, .. } => {
                if ![rect.x, rect.y, rect.w, rect.h].into_iter().all(int) {
                    out.push(format!("{role:?} {rect:?} is not on whole cells"));
                }
            }
            Prim::Path { points, role, .. } => {
                for w in points.windows(2) {
                    let horizontal = (w[0].y - w[1].y).abs() < EPS;
                    let v = if horizontal { w[0].y } else { w[0].x };
                    if !mid(v) {
                        out.push(format!(
                            "{role:?} segment {:?}-{:?} is between cells",
                            w[0], w[1]
                        ));
                        break;
                    }
                }
            }
            // 文字按自己的框排；hull 轮廓只铺底色，不要求在格线上。
            Prim::Text { .. } | Prim::Polygon { .. } => {}
        }
    }
    out
}

fn on_border(r: &Rect, p: Point) -> bool {
    let inside_x = p.x >= r.x - EPS && p.x <= r.right() + EPS;
    let inside_y = p.y >= r.y - EPS && p.y <= r.bottom() + EPS;
    let on_x = (p.x - r.x).abs() < EPS || (p.x - r.right()).abs() < EPS;
    let on_y = (p.y - r.y).abs() < EPS || (p.y - r.bottom()).abs() < EPS;
    (on_x && inside_y) || (on_y && inside_x)
}

/// flowchart 专用检查：每个节点在它所属子图（及所有祖先子图）的框里；边的两端落在端点节点 /
/// 子图的边框上；折线只有横竖两种线段。
pub fn flowchart_issues(chart: &Flowchart, geom: &Geometry) -> Vec<String> {
    let mut out = geometry_issues(geom);
    let mut node_rect = vec![None; chart.nodes.len()];
    let mut cluster_rect = vec![None; chart.clusters.len()];
    for p in &geom.prims {
        if let Prim::Shape { rect, role, .. } = p {
            match role {
                Role::Node(n) => node_rect[*n] = Some(*rect),
                Role::Cluster(c) => cluster_rect[*c] = Some(*rect),
                _ => {}
            }
        }
    }
    for (n, c) in chart.node_cluster.iter().enumerate() {
        let Some(nr) = node_rect[n] else {
            out.push(format!("node `{}` is not drawn", chart.nodes[n].id));
            continue;
        };
        let mut cur = *c;
        while let Some(ci) = cur {
            match cluster_rect[ci] {
                Some(cr) if cr.contains_rect(&nr) => {}
                Some(_) => out.push(format!(
                    "node `{}` is outside subgraph `{}`",
                    chart.nodes[n].id, chart.clusters[ci].id
                )),
                None => out.push(format!("subgraph `{}` is not drawn", chart.clusters[ci].id)),
            }
            cur = chart.clusters[ci].parent;
        }
    }
    let rect_of = |e: EndRef| match e {
        EndRef::Node(n) => node_rect[n],
        EndRef::Cluster(c) => cluster_rect[c],
    };
    for p in &geom.prims {
        let Prim::Path {
            points,
            role: Role::Edge(i),
            ..
        } = p
        else {
            continue;
        };
        let e = &chart.edges[*i];
        for w in points.windows(2) {
            if (w[0].x - w[1].x).abs() > EPS && (w[0].y - w[1].y).abs() > EPS {
                out.push(format!("edge {i} has a diagonal segment"));
                break;
            }
        }
        for (end, pt) in [(e.from, points[0]), (e.to, points[points.len() - 1])] {
            if let Some(r) = rect_of(end)
                && !on_border(&r, pt)
            {
                out.push(format!(
                    "edge {i} end {pt:?} is not on the border of {end:?} {r:?}"
                ));
            }
        }
    }
    out
}
