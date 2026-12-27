use super::*;
use crate::panel::protocol::{StepState, parse_event};
use serde_json::json;

fn apply(panels: &mut WorkspacePanels, value: Value) -> Vec<PanelWork> {
    let event = parse_event(&value).expect("valid event");
    panels.apply(event, "p", Some(Path::new("/base")), Instant::now())
}

fn log_lines(panels: &WorkspacePanels, id: &str) -> Vec<String> {
    match &panels.panel("p").unwrap().block(id).unwrap().buffer {
        BlockBuffer::Log(lines) => lines.iter().cloned().collect(),
        other => panic!("not a log: {other:?}"),
    }
}

#[test]
fn first_event_creates_and_focuses_panel() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "title": "T", "layout": "bottom",
        "blocks": [{"id": "log", "type": "log", "lines": 3}]}),
    );
    let panel = panels.active().unwrap();
    assert_eq!(panel.title, "T");
    assert_eq!(panel.layout(), PanelLayout::Bottom);
    assert_eq!(panel.lifecycle, Lifecycle::Live);
}

#[test]
fn log_buffer_keeps_latest_lines_within_declared_capacity() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [{"id": "log", "type": "log", "lines": 3}]}),
    );
    apply(
        &mut panels,
        json!({"op": "append", "id": "log", "lines": ["1", "2", "3", "4", "5"]}),
    );
    assert_eq!(log_lines(&panels, "log"), vec!["3", "4", "5"]);
}

#[test]
fn chart_window_trims_rows_and_counts_streamed_total() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [
        {"id": "c", "type": "chart", "window": 2, "spec": {"type": "line"}}]}),
    );
    apply(
        &mut panels,
        json!({"op": "append", "id": "c", "rows": [{"t": 1}, {"t": 2}, {"t": 3}]}),
    );
    let BlockBuffer::Chart(rows) = &panels.panel("p").unwrap().block("c").unwrap().buffer else {
        panic!("chart buffer");
    };
    assert_eq!(rows.rows.len(), 2);
    assert_eq!(rows.total, 3);
    assert_eq!(rows.rows[0]["t"], 2);
}

#[test]
fn set_merges_fields_shallowly_and_replace_swaps_block() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [
        {"id": "s", "type": "stat", "label": "吞吐", "value": "—"}]}),
    );
    apply(
        &mut panels,
        json!({"op": "set", "id": "s", "value": 940, "tone": "good"}),
    );
    let BlockKind::Stat(stat) = &panels.panel("p").unwrap().block("s").unwrap().kind else {
        panic!("stat");
    };
    assert_eq!(stat.value, "940");
    assert_eq!(stat.label.as_deref(), Some("吞吐"));
    apply(
        &mut panels,
        json!({"op": "set", "id": "s", "replace": true, "type": "md", "text": "hi"}),
    );
    assert!(matches!(
        &panels.panel("p").unwrap().block("s").unwrap().kind,
        BlockKind::Md(md) if md.text == "hi"
    ));
}

#[test]
fn steps_patch_updates_items_by_index_and_id() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [{"id": "plan", "type": "steps",
        "items": [{"text": "a"}, {"id": "b", "text": "b"}]}]}),
    );
    apply(
        &mut panels,
        json!({"op": "set", "id": "plan",
        "patch": {"0": {"state": "done"}, "b": "doing"}}),
    );
    let BlockKind::Steps(steps) = &panels.panel("p").unwrap().block("plan").unwrap().kind else {
        panic!("steps");
    };
    assert_eq!(steps.items[0].state, StepState::Done);
    assert_eq!(steps.items[1].state, StepState::Doing);
}

#[test]
fn unknown_ids_and_type_mismatches_are_counted_not_fatal() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [{"id": "s", "type": "stat"}]}),
    );
    apply(&mut panels, json!({"op": "set", "id": "nope", "value": 1}));
    apply(
        &mut panels,
        json!({"op": "append", "id": "s", "lines": ["x"]}),
    );
    apply(&mut panels, json!({"op": "set", "id": "s", "type": "md"}));
    let panel = panels.panel("p").unwrap();
    assert_eq!(panel.invalid_updates, 3);
    assert!(
        panel
            .last_error
            .as_deref()
            .unwrap()
            .contains("cannot change type")
    );
}

#[test]
fn relayout_keeps_buffers_of_blocks_with_same_id_and_type() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [{"id": "log", "type": "log"}]}),
    );
    apply(
        &mut panels,
        json!({"op": "append", "id": "log", "lines": ["kept"]}),
    );
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [
        {"id": "head", "type": "md", "text": "x"}, {"id": "log", "type": "log"}]}),
    );
    assert_eq!(log_lines(&panels, "log"), vec!["kept"]);
}

#[test]
fn insert_and_remove_work_inside_containers() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [{"id": "r", "type": "row", "children": [
        {"id": "a", "type": "md", "text": "a"}]}]}),
    );
    apply(
        &mut panels,
        json!({"op": "insert", "after": "a", "block": {"id": "b", "type": "md", "text": "b"}}),
    );
    apply(
        &mut panels,
        json!({"op": "insert", "parent": "r", "block": {"id": "c", "type": "md", "text": "c"}}),
    );
    let ids = |panels: &WorkspacePanels| {
        panels
            .panel("p")
            .unwrap()
            .block("r")
            .unwrap()
            .children
            .iter()
            .map(|b| b.id.clone().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&panels), vec!["a", "b", "c"]);
    apply(&mut panels, json!({"op": "remove", "id": "b"}));
    assert_eq!(ids(&panels), vec!["a", "c"]);
}

#[test]
fn user_layout_override_wins_over_agent_layout() {
    let mut panels = WorkspacePanels::default();
    apply(&mut panels, json!({"op": "layout", "layout": "right"}));
    assert!(panels.set_user_layout("p", PanelLayout::Bottom));
    apply(
        &mut panels,
        json!({"op": "layout", "layout": "modal", "title": "new"}),
    );
    let panel = panels.panel("p").unwrap();
    assert_eq!(panel.layout(), PanelLayout::Bottom);
    assert_eq!(panel.title, "new");
}

#[test]
fn disconnect_marks_ended_or_interrupted_and_panel_stays() {
    let mut panels = WorkspacePanels::default();
    apply(&mut panels, json!({"op": "layout"}));
    panels.producer_attached("p");
    panels.producer_detached("p", false, Instant::now());
    assert_eq!(panels.panel("p").unwrap().lifecycle, Lifecycle::Interrupted);
    panels.producer_attached("p");
    panels.producer_detached("p", true, Instant::now());
    assert_eq!(panels.panel("p").unwrap().lifecycle, Lifecycle::Ended);
    assert!(
        panels.panel("p").is_some(),
        "ended panels stay until closed"
    );
}

#[test]
fn close_op_removes_panel_and_unwatches_files() {
    let mut panels = WorkspacePanels::default();
    let work = apply(
        &mut panels,
        json!({"op": "layout", "blocks": [
        {"id": "plan", "type": "md", "file": "plan.md"}]}),
    );
    assert_eq!(
        work,
        vec![PanelWork::WatchFile {
            panel: "p".into(),
            path: PathBuf::from("/base/plan.md")
        }]
    );
    assert!(
        panels
            .apply_file_text("p", Path::new("/base/plan.md"), "# Plan".into())
            .0
    );
    assert_eq!(
        panels
            .panel("p")
            .unwrap()
            .block("plan")
            .unwrap()
            .file_text
            .as_deref(),
        Some("# Plan")
    );
    let work = apply(&mut panels, json!({"op": "close"}));
    assert_eq!(work, vec![PanelWork::UnwatchPanel { panel: "p".into() }]);
    assert!(panels.is_empty());
}

#[test]
fn panel_limit_evicts_oldest_finished_panel() {
    let mut panels = WorkspacePanels::with_limits(PanelLimits {
        max_panels: 2,
        ..PanelLimits::default()
    });
    for id in ["a", "b"] {
        apply(&mut panels, json!({"op": "layout", "panel": id}));
    }
    apply(
        &mut panels,
        json!({"op": "status", "panel": "b", "state": "ok"}),
    );
    apply(&mut panels, json!({"op": "layout", "panel": "c"}));
    let ids = panels
        .panels()
        .iter()
        .map(|p| p.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(ids, vec!["a", "c"]);
    assert_eq!(panels.active_id(), Some("c"));
}

#[test]
fn failed_status_brings_panel_to_front() {
    let mut panels = WorkspacePanels::default();
    apply(&mut panels, json!({"op": "layout", "panel": "a"}));
    apply(&mut panels, json!({"op": "layout", "panel": "b"}));
    assert_eq!(panels.active_id(), Some("b"));
    apply(
        &mut panels,
        json!({"op": "status", "panel": "a", "state": "failed"}),
    );
    assert_eq!(panels.active_id(), Some("a"));
    assert!(
        status_label(
            panels.active().unwrap(),
            crate::data::AppLanguage::English,
            Instant::now()
        )
        .starts_with("failed")
    );
}

#[test]
fn modal_hide_and_cycle_tabs() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "panel": "a", "layout": "modal"}),
    );
    apply(&mut panels, json!({"op": "layout", "panel": "b"}));
    assert!(panels.cycle(true));
    assert_eq!(panels.active_id(), Some("a"));
    assert!(panels.set_hidden("a", true));
    assert!(panels.visible().is_none());
    assert!(panels.select("a"));
    assert!(panels.visible().is_some());
}

#[test]
fn image_data_urls_materialize_to_stable_temp_paths() {
    let mut panels = WorkspacePanels::default();
    let work = apply(
        &mut panels,
        json!({"op": "layout", "blocks": [
        {"id": "i", "type": "image", "data": "data:image/png;base64,AAAA"}]}),
    );
    let [PanelWork::MaterializeImage { path, .. }] = work.as_slice() else {
        panic!("materialize work: {work:?}");
    };
    assert_eq!(
        panels
            .panel("p")
            .unwrap()
            .block("i")
            .unwrap()
            .image_path
            .as_ref(),
        Some(path)
    );
}

#[test]
fn elapsed_formats_seconds_minutes_hours() {
    use std::time::Duration;
    assert_eq!(format_elapsed(Duration::from_millis(4200)), "4.2s");
    assert_eq!(format_elapsed(Duration::from_secs(185)), "3m05s");
    assert_eq!(format_elapsed(Duration::from_secs(3720)), "1h02m");
}

#[test]
fn duplicate_block_ids_are_recorded_invalid_and_skipped() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [
            {"id": "a", "type": "log"},
            {"type": "row", "children": [{"id": "a", "type": "md", "text": "dup"}]}]}),
    );
    let panel = panels.panel("p").unwrap();
    assert_eq!(panel.invalid_updates, 1);
    assert!(panel.last_error.as_deref().unwrap().contains("duplicate"));
    assert_eq!(panel.blocks[1].children.len(), 0);
    assert_eq!(panel.block("a").unwrap().kind.type_name(), "log");
    apply(
        &mut panels,
        json!({"op": "insert", "block": {"id": "a", "type": "md", "text": "x"}}),
    );
    assert_eq!(panels.panel("p").unwrap().invalid_updates, 2);
    assert_eq!(panels.panel("p").unwrap().blocks.len(), 2);
}

#[test]
fn replacing_md_file_block_unwatches_the_old_file() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [{"id": "m", "type": "md", "file": "a.md"}]}),
    );
    let work = apply(&mut panels, json!({"op": "set", "id": "m", "file": "b.md"}));
    assert!(work.contains(&PanelWork::UnwatchFile {
        panel: "p".into(),
        path: PathBuf::from("/base/a.md"),
    }));
    assert!(work.contains(&PanelWork::WatchFile {
        panel: "p".into(),
        path: PathBuf::from("/base/b.md"),
    }));
    let work = apply(
        &mut panels,
        json!({"op": "layout", "blocks": [{"id": "n", "type": "log"}]}),
    );
    assert_eq!(
        work,
        vec![PanelWork::UnwatchFile {
            panel: "p".into(),
            path: PathBuf::from("/base/b.md"),
        }]
    );
}

#[test]
fn failed_insert_does_not_queue_file_watch() {
    let mut panels = WorkspacePanels::default();
    apply(&mut panels, json!({"op": "layout", "blocks": []}));
    let work = apply(
        &mut panels,
        json!({"op": "insert", "after": "missing", "block": {"id": "m", "type": "md", "file": "a.md"}}),
    );
    assert!(work.is_empty(), "{work:?}");
    assert_eq!(panels.panel("p").unwrap().invalid_updates, 1);
}

#[test]
fn md_append_and_steps_drop_oldest_entries_over_capacity() {
    let mut panels = WorkspacePanels::with_limits(PanelLimits {
        max_md_bytes: 16,
        max_steps: 2,
        ..PanelLimits::default()
    });
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [
            {"id": "m", "type": "md", "text": ""},
            {"id": "s", "type": "steps", "items": []}]}),
    );
    for line in ["one", "two", "three", "four", "five"] {
        apply(
            &mut panels,
            json!({"op": "append", "id": "m", "lines": [line]}),
        );
    }
    let BlockKind::Md(md) = &panels.panel("p").unwrap().block("m").unwrap().kind else {
        panic!("md");
    };
    assert!(md.text.ends_with("five"), "{:?}", md.text);
    assert!(!md.text.contains("one"));
    apply(
        &mut panels,
        json!({"op": "append", "id": "s", "items": [
            {"text": "a"}, {"text": "b"}, {"text": "c"}]}),
    );
    let BlockKind::Steps(steps) = &panels.panel("p").unwrap().block("s").unwrap().kind else {
        panic!("steps");
    };
    let labels = steps
        .items
        .iter()
        .map(|item| item.text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(labels, ["b", "c"]);
}

fn checked(panels: &mut WorkspacePanels, value: Value) -> Result<(), ApplyError> {
    let event = parse_event(&value).expect("valid event");
    panels
        .apply_checked(event, "p", Some(Path::new("/base")), Instant::now(), true)
        .1
}

fn open_with_blocks(panels: &mut WorkspacePanels) {
    checked(
        panels,
        json!({"op": "layout", "blocks": [
            {"id": "progress", "type": "progress", "value": 0},
            {"type": "row", "children": [{"id": "log", "type": "log"}]}
        ]}),
    )
    .expect("layout creates the panel");
}

#[test]
fn checked_set_and_append_to_unknown_panel_are_rejected_without_creating_it() {
    let mut panels = WorkspacePanels::default();
    for event in [
        json!({"op": "set", "panel": "plna", "id": "a", "value": 1}),
        json!({"op": "append", "panel": "plna", "id": "a", "lines": ["x"]}),
        json!({"op": "status", "panel": "plna", "state": "ok"}),
        json!({"op": "close", "panel": "plna"}),
    ] {
        let error = checked(&mut panels, event).unwrap_err();
        assert!(
            error.message.contains("unknown panel id `plna`"),
            "{error:?}"
        );
        assert!(error.hint.unwrap().contains("no panels are open"));
    }
    assert!(panels.is_empty(), "no panel was auto-created");
    open_with_blocks(&mut panels);
    let error = checked(
        &mut panels,
        json!({"op": "set", "panel": "q", "id": "a", "value": 1}),
    )
    .unwrap_err();
    assert_eq!(error.message, "set: unknown panel id `q`");
    let hint = error.hint.unwrap();
    assert!(hint.contains("open panels: `p`"), "{hint}");
    assert!(hint.contains("gsdv panel open --id q"), "{hint}");
    assert_eq!(panels.panel_ids(), vec!["p".to_string()]);
}

#[test]
fn checked_unknown_block_lists_blocks_and_closest_match() {
    let mut panels = WorkspacePanels::default();
    open_with_blocks(&mut panels);
    let error = checked(
        &mut panels,
        json!({"op": "set", "id": "progres", "value": 0.5}),
    )
    .unwrap_err();
    assert_eq!(error.message, "set: unknown block id `progres`");
    let hint = error.hint.unwrap();
    assert!(hint.starts_with("did you mean `progress`?"), "{hint}");
    assert!(hint.contains("`progress`, `log`"), "{hint}");
    let error = checked(
        &mut panels,
        json!({"op": "append", "id": "zzz", "lines": ["x"]}),
    )
    .unwrap_err();
    assert!(!error.hint.unwrap().contains("did you mean"));
    assert!(
        checked(
            &mut panels,
            json!({"op": "append", "id": "log", "lines": ["x"]})
        )
        .is_ok()
    );
    assert!(
        checked(
            &mut panels,
            json!({"op": "set", "id": "progress", "value": 0.5})
        )
        .is_ok()
    );
    assert!(checked(&mut panels, json!({"op": "close"})).is_ok());
}

#[test]
fn checked_bad_field_types_reuse_validation_messages() {
    let mut panels = WorkspacePanels::default();
    open_with_blocks(&mut panels);
    let error = checked(
        &mut panels,
        json!({"op": "set", "id": "progress", "type": "stat", "value": 1}),
    )
    .unwrap_err();
    assert!(error.message.contains("cannot change type"), "{error:?}");
    assert_eq!(error.hint, None, "block exists: no block hint");
    let error = checked(
        &mut panels,
        json!({"op": "append", "id": "progress", "rows": [{"a": 1}]}),
    )
    .unwrap_err();
    assert!(error.message.starts_with("append"), "{error:?}");
    assert_eq!(panels.panel("p").unwrap().invalid_updates, 2);
}

#[test]
fn unchecked_apply_still_auto_creates_for_streaming_producers() {
    let mut panels = WorkspacePanels::default();
    let event = parse_event(&json!({"op": "set", "panel": "w", "id": "a", "value": 1})).unwrap();
    let (_, result) = panels.apply_checked(event, "p", None, Instant::now(), false);
    assert!(result.is_err(), "unknown block is still reported");
    assert!(
        panels.panel("w").is_some(),
        "non-strict keeps today's auto-create"
    );
}
