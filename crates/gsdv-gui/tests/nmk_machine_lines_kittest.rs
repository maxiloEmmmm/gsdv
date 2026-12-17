//! GUI E2E (component): the test machines lead the NMK reply area's 「Progress」 tab as in the
//! TUI: a 「Test environment」 heading, per machine its name and deployed builds, and under it
//! who uses or waits, in the warning color while a K waits.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gsdv_core::data::{AppLanguage, WorkflowAgentTargetKind};
use gsdv_core::nmk_canvas::CanvasCache;
use gsdv_core::nmk_model::{NmkRequirement, NmkState};
use gsdv_gui::nmk_canvas::{self, DesktopView, NodeActivity};
use serde_json::json;
use std::path::PathBuf;

/// lab1 deploys for k5 (2 minutes, 1 waiting), lab2 holds k3's build: 「Progress」 shows
/// 「Test environment」, 「lab1 · svc 3f2a1b4」 over 「Deploying · for 2 min · blocks 1」 in the
/// warning color, 「lab2 · svc 77aa01c」 over 「Ready · k3 using」 (not the warning color), all
/// above the change lines.
///
/// Example: `lab1 · svc 3f2a1b4` / `Deploying · for 2 min · blocks 1`.
#[test]
fn progress_tab_shows_machine_lines_above_changes() {
    let requirements = requirements();
    let now = gsdv_core::file_sink::now_ms();
    let since = now - 150_000;
    let component = |commit: &str| {
        json!({"svc": {"repo": "svc", "deploy": "make deploy", "probe": "cat REV", "by": "k1",
                       "seen": {"commit": commit, "at": since}}})
    };
    let state: NmkState = serde_json::from_value(json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "changes": {"c1": {"source_n": "n-a", "manager": "m1", "kind": "development",
                           "text": "work", "workers": [], "results": {}}},
        "envs": {"machines": {
            "lab1": {"components": component("3f2a1b4c5d6e7f8091a2b3c4d5e6f708192a3b4c"),
                     "uses": [{"agent": "k5", "change": "c1", "plan": 0, "since": since}],
                     "deploy": {"repo": "svc", "changes": ["c1"], "since": since, "attempt": 7}},
            "lab2": {"components": component("77aa01c5d6e7f8091a2b3c4d5e6f708192a3b4c5"),
                     "uses": [{"agent": "k3", "change": "c1", "plan": 0, "granted": true,
                               "since": since}]}
        }}
    }))
    .expect("ledger");
    let cache = CanvasCache::default();
    let facts = gsdv_core::workspace::nmk::SpecFacts::default();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 900.0))
        .with_accessibility_check(false)
        // The default test fonts lack the tree's status glyphs; the laid-out text is checked.
        .allow_missing_glyphs()
        .build_ui(|ui| {
            let view = DesktopView {
                active_titles: Default::default(),
                cache: &cache,
                state: &state,
                startup: None,
                requirements: &requirements,
                facts: &facts,
                navigation: None,
                selected: None,
                active_manager: "m1",
                language: AppLanguage::English,
            };
            nmk_canvas::show(ui, view, &mut None, |_| NodeActivity::Idle, |_, _| {});
        });
    harness.run_steps(3);
    harness.get_by_label("Progress").click();
    harness.run_steps(3);
    let rows = painted_rows(&harness);
    let warn = harness.ctx.global_style().visuals.warn_fg_color;
    let heading = row(&rows, "Test environment");
    let lab1 = row(&rows, "lab1 · svc 3f2a1b4");
    let deploying = row(&rows, "Deploying · for 2 min · blocks 1");
    let lab2 = row(&rows, "lab2 · svc 77aa01c");
    let ready = row(&rows, "Ready · k3 using");
    let change = rows
        .iter()
        .find(|(text, _, _)| text.starts_with("c1 "))
        .unwrap_or_else(|| panic!("no change line: {rows:?}"));
    assert!(
        heading.1.bottom() <= lab1.1.top()
            && lab1.1.bottom() <= deploying.1.top()
            && deploying.1.bottom() <= lab2.1.top()
            && lab2.1.bottom() <= ready.1.top()
            && ready.1.bottom() <= change.1.top(),
        "machine lines are not in order above the changes: {rows:?}"
    );
    assert_eq!(
        deploying.2, warn,
        "a waiting machine is not in the warning color"
    );
    assert_ne!(ready.2, warn, "a ready machine is in the warning color");
}

/// The workspace N and one repo N under it. Example: "n-a" is the repo N "alpha".
fn requirements() -> Vec<NmkRequirement> {
    use WorkflowAgentTargetKind::*;
    [
        ("n-ws", "ws", Workspace, None),
        ("n-a", "alpha", Repo, Some("n-ws")),
    ]
    .into_iter()
    .map(|(id, label, kind, parent)| NmkRequirement {
        id: id.to_owned(),
        label: label.to_owned(),
        kind,
        parent: parent.map(str::to_owned),
        path: label.to_owned(),
        document: PathBuf::new(),
        repo: PathBuf::new(),
        repo_document: PathBuf::new(),
        spec_id: String::new(),
        step_path: None,
        has_children: true,
        completed: false,
    })
    .collect()
}

/// The painted row whose text is `wanted`. Example: "Test environment" -> (text, rect, color).
fn row<'a>(
    rows: &'a [(String, egui::Rect, egui::Color32)],
    wanted: &str,
) -> &'a (String, egui::Rect, egui::Color32) {
    rows.iter()
        .find(|(text, _, _)| text == wanted)
        .unwrap_or_else(|| panic!("{wanted:?} not painted: {rows:?}"))
}

/// Every painted text row with its rect and first section color, trimmed.
/// Example: ("Progress", rect, color).
fn painted_rows(harness: &Harness<'_>) -> Vec<(String, egui::Rect, egui::Color32)> {
    let mut rows = Vec::new();
    for clipped in &harness.output().shapes {
        collect(&clipped.shape, &mut rows);
    }
    rows
}

/// Walk nested shapes, keeping text rows. Example: `Shape::Vec([Text])` -> one row.
fn collect(shape: &egui::Shape, rows: &mut Vec<(String, egui::Rect, egui::Color32)>) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, rows)),
        egui::Shape::Text(text) => {
            let color = text
                .galley
                .job
                .sections
                .first()
                .map_or(text.fallback_color, |section| section.format.color);
            for placed in &text.galley.rows {
                rows.push((
                    placed.row.text().trim().to_owned(),
                    placed.rect().translate(text.pos.to_vec2()),
                    color,
                ));
            }
        }
        _ => {}
    }
}
