//! GUI E2E (component): the NMK canvas paints each K card's warning line — provider retry
//! (O-21), undelivered (O-29), worktree wait (O-47) and a hold waiting for a decision (O-53) —
//! from the ledger and the node activity.

use egui_kittest::Harness;
use gsdv_core::data::AppLanguage;
use gsdv_core::nmk_canvas::CanvasCache;
use gsdv_core::nmk_model::NmkState;
use gsdv_gui::nmk_canvas::{self, DesktopView, NodeActivity};
use serde_json::json;

/// Status the core reports for a K whose last turn failed with 429 (see `codex_turns`).
const RETRY: &str = "provider 繁忙，600 秒后重试（第 1 次）：429 Too Many Requests";
/// Status of a K queued for the only worktree.
const WAIT: &str = "等 worktree：前面 0 个";
/// Status of a K held by `depend d24` that keeps its worktree (see `hold_wait_status`).
const DECISION: &str = "等 d24";

/// Draw the manager group of m1 with four K: k1 failed a turn with 429, k2 idles on an
/// undelivered assignment, k3 waits for a worktree, k4 waits for decision d24; a busy flag
/// never hides a provider retry.
///
/// Example: cards read `K1 Probe` / `provider 繁忙…`, `K2 Quiet` / `空闲 · 未交付`,
/// `K3 Queue` / `等 worktree：前面 0 个`, `K4 Decide` / `等 d24`.
#[test]
fn k_cards_show_provider_retry_undelivered_and_worktree_wait() {
    let state: NmkState = serde_json::from_value(json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "workers": {
            "k1": {"manager": "m1", "label": "Probe"},
            "k2": {"manager": "m1", "label": "Quiet"},
            "k3": {"manager": "m1", "label": "Queue"},
            "k4": {"manager": "m1", "label": "Decide"}
        }
    }))
    .expect("ledger");
    let cache = CanvasCache::default();
    let facts = gsdv_core::workspace::nmk::SpecFacts::default();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 800.0))
        .with_accessibility_check(false)
        // The default test fonts have no CJK glyphs; the laid-out text is what is checked.
        .allow_missing_glyphs()
        .build_ui(|ui| {
            let view = DesktopView {
                active_titles: Default::default(),
                cache: &cache,
                state: &state,
                startup: None,
                requirements: &[],
                facts: &facts,
                navigation: None,
                selected: None,
                active_manager: "m1",
                language: AppLanguage::English,
            };
            let activity = |id: &str| match id {
                // A running turn and a retry at once: the retry is what the user must see.
                "k1" => NodeActivity::of(true, Some(RETRY), None, false),
                "k2" => NodeActivity::of(false, None, None, true),
                "k3" => NodeActivity::of(false, None, Some(WAIT), false),
                // Waiting for a decision wins over the undelivered mark.
                "k4" => NodeActivity::of(false, None, Some(DECISION), true),
                _ => NodeActivity::Idle,
            };
            let _ = nmk_canvas::show(ui, view, &mut None, activity, |_, _| {});
        });
    harness.run_steps(3);

    let rows = painted_rows(&harness);
    for (title, status) in [
        ("K1 Probe", "provider 繁忙"),
        ("K2 Quiet", "空闲 · 未交付"),
        ("K3 Queue", WAIT),
        ("K4 Decide", DECISION),
    ] {
        let card = rows
            .iter()
            .find(|(text, _)| text.trim() == title)
            .unwrap_or_else(|| panic!("no card titled {title}: {rows:?}"))
            .1;
        // The warning is the card's second line: just below the title, left-aligned with it.
        let line = rows.iter().find(|(text, rect)| {
            text.contains(status)
                && (rect.center().y - card.center().y).abs() < 32.0
                && rect.center().y > card.center().y
                && (rect.left() - card.left()).abs() < 4.0
        });
        assert!(line.is_some(), "card {title} lacks {status:?}: {rows:?}");
    }
}

/// Painted text rows of the last frame with their rects.
///
/// Example: a K card -> `[("K1 Probe", rect), ("provider 繁忙，600 秒…", rect)]`.
fn painted_rows(harness: &Harness<'_>) -> Vec<(String, egui::Rect)> {
    let mut out = Vec::new();
    for clipped in &harness.output().shapes {
        collect(&clipped.shape, &mut out);
    }
    out
}

/// Walk nested shapes and keep each laid-out text row. Example: `Shape::Vec([Text])` -> rows.
fn collect(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, out)),
        egui::Shape::Text(text) => {
            for placed in &text.galley.rows {
                out.push((
                    placed.row.text(),
                    placed.rect().translate(text.pos.to_vec2()),
                ));
            }
        }
        _ => {}
    }
}
