//! 报告布局（`:::: row` / `::: col`）在 TUI 预览中的快照：宽屏并排、窄屏堆叠。
//!
//! 更新快照：`GSDV_UPDATE_SNAPSHOTS=1 cargo test --manifest-path crates/gsdv-tui/Cargo.toml --lib report_layout`。

use super::*;

const EXAMPLE: &str = include_str!("../../../../../examples/report-layout.md");

fn render(width: u16) -> Vec<String> {
    let mut blocks = ChartBlocks::default();
    blocks.sync(EXAMPLE);
    for (id, source) in blocks.take_requests() {
        blocks.apply_built(
            id,
            crate::workspace::chart_block::build_chart(&source, Some("#0b1016")),
        );
    }
    for entry in blocks.blocks.entries.values_mut() {
        entry.enter_pending = false;
    }
    let rect = TuiRect {
        x: 0,
        y: 0,
        width,
        height: 220,
    };
    let mut lines = vec![RenderLine::default(); usize::from(rect.height)];
    let mut hit_regions = Vec::new();
    let mut cache = termframe::markdown::MarkdownCache::default();
    let mut scroll = 0;
    blocks.begin_frame();
    let mut renderer = TuiChartRenderer {
        workbench: "directory",
        charts: &mut blocks,
        viewport_rows: rect.height,
        focused: None,
        hovered: None,
        hit_regions: &mut hit_regions,
        now: Instant::now(),
    };
    termframe::markdown::draw_with(
        &mut lines,
        &mut cache,
        EXAMPLE,
        rect,
        &mut scroll,
        &tui_markdown_palette().to_termframe(),
        &mut renderer,
    );
    let mut out: Vec<String> = lines.iter().map(plain).collect();
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out
}

fn plain(line: &RenderLine) -> String {
    let mut columns: Vec<char> = Vec::new();
    for overlay in &line.overlays {
        let text = termframe::text::ansi_plain_columns(&overlay.text);
        for (offset, ch) in text.chars().enumerate() {
            let x = usize::from(overlay.x) + offset;
            if columns.len() <= x {
                columns.resize(x + 1, ' ');
            }
            columns[x] = ch;
        }
    }
    columns
        .into_iter()
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn check_snapshot(name: &str, rendered: &[String]) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/workspace/tui/snapshots")
        .join(name);
    let actual = rendered.join("\n") + "\n";
    if std::env::var_os("GSDV_UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing snapshot {}", path.display()));
    assert!(
        expected == actual,
        "snapshot {name} differs; rerun with GSDV_UPDATE_SNAPSHOTS=1\n{actual}"
    );
}

#[test]
fn report_layout_wide_places_columns_side_by_side() {
    let rendered = render(140);
    check_snapshot("report_layout_140.txt", &rendered);
    // 两个图表标题出现在同一行（并排）。
    assert!(
        rendered
            .iter()
            .any(|line| line.contains("Tickets closed by team")
                && line.contains("Daily active users")),
        "{rendered:#?}"
    );
}

#[test]
fn report_layout_narrow_stacks_columns() {
    let rendered = render(60);
    check_snapshot("report_layout_60.txt", &rendered);
    let tickets = rendered
        .iter()
        .position(|line| line.contains("Tickets closed by team"))
        .expect("first chart");
    let users = rendered
        .iter()
        .position(|line| line.contains("Daily active users"))
        .expect("second chart");
    assert!(users > tickets, "stacked in document order");
    assert!(rendered.iter().all(|line| line.chars().count() <= 60));
}
