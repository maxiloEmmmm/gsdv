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
                &mut markdown_preview::PreviewRenderContext::default(),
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

/// 在一帧里用块状态画 blocks（`focused`：窗口有焦点；`clip`：只看得见这块区域），返回动画的唤醒时间。
fn render_wake(
    ctx: &egui::Context,
    blocks: &[MarkdownBlock],
    charts: &mut markdown_chart::MarkdownCharts,
    focused: bool,
    clip: Option<egui::Rect>,
) -> Option<std::time::Instant> {
    let mut wake = None;
    let input = egui::RawInput {
        focused,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(clip) = clip {
                ui.set_clip_rect(clip);
            }
            let mut chart_ctx =
                ChartRenderContext::new(charts, theme::ThemeMode::Light, FigureSpace::Page(600.0));
            markdown_preview::render_blocks_with_metrics(
                ui,
                blocks,
                600.0,
                theme::ThemeMode::Light,
                &mut markdown_preview::PreviewRenderContext {
                    charts: Some(&mut chart_ctx),
                    full: None,
                    math: None,
                    tikz: None,
                    typst: None,
                    typst_notice: None,
                },
            );
            wake = chart_ctx.finish().1;
        });
    });
    output.textures_delta.clear();
    wake
}

/// 解析、布局并同步一篇文档的块状态。
fn laid_with_state(
    ctx: &egui::Context,
    md: &str,
) -> (Vec<MarkdownBlock>, markdown_chart::MarkdownCharts) {
    let mut blocks = markdown_preview::parse(md);
    layout_blocks(&mut blocks, Some(ctx), None);
    let mut charts = markdown_chart::MarkdownCharts::default();
    charts.sync(&blocks);
    (blocks, charts)
}

/// 一条流动边的 mermaid 流程图（`e1@{ animate: true }`）。
const FLOWING_MERMAID: &str =
    "```mermaid\nflowchart LR\n  A e1@--> B\n  e1@{ animate: true }\n```\n";

/// 一条 `ant-line` 边的 g6 图。
const FLOWING_G6: &str = "```g6\n{\"data\":{\"nodes\":[{\"id\":\"a\"},{\"id\":\"b\"}],\"edges\":[{\"source\":\"a\",\"target\":\"b\"}]},\"edge\":{\"type\":\"ant-line\"},\"layout\":{\"type\":\"dagre\"}}\n```\n";

#[test]
fn flowing_diagrams_wake_only_while_the_window_is_focused() {
    let ctx = ctx_with_fonts();
    for md in [FLOWING_MERMAID, FLOWING_G6] {
        let (blocks, mut charts) = laid_with_state(&ctx, md);
        let Some(Ok(layout)) = &diagrams(&blocks)[0].layout else {
            panic!("layout: {md}");
        };
        assert!(eguidiagram::motion::looping(&layout.geom), "{md}");
        // g6 首次显示先在后台建 enter 过渡（建好时后台线程自己唤醒），建好后每帧都约下一帧。
        let wait = (0..200)
            .find_map(|_| {
                let at = render_wake(&ctx, &blocks, &mut charts, true, None);
                if at.is_none() {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                at
            })
            .map(|at| at.saturating_duration_since(std::time::Instant::now()))
            .unwrap_or_else(|| panic!("flowing diagram asks for the next frame: {md}"));
        assert!(wait <= std::time::Duration::from_millis(40), "{wait:?}");
        // 窗口失焦：循环停住，不约下一帧。
        assert_eq!(render_wake(&ctx, &blocks, &mut charts, false, None), None);
    }
}

#[test]
fn still_and_offscreen_diagrams_never_ask_for_frames() {
    let ctx = ctx_with_fonts();
    // 没有动画的 mermaid（不播首次 enter）：零额外重绘。
    let (blocks, mut charts) = laid_with_state(&ctx, "```mermaid\nflowchart LR\n  A --> B\n```\n");
    assert_eq!(render_wake(&ctx, &blocks, &mut charts, true, None), None);
    // 流动的图滚出视口：没画就不推进、不约帧。
    let (blocks, mut charts) = laid_with_state(&ctx, FLOWING_MERMAID);
    let away = egui::Rect::from_min_size(egui::pos2(0.0, -500.0), vec2(10.0, 10.0));
    assert_eq!(
        render_wake(&ctx, &blocks, &mut charts, true, Some(away)),
        None
    );
}

#[test]
fn anim_visibility_follows_window_focus() {
    assert_eq!(AnimVisibility::of(false), AnimVisibility::Unfocused);
    assert!(AnimVisibility::of(true).visible());
}

/// 没有 GPU 设备（测试里的 `MarkdownCharts` 没有 `ChartGpu`）时改写 mermaid 块：与 GPU 路径一样从旧几何
/// 过渡——过渡建好后每帧约下一帧（约 16 ms），播完回到静止、不再约帧。以前这条路径直接换图、从不约帧。
#[test]
fn edited_mermaid_transitions_without_a_gpu() {
    let ctx = ctx_with_fonts();
    let (blocks, mut charts) = laid_with_state(&ctx, "```mermaid\nflowchart LR\n  A --> B\n```\n");
    assert_eq!(render_wake(&ctx, &blocks, &mut charts, true, None), None);
    // 改写成三个节点：同一块（`diagram_view::inherit`）带着时间线换了几何。
    let mut edited = markdown_preview::parse("```mermaid\nflowchart LR\n  A --> B --> C\n```\n");
    layout_blocks(&mut edited, Some(&ctx), None);
    charts.sync(&edited);
    let tick = std::time::Duration::from_millis(10);
    let wait = (0..300)
        .find_map(|_| {
            let at = render_wake(&ctx, &edited, &mut charts, true, None);
            if at.is_none() {
                std::thread::sleep(tick);
            }
            at
        })
        .map(|at| at.saturating_duration_since(std::time::Instant::now()))
        .expect("the edit plays a transition that asks for frames");
    assert!(wait <= std::time::Duration::from_millis(20), "{wait:?}");
    // mermaid 默认过渡几百毫秒：播完后静止的图不再约帧。
    let settled = (0..300).any(|_| {
        std::thread::sleep(tick);
        render_wake(&ctx, &edited, &mut charts, true, None).is_none()
    });
    assert!(
        settled,
        "the transition ends and the still diagram stops asking for frames"
    );
}

#[test]
fn participants_stay_at_the_top_only_over_the_full_screen() {
    assert!(!view_options(true, FigureSpace::Page(600.0)).frozen_header);
    assert!(view_options(true, FigureSpace::Full(egui::vec2(800.0, 600.0))).frozen_header);
}

/// The height a figure takes, with the space after it, in a text of which `visible` is on the screen at
/// a time.
fn height_on(ctx: &egui::Context, blocks: &[MarkdownBlock], visible: f32) -> f32 {
    let mut charts = markdown_chart::MarkdownCharts::default();
    charts.sync(blocks);
    let mut height = 0.0;
    run(ctx, |ui| {
        let space = FigureSpace::Page(visible);
        let mut charts = ChartRenderContext::new(&mut charts, theme::ThemeMode::Light, space);
        let mut render = markdown_preview::PreviewRenderContext {
            charts: Some(&mut charts),
            ..Default::default()
        };
        let mode = theme::ThemeMode::Light;
        let metrics =
            markdown_preview::render_blocks_with_metrics(ui, blocks, 600.0, mode, &mut render);
        height = metrics.block_bottoms[0] - metrics.block_tops[0];
    });
    height
}

/// A tall page shows a long chart (and a board) whole, a low one in a window of three quarters of what
/// is visible; one that is over by less than a line is drawn whole.
#[test]
fn a_figures_window_follows_the_visible_height() {
    let ctx = ctx_with_fonts();
    let chart = "```mermaid\nflowchart TB\n  A --> B --> C --> D --> E --> F --> G --> H\n```\n";
    let mut blocks = markdown_preview::parse(chart);
    layout_blocks(&mut blocks, Some(&ctx), None);
    let whole = height_on(&ctx, &blocks, 4000.0);
    assert!(whole > 600.0, "{whole}");
    assert_eq!(height_on(&ctx, &blocks, whole / 0.75 + 1.0), whole);
    assert_eq!(height_on(&ctx, &blocks, (whole - 20.0) / 0.75), whole);
    let after = height_on(&ctx, &blocks, 100.0) - 160.0;
    assert!((0.0..16.0).contains(&after), "the least window: {after}");
    assert_eq!(height_on(&ctx, &blocks, 600.0), 450.0 + after);
}
