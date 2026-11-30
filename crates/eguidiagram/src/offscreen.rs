//! 离屏渲染（feature `offscreen`）：用真正的 egui 上下文跑一帧，epaint 细分成三角形，再用软件光栅器
//! 画出来（顶点色 × 字体纹理，预乘 alpha 混合），输出 PNG。方法与 eguichart 的离屏渲染相同；
//! 对照工具（`examples/compare.rs`）与快照测试走这条路，和应用里看到的是同一套几何与形状。

use crate::paint::{Transform, shapes};
use crate::raster::raster_triangle;
use crate::style::Style;
use egui::epaint::{ClippedPrimitive, Primitive};
use egui::{
    Color32, ColorImage, FontData, FontDefinitions, FontFamily, FontTweak, Pos2, Rect, TextureId,
    pos2, vec2,
};
use std::collections::HashMap;
use std::sync::Arc;
use vizshape::geom::Geometry;

/// RGBA8 图像（未预乘，sRGB）。
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// 宽。
    pub width: u32,
    /// 高。
    pub height: u32,
    /// 像素（RGBA）。
    pub rgba: Vec<u8>,
}

impl Image {
    /// 纯色图。
    pub fn filled(width: u32, height: u32, c: Color32) -> Image {
        let px = [c.r(), c.g(), c.b(), c.a()];
        Image {
            width,
            height,
            rgba: px.repeat((width * height) as usize),
        }
    }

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

    /// 读 PNG（8 位 RGB / RGBA / 灰度）。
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

    /// 像素（越界时返回白色）。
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

    /// 裁出 `(x, y, w, h)`（越界部分补白）。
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

/// 离屏渲染器。
pub struct Offscreen {
    /// egui 上下文（字体已加载，可直接给 [`crate::EguiMetrics`] 测量）。
    pub ctx: egui::Context,
    textures: HashMap<TextureId, ColorImage>,
    /// 底色（默认白）。
    pub clear: Color32,
    /// 像素密度（测量与光栅共用）。
    pub scale: f32,
}

impl Default for Offscreen {
    fn default() -> Self {
        Offscreen::new()
    }
}

/// mermaid 默认字体（`"trebuchet ms", verdana, arial, sans-serif`）在本机的文件：常规、粗体。
const MERMAID_FONTS: [(&str, &str); 4] = [
    (
        "/System/Library/Fonts/Supplemental/Trebuchet MS.ttf",
        "/System/Library/Fonts/Supplemental/Trebuchet MS Bold.ttf",
    ),
    (
        "/System/Library/Fonts/Supplemental/Verdana.ttf",
        "/System/Library/Fonts/Supplemental/Verdana Bold.ttf",
    ),
    (
        "/usr/share/fonts/truetype/msttcorefonts/trebuc.ttf",
        "/usr/share/fonts/truetype/msttcorefonts/trebucbd.ttf",
    ),
    (
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    ),
];

const CJK_FONTS: [&str; 4] = [
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/System/Library/Fonts/PingFang.ttc",
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
];

/// 不做 hinting 的字体数据（离屏渲染的 mermaid / CJK 字体都用它）。
///
/// 为什么需要：egui 0.37 默认用 skrifa 的 TrueType 指令解释器做 hinting；Trebuchet MS 的 `N` 经它
/// hinting 后斜笔塌掉，16px 左右画成两条竖线（"Node" 成了 "Ilode"，各缩放都会出现，light 模式也一样；不是纹理采样问题）。
/// 参考图来自 macOS 上的 Chrome，本来就不 hint；关掉 hinting 字形与参考一致。屏幕上的 GUI 用 egui
/// 默认字体、不走这里，不受影响。
///
/// 示例：`unhinted(std::fs::read("Trebuchet MS.ttf")?)` -> `tweak.hinting == Some(false)` 的 `FontData`。
fn unhinted(bytes: Vec<u8>) -> FontData {
    FontData::from_owned(bytes).tweak(FontTweak {
        hinting: Some(false),
        ..FontTweak::default()
    })
}

/// 粗体字族名（[`Offscreen::with_mermaid_fonts`] 注册）。
pub const BOLD_FAMILY: &str = "eguidiagram-bold";

impl Offscreen {
    /// 默认字体（egui 内置），像素密度 1。
    pub fn new() -> Offscreen {
        let mut off = Offscreen {
            ctx: egui::Context::default(),
            textures: HashMap::new(),
            clear: Color32::WHITE,
            scale: 1.0,
        };
        off.warm();
        off
    }

    /// 用 mermaid 默认字体（Trebuchet MS，找不到时 Verdana / Liberation Sans）+ CJK 回退，与浏览器里的
    /// mermaid 度量接近。返回渲染器与对应的 [`Style`]（mermaid 默认主题，粗体字族已设好）。
    pub fn with_mermaid_fonts() -> (Offscreen, Style) {
        let mut off = Offscreen::new();
        let mut defs = FontDefinitions::default();
        let read = |p: &str| std::fs::read(p).ok();
        let pair = MERMAID_FONTS
            .iter()
            .find_map(|(r, b)| Some((read(r)?, read(b))));
        let cjk = CJK_FONTS.iter().find_map(|p| read(p));
        let mut front = Vec::new();
        let mut bold_front = Vec::new();
        if let Some((regular, bold)) = pair {
            defs.font_data
                .insert("mermaid".into(), Arc::new(unhinted(regular)));
            front.push("mermaid".to_string());
            if let Some(bold) = bold {
                defs.font_data
                    .insert("mermaid-bold".into(), Arc::new(unhinted(bold)));
                bold_front.push("mermaid-bold".to_string());
            }
        }
        if let Some(c) = cjk {
            defs.font_data.insert("cjk".into(), Arc::new(unhinted(c)));
            front.push("cjk".to_string());
            bold_front.push("cjk".to_string());
        }
        let prop = defs.families.entry(FontFamily::Proportional).or_default();
        for (i, f) in front.iter().enumerate() {
            prop.insert(i, f.clone());
        }
        let mut bold = bold_front;
        bold.extend(prop.iter().cloned());
        defs.families
            .insert(FontFamily::Name(BOLD_FAMILY.into()), bold);
        off.ctx.set_fonts(defs);
        off.warm();
        let style = Style {
            strong: FontFamily::Name(BOLD_FAMILY.into()),
            ..Style::mermaid()
        };
        (off, style)
    }

    /// 跑一帧空 UI（加载字体、上传字体图集）。
    fn warm(&mut self) {
        let raw = self.raw(Rect::from_min_size(Pos2::ZERO, vec2(64.0, 64.0)));
        let mut out = self.ctx.run_ui(raw, |_| {});
        self.apply(&out.textures_delta);
        out.textures_delta.clear();
    }

    fn raw(&self, rect: Rect) -> egui::RawInput {
        let mut raw = egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        };
        if let Some(vp) = raw.viewports.get_mut(&raw.viewport_id) {
            vp.native_pixels_per_point = Some(self.scale);
        }
        raw
    }

    /// 跑一帧任意界面：给定窗口尺寸（逻辑像素）、这一帧的输入事件（修饰键用 `Event::ModifiersChanged`）与时间（秒，双击判定要用），`ui` 里画什么都光栅化出来。
    /// 交互探针用：脚本化的事件序列逐帧喂给浏览组件，每帧出一张 PNG。
    ///
    /// 示例：`off.run((640.0, 480.0), vec![Event::PointerMoved(pos2(10.0, 10.0))], 0.0, |ui| { … })`
    /// -> 640×480 的图。
    pub fn run(
        &mut self,
        size: (f32, f32),
        events: Vec<egui::Event>,
        time: f64,
        ui_fn: impl FnMut(&mut egui::Ui),
    ) -> Image {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(size.0, size.1));
        let mut raw = self.raw(rect);
        raw.events = events;
        raw.time = Some(time);
        let ctx = self.ctx.clone();
        let mut out = ctx.run_ui(raw, ui_fn);
        self.apply(&out.textures_delta);
        out.textures_delta.clear();
        let prims = ctx.tessellate(std::mem::take(&mut out.shapes), self.scale);
        self.rasterize(&prims, size.0, size.1)
    }

    /// 渲染：图画在 `(geom.width + 2·pad) × (geom.height + 2·pad)`（逻辑像素）的底色上，输出物理像素
    /// （× [`Offscreen::scale`]）。
    pub fn render(&mut self, geom: &Geometry, style: &Style, pad: f32) -> Image {
        let (w, h) = (
            (geom.width as f32 + 2.0 * pad).ceil().max(1.0),
            (geom.height as f32 + 2.0 * pad).ceil().max(1.0),
        );
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
        let raw = self.raw(rect);
        let ctx = self.ctx.clone();
        let mut out = ctx.run_ui(raw, |ui| {
            let painter = ui.painter().with_clip_rect(rect);
            let tf = Transform {
                origin: pos2(pad, pad),
                scale: 1.0,
            };
            painter.extend(shapes(&painter, geom, tf, style));
        });
        self.apply(&out.textures_delta);
        out.textures_delta.clear();
        let prims = ctx.tessellate(std::mem::take(&mut out.shapes), self.scale);
        self.rasterize(&prims, w, h)
    }

    fn apply(&mut self, deltas: &egui::TexturesDelta) {
        for (id, delta) in deltas
            .set
            .iter()
            .flat_map(|(id, l)| l.iter().map(move |d| (id, d)))
        {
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

    fn rasterize(&self, prims: &[ClippedPrimitive], width: f32, height: f32) -> Image {
        let scale = self.scale;
        let (w, h) = (
            (width * scale).round() as usize,
            (height * scale).round() as usize,
        );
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
