//! ```` ```tikz ```` 图块在预览里的显示：排好的图按 TeX 盒子的大小放在纸卡片上居中（`figure_block`，
//! 与 Typst 块共用放置、纸卡片、纹理、悬停与复制）；排版中、未写完、资源不可用显示源码代码块；出错、
//! 太大（像素超上限）显示错误框（与 chart 共用 `render_error_box`）加源码代码块。

use crate::workspace::figure_block::Figure;
use crate::workspace::figure_block::{figure_params, render_figure, too_large};
use crate::workspace::markdown_chart::render_error_box;
use crate::workspace::markdown_math::MathView;
use crate::workspace::markdown_preview::{TikzBlock, render_code_block};
use crate::workspace::math_paint::MathPaint;
use crate::workspace::theme;
use crate::workspace::tikz_picture::Picture;
use eframe::egui::Ui;
use texmath::MathError;

/// 错误框标题。
const ERROR_TITLE: &str = "tikz error";

/// 画一个图块；`size` 是正文字号，`tikz` 为 `None` 时按代码块显示源码。
/// 示例：排好的 `\draw (0,0) rectangle (2,1);`（正文 15pt）-> 白纸卡片上居中的约 86×43 point 的图。
pub(crate) fn render_tikz_block(
    ui: &mut Ui,
    block: &TikzBlock,
    size: f32,
    width: f32,
    mode: theme::ThemeMode,
    tikz: Option<&MathPaint<'_, Picture>>,
) {
    let Some(tikz) = tikz else {
        render_code_block(ui, Some("tikz"), &block.source, width, mode);
        return;
    };
    match tikz.state.view(block.ordinal) {
        MathView::Ready(picture) => {
            let scale = tikz.scale(size / 10.0, picture.extent(1.0));
            let params = figure_params(scale, ui.ctx().pixels_per_point());
            match too_large(tikz, picture, params) {
                Some(note) => {
                    render_error_box(ui, ERROR_TITLE, &note, width, mode);
                    ui.add_space(4.0);
                    render_code_block(ui, Some("tikz"), &block.source, width, mode);
                }
                None => render_figure(
                    ui,
                    block.ordinal,
                    &block.source,
                    picture,
                    tikz,
                    params,
                    width,
                ),
            }
        }
        MathView::Pending => render_code_block(ui, Some("tikz"), &block.source, width, mode),
        MathView::Failed(MathError::Incomplete(diagnostic)) => {
            let note = format!("incomplete: {}", diagnostic.message);
            let code =
                ui.scope(|ui| render_code_block(ui, Some("tikz"), &block.source, width, mode));
            egui_antd::hint(code.response, &note);
        }
        MathView::Failed(error) => {
            render_error_box(ui, ERROR_TITLE, &error_message(block, error), width, mode);
            ui.add_space(4.0);
            render_code_block(ui, Some("tikz"), &block.source, width, mode);
        }
        MathView::Unavailable(reason) => {
            let note = format!("TikZ rendering unavailable: {reason}");
            let code =
                ui.scope(|ui| render_code_block(ui, Some("tikz"), &block.source, width, mode));
            egui_antd::hint(code.response, &note);
        }
    }
}

/// 错误框正文：`! 消息`、帮助行、块内 `line L, col C`；Fatal 加上图文档定义已重置。
/// 示例：块体 `"\\draw (0,0) -- (1,0)\n\\foo;"` 里 `\foo` 未定义 -> `"! Undefined control sequence\n…\nline 2, col 5"`。
fn error_message(block: &TikzBlock, error: &MathError) -> String {
    let diagnostic = error.diagnostic();
    let mut text = format!("! {}", diagnostic.message);
    for line in diagnostic
        .help
        .iter()
        .filter(|line| !line.trim().is_empty())
    {
        text.push('\n');
        text.push_str(line);
    }
    let (line, column) = line_column(&block.source, block.tex.body_position(diagnostic.position));
    text.push_str(&format!("\nline {line}, col {column}"));
    if matches!(error, MathError::Fatal(_)) {
        text.push_str("\nTikZ document definitions were reset");
    }
    text
}

/// 字符位置 -> 1 起的行号与列号（位置超出末尾时取末尾）。
/// 示例：`("ab\ncd", 4)` -> `(2, 2)`。
fn line_column(text: &str, position: usize) -> (usize, usize) {
    let (mut line, mut column) = (1, 1);
    for ch in text.chars().take(position) {
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}
