//! 公式的绘制入口 [`paint_formula`]（行内与块公式共用）。
//!
//! 临时画法（P4a）：每个字形画成它 TFM 尺寸的细线框，每条 rule 画成实心矩形，位置与 TeX 的盒子一致。
//! 字体轮廓与光栅（`crates/type1` + `crates/texpaint`）完成后只替换本文件，调用方不变。

use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use texmath::{DrawItem, MathBox, Node, NodeKind};

/// 每 pt 的 sp 数（TeX 的定点单位）。
const SP_PER_PT: f32 = 65536.0;

/// 相对公式参考点（基线左端）的矩形，单位 sp，`y` 向下：`[left, top, right, bottom]`。
pub(crate) type SpRect = [i32; 4];

/// 一条排好的公式：TeX 的盒子，加上绘制用的扁平数据（在排版线程上算好，绘制路径只读）。
#[derive(Debug, PartialEq)]
pub(crate) struct Formula {
    /// texmath 的盒子树（尺寸、字体、字形）。
    pub(crate) mbox: MathBox,
    /// 每个字形的 TFM 外框（宽 × 高 + 深）。
    glyphs: Vec<SpRect>,
    /// 每条要画的 rule（分数线、根号上横线……）。
    rules: Vec<SpRect>,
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
    /// 从盒子算出绘制数据。示例：`$x$` -> 一个字形框 `[0, -h, w, 0]`，没有 rule。
    pub(crate) fn new(mbox: MathBox) -> Formula {
        let mut glyphs = Vec::new();
        glyph_rects(&mbox.root, 0, 0, &mut glyphs);
        let rules = mbox
            .draw_list()
            .into_iter()
            .filter_map(|item| match item {
                DrawItem::Rule {
                    x,
                    y,
                    width,
                    height,
                } => Some([x, y, x + width, y + height]),
                // 字形另按 TFM 外框画（`glyph_rects`）；其余（TikZ 的 special）不属于公式。
                _ => None,
            })
            .collect();
        Formula {
            mbox,
            glyphs,
            rules,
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

/// 收集 `node`（父盒参考点在 `(px, py)`）及其内容里每个字形的外框。
/// 示例：`hbox{x}` -> `[[0, -h, w, d]]`。
fn glyph_rects(node: &Node, px: i32, py: i32, out: &mut Vec<SpRect>) {
    match node.kind {
        NodeKind::Glyph { .. } => {
            let (left, top, right, bottom) = node.rect(px, py);
            out.push([left, top, right, bottom]);
        }
        NodeKind::HBox | NodeKind::VBox => {
            for child in &node.children {
                glyph_rects(child, px + node.x, py + node.y, out);
            }
        }
        _ => {}
    }
}

/// 在 `origin`（公式参考点 = 基线左端，屏幕坐标）画一条公式；`scale` 是每 TeX pt 的 egui point 数
/// （正文字号 / 10）。字形框用一个物理像素宽的线，rule 实心。
/// 示例：`paint_formula(&painter, &f, pos2(100, 40), 1.5, text_color)` -> 字形框底边在 y=40（无深度时）。
pub(crate) fn paint_formula(
    painter: &Painter,
    formula: &Formula,
    origin: Pos2,
    scale: f32,
    color: Color32,
) {
    let k = scale / SP_PER_PT;
    let to_rect = |r: &SpRect| {
        Rect::from_min_max(
            origin + Vec2::new(r[0] as f32 * k, r[1] as f32 * k),
            origin + Vec2::new(r[2] as f32 * k, r[3] as f32 * k),
        )
    };
    let hairline = Stroke::new(1.0 / painter.pixels_per_point(), color);
    for glyph in &formula.glyphs {
        painter.rect_stroke(
            to_rect(glyph),
            CornerRadius::ZERO,
            hairline,
            StrokeKind::Inside,
        );
    }
    for rule in &formula.rules {
        painter.rect_filled(to_rect(rule), CornerRadius::ZERO, color);
    }
}
