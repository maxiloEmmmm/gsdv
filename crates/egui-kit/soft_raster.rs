//! CPU 软件光栅（feature `soft-raster`；PNG 读写另开 `png`）：egui 细分出的三角形 → 预乘 RGBA 浮点缓冲
//! （gamma 空间混合、顶点色 × 纹理双线性采样，与 egui-wgpu 画到非 sRGB 帧缓冲时一致）→ [`Image`]。
//! eguichart 与 eguidiagram 的离屏渲染（画廊、快照测试、对照工具）和 eguichart 超大图的 CPU 光栅共用这一份。
//!
//! 示例：`apply_textures(&mut tex, &out.textures_delta)`，再
//! `rasterize(&ctx.tessellate(out.shapes, 2.0), &tex, (640.0, 480.0), 2.0, Color32::WHITE)` -> 1280×960 的图。

use egui::epaint::{ClippedPrimitive, Primitive, Vertex};
use egui::{Color32, ColorImage, Pos2, Rect, TextureId, pos2};
use std::collections::HashMap;

/// RGBA8 图像（未预乘，sRGB）。
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// 宽。
    pub width: u32,
    /// 高。
    pub height: u32,
    /// 像素（RGBA，行优先）。
    pub rgba: Vec<u8>,
}

impl Image {
    /// 纯色图。示例：`filled(2, 1, WHITE)` -> 8 个 255。
    pub fn filled(width: u32, height: u32, c: Color32) -> Image {
        let px = [c.r(), c.g(), c.b(), c.a()];
        Image {
            width,
            height,
            rgba: px.repeat((width * height) as usize),
        }
    }

    /// 像素（越界时返回白色）。示例：`filled(1, 1, BLACK).get(5, 5)` -> `[255; 4]`。
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [255; 4];
        }
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    /// 裁出 `(x, y, w, h)`（越界部分补白）。示例：`crop(-1, 0, 2, 1)` -> 左边一列白。
    pub fn crop(&self, x: i64, y: i64, w: u32, h: u32) -> Image {
        let mut out = Image::filled(w, h, Color32::WHITE);
        for yy in 0..h {
            for xx in 0..w {
                let (sx, sy) = (x + i64::from(xx), y + i64::from(yy));
                if sx >= 0 && sy >= 0 {
                    let p = self.get(sx as u32, sy as u32);
                    let i = ((yy * w + xx) * 4) as usize;
                    out.rgba[i..i + 4].copy_from_slice(&p);
                }
            }
        }
        out
    }
}

#[cfg(feature = "png")]
impl Image {
    /// 写 PNG（8 位 RGBA）。示例：`img.save_png(Path::new("out.png"))`。
    pub fn save_png(&self, path: &std::path::Path) -> std::io::Result<()> {
        let file = std::fs::File::create(path)?;
        let w = std::io::BufWriter::new(file);
        let mut enc = png::Encoder::new(w, self.width, self.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(std::io::Error::other)?;
        writer
            .write_image_data(&self.rgba)
            .map_err(std::io::Error::other)?;
        Ok(())
    }

    /// 读 PNG（8 位 RGB / RGBA / 灰度，转成 RGBA）。示例：灰度 PNG -> 每个像素 `[g, g, g, 255]`。
    pub fn load_png(path: &std::path::Path) -> std::io::Result<Image> {
        let file = std::io::BufReader::new(std::fs::File::open(path)?);
        let mut dec = png::Decoder::new(file);
        dec.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = dec.read_info().map_err(std::io::Error::other)?;
        let size = reader
            .output_buffer_size()
            .ok_or_else(|| std::io::Error::other("png too large"))?;
        let mut buf = vec![0; size];
        let info = reader.next_frame(&mut buf).map_err(std::io::Error::other)?;
        buf.truncate(info.buffer_size());
        let rgba = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::Rgb => buf
                .chunks_exact(3)
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            png::ColorType::GrayscaleAlpha => buf
                .chunks_exact(2)
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => return Err(std::io::Error::other("indexed png")),
        };
        Ok(Image {
            width: info.width,
            height: info.height,
            rgba,
        })
    }
}

/// 把一帧的纹理变化（整张替换或局部更新）应用到 CPU 端的纹理表。
///
/// 示例：字体图集第一次上传 -> 表里多一张；之后的局部更新按 `pos` 写进去。
pub fn apply_textures(textures: &mut HashMap<TextureId, ColorImage>, deltas: &egui::TexturesDelta) {
    for (id, delta) in deltas
        .set
        .iter()
        .flat_map(|(id, l)| l.iter().map(move |d| (id, d)))
    {
        let egui::ImageData::Color(img) = &delta.image;
        let img: &ColorImage = img;
        match delta.pos {
            None => {
                textures.insert(*id, img.clone());
            }
            Some([x, y]) => {
                if let Some(t) = textures.get_mut(id) {
                    for row in 0..img.height() {
                        for col in 0..img.width() {
                            let (tx, ty) = (x + col, y + row);
                            if tx < t.width() && ty < t.height() {
                                t[(tx, ty)] = img[(col, row)];
                            }
                        }
                    }
                }
            }
        }
    }
}

/// 把细分好的图元画到 `size`（逻辑像素）× `scale` 的物理像素图上，底色 `clear`（不透明）。
///
/// 示例：`rasterize(&prims, &tex, (100.0, 50.0), 2.0, WHITE)` -> 200×100 的图。
pub fn rasterize(
    prims: &[ClippedPrimitive],
    textures: &HashMap<TextureId, ColorImage>,
    size: (f32, f32),
    scale: f32,
    clear: Color32,
) -> Image {
    let (w, h) = (
        (size.0 * scale).round() as usize,
        (size.1 * scale).round() as usize,
    );
    // 预乘 RGBA（gamma 空间混合），底色不透明。
    let [r, g, b, _] = clear.to_array();
    let bg = [r, g, b].map(|c| f32::from(c) / 255.0);
    let mut buf = vec![[bg[0], bg[1], bg[2], 1.0f32]; w * h];
    for p in prims {
        let Primitive::Mesh(mesh) = &p.primitive else {
            continue;
        };
        let tex = textures.get(&mesh.texture_id);
        let clip = Rect::from_min_max(
            pos2(p.clip_rect.min.x * scale, p.clip_rect.min.y * scale),
            pos2(p.clip_rect.max.x * scale, p.clip_rect.max.y * scale),
        );
        for tri in mesh.indices.chunks_exact(3) {
            let v = [
                &mesh.vertices[tri[0] as usize],
                &mesh.vertices[tri[1] as usize],
                &mesh.vertices[tri[2] as usize],
            ];
            raster_triangle(&mut buf, w, h, clip, v, tex, scale);
        }
    }
    let mut rgba = Vec::with_capacity(w * h * 4);
    for px in buf {
        let a = px[3].clamp(0.0, 1.0);
        let un = |c: f32| {
            if a > 0.0 {
                (c / a).clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        rgba.extend_from_slice(&[
            (un(px[0]) * 255.0).round() as u8,
            (un(px[1]) * 255.0).round() as u8,
            (un(px[2]) * 255.0).round() as u8,
            (a * 255.0).round() as u8,
        ]);
    }
    Image {
        width: w as u32,
        height: h as u32,
        rgba,
    }
}

/// 纹理在 `uv` 处的双线性采样（0..=1 的 RGBA；没有纹理时白色）。示例：`sample(None, uv)` -> `[1; 4]`。
fn sample(tex: Option<&ColorImage>, uv: Pos2) -> [f32; 4] {
    let Some(t) = tex else { return [1.0; 4] };
    let (tw, th) = (t.width() as f32, t.height() as f32);
    let x = uv.x * tw - 0.5;
    let y = uv.y * th - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let get = |xi: f32, yi: f32| -> [f32; 4] {
        let xi = (xi as i64).clamp(0, t.width() as i64 - 1) as usize;
        let yi = (yi as i64).clamp(0, t.height() as i64 - 1) as usize;
        let c = t[(xi, yi)];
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

/// 预乘颜色 → 0..=1 的 RGBA。示例：`color(WHITE)` -> `[1; 4]`。
fn color(c: Color32) -> [f32; 4] {
    [
        f32::from(c.r()) / 255.0,
        f32::from(c.g()) / 255.0,
        f32::from(c.b()) / 255.0,
        f32::from(c.a()) / 255.0,
    ]
}

/// 画一个三角形（顶点是逻辑像素，× `scale` 到物理像素）到 `w × h` 的预乘缓冲上：像素中心在三角形内、
/// 在 `clip`（物理像素）内才画，顶点色重心插值 × 纹理采样，"源 over 目标"合成。
///
/// 示例：覆盖整个 2×2 缓冲的白色三角形对 -> 每个像素 `[1, 1, 1, 1]`。
pub fn raster_triangle(
    buf: &mut [[f32; 4]],
    w: usize,
    h: usize,
    clip: Rect,
    v: [&Vertex; 3],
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
    // 只用白色 UV 的几何不采样纹理（字体图集左上角的白点）。
    let textured = tex.is_some()
        && (v[0].uv != v[1].uv || v[1].uv != v[2].uv || v[0].uv != egui::epaint::WHITE_UV);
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
            if textured {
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
