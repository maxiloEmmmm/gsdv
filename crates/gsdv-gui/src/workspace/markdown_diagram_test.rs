use super::*;
use crate::workspace::markdown_preview;

fn ctx_with_fonts() -> egui::Context {
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    run(&ctx, |_| {});
    ctx
}

fn run(ctx: &egui::Context, f: impl FnMut(&mut egui::Ui)) {
    let mut output = ctx.run_ui(Default::default(), f);
    output.textures_delta.clear();
}

fn diagrams(blocks: &[MarkdownBlock]) -> Vec<&DiagramBlock> {
    fn walk<'a>(blocks: &'a [MarkdownBlock], out: &mut Vec<&'a DiagramBlock>) {
        for block in blocks {
            match block {
                MarkdownBlock::Diagram(d) => out.push(d),
                MarkdownBlock::Layout(layout) => {
                    for children in layout.children() {
                        walk(children, out);
                    }
                }
                MarkdownBlock::Quote(children) => walk(children, out),
                MarkdownBlock::List(list) => {
                    for item in &list.items {
                        walk(&item.blocks, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(blocks, &mut out);
    out
}

/// 渲染 blocks，返回内容高度。
fn render_height(ctx: &egui::Context, blocks: &[MarkdownBlock], width: f32) -> f32 {
    let mut height = 0.0;
    run(ctx, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let metrics = markdown_preview::render_blocks_with_metrics(
                ui,
                blocks,
                width,
                theme::ThemeMode::Light,
                None,
            );
            height = metrics.content_height;
        });
    });
    height
}

#[test]
fn mermaid_fences_become_diagram_blocks_including_inside_columns() {
    let md = "# Doc\n\n```mermaid\nflowchart LR\n  A --> B\n```\n\n```json\n{}\n```\n\n:::: row\n::: col\n```mermaid\nsequenceDiagram\n  A->>B: hi\n```\n:::\n::: col\ntext\n:::\n::::\n\n> ```mermaid\n> flowchart TD\n>   x --> y\n> ```\n";
    let mut blocks = markdown_preview::parse(md);
    let found = diagrams(&blocks);
    assert_eq!(found.len(), 3, "{blocks:?}");
    assert!(found.iter().all(|d| d.layout.is_none()));
    layout_blocks(&mut blocks, None, None);
    let found = diagrams(&blocks);
    assert!(found.iter().all(|d| matches!(d.layout, Some(Ok(_)))));
}

#[test]
fn fence_detection_matches_first_word() {
    assert!(is_mermaid_fence("mermaid"));
    assert!(is_mermaid_fence("Mermaid title=x"));
    assert!(is_mermaid_fence("mermaid{init}"));
    assert!(!is_mermaid_fence("mermaidx"));
    assert!(!is_mermaid_fence("chart"));
}

#[test]
fn diagrams_scale_down_to_fit_then_scroll() {
    let natural = vec2(800.0, 300.0);
    let (s, size) = fit(natural, 1000.0);
    assert_eq!(s, 1.0);
    assert_eq!(size, natural);
    let (s, size) = fit(natural, 700.0);
    assert!((size.x - 700.0).abs() < 0.01 && s < 1.0);
    let (s, size) = fit(natural, 300.0);
    assert_eq!(s, crate::workspace::diagram::MIN_SCALE);
    assert!(size.x > 300.0, "keeps a readable size and scrolls");
}

#[test]
fn rendered_diagram_takes_its_scaled_height_and_errors_show_a_box() {
    let ctx = ctx_with_fonts();
    let mut ok = markdown_preview::parse("```mermaid\nflowchart TD\n  A --> B --> C\n```\n");
    layout_blocks(&mut ok, Some(&ctx), None);
    let Some(Ok(layout)) = &diagrams(&ok)[0].layout else {
        panic!("layout");
    };
    let natural = layout.size();
    let h = render_height(&ctx, &ok, 600.0);
    assert!(h >= natural.y && h < natural.y + 16.0, "{h} vs {natural:?}");

    let mut bad = markdown_preview::parse("```mermaid\nflowchart TD\n  A[oops --> B\n```\n");
    layout_blocks(&mut bad, Some(&ctx), None);
    let Some(Err(error)) = &diagrams(&bad)[0].layout else {
        panic!("expected error");
    };
    assert_eq!(error.line, 2);
    let h = render_height(&ctx, &bad, 600.0);
    assert!(h > 30.0 && h < 200.0, "error box height {h}");
}

#[test]
fn unlaid_blocks_fall_back_to_code() {
    // Workflow 片段预览不做布局：按代码块显示，不在 UI 线程解析。
    let ctx = ctx_with_fonts();
    let blocks = markdown_preview::parse("```mermaid\nflowchart TD\n  A --> B\n```\n");
    let h = render_height(&ctx, &blocks, 600.0);
    assert!(h > 20.0);
}
