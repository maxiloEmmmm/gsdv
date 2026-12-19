//! GUI E2E (component): in the NMK view's lower left area a full-width separator parts the
//! "Awaiting reply" list from the manager group below it (M tabs, NMK Settings, K cards); with
//! nothing to show (no question, no document change, no change in progress) there is no list
//! and no extra separator, only the one under the tree.

use egui_kittest::Harness;
use gsdv_core::data::{AppLanguage, WorkflowAgentTargetKind};
use gsdv_core::nmk_canvas::CanvasCache;
use gsdv_core::nmk_model::{NmkRequirement, NmkState};
use gsdv_gui::nmk_canvas::{self, DesktopView, NodeActivity};
use serde_json::json;
use std::path::PathBuf;

/// Shortest painted horizontal line counted as a panel separator; shorter ones are decorations.
const FULL_WIDTH: f32 = 150.0;

/// Two Ns with a question for the user each: one separator lies between the last reply row and the
/// manager bar, and two full-width separators lie above the bar (tree | replies | managers).
/// The same view with no pending items paints only the tree separator above the bar.
///
/// Example: `Awaiting reply 2` … `Question Question 2?` ── `[M1] [NMK Settings]`.
#[test]
fn reply_list_is_parted_from_the_manager_group_only_when_items_are_pending() {
    let requirements = requirements();
    let pending: NmkState = serde_json::from_value(json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "workers": {"k1": {"manager": "m1", "label": "Probe"}},
        "decisions": {
            "d1": {"source_n": "n-ws", "manager": "", "change_id": "", "kind": "user",
                   "question": "Question 1?", "answer": null},
            "d2": {"source_n": "n-a", "manager": "", "change_id": "", "kind": "user",
                   "question": "Question 2?", "answer": null}
        }
    }))
    .expect("ledger");
    let empty: NmkState = serde_json::from_value(json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "workers": {"k1": {"manager": "m1", "label": "Probe"}}
    }))
    .expect("ledger");

    let rows = render(&pending, &requirements);
    let (texts, lines) = (&rows.0, &rows.1);
    let settings = row_rect(texts, |text| text == "NMK Settings");
    let heading = row_rect(texts, |text| text.starts_with("Awaiting reply"));
    let last = texts
        .iter()
        .filter(|(text, _)| text.contains("Question"))
        .map(|(_, rect)| rect.bottom())
        .fold(f32::MIN, f32::max);
    assert!(
        heading.bottom() <= last && last < settings.top(),
        "replies are not above the manager bar: {texts:?}"
    );
    let between: Vec<_> = lines
        .iter()
        .filter(|line| line.y > last && line.y < settings.top())
        .collect();
    assert_eq!(
        between.len(),
        1,
        "one separator between the last reply ({last}) and the manager bar ({settings:?}): \
         {lines:?}"
    );
    assert!(
        between[0].x.min <= heading.left() + 1.0,
        "separator does not span the list: {:?} vs {heading:?}",
        between[0]
    );
    let above = lines.iter().filter(|line| line.y < settings.top()).count();
    assert_eq!(
        above, 2,
        "tree and reply separators above the bar: {lines:?}"
    );

    let rows = render(&empty, &requirements);
    let (texts, lines) = (&rows.0, &rows.1);
    assert!(
        !texts
            .iter()
            .any(|(text, _)| text.starts_with("Awaiting reply")),
        "{texts:?}"
    );
    let settings = row_rect(texts, |text| text == "NMK Settings");
    let above = lines.iter().filter(|line| line.y < settings.top()).count();
    assert_eq!(
        above, 1,
        "only the tree separator above the bar without pending items: {lines:?}"
    );
}

/// A full-width horizontal line painted in the left panel, e.g. `y = 412, x = 8..352`.
#[derive(Debug)]
struct HLine {
    /// Vertical position.
    y: f32,
    /// Horizontal extent.
    x: egui::Rangef,
}

/// Draw the NMK view of `state` and return its painted text rows and full-width horizontal
/// lines. Example: a ledger with two questions -> rows incl. "Awaiting reply", two lines.
fn render(
    state: &NmkState,
    requirements: &[NmkRequirement],
) -> (Vec<(String, egui::Rect)>, Vec<HLine>) {
    let cache = CanvasCache::default();
    let facts = gsdv_core::workspace::nmk::SpecFacts::default();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 900.0))
        .with_accessibility_check(false)
        // The default test fonts lack the tree's status glyphs; layout is what is checked.
        .allow_missing_glyphs()
        .build_ui(|ui| {
            let view = DesktopView {
                active_titles: Default::default(),
                cache: &cache,
                state,
                startup: None,
                requirements,
                facts: &facts,
                navigation: None,
                selected: None,
                active_manager: "m1",
                language: AppLanguage::English,
                live: &Default::default(),
            };
            let _ = nmk_canvas::show(ui, view, &mut None, |_| NodeActivity::Idle, |_, _| {});
        });
    harness.run_steps(3);
    let mut texts = Vec::new();
    let mut lines = Vec::new();
    for clipped in &harness.output().shapes {
        collect(&clipped.shape, &mut texts, &mut lines);
    }
    (texts, lines)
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

/// The rect of the first painted row matching `wanted`. Example: "NMK Settings" -> its rect.
fn row_rect(rows: &[(String, egui::Rect)], wanted: impl Fn(&str) -> bool) -> egui::Rect {
    rows.iter()
        .find(|(row, _)| wanted(row))
        .unwrap_or_else(|| panic!("row not painted: {rows:?}"))
        .1
}

/// Walk nested shapes, keeping text rows and horizontal lines at least `FULL_WIDTH` long.
/// Example: `Shape::Vec([Text, LineSegment])` -> one row, one line.
fn collect(shape: &egui::Shape, texts: &mut Vec<(String, egui::Rect)>, lines: &mut Vec<HLine>) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, texts, lines)),
        egui::Shape::Text(text) => {
            for placed in &text.galley.rows {
                texts.push((
                    placed.row.text().trim_end().to_owned(),
                    placed.rect().translate(text.pos.to_vec2()),
                ));
            }
        }
        egui::Shape::LineSegment { points: [a, b], .. }
            if a.y == b.y && (a.x - b.x).abs() >= FULL_WIDTH =>
        {
            lines.push(HLine {
                y: a.y,
                x: egui::Rangef::new(a.x.min(b.x), a.x.max(b.x)),
            });
        }
        _ => {}
    }
}
