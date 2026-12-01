//! GUI 里的 mermaid 图：布局与绘制在 `eguidiagram`（termdiagram 的 egui 后端），这里只接 gsdv 的主题、
//! 字体与后台布局缓存。
//!
//! - 布局（解析 + 分层 + 走线）在后台线程做：Markdown 在后台解析时调用 [`layout_source`]，
//!   结果放进 Markdown 块（见 `markdown_diagram`）。布局与宽度、主题无关（GUI 按宽度整体缩放），
//!   按（源码、字体）缓存，只改其他段落时不重排。
//! - 绘制：[`paint`] 用主题派生的配色（白 / 深色表面、`#2563EB` 主色）调 `eguidiagram::paint`。

use crate::gui::theme::{self, ThemeMode};
use eframe::egui::{self, FontFamily, Painter, vec2};
use eguidiagram::{BaseColors, Palette, Style};
use std::sync::{Arc, Mutex, OnceLock};
use vizshape::geom::Geometry;

pub(crate) use eguidiagram::{EguiMetrics, Transform};

/// 正文字号（pt）。mermaid 默认 16px；预览正文是 15pt，图里略小一点更像插图。
pub(crate) const FONT_PX: f64 = 14.0;
/// 缩小适配宽度的下限：字号不小于 10pt，再窄就横向滚动。
pub(crate) const MIN_SCALE: f32 = 10.0 / FONT_PX as f32;

/// 解析 / 布局错误（带块内行列与改法建议）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiagramError {
    /// 块内行号（从 1 开始；0 表示没有位置）。
    pub line: usize,
    /// 列号（从 1 开始）。
    pub col: usize,
    /// 原因。
    pub message: String,
    /// 改法建议。
    pub hint: Option<String>,
}

impl DiagramError {
    pub(crate) fn from_termdiagram(error: &::diagram::diag::Error) -> Self {
        let d = error.diagnostic();
        Self {
            line: d.line,
            col: d.col,
            message: d.message.clone(),
            hint: d.hint.clone(),
        }
    }

    /// 错误框正文：`line 3:5 · 原因` 与下一行的 `hint: …`。
    ///
    /// 示例：`line 2:9 · unclosed "["` + `hint: close it with "]"`。
    pub(crate) fn text(&self) -> String {
        let mut out = if self.line > 0 {
            format!("line {}:{} · {}", self.line, self.col, self.message)
        } else {
            self.message.clone()
        };
        if let Some(hint) = &self.hint {
            out.push_str("\nhint: ");
            out.push_str(hint);
        }
        out
    }
}

/// 排好的图（单位 pt，缩放 1 时的尺寸）。
#[derive(Debug)]
pub(crate) struct DiagramLayout {
    /// 几何（边端点已裁到真实轮廓）。
    pub geom: Geometry,
}

impl DiagramLayout {
    /// 自然尺寸（pt）。
    pub(crate) fn size(&self) -> egui::Vec2 {
        vec2(self.geom.width as f32, self.geom.height as f32)
    }
}

/// 布局结果。
pub(crate) type DiagramResult = Result<Arc<DiagramLayout>, DiagramError>;

/// 预览正文字族（没装运行时字体时退回 Proportional，由 `EguiMetrics` 处理）。
fn families() -> (FontFamily, FontFamily) {
    (
        theme::markdown_body_font_family(),
        theme::markdown_strong_font_family(),
    )
}

/// gsdv 主题下的图外观：配色由主题派生，字族与预览正文相同，字号 [`FONT_PX`]。
pub(crate) fn style(mode: ThemeMode) -> Style {
    style_on(mode, theme::bg_for(mode))
}

/// 同 [`style`]，但图的底色是 `bg`（图所在表面的颜色，例如 Live Panel 的面板底色），
/// 让浏览视口与冻结表头的底和周围一致，没有色块边框。
///
/// 示例：深色面板 `#151515` -> 视口底色 `#151515`，节点与文字颜色不变。
pub(crate) fn style_on(mode: ThemeMode, bg: egui::Color32) -> Style {
    let (body, strong) = families();
    Style {
        palette: Palette::from_base(BaseColors {
            bg,
            text: theme::markdown_text_for(mode),
            muted: theme::muted_for(mode),
            primary: theme::primary_for(mode),
            dark: mode == ThemeMode::Dark,
        }),
        body,
        strong,
        font_size: FONT_PX as f32,
        follow_diagram_theme: false,
    }
}

/// 字体摘要：同一份源码在不同字体下的布局不同（运行时换字体后不复用旧布局）。
fn fonts_key(ctx: Option<&egui::Context>) -> u64 {
    let Some(ctx) = ctx else {
        return 0;
    };
    let metrics = EguiMetrics::new(Some(ctx), &style(ThemeMode::Light));
    let normal = metrics.style().fonts().normal;
    let w = metrics.measure("Mermaid 图 Wg", normal, false)
        + 1000.0 * metrics.measure("Mermaid 图 Wg", normal, true);
    w.to_bits()
}

/// 解析并布局（只在后台线程调用；结果按（源码、字体）缓存）。
///
/// 示例：`flowchart LR\nA-->B` -> 两个节点一条边；`flowchart LR\nA[x` -> 带行列的错误。
pub(crate) fn layout_source(source: &str, ctx: Option<&egui::Context>) -> DiagramResult {
    let key = (
        xxhash_rust::xxh3::xxh3_64(source.as_bytes()),
        fonts_key(ctx),
    );
    if let Some(hit) = cache_get(key) {
        return hit;
    }
    let result = layout_uncached(source, ctx);
    cache_put(key, result.clone());
    result
}

fn layout_uncached(source: &str, ctx: Option<&egui::Context>) -> DiagramResult {
    // 布局只用字族与字号；配色不影响布局。
    let geom = mermaid::parse(source)
        .and_then(|parsed| ::diagram::egui::layout(&parsed, ctx, &style(ThemeMode::Light)))
        .map_err(|error| DiagramError::from_termdiagram(&error))?;
    Ok(Arc::new(DiagramLayout { geom }))
}

/// 最近用过的布局（键：源码哈希、字体摘要）。
const CACHE_CAPACITY: usize = 64;

type CacheEntry = ((u64, u64), DiagramResult);

fn cache() -> &'static Mutex<Vec<CacheEntry>> {
    static CACHE: OnceLock<Mutex<Vec<CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn cache_get(key: (u64, u64)) -> Option<DiagramResult> {
    let mut cache = cache().lock().ok()?;
    let index = cache.iter().position(|(k, _)| *k == key)?;
    let entry = cache.remove(index);
    let result = entry.1.clone();
    cache.push(entry);
    Some(result)
}

fn cache_put(key: (u64, u64), result: DiagramResult) {
    if let Ok(mut cache) = cache().lock() {
        cache.retain(|(k, _)| *k != key);
        if cache.len() >= CACHE_CAPACITY {
            let _ = cache.remove(0);
        }
        cache.push((key, result));
    }
}

/// 布局缓存里是否有这份源码（测试用）。
#[cfg(test)]
pub(crate) fn is_cached(source: &str, ctx: Option<&egui::Context>) -> bool {
    let key = (
        xxhash_rust::xxh3::xxh3_64(source.as_bytes()),
        fonts_key(ctx),
    );
    cache()
        .lock()
        .is_ok_and(|cache| cache.iter().any(|(k, _)| *k == key))
}

/// 把图画到 `painter` 上。只画与 `painter` 裁剪区相交的图元。
///
/// 适用场景：Markdown 预览 / Live Panel 里的 mermaid 块。
pub(crate) fn paint(painter: &Painter, layout: &DiagramLayout, tf: Transform, mode: ThemeMode) {
    eguidiagram::paint(painter, &layout.geom, tf, &style(mode));
}

/// 生成全部 egui 形状（测试直接检查结果）。
#[cfg(test)]
pub(crate) fn shapes(
    painter: &Painter,
    layout: &DiagramLayout,
    tf: Transform,
    mode: ThemeMode,
) -> Vec<egui::Shape> {
    eguidiagram::shapes(painter, &layout.geom, tf, &style(mode))
}

#[cfg(test)]
#[path = "diagram_test.rs"]
mod tests;
