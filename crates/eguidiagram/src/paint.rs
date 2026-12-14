//! 几何 IR → egui 形状：真实的菱形、圆柱、六边形……；边（正交折线带圆角，或按 `curve` 画平滑曲线）
//! 与箭头；子图框；序列图的生命线、激活条、便签、片段。颜色来自 [`Palette`]，`style` / `classDef` /
//! `linkStyle` 的颜色照用。只画与裁剪区相交的图元。

use crate::dash::{self, Dash};
use crate::style::{Palette, Style, mix, rgb};
use egui::{
    self, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, emath::TSTransform, epaint::Mesh,
    pos2, text::LayoutJob, vec2,
};
use std::collections::HashMap;
use std::sync::Arc;
use vizshape::geom::{self as g, Align, Curve, Geometry, LineKind, Marker, Prim, Role, ShapeKind};
use vizshape::motion::Flow;
use vizshape::text::Label;

/// 虚线怎么出：CPU 按相位切成线段，或 GPU 编译时整条线出一个折线形状并记下规格（着色器按路径长度做虚线）。
pub enum Dashes<'a> {
    /// CPU：切成线段；`time` 是循环时间（秒），流动的边按 `速度 × time` 平移相位。
    Cut {
        /// 循环时间（秒）。
        time: f32,
    },
    /// GPU 编译：每条虚线是一个开放的折线形状，`(形状下标, 规格)` 按形状顺序追加到这里。
    Mark(&'a mut Vec<(usize, Dash)>),
}

/// 生成形状的选项（[`shapes_with`]）。
pub struct Emit<'a> {
    /// 虚线的出法。
    pub dashes: Dashes<'a>,
    /// 结构稳定（GPU 过渡编译）：形状的数量与种类只取决于图元的结构，不取决于坐标——曲线采样不去重点、
    /// 箭头方向退化时照样出箭头。
    pub stable: bool,
    /// 覆盖几何里的边流动（过渡的起点几何用终点的流动编译，两边结构一致）；`None` 用几何自己的。
    pub flows: Option<&'a [(usize, Flow)]>,
}

impl Emit<'_> {
    /// CPU 的默认画法：在循环时间 `time`（秒）切虚线。示例：`Emit::cpu(0.0)` 与 [`shapes_into`] 相同。
    pub fn cpu(time: f32) -> Emit<'static> {
        Emit {
            dashes: Dashes::Cut { time },
            stable: false,
            flows: None,
        }
    }

    /// 出一条虚线：CPU 静止虚线用 egui `dashed_line`（与之前逐字节相同），流动的按相位切；GPU 编译出整条折线。
    ///
    /// 示例：`Mark` 模式、5 个点 -> 一个折线形状，`marks` 加一条 `(下标, dash)`。
    fn dashed(&mut self, out: &mut Vec<Shape>, pts: Vec<Pos2>, stroke: Stroke, d: Dash) {
        match &mut self.dashes {
            Dashes::Cut { .. } if d.speed == 0.0 => {
                out.extend(Shape::dashed_line(&pts, stroke, d.on, d.off));
            }
            Dashes::Cut { time } => dash::cut(&pts, d, d.phase(*time), stroke, out),
            Dashes::Mark(marks) => {
                if pts.len() < 2 {
                    return;
                }
                marks.push((out.len(), d));
                out.push(Shape::line(pts, stroke));
            }
        }
    }
}

/// 屏幕变换：图坐标 → 屏幕坐标。
#[derive(Debug, Clone, Copy)]
pub struct Transform {
    /// 图原点在屏幕上的位置。
    pub origin: Pos2,
    /// 缩放（1 = 1pt / 单位）。
    pub scale: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Transform {
            origin: Pos2::ZERO,
            scale: 1.0,
        }
    }
}

impl Transform {
    fn pt(&self, p: g::Point) -> Pos2 {
        pos2(
            self.origin.x + p.x as f32 * self.scale,
            self.origin.y + p.y as f32 * self.scale,
        )
    }

    fn rect(&self, r: g::Rect) -> Rect {
        Rect::from_min_size(
            self.pt(g::Point::new(r.x, r.y)),
            vec2(r.w as f32 * self.scale, r.h as f32 * self.scale),
        )
    }
}

/// 把图画到 `painter` 上。只画与 `painter` 裁剪区相交的图元。
///
/// 适用场景：Markdown 预览 / Live Panel 里的 mermaid 块。
pub fn paint(painter: &Painter, geom: &Geometry, tf: Transform, style: &Style) {
    let shapes = shapes(painter, geom, tf, style);
    painter.extend(shapes);
}

/// 生成全部 egui 形状（测试直接检查结果）。
///
/// 示例：一个节点、一条边、两个标签 -> 填充多边形、描边、曲线、箭头与两个 galley 形状。
pub fn shapes(painter: &Painter, geom: &Geometry, tf: Transform, style: &Style) -> Vec<Shape> {
    let mut out = Vec::new();
    shapes_into(painter, geom, tf, style, &mut out, &mut |_, _| {});
    out
}

/// 缩略图（G6 minimap）的形状：主视图（缩放 `main_scale`）画出的形状，与位置一起整体缩放到 `tf`。
/// 线宽、箭头、虚线与最细线宽下限都按主视图的缩放定，再乘 `tf.scale / main_scale`：缩略图是主视图的
/// 等比缩小（G6 克隆主画布的元素）。GPU 路径重放主视图档位编好的场景、按同一比例缩放，结果相同——
/// 缩略图线宽只有这一条规则。
///
/// 示例：`lineWidth 1`、主视图 `1`、缩略图 `0.08` -> 边宽 `0.08`（不是单独按 `0.08` 画时的下限 `0.6`）；
/// 主视图 `0.3`（线宽下限 `0.6`）、缩略图 `0.06` -> 边宽 `0.6 × 0.06 / 0.3 = 0.12`。
pub fn thumbnail_shapes(
    painter: &Painter,
    geom: &Geometry,
    main_scale: f32,
    tf: Transform,
    style: &Style,
) -> Vec<Shape> {
    let main = main_scale.max(f32::EPSILON);
    let zoom = TSTransform::new(tf.origin.to_vec2(), tf.scale / main);
    let src = Transform {
        origin: Pos2::ZERO,
        scale: main,
    };
    // 按主视图坐标生成：裁剪区换回主视图坐标，只用来剔除图元（画仍在 `painter` 的裁剪区里）。
    let mut gen_painter = painter.clone();
    gen_painter.set_clip_rect(zoom.inverse() * painter.clip_rect());
    let mut out = shapes(&gen_painter, geom, src, style);
    for s in &mut out {
        s.transform(zoom);
    }
    out
}

/// 同 [`shapes`]，追加到 `out`，并在每个图元开始前调用 `mark(图元下标, out.len())`、全部结束后调用
/// `mark(图元数, out.len())`：图元 `i` 的形状是 `out[起点_i..起点_(i+1)]`（裁剪掉的图元是空区间）。
/// GPU 编译（`gpu::compile`）按它把每个形状归到元素上，与 CPU 路径用同一份生成代码。
///
/// 示例：两个图元、第一个出 2 个形状 -> `mark(0, 0)`、`mark(1, 2)`、`mark(2, 2 + k)`。
pub fn shapes_into(
    painter: &Painter,
    geom: &Geometry,
    tf: Transform,
    style: &Style,
    out: &mut Vec<Shape>,
    mark: &mut dyn FnMut(usize, usize),
) {
    shapes_with(painter, geom, tf, style, &mut Emit::cpu(0.0), out, mark);
}

/// 同 [`shapes_into`]，按 `emit` 出虚线（流动的边按相位切，或 GPU 编译时记下规格）与选择结构稳定的画法。
///
/// 示例：边 0 有 `Flow { dash: [9, 5], speed: 45 }`、`Emit::cpu(1.0)` -> 边 0 的虚线比 `time 0` 平移 45 单位 × 缩放。
pub fn shapes_with(
    painter: &Painter,
    geom: &Geometry,
    tf: Transform,
    style: &Style,
    emit: &mut Emit<'_>,
    out: &mut Vec<Shape>,
    mark: &mut dyn FnMut(usize, usize),
) {
    // 边下标 → 流动（覆盖这条边的线型）。
    let mut flow_of: Vec<Option<Flow>> = Vec::new();
    for &(i, f) in emit.flows.unwrap_or(&geom.flows) {
        if flow_of.len() <= i {
            flow_of.resize(i + 1, None);
        }
        flow_of[i] = Some(f);
    }
    let palette = style.palette_for(geom);
    let pal = &palette;
    let clip = painter.clip_rect().expand(4.0);
    let cluster_fills: HashMap<usize, Color32> = geom
        .prims
        .iter()
        .filter_map(|prim| match prim {
            Prim::Shape {
                kind: ShapeKind::Cluster,
                role: Role::Cluster(c),
                paint,
                ..
            } if !paint.no_fill => Some((*c, paint.fill.map(rgb).unwrap_or(pal.cluster_fill))),
            _ => None,
        })
        .collect();
    let badges: Vec<g::Rect> = geom
        .prims
        .iter()
        .filter_map(|prim| match prim {
            Prim::Shape {
                rect,
                kind: ShapeKind::NumberBadge,
                ..
            } => Some(*rect),
            _ => None,
        })
        .collect();
    for (index, prim) in geom.prims.iter().enumerate() {
        mark(index, out.len());
        match prim {
            Prim::Shape {
                rect,
                kind,
                paint,
                role,
            } => {
                let r = tf.rect(*rect);
                if !clip.intersects(r.expand(4.0)) {
                    continue;
                }
                shape_prim(out, emit, r, *kind, paint, *role, tf.scale, pal);
            }
            Prim::Path {
                points,
                stroke,
                start,
                end,
                role,
            } => {
                if stroke.kind == LineKind::Invisible || points.len() < 2 {
                    continue;
                }
                let pts: Vec<Pos2> = points.iter().map(|p| tf.pt(*p)).collect();
                let bbox = Rect::from_points(&pts).expand(12.0 * tf.scale);
                if !clip.intersects(bbox) {
                    continue;
                }
                let curve = edge_curve(geom, *role);
                let flow = match role {
                    Role::Edge(i) => flow_of.get(*i).copied().flatten(),
                    _ => None,
                };
                path_prim(
                    out,
                    emit,
                    pts,
                    (stroke, flow),
                    (*start, *end),
                    *role,
                    (tf.scale, curve),
                    pal,
                );
            }
            Prim::Text {
                rect,
                label,
                align,
                font,
                color,
                background,
                role,
                angle,
            } => {
                let r = tf.rect(*rect);
                // 转过的标签可能伸出原来的框（最多到半条对角线）。
                let reach = if *angle != 0.0 {
                    r.width().max(r.height()) / 2.0
                } else {
                    0.0
                };
                if !clip.intersects(r.expand(8.0 + reach)) {
                    continue;
                }
                let badge = badges.contains(rect);
                let color = if badge {
                    pal.badge_text
                } else {
                    color.map(rgb).unwrap_or(pal.text)
                };
                let tab = matches!(role, Role::Fragment(_))
                    && label
                        .lines
                        .first()
                        .is_some_and(|l| l.iter().any(|s| s.bold));
                let back = if *background {
                    Some(pal.label_bg)
                } else if tab {
                    Some(pal.fragment_tab)
                } else if let Role::Cluster(c) = role {
                    // 子图标题盖住穿过它的边（边从标题下面过）。
                    Some(cluster_fills.get(c).copied().unwrap_or(pal.cluster_fill))
                } else {
                    None
                };
                text_prim(
                    out,
                    painter,
                    style,
                    TextArgs {
                        rect: r,
                        label,
                        align: *align,
                        font: *font,
                        color,
                        back,
                        scale: tf.scale,
                        angle: *angle as f32,
                    },
                );
            }
            Prim::Polygon { points, paint, .. } => {
                if points.len() < 3 {
                    continue;
                }
                let pts: Vec<Pos2> = points.iter().map(|p| tf.pt(*p)).collect();
                if !clip.intersects(Rect::from_points(&pts).expand(4.0)) {
                    continue;
                }
                polygon_prim(out, pts, paint, tf.scale);
            }
        }
    }
    mark(geom.prims.len(), out.len());
}

/// 闭合多边形（hull）：先填充（可以是凹的），再沿轮廓描边；线宽随缩放（不小于 0.6 倍）。
///
/// 示例：三个点、`fill = 浅蓝`、`stroke = 蓝` -> 一个填充多边形 + 一条闭合线。
fn polygon_prim(out: &mut Vec<Shape>, pts: Vec<Pos2>, paint: &g::Paint, scale: f32) {
    if let Some(fill) = paint.fill.filter(|_| !paint.no_fill) {
        fill_polygon(out, &pts, rgb(fill));
    }
    if let Some(stroke) = paint.stroke {
        let width = paint.stroke_width.unwrap_or(1.0) * scale.max(0.6);
        if width > 0.0 {
            out.push(Shape::closed_line(pts, Stroke::new(width, rgb(stroke))));
        }
    }
}

/// 一条边画成什么曲线：单条边的设置优先，否则用整张图的。
pub fn edge_curve(geom: &Geometry, role: Role) -> Curve {
    match role {
        Role::Edge(i) => geom
            .edge_curves
            .iter()
            .find(|(e, _)| *e == i)
            .map_or(geom.curve, |c| c.1),
        _ => geom.curve,
    }
}

fn stroke_width(paint: &g::Paint, base: f32, scale: f32) -> f32 {
    paint.stroke_width.unwrap_or(base) * scale.max(0.6)
}

#[allow(clippy::too_many_arguments)]
fn shape_prim(
    out: &mut Vec<Shape>,
    emit: &mut Emit<'_>,
    r: Rect,
    kind: ShapeKind,
    paint: &g::Paint,
    role: Role,
    scale: f32,
    pal: &Palette,
) {
    let fill_or = |default: Color32| {
        if paint.no_fill {
            Color32::TRANSPARENT
        } else {
            paint.fill.map(rgb).unwrap_or(default)
        }
    };
    let radius = |pt: f32| egui::CornerRadius::same((pt * scale).round().clamp(0.0, 255.0) as u8);
    match kind {
        ShapeKind::Node(shape) => {
            let actor = matches!(role, Role::Participant { .. });
            let (base_fill, base_stroke) = if actor {
                (pal.actor_fill, pal.actor_stroke)
            } else {
                (pal.node_fill, pal.node_stroke)
            };
            let fill = fill_or(base_fill);
            let stroke = Stroke::new(
                stroke_width(paint, 1.2, scale),
                paint.stroke.map(rgb).unwrap_or(base_stroke),
            );
            let rect = to_grect(r);
            let outline = vizshape::outline::node_outline(shape, rect);
            draw_outline(out, emit, &outline, fill, stroke, paint.dashed);
        }
        ShapeKind::Cluster => {
            out.push(Shape::rect_filled(
                r,
                radius(6.0),
                fill_or(pal.cluster_fill),
            ));
            let stroke = Stroke::new(
                stroke_width(paint, 1.0, scale),
                paint.stroke.map(rgb).unwrap_or(pal.cluster_stroke),
            );
            if paint.dashed {
                dashed_closed(out, emit, &rect_points(r), stroke, scale);
            } else {
                out.push(Shape::rect_stroke(
                    r,
                    radius(6.0),
                    stroke,
                    egui::StrokeKind::Inside,
                ));
            }
        }
        ShapeKind::Note => {
            out.push(Shape::rect_filled(r, radius(2.0), fill_or(pal.note_fill)));
            out.push(Shape::rect_stroke(
                r,
                radius(2.0),
                Stroke::new(
                    stroke_width(paint, 1.0, scale),
                    paint.stroke.map(rgb).unwrap_or(pal.note_stroke),
                ),
                egui::StrokeKind::Inside,
            ));
        }
        ShapeKind::Activation => {
            out.push(Shape::rect_filled(r, 0.0, fill_or(pal.activation_fill)));
            out.push(Shape::rect_stroke(
                r,
                0.0,
                Stroke::new(1.0 * scale.max(0.6), pal.activation_stroke),
                egui::StrokeKind::Inside,
            ));
        }
        ShapeKind::Fragment => {
            out.push(Shape::rect_stroke(
                r,
                radius(3.0),
                Stroke::new(1.0 * scale.max(0.6), pal.fragment),
                egui::StrokeKind::Inside,
            ));
        }
        ShapeKind::Group => {
            let fill = paint.fill.map(rgb).unwrap_or(pal.group_fill);
            out.push(Shape::rect_filled(r, radius(4.0), fill));
            out.push(Shape::rect_stroke(
                r,
                radius(4.0),
                Stroke::new(1.0 * scale.max(0.6), pal.cluster_stroke),
                egui::StrokeKind::Inside,
            ));
        }
        ShapeKind::Block => {
            let fill = paint
                .fill
                .map(|c| mix(pal.bg, rgb(c), 0.45))
                .unwrap_or(pal.block_fill);
            out.push(Shape::rect_filled(r, radius(2.0), fill));
        }
        ShapeKind::Junction => {
            let d = r.width().min(r.height()).max(6.0 * scale);
            out.push(Shape::circle_filled(r.center(), d / 2.0, pal.message));
        }
        ShapeKind::NumberBadge => {
            let d = r.width().max(r.height()).max(14.0 * scale);
            out.push(Shape::circle_filled(r.center(), d / 2.0, pal.badge));
        }
        ShapeKind::Actor | ShapeKind::Boundary | ShapeKind::Control | ShapeKind::Entity => {
            figure(out, r, kind, scale, pal);
        }
    }
}

fn to_grect(r: Rect) -> g::Rect {
    g::Rect::new(
        f64::from(r.min.x),
        f64::from(r.min.y),
        f64::from(r.width()),
        f64::from(r.height()),
    )
}

fn rect_points(r: Rect) -> Vec<Pos2> {
    vec![
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
}

fn gp(p: g::Point) -> Pos2 {
    pos2(p.x as f32, p.y as f32)
}

/// 画形状轮廓：后面的叠层 → 主轮廓 → 前面的多边形 → 装饰线。
fn draw_outline(
    out: &mut Vec<Shape>,
    emit: &mut Emit<'_>,
    o: &vizshape::outline::Outline,
    fill: Color32,
    stroke: Stroke,
    dashed: bool,
) {
    if o.hidden {
        for line in &o.lines {
            out.push(Shape::line(line.iter().map(|p| gp(*p)).collect(), stroke));
        }
        return;
    }
    let fill = if o.solid { stroke.color } else { fill };
    let polygon = |out: &mut Vec<Shape>, emit: &mut Emit<'_>, poly: &[g::Point], fill: Color32| {
        let pts: Vec<Pos2> = poly.iter().map(|p| gp(*p)).collect();
        fill_polygon(out, &pts, fill);
        if dashed {
            dashed_closed(out, emit, &pts, stroke, 1.0);
        } else {
            out.push(Shape::closed_line(pts, stroke));
        }
    };
    let behind = o.behind.min(o.polys.len().saturating_sub(1));
    for poly in o.polys.iter().skip(1).take(behind).rev() {
        polygon(out, emit, poly, fill);
    }
    if let Some(main) = o.polys.first() {
        polygon(out, emit, main, fill);
    }
    for poly in o.polys.iter().skip(1 + behind) {
        // 前面的多边形（终点圆的实心内圆、沙漏的下半）。
        let inner_fill = if o.front_solid { stroke.color } else { fill };
        polygon(out, emit, poly, inner_fill);
    }
    for line in &o.lines {
        out.push(Shape::line(line.iter().map(|p| gp(*p)).collect(), stroke));
    }
}

/// 闭合轮廓的虚线（回到起点）。示例：矩形四个角 -> 五个点的折线按 5 / 3 切。
fn dashed_closed(
    out: &mut Vec<Shape>,
    emit: &mut Emit<'_>,
    pts: &[Pos2],
    stroke: Stroke,
    scale: f32,
) {
    let mut closed = pts.to_vec();
    if let Some(first) = pts.first() {
        closed.push(*first);
    }
    emit.dashed(
        out,
        closed,
        stroke,
        Dash::fixed(5.0 * scale.max(0.6), 3.0 * scale.max(0.6)),
    );
}

/// 填充多边形：凸多边形交给 egui（带抗锯齿），凹多边形用耳切法三角化（边由描边盖住）。
pub fn fill_polygon(out: &mut Vec<Shape>, pts: &[Pos2], color: Color32) {
    if color == Color32::TRANSPARENT || pts.len() < 3 {
        return;
    }
    if is_convex(pts) {
        out.push(Shape::convex_polygon(pts.to_vec(), color, Stroke::NONE));
        return;
    }
    let mut mesh = Mesh::default();
    for p in pts {
        mesh.colored_vertex(*p, color);
    }
    for [a, b, c] in triangulate(pts) {
        mesh.add_triangle(a as u32, b as u32, c as u32);
    }
    out.push(Shape::mesh(mesh));
}

fn cross(o: Pos2, a: Pos2, b: Pos2) -> f32 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

fn is_convex(pts: &[Pos2]) -> bool {
    let n = pts.len();
    let mut sign = 0.0_f32;
    for i in 0..n {
        let c = cross(pts[i], pts[(i + 1) % n], pts[(i + 2) % n]);
        if c.abs() < 1e-4 {
            continue;
        }
        if sign == 0.0 {
            sign = c.signum();
        } else if c.signum() != sign {
            return false;
        }
    }
    true
}

/// 耳切法三角化简单多边形（顶点下标）。退化时剩下的部分按扇形补齐。
pub fn triangulate(pts: &[Pos2]) -> Vec<[usize; 3]> {
    let n = pts.len();
    let mut out = Vec::new();
    if n < 3 {
        return out;
    }
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    let orient = area.signum();
    let mut idx: Vec<usize> = (0..n).collect();
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for k in 0..m {
            let (ia, ib, ic) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if cross(a, b, c) * orient <= 1e-6 {
                continue;
            }
            let inside = idx.iter().any(|&j| {
                if j == ia || j == ib || j == ic {
                    return false;
                }
                let q = pts[j];
                let s1 = cross(a, b, q) * orient;
                let s2 = cross(b, c, q) * orient;
                let s3 = cross(c, a, q) * orient;
                s1 > 0.0 && s2 > 0.0 && s3 > 0.0
            });
            if inside {
                continue;
            }
            out.push([ia, ib, ic]);
            idx.remove(k);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    for k in 1..idx.len().saturating_sub(1) {
        out.push([idx[0], idx[k], idx[k + 1]]);
    }
    out
}

/// 序列图参与者的小图形：actor（小人）、boundary、control、entity。
fn figure(out: &mut Vec<Shape>, r: Rect, kind: ShapeKind, scale: f32, pal: &Palette) {
    let stroke = Stroke::new(1.3 * scale.max(0.6), pal.actor_stroke);
    let c = r.center();
    let s = r.width().min(r.height());
    match kind {
        ShapeKind::Actor => {
            let head = s * 0.16;
            let top = r.top() + s * 0.05;
            let head_c = pos2(c.x, top + head);
            out.push(Shape::circle_filled(head_c, head, pal.actor_fill));
            out.push(Shape::circle_stroke(head_c, head, stroke));
            let neck = top + 2.0 * head;
            let hip = neck + s * 0.36;
            out.push(Shape::line_segment(
                [pos2(c.x, neck), pos2(c.x, hip)],
                stroke,
            ));
            let arm_y = neck + s * 0.12;
            out.push(Shape::line_segment(
                [pos2(c.x - s * 0.26, arm_y), pos2(c.x + s * 0.26, arm_y)],
                stroke,
            ));
            let foot = (hip + s * 0.3).min(r.bottom());
            out.push(Shape::line_segment(
                [pos2(c.x, hip), pos2(c.x - s * 0.22, foot)],
                stroke,
            ));
            out.push(Shape::line_segment(
                [pos2(c.x, hip), pos2(c.x + s * 0.22, foot)],
                stroke,
            ));
        }
        _ => {
            let rad = s * 0.32;
            let cc = pos2(
                c.x + if kind == ShapeKind::Boundary {
                    s * 0.1
                } else {
                    0.0
                },
                c.y,
            );
            out.push(Shape::circle_filled(cc, rad, pal.actor_fill));
            out.push(Shape::circle_stroke(cc, rad, stroke));
            match kind {
                ShapeKind::Boundary => {
                    let x = cc.x - rad - s * 0.18;
                    out.push(Shape::line_segment(
                        [pos2(x, c.y - rad), pos2(x, c.y + rad)],
                        stroke,
                    ));
                    out.push(Shape::line_segment(
                        [pos2(x, c.y), pos2(cc.x - rad, c.y)],
                        stroke,
                    ));
                }
                ShapeKind::Control => {
                    let tip = pos2(cc.x + s * 0.06, cc.y - rad);
                    out.push(Shape::line_segment(
                        [tip, pos2(tip.x - s * 0.12, tip.y - s * 0.08)],
                        stroke,
                    ));
                    out.push(Shape::line_segment(
                        [tip, pos2(tip.x - s * 0.12, tip.y + s * 0.08)],
                        stroke,
                    ));
                }
                _ => {
                    let y = cc.y + rad + s * 0.08;
                    out.push(Shape::line_segment(
                        [pos2(cc.x - rad, y), pos2(cc.x + rad, y)],
                        stroke,
                    ));
                }
            }
        }
    }
}

/// 折线图元：线（实线 / 点线 / 流动的虚线）、按曲线采样、两端标记。`flow` 覆盖线型（边流动）。
#[allow(clippy::too_many_arguments)]
fn path_prim(
    out: &mut Vec<Shape>,
    emit: &mut Emit<'_>,
    mut pts: Vec<Pos2>,
    (stroke, flow): (&g::Stroke, Option<Flow>),
    (start, end): (Marker, Marker),
    role: Role,
    (scale, curve): (f32, Curve),
    pal: &Palette,
) {
    let base = match role {
        Role::Lifeline(_) => pal.lifeline,
        Role::Message(_) => pal.message,
        Role::Fragment(_) => pal.fragment,
        _ => pal.edge,
    };
    let color = stroke.color.map(rgb).unwrap_or(base);
    let default_width = match (stroke.kind, role) {
        (LineKind::Thick, _) => 2.6,
        (_, Role::Lifeline(_)) => 1.0,
        _ => 1.3,
    };
    let width = stroke.width.unwrap_or(default_width) * scale.max(0.6);
    let line = Stroke::new(width, color);
    let arrow = (7.0 + width * 1.2) * scale.max(0.7);
    // 箭头尖在端点上：线收短到箭头底边，免得线头从尖上冒出来。
    let mut heads = Vec::new();
    for (marker, at_end) in [(end, true), (start, false)] {
        if marker == Marker::None {
            continue;
        }
        let n = pts.len();
        let (tip, prev) = if at_end {
            (pts[n - 1], pts[n - 2])
        } else {
            (pts[0], pts[1])
        };
        let mut dir = (tip - prev).normalized();
        if !dir.is_finite() || dir == egui::Vec2::ZERO {
            if !emit.stable {
                continue;
            }
            // 结构稳定：退化的末段照样出标记（过渡里两端的形状数要一致）。
            dir = egui::Vec2::X;
        }
        let back = match marker {
            Marker::Arrow | Marker::HalfArrow { .. } => arrow * 0.85,
            Marker::Circle => arrow * 0.7,
            Marker::Diamond | Marker::Square => arrow * 0.9,
            Marker::Cross | Marker::OpenArrow | Marker::HalfStick { .. } | Marker::None => 0.0,
        };
        let seg = (tip - prev).length();
        let cut = back.min(seg * 0.9);
        let moved = tip - dir * cut;
        if at_end {
            pts[n - 1] = moved;
        } else {
            pts[0] = moved;
        }
        heads.push((marker, tip, dir));
    }
    let radius = vizshape::curve::ROUNDED_RADIUS as f32 * scale;
    let routed = match role {
        Role::Edge(_) if emit.stable => crate::curve::sample_stable(&pts, curve, radius),
        Role::Edge(_) => crate::curve::sample(&pts, curve, radius),
        _ => pts,
    };
    if let Some(f) = flow {
        // 边流动：沿路径移动的虚线（内容单位 × 缩放），覆盖原来的线型。
        let d = Dash {
            on: f.dash[0] * scale,
            off: f.dash[1] * scale,
            speed: f.speed * scale,
        };
        emit.dashed(out, routed, line, d);
    } else {
        match stroke.kind {
            LineKind::Dotted => {
                let on = if matches!(role, Role::Edge(_)) {
                    3.0
                } else {
                    4.0
                } * scale.max(0.6);
                emit.dashed(out, routed, line, Dash::fixed(on, 3.0 * scale.max(0.6)));
            }
            _ => out.push(Shape::line(routed, line)),
        }
    }
    for (marker, tip, dir) in heads {
        marker_shape(out, marker, tip, dir, arrow, line);
    }
}

fn marker_shape(
    out: &mut Vec<Shape>,
    marker: Marker,
    tip: Pos2,
    dir: egui::Vec2,
    size: f32,
    line: Stroke,
) {
    let normal = vec2(-dir.y, dir.x);
    match marker {
        Marker::Arrow => {
            let base = tip - dir * size;
            out.push(Shape::convex_polygon(
                vec![
                    tip,
                    base + normal * size * 0.42,
                    base - normal * size * 0.42,
                ],
                line.color,
                Stroke::NONE,
            ));
        }
        Marker::OpenArrow => {
            let base = tip - dir * size;
            out.push(Shape::line(
                vec![
                    base + normal * size * 0.42,
                    tip,
                    base - normal * size * 0.42,
                ],
                line,
            ));
        }
        Marker::Cross => {
            let c = tip - dir * size * 0.45;
            let k = size * 0.38;
            let a = (dir + normal) * k * std::f32::consts::FRAC_1_SQRT_2;
            let b = (dir - normal) * k * std::f32::consts::FRAC_1_SQRT_2;
            out.push(Shape::line_segment([c - a, c + a], line));
            out.push(Shape::line_segment([c - b, c + b], line));
        }
        Marker::Circle => {
            let r = size * 0.35;
            out.push(Shape::circle_filled(tip - dir * r, r, line.color));
        }
        Marker::Diamond => {
            // 尖在端点上，长 = size，宽 = 0.6 size（G6 `diamond` 箭头）。
            let mid = tip - dir * size * 0.5;
            out.push(Shape::convex_polygon(
                vec![
                    tip,
                    mid + normal * size * 0.3,
                    tip - dir * size,
                    mid - normal * size * 0.3,
                ],
                line.color,
                Stroke::NONE,
            ));
        }
        Marker::Square => {
            let (a, b) = (tip, tip - dir * size * 0.8);
            let k = normal * size * 0.4;
            out.push(Shape::convex_polygon(
                vec![a + k, b + k, b - k, a - k],
                line.color,
                Stroke::NONE,
            ));
        }
        Marker::HalfArrow { top } | Marker::HalfStick { top } => {
            // 上侧 = 屏幕上方（竖线时左侧）。
            let up = if normal.y.abs() > 1e-3 {
                normal * -normal.y.signum()
            } else {
                normal * -normal.x.signum()
            };
            let side = if top { up } else { -up };
            let base = tip - dir * size;
            let barb = base + side * size * 0.42;
            if matches!(marker, Marker::HalfArrow { .. }) {
                out.push(Shape::convex_polygon(
                    vec![tip, barb, base],
                    line.color,
                    Stroke::NONE,
                ));
            } else {
                out.push(Shape::line_segment([tip, barb], line));
            }
        }
        Marker::None => {}
    }
}

struct TextArgs<'a> {
    rect: Rect,
    label: &'a Label,
    align: Align,
    font: g::Font,
    color: Color32,
    back: Option<Color32>,
    scale: f32,
    /// 旋转角（弧度，顺时针为正）：文字与背景绕 `rect` 的中心转（[`Prim::Text`] 的 `angle`）。
    angle: f32,
}

/// 画一个文字块：逐行排在 `rect` 里（垂直居中、按对齐），有背景时先铺圆角底；`angle` 不为 0 时
/// 文字与底一起绕 `rect` 的中心转（底换成转过的四边形）。
///
/// 示例：`rect (0,0,80,16)`、`"a"`、`angle = π/2` -> 一个竖着读（自上而下）的 `a`，中心仍在 `(40,8)`。
fn text_prim(out: &mut Vec<Shape>, painter: &Painter, fonts: &Style, a: TextArgs<'_>) {
    let size = fonts.font_px(a.font.size) * a.scale;
    if size < 1.0 || a.label.lines.is_empty() {
        return;
    }
    let line_h = fonts.line_height(a.font) as f32 * a.scale;
    let galleys: Vec<Arc<egui::Galley>> = a
        .label
        .lines
        .iter()
        .map(|line| {
            let mut job = LayoutJob::default();
            for span in line {
                let bold = a.font.bold || span.bold;
                let family = if bold {
                    fonts.strong.clone()
                } else {
                    fonts.body.clone()
                };
                job.append(
                    &span.text,
                    0.0,
                    egui::TextFormat {
                        font_id: FontId::new(size, family),
                        color: a.color,
                        italics: span.italic,
                        background: if span.code {
                            a.color.gamma_multiply(0.12)
                        } else {
                            Color32::TRANSPARENT
                        },
                        ..Default::default()
                    },
                );
            }
            job.wrap.max_width = f32::INFINITY;
            painter.layout_job(job)
        })
        .collect();
    let total = line_h * galleys.len() as f32;
    let top = a.rect.center().y - total / 2.0;
    let mut placed = Vec::with_capacity(galleys.len());
    let mut bounds = Rect::NOTHING;
    for (i, galley) in galleys.into_iter().enumerate() {
        let gs = galley.size();
        let x = match a.align {
            Align::Left => a.rect.left(),
            Align::Center => a.rect.center().x - gs.x / 2.0,
            Align::Right => a.rect.right() - gs.x,
        };
        let y = top + i as f32 * line_h + (line_h - gs.y) / 2.0;
        let pos = pos2(x, y);
        bounds = bounds.union(Rect::from_min_size(pos, gs));
        placed.push((pos, galley));
    }
    if a.angle.is_finite() && a.angle != 0.0 {
        // 斜着的标签：按水平排好的位置绕框的中心转（egui 的文字绕自己的左上角转，位置先转过去）。
        let c = a.rect.center();
        let rot = egui::emath::Rot2::from_angle(a.angle);
        let turn = |p: Pos2| c + rot * (p - c);
        if let Some(back) = a.back
            && bounds.is_positive()
        {
            let b = bounds.expand2(vec2(4.0, 1.5) * a.scale);
            let corners = [
                b.left_top(),
                b.right_top(),
                b.right_bottom(),
                b.left_bottom(),
            ];
            out.push(Shape::convex_polygon(
                corners.iter().map(|&p| turn(p)).collect(),
                back,
                Stroke::NONE,
            ));
        }
        for (pos, galley) in placed {
            out.push(Shape::Text(
                egui::epaint::TextShape::new(turn(pos), galley, a.color).with_angle(a.angle),
            ));
        }
        return;
    }
    if let Some(back) = a.back
        && bounds.is_positive()
    {
        out.push(Shape::rect_filled(
            bounds.expand2(vec2(4.0, 1.5) * a.scale),
            egui::CornerRadius::same((3.0 * a.scale).round() as u8),
            back,
        ));
    }
    for (pos, galley) in placed {
        out.push(Shape::galley(pos, galley, a.color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concave_polygons_triangulate_without_escaping() {
        // `>text]` 不对称形状是凹多边形。
        let pts = vec![
            pos2(0.0, 0.0),
            pos2(100.0, 0.0),
            pos2(100.0, 40.0),
            pos2(0.0, 40.0),
            pos2(20.0, 20.0),
        ];
        assert!(!is_convex(&pts));
        let tris = triangulate(&pts);
        assert_eq!(tris.len(), 3);
        let area: f32 = tris
            .iter()
            .map(|[a, b, c]| cross(pts[*a], pts[*b], pts[*c]).abs() / 2.0)
            .sum();
        // 100×40 减去缺口三角形 20×40/2。
        assert!((area - 3600.0).abs() < 1.0, "{area}");
    }
}
