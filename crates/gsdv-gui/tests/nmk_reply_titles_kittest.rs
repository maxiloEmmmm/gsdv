//! GUI E2E (component): the NMK "Awaiting reply" list names each N by its node and only the
//! ancestors that tell it apart from same-named Ns (two clones with the same project and task
//! names), keeps a node label holding " / " whole, names the workspace N as the tree does
//! ("Workspace <dir>", apart from a repo of the same name), cuts a title that does not fit at its
//! start, and shows the full path on hover.

use egui_kittest::Harness;
use gsdv_core::data::{AppLanguage, WorkflowAgentTargetKind};
use gsdv_core::nmk_canvas::CanvasCache;
use gsdv_core::nmk_model::{NmkRequirement, NmkState};
use gsdv_gui::nmk_canvas::{self, DesktopView, NodeActivity};
use serde_json::json;
use std::path::PathBuf;

/// A lone step whose name fits the wide list but not the narrow one.
const LONG: &str = "regenerate-all-thumbnails-after-resume";
/// A lone step whose label holds the path separator.
const SLASHED: &str = "输入 / 输出格式";

/// Wide list: lone step -> its name (a label "输入 / 输出格式" stays whole), the workspace N of
/// a directory named like the repo "ws" -> "Workspace ws" and that repo N -> "ws", the same
/// step in two repos -> "repo / … / 解析配置", the same step in two
/// tasks -> "task / 验收用例"; hovering an
/// abbreviated title (any step, it drops its ancestors) shows its full path, the workspace N's
/// title shows none. Narrow list: the long lone title reads "…" plus its end
/// and its hover shows the full path.
///
/// Example: rows `zettos-task / … / 解析配置  (1)` and, on hover,
/// `zettos-task / task重构 / task-api / 解析配置`.
#[test]
fn reply_titles_disambiguate_same_named_steps_and_show_full_path_on_hover() {
    let requirements = requirements();
    let state: NmkState = serde_json::from_value(json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "decisions": {
            "d1": decision("n-z-p-api-s1", 1),
            "d2": decision("n-t-p-api-s1", 2),
            "d3": decision("n-z-p-api-s2", 3),
            "d4": decision("n-z-p-app-s3", 4),
            "d5": decision("n-t-p-api-s2", 5),
            "d6": decision("n-ws", 6),
            "d7": decision("n-w", 7),
            "d8": decision("n-z-p-app-s4", 8)
        }
    }))
    .expect("ledger");
    let cache = CanvasCache::default();
    let facts = gsdv_core::workspace::nmk::SpecFacts::default();
    let build = |width: f32| {
        Harness::builder()
            // Tall enough that all eight reply rows fit the list without scrolling.
            .with_size(egui::vec2(width, 1400.0))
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
                };
                let _ = nmk_canvas::show(ui, view, |_| NodeActivity::Idle, |_, _| {});
            })
    };

    let mut wide = build(1200.0);
    wide.run_steps(3);
    let rows = painted_rows(&wide);
    for title in [
        "zettos-task / … / 解析配置",
        "thumb-assets / … / 解析配置",
        "task-api / 验收用例",
        "task-app / 验收用例",
        LONG,
        "Workspace ws",
        "ws",
        SLASHED,
    ] {
        let row = format!("{title}  (1)");
        assert!(
            rows.iter().any(|(text, _)| *text == row),
            "no reply row {row:?}: {rows:?}"
        );
    }
    let full = "zettos-task / task重构 / task-api / 解析配置";
    assert!(!rows.iter().any(|(text, _)| text == full), "{rows:?}");
    let abbreviated = row_rect(&rows, "zettos-task / … / 解析配置  (1)");
    wide.hover_at(abbreviated.center());
    wide.run_steps(4);
    let rows = painted_rows(&wide);
    assert!(
        rows.iter().any(|(text, _)| text == full),
        "hover lacks the full path: {rows:?}"
    );
    // A lone step drops its ancestors too, so it tells where it lives.
    let long_full = format!("thumb-assets / task重构 / task-api / {LONG}");
    wide.hover_at(row_rect(&rows, &format!("{LONG}  (1)")).center());
    wide.run_steps(4);
    let rows = painted_rows(&wide);
    assert!(rows.iter().any(|(text, _)| *text == long_full), "{rows:?}");
    // A label holding " / " is one segment: its tip is its ancestry plus the whole label.
    let slashed_full = format!("zettos-task / task重构 / task-app / {SLASHED}");
    wide.hover_at(row_rect(&rows, &format!("{SLASHED}  (1)")).center());
    wide.run_steps(4);
    let rows = painted_rows(&wide);
    assert!(
        rows.iter().any(|(text, _)| *text == slashed_full),
        "{rows:?}"
    );
    // The workspace N's title is its whole name: no tip.
    wide.hover_at(row_rect(&rows, "Workspace ws  (1)").center());
    wide.run_steps(4);
    let rows = painted_rows(&wide);
    assert!(
        !rows.iter().any(|(text, _)| text == "Workspace ws"),
        "{rows:?}"
    );

    let mut narrow = build(500.0);
    narrow.run_steps(3);
    let rows = painted_rows(&narrow);
    let (cut, rect) = rows
        .iter()
        .find(|(text, _)| {
            text.strip_suffix("  (1)")
                .and_then(|title| title.strip_prefix('…'))
                .is_some_and(|tail| tail.len() > 3 && LONG.ends_with(tail))
        })
        .unwrap_or_else(|| panic!("long title not cut at its start: {rows:?}"));
    assert_ne!(cut, &format!("{LONG}  (1)"));
    narrow.hover_at(rect.center());
    narrow.run_steps(4);
    let rows = painted_rows(&narrow);
    assert!(
        rows.iter().any(|(text, _)| *text == long_full),
        "hover over {cut:?} lacks the full path: {rows:?}"
    );
}

/// Ledger JSON of a pending question from `source`, e.g. ("n-ws", 6) -> question "Question 6?".
fn decision(source: &str, number: u32) -> serde_json::Value {
    json!({"source_n": source, "manager": "m1", "change_id": format!("c{number}"),
           "question": format!("Question {number}?"), "answer": null})
}

/// Two clones with the same project and task names under the workspace N. Example: the step
/// `n-z-p-api-s1` has the path "zettos-task / task重构 / task-api / 解析配置".
fn requirements() -> Vec<NmkRequirement> {
    use WorkflowAgentTargetKind::*;
    // The workspace directory is named like the repo "ws" (a repo N with no parts).
    let mut out = vec![
        node("n-ws", "ws", Workspace, None, "workspace"),
        node("n-w", "ws", Repo, Some("n-ws"), "ws"),
    ];
    for (repo, name, steps) in [
        (
            "n-z",
            "zettos-task",
            vec![
                ("api", "s1", "解析配置"),
                ("api", "s2", "验收用例"),
                ("app", "s3", "验收用例"),
                ("app", "s4", SLASHED),
            ],
        ),
        (
            "n-t",
            "thumb-assets",
            vec![("api", "s1", "解析配置"), ("api", "s2", LONG)],
        ),
    ] {
        out.push(node(repo, name, Repo, Some("n-ws"), name));
        let project = format!("{repo}-p");
        let project_path = format!("{name} / task重构");
        out.push(node(
            &project,
            "task重构",
            Project,
            Some(repo),
            &project_path,
        ));
        let mut tasks: Vec<&str> = steps.iter().map(|(task, _, _)| *task).collect();
        tasks.dedup();
        for task in tasks {
            let task_id = format!("{project}-{task}");
            let label = format!("task-{task}");
            let task_path = format!("{project_path} / {label}");
            out.push(node(&task_id, &label, Task, Some(&project), &task_path));
            for (_, step, title) in steps.iter().filter(|(owner, _, _)| *owner == task) {
                out.push(node(
                    &format!("{task_id}-{step}"),
                    title,
                    Step,
                    Some(&task_id),
                    &format!("{task_path} / {title}"),
                ));
            }
        }
    }
    out
}

/// One projected node. Example: node("n-z", "zettos-task", Repo, Some("n-ws"), "zettos-task").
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
/// Example: a reply -> `[("Workspace ws  (1)", rect), ("d6  Question 6?", rect)]`.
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
