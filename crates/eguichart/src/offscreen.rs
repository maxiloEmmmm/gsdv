//! 离屏渲染（feature `offscreen`）：用真正的 egui 上下文跑一帧，epaint 细分成三角形，再用软件
//! 光栅器画出来（顶点色 × 字体纹理，预乘 alpha 混合，与 egui-wgpu 的着色器在非 sRGB 帧缓冲上一致），输出 PNG。
//! 画廊、快照测试与基准都走这条路，和应用里看到的是同一套几何。

use crate::chart::Chart;
use crate::raster::raster_triangle;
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
    /// 每个纹理改过几次（GPU 离屏据此重新上传）。
    versions: HashMap<TextureId, u64>,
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
            versions: HashMap::new(),
            clear: Color32::WHITE,
        }
    }

    /// 用系统字体（macOS：Arial + 粗体 + 冰蓝 CJK 回退；Linux：与 Arial 度量相同的 Liberation Sans），与网页
    /// sans-serif 更接近。找不到时保持默认。
    pub fn with_system_fonts() -> Offscreen {
        let off = Offscreen::new();
        let mut defs = FontDefinitions::default();
        let try_load = |path: &str| std::fs::read(path).ok();
        let regular = [
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/usr/share/fonts/liberation-sans-fonts/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]
        .iter()
        .find_map(|p| try_load(p));
        let bold = [
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            "/usr/share/fonts/liberation-sans-fonts/LiberationSans-Bold.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ]
        .iter()
        .find_map(|p| try_load(p));
        let cjk = [
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            "/usr/share/fonts/google-droid-sans-fonts/DroidSansFallbackFull.ttf",
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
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
        let mut first = ctx.run_ui(raw.clone(), |_| {});
        self.apply(&first.textures_delta);
        first.textures_delta.clear();
        let mut shapes = Vec::new();
        let mut output = ctx.run_ui(raw, |ui| {
            let ppp = scale;
            let out = chart.frame_shapes(ui.ctx(), rect, state, now, ppp);
            for (clip, shape) in out {
                ui.painter().with_clip_rect(clip.intersect(rect)).add(shape);
            }
        });
        self.apply(&output.textures_delta);
        output.textures_delta.clear();
        shapes.extend(output.shapes);
        let prims = ctx.tessellate(shapes, scale);
        self.rasterize(&prims, width, height, scale)
    }

    fn apply(&mut self, deltas: &egui::TexturesDelta) {
        for (id, list) in &deltas.set {
            *self.versions.entry(*id).or_default() += 1;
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

/// GPU 离屏渲染（feature `gpu`）：和应用里同一条路径——图表 `show_scene` 走 GPU 场景
/// （egui-wgpu paint 回调），文字等 egui 形状由 `egui_wgpu::Renderer` 画，画进离屏纹理后读回。
#[cfg(feature = "gpu")]
pub struct GpuOffscreen {
    /// GPU 上下文。
    pub gpu: crate::gpu::ChartGpu,
    renderer: crate::gpu::egui_wgpu::Renderer,
    /// 图表在屏幕上的左上角（逻辑像素；默认原点）。不为零时整屏更大，输出裁回图表区域——
    /// 覆盖应用里"图表不在原点"的情况（平移、层缓存贴图的位置）。
    pub origin: egui::Vec2,
    /// 先模拟一次被跳过的帧（eframe 在 `get_current_texture` 失败时：回调的 `prepare` 已经跑过，
    /// egui 的 encoder 却被丢弃不提交），再正常画。层缓存不能因此留下空纹理。
    pub skip_first_frame: bool,
    /// 同步构建预算（默认不限：每帧同步构建）。设成 0 时过期的场景不重建、继续画旧场景
    /// （测试 GPU 交互状态在重建前的画面：图例过滤、缩放）。
    pub sync_budget: std::time::Duration,
    uploaded: HashMap<TextureId, u64>,
}

#[cfg(feature = "gpu")]
impl GpuOffscreen {
    /// 用一个 `ChartGpu` 创建（headless 测试、画廊）。
    pub fn new(gpu: crate::gpu::ChartGpu) -> GpuOffscreen {
        gpu.warm_up();
        let renderer = crate::gpu::egui_wgpu::Renderer::new(
            &gpu.device,
            gpu.target_format,
            crate::gpu::egui_wgpu::RendererOptions::default(),
        );
        GpuOffscreen {
            gpu,
            renderer,
            uploaded: HashMap::new(),
            origin: egui::Vec2::ZERO,
            skip_first_frame: false,
            sync_budget: std::time::Duration::MAX,
        }
    }

    /// 渲染一帧（与 [`Offscreen::render`] 相同的输入；字体与纹理用 `off` 的上下文）。
    /// 图表设成 GPU 后端、同步构建场景。
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        off: &mut Offscreen,
        chart: &mut Chart,
        width: u32,
        height: u32,
        state: &ChartState,
        scale: f32,
    ) -> Result<Image, String> {
        chart.set_gpu(Some(self.gpu.clone()));
        chart.set_sync_budget(self.sync_budget);
        let rect = Rect::from_min_size(self.origin.to_pos2(), vec2(width as f32, height as f32));
        let (w, h) = (
            (width as f32 * scale).round() as u32,
            (height as f32 * scale).round() as u32,
        );
        let (ox, oy) = (
            (self.origin.x * scale).round() as u32,
            (self.origin.y * scale).round() as u32,
        );
        // 整屏的物理尺寸正好是 `原点 + 图表`（逻辑尺寸由物理尺寸反推，`render_ui` 里取整回同一个数）。
        let (sw, sh) = ((ox + w) as f32 / scale, (oy + h) as f32 / scale);
        let full = self.render_ui(off, sw, sh, scale, |ui| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                chart.show_scene(ui, rect.size(), state);
            });
        })?;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in oy..oy + h {
            let start = ((y * full.width + ox) * 4) as usize;
            rgba.extend_from_slice(&full.rgba[start..start + (w * 4) as usize]);
        }
        Ok(Image {
            width: w,
            height: h,
            rgba,
        })
    }

    /// 渲染一帧任意界面（整屏 `width × height` 逻辑像素，从原点起；图表要自己 `set_gpu`）。同一图表一帧
    /// 画在几处、几张图同屏的测试用。
    pub fn render_ui(
        &mut self,
        off: &mut Offscreen,
        width: f32,
        height: f32,
        scale: f32,
        mut add_contents: impl FnMut(&mut egui::Ui),
    ) -> Result<Image, String> {
        let screen_rect = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
        let mut raw = egui::RawInput {
            screen_rect: Some(screen_rect),
            ..Default::default()
        };
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(scale);
        let ctx = off.ctx.clone();
        let mut first = ctx.run_ui(raw.clone(), |_| {});
        off.apply(&first.textures_delta);
        first.textures_delta.clear();
        let (sw, sh) = (
            (width * scale).round() as u32,
            (height * scale).round() as u32,
        );
        let clear = off.clear.to_array();
        let skip = std::mem::take(&mut self.skip_first_frame);
        let mut prims = Vec::new();
        let mut screen = None;
        // 被跳过的帧是完整的一帧（自己的 egui pass、回调的 `prepare` 跑过，encoder 丢弃不提交）；之后的帧重新跑界面。
        for frame in 0..1 + usize::from(skip) {
            let mut output = ctx.run_ui(raw.clone(), |ui| add_contents(ui));
            off.apply(&output.textures_delta);
            output.textures_delta.clear();
            let ppp = output.pixels_per_point;
            prims = ctx.tessellate(std::mem::take(&mut output.shapes), ppp);
            self.upload_textures(off);
            let desc = crate::gpu::egui_wgpu::ScreenDescriptor {
                size_in_pixels: [sw, sh],
                pixels_per_point: ppp,
            };
            if skip && frame == 0 {
                let gpu = &self.gpu;
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                let cmds = self.renderer.update_buffers(
                    &gpu.device,
                    &gpu.queue,
                    &mut encoder,
                    &prims,
                    &desc,
                );
                drop((encoder, cmds));
                gpu.queue.submit([]);
            }
            screen = Some(desc);
        }
        let screen = screen.expect("one frame");
        let (gpu, renderer) = (&self.gpu, &mut self.renderer);
        let full = gpu.render_offscreen([sw, sh], clear, |encoder, view| {
            let cmds = renderer.update_buffers(&gpu.device, &gpu.queue, encoder, &prims, &screen);
            let mut pass = crate::gpu::clear_pass(encoder, view, clear).forget_lifetime();
            renderer.render(&mut pass, &prims, &screen);
            cmds
        })?;
        Ok(Image {
            width: sw,
            height: sh,
            rgba: full,
        })
    }

    /// 纹理：`off` 里有完整副本（CPU 渲染也会消费增量），版本变了就整张重新上传。
    fn upload_textures(&mut self, off: &Offscreen) {
        for (id, img) in &off.textures {
            let version = off.versions.get(id).copied().unwrap_or(0);
            if self.uploaded.get(id) != Some(&version) {
                self.uploaded.insert(*id, version);
                let delta = egui::epaint::ImageDelta::full(
                    egui::ImageData::Color(Arc::new(img.clone())),
                    egui::TextureOptions::LINEAR,
                );
                self.renderer
                    .update_texture(&self.gpu.device, &self.gpu.queue, *id, &delta);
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

fn ink(img: &Image, x: u32, y: u32) -> f32 {
    let i = ((y * img.width + x) * 4) as usize;
    let p = &img.rgba[i..i + 4];
    let a = f32::from(p[3]) / 255.0;
    let lum = (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2])) / 255.0;
    1.0 - (lum * a + (1.0 - a))
}

fn dilate(ink: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut tmp = vec![0.0f32; ink.len()];
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (x.saturating_sub(r), (x + r).min(w - 1));
            tmp[y * w + x] = ink[y * w + a..=y * w + b]
                .iter()
                .copied()
                .fold(0.0, f32::max);
        }
    }
    let mut out = vec![0.0f32; ink.len()];
    for y in 0..h {
        let (a, b) = (y.saturating_sub(r), (y + r).min(h - 1));
        for x in 0..w {
            out[y * w + x] = (a..=b).map(|yy| tmp[yy * w + x]).fold(0.0, f32::max);
        }
    }
    out
}

/// 两张同尺寸图的（严格分，容差分），口径与 `examples/compare.rs` 相同：严格分 = 逐像素灰度差 / 墨迹量；
/// 容差分 = 一边的墨迹在另一边 2px 邻域内找不到的比例。都是越小越好。尺寸不同时返回 (1, 1)。
pub fn scores(a: &Image, b: &Image) -> (f64, f64) {
    if a.width != b.width || a.height != b.height || a.width == 0 || a.height == 0 {
        return (1.0, 1.0);
    }
    let (w, h) = (a.width as usize, a.height as usize);
    let mut ia = Vec::with_capacity(w * h);
    let mut ib = Vec::with_capacity(w * h);
    for y in 0..a.height {
        for x in 0..a.width {
            ia.push(ink(a, x, y));
            ib.push(ink(b, x, y));
        }
    }
    let (mut diff, mut total) = (0.0f64, 0.0f64);
    for i in 0..ia.len() {
        diff += f64::from((ia[i] - ib[i]).abs());
        total += f64::from(ia[i].max(ib[i]));
    }
    let strict = if total > 0.0 { diff / total } else { 0.0 };
    let (da, db) = (dilate(&ia, w, h, 2), dilate(&ib, w, h, 2));
    let mut tdiff = 0.0f64;
    for i in 0..ia.len() {
        tdiff += f64::from((ia[i] - db[i]).max(0.0) + (ib[i] - da[i]).max(0.0));
    }
    let tolerant = if total > 0.0 {
        tdiff / total / 2.0
    } else {
        0.0
    };
    (strict, tolerant)
}
