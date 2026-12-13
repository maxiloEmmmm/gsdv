//! 离屏渲染（feature `offscreen`）：用真正的 egui 上下文跑一帧，epaint 细分成三角形，再用软件光栅器
//! 画出来（顶点色 × 字体纹理，预乘 alpha 混合），输出 PNG。光栅与图像是 `egui_kit::soft_raster`，与 eguichart 的
//! 离屏渲染同一份；
//! 对照工具（`examples/compare.rs`）与快照测试走这条路，和应用里看到的是同一套几何与形状。

use crate::paint::{Transform, shapes};
use crate::style::Style;
use egui::epaint::ClippedPrimitive;
use egui::{
    Color32, ColorImage, FontData, FontDefinitions, FontFamily, FontTweak, Pos2, Rect, TextureId,
    pos2, vec2,
};
use std::collections::HashMap;
use std::sync::Arc;
use vizshape::geom::Geometry;

/// RGBA8 图像（未预乘，sRGB；与 eguichart 共用 `egui_kit::soft_raster` 的那一份，含 PNG 读写）。
pub use egui_kit::soft_raster::Image;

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

    /// 应用一帧的纹理变化（`egui_kit::soft_raster::apply_textures`）。示例：字体图集上传 -> 纹理表多一张。
    fn apply(&mut self, deltas: &egui::TexturesDelta) {
        egui_kit::soft_raster::apply_textures(&mut self.textures, deltas);
    }

    /// 软件光栅（`egui_kit::soft_raster`）：`width × height`（逻辑像素）× [`Offscreen::scale`]，底色
    /// [`Offscreen::clear`]。示例：`rasterize(&prims, 100.0, 50.0)`、scale 2 -> 200×100 的图。
    fn rasterize(&self, prims: &[ClippedPrimitive], width: f32, height: f32) -> Image {
        egui_kit::soft_raster::rasterize(
            prims,
            &self.textures,
            (width, height),
            self.scale,
            self.clear,
        )
    }
}
