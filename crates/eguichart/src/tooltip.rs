//! tooltip 浮层、十字线、系列标记点与框选遮罩（G2 `interaction/tooltip.ts` 的默认外观：白底圆角
//! 阴影框，标题 + 每项「色点 名字 …… 值」）。

use crate::canvas::LineStyle;
use crate::interact::{self, view_at};
use crate::plan::Plan;
use crate::scene::Sink;
use crate::text::font;
use egui::{Color32, Pos2, Rect, Vec2, pos2, vec2};
use termchart::model::Element;
use termchart::opts::Opt;
use termchart::state::ChartState;
use vizcomp::tooltip as vtip;

/// tooltip 内容。
#[derive(Debug, Clone, PartialEq)]
pub struct Content {
    /// 标题与各项（vizcomp 的内容结构，终端后端用同一个；egui 的项总有色点）。
    pub body: vtip::Content<Color32>,
    /// 十字线 x（系列图元）。
    pub crosshair: Option<(Pos2, Pos2)>,
    /// 系列在该 x 处的点。
    pub markers: Vec<(Pos2, Color32)>,
}

fn is_series_kind(kind: &str) -> bool {
    matches!(kind, "line" | "area" | "trail")
}

/// 指针处的 tooltip 内容。
pub fn content(plan: &Plan, state: &ChartState) -> Option<Content> {
    let (x, y) = state.pointer?;
    let p = pos2(f32::from(x), f32::from(y));
    let vi = view_at(plan, p)?;
    let view = &plan.views[vi];
    let opts = &plan.marks.get(vi)?.first()?.1;
    if opts.get("tooltip").is_false() || opts.at("interaction.tooltip").is_false() {
        return None;
    }
    // 系列图元：按 x 找最近的点（G2 seriesTooltip），所有系列共享。
    let series: Vec<&Element> = plan
        .elements
        .iter()
        .filter(|e| e.view == vi && !e.series.is_empty())
        .filter(|e| plan.mark_of(e).is_some_and(|(_, k)| is_series_kind(k)))
        .collect();
    if !series.is_empty() && view.plot.expand(8.0).contains(p) {
        let horizontal = !view.kind.transposed;
        let along = |q: (f64, f64)| if horizontal { q.0 as f32 } else { q.1 as f32 };
        let target = if horizontal { p.x } else { p.y };
        // 所有系列点中离指针最近的 x（egui 排除不是有限值的位置；序号用不到）。
        let (_, bx) = vtip::nearest(
            series
                .iter()
                .flat_map(|e| e.points.iter().map(|q| along(*q)))
                .filter(|v| v.is_finite())
                .map(|v| (0, v)),
            target,
        )?;
        let mut body = vtip::Content::default();
        let mut markers = Vec::new();
        for e in &series {
            let Some(k) = e.points.iter().position(|q| (along(*q) - bx).abs() < 0.5) else {
                continue;
            };
            let Some(&row) = e.series.get(k) else {
                continue;
            };
            let color = crate::theme::rgba(e.color, 1.0);
            let q = e.points[k];
            if q.1.is_finite() {
                markers.push((pos2(q.0 as f32, q.1 as f32), color));
            }
            if let Some((t, v)) = plan.series_values.get(&(e.id, row)) {
                body.offer_title(|| t.clone());
                let name = e.items.first().map_or_else(String::new, |i| i.name.clone());
                body.items.push(vtip::Row {
                    name,
                    value: v.clone(),
                    color,
                });
            }
        }
        let r = view.plot;
        let (a, b) =
            vizcomp::crosshair::segment(bx, (r.min.x, r.min.y, r.max.x, r.max.y), horizontal);
        let crosshair = Some((pos2(a.0, a.1), pos2(b.0, b.1)));
        if body.items.is_empty() {
            return None;
        }
        return Some(Content {
            body,
            crosshair,
            markers,
        });
    }
    let el = interact::pick(plan, p)?;
    if el.items.is_empty() && el.title.is_empty() {
        return None;
    }
    // 没有颜色的项用图元颜色（egui 总画色点）。
    let items = el
        .items
        .iter()
        .map(|i| vtip::Row {
            name: i.name.clone(),
            value: i.value.clone(),
            color: crate::theme::rgba(i.color.unwrap_or(el.color), 1.0),
        })
        .collect();
    Some(Content {
        body: vtip::Content::new(el.title.clone(), items),
        crosshair: None,
        markers: Vec::new(),
    })
}

/// 框选交互的选项（`brushHighlight` / `brushXFilter` / …里第一个对象）。
fn brush_options(inter: &Opt) -> Opt {
    inter
        .as_obj()
        .into_iter()
        .flat_map(|o| o.iter())
        .find(|(k, v)| k.starts_with("brush") && matches!(v, Opt::Obj(_)))
        .map(|(_, v)| v.clone())
        .unwrap_or_default()
}

/// 框选遮罩（`maskFill` 默认 #777、`maskOpacity` 默认 0.3）与两端手柄（`maskHandleWRender` /
/// `maskHandleERender`：G 图形树相对边的中点，或注册的图形闭包按画布 px 调用）。
fn paint_brush_mask(canvas: &mut dyn Sink<'_>, inter: &Opt, r: Rect) {
    let o = brush_options(inter);
    let opacity = o.get("maskOpacity").num().unwrap_or(0.3) as f32;
    let fill = o
        .get("maskFill")
        .str()
        .and_then(|s| crate::style::parse_paint(s, 1.0))
        .map_or(Color32::from_rgb(0x77, 0x77, 0x77), |p| p.color())
        .gamma_multiply(opacity);
    canvas.rect(r, [0.0; 4], Some(fill), None);
    let mid = f64::from(r.center().y);
    for (edge, key) in [(r.min.x, "W"), (r.max.x, "E")] {
        let render = o.get(&format!("maskHandle{key}Render"));
        if render.is_null() {
            continue;
        }
        let color = o
            .get(&format!("maskHandle{key}Fill"))
            .str()
            .and_then(|s| crate::style::parse_paint(s, 1.0))
            .map_or(Color32::from_rgb(0x17, 0x83, 0xFF), |p| p.color());
        let [cr, cg, cb, _] = color.to_srgba_unmultiplied();
        let ex = f64::from(edge);
        let args = termchart::shape::ShapeArgs {
            part: "mask",
            x: ex,
            y: mid,
            center: (ex, mid),
            label: key.to_string(),
            color: termchart::color::Rgb(cr, cg, cb),
            bounds: (
                f64::from(r.min.x),
                f64::from(r.min.y),
                f64::from(r.width()),
                f64::from(r.height()),
            ),
            cell_px: (1.0, 1.0),
            ..Default::default()
        };
        let Some((tree, from_fn)) = termchart::shape::resolve(render, "", &args) else {
            continue;
        };
        let m = if from_fn {
            termchart::shape::Affine::default()
        } else {
            termchart::shape::Affine::translate(ex, mid)
        };
        crate::gtree::paint_tree(canvas, &tree, m, color);
    }
}

/// tooltip 的颜色（视图主题树的 `tooltip`；G2 light / dark 的 tooltip CSS）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TipStyle {
    /// 底色（已乘 opacity）。
    pub background: Color32,
    /// 标题。
    pub title: Color32,
    /// 项名。
    pub name: Color32,
    /// 值。
    pub value: Color32,
    /// 十字线。
    pub crosshair: Color32,
    /// 系列点的描边。
    pub marker_stroke: Color32,
}

/// 视图 `vi`（没有时第一个视图）的 tooltip 颜色。
pub fn tip_style(plan: &Plan, vi: Option<usize>) -> TipStyle {
    let t = vi
        .and_then(|i| plan.views.get(i))
        .or(plan.views.first())
        .map(|v| v.theme.get("tooltip").clone())
        .unwrap_or_default();
    let color = |key: &str, alpha: f32, fallback: Color32| {
        t.get(key)
            .str()
            .and_then(|s| match crate::style::parse_paint(s, alpha) {
                Some(crate::style::Paint::Solid(c)) => Some(c),
                _ => None,
            })
            .unwrap_or(fallback)
    };
    let num = |key: &str, d: f64| t.get(key).num().unwrap_or(d) as f32;
    let ink = Color32::from_rgba_unmultiplied(0x1D, 0x21, 0x29, 166);
    TipStyle {
        background: color("background", num("opacity", 1.0), Color32::WHITE),
        title: color("titleColor", 1.0, ink),
        name: color("nameColor", 1.0, ink),
        value: color(
            "valueColor",
            1.0,
            Color32::from_rgba_unmultiplied(0x1D, 0x21, 0x29, 230),
        ),
        crosshair: color(
            "crosshairsStroke",
            num("crosshairsStrokeOpacity", 0.25),
            Color32::from_rgba_unmultiplied(0x1b, 0x1e, 0x23, 64),
        ),
        marker_stroke: color("markerStroke", 1.0, Color32::WHITE),
    }
}

/// 画浮层（局部坐标 + `offset`）。
pub fn paint_overlay(plan: &Plan, state: &ChartState, canvas: &mut dyn Sink<'_>, offset: Vec2) {
    // 框选遮罩。
    if let Some((a, b)) = state.brush {
        let (a, b) = (
            pos2(f32::from(a.0), f32::from(a.1)),
            pos2(f32::from(b.0), f32::from(b.1)),
        );
        if let Some(vi) = view_at(plan, a) {
            let inter = plan.marks[vi]
                .first()
                .map(|m| m.1.get("interaction").clone())
                .unwrap_or_default();
            let r = interact::brush_rect(plan, vi, &inter, a, b).translate(offset);
            paint_brush_mask(canvas, &inter, r);
        }
    }
    let Some(c) = content(plan, state) else {
        return;
    };
    let vi = state
        .pointer
        .and_then(|(x, y)| view_at(plan, pos2(f32::from(x), f32::from(y))));
    let style = tip_style(plan, vi);
    if let Some((a, b)) = c.crosshair {
        canvas.line(
            a + offset,
            b + offset,
            &LineStyle::solid(1.0, style.crosshair),
        );
    }
    for (p, col) in &c.markers {
        canvas.circle(
            *p + offset,
            4.0,
            Some(*col),
            Some((1.5, style.marker_stroke)),
        );
    }
    let Some((x, y)) = state.pointer else { return };
    let p = pos2(f32::from(x), f32::from(y)) + offset;
    let fs = 12.0;
    let m = crate::text::Measure {
        fonts: canvas.fonts(),
        metrics: canvas.metrics(),
    };
    let line_h = 20.0f32;
    let pad = 12.0f32;
    // 先量标题再量各项：量文字会把字形放进 egui 字体图集，顺序变了图集排布就变，
    // CPU 光栅的纹理采样随之不同（像素不再逐字节一致）。
    let body = &c.body;
    let title_w =
        (!body.title.is_empty()).then(|| vizcomp::text::width(&m, &body.title, font(fs, false)));
    // 每项：8px 色点 + 8px 间距 + 项名 + 24px 间距 + 值。
    let item_ws: Vec<f32> = body
        .items
        .iter()
        .map(|row| {
            8.0 + 8.0
                + vizcomp::text::width::<f32>(&m, &row.name, font(fs, false))
                + 24.0
                + vizcomp::text::width::<f32>(&m, &row.value, font(fs, false))
        })
        .collect();
    let bounds = canvas.clip();
    let lay = vtip::layout(
        title_w,
        &item_ws,
        (p.x, p.y),
        vtip::Bounds {
            min_x: bounds.min.x,
            min_y: bounds.min.y,
            max_x: bounds.max.x,
            max_y: bounds.max.y,
        },
        &vtip::BoxStyle {
            pad_x: pad,
            pad_y: pad,
            line_h,
            title_gap: 4.0,
            max_inner: None,
        },
        vtip::Placement::Corner { offset: 10.0 },
    );
    let r = Rect::from_min_size(pos2(lay.x, lay.y), vec2(lay.w, lay.h));
    paint_shadow(canvas, r);
    canvas.rect(r, [4.0; 4], Some(style.background), None);
    let (text, muted, title) = (style.value, style.name, style.title);
    if let Some(top) = lay.title_top {
        canvas.text(
            &body.title,
            pos2(r.min.x + pad, top + line_h / 2.0),
            fs,
            title,
            vec2(0.0, 0.5),
            0.0,
            false,
        );
    }
    for (row, top) in body.items.iter().zip(&lay.row_tops) {
        let cy = top + line_h / 2.0;
        canvas.circle(pos2(r.min.x + pad + 4.0, cy), 4.0, Some(row.color), None);
        canvas.text(
            &row.name,
            pos2(r.min.x + pad + 16.0, cy),
            fs,
            muted,
            vec2(0.0, 0.5),
            0.0,
            false,
        );
        canvas.text(
            &row.value,
            pos2(r.max.x - pad, cy),
            fs,
            text,
            vec2(1.0, 0.5),
            0.0,
            false,
        );
    }
}

/// tooltip 阴影的 6 层圆角矩形（box-shadow 0 6px 12px rgba(0,0,0,.12) 的近似）：第 `i` 层（6..=1）相对
/// 框的外扩量、圆角与颜色。
///
/// 例：`shadow_layer(6)` → `(12.0, 16.0, rgba(0,0,0,3))`；`shadow_layer(1)` → `(2.0, 6.0, rgba(0,0,0,9))`。
fn shadow_layer(i: u32) -> (f32, f32, Color32) {
    let e = i as f32 * 2.0;
    let a = (5 - i.min(4)) as u8 * 2 + 1;
    (e, 4.0 + e, Color32::from_rgba_unmultiplied(0, 0, 0, a))
}

/// 阴影网格缓存的容量（不同的框尺寸）。
const SHADOW_CAP: usize = 64;

/// 细分好的阴影网格：键 (取整后框的物理像素宽、高, ppp 位模式) → (框左上角在原点的网格, 最近使用序号)。
#[derive(Default)]
struct ShadowCache {
    /// 网格表。
    meshes: std::collections::HashMap<(u32, u32, u32), (egui::Mesh, u64)>,
    /// 使用序号（LRU 用）。
    tick: u64,
}

thread_local! {
    /// UI 线程的阴影网格缓存。
    static SHADOWS: std::cell::RefCell<ShadowCache> = std::cell::RefCell::default();
}

/// 画 tooltip 框 `r` 的阴影。
///
/// 为什么缓存：6 个圆角矩形的 CPU 细分约占悬停一帧 tooltip 开销的三分之一，而框的尺寸只随文字宽度变、
/// 位置每帧都变。egui 细分矩形前先把它取整到物理像素，所以按取整后框的像素尺寸作键、在原点细分一次，
/// 之后平移整数个物理像素，与就地细分相同（外扩量 2..12 与下移 6 乘 ppp 是整数时逐顶点相同，ppp 为 1、
/// 1.5、2 都是；其余 ppp 差不到一个物理像素）。立即细分的 sink 才缓存；记录图元的 sink、整体半透明时照旧逐层画。
///
/// 例：同一尺寸的框悬停 400 帧 → 细分 1 次，之后每帧只复制、平移几百个顶点。
fn paint_shadow(canvas: &mut dyn Sink<'_>, r: Rect) {
    let Some(ppp) = canvas
        .pixels_per_point()
        .filter(|p| *p > 0.0 && canvas.alpha() >= 1.0 && crate::tip_text::enabled())
    else {
        for i in (1..=6).rev() {
            let (e, radius, color) = shadow_layer(i);
            canvas.rect(
                r.translate(vec2(0.0, 6.0)).expand(e),
                [radius; 4],
                Some(color),
                None,
            );
        }
        return;
    };
    let rr = egui::emath::GuiRounding::round_to_pixels(r, ppp);
    let key = (
        (rr.width() * ppp).round() as u32,
        (rr.height() * ppp).round() as u32,
        ppp.to_bits(),
    );
    SHADOWS.with(|c| {
        let mut c = c.borrow_mut();
        c.tick += 1;
        let tick = c.tick;
        if !c.meshes.contains_key(&key) {
            if c.meshes.len() >= SHADOW_CAP
                && let Some(old) = c
                    .meshes
                    .iter()
                    .min_by_key(|(_, (_, used))| *used)
                    .map(|(k, _)| *k)
            {
                c.meshes.remove(&old);
            }
            c.meshes.insert(key, (shadow_mesh(rr.size(), ppp), tick));
        }
        let Some((mesh, used)) = c.meshes.get_mut(&key) else {
            return;
        };
        *used = tick;
        let mut m = mesh.clone();
        m.translate(rr.min.to_vec2());
        canvas.append_mesh(&m);
    });
}

/// 在原点细分一个 `size` 大小（已取整到物理像素）的框的 6 层阴影，与 `Canvas::rect` 的细分设置相同。
///
/// 例：`shadow_mesh(vec2(120.0, 64.0), 2.0)` → 6 个圆角矩形（带 1 物理像素羽化）的网格。
fn shadow_mesh(size: Vec2, ppp: f32) -> egui::Mesh {
    let base = Rect::from_min_size(Pos2::ZERO, size);
    let mut tess = egui::epaint::Tessellator::new(
        ppp,
        egui::epaint::TessellationOptions::default(),
        [1, 1],
        Vec::new(),
    );
    let mut mesh = egui::Mesh::default();
    for i in (1..=6).rev() {
        let (e, radius, color) = shadow_layer(i);
        let s = base.translate(vec2(0.0, 6.0)).expand(e);
        // 与 `Canvas::rect` 相同的圆角取整（不超过短边一半）。
        let max = s.width().min(s.height()) / 2.0;
        let cr = radius.clamp(0.0, max).round().min(255.0) as u8;
        tess.tessellate_rect(
            &egui::epaint::RectShape::new(
                s,
                egui::CornerRadius::same(cr),
                color,
                egui::Stroke::NONE,
                egui::StrokeKind::Middle,
            ),
            &mut mesh,
        );
    }
    mesh
}
