//! GUI E2E (component): a stall (open work nothing moves) offers [Restart] in the NMK reply
//! area; it asks the app to restart the agent work is stuck on.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gsdv_core::data::{AppLanguage, WorkflowAgentTargetKind};
use gsdv_core::nmk_canvas::{CanvasCache, NmkCanvasAction};
use gsdv_core::nmk_model::{NmkRequirement, NmkState};
use gsdv_core::nmk_stall::{NmkStall, StallCause};
use gsdv_gui::nmk_canvas::{self, DesktopView, NodeActivity};
use serde_json::json;
use std::cell::RefCell;
use std::path::PathBuf;

/// m1 stopped by the breaker with 6 messages and 5 open changes waiting: [Restart] in
/// 「Progress」 returns `Restart("m1")`.
///
/// Example: click [Restart] -> `Some(Restart("m1"))`.
#[test]
fn stall_restart_restarts_its_agent() {
    let requirements = requirements();
    let change = |source: &str| {
        json!({"source_n": source, "manager": "m1", "kind": "development", "text": "work",
               "workers": [], "results": {}})
    };
    let mut state: NmkState = serde_json::from_value(json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "changes": {"c1": change("n-a"), "c2": change("n-a"), "c3": change("n-a"),
                    "c4": change("n-a"), "c5": change("n-a")}
    }))
    .expect("ledger");
    state.stalls = vec![NmkStall {
        agent: Some("m1".into()),
        label: "M1".into(),
        cause: StallCause::Breaker("3 turns in a row without new input or a new command".into()),
        mails: 6,
        changes: 5,
        since: 0,
    }];
    let cache = CanvasCache::default();
    let facts = gsdv_core::workspace::nmk::SpecFacts::default();
    let clicked: RefCell<Option<NmkCanvasAction>> = RefCell::new(None);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 900.0))
        .with_accessibility_check(false)
        // The default test fonts lack the tree's status glyphs.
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
                live: &Default::default(),
            };
            if let Some(action) =
                nmk_canvas::show(ui, view, &mut None, |_| NodeActivity::Idle, |_, _| {})
            {
                *clicked.borrow_mut() = Some(action);
            }
        });
    harness.run_steps(3);
    harness.get_by_label("Progress").click();
    harness.run_steps(3);
    harness.get_by_label("[Restart]").click();
    harness.run_steps(2);
    let action = clicked.borrow_mut().take();
    assert!(
        matches!(&action, Some(NmkCanvasAction::Restart(agent)) if agent == "m1"),
        "[Restart] did not ask to restart m1: {action:?}"
    );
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
