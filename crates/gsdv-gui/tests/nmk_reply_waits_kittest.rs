//! GUI E2E (component): each "Awaiting reply" row says how long its N's oldest question to the
//! user has waited and what waits on it, derived from the one wait graph; the hover lists every
//! question with its ID, age and the whole list of what waits on it.

use egui_kittest::Harness;
use gsdv_core::data::{AppLanguage, WorkflowAgentTargetKind};
use gsdv_core::nmk_canvas::CanvasCache;
use gsdv_core::nmk_model::{NmkRequirement, NmkState};
use gsdv_gui::nmk_canvas::{self, DesktopView, NodeActivity};
use serde_json::json;
use std::path::PathBuf;

/// d1, Alpha's question to the user 10 hours ago, holds up c2, c3 and c4 (M's holds waiting for
/// it): Alpha's row reads "Alpha  · 已等 10 小时  (1)" over "问题 Alpha 的超时取多少？  d1 → 挡住
/// c2、c3 等 3 项"; hovering it shows "d1 · … · 已等 10 小时 · d1 → 挡住 c2、c3、c4". The held
/// changes' Ns have no row.
///
/// Example: rows `Alpha  · 已等 10 小时  (1)` and, on hover, `d1 → 挡住 c2、c3、c4`.
#[test]
fn reply_row_shows_age_and_what_waits_on_its_items() {
    let requirements = requirements();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_millis() as u64;
    let asked = now - (10 * 60 + 5) * 60_000;
    let held = |source: &str, id: u64| {
        json!({"source_n": source, "manager": "m1", "kind": "development", "text": "work",
               "workers": [], "results": {},
               "blocks": [{"id": id, "action": "land", "reason": "等 Alpha 的超时", "since": now,
                           "waits_for": [{"decision": "d1"}]}]})
    };
    let state: NmkState = serde_json::from_value(json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "changes": {
            "c1": {"source_n": "n-alpha", "manager": "m1", "kind": "development", "text": "work",
                   "workers": [], "results": {}},
            "c2": held("n-bravo", 11),
            "c3": held("n-charlie", 12),
            "c4": held("n-delta", 13)
        },
        "decisions": {
            "d1": {"source_n": "n-alpha", "manager": "", "change_id": "", "kind": "user",
                   "question": "Alpha 的超时取多少？", "answer": null, "at": asked}
        }
    }))
    .expect("ledger");
    let cache = CanvasCache::default();
    let facts = gsdv_core::workspace::nmk::SpecFacts::default();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 900.0))
        .with_accessibility_check(false)
        // The default test fonts have no CJK glyphs; the laid-out text is what is checked.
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
                language: AppLanguage::Chinese,
                live: &Default::default(),
            };
            let _ = nmk_canvas::show(ui, view, &mut None, |_| NodeActivity::Idle, |_, _| {});
        });
    harness.run_steps(3);
    let rows = painted_rows(&harness);
    let title = "Alpha  · 已等 10 小时  (1)";
    let detail = "问题 Alpha 的超时取多少？  d1 → 挡住 c2、c3 等 3 项";
    for row in [title, detail] {
        assert!(
            rows.iter().any(|(text, _)| text == row),
            "no reply row {row:?}: {rows:?}"
        );
    }
    for held in ["Bravo", "Charlie", "Delta"] {
        assert!(
            !rows
                .iter()
                .any(|(text, _)| text.starts_with(&format!("{held}  "))),
            "a held change's N has a row: {rows:?}"
        );
    }
    let full = "d1 · Alpha 的超时取多少？ · 已等 10 小时 · d1 → 挡住 c2、c3、c4";
    assert!(!rows.iter().any(|(text, _)| text == full), "{rows:?}");
    harness.hover_at(row_rect(&rows, detail).center());
    harness.run_steps(4);
    let rows = painted_rows(&harness);
    assert!(
        rows.iter().any(|(text, _)| text == full),
        "hover lacks the whole blocks list: {rows:?}"
    );
}

/// A repository with one task holding steps Alpha … Delta. Example: step `n-alpha` has the
/// path "app / 重构 / flow / Alpha".
fn requirements() -> Vec<NmkRequirement> {
    use WorkflowAgentTargetKind::*;
    let mut out = vec![
        node("n-ws", "ws", Workspace, None, "workspace"),
        node("n-app", "app", Repo, Some("n-ws"), "app"),
        node("n-app-p", "重构", Project, Some("n-app"), "app / 重构"),
        node(
            "n-app-p-t",
            "flow",
            Task,
            Some("n-app-p"),
            "app / 重构 / flow",
        ),
    ];
    for name in ["Alpha", "Bravo", "Charlie", "Delta"] {
        let id = format!("n-{}", name.to_lowercase());
        let path = format!("app / 重构 / flow / {name}");
        out.push(node(&id, name, Step, Some("n-app-p-t"), &path));
    }
    out
}

/// One projected node. Example: node("n-app", "app", Repo, Some("n-ws"), "app").
fn node(
    id: &str,
    label: &str,
    kind: WorkflowAgentTargetKind,
    parent: Option<&str>,
    path: &str,
) -> NmkRequirement {
    NmkRequirement {
        id: id.to_owned(),
        label: label.to_owned(),
        kind,
        parent: parent.map(str::to_owned),
        path: path.to_owned(),
        document: PathBuf::new(),
        repo: PathBuf::new(),
        repo_document: PathBuf::new(),
        spec_id: String::new(),
        step_path: None,
        has_children: kind != WorkflowAgentTargetKind::Step,
        completed: false,
    }
}

/// The rect of a painted row with exactly this text. Example: a reply title -> its row rect.
fn row_rect(rows: &[(String, egui::Rect)], text: &str) -> egui::Rect {
    rows.iter()
        .find(|(row, _)| row == text)
        .unwrap_or_else(|| panic!("no row {text:?}: {rows:?}"))
        .1
}

/// Painted text rows of the last frame with their rects.
///
/// Example: a reply -> `[("Alpha  · 已等 10 小时  (1)", rect), ("问题 d1  …", rect)]`.
fn painted_rows(harness: &Harness<'_>) -> Vec<(String, egui::Rect)> {
    let mut out = Vec::new();
    for clipped in &harness.output().shapes {
        collect(&clipped.shape, &mut out);
    }
    out
}

/// Walk nested shapes and keep each laid-out text row, plus the whole text of a wrapped galley
/// (a tooltip may wrap). Example: `Shape::Vec([Text])` -> rows.
fn collect(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, out)),
        egui::Shape::Text(text) => {
            if text.galley.rows.len() > 1 {
                out.push((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                ));
            }
            for placed in &text.galley.rows {
                out.push((
                    placed.row.text().trim_end().to_owned(),
                    placed.rect().translate(text.pos.to_vec2()),
                ));
            }
        }
        _ => {}
    }
}
