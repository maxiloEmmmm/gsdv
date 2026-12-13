//! egui 层的 strut 行为：前进量、折行、行高、基线。字体环境与真实 app 相同（装上 eframe 的
//! 系统字体 provider 与 strut 光栅器）。

use super::*;
use crate::workspace::math_paint::Formula;
use eframe::egui::{Context, FontId, Galley, text::LayoutJob};
use std::sync::Arc;
use texmath::{MathBox, Node, NodeKind};

/// 正文字号。
const BODY: f32 = 15.0;

/// 带系统字体 provider 与 strut 光栅器的 Context（与 eframe 原生启动时相同的字体来源）。
/// 示例：`context(1.0)` -> 每 point 1 物理像素。
fn context(pixels_per_point: f32) -> Context {
    let ctx = Context::default();
    ctx.add_font_provider(Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
    ctx.add_glyph_rasterizer(strut_rasterizer());
    ctx.set_pixels_per_point(pixels_per_point);
    ctx
}

/// 在一个 pass 里排 `build` 给出的 job，同时量正文字体。示例：`layout(&ctx, |_| job)` -> `(galley, 正文度量)`。
fn layout(ctx: &Context, build: impl Fn(&Context) -> LayoutJob) -> (Arc<Galley>, BodyMetrics) {
    let mut out = None;
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let job = build(ui.ctx());
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        out = Some((galley, body_metrics(ui.ctx(), FontId::proportional(BODY))));
    });
    output.textures_delta.clear();
    out.expect("one pass")
}

/// 含公式段落里的正文段格式（`valign = Center`，与预览相同）。
fn body_format() -> TextFormat {
    TextFormat {
        font_id: FontId::proportional(BODY),
        valign: Align::Center,
        ..Default::default()
    }
}

/// 一条尺寸为 `wd × (ht + dp)` pt 的公式（没有内容的 hbox）。
/// 示例：`formula(10.0, 7.0, 2.0)` -> 宽 10pt、高 7pt、深 2pt。
fn formula(wd: f32, ht: f32, dp: f32) -> Arc<Formula> {
    let sp = |pt: f32| (pt * 65536.0) as i32;
    Arc::new(Formula::new(MathBox {
        root: Node {
            kind: NodeKind::HBox,
            x: 0,
            y: 0,
            width: sp(wd),
            height: sp(ht),
            depth: sp(dp),
            children: Vec::new(),
        },
        fonts: Vec::new(),
        specials: Vec::new(),
    }))
}

/// `before` + 一个 strut + `after` 的 job，strut 的正文度量取自 `ctx`。
fn job_with_strut(
    ctx: &Context,
    before: &str,
    strut: Arc<Formula>,
    after: &str,
    wrap: f32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    job.append(before, 0.0, body_format());
    append_strut(
        &mut job,
        &Strut {
            formula: strut,
            source: FormulaSource {
                ordinal: 0,
                source: "x",
                display: false,
            },
            scale: BODY / 10.0,
            body: body_metrics(ctx, FontId::proportional(BODY)),
            color: Color32::WHITE,
        },
    );
    job.append(after, 0.0, body_format());
    job
}

/// 找第一个字符为 `chr` 的字形：`(行号, 字形)`。
fn find(galley: &Galley, chr: char) -> (usize, eframe::egui::epaint::text::Glyph) {
    galley
        .rows
        .iter()
        .enumerate()
        .find_map(|(row, placed)| {
            placed
                .glyphs
                .iter()
                .find(|glyph| glyph.chr == chr)
                .map(|glyph| (row, glyph.clone()))
        })
        .unwrap_or_else(|| panic!("no glyph {chr:?}"))
}

#[test]
fn strut_advance_equals_requested_width_with_system_fonts() {
    let ctx = context(1.0);
    // 宽 24.8333pt × 1.5 = 37.25 point，量化后不变。
    let (galley, _) = layout(&ctx, |ctx| {
        job_with_strut(ctx, "a", formula(37.25 / 1.5, 7.0, 0.0), "b", f32::INFINITY)
    });
    let (_, strut) = find(&galley, STRUT_CHAR);
    let (_, b) = find(&galley, 'b');
    assert!(
        (strut.advance_width - 37.25).abs() < 1e-3,
        "strut advance {} != 37.25",
        strut.advance_width
    );
    assert!(
        (b.pos.x - strut.pos.x - 37.25).abs() <= 1.0,
        "b starts {} after the strut",
        b.pos.x - strut.pos.x
    );
}

#[test]
fn strut_does_not_break_before_following_ideographic_full_stop() {
    let ctx = context(1.0);
    // 一行放得下 `中文中文` 与 strut，但放不下后面的 `。`：只能在 strut 之前断（汉字之后），
    // strut 与 `。` 留在同一行。
    let wide = 30.0;
    let (galley, _) = layout(&ctx, |ctx| {
        let probe = ctx.fonts_mut(|fonts| {
            fonts.layout_no_wrap(
                "中文中文".into(),
                FontId::proportional(BODY),
                Color32::WHITE,
            )
        });
        let wrap = probe.size().x + wide + 2.0;
        job_with_strut(
            ctx,
            "中文中文",
            formula(wide / 1.5, 7.0, 0.0),
            "。后文",
            wrap,
        )
    });
    let (strut_row, _) = find(&galley, STRUT_CHAR);
    let row = &galley.rows[strut_row];
    let index = row
        .glyphs
        .iter()
        .position(|glyph| glyph.chr == STRUT_CHAR)
        .unwrap();
    assert_eq!(
        row.glyphs.get(index + 1).map(|glyph| glyph.chr),
        Some('。'),
        "rows: {:?}",
        galley
            .rows
            .iter()
            .map(|row| row.glyphs.iter().map(|g| g.chr).collect::<String>())
            .collect::<Vec<_>>()
    );
    assert!(
        strut_row > 0,
        "the CJK text before the strut breaks normally"
    );
}

#[test]
fn row_height_covers_scaled_formula_height_and_depth() {
    let ctx = context(1.0);
    let (ht, dp) = (16.0, 6.0);
    let (galley, body) = layout(&ctx, |ctx| {
        job_with_strut(ctx, "a", formula(10.0, ht, dp), "b", f32::INFINITY)
    });
    let row = &galley.rows[0];
    let (_, strut) = find(&galley, STRUT_CHAR);
    let reference = strut_reference(row.pos, row.size.y, strut.pos.x, body, 1.0);
    let scale = BODY / 10.0;
    assert!(
        row.size.y >= (ht + dp) * scale,
        "row {} too low",
        row.size.y
    );
    assert!(
        reference.y - ht * scale >= row.pos.y - 0.5,
        "formula top {} above row top {}",
        reference.y - ht * scale,
        row.pos.y
    );
    assert!(
        reference.y + dp * scale <= row.pos.y + row.size.y + 0.5,
        "formula bottom {} below row bottom {}",
        reference.y + dp * scale,
        row.pos.y + row.size.y
    );
}

#[test]
fn strut_baseline_equals_text_glyph_baseline_on_the_same_row() {
    for ppp in [1.0, 1.5, 2.0] {
        let ctx = context(ppp);
        // 公式比正文高很多：行高由 strut 决定，正文居中。
        let (galley, body) = layout(&ctx, |ctx| {
            job_with_strut(ctx, "a", formula(10.0, 20.0, 7.0), "b", f32::INFINITY)
        });
        let (row_index, a) = find(&galley, 'a');
        let (strut_row, strut) = find(&galley, STRUT_CHAR);
        assert_eq!(row_index, strut_row);
        let row = &galley.rows[strut_row];
        let reference = strut_reference(row.pos, row.size.y, strut.pos.x, body, ppp);
        let text_baseline = row.pos.y + a.pos.y;
        assert!(
            (reference.y - text_baseline).abs() < 1e-3,
            "ppp {ppp}: formula baseline {} != text baseline {text_baseline}",
            reference.y
        );
        assert!(row.size.y > body.height, "the strut made the row taller");
    }
}
