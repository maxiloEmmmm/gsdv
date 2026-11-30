//! 图片占位（image）、连接器（connector）、路径（path）、自定义图形（shape）。
//!
//! 移植自 AntV G2 v5（MIT）`src/mark/{image,connector,path,shape}.ts` 与 `src/shape/connector`。
//!
//! 终端做法：
//! - image：`data:` URI 由库解码，远程 URL、本地文件由宿主提供（[`crate::Chart::provide_image`]）。
//!   有像素的图片按半块逐像素画进字符格（每个子像素取它覆盖的图片区域的平均色），同时记录图片放置，
//!   终端支持 kitty / iTerm2 / Sixel 时适配器在同一位置画原图。还没有图片时画占位：
//!   大图是带边框的框，小图是浅色阴影块（`░`），中间显示 `▣` 和图片文件名（放不下只显示 `▣`）；
//!   尺寸不足 3×2 格时只画一个 `▣`。
//! - path：`d` 必须是 SVG 路径字符串。G2 的路径坐标是画布像素，终端不知道像素尺寸，所以把全部
//!   路径的并集按等比缩放适配到绘图区。`d` 是函数（例如 venn 变换的输出）时无法计算，跳过该行。
//! - shape：`style.render` 是 G 图形树或注册的自定义图形（见 [`crate::shape`]）；无法执行的 JS 函数什么都不画。

use super::special::{length, part, ratio};
use super::svgpath;
use super::*;
use crate::canvas::Resolution;

/// 去掉无法执行的 JS 函数编码（导出的 spec 里是 `{__unsupported_fn: ...}`）。
fn strip_unsupported(encode: &Opt) -> Opt {
    let mut out = Opt::obj();
    if let Some(o) = encode.as_obj() {
        for (k, v) in o.iter() {
            if v.get("__unsupported_fn").is_null() {
                out.obj_mut().set(k, v.clone());
            }
        }
    }
    out
}

/// 图片地址 → 占位框里显示的短名字。
pub fn image_label(src: &str) -> String {
    let s = src.trim();
    if s.is_empty() {
        return "image".into();
    }
    if s.starts_with("data:") {
        return "data".into();
    }
    let path = s.split(['?', '#']).next().unwrap_or(s);
    let base = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path);
    let stem = base.rsplit_once('.').map_or(base, |(a, _)| a);
    if stem.is_empty() || stem.contains(':') {
        "image".into()
    } else {
        stem.to_string()
    }
}

/// 把图片像素画进 `(left, top, w, h)`（格）：每个子像素取它覆盖的图片区域的平均色（缩小不丢细节），
/// 透明度与下层混合。
fn draw_pixels(
    image: &Arc<crate::image::LoadedImage>,
    el: &Element,
    ctx: &mut DrawCtx<'_>,
    (left, top, w, h): (i32, i32, i32, i32),
) {
    let (sx, sy) = ctx.canvas.sub();
    let (pw, ph) = (1.0 / f64::from(sx), 1.0 / f64::from(sy));
    let (l, t, wf, hf) = (f64::from(left), f64::from(top), f64::from(w), f64::from(h));
    let img = image.clone();
    let tint = ctx.tint;
    let shade: crate::canvas::ShadeFn = Arc::new(move |fx, fy| {
        let u0 = (fx - pw / 2.0 - l) / wf;
        let v0 = (fy - ph / 2.0 - t) / hf;
        let (c, a) = img.sample_area(u0, v0, u0 + pw / wf, v0 + ph / hf)?;
        Some((tint.apply(c), a, false))
    });
    let base =
        crate::canvas::Paint::opaque(ctx.fill, ctx.priority, el.id).with_opacity(ctx.opacity);
    ctx.canvas.set_shader(base, shade, false);
    ctx.canvas.fill_rect(l, t, l + wf, t + hf);
}

/// 图片（G2 image）：有图片数据时画像素并记录放置，否则画占位框。
pub struct Image;

impl Mark for Image {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x"),
                ChannelDesc::new("y"),
                ChannelDesc::new("src").scale(Kind::Identity),
                ChannelDesc::new("size"),
            ],
            pre: vec![],
            post: vec![],
            default_shape: "image",
            tooltip: TooltipMode::TwoD,
            label_position: "top",
        }
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        if part(mark).is_some() {
            return Vec::new();
        }
        let mut m = mark.clone();
        let mut encode = strip_unsupported(mark.get("encode"));
        // 占位框里显示文件名：src 复用为 text 通道。
        if encode.get("text").is_null() && !encode.get("src").is_null() {
            let src = encode.get("src").clone();
            encode.obj_mut().set("text", src);
        }
        let o = m.obj_mut();
        o.set("_part", Opt::from("image"));
        o.set("encode", encode);
        vec![m]
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let xs = ctx.v("x");
        let ys = ctx.v("y");
        let (bwx, bwy) = (ctx.bandwidth("x") / 2.0, ctx.bandwidth("y") / 2.0);
        // 没有位置通道时用 style.x / style.y（绘图区百分比，G2 MaybeVisualPosition）。
        let screen = (xs.is_none() || ys.is_none()).then(|| {
            let c = ctx.coord;
            let sx = c.x + ratio(ctx.style("x")).unwrap_or(0.5) * c.width;
            let sy = c.y + ratio(ctx.style("y")).unwrap_or(0.5) * c.height;
            c.invert((sx, sy))
        });
        for &i in &ctx.state.index {
            let r = i as usize;
            let x = xs.map_or_else(|| screen.map_or(0.5, |s| s.0), |v| v[r] + bwx);
            let y = ys.map_or_else(|| screen.map_or(0.5, |s| s.1), |v| v[r] + bwy);
            if x.is_nan() || y.is_nan() {
                continue;
            }
            out.push(Geom {
                index: i,
                points: vec![(x, y)],
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        // 图片按半块画：上下两个像素各一种颜色，任何终端都能显示。
        Resolution::HalfBlock
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let Some(&p) = el.norm.first() else { return };
        let (cx, cy) = ctx.coord.map(p);
        if !cx.is_finite() || !cy.is_finite() {
            return;
        }
        let style = ctx.opts.get("style").clone();
        let has_size = !ctx.opts.at("encode.size").is_null()
            || !style.get("size").is_null()
            || !style.get("r").is_null();
        let size = if has_size { el.size } else { 32.0 };
        let (pw, ph) = (ctx.coord.width, ctx.coord.height);
        let w = length(style.get("width"), pw, 8.0).unwrap_or(size / 8.0);
        let h = length(style.get("height"), ph, 16.0).unwrap_or(size / 16.0);
        let (w, h) = (w.round().max(1.0) as i32, h.round().max(1.0) as i32);
        let left = (cx - f64::from(w) / 2.0).round() as i32;
        let top = (cy - f64::from(h) / 2.0).round() as i32;
        let src = el
            .text
            .clone()
            .or_else(|| style.get("src").str().map(str::to_string))
            .unwrap_or_default();
        if let Some(image) = ctx.images.and_then(|s| s.get(&src)) {
            if image.rgba.is_some() {
                draw_pixels(&image, el, ctx, (left, top, w, h));
            }
            ctx.placements.push(crate::image::ImagePlacement {
                x: left,
                y: top,
                cols: w as u16,
                rows: h as u16,
                image: image.clone(),
                element: el.id,
            });
            if image.rgba.is_some() {
                return;
            }
        }
        if w < 3 || h < 2 {
            ctx.glyph(cx.floor() as i32, cy.floor() as i32, '▣', el);
            return;
        }
        let dim = Style {
            fg: Some(ctx.color),
            bg: None,
            attrs: ctx.attrs | crate::raster::attr::DIM,
        };
        let right = left + w - 1;
        let bottom = top + h - 1;
        // 大图画边框；小图（常常互相重叠）用浅色阴影块，重叠时自然连成一片，不会出现残缺的边框。
        let framed = w >= 12 && h >= 5;
        if framed {
            for x in left + 1..right {
                ctx.glyph(x, top, '─', el);
                ctx.glyph(x, bottom, '─', el);
            }
            for y in top + 1..bottom {
                ctx.glyph(left, y, '│', el);
                ctx.glyph(right, y, '│', el);
            }
            ctx.glyph(left, top, '┌', el);
            ctx.glyph(right, top, '┐', el);
            ctx.glyph(left, bottom, '└', el);
            ctx.glyph(right, bottom, '┘', el);
            // 清空框内，叠在一起的图片只显示最上面那张的名字。
            for y in top + 1..bottom {
                for x in left + 1..right {
                    ctx.glyphs.push((x, y, ' ', dim, el.id));
                }
            }
        } else {
            for y in top..=bottom {
                for x in left..=right {
                    ctx.glyphs.push((x, y, '░', dim, el.id));
                }
            }
        }
        let inner = if framed { w - 2 } else { w };
        // 文件名放得下才显示，否则只画 ▣。
        let full = format!("▣ {}", image_label(&src));
        let label = if unicode_width::UnicodeWidthStr::width(full.as_str()) as i32 <= inner {
            full
        } else {
            "▣".to_string()
        };
        let lw = unicode_width::UnicodeWidthStr::width(label.as_str()) as i32;
        let x0 = if framed { left + 1 } else { left };
        let style = Style {
            fg: Some(ctx.color),
            bg: None,
            attrs: ctx.attrs,
        };
        ctx.text(x0 + (inner - lw) / 2, top + (h - 1) / 2, &label, style, el);
    }
}

/// 连接器（G2 connector）：从 (x, y) 到 (x1, y1) 的折线括号，默认带箭头。
pub struct Connector;

impl Mark for Connector {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").required(),
                ChannelDesc::new("y").required(),
            ],
            pre: vec![],
            post: vec![],
            default_shape: "connector",
            tooltip: TooltipMode::None,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        let x1s = ctx.v("x1").unwrap_or(xs);
        let y1s = ctx.v("y1").unwrap_or(ys);
        let (bwx, bwy) = (ctx.bandwidth("x") / 2.0, ctx.bandwidth("y") / 2.0);
        for &i in &ctx.state.index {
            let r = i as usize;
            let p = [(xs[r] + bwx, ys[r] + bwy), (x1s[r] + bwx, y1s[r] + bwy)];
            if p.iter().any(|q| q.0.is_nan() || q.1.is_nan()) {
                continue;
            }
            out.push(Geom {
                index: i,
                points: p.to_vec(),
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        if el.norm.len() < 2 {
            return;
        }
        let style = ctx.opts.get("style").clone();
        let px = |k: &str, d: f64| style.get(k).num().unwrap_or(d);
        let offset_x = px("offsetX", 0.0);
        let offset_y = px("offsetY", 0.0);
        let (sox, tox) = (px("sourceOffsetX", offset_x), px("targetOffsetX", offset_x));
        let (soy, toy) = (px("sourceOffsetY", offset_y), px("targetOffsetY", offset_y));
        let length1 = px("connectLength1", 12.0);
        let a = ctx.coord.map(el.norm[0]);
        let b = ctx.coord.map(el.norm[1]);
        // px → 格：横向 8px 一格，纵向 16px 一行（与 G2 的 getPoints 同构）。
        let points = if ctx.kind.transposed {
            let x0 = a.0 + soy / 8.0;
            let x1 = b.0 + toy / 8.0;
            // 折线拐点不要跑出绘图区（G2 靠画布留白，终端里绘图区外常常就是边缘）。
            let c = ctx.coord;
            let x = (x0 + length1 / 8.0).clamp(c.x, c.x + c.width);
            let (y0, y1) = (a.1 + sox / 16.0, b.1 + tox / 16.0);
            vec![(x0, y0), (x, y0), (x, y1), (x1, y1)]
        } else {
            let y0 = a.1 - soy / 16.0;
            let y1 = b.1 - toy / 16.0;
            let c = ctx.coord;
            let y = (y0 - length1 / 16.0).clamp(c.y, c.y + c.height);
            let (x0, x1) = (a.0 - sox / 8.0, b.0 - tox / 8.0);
            vec![(x0, y0), (x0, y), (x1, y), (x1, y1)]
        };
        ctx.paint(el);
        ctx.canvas.polyline(&points);
        if !style.get("endMarker").is_false() {
            let (from, to) = (points[2], points[3]);
            let glyph = arrow_glyph(from, to, ctx.coord.aspect);
            ctx.glyph(to.0.floor() as i32, to.1.floor() as i32, glyph, el);
        }
    }
}

fn arrow_glyph(from: (f64, f64), to: (f64, f64), aspect: f64) -> char {
    let angle = ((to.1 - from.1) / aspect).atan2(to.0 - from.0);
    match ((angle.to_degrees() + 360.0 + 22.5) % 360.0 / 45.0) as u32 {
        0 => '→',
        1 => '↘',
        2 => '↓',
        3 => '↙',
        4 => '←',
        5 => '↖',
        6 => '↑',
        _ => '↗',
    }
}

/// mark 数据上 venn 变换的 `padding`（px，没有时 0；prepare 抄在 `_vennPadding`）。
/// 例：`data: {transform: [{type: 'venn', padding: 10}]}` → 10。
fn venn_padding(mark: &Opt) -> f64 {
    mark.get("_vennPadding")
        .num()
        .filter(|p| p.is_finite() && *p > 0.0)
        .unwrap_or(0.0)
}

/// 路径（G2 path）：`d` 通道是 SVG 路径。
pub struct PathMark;

impl Mark for PathMark {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![ChannelDesc::new("d").scale(Kind::Identity)],
            pre: vec![],
            post: vec![],
            default_shape: "path",
            tooltip: TooltipMode::None,
            label_position: "inside",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let Some(channel) = ctx.state.channel("d") else {
            return;
        };
        let parsed: Vec<(u32, Vec<svgpath::SubPath>)> = ctx
            .state
            .index
            .iter()
            .filter_map(|&i| match channel.column.get(i as usize) {
                Value::Str(s) => Some((i, svgpath::parse(&s))),
                _ => None,
            })
            .filter(|(_, p)| !p.is_empty())
            .collect();
        let all: Vec<svgpath::SubPath> = parsed.iter().flat_map(|(_, p)| p.clone()).collect();
        let Some((bx0, by0, bx1, by1)) = svgpath::bounds(&all) else {
            return;
        };
        // 并集按等比缩放适配到绘图区（视觉空间：纵向除以宽高比）。
        let c = ctx.coord;
        // venn 变换的 `padding`（px）：G2 `scaleSolution` 先从绘图区四边各减去它再适配。
        // 终端按一格 8 px 换算（视觉空间的单位是列宽）。
        let pad = venn_padding(&ctx.state.opts) / if ctx.pixel { 1.0 } else { 8.0 };
        let (vw, vh) = (
            (c.width - 2.0 * pad).max(1e-9),
            (c.height / c.aspect - 2.0 * pad).max(1e-9),
        );
        let (bw, bh) = ((bx1 - bx0).max(1e-9), (by1 - by0).max(1e-9));
        let s = (vw / bw).min(vh / bh);
        let (ox, oy) = (pad + (vw - bw * s) / 2.0, pad + (vh - bh * s) / 2.0);
        let to_norm = |(x, y): (f64, f64)| {
            let cx = ox + (x - bx0) * s;
            let cy = (oy + (y - by0) * s) * c.aspect;
            (cx / c.width.max(1e-9), cy / c.height.max(1e-9))
        };
        for (i, paths) in parsed {
            let mut points = Vec::new();
            for (k, sp) in paths.iter().enumerate() {
                if k > 0 {
                    points.push((f64::NAN, f64::NAN));
                }
                points.extend(sp.points.iter().map(|&p| to_norm(p)));
            }
            out.push(Geom {
                index: i,
                points,
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, shape: &str) -> Resolution {
        if shape == "hollow" {
            Resolution::Braille
        } else {
            Resolution::Quadrant
        }
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        ctx.paint(el);
        // 路径坐标已经是绘图区内的位置，按直角方式映射（不经过极坐标变换）。
        let c = ctx.coord;
        let hollow = &*el.shape == "hollow";
        for sub in el.norm.split(|p| p.0.is_nan() || p.1.is_nan()) {
            let pts: Vec<(f64, f64)> = sub
                .iter()
                .map(|&(u, v)| (c.x + u * c.width, c.y + v * c.height))
                .collect();
            if hollow || pts.len() < 3 {
                let mut closed = pts.clone();
                closed.extend(pts.first());
                ctx.canvas.polyline(&closed);
            } else {
                ctx.canvas.fill_polygon(&pts);
            }
        }
    }
}

/// 自定义图形（G2 shape）：`style.render` 是 G 图形树（坐标是 px，相对 `style.x` / `style.y` 定位的挂载点，
/// px 按 G2 画布尺寸换算到绘图区，与 text mark 相同），或注册的自定义图形名字（[`crate::shape::register`]，
/// 闭包拿到挂载点与绘图区的 px 坐标）。有数据和 x / y 通道时每行画一个。
pub struct ShapeMark;

impl Mark for ShapeMark {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![ChannelDesc::new("x"), ChannelDesc::new("y")],
            pre: vec!["maybeVisualPosition"],
            post: vec![],
            default_shape: "shape",
            tooltip: TooltipMode::None,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        if super::basic::visual_geometry(ctx, out) {
            return;
        }
        let (xs, ys) = (ctx.v("x"), ctx.v("y"));
        if xs.is_none() && ys.is_none() {
            // 没有挂载点：绘图区左上角（G2 的 x / y 缺省为 0）。
            if let Some(&i) = ctx.state.index.first() {
                out.push(Geom {
                    index: i,
                    points: vec![ctx.coord.invert((ctx.coord.x, ctx.coord.y))],
                    series: Vec::new(),
                    z: Vec::new(),
                });
            }
            return;
        }
        let (bwx, bwy) = (ctx.bandwidth("x") / 2.0, ctx.bandwidth("y") / 2.0);
        for &i in &ctx.state.index {
            let r = i as usize;
            let x = xs.map_or(0.0, |v| v[r] + bwx);
            let y = ys.map_or(0.0, |v| v[r] + bwy);
            if x.is_nan() || y.is_nan() {
                continue;
            }
            out.push(Geom {
                index: i,
                points: vec![(x, y)],
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let Some(&p) = el.norm.first() else { return };
        let anchor = ctx.coord.map(p);
        if !anchor.0.is_finite() || !anchor.1.is_finite() {
            return;
        }
        let c = ctx.coord;
        let (sx, sy) = super::basic::text_px_scale(ctx.opts, c);
        let frame = crate::shape::PxFrame {
            origin: (c.x, c.y),
            scale: (sx, sy),
            aspect: c.aspect,
        };
        let mut args = ctx.shape_args("shape", el);
        let (ax, ay) = frame.unmap(anchor);
        args.x = ax;
        args.y = ay;
        args.bounds = (0.0, 0.0, c.width / sx, c.height / sy);
        args.center = (c.width / sx / 2.0, c.height / sy / 2.0);
        args.cell_px = (1.0 / sx, 1.0 / sy);
        let Some((tree, from_fn)) = crate::shape::resolve(ctx.style("render"), "", &args) else {
            return;
        };
        let m = if from_fn {
            crate::shape::Affine::default()
        } else {
            crate::shape::Affine::translate(ax, ay)
        };
        ctx.painter(el).draw(&tree, frame, m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Chart;
    use crate::state::ChartState;
    use std::time::Instant;

    fn render(spec: &str, w: u16, h: u16) -> String {
        let mut chart = Chart::from_json(spec).expect("spec");
        chart
            .render(w, h, &ChartState::default(), Instant::now())
            .to_plain()
    }

    #[test]
    fn image_label_uses_file_stem() {
        assert_eq!(image_label("https://a.com/x/logo.png?x=1"), "logo");
        assert_eq!(image_label("data:image/png;base64,AAAA"), "data");
        assert_eq!(image_label(""), "image");
        assert_eq!(image_label("https://a.com/img/A*abc/original"), "original");
    }

    #[test]
    fn image_draws_placeholder_box_and_survives_function_src() {
        let out = render(
            r#"{"type":"image","data":[{"x":1,"y":1}],"encode":{"x":"x","y":"y","src":"https://a.com/logo.png","size":64},"axis":false}"#,
            40,
            12,
        );
        assert!(out.contains('░') && out.contains("▣"), "{out}");
        let out = render(
            r#"{"type":"image","data":[{"x":1,"y":1}],"encode":{"x":"x","y":"y","src":"https://a.com/logo.png","size":128},"axis":false}"#,
            40,
            12,
        );
        assert!(
            out.contains('┌') && out.contains('┘') && out.contains("▣ logo"),
            "{out}"
        );
        let out = render(
            r#"{"type":"image","data":[{"x":1,"y":1}],"encode":{"x":"x","y":"y","src":{"__unsupported_fn":"() => 1"}},"axis":false}"#,
            40,
            12,
        );
        assert!(out.contains('▣'), "{out}");
    }

    #[test]
    fn image_without_position_uses_style_percentages() {
        let out = render(
            r#"{"type":"image","data":[{"a":1}],"style":{"x":"50%","y":"50%","width":80,"height":64,"src":"a.png"},"axis":false}"#,
            40,
            12,
        );
        assert!(out.contains("▣ a"), "{out}");
    }

    #[test]
    fn path_fits_svg_into_plot_and_shape_renders_nothing() {
        let out = render(
            r#"{"type":"path","data":[{"p":"M 0 0 L 100 0 L 100 100 L 0 100 Z"},{"p":"M 1000 1000 L 1100 1000 L 1050 1100 Z"}],"encode":{"d":"p"},"axis":false}"#,
            40,
            16,
        );
        assert!(
            out.chars().any(|c| c == '█' || ('▖'..='▟').contains(&c)),
            "{out}"
        );
        let out = render(
            r#"{"type":"view","children":[{"type":"shape","style":{"render":{"__unsupported_fn":"f"}}}]}"#,
            20,
            5,
        );
        assert!(out.trim().is_empty(), "{out}");
    }

    #[test]
    fn shape_tree_px_fill_plot_area_inside_explicit_padding() {
        // G2 messi：700×500 画布、padding 50，球场 600×400 正好铺满绘图区。
        let spec = r#"{"type":"view","width":700,"height":500,"padding":50,"children":[
            {"type":"shape","style":{"x":"0%","y":"0%","render":{"type":"rect","style":
              {"x":0,"y":0,"width":600,"height":400,"fill":"red"}}}},
            {"type":"point","data":[{"x":0,"y":0},{"x":1,"y":1}],"encode":{"x":"x","y":"y"},
             "scale":{"x":{"domain":[0,1]},"y":{"domain":[0,1]}},"style":{"opacity":0}}],
            "axis":false,"legend":false}"#;
        let mut chart = Chart::from_json(spec).expect("spec");
        let raster = chart
            .render(60, 20, &ChartState::default(), Instant::now())
            .clone();
        let plot = chart.plan().unwrap().views[0].plot;
        let right = (plot.0 + plot.2) as u16 - 1;
        let mid = (plot.1 + plot.3 / 2.0) as u16;
        let red = crate::color::Rgb(255, 0, 0);
        let c = raster.cell(right, mid);
        assert!(
            c.fg == Some(red) || c.bg == Some(red),
            "球场铺到绘图区右边 {plot:?}\n{}",
            raster.to_plain()
        );
    }

    #[test]
    fn connector_draws_bracket_with_arrow() {
        let out = render(
            r#"{"type":"connector","data":[{"a":"A","b":"C","y":10,"y1":10}],"encode":{"x":"a","x1":"b","y":"y","y1":"y1"},"scale":{"x":{"type":"band","domain":["A","B","C"]},"y":{"domain":[0,20]}},"axis":false}"#,
            40,
            12,
        );
        assert!(out.contains('↓'), "{out}");
    }
}
