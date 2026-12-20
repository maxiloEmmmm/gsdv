//! GUI E2E (component): the NMK "Awaiting reply" list names each N by its node and only the
//! ancestors that tell it apart from same-named Ns (two clones with the same project and task
//! names), keeps a node label holding " / " whole, names the workspace N as the tree does
//! ("Workspace <dir>", apart from a repo of the same name), cuts a title that does not fit at its
//! start, and shows the full path on hover. Only the user's questions (`ask-user`, M's
//! `block --user` relayed) reach the list: M's questions, reports, requests, deliveries, gsdv's
//! holds, handoffs and old drafts never do. A question row starts with 「问题」, the only run in
//! the primary color, in the light and the dark theme and on the selected row.

#[path = "common/runs.rs"]
mod runs;

use egui::Color32;
use egui_kittest::Harness;
use gsdv_core::data::{AppLanguage, WorkflowAgentTargetKind};
use gsdv_core::nmk_canvas::CanvasCache;
use gsdv_core::nmk_model::{NmkRequirement, NmkState};
use gsdv_gui::nmk_canvas::{self, DesktopView, NodeActivity};
use serde_json::json;
use std::path::PathBuf;

/// A lone step whose name fits the wide list but not the narrow one.
const LONG: &str = "rebuild-all-search-indexes-after-resume";
/// A lone step whose label holds the path separator.
const SLASHED: &str = "输入 / 输出格式";

/// Wide list: lone step -> its name (a label "输入 / 输出格式" stays whole), the workspace N of
/// a directory named like the repo "ws" -> "Workspace ws" and that repo N -> "ws", the same
/// step in two repos -> "repo / … / 读取设置", the same step in two
/// tasks -> "task / 验收用例"; hovering an
/// abbreviated title (any step, it drops its ancestors) shows its full path, the workspace N's
/// title shows none. Narrow list: the long lone title reads "…" plus its end
/// and its hover shows the full path.
///
/// Example: rows `webapp / … / 读取设置  (1)` and, on hover,
/// `webapp / 重构 / 接口 / 读取设置`.
#[test]
fn reply_titles_disambiguate_same_named_steps_and_show_full_path_on_hover() {
    let requirements = requirements();
    let state: NmkState = serde_json::from_value(json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "decisions": {
            "d1": decision("n-a-p-接口-s1", 1),
            "d2": decision("n-f-p-接口-s1", 2),
            "d3": decision("n-a-p-接口-s2", 3),
            "d4": decision("n-a-p-应用-s3", 4),
            "d5": decision("n-f-p-接口-s2", 5),
            "d6": decision("n-ws", 6),
            "d7": decision("n-w", 7),
            "d8": decision("n-a-p-应用-s4", 8)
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
                    live: &Default::default(),
                };
                let _ = nmk_canvas::show(ui, view, &mut None, |_| NodeActivity::Idle, |_, _| {});
            })
    };

    let mut wide = build(1200.0);
    wide.run_steps(3);
    let rows = painted_rows(&wide);
    for title in [
        "webapp / … / 读取设置",
        "webapp-fork / … / 读取设置",
        "接口 / 验收用例",
        "应用 / 验收用例",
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
    let full = "webapp / 重构 / 接口 / 读取设置";
    assert!(!rows.iter().any(|(text, _)| text == full), "{rows:?}");
    let abbreviated = row_rect(&rows, "webapp / … / 读取设置  (1)");
    wide.hover_at(abbreviated.center());
    wide.run_steps(4);
    let rows = painted_rows(&wide);
    assert!(
        rows.iter().any(|(text, _)| text == full),
        "hover lacks the full path: {rows:?}"
    );
    // A lone step drops its ancestors too, so it tells where it lives.
    let long_full = format!("webapp-fork / 重构 / 接口 / {LONG}");
    wide.hover_at(row_rect(&rows, &format!("{LONG}  (1)")).center());
    wide.run_steps(4);
    let rows = painted_rows(&wide);
    assert!(rows.iter().any(|(text, _)| *text == long_full), "{rows:?}");
    // A label holding " / " is one segment: its tip is its ancestry plus the whole label.
    let slashed_full = format!("webapp / 重构 / 应用 / {SLASHED}");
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

    only_user_questions_reach_the_list(egui::Theme::Light);
    only_user_questions_reach_the_list(egui::Theme::Dark);
}

/// One N per kind of inbox item in Chinese, Quebec's row selected: only Quebec's question to the
/// user is a row, 「问题」 in the primary color before the question and its recommended choice;
/// nothing of the other Ns' items is painted.
///
/// Example (light): "问题" in #2563EB before " 导出要带表头吗？（推荐：带）".
fn only_user_questions_reach_the_list(theme: egui::Theme) {
    use WorkflowAgentTargetKind::*;
    let steps = [
        ("n-q", "Quebec"),
        ("n-r", "Romeo"),
        ("n-x", "Xray"),
        ("n-v", "Victor"),
        ("n-h", "Hotel"),
        ("n-d", "Delta"),
        ("n-o", "Oscar"),
    ];
    let mut requirements = vec![node("n-ws", "ws", Workspace, None, "workspace")];
    for (id, label) in steps {
        requirements.push(node(id, label, Step, Some("n-ws"), label));
    }
    let change = |source: &str| {
        json!({"source_n": source, "manager": "m1", "kind": "development", "text": "work",
               "workers": [], "results": {}, "reviews": []})
    };
    let mut review = change("n-v");
    review["reviews"] = json!([{"round": 1, "summary": "导出按钮已完成", "results": {},
                                "status": "pending", "at": 0}]);
    let mut hold = change("n-h");
    hold["blocks"] = json!([{"id": 7, "action": {"work": {"agent": "m1"}},
                             "reason": "等用户确认测试机", "since": 0}]);
    let ask = |source: &str, kind: &str, question: &str| {
        json!({"source_n": source, "manager": "m1", "change_id": "", "question": question,
               "answer": null, "kind": kind})
    };
    // The N's own question to the user, with its choices and pick.
    let mut user = ask("n-q", "user", "导出要带表头吗？");
    user["manager"] = json!("");
    user["options"] = json!(["带", "不带"]);
    user["recommend"] = json!("带");
    let state: NmkState = serde_json::from_value(json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "changes": {"c4": review, "c5": hold},
        "decisions": {
            "d1": user,
            "d2": ask("n-r", "report", "导入在空文件上崩溃"),
            "d3": ask("n-x", "request", "契约加一行"),
            "d4": ask("n-v", "question", "超时定多少？")
        },
        "drafts": {"n-d": [{"id": 1, "action": {"Notify": {"text": "导出接口改了", "to": []}}}]},
        "handoffs": {"n-o": [{"id": 9, "from": "n-ws", "text": "背景：Oscar 负责导出",
                              "at": 0, "created": false}]}
    }))
    .expect("ledger");
    let cache = CanvasCache::default();
    let facts = gsdv_core::workspace::nmk::SpecFacts::default();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(900.0, 1400.0))
        .with_theme(theme)
        .with_accessibility_check(false)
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
                selected: Some("n-q"),
                active_manager: "m1",
                language: AppLanguage::Chinese,
                live: &Default::default(),
            };
            let _ = nmk_canvas::show(ui, view, &mut None, |_| NodeActivity::Idle, |_, _| {});
        });
    harness.run_steps(3);
    let dark = theme == egui::Theme::Dark;
    let rgb = |light: u32, night: u32| {
        let hex = if dark { night } else { light };
        Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    };
    let primary = rgb(0x2563EB, 0x60A5FA);
    let runs = runs::colored_runs(&harness.output().shapes);
    let line = "问题 导出要带表头吗？（推荐：带）";
    let row = runs::word_in_color(&runs, "问题", primary, line).unwrap_or_else(|| {
        panic!("{theme:?}: no row {line:?} with only 「问题」 in {primary:?}: {runs:?}")
    });
    println!("PASS {theme:?} 「问题」 {primary:?}: {row:?}");
    let painted: Vec<String> = runs
        .iter()
        .map(|galley| galley.iter().map(|(run, _)| run.as_str()).collect())
        .collect();
    for absent in [
        "导入在空文件上崩溃",
        "契约加一行",
        "超时定多少",
        "导出按钮已完成",
        "等用户确认测试机",
        "导出接口改了",
        "背景：Oscar",
        "Romeo",
        "Hotel",
        "待发出",
        "待验收",
        "交接",
    ] {
        assert!(
            !painted.iter().any(|text| text.contains(absent)),
            "{theme:?}: {absent:?} reached the user's list: {painted:?}"
        );
    }
    println!("PASS {theme:?} only the user's question is listed");
}

/// Ledger JSON of a pending question for the user from `source`, e.g. ("n-ws", 6) -> question
/// "Question 6?".
fn decision(source: &str, number: u32) -> serde_json::Value {
    json!({"source_n": source, "manager": "", "change_id": "", "kind": "user",
           "question": format!("Question {number}?"), "answer": null})
}

/// Two clones with the same project and task names under the workspace N. Example: the step
/// `n-a-p-接口-s1` has the path "webapp / 重构 / 接口 / 读取设置".
fn requirements() -> Vec<NmkRequirement> {
    use WorkflowAgentTargetKind::*;
    // The workspace directory is named like the repo "ws" (a repo N with no parts).
    let mut out = vec![
        node("n-ws", "ws", Workspace, None, "workspace"),
        node("n-w", "ws", Repo, Some("n-ws"), "ws"),
    ];
    for (repo, name, steps) in [
        (
            "n-a",
            "webapp",
            vec![
                ("接口", "s1", "读取设置"),
                ("接口", "s2", "验收用例"),
                ("应用", "s3", "验收用例"),
                ("应用", "s4", SLASHED),
            ],
        ),
        (
            "n-f",
            "webapp-fork",
            vec![("接口", "s1", "读取设置"), ("接口", "s2", LONG)],
        ),
    ] {
        out.push(node(repo, name, Repo, Some("n-ws"), name));
        let project = format!("{repo}-p");
        let project_path = format!("{name} / 重构");
        out.push(node(&project, "重构", Project, Some(repo), &project_path));
        let mut tasks: Vec<&str> = steps.iter().map(|(task, _, _)| *task).collect();
        tasks.dedup();
        for task in tasks {
            let task_id = format!("{project}-{task}");
            let task_path = format!("{project_path} / {task}");
            out.push(node(&task_id, task, Task, Some(&project), &task_path));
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

/// One projected node. Example: node("n-a", "webapp", Repo, Some("n-ws"), "webapp").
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
/// Example: a reply -> `[("Workspace ws  (1)", rect), ("Question d6  Question 6?", rect)]`.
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
