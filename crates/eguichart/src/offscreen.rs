//! 离屏渲染（feature `offscreen`）：用真正的 egui 上下文跑一帧，epaint 细分成三角形，再用软件
//! 光栅器画出来（顶点色 × 字体纹理，预乘 alpha 混合，与 egui-wgpu 的着色器在非 sRGB 帧缓冲上一致），输出 PNG。
//! 画廊、快照测试与基准都走这条路，和应用里看到的是同一套几何。

use crate::chart::Chart;
use egui::epaint::{ClippedPrimitive, Primitive};
use egui::{
    Color32, ColorImage, FontData, FontDefinitions, FontFamily, Pos2, Rect, TextureId, pos2, vec2,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use termchart::state::ChartState;

/// RGBA8 图像（未预乘，sRGB）。
#[derive(Debug, Clone)]
pub struct Image {
    /// 宽。
    pub width: u32,
    /// 高。
    pub height: u32,
    /// 像素（RGBA）。
    pub rgba: Vec<u8>,
}

impl Image {
    /// 写 PNG。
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
}

/// 离屏渲染器。
pub struct Offscreen {
    /// egui 上下文。
    pub ctx: egui::Context,
    textures: HashMap<TextureId, ColorImage>,
    /// 底色（默认白色；深色主题验收时设成宿主背景）。
    pub clear: Color32,
}

impl Default for Offscreen {
    fn default() -> Self {
        Offscreen::new()
    }
}

impl Offscreen {
    /// 默认字体（egui 内置）。
    pub fn new() -> Offscreen {
        let ctx = egui::Context::default();
        // 离屏一帧就要出图：图片同步解码。
        crate::image::set_sync(&ctx, true);
        Offscreen {
            ctx,
            textures: HashMap::new(),
            clear: Color32::WHITE,
        }
    }

    /// 用系统字体（macOS：Arial + 粗体 + 冰蓝 CJK 回退），与网页 sans-serif 更接近。找不到时保持默认。
    pub fn with_system_fonts() -> Offscreen {
        let off = Offscreen::new();
        let mut defs = FontDefinitions::default();
        let try_load = |path: &str| std::fs::read(path).ok();
        let regular = [
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]
        .iter()
        .find_map(|p| try_load(p));
        let bold = [
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ]
        .iter()
        .find_map(|p| try_load(p));
        let cjk = [
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        ]
        .iter()
        .find_map(|p| try_load(p));
        let prop = defs.families.entry(FontFamily::Proportional).or_default();
        let mut front = Vec::new();
        if let Some(r) = regular {
            defs.font_data
                .insert("arial".into(), Arc::new(FontData::from_owned(r)));
            front.push("arial".to_string());
        }
        if let Some(c) = cjk {
            defs.font_data
                .insert("cjk".into(), Arc::new(FontData::from_owned(c)));
            front.push("cjk".to_string());
        }
        for (i, f) in front.iter().enumerate() {
            prop.insert(i, f.clone());
        }
        if let Some(b) = bold {
            defs.font_data
                .insert("arial-bold".into(), Arc::new(FontData::from_owned(b)));
            let mut fam = vec!["arial-bold".to_string()];
            if defs.font_data.contains_key("cjk") {
                fam.push("cjk".into());
            }
            fam.extend(
                defs.families
                    .get(&FontFamily::Proportional)
                    .cloned()
                    .unwrap_or_default(),
            );
            defs.families
                .insert(FontFamily::Name(crate::text::BOLD_FAMILY.into()), fam);
        }
        off.ctx.set_fonts(defs);
        off
    }

    /// 渲染一帧：图表（含浮层）画在 `width × height`（逻辑像素）的白底上，`scale` 为像素密度。
    pub fn render(
        &mut self,
        chart: &mut Chart,
        width: u32,
        height: u32,
        state: &ChartState,
        now: Instant,
        scale: f32,
    ) -> Image {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(width as f32, height as f32));
        let raw = egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        };
        // 第一帧让字体加载；第二帧再画（字体图集已就绪）。
        let ctx = self.ctx.clone();
        let first = ctx.run_ui(raw.clone(), |_| {});
        self.apply(&first.textures_delta);
        let mut shapes = Vec::new();
        let output = ctx.run_ui(raw, |ui| {
            let ppp = scale;
            let out = chart.frame_shapes(ui.ctx(), rect, state, now, ppp);
            for (clip, shape) in out {
                ui.painter().with_clip_rect(clip.intersect(rect)).add(shape);
            }
        });
        self.apply(&output.textures_delta);
        shapes.extend(output.shapes);
        let prims = ctx.tessellate(shapes, scale);
        self.rasterize(&prims, width, height, scale)
    }

    fn apply(&mut self, deltas: &egui::TexturesDelta) {
        for (id, list) in &deltas.set {
            for delta in list.iter() {
                let egui::ImageData::Color(img) = &delta.image;
                let img: &ColorImage = img;
                match delta.pos {
                    None => {
                        self.textures.insert(*id, img.clone());
                    }
                    Some([x, y]) => {
                        if let Some(t) = self.textures.get_mut(id) {
                            for row in 0..img.size[1] {
                                for col in 0..img.size[0] {
                                    let (tx, ty) = (x + col, y + row);
                                    if tx < t.size[0] && ty < t.size[1] {
                                        t.pixels[ty * t.size[0] + tx] =
                                            img.pixels[row * img.size[0] + col];
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn rasterize(&self, prims: &[ClippedPrimitive], width: u32, height: u32, scale: f32) -> Image {
        let (w, h) = (
            (width as f32 * scale).round() as usize,
            (height as f32 * scale).round() as usize,
        );
        // 预乘 RGBA（gamma 空间混合，与 egui-wgpu 画到非 sRGB 帧缓冲时一致），底色 `clear`（默认白）。
        let [r, g, b, _] = self.clear.to_array();
        let bg = [r, g, b].map(|c| f32::from(c) / 255.0);
        let mut buf = vec![[bg[0], bg[1], bg[2], 1.0f32]; w * h];
        for p in prims {
            let Primitive::Mesh(mesh) = &p.primitive else {
                continue;
            };
            let tex = self.textures.get(&mesh.texture_id);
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
}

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

fn raster_triangle(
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

/// 渲染 spec 到 PNG 的便捷函数（画廊用）。
pub fn render_spec(
    off: &mut Offscreen,
    chart: &mut Chart,
    width: u32,
    height: u32,
    scale: f32,
) -> Image {
    off.render(
        chart,
        width,
        height,
        &ChartState::default(),
        Instant::now(),
        scale,
    )
}
