//! 排版纹理：排好的公式、TikZ 图、Typst 块与画板（[`RasterItem`]）按 [`RasterParams`]（缩放、物理像素比、字体 transfer
//! function）光栅成 egui 纹理，app 级唯一缓存 [`MathRasters`]（公式、图与 Typst 块、预览与 Live Panel 共用一份
//! 64 MB 预算；它们的 id 出自同一个计数器 [`next_item_id`]，不会撞键）。
//!
//! - 绘制路径只读缓存（[`MathRasters::get`] 顺带记下最近使用的 pass）；缺纹理且没在光栅时收集
//!   [`RasterRequest`]，由调用方在 `!ctx.will_discard()` 时投递 `AppEvent::MathRaster`。
//! - handler（[`MathRasters::begin`]）去重、记下在途，再把 [`rasterize`] 派到 blocking 池：texpaint 出
//!   覆盖率，经 transfer function 变成 `ColorImage`，在 worker 上 `ctx.load_texture`，结果投递
//!   `AppEvent::MathRastered`；handler（[`MathRasters::accept`]）只存入，并按 LRU 淘汰到预算内
//!   （最近两个 pass 画过的不淘汰，可见内容超预算时宁可超）。
//! - 颜色：`None` 层（正文颜色）是白色 + alpha，绘制时用所在文字颜色着色；显式颜色层（`\colorbox` 等）
//!   直接烘进预乘纹理，着色用白色。
//! - TikZ 图（[`rasterize_picture`]）：`texpaint::picture::render_picture` 的预乘 RGBA 直接成一层纹理，
//!   颜色按原作（黑线仍是黑的），不随主题着色；图的参数不含 transfer function（固定 `Off`），换主题不重光栅。
//!   画不了的指令记在 [`Raster::Ready`] 的 `unsupported` 里（悬停说明）。
//! - Typst 块：像素由 Typst 进程渲染（`typst_process::TypstProcess::render`，异步，不占 blocking 池等待），
//!   每页一张 typst-render 的预乘 RGBA，[`upload_typst`] 叠放后每页一层纹理；同样按原作颜色、参数不含
//!   transfer function。请求前 [`typst_too_large`] 按页尺寸检查像素上限。
//! - 画板（```` ```svg ````，[`Board::rasterize`]）：每个图层一层纹理（线性采样：图层会移动、转动），颜色按原作。
//! - 纹理按公式 / 图的 id 归属，公式或图被丢掉（`Weak` 失效）后它的纹理在下次存入时清掉。
//! - 换参数（主题、缩放、像素比）后新纹理在途时，绘制路径沿用同一公式最近一次的纹理
//!   （[`MathRasters::stale`]，按新旧缩放换算位置），不闪空白；从没有过纹理的公式才什么都不画。

use crate::workspace::markdown_board::Board;
use crate::workspace::math_paint::{Formula, FormulaSize};
use crate::workspace::tikz_picture::Picture;
use crate::workspace::typst_backend::Compiled;
use crate::workspace::typst_doc::TypstDoc;
use eframe::egui::{
    self, Color32, ColorImage, TextureHandle, TextureOptions, epaint::FontColorTransferFunction,
};
use std::any::Any;
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use texpaint::{Coverage, FontStore, Layer};

/// 公式纹理的总预算（RGBA8，每像素 4 字节）。
const BUDGET_BYTES: usize = 64 << 20;

/// 一条公式所有层加起来的像素上限（16 Mpx = 64 MB RGBA8）；超过时显示源码与 “formula too large”。
pub(crate) const MAX_FORMULA_PIXELS: usize = 16 << 20;

/// 一张 TikZ 图的像素上限（16 Mpx = 64 MB RGBA8，整个预算）；超过时显示 “picture too large” 错误框。
pub(crate) const MAX_PICTURE_PIXELS: usize = 16 << 20;

/// 下一个纹理归属 id（公式、图与 Typst 块共用，进程内唯一）。
static NEXT_ITEM_ID: AtomicU64 = AtomicU64::new(1);

/// 分配一个公式、图或 Typst 块的 id（纹理缓存的归属键）。示例：连续两次 -> `1`、`2`。
pub(crate) fn next_item_id() -> u64 {
    NEXT_ITEM_ID.fetch_add(1, Ordering::Relaxed)
}

/// 要光栅的东西：一条公式、一张 TikZ 图、一个 Typst 块或一张画板。
#[derive(Clone)]
pub(crate) enum RasterItem {
    /// 公式（texpaint 覆盖率，正文颜色层可着色）。
    Formula(Arc<Formula>),
    /// TikZ 图（texpaint 的 PDF 成像模型，颜色按原作）。
    Picture(Arc<Picture>),
    /// Typst 块（typst-render 的 tiny-skia 光栅，每页一层，颜色按原作）。
    Typst(Arc<TypstDoc>),
    /// 画板（```` ```svg ````，svgboard 每个图层一层，颜色按原作）。
    Board(Arc<Board>),
}

impl RasterItem {
    /// 归属的弱引用（失效后纹理可清掉）。示例：公式被丢掉后 `strong_count() == 0`。
    fn owner(&self) -> Weak<dyn Any + Send + Sync> {
        match self {
            RasterItem::Formula(formula) => Arc::downgrade(formula) as Weak<dyn Any + Send + Sync>,
            RasterItem::Picture(picture) => Arc::downgrade(picture) as Weak<dyn Any + Send + Sync>,
            RasterItem::Typst(doc) => Arc::downgrade(doc) as Weak<dyn Any + Send + Sync>,
            RasterItem::Board(board) => Arc::downgrade(board) as Weak<dyn Any + Send + Sync>,
        }
    }

    /// worker 上光栅 TeX 的项（公式 [`rasterize`]、图 [`rasterize_picture`]）。Typst 块不走这里：它的像素来自
    /// Typst 进程（app 的 `apply_math_raster` 分支，[`upload_typst`]）。
    /// 示例：图、scale 1.5、ppp 2 -> 一层预乘 RGBA 纹理。
    pub(crate) fn rasterize(
        &self,
        fonts: &FontStore,
        params: RasterParams,
        ctx: &egui::Context,
    ) -> Raster {
        match self {
            RasterItem::Formula(formula) => rasterize(fonts, formula, params, ctx),
            RasterItem::Picture(picture) => rasterize_picture(fonts, picture, params, ctx),
            RasterItem::Board(board) => {
                catch_unwind(AssertUnwindSafe(|| board.rasterize(params, ctx)))
                    .unwrap_or(Raster::Failed)
            }
            RasterItem::Typst(_) => {
                unreachable!("Typst blocks are rendered by the Typst process (apply_math_raster)")
            }
        }
    }
}

/// 每 pt 的 sp 数（TeX 的定点单位）。
const SP_PER_PT: f64 = 65536.0;

/// 光栅参数：同一条公式在这些参数下的纹理相同。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RasterParams {
    /// 每 TeX pt 的 egui point 数（正文字号 / 10）。
    pub(crate) scale: f32,
    /// 每 point 的物理像素数。
    pub(crate) ppp: f32,
    /// 覆盖率到 alpha 的转换（与 egui 字形图集相同）。
    pub(crate) transfer: FontColorTransferFunction,
}

/// 纹理缓存的键：公式 / 图 id 加光栅参数的位模式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RasterKey {
    /// `Formula::id` 或 `Picture::id`（[`next_item_id`]）。
    item: u64,
    /// `scale` 的位。
    scale: u32,
    /// `ppp` 的位。
    ppp: u32,
    /// transfer function 的编码（[`transfer_code`]）。
    transfer: u64,
}

impl RasterKey {
    /// 归属 id（公式或图）。示例：`RasterKey::new(7, params).item()` -> 7。
    pub(crate) fn item(&self) -> u64 {
        self.item
    }

    /// 公式或图 `item` 在 `params` 下的键。示例：同一公式、`ppp` 1 与 2 -> 两个不同的键。
    pub(crate) fn new(item: u64, params: RasterParams) -> RasterKey {
        RasterKey {
            item,
            scale: params.scale.to_bits(),
            ppp: params.ppp.to_bits(),
            transfer: transfer_code(params.transfer),
        }
    }
}

/// transfer function 的可哈希编码。示例：`Off` 与 `Gamma(1.0)` 同码（效果相同）；`Gamma(0.5)` 另一码。
fn transfer_code(transfer: FontColorTransferFunction) -> u64 {
    match transfer {
        FontColorTransferFunction::Off => 1 << 32 | 1.0f32.to_bits() as u64,
        FontColorTransferFunction::Gamma(gamma) => 1 << 32 | gamma.to_bits() as u64,
        FontColorTransferFunction::TwoCoverageMinusCoverageSq => 2 << 32,
    }
}

/// 一层纹理（一个颜色段）。
pub(crate) struct RasterLayer {
    /// 它是第几层：画板的图层号（没有像素的图层不在列表里，所以有空缺）；其他按绘制顺序。
    pub(crate) index: usize,
    /// egui 纹理（丢弃即释放）。
    pub(crate) texture: TextureHandle,
    /// 正文颜色层：绘制时用文字颜色着色；否则颜色已烘进纹理。
    pub(crate) follows_text: bool,
    /// 纹理左上角相对公式参考点（基线左端）的物理像素偏移。
    pub(crate) offset_px: [i32; 2],
    /// 纹理尺寸（物理像素）。
    pub(crate) size_px: [u32; 2],
}

/// 一条公式或一张图在一组参数下的光栅结果。
pub(crate) enum Raster {
    /// 纹理层（按绘制顺序；没有墨迹的图没有层），以及没画出来的东西。
    Ready {
        /// 各层纹理。
        layers: Vec<RasterLayer>,
        /// 缺字形数（缺的不画）。
        missing_glyphs: usize,
        /// 图里画不了的指令（`PictureImage::unsupported`）；公式为空。
        unsupported: Vec<String>,
    },
    /// 像素超过上限（[`MAX_FORMULA_PIXELS`] / [`MAX_PICTURE_PIXELS`]）或一边超过 GPU 纹理上限：不画。
    TooLarge {
        /// 需要的像素数。
        pixels: u64,
    },
    /// 光栅时 panic（texpaint 的 bug）：不画，不重试。
    Failed,
}

impl Raster {
    /// 纹理占用的字节数（RGBA8）。示例：一层 10×20 -> 800。
    fn bytes(&self) -> usize {
        match self {
            Raster::Ready { layers, .. } => layers
                .iter()
                .map(|layer| layer.size_px[0] as usize * layer.size_px[1] as usize * 4)
                .sum(),
            Raster::TooLarge { .. } | Raster::Failed => 0,
        }
    }
}

/// 绘制路径收集的一条光栅请求。
pub(crate) struct RasterRequest {
    /// 缓存键。
    pub(crate) key: RasterKey,
    /// 光栅参数。
    pub(crate) params: RasterParams,
    /// 要光栅的公式或图。
    pub(crate) item: RasterItem,
}

/// 缓存里的一条纹理。
struct Entry {
    /// 光栅结果。
    raster: Raster,
    /// 占用字节数。
    bytes: usize,
    /// 最近一次被绘制的 egui pass 序号（只有绘制路径写）。
    last_used: Cell<u64>,
    /// 所属公式或图；失效后条目可清掉。
    owner: Weak<dyn Any + Send + Sync>,
    /// 光栅时的参数（沿用旧纹理时换算位置）。
    params: RasterParams,
}

/// app 唯一的公式纹理缓存与在途光栅表。
pub(crate) struct MathRasters {
    /// 已光栅的。
    entries: HashMap<RasterKey, Entry>,
    /// 正在光栅的（去重），附所属公式 / 图与参数。
    in_flight: HashMap<RasterKey, (Weak<dyn Any + Send + Sync>, RasterParams)>,
    /// 每条公式 / 每张图最近一次存入的纹理（id -> 键），新参数的纹理在途时沿用。
    latest: HashMap<u64, RasterKey>,
    /// `entries` 的总字节数。
    bytes: usize,
    /// 字形轮廓来源：内嵌 Type 1 字体（第一次用到某字体时解析）。
    fonts: Arc<FontStore>,
}

impl Default for MathRasters {
    /// 空缓存，字体来自 `texbundle::pfb`。示例：`MathRasters::default().get(k, 0)` -> `None`。
    fn default() -> MathRasters {
        MathRasters {
            entries: HashMap::new(),
            in_flight: HashMap::new(),
            latest: HashMap::new(),
            bytes: 0,
            fonts: Arc::new(FontStore::new(|tfm| texbundle::pfb(tfm).map(Cow::Borrowed))),
        }
    }
}

impl MathRasters {
    /// 绘制路径取纹理，并记下这一 pass 用过它。示例：已光栅的键 -> `Some(Ready{..})`；在途 -> `None`。
    pub(crate) fn get(&self, key: &RasterKey, pass: u64) -> Option<&Raster> {
        let entry = self.entries.get(key)?;
        entry.last_used.set(pass);
        Some(&entry.raster)
    }

    /// 公式或图 `item` 最近一次存入的纹理层与它的光栅参数（新参数的纹理在途时绘制路径沿用它），
    /// 并记下这一 pass 用过它。示例：亮色纹理已有、暗色在途 -> `Some((亮色层, 亮色参数))`；从没光栅过 -> `None`。
    pub(crate) fn stale(&self, item: u64, pass: u64) -> Option<(&[RasterLayer], RasterParams)> {
        let entry = self.entries.get(self.latest.get(&item)?)?;
        let Raster::Ready { layers, .. } = &entry.raster else {
            return None;
        };
        entry.last_used.set(pass);
        Some((layers, entry.params))
    }

    /// 这个键要不要请求光栅（既没有结果也不在途）。示例：刚请求过、结果未到 -> `false`。
    pub(crate) fn wants(&self, key: &RasterKey) -> bool {
        !self.entries.contains_key(key) && !self.in_flight.contains_key(key)
    }

    /// `item` 有没有光栅在途（不管什么参数）。示例：缩放画板时上一份还没到 -> `true`，先不再请求。
    pub(crate) fn busy(&self, item: u64) -> bool {
        self.in_flight.keys().any(|key| key.item == item)
    }

    /// handler：去掉已有或在途的请求（同一帧的重复也去掉），其余记为在途并返回，由调用方派到 blocking 池。
    /// 示例：`[k1, k1, k2]`，k2 已在途 -> `[k1]`。
    pub(crate) fn begin(&mut self, requests: Vec<RasterRequest>) -> Vec<RasterRequest> {
        let mut out = Vec::new();
        for request in requests {
            if self.wants(&request.key) {
                self.in_flight
                    .insert(request.key, (request.item.owner(), request.params));
                out.push(request);
            }
        }
        out
    }

    /// 光栅用的字体（交给 worker）。示例：`rasters.fonts()` -> 同一个 `Arc<FontStore>`。
    pub(crate) fn fonts(&self) -> Arc<FontStore> {
        self.fonts.clone()
    }

    /// handler：存入一份光栅结果（不在途的丢弃，例如公式已不在），清掉失效公式 / 图的纹理，再按 LRU
    /// 淘汰到预算内（`pass` 与前一 pass 用过的不淘汰）。返回是否存入（存入后需要重画）。
    /// 示例：预算满、新纹理 1 MB -> 最久没画过的条目被释放，返回 `true`。
    pub(crate) fn accept(&mut self, key: RasterKey, raster: Raster, pass: u64) -> bool {
        let Some((owner, params)) = self.in_flight.remove(&key) else {
            return false;
        };
        if owner.strong_count() == 0 {
            return false;
        }
        self.entries
            .retain(|_, entry| entry.owner.strong_count() > 0);
        let bytes = raster.bytes();
        if matches!(raster, Raster::Ready { .. }) {
            self.latest.insert(key.item, key);
        }
        self.entries.insert(
            key,
            Entry {
                raster,
                bytes,
                last_used: Cell::new(pass),
                owner,
                params,
            },
        );
        self.bytes = self.entries.values().map(|entry| entry.bytes).sum();
        if self.bytes > BUDGET_BYTES {
            self.evict(pass);
        }
        let entries = &self.entries;
        self.latest.retain(|_, key| entries.contains_key(key));
        true
    }

    /// 按最近使用从旧到新释放，直到不超预算；`pass` 与前一 pass 画过的留下。
    /// 示例：三条 30 MB、最近用过一条 -> 释放最旧的一条后 60 MB，停止。
    fn evict(&mut self, pass: u64) {
        let mut old: Vec<(u64, RasterKey)> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.last_used.get() + 1 < pass)
            .map(|(key, entry)| (entry.last_used.get(), *key))
            .collect();
        old.sort_unstable_by_key(|(used, _)| *used);
        for (_, key) in old {
            if self.bytes <= BUDGET_BYTES {
                break;
            }
            if let Some(entry) = self.entries.remove(&key) {
                self.bytes -= entry.bytes;
            }
        }
    }
}

/// 公式在 `ppp` 下按盒子估算是否太大（像素超 [`MAX_FORMULA_PIXELS`]，或一边超 `max_side`）：
/// 太大时返回估算像素数（排版时据此显示源码，不留 strut）。
/// 示例：宽 100、高 20 point，ppp 2 -> 8000 px，`None`；宽 9000 point -> `Some(..)`。
pub(crate) fn too_large(size: FormulaSize, ppp: f32, max_side: usize) -> Option<u64> {
    too_large_for(size, ppp, max_side, MAX_FORMULA_PIXELS)
}

/// 同 [`too_large`]，像素上限是 `limit`（图用 [`MAX_PICTURE_PIXELS`]）。
/// 示例：4268 × 4268 point、ppp 1、上限 16 Mpx -> `Some(18_232_900)`。
pub(crate) fn too_large_for(
    size: FormulaSize,
    ppp: f32,
    max_side: usize,
    limit: usize,
) -> Option<u64> {
    let width = (size.width * ppp).ceil().max(0.0) as u64 + 2;
    let height = ((size.height + size.depth) * ppp).ceil().max(0.0) as u64 + 2;
    let pixels = width * height;
    (pixels > limit as u64 || width.max(height) > max_side as u64).then_some(pixels)
}

/// worker 上光栅一条公式：texpaint 覆盖率 -> 每层 `ColorImage` -> `ctx.load_texture`。
/// panic 时返回 [`Raster::Failed`]。
/// 示例：`x^2`、scale 1.5、ppp 2 -> 一层 `follows_text` 纹理，约 40×30 px。
pub(crate) fn rasterize(
    fonts: &FontStore,
    formula: &Formula,
    params: RasterParams,
    ctx: &egui::Context,
) -> Raster {
    let max_side = ctx.input(|input| input.max_texture_side);
    catch_unwind(AssertUnwindSafe(|| {
        let draw = formula.mbox.draw_list();
        let px_per_sp = f64::from(params.scale) * f64::from(params.ppp) / SP_PER_PT;
        let painting =
            match texpaint::render(&draw, &formula.mbox, fonts, px_per_sp, MAX_FORMULA_PIXELS) {
                Ok(painting) => painting,
                Err(error) => {
                    return Raster::TooLarge {
                        pixels: error.pixels,
                    };
                }
            };
        let widest = painting
            .layers
            .iter()
            .map(|layer| layer.coverage.width.max(layer.coverage.height))
            .max()
            .unwrap_or(0);
        if widest as usize > max_side {
            let pixels = painting
                .layers
                .iter()
                .map(|l| u64::from(l.coverage.width) * u64::from(l.coverage.height))
                .sum();
            return Raster::TooLarge { pixels };
        }
        let alpha = alpha_table(params.transfer);
        let layers = painting
            .layers
            .iter()
            .enumerate()
            .map(|(index, layer)| RasterLayer {
                index,
                texture: ctx.load_texture(
                    format!("texmath-{}-{index}", formula.id),
                    layer_image(layer, &alpha),
                    TextureOptions::NEAREST,
                ),
                follows_text: layer.color.is_none(),
                offset_px: [-layer.coverage.origin.0, -layer.coverage.origin.1],
                size_px: [layer.coverage.width, layer.coverage.height],
            })
            .collect();
        Raster::Ready {
            layers,
            missing_glyphs: painting.missing_glyphs,
            unsupported: Vec::new(),
        }
    }))
    .unwrap_or(Raster::Failed)
}

/// worker 上光栅一张 TikZ 图：`texpaint::render_picture`（字形来自内嵌 Type 1 字体）的预乘 RGBA
/// 直接成一层纹理（不着色），偏移是图像左上角相对盒子参考点的物理像素；没有墨迹时没有层。
/// 超过 [`MAX_PICTURE_PIXELS`] 或一边超过 GPU 纹理上限时 [`Raster::TooLarge`]，panic 时 [`Raster::Failed`]。
/// 示例：`\draw (0,0) rectangle (2,1);`、scale 1.5、ppp 2 -> 一层约 173×87 px 的纹理。
pub(crate) fn rasterize_picture(
    fonts: &FontStore,
    picture: &Picture,
    params: RasterParams,
    ctx: &egui::Context,
) -> Raster {
    let max_side = ctx.input(|input| input.max_texture_side);
    catch_unwind(AssertUnwindSafe(|| {
        let px_per_sp = f64::from(params.scale) * f64::from(params.ppp) / SP_PER_PT;
        let image = match texpaint::render_picture(
            &picture.ops,
            &picture.mbox.fonts,
            fonts,
            px_per_sp,
            MAX_PICTURE_PIXELS,
        ) {
            Ok(image) => image,
            Err(error) => {
                return Raster::TooLarge {
                    pixels: error.pixels,
                };
            }
        };
        if image.width.max(image.height) as usize > max_side {
            return Raster::TooLarge {
                pixels: u64::from(image.width) * u64::from(image.height),
            };
        }
        let size = [image.width as usize, image.height as usize];
        let layers = if image.width == 0 || image.height == 0 {
            Vec::new()
        } else {
            vec![RasterLayer {
                index: 0,
                texture: ctx.load_texture(
                    format!("tikz-{}", picture.id),
                    ColorImage::from_rgba_premultiplied(size, &image.rgba),
                    TextureOptions::NEAREST,
                ),
                follows_text: false,
                offset_px: [-image.origin.0, -image.origin.1],
                size_px: [image.width, image.height],
            }]
        };
        Raster::Ready {
            layers,
            missing_glyphs: image.missing_glyphs,
            unsupported: image.unsupported,
        }
    }))
    .unwrap_or(Raster::Failed)
}

/// Typst 块在 `params` 下太大时的结果（请求像素之前，按页尺寸算）：总像素超过 [`MAX_PICTURE_PIXELS`] 或
/// 一页的边超过 GPU 纹理上限 `max_side` 时 [`Raster::TooLarge`]，否则 `None`。
/// 示例：一页 100×20 pt、scale 1.5、ppp 2 -> `None`；一页 9000 pt 宽 -> `Some(TooLarge { .. })`。
pub(crate) fn typst_too_large(
    doc: &TypstDoc,
    params: RasterParams,
    max_side: usize,
) -> Option<Raster> {
    let sizes = doc.page_sizes_px(params.scale * params.ppp);
    let pixels: u64 = sizes
        .iter()
        .map(|[w, h]| u64::from(*w) * u64::from(*h))
        .sum();
    let widest = sizes.iter().flatten().copied().max().unwrap_or(0);
    (pixels > MAX_PICTURE_PIXELS as u64 || widest as usize > max_side)
        .then_some(Raster::TooLarge { pixels })
}

/// worker 上把 Typst 进程渲染好的页（像素比 = scale × ppp）上传成纹理：页叠放（`TypstDoc::stack`），每页一层
/// 预乘 RGBA 纹理（不着色），偏移是页左上角相对块左上角的物理像素。panic 时 [`Raster::Failed`]。
/// 示例：`$x^2$`（10pt）、scale 1.5、ppp 2 -> 一层约 60×40 px 的纹理。
pub(crate) fn upload_typst(
    doc_id: u64,
    compiled: Compiled,
    params: RasterParams,
    ctx: &egui::Context,
) -> Raster {
    catch_unwind(AssertUnwindSafe(|| {
        let pages = compiled
            .pages
            .into_iter()
            .map(|page| (page.size_px, page.rgba))
            .collect();
        let layers = TypstDoc::stack(pages, params.scale * params.ppp)
            .into_iter()
            .enumerate()
            .map(|(page, pixels)| {
                let size = [pixels.size_px[0] as usize, pixels.size_px[1] as usize];
                RasterLayer {
                    index: page,
                    texture: ctx.load_texture(
                        format!("typst-{doc_id}-{page}"),
                        ColorImage::from_rgba_premultiplied(size, &pixels.rgba),
                        TextureOptions::NEAREST,
                    ),
                    follows_text: false,
                    offset_px: pixels.offset_px,
                    size_px: pixels.size_px,
                }
            })
            .collect();
        Raster::Ready {
            layers,
            missing_glyphs: 0,
            unsupported: Vec::new(),
        }
    }))
    .unwrap_or(Raster::Failed)
}

/// 覆盖率 -> alpha 的查表，与 egui 字形图集写入时相同（`to_atlas_color` 对白色覆盖率）。
/// 示例：`Off` -> `t[128] == 128`；`TwoCoverageMinusCoverageSq` -> `t[128] == 192`。
fn alpha_table(transfer: FontColorTransferFunction) -> [u8; 256] {
    let mut table = [0u8; 256];
    for (coverage, alpha) in table.iter_mut().enumerate() {
        *alpha = transfer
            .to_atlas_color(Color32::from_white_alpha(coverage as u8))
            .a();
    }
    table
}

/// 一层覆盖率 -> 预乘 RGBA 图：正文颜色层为白色 × alpha（绘制时着色），显式颜色层烘入颜色。
/// 示例：覆盖率 255、颜色 `None` -> `(255,255,255,255)`；覆盖率 128、红色、`Off` -> `(128,0,0,128)`。
fn layer_image(layer: &Layer, alpha: &[u8; 256]) -> ColorImage {
    let Coverage {
        width,
        height,
        alpha: coverage,
        ..
    } = &layer.coverage;
    let pixels = match layer.color {
        None => coverage
            .iter()
            .map(|&c| Color32::from_white_alpha(alpha[c as usize]))
            .collect(),
        Some(rgb) => {
            let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let (r, g, b) = (channel(rgb.r), channel(rgb.g), channel(rgb.b));
            coverage
                .iter()
                .map(|&c| Color32::from_rgba_unmultiplied(r, g, b, alpha[c as usize]))
                .collect()
        }
    };
    ColorImage::new([*width as usize, *height as usize], pixels)
}
