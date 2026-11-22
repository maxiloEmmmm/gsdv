use super::*;
use crate::gui::markdown_preview::{self, MarkdownRenderMetrics};

const BAR: &str =
    r#"{"type":"interval","data":[{"a":"x","b":1},{"a":"y","b":2}],"encode":{"x":"a","y":"b"}}"#;
const BACKGROUND: &str = "#ffffff";

fn chart_markdown(spec: &str) -> String {
    format!("# Title\n\nIntro.\n\n```chart\n{spec}\n```\n\nOutro.\n")
}

fn chart_ids(blocks: &[MarkdownBlock]) -> Vec<u64> {
    let mut charts = Vec::new();
    markdown_preview::collect_chart_blocks(blocks, &mut charts);
    charts.iter().map(|block| block.id).collect()
}

fn background() -> Arc<str> {
    Arc::from(BACKGROUND)
}

/// 同步并让所有块构建完成（测试里同步执行后台构建）。
fn prepare_all(charts: &mut MarkdownCharts) {
    for id in charts.ids().to_vec() {
        if let Some(source) = charts.begin_prepare(id, &background()) {
            let result = PreparedChart::build(&source, BACKGROUND);
            charts.apply_prepared(id, BACKGROUND, result);
        }
    }
}

#[test]
fn chart_size_hint_reads_top_level_pixels_only() {
    let hint =
        ChartSizeHint::from_source(r#"{"height": 240.4, "width": 400, "data": [{"height": 9}]}"#);
    assert_eq!(hint.height_px, Some(240));
    assert_eq!(hint.width_px, Some(400));
    let hint = ChartSizeHint::from_source(r#"{"height": -5}"#);
    assert_eq!(hint, ChartSizeHint::default());
}

#[test]
fn chart_body_size_defaults_to_preview_width_and_320_points() {
    assert_eq!(
        chart_body_size(ChartSizeHint::default(), 600.0),
        Vec2::new(600.0, DEFAULT_CHART_HEIGHT)
    );
    let narrow = ChartSizeHint {
        width_px: Some(400),
        height_px: Some(200),
    };
    assert_eq!(chart_body_size(narrow, 600.0), Vec2::new(400.0, 200.0));
    let wide = ChartSizeHint {
        width_px: Some(4000),
        height_px: Some(10),
    };
    assert_eq!(
        chart_body_size(wide, 600.0),
        Vec2::new(600.0, MIN_CHART_HEIGHT)
    );
}

#[test]
fn chart_ids_match_tui_fenced_block_ids() {
    let markdown = format!(
        "```chart\n{BAR}\n```\n\n- item\n\n  ```chart\n  {BAR}\n  ```\n\n```json\n{{}}\n```\n"
    );
    let blocks = markdown_preview::parse(&markdown);
    let tui_ids: Vec<u64> = termframe::markdown::fenced_sources(&markdown)
        .into_iter()
        .filter(|block| chart_block::is_chart_fence(&block.info))
        .map(|block| block.id)
        .collect();
    let ids = chart_ids(&blocks);
    assert_eq!(ids.len(), 2);
    assert_ne!(
        ids[0], ids[1],
        "identical blocks are numbered by occurrence"
    );
    assert_eq!(ids, tui_ids);
}

#[test]
fn chart_ids_survive_edits_outside_the_block() {
    let before = markdown_preview::parse(&chart_markdown(BAR));
    let after = markdown_preview::parse(&chart_markdown(BAR).replace("Intro.", "Changed intro."));
    assert_eq!(chart_ids(&before), chart_ids(&after));
}

#[test]
fn sync_keeps_prepared_charts_when_other_text_changes() {
    let mut charts = MarkdownCharts::default();
    assert!(charts.sync(&markdown_preview::parse(&chart_markdown(BAR))));
    prepare_all(&mut charts);
    let id = charts.ids()[0];
    assert!(charts.entry(id).unwrap().is_ready());

    let edited = chart_markdown(BAR).replace("Outro.", "Edited outro.");
    assert!(!charts.sync(&markdown_preview::parse(&edited)));
    assert!(charts.entry(id).unwrap().is_ready());
    assert_eq!(
        charts.begin_prepare(id, &background()),
        None,
        "unchanged source must not be prepared again"
    );
}

#[test]
fn sync_edited_block_keeps_old_chart_and_state_until_rebuilt() {
    let mut charts = MarkdownCharts::default();
    charts.sync(&markdown_preview::parse(&chart_markdown(BAR)));
    prepare_all(&mut charts);
    let old_id = charts.ids()[0];
    charts.apply_command(
        old_id,
        MarkdownChartCommand::Apply(vec![termchart::Action::Pointer(Some((3, 4)))]),
    );
    let state = charts.entry(old_id).unwrap().ui_state().clone();
    assert_ne!(state, ChartUiState::default());

    let edited = chart_markdown(&BAR.replace("\"b\":2", "\"b\":5"));
    assert!(charts.sync(&markdown_preview::parse(&edited)));
    let new_id = charts.ids()[0];
    assert_ne!(new_id, old_id);
    assert!(charts.entry(old_id).is_none());
    let entry = charts.entry(new_id).unwrap();
    assert!(entry.is_ready(), "old chart stays visible while updating");
    assert!(entry.updating);
    assert_eq!(entry.ui_state(), &state);
    assert!(charts.begin_prepare(new_id, &background()).is_some());
}

#[test]
fn sync_drops_removed_blocks() {
    let mut charts = MarkdownCharts::default();
    charts.sync(&markdown_preview::parse(&chart_markdown(BAR)));
    assert_eq!(charts.ids().len(), 1);
    assert!(charts.sync(&markdown_preview::parse("# Only text\n")));
    assert!(charts.ids().is_empty());
    assert!(charts.entries.is_empty());
}

#[test]
fn prepare_is_deduplicated_and_redone_for_new_background() {
    let mut charts = MarkdownCharts::default();
    charts.sync(&markdown_preview::parse(&chart_markdown(BAR)));
    let id = charts.ids()[0];
    assert!(charts.begin_prepare(id, &background()).is_some());
    assert!(charts.begin_prepare(id, &background()).is_none());
    let dark: Arc<str> = Arc::from("#0f172a");
    assert!(charts.begin_prepare(id, &dark).is_some());
    // 旧背景的结果过期：丢弃。
    let stale = PreparedChart::build(BAR, BACKGROUND);
    assert!(!charts.apply_prepared(id, BACKGROUND, stale));
    assert!(!charts.entry(id).unwrap().is_ready());
    let fresh = PreparedChart::build(BAR, &dark);
    assert!(charts.apply_prepared(id, &dark, fresh));
    assert!(charts.entry(id).unwrap().is_ready());
}

#[test]
fn spec_errors_are_kept_readable() {
    let mut charts = MarkdownCharts::default();
    charts.sync(&markdown_preview::parse(&chart_markdown("{ not json")));
    prepare_all(&mut charts);
    let id = charts.ids()[0];
    let error = charts.entry(id).unwrap().error().unwrap();
    assert!(error.starts_with("invalid JSON"), "{error}");
}

#[test]
fn toggle_source_flips_view_and_reports_layout_change() {
    let mut charts = MarkdownCharts::default();
    charts.sync(&markdown_preview::parse(&chart_markdown(BAR)));
    let id = charts.ids()[0];
    assert!(charts.apply_command(id, MarkdownChartCommand::ToggleSource));
    assert!(charts.entry(id).unwrap().show_source());
    assert!(!charts.apply_command(id + 1, MarkdownChartCommand::ToggleSource));
}

/// 在无头 egui 里绘制 blocks，返回 metrics、收集的命令与全部文字。
fn render_once(
    blocks: &[MarkdownBlock],
    charts: &mut MarkdownCharts,
) -> (
    MarkdownRenderMetrics,
    Vec<(u64, MarkdownChartCommand)>,
    String,
) {
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    let mut metrics = MarkdownRenderMetrics::default();
    let mut commands = Vec::new();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let mut chart_ctx = ChartRenderContext::new(charts, theme::ThemeMode::Light);
            metrics = markdown_preview::render_blocks_with_metrics(
                ui,
                blocks,
                600.0,
                theme::ThemeMode::Light,
                Some(&mut chart_ctx),
            );
            commands = chart_ctx.finish().0;
        });
    });
    output.textures_delta.clear();
    let mut text = String::new();
    for clipped in &output.shapes {
        collect_text(&clipped.shape, &mut text);
    }
    (metrics, commands, text)
}

fn collect_text(shape: &egui::Shape, out: &mut String) {
    match shape {
        egui::Shape::Text(text) => {
            out.push_str(text.galley.text());
            out.push('\n');
        }
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect_text(shape, out)),
        _ => {}
    }
}

#[test]
fn preview_reserves_chart_height_and_requests_prepare() {
    let markdown = "```chart\n{\"height\": 200}\n```\n\nAfter.\n".to_string();
    let blocks = markdown_preview::parse(&markdown);
    let mut charts = MarkdownCharts::default();
    charts.sync(&blocks);
    let id = charts.ids()[0];

    let (metrics, commands, text) = render_once(&blocks, &mut charts);
    let height = metrics.block_bottoms[0] - metrics.block_tops[0];
    let chrome = CHART_HEADER_HEIGHT + 8.0 + f32::from(CHART_BLOCK_PADDING) * 2.0;
    assert!(height >= 200.0 + chrome, "chart block height {height}");
    // 内容区高度严格跟随 spec `height`：其余部分（标题栏、边距、块间距）是固定的。
    let taller = markdown_preview::parse(&markdown.replace("200", "450"));
    let mut taller_charts = MarkdownCharts::default();
    taller_charts.sync(&taller);
    let (taller_metrics, _, _) = render_once(&taller, &mut taller_charts);
    let taller_height = taller_metrics.block_bottoms[0] - taller_metrics.block_tops[0];
    assert_eq!(taller_height - height, 250.0);
    assert_eq!(
        commands,
        vec![(
            id,
            MarkdownChartCommand::Prepare {
                background: Arc::from(background_hex(theme::bg_for(theme::ThemeMode::Light)))
            }
        )]
    );
    assert!(text.contains("preparing…"), "{text}");
    assert!(text.contains("Source") && text.contains("Copy"), "{text}");
}

#[test]
fn preview_shows_spec_errors_inline() {
    let blocks = markdown_preview::parse(&chart_markdown("[1, 2]"));
    let mut charts = MarkdownCharts::default();
    charts.sync(&blocks);
    let light: Arc<str> = Arc::from(background_hex(theme::bg_for(theme::ThemeMode::Light)));
    let id = charts.ids()[0];
    let source = charts.begin_prepare(id, &light).unwrap();
    charts.apply_prepared(id, &light, PreparedChart::build(&source, &light));

    let (_, commands, text) = render_once(&blocks, &mut charts);
    assert!(commands.is_empty(), "{commands:?}");
    assert!(text.contains("spec error"), "{text}");
    assert!(
        text.contains("✗ chart spec must be a JSON object"),
        "{text}"
    );
}

#[test]
fn preview_paints_prepared_chart_with_eguichart() {
    let blocks = markdown_preview::parse(&chart_markdown(BAR));
    let mut charts = MarkdownCharts::default();
    charts.sync(&blocks);
    let light: Arc<str> = Arc::from(background_hex(theme::bg_for(theme::ThemeMode::Light)));
    let id = charts.ids()[0];
    let source = charts.begin_prepare(id, &light).unwrap();
    charts.apply_prepared(id, &light, PreparedChart::build(&source, &light));

    let (_, commands, text) = render_once(&blocks, &mut charts);
    assert!(commands.is_empty(), "{commands:?}");
    assert!(!text.contains("chart renderer pending"), "{text}");
    // G2 刻度（d3 ticks 0..2）与类目标签由 eguichart 画出。
    assert!(text.contains("1.5"), "{text}");
}

#[test]
fn preview_without_chart_context_falls_back_to_code_block() {
    let blocks = markdown_preview::parse(&chart_markdown(BAR));
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    let mut output = ctx.run_ui(Default::default(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            markdown_preview::render_blocks_with_heading_offsets(
                ui,
                &blocks,
                600.0,
                theme::ThemeMode::Light,
            );
        });
    });
    output.textures_delta.clear();
    let mut text = String::new();
    for clipped in &output.shapes {
        collect_text(&clipped.shape, &mut text);
    }
    assert!(text.contains("\"type\":\"interval\""), "{text}");
    assert!(!text.contains("preparing…"), "{text}");
}

#[test]
fn source_view_renders_spec_text() {
    let blocks = markdown_preview::parse(&chart_markdown(BAR));
    let mut charts = MarkdownCharts::default();
    charts.sync(&blocks);
    let id = charts.ids()[0];
    charts.apply_command(id, MarkdownChartCommand::ToggleSource);
    let (_, _, text) = render_once(&blocks, &mut charts);
    assert!(text.contains("\"type\":\"interval\""), "{text}");
    assert!(text.contains("Chart"), "{text}");
}

/// 指针停在图表内容区中间滚一次滚轮，返回（预览滚动距离，图表发出的命令）。
fn wheel_over_chart(spec: &str, modifiers: egui::Modifiers) -> (f32, Vec<MarkdownChartCommand>) {
    let mut markdown = String::new();
    for index in 0..10 {
        markdown.push_str(&format!("Paragraph {index}.\n\n"));
    }
    markdown.push_str(&format!("```chart\n{spec}\n```\n\n"));
    for index in 0..40 {
        markdown.push_str(&format!("Tail {index}.\n\n"));
    }
    let blocks = markdown_preview::parse(&markdown);
    let mut charts = MarkdownCharts::default();
    charts.sync(&blocks);
    prepare_all(&mut charts);

    let ctx = egui::Context::default();
    theme::configure(&ctx);
    let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(700.0, 500.0));
    let mut offset = 0.0;
    let mut chart_top = None;
    let mut commands = Vec::new();
    for frame in 0..12 {
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            time: Some(f64::from(frame) * 0.1),
            ..Default::default()
        };
        if frame >= 1 {
            // 指针放在图表内容区中间，然后滚轮向下。
            let pointer = egui::pos2(300.0, chart_top.unwrap_or(250.0) + 150.0);
            input.events.push(egui::Event::PointerMoved(pointer));
        }
        if frame == 2 {
            input.events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -120.0),
                modifiers,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
            });
        }
        let mut output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let output = egui::ScrollArea::vertical()
                    .id_salt("chart-scroll-test")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut chart_ctx =
                            ChartRenderContext::new(&mut charts, theme::ThemeMode::Light);
                        let metrics = markdown_preview::render_blocks_with_metrics(
                            ui,
                            &blocks,
                            600.0,
                            theme::ThemeMode::Light,
                            Some(&mut chart_ctx),
                        );
                        commands.extend(chart_ctx.finish().0.into_iter().map(|(_, c)| c));
                        let index = blocks
                            .iter()
                            .position(|block| matches!(block, MarkdownBlock::Chart(_)))
                            .unwrap();
                        metrics.block_tops[index]
                    });
                chart_top =
                    Some(output.inner_rect.top() + output.inner - output.state.clamped_offset().y);
                offset = output.state.clamped_offset().y;
            });
        });
        output.textures_delta.clear();
    }
    (offset, commands)
}

/// 可缩放（sliderWheel）的折线图。
const ZOOMABLE: &str = r#"{"type":"line","data":[{"a":1,"b":1},{"a":2,"b":3},{"a":3,"b":2},{"a":4,"b":5}],"encode":{"x":"a","y":"b"},"interaction":{"sliderWheel":true}}"#;

fn zoom_commands(commands: &[MarkdownChartCommand]) -> usize {
    commands
        .iter()
        .filter(|c| {
            matches!(c, MarkdownChartCommand::Apply(actions)
                if actions.iter().any(|a| matches!(a, termchart::Action::ViewportX(..))))
        })
        .count()
}

#[test]
fn wheel_over_chart_area_still_scrolls_preview() {
    let (offset, _) = wheel_over_chart(BAR, egui::Modifiers::NONE);
    assert!(offset > 0.0, "wheel over the chart must scroll the preview");
}

#[test]
fn wheel_over_unfocused_zoomable_chart_scrolls_preview_without_zooming() {
    let (offset, commands) = wheel_over_chart(ZOOMABLE, egui::Modifiers::NONE);
    assert!(offset > 0.0, "unfocused chart must not capture the wheel");
    assert_eq!(zoom_commands(&commands), 0, "{commands:?}");
}

#[test]
fn ctrl_wheel_over_zoomable_chart_zooms() {
    let (_, commands) = wheel_over_chart(ZOOMABLE, egui::Modifiers::CTRL);
    assert!(zoom_commands(&commands) > 0, "{commands:?}");
}
