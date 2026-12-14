//! ```` ```typst ```` 块在预览里的显示：编好的块按 Typst 页面的大小放在纸卡片上居中（`figure_block`，
//! 与 TikZ 图共用放置、纸卡片、纹理、悬停与复制）；编译中、资源不可用显示源码代码块；编译错误、超时、
//! 太大（像素超上限）显示错误框（与 chart 共用 `render_error_box`：Typst 的消息、提示与块内行列）加源码代码块。

use crate::workspace::figure_block::{figure_params, render_figure, too_large};
use crate::workspace::markdown_chart::render_error_box;
use crate::workspace::markdown_math::MathView;
use crate::workspace::markdown_preview::{TypstBlock, render_code_block};
use crate::workspace::math_paint::MathPaint;
use crate::workspace::theme;
use crate::workspace::typst_doc::TypstDoc;
use eframe::egui::Ui;

/// 错误框标题。
const ERROR_TITLE: &str = "typst error";

/// 源码代码块的语言。
const LANGUAGE: &str = "typst";

/// 画一个 Typst 块；`size` 是正文字号（每 Typst pt = 字号 / 10 point），`typst` 为 `None` 时按代码块显示源码。
/// 示例：编好的 `$ sum_(k=1)^n k $`（正文 15pt）-> 白纸卡片上居中的公式；`#foo` -> 错误框
/// `error: unknown variable: foo` / `line 1, col 2` 加源码。
pub(crate) fn render_typst_block(
    ui: &mut Ui,
    block: &TypstBlock,
    size: f32,
    width: f32,
    mode: theme::ThemeMode,
    typst: Option<&MathPaint<'_, TypstDoc>>,
) {
    let Some(typst) = typst else {
        render_code_block(ui, Some(LANGUAGE), &block.source, width, mode);
        return;
    };
    match typst.state.view(block.ordinal) {
        MathView::Ready(doc) => {
            let params = figure_params(size / 10.0, ui.ctx().pixels_per_point());
            match too_large(typst, doc, params) {
                Some(note) => {
                    render_error_box(ui, ERROR_TITLE, &note, width, mode);
                    ui.add_space(4.0);
                    render_code_block(ui, Some(LANGUAGE), &block.source, width, mode);
                }
                None => render_figure(ui, block.ordinal, &block.source, doc, typst, params, width),
            }
        }
        MathView::Pending => render_code_block(ui, Some(LANGUAGE), &block.source, width, mode),
        MathView::Failed(error) => {
            render_error_box(ui, ERROR_TITLE, &error.message(), width, mode);
            ui.add_space(4.0);
            render_code_block(ui, Some(LANGUAGE), &block.source, width, mode);
        }
        MathView::Unavailable(reason) => {
            let note = format!("Typst rendering unavailable: {reason}");
            ui.scope(|ui| render_code_block(ui, Some(LANGUAGE), &block.source, width, mode))
                .response
                .on_hover_text(note);
        }
    }
}
