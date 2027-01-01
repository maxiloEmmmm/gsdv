//! 公式的绘制入口 [`paint_formula`]（行内与块公式共用）：按物理像素对齐画公式纹理
//! （`math_raster`）；当前参数的纹理还没有时收集光栅请求，其间沿用同一公式的旧纹理（从没有过才不画）；
//! 悬停显示源码，点击复制 `$源码$`。
//!
//! 一次预览绘制用一个 [`MathPaint`]（公式）、一个 `MathPaint<Picture>`（TikZ 图）和一个
//! `MathPaint<TypstDoc>`（Typst 块）：文档的状态、app 的纹理缓存（只读，三者共用一个），以及这次绘制收集的
//! 光栅请求（调用方在 `!ctx.will_discard()` 时投递成 `AppEvent::MathRaster`）。贴图、缺纹理时请求、
//! 沿用旧纹理的共同部分是 [`MathPaint::paint_item`]。

use crate::workspace::figure_click;
use crate::workspace::markdown_math::MarkdownMath;
use crate::workspace::math_raster::{
    MathRasters, Raster, RasterItem, RasterKey, RasterLayer, RasterParams, RasterRequest,
    next_item_id,
};
use crate::workspace::math_service::{
    FormulaKey, MathJob, MathTarget, Typeset, TypesetResult, TypesetThread,
};
use crate::workspace::tex_worker::{TexItem, TexWorker};
use eframe::egui::{
    self, Color32, CursorIcon, FontId, Painter, Pos2, Rect, RichText, Role, Sense, Ui, Vec2,
    WidgetInfo, epaint::FontColorTransferFunction,
};
use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;
use texmath::{MathBox, MathError};

/// 每 pt 的 sp 数（TeX 的定点单位）。
const SP_PER_PT: f32 = 65536.0;

/// 纹理的 UV：整张。
const FULL_UV: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));

/// 一条排好的公式：TeX 的盒子，加一个进程内唯一的 id（纹理缓存的键）。
#[derive(Debug)]
pub(crate) struct Formula {
    /// 唯一 id；盒子相同的新结果沿用旧 `Arc`（见 `MarkdownMath::apply_typeset`），纹理随之保留。
    pub(crate) id: u64,
    /// texmath 的盒子树（尺寸、字体、字形）。
    pub(crate) mbox: MathBox,
}

/// 公式在某个缩放下的尺寸，单位 egui point。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FormulaSize {
    /// 宽。
    pub(crate) width: f32,
    /// 基线以上。
    pub(crate) height: f32,
    /// 基线以下。
    pub(crate) depth: f32,
}

impl Formula {
    /// 包装盒子并分配 id。示例：两次 `Formula::new(b.clone())` -> 两个不同 id。
    pub(crate) fn new(mbox: MathBox) -> Formula {
        Formula {
            id: next_item_id(),
            mbox,
        }
    }

    /// 外盒尺寸乘以 `scale`（每 TeX pt 的 egui point 数）。
    /// 示例：宽 10pt、`scale = 1.5` -> `width = 15.0`。
    pub(crate) fn size(&self, scale: f32) -> FormulaSize {
        let pt = |sp: i32| sp as f32 / SP_PER_PT * scale;
        FormulaSize {
            width: pt(self.mbox.width()),
            height: pt(self.mbox.height()),
            depth: pt(self.mbox.depth()),
        }
    }
}

impl Typeset for Formula {
    /// 一个文件的公式是同一份 LaTeX 文档（前面的 `\newcommand`、编号影响后面）。
    const CHAINED: bool = true;
    type Error = MathError;

    /// 盒子相同。示例：同一源码排两次 -> `true`。
    fn same(&self, other: &Formula) -> bool {
        self.mbox == other.mbox
    }

    /// 示例：`f.id()` -> `f.id`。
    fn id(&self) -> u64 {
        self.id
    }
}

impl TypesetThread for Formula {
    const THREAD: &'static str = "texmath";
    type Worker = TexWorker<Formula>;

    /// 示例：-> 公式快照建好后的 worker；资源损坏 -> `Err(原因)`。
    fn start() -> Result<TexWorker<Formula>, Arc<str>> {
        TexWorker::start()
    }

    /// 示例：`[x^2]` -> `[(k, Ok(formula))]`。
    fn typeset(
        worker: &mut TexWorker<Formula>,
        job: &MathJob,
    ) -> Vec<(FormulaKey, TypesetResult<Formula>)> {
        worker.typeset(job)
    }
}

impl TexItem for Formula {
    /// 文档预览、Live Panel 各一台。
    const ENGINES: usize = 2;
    const TIME_LIMIT: Duration = Duration::from_secs(2);

    /// 公式快照（`DEFAULT_PREAMBLE`）。示例：-> `texbundle::snapshot()`。
    fn snapshot() -> Result<texmath::Snapshot, texbundle::BundleError> {
        texbundle::snapshot()
    }

    /// 示例：`Document { .. }` -> 0，`LivePanel { .. }` -> 1。
    fn engine(target: &MathTarget) -> usize {
        match target {
            MathTarget::Document { .. } => 0,
            MathTarget::LivePanel { .. } => 1,
        }
    }

    /// 示例：`from_box(b)` -> `Formula::new(b)`。
    fn from_box(mbox: MathBox) -> Formula {
        Formula::new(mbox)
    }
}

/// 一次预览绘制的公式（或 TikZ 图 `T = Picture`、Typst 块 `T = TypstDoc`）上下文。
pub(crate) struct MathPaint<'a, T: Typeset = Formula> {
    /// 文档的公式（图）状态。
    pub(crate) state: &'a MarkdownMath<T>,
    /// app 的 TeX 纹理缓存（只读，公式与图共用）。
    rasters: &'a MathRasters,
    /// egui 字形图集用的 transfer function（全局 style 的 `text_options`）。
    transfer: FontColorTransferFunction,
    /// 当前 egui pass 序号（记纹理最近使用）。
    pass: u64,
    /// GPU 纹理边长上限（物理像素）。
    pub(crate) max_side: usize,
    /// 这次绘制收集的光栅请求。
    requests: RefCell<Vec<RasterRequest>>,
    /// The space of the full-screen view, which the figure fills; None in a text.
    pub(crate) full: Option<egui::Vec2>,
}

/// Largest enlargement of a formula or picture in the full-screen view, over its size in a text.
const FULL_MAX: f32 = 5.0;
/// Share of the screen it takes there.
const FULL_SHARE: f32 = 0.9;

impl<'a, T: Typeset> MathPaint<'a, T> {
    /// 这一帧的上下文。示例：`MathPaint::new(&view.markdown_math, &app.math_rasters, ctx)`。
    pub(crate) fn new(
        state: &'a MarkdownMath<T>,
        rasters: &'a MathRasters,
        ctx: &egui::Context,
    ) -> MathPaint<'a, T> {
        MathPaint {
            state,
            rasters,
            transfer: ctx
                .global_style()
                .visuals
                .text_options
                .color_transfer_function,
            pass: ctx.cumulative_pass_nr(),
            max_side: ctx.input(|input| input.max_texture_side),
            requests: RefCell::new(Vec::new()),
            full: None,
        }
    }

    /// Draw for the full-screen view of `size`; None: in a text.
    pub(crate) fn with_full(mut self, size: Option<egui::Vec2>) -> Self {
        self.full = size;
        self
    }

    /// The scale of something `natural` large at scale 1: `text` in a text, as large as fits in the
    /// full-screen view. Example: 100×50 at 1.5 in a text, 1500×900 full -> 7.5.
    pub(crate) fn scale(&self, text: f32, natural: egui::Vec2) -> f32 {
        let Some(full) = self.full else {
            return text;
        };
        let fit = (full.x / natural.x.max(1.0)).min(full.y / natural.y.max(1.0));
        (fit * FULL_SHARE).clamp(text.min(fit), text * FULL_MAX)
    }

    /// 绘制结束：交出收集的光栅请求。示例：两条可见公式还没纹理 -> 两条请求。
    pub(crate) fn into_requests(self) -> Vec<RasterRequest> {
        self.requests.into_inner()
    }

    /// 缓存里 `key` 的光栅结果（记下这一 pass 用过）。示例：图已光栅成太大 -> `Some(TooLarge { .. })`。
    pub(crate) fn raster(&self, key: &RasterKey) -> Option<&'a Raster> {
        self.rasters.get(key, self.pass)
    }

    /// 在 `origin`（参考点，已取整到物理像素）画 id 为 `id` 的公式或图在 `params` 下的纹理；正文颜色层用
    /// `tint` 着色。当前参数的纹理还没有时收集一条请求（`item` 只在这时调用；在途的不重复），并沿用它最近一次
    /// 的纹理（位置按新旧缩放换算）。返回画出的矩形（什么都没画时 `None`）与当前参数的光栅结果。
    /// 示例：纹理就绪 -> `(Some(矩形), Some(Ready))`；刚排好 -> 一条请求，`(None, None)`。
    pub(crate) fn paint_item(
        &self,
        painter: &Painter,
        id: u64,
        item: impl FnOnce() -> RasterItem,
        params: RasterParams,
        origin: Pos2,
        tint: Color32,
    ) -> (Option<Rect>, Option<&'a Raster>) {
        let ppp = params.ppp;
        let key = RasterKey::new(id, params);
        let raster = self.rasters.get(&key, self.pass);
        let hit = match raster {
            Some(Raster::Ready { layers, .. }) => {
                Some(paint_layers(painter, layers, origin, 1.0 / ppp, tint))
            }
            Some(Raster::TooLarge { .. } | Raster::Failed) => None,
            None => {
                if self.rasters.wants(&key) {
                    self.requests.borrow_mut().push(RasterRequest {
                        key,
                        params,
                        item: item(),
                    });
                }
                // 新参数的纹理在途：沿用旧纹理（位置按新旧缩放换算），不闪空白。
                self.rasters.stale(id, self.pass).map(|(layers, old)| {
                    let points_per_px = params.scale / (old.scale * old.ppp);
                    paint_layers(painter, layers, origin, points_per_px, tint)
                })
            }
        };
        (hit, raster)
    }
}

/// 公式的来源（悬停与复制用）。
#[derive(Clone, Copy, Debug)]
pub(crate) struct FormulaSource<'s> {
    /// 文档内公式序号（交互控件的 id）。
    pub(crate) ordinal: usize,
    /// Markdown 里的 LaTeX 源码（不含 `$`）。
    pub(crate) source: &'s str,
    /// 来自 `$$…$$` / ```` ```math ````。
    pub(crate) display: bool,
}

impl FormulaSource<'_> {
    /// 复制到剪贴板的文本。示例：行内 `x^2` -> `$x^2$`；块 `\int f` -> `$$\int f$$`。
    pub(crate) fn copy_text(&self) -> String {
        let source = self.source.trim_end_matches('\n');
        if self.display {
            format!("$${source}$$")
        } else {
            format!("${source}$")
        }
    }
}

/// 在 `origin`（公式参考点 = 基线左端，屏幕坐标，先取整到物理像素）画一条公式；`scale` 是每 TeX pt 的
/// egui point 数（正文字号 / 10），`tint` 是所在文字颜色（正文颜色层用它着色）。
/// 不可见时什么都不做；可见但当前参数的纹理还没有时收集光栅请求（在途的不重复），并沿用这条公式
/// 最近一次的纹理（主题、缩放切换时不闪空白；位置按新旧缩放换算）。
/// 悬停显示源码（缺字形、太大时附说明），点击复制 `$源码$` / `$$源码$$`。
/// 示例：`x^2` 的纹理已就绪 -> 一个贴图矩形，左下对齐基线；刚排好 -> 一条请求，本帧不画；
/// 切换主题 -> 一条请求，本帧画旧纹理。
pub(crate) fn paint_formula(
    ui: &Ui,
    painter: &Painter,
    math: &MathPaint<'_>,
    formula: &Arc<Formula>,
    origin: Pos2,
    scale: f32,
    tint: Color32,
    source: FormulaSource<'_>,
) {
    let ppp = painter.pixels_per_point();
    let origin = Pos2::new(
        (origin.x * ppp).round() / ppp,
        (origin.y * ppp).round() / ppp,
    );
    let size = formula.size(scale);
    let box_rect = Rect::from_min_max(
        origin - Vec2::new(0.0, size.height),
        origin + Vec2::new(size.width, size.depth),
    );
    let clip = painter.clip_rect();
    // 墨迹可能略出盒子（斜体悬垂）：可见性按放宽的盒子判断。
    if !clip.intersects(box_rect.expand(4.0)) {
        return;
    }
    let params = RasterParams {
        scale,
        ppp,
        transfer: math.transfer,
    };
    let (painted, raster) = math.paint_item(
        painter,
        formula.id,
        || RasterItem::Formula(formula.clone()),
        params,
        origin,
        tint,
    );
    let hit = painted.unwrap_or(box_rect).intersect(clip);
    if hit.width() <= 0.0 || hit.height() <= 0.0 {
        return;
    }
    let response = ui
        .interact(
            hit,
            ui.scope_id().with(("texmath-formula", source.ordinal)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(Role::Math, true, source.source));
    // A formula on its own is a figure: a click opens it over the screen, one there copies it.
    let opens = source.display && math.full.is_none();
    if response.clicked() && opens {
        figure_click::note_fence(ui.ctx(), "math", source.source);
    } else if response.clicked() && !ui.ctx().will_discard() {
        ui.ctx().copy_text(source.copy_text());
    }
    egui_antd::hint_with(response, "", None, |ui| {
        ui.label(RichText::new(source.source.trim_end_matches('\n')).font(FontId::monospace(13.0)));
        if let Some(note) = raster.and_then(raster_note) {
            ui.label(RichText::new(note).small().weak());
        }
        let click = if opens {
            "click for full screen"
        } else {
            "click to copy"
        };
        ui.label(RichText::new(click).small().weak());
    });
}

/// 在 `origin`（参考点）画一组纹理层，`points_per_px` 把纹理像素换成 point（当前参数时 = 1 / ppp）；
/// 正文颜色层用 `tint` 着色，显式颜色层用白色。返回各层的并集矩形。
/// 示例：一层 20×10 px、偏移 `(-1, -8)`、ppp 2 -> 矩形 `origin + (-0.5, -4)`，大小 10×5。
pub(crate) fn paint_layers(
    painter: &Painter,
    layers: &[RasterLayer],
    origin: Pos2,
    points_per_px: f32,
    tint: Color32,
) -> Rect {
    let mut union = Rect::NOTHING;
    for layer in layers {
        let min = origin
            + Vec2::new(layer.offset_px[0] as f32, layer.offset_px[1] as f32) * points_per_px;
        let rect = Rect::from_min_size(
            min,
            Vec2::new(layer.size_px[0] as f32, layer.size_px[1] as f32) * points_per_px,
        );
        let color = if layer.follows_text {
            tint
        } else {
            Color32::WHITE
        };
        painter.image(layer.texture.id(), rect, FULL_UV, color);
        union = union.union(rect);
    }
    union
}

/// 光栅结果的附加说明（悬停时显示）：缺字形数、图里画不了的指令（最多 3 条）、太大、画失败。
/// 示例：缺 2 个字形 -> `"2 glyphs missing from the bundled fonts"`；图里有一条不支持 ->
/// `"not drawn: image"`；正常 -> `None`。
pub(crate) fn raster_note(raster: &Raster) -> Option<String> {
    match raster {
        Raster::Ready {
            missing_glyphs,
            unsupported,
            ..
        } => {
            let mut notes = Vec::new();
            if *missing_glyphs > 0 {
                notes.push(format!(
                    "{missing_glyphs} glyph{} missing from the bundled fonts",
                    if *missing_glyphs == 1 { "" } else { "s" }
                ));
            }
            if !unsupported.is_empty() {
                let mut shown: Vec<&str> = unsupported.iter().take(3).map(String::as_str).collect();
                if unsupported.len() > 3 {
                    shown.push("…");
                }
                notes.push(format!("not drawn: {}", shown.join("; ")));
            }
            (!notes.is_empty()).then(|| notes.join("\n"))
        }
        Raster::TooLarge { pixels } => Some(format!("too large to draw ({pixels} px)")),
        Raster::Failed => Some("could not be drawn".to_string()),
    }
}
