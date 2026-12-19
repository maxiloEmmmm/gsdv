//! GUI E2E (component): the NMK canvas paints each K card's warning line — provider retry
//! (O-21), undelivered (O-29), worktree wait (O-47) and a hold waiting for a decision (O-53) —
//! from the ledger and the node activity; a K on a change names it on its card. The 「Progress」
//! tab draws the board from the ledger and the runtime's busy/idle facts: 在动, the 卡住 forest
//! (each root with every change waiting on it, indented per hop), 没人管, then 等你.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gsdv_core::data::{AppLanguage, WorkflowAgentTargetKind};
use gsdv_core::nmk_board::Live;
use gsdv_core::nmk_canvas::CanvasCache;
use gsdv_core::nmk_model::{NmkRequirement, NmkState};
use gsdv_gui::nmk_canvas::{self, DesktopView, NodeActivity};
use serde_json::json;
use std::path::PathBuf;

/// Status the core reports for a K whose last turn failed with 429 (see `codex_turns`).
const RETRY: &str = "provider 繁忙，600 秒后重试（第 1 次）：429 Too Many Requests";
/// Status of a K queued for the only worktree.
const WAIT: &str = "等 worktree：前面 0 个";
/// Status of a K held by `depend d24` that keeps its worktree (see `nmk_wait_status`).
const DECISION: &str = "等 d24";

/// Draw the manager group of m1: k1 failed a turn with 429, k2 idles on an undelivered
/// assignment, k3 waits for a worktree, k4 waits for decision d24 (a busy flag never hides a
/// provider retry); k6 works on Env setup c24. Then open Progress on a board of: Search c50
/// with k12 in a turn (moving); Env setup c24 with idle k6, blocking Task center c14 (k7 held
/// on it), App catalog c18 (k8 held on it) and Report c9 (k9 held on c14: two hops); Metadata
/// dir c30 with k5 in a turn, blocking Download service c2 (k10 held on it); Export c40 with
/// nobody; Env setup's question to the user.
///
/// Example: cards read `K1 Probe` / `provider 繁忙…`, `K6 Setup` / `Env setup c24`; Progress
/// reads "Moving", "Search c50 · k12 working", "Stuck", "Env setup c24 · k6 idle · blocks 3",
/// "├ Task center c14 · k7 waiting on it", "  └ Report c9 · k9 waiting on it", …, "Unattended",
/// "Export c40 · nobody on it（Waiting for a K）", "Waiting for you".
#[test]
fn k_cards_show_provider_retry_undelivered_and_worktree_wait() {
    let requirements = requirements();
    // A change of step `node` assigned to `workers`, held by `waits` (K -> change it waits on).
    let change = |node: &str, workers: &[&str], waits: &[(&str, &str)]| {
        let blocks: Vec<_> = waits
            .iter()
            .enumerate()
            .map(|(at, (worker, on))| {
                json!({"id": 100 + at, "action": {"work": {"agent": worker}}, "reason": "",
                       "since": 1, "waits_for": [{"change": on}]})
            })
            .collect();
        json!({"source_n": node, "node": node, "manager": "m1", "kind": "development",
               "text": "work", "workers": workers, "results": {}, "blocks": blocks})
    };
    let state: NmkState = serde_json::from_value(json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "workers": {
            "k1": {"manager": "m1", "label": "Probe"},
            "k2": {"manager": "m1", "label": "Quiet"},
            "k3": {"manager": "m1", "label": "Queue"},
            "k4": {"manager": "m1", "label": "Decide"},
            "k5": {"manager": "m1", "label": "Meta"},
            "k6": {"manager": "m1", "label": "Setup"},
            "k7": {"manager": "m1", "label": "Tasks"},
            "k8": {"manager": "m1", "label": "Apps"},
            "k9": {"manager": "m1", "label": "Report"},
            "k10": {"manager": "m1", "label": "Download"},
            "k12": {"manager": "m1", "label": "Search"}
        },
        "changes": {
            "c2": change("n-dl", &["k10"], &[("k10", "c30")]),
            "c9": change("n-report", &["k9"], &[("k9", "c14")]),
            "c14": change("n-tasks", &["k7"], &[("k7", "c24")]),
            "c18": change("n-apps", &["k8"], &[("k8", "c24")]),
            "c24": change("n-env", &["k6"], &[]),
            "c30": change("n-meta", &["k5"], &[]),
            "c40": change("n-export", &[], &[]),
            "c50": change("n-search", &["k12"], &[])
        },
        "decisions": {
            "d1": {"source_n": "n-env", "manager": "", "change_id": "", "kind": "user",
                   "question": "Skip the header row?", "answer": null, "at": 1}
        }
    }))
    .expect("ledger");
    // k5 and k12 are in a turn, k6 runs between turns; the held Ks are not running.
    let live = Live {
        running: [("k5", true), ("k6", false), ("k12", true)]
            .into_iter()
            .map(|(id, busy)| (id.to_owned(), busy))
            .collect(),
        queued: Default::default(),
    };
    let cache = CanvasCache::default();
    let facts = gsdv_core::workspace::nmk::SpecFacts::default();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1600.0, 1600.0))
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
                language: AppLanguage::English,
                live: &live,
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
        // A K on a change names it on its card.
        ("K6 Setup", "Env setup c24"),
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
    println!("PASS K cards: warnings, and K6 names its change 「Env setup c24」");

    // The board: section headings and rows in this order, each row whole.
    harness.get_by_label("Progress").click();
    harness.run_steps(4);
    let rows = painted_rows(&harness);
    let want = [
        "Moving",
        "Search c50 · k12 working",
        "Stuck",
        "Env setup c24 · k6 idle · blocks 3",
        "├ Task center c14 · k7 waiting on it",
        "  └ Report c9 · k9 waiting on it",
        "└ App catalog c18 · k8 waiting on it",
        "Metadata dir c30 · k5 working · blocks 1",
        "└ Download service c2 · k10 waiting on it",
        "Unattended",
        "Export c40 · nobody on it（Waiting for a K）",
        "Waiting for you",
    ];
    println!(
        "OBSERVED progress:\n{}",
        rows.iter()
            .filter(|(_, rect)| rect.left() < 500.0)
            .map(|(text, _)| text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    let mut last = f32::MIN;
    for line in want {
        let rect = rows
            .iter()
            .find(|(text, _)| text.trim_start() == line.trim_start() && text.ends_with(line))
            .unwrap_or_else(|| panic!("no board row {line:?}"))
            .1;
        assert!(rect.top() > last, "board row {line:?} is out of order");
        last = rect.top();
    }
    // 等你 lists the user's question as in 待确认.
    assert!(
        rows.iter()
            .any(|(text, rect)| text.contains("Skip the header row?") && rect.top() > last),
        "no question under 「Waiting for you」"
    );
    println!(
        "PASS progress board: moving, the stuck forest (two hops), unattended, waiting for you"
    );
    // The hover has the whole row: every K, the N and what waits on it.
    let root = row_rect(&rows, "Env setup c24 · k6 idle · blocks 3");
    harness.hover_at(root.center());
    harness.run_steps(4);
    let rows = painted_rows(&harness);
    for part in [
        "K: k6 idle",
        "N: app / flow / Env setup not running",
        "Blocks: c14、c18、c9",
    ] {
        assert!(
            rows.iter().any(|(text, _)| text == part),
            "the root's hover lacks {part:?}: {rows:?}"
        );
    }
    println!("PASS root hover: K, N and what it blocks");
}

/// The rect of the painted row ending with `line`. Example: "Moving" -> its rect.
fn row_rect(rows: &[(String, egui::Rect)], line: &str) -> egui::Rect {
    rows.iter()
        .find(|(text, _)| text.ends_with(line))
        .unwrap_or_else(|| panic!("no row {line:?}"))
        .1
}

/// One task "flow" of repository "app" holding the board's steps. Example: step `n-env` has the
/// label "Env setup" and the path "app / flow / Env setup".
fn requirements() -> Vec<NmkRequirement> {
    use WorkflowAgentTargetKind::*;
    let mut out = vec![
        node("n-app", "app", Repo, None, "app"),
        node("n-flow", "flow", Task, Some("n-app"), "app / flow"),
    ];
    for (id, label) in [
        ("n-dl", "Download service"),
        ("n-report", "Report"),
        ("n-tasks", "Task center"),
        ("n-apps", "App catalog"),
        ("n-env", "Env setup"),
        ("n-meta", "Metadata dir"),
        ("n-export", "Export"),
        ("n-search", "Search"),
    ] {
        out.push(node(
            id,
            label,
            Step,
            Some("n-flow"),
            &format!("app / flow / {label}"),
        ));
    }
    out
}

/// One projected node. Example: node("n-app", "app", Repo, None, "app").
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
        has_children: false,
        completed: false,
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
