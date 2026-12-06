use super::*;
use serde_json::json;

fn one(value: Value) -> PanelEvent {
    parse_event(&value).expect("valid event")
}

fn error_of(value: Value) -> String {
    parse_event(&value).expect_err("invalid event").0
}

#[test]
fn layout_event_parses_nested_blocks_and_initial_data() {
    let event = one(json!({
        "op": "layout", "v": 1, "panel": "bench", "title": "压测", "layout": "right",
        "blocks": [
            {"id": "status", "type": "stat", "label": "吞吐", "value": 940},
            {"type": "row", "weights": [2, 1], "children": [
                {"id": "progress", "type": "progress", "value": 0, "label": "0 / 100"},
                {"id": "eta", "type": "md", "text": "预计 **3 分钟**"}
            ]},
            {"id": "tput", "type": "chart", "height": 12, "window": 600,
             "spec": {"type": "line", "encode": {"x": "t", "y": "mbps"}, "data": [{"t": 1, "mbps": 2}]}},
            {"id": "log", "type": "log", "lines": 8, "text": "a\nb\n"}
        ]
    }));
    assert_eq!(event.panel.as_deref(), Some("bench"));
    let PanelOp::Layout {
        title,
        layout,
        blocks: Some(blocks),
    } = event.op
    else {
        panic!("layout op");
    };
    assert_eq!(title.as_deref(), Some("压测"));
    assert_eq!(layout, Some(PanelLayout::Right));
    assert_eq!(blocks.len(), 4);
    assert!(matches!(&blocks[0].kind, BlockKind::Stat(stat) if stat.value == "940"));
    assert_eq!(blocks[1].children.len(), 2);
    assert!(matches!(&blocks[1].kind, BlockKind::Row(row) if row.weights == vec![2.0, 1.0]));
    let BlockKind::Chart(chart) = &blocks[2].kind else {
        panic!("chart block");
    };
    assert_eq!(chart.window, Some(600));
    assert!(
        chart.spec.get("data").is_none(),
        "spec data moves to the buffer"
    );
    assert_eq!(
        blocks[2].data,
        BlockData::ChartRows(vec![json!({"t": 1, "mbps": 2})])
    );
    assert!(matches!(&blocks[3].kind, BlockKind::Log(log) if log.lines == 8));
    assert_eq!(
        blocks[3].data,
        BlockData::LogLines(vec!["a".to_string(), "b".to_string()])
    );
}

#[test]
fn set_event_keeps_only_payload_fields() {
    let event = one(json!({"op": "set", "id": "progress", "value": 0.42, "label": "42 / 100"}));
    let PanelOp::Set {
        id,
        fields,
        replace,
    } = event.op
    else {
        panic!("set op");
    };
    assert_eq!(id, "progress");
    assert!(!replace);
    assert_eq!(fields.len(), 2);
    assert_eq!(fields["value"], json!(0.42));
}

#[test]
fn append_event_accepts_rows_lines_and_text() {
    let event = one(json!({"op": "append", "id": "log", "lines": ["x", 3], "text": "y\r\nz"}));
    let PanelOp::Append { data, .. } = event.op else {
        panic!("append op");
    };
    assert_eq!(data.lines, vec!["x", "3", "y", "z"]);
    let event = one(json!({"op": "append", "id": "tput", "rows": [{"t": 12}]}));
    let PanelOp::Append { data, .. } = event.op else {
        panic!("append op");
    };
    assert_eq!(data.rows.len(), 1);
}

#[test]
fn insert_remove_status_close_and_action_parse() {
    let insert = one(json!({"op": "insert", "after": "status",
        "block": {"id": "warn", "type": "md", "text": "⚠ 丢包"}}));
    assert!(matches!(
        insert.op,
        PanelOp::Insert { anchor: InsertAnchor::After(ref id), .. } if id == "status"
    ));
    assert_eq!(
        one(json!({"op": "remove", "id": "eta"})).op,
        PanelOp::Remove { id: "eta".into() }
    );
    assert_eq!(
        one(json!({"op": "status", "state": "failed", "text": "exit 1"})).op,
        PanelOp::Status {
            state: RunState::Failed,
            text: Some("exit 1".into())
        }
    );
    assert_eq!(one(json!({"op": "close"})).op, PanelOp::Close);
    assert!(matches!(
        one(json!({"op": "action", "action": "pick-a"})).op,
        PanelOp::Action(_)
    ));
}

#[test]
fn errors_name_the_offending_field_and_path() {
    assert!(error_of(json!({"id": "x"})).contains("missing `op`"));
    assert!(error_of(json!({"op": "explode"})).contains("unknown op `explode`"));
    assert!(error_of(json!({"op": "set", "value": 1})).contains("missing block `id`"));
    assert!(error_of(json!({"op": "set", "id": "x"})).contains("no fields"));
    assert!(error_of(json!({"op": "append", "id": "x"})).contains("nothing to append"));
    assert!(error_of(json!({"op": "layout", "layout": "left"})).contains("unknown layout `left`"));
    let nested = error_of(json!({"op": "layout", "blocks": [
        {"type": "row", "children": [{"id": "c", "type": "chart"}]}
    ]}));
    assert!(nested.contains("blocks[0].children[0] (`c`)"), "{nested}");
    assert!(nested.contains("spec"), "{nested}");
    assert!(
        error_of(json!({"op": "layout", "blocks": [{"type": "gauge"}]}))
            .contains("unknown block type `gauge`")
    );
    assert!(
        error_of(json!({"op": "close", "v": 2})).contains("unsupported panel protocol version 2")
    );
}

#[test]
fn marker_line_requires_exact_prefix_and_json() {
    assert!(parse_marker_line("hello").is_none());
    assert!(parse_marker_line("::gsdvx {}").is_none());
    let value = parse_marker_line("::gsdv {\"op\":\"close\"}\r\n")
        .unwrap()
        .unwrap();
    assert_eq!(value["op"], "close");
    assert!(parse_marker_line("::gsdv {oops").unwrap().is_err());
}

#[test]
fn event_arrays_parse_in_order_with_indexed_errors() {
    let events = parse_events(&json!([{"op": "close"}, {"op": "remove", "id": "a"}])).unwrap();
    assert_eq!(events.len(), 2);
    let error = parse_events(&json!([{"op": "close"}, {"op": "nope"}])).unwrap_err();
    assert!(error.0.starts_with("event[1]:"), "{}", error.0);
}

#[test]
fn progress_fraction_respects_max_and_indeterminate() {
    let progress = ProgressBlock {
        value: Some(21.0),
        max: Some(42.0),
        label: None,
    };
    assert_eq!(progress.fraction(), Some(0.5));
    assert_eq!(ProgressBlock::default().fraction(), None);
}

#[test]
fn block_props_round_trip_through_from_props() {
    let block = parse_block(
        &json!({"id": "s", "type": "steps", "items": [{"text": "a", "state": "doing"}]}),
        "b",
        0,
    )
    .unwrap();
    let props = block.kind.props();
    let again = BlockKind::from_props("steps", &props, "b").unwrap();
    assert_eq!(again, block.kind);
}

#[test]
fn table_rows_map_objects_by_columns() {
    let block = parse_block(
        &json!({"id": "t", "type": "table", "columns": ["name", "ms"],
                "rows": [{"ms": 3, "name": "a"}, ["b", 4]]}),
        "b",
        0,
    )
    .unwrap();
    assert_eq!(
        block.data,
        BlockData::TableRows(vec![
            vec!["a".to_string(), "3".to_string()],
            vec!["b".to_string(), "4".to_string()],
        ])
    );
}

#[test]
fn chart_object_form_data_keeps_transform_and_moves_value_rows() {
    let event = one(json!({"op": "layout", "blocks": [
        {"id": "c", "type": "chart", "spec": {"type": "line",
            "data": {"type": "inline", "value": [{"a": 1}],
                     "transform": [{"type": "fold", "fields": ["a"]}]}}}]}));
    let PanelOp::Layout {
        blocks: Some(blocks),
        ..
    } = event.op
    else {
        panic!("layout op");
    };
    let BlockKind::Chart(chart) = &blocks[0].kind else {
        panic!("chart block");
    };
    assert_eq!(chart.spec["data"]["transform"][0]["type"], "fold");
    assert_eq!(chart.spec["data"]["value"], json!([]));
    assert_eq!(blocks[0].data, BlockData::ChartRows(vec![json!({"a": 1})]));
    // 非 inline 的对象（没有 value）原样保留。
    let event = one(json!({"op": "layout", "blocks": [
        {"id": "c", "type": "chart", "spec": {"type": "line",
            "data": {"type": "fetch", "value": "rows.json"}}}]}));
    let PanelOp::Layout {
        blocks: Some(blocks),
        ..
    } = event.op
    else {
        panic!("layout op");
    };
    let BlockKind::Chart(chart) = &blocks[0].kind else {
        panic!("chart block");
    };
    assert_eq!(chart.spec["data"]["value"], "rows.json");
}
