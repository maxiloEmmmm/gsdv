//! 布局不变量检查：测试与语料驱动都用它。

use super::{Event, Sequence};
use crate::geom::{Geometry, Prim, Rect, Role, ShapeKind};

const EPS: f64 = 1e-6;

/// 检查序列图布局的不变量，返回违反项（空表示通过）：
///
/// - 所有图元都在 `Geometry` 的宽高之内；
/// - 参与者框两两不重叠；
/// - 便签两两不重叠；
/// - 片段框包住其中每条消息的箭头；
/// - 文字块两两不重叠，也不压在便签 / 参与者框上（除了它们自己的文字）。
pub fn check_layout(seq: &Sequence, geom: &Geometry) -> Vec<String> {
    let mut errs = Vec::new();
    let bounds = Rect::new(0.0, 0.0, geom.width, geom.height);
    let inside = |r: &Rect| {
        r.x >= -EPS
            && r.y >= -EPS
            && r.right() <= geom.width + EPS
            && r.bottom() <= geom.height + EPS
    };
    for (i, p) in geom.prims.iter().enumerate() {
        match p {
            Prim::Shape { rect, .. } | Prim::Text { rect, .. } => {
                if !inside(rect) {
                    errs.push(format!(
                        "prim {i} ({:?}) at {rect:?} is outside {bounds:?}",
                        p.role()
                    ));
                }
            }
            Prim::Path { points, .. } | Prim::Polygon { points, .. } => {
                for pt in points {
                    if !bounds.contains(*pt) {
                        errs.push(format!(
                            "path {i} ({:?}) point {pt:?} is outside {bounds:?}",
                            p.role()
                        ));
                    }
                }
            }
        }
    }
    let shapes = |pred: &dyn Fn(ShapeKind, Role) -> bool| -> Vec<(Rect, Role)> {
        geom.prims
            .iter()
            .filter_map(|p| match p {
                Prim::Shape {
                    rect, kind, role, ..
                } if pred(*kind, *role) => Some((*rect, *role)),
                _ => None,
            })
            .collect()
    };
    let parts = shapes(&|_, r| matches!(r, Role::Participant { .. }));
    let notes = shapes(&|k, _| k == ShapeKind::Note);
    for list in [&parts, &notes] {
        for (a, (ra, roa)) in list.iter().enumerate() {
            for (rb, rob) in &list[a + 1..] {
                if ra.overlaps(rb) {
                    errs.push(format!("{roa:?} {ra:?} overlaps {rob:?} {rb:?}"));
                }
            }
        }
    }
    // 片段包住消息。
    let mut inside_blocks: Vec<Vec<usize>> = vec![Vec::new(); seq.messages.len()];
    let mut stack: Vec<usize> = Vec::new();
    for ev in &seq.events {
        match *ev {
            Event::BlockStart(b) => stack.push(b),
            Event::BlockEnd(b) => {
                if let Some(p) = stack.iter().rposition(|&x| x == b) {
                    stack.truncate(p);
                }
            }
            Event::Message(k) => inside_blocks[k] = stack.clone(),
            _ => {}
        }
    }
    let frags = shapes(&|k, _| matches!(k, ShapeKind::Fragment | ShapeKind::Block));
    let frag_rect = |b: usize| {
        frags
            .iter()
            .find(|(_, r)| *r == Role::Fragment(b))
            .map(|(rect, _)| *rect)
    };
    for p in &geom.prims {
        if let Prim::Path {
            points,
            role: Role::Message(k),
            ..
        } = p
        {
            for &b in inside_blocks.get(*k).into_iter().flatten() {
                match frag_rect(b) {
                    Some(fr) => {
                        if let Some(pt) = points.iter().find(|pt| !fr.contains(**pt)) {
                            errs.push(format!(
                                "message {k} point {pt:?} is outside fragment {b} {fr:?}"
                            ));
                        }
                    }
                    None => errs.push(format!("fragment {b} has no frame")),
                }
            }
        }
    }
    // 文字不互相压，也不压在别人的框上。
    let texts: Vec<(Rect, Role)> = geom
        .prims
        .iter()
        .filter_map(|p| match p {
            Prim::Text {
                rect, role, label, ..
            } if !label.is_empty() => Some((*rect, *role)),
            _ => None,
        })
        .collect();
    for (a, (ra, roa)) in texts.iter().enumerate() {
        for (rb, rob) in &texts[a + 1..] {
            if roa != rob && ra.overlaps(rb) {
                errs.push(format!("text {roa:?} {ra:?} overlaps text {rob:?} {rb:?}"));
            }
        }
        for (rb, rob) in notes.iter().chain(parts.iter()) {
            if roa != rob && ra.overlaps(rb) {
                errs.push(format!("text {roa:?} {ra:?} overlaps box {rob:?} {rb:?}"));
            }
        }
    }
    errs
}
