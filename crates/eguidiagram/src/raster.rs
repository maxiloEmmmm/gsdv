//! CPU 软件光栅（移植自 eguichart 的 `raster`）：egui 网格的三角形 → 预乘 RGBA 浮点缓冲（gamma 空间混合，
//! 与 egui-wgpu 画到非 sRGB 帧缓冲时一致）。只给离屏 PNG 用。

use egui::{Color32, ColorImage, Pos2, Rect, pos2};

fn sample(tex: Option<&ColorImage>, uv: egui::Pos2) -> [f32; 4] {
    let Some(t) = tex else { return [1.0; 4] };
    let (tw, th) = (t.size[0] as f32, t.size[1] as f32);
    let x = uv.x * tw - 0.5;
    let y = uv.y * th - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let get = |xi: f32, yi: f32| -> [f32; 4] {
        let xi = (xi as i64).clamp(0, t.size[0] as i64 - 1) as usize;
        let yi = (yi as i64).clamp(0, t.size[1] as i64 - 1) as usize;
        let c = t.pixels[yi * t.size[0] + xi];
        [
            f32::from(c.r()) / 255.0,
            f32::from(c.g()) / 255.0,
            f32::from(c.b()) / 255.0,
            f32::from(c.a()) / 255.0,
        ]
    };
    let (a, b, c, d) = (
        get(x0, y0),
        get(x0 + 1.0, y0),
        get(x0, y0 + 1.0),
        get(x0 + 1.0, y0 + 1.0),
    );
    let mut out = [0.0; 4];
    for i in 0..4 {
        let top = a[i] + (b[i] - a[i]) * fx;
        let bot = c[i] + (d[i] - c[i]) * fx;
        out[i] = top + (bot - top) * fy;
    }
    out
}

fn color(c: Color32) -> [f32; 4] {
    [
        f32::from(c.r()) / 255.0,
        f32::from(c.g()) / 255.0,
        f32::from(c.b()) / 255.0,
        f32::from(c.a()) / 255.0,
    ]
}

pub(crate) fn raster_triangle(
    buf: &mut [[f32; 4]],
    w: usize,
    h: usize,
    clip: Rect,
    v: [&egui::epaint::Vertex; 3],
    tex: Option<&ColorImage>,
    scale: f32,
) {
    let p: [Pos2; 3] = [
        pos2(v[0].pos.x * scale, v[0].pos.y * scale),
        pos2(v[1].pos.x * scale, v[1].pos.y * scale),
        pos2(v[2].pos.x * scale, v[2].pos.y * scale),
    ];
    let area = (p[1].x - p[0].x) * (p[2].y - p[0].y) - (p[2].x - p[0].x) * (p[1].y - p[0].y);
    if area.abs() < 1e-9 || !area.is_finite() {
        return;
    }
    let minx = p
        .iter()
        .map(|q| q.x)
        .fold(f32::MAX, f32::min)
        .max(clip.min.x)
        .max(0.0)
        .floor() as i64;
    let maxx = p
        .iter()
        .map(|q| q.x)
        .fold(f32::MIN, f32::max)
        .min(clip.max.x)
        .min(w as f32)
        .ceil() as i64;
    let miny = p
        .iter()
        .map(|q| q.y)
        .fold(f32::MAX, f32::min)
        .max(clip.min.y)
        .max(0.0)
        .floor() as i64;
    let maxy = p
        .iter()
        .map(|q| q.y)
        .fold(f32::MIN, f32::max)
        .min(clip.max.y)
        .min(h as f32)
        .ceil() as i64;
    if minx >= maxx || miny >= maxy {
        return;
    }
    let cols = [color(v[0].color), color(v[1].color), color(v[2].color)];
    let textured = tex.is_some()
        && (v[0].uv != v[1].uv || v[1].uv != v[2].uv || v[0].uv != egui::epaint::WHITE_UV);
    let uniform_white = !textured;
    let inv = 1.0 / area;
    for y in miny..maxy {
        let py = y as f32 + 0.5;
        for x in minx..maxx {
            let px = x as f32 + 0.5;
            let w0 = ((p[1].x - px) * (p[2].y - py) - (p[2].x - px) * (p[1].y - py)) * inv;
            let w1 = ((p[2].x - px) * (p[0].y - py) - (p[0].x - px) * (p[2].y - py)) * inv;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-6 || w1 < -1e-6 || w2 < -1e-6 {
                continue;
            }
            if px < clip.min.x || px >= clip.max.x || py < clip.min.y || py >= clip.max.y {
                continue;
            }
            let mut c = [0.0f32; 4];
            for i in 0..4 {
                c[i] = cols[0][i] * w0 + cols[1][i] * w1 + cols[2][i] * w2;
            }
            if !uniform_white {
                let uv = pos2(
                    v[0].uv.x * w0 + v[1].uv.x * w1 + v[2].uv.x * w2,
                    v[0].uv.y * w0 + v[1].uv.y * w1 + v[2].uv.y * w2,
                );
                let t = sample(tex, uv);
                for i in 0..4 {
                    c[i] *= t[i];
                }
            }
            let d = &mut buf[y as usize * w + x as usize];
            let ia = 1.0 - c[3];
            for i in 0..4 {
                d[i] = c[i] + d[i] * ia;
            }
        }
    }
}
