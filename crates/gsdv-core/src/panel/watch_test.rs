use super::*;
use serde_json::json;

fn feed_all(chunks: &[&[u8]]) -> FilterOutput {
    let mut filter = MarkerFilter::default();
    let mut out = FilterOutput::default();
    for chunk in chunks {
        filter.feed(chunk, &mut out);
    }
    filter.finish(&mut out);
    out
}

#[test]
fn marker_lines_are_removed_and_other_bytes_pass_exactly() {
    let out = feed_all(&[b"a\n::gsdv {\"op\":\"close\"}\nb\r\n\xff\x00bin"]);
    assert_eq!(out.passthrough, b"a\nb\r\n\xff\x00bin");
    assert_eq!(out.events, vec![json!({"op": "close"})]);
    assert_eq!(out.log_lines.len(), 3);
}

#[test]
fn marker_split_across_chunks_is_still_recognised() {
    let out = feed_all(&[b"x\n::gs", b"dv {\"op\":", b"\"close\"}\nrest"]);
    assert_eq!(out.passthrough, b"x\nrest");
    assert_eq!(out.events.len(), 1);
}

#[test]
fn partial_line_without_newline_passes_immediately() {
    let mut filter = MarkerFilter::default();
    let mut out = FilterOutput::default();
    filter.feed(b"Password: ", &mut out);
    assert_eq!(out.passthrough, b"Password: ");
}

#[test]
fn near_miss_prefixes_and_invalid_json_pass_through_unchanged() {
    let input: &[u8] = b"::gsd\n::gsdvx {}\n::gsdv {oops\n  ::gsdv {}\n::gsdv 42\n";
    let out = feed_all(&[input]);
    assert_eq!(out.passthrough, input);
    assert!(out.events.is_empty());
}

#[test]
fn marker_at_eof_without_newline_is_an_event() {
    let out = feed_all(&[b"::gsdv [{\"op\":\"close\"},{\"op\":\"close\"}]"]);
    assert!(out.passthrough.is_empty());
    assert_eq!(out.events.len(), 2);
}

#[test]
fn byte_at_a_time_feed_matches_bulk_feed() {
    let input: &[u8] = b"one\n::gsdv {\"op\":\"close\"}\n:: two\n::gsdv {bad}\nend";
    let chunks = input.chunks(1).collect::<Vec<_>>();
    assert_eq!(feed_all(&chunks), feed_all(&[input]));
}

#[test]
fn log_lines_keep_last_carriage_return_segment() {
    let out = feed_all(&[b"10%\r50%\r100%\nok\r\n"]);
    assert_eq!(out.log_lines, vec!["100%", "ok"]);
}

#[test]
fn watch_args_parse_flags_and_command() {
    let args = [
        "--id", "t", "--panel", "--delay", "500", "--layout", "bottom", "--", "cargo", "test",
    ]
    .map(OsString::from);
    let options = parse_watch_args(args).unwrap();
    assert_eq!(options.id.as_deref(), Some("t"));
    assert!(options.panel);
    assert_eq!(options.delay, Some(Duration::from_millis(500)));
    assert_eq!(options.layout, Some(PanelLayout::Bottom));
    assert_eq!(
        options.command,
        vec![OsString::from("cargo"), OsString::from("test")]
    );
    let bare = parse_watch_args(["sleep", "1"].map(OsString::from)).unwrap();
    assert!(!bare.panel, "no panel unless asked");
    assert_eq!(bare.delay, None);
    assert!(parse_watch_args(["--bogus", "x"].map(OsString::from)).is_err());
    assert!(parse_watch_args(["--panel"].map(OsString::from)).is_err());
}

// Outbox 是 Unix 上的发送端（见 `run_watch`）。
#[cfg(unix)]
fn outbox(panel: bool, delay: Option<Duration>) -> Outbox {
    let options = WatchOptions {
        id: None,
        title: None,
        layout: None,
        panel,
        delay,
        log_lines: 5,
        command: vec![OsString::from("x")],
    };
    Outbox::new(&options, "x".into(), Instant::now())
}

#[cfg(unix)]
#[test]
fn without_panel_flag_log_lines_alone_never_open_a_panel() {
    let outbox = outbox(false, None);
    outbox.push(FilterOutput {
        log_lines: vec!["hi".into()],
        ..FilterOutput::default()
    });
    let state = outbox.lock();
    assert!(!state.opened);
    assert!(state.pending.is_empty());
}

#[cfg(unix)]
#[test]
fn script_event_opens_panel_with_title_then_event() {
    let outbox = outbox(false, None);
    outbox.push(FilterOutput {
        events: vec![json!({"op": "set", "id": "a", "value": 1})],
        ..FilterOutput::default()
    });
    let mut state = outbox.lock();
    assert!(state.opened);
    let pending = state.take_pending();
    assert_eq!(pending[0]["op"], "layout");
    assert!(pending[0].get("blocks").is_none());
    assert_eq!(pending[1]["op"], "set");
}

#[cfg(unix)]
#[test]
fn default_panel_replays_tail_when_opened_late() {
    let outbox = outbox(true, Some(Duration::from_secs(60)));
    outbox.push(FilterOutput {
        log_lines: (0..8).map(|i| i.to_string()).collect(),
        ..FilterOutput::default()
    });
    let mut state = outbox.lock();
    assert!(!state.opened);
    state.open();
    let pending = state.take_pending();
    assert_eq!(
        pending[0]["blocks"][1]["text"],
        json!(["3", "4", "5", "6", "7"])
    );
}

#[cfg(unix)]
#[test]
fn queued_sets_to_same_block_coalesce() {
    let outbox = outbox(false, None);
    let mut state = outbox.lock();
    state.opened = true;
    state.enqueue(json!({"op": "set", "id": "p", "value": 0.1}));
    state.enqueue(json!({"op": "set", "id": "q", "value": 1}));
    state.enqueue(json!({"op": "set", "id": "p", "value": 0.2, "label": "x"}));
    let pending = state.take_pending();
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[0]["value"], json!(0.2));
    assert_eq!(pending[0]["label"], "x");
}

#[cfg(unix)]
#[test]
fn coalesced_step_patches_keep_every_item_change() {
    // "上一步 done、这一步 doing" 连着发：合并后两条都要在，不能只剩后一个 patch。
    let outbox = outbox(false, None);
    let mut state = outbox.lock();
    state.opened = true;
    state.enqueue(json!({"op": "set", "id": "steps", "patch": {"1": {"state": "done"}}}));
    state.enqueue(json!({"op": "set", "id": "steps", "patch": {"2": {"state": "doing"}}}));
    state.enqueue(json!({"op": "set", "id": "steps", "patch": {"2": {"text": "renamed"}}}));
    let pending = state.take_pending();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["patch"]["1"], json!({"state": "done"}));
    assert_eq!(
        pending[0]["patch"]["2"],
        json!({"state": "doing", "text": "renamed"})
    );
}

#[cfg(unix)]
#[test]
fn backlog_drops_oldest_appends_but_keeps_structure() {
    let outbox = outbox(false, None);
    let mut state = outbox.lock();
    state.opened = true;
    state.enqueue(json!({"op": "layout", "title": "t"}));
    for i in 0..(MAX_PENDING_EVENTS + 10) {
        state.enqueue(json!({"op": "append", "id": "c", "rows": [{"i": i}]}));
    }
    assert!(state.pending.len() <= MAX_PENDING_EVENTS);
    assert_eq!(state.pending[0]["op"], "layout");
    assert!(state.dropped >= 10);
    let last = state.pending.back().unwrap();
    assert_eq!(last["rows"][0]["i"], json!(MAX_PENDING_EVENTS + 9));
}

#[cfg(unix)]
#[test]
fn script_layout_without_default_blocks_stops_log_routing() {
    let outbox = outbox(true, None);
    outbox.push(FilterOutput {
        events: vec![json!({"op": "layout", "blocks": [{"id": "x", "type": "md"}]})],
        log_lines: vec!["line".into()],
        ..FilterOutput::default()
    });
    let mut state = outbox.lock();
    assert!(!state.route_log);
    let pending = state.take_pending();
    assert!(pending.iter().all(|event| event["op"] != "append"));
}

#[test]
fn held_prefix_without_more_output_is_released_on_idle_flush() {
    let mut filter = MarkerFilter::default();
    let mut out = FilterOutput::default();
    filter.feed(b"::g", &mut out);
    assert!(
        out.passthrough.is_empty(),
        "prefix held while it may be a marker"
    );
    assert!(filter.has_pending_prefix());
    filter.flush_pending_prefix(&mut out);
    assert_eq!(out.passthrough, b"::g");
    // 同一行之后的字节直接透传，不会再被当成标记。
    filter.feed(b"sdv {\"op\":\"close\"}\n", &mut out);
    assert_eq!(out.passthrough, b"::gsdv {\"op\":\"close\"}\n");
    assert!(out.events.is_empty());
    assert!(!filter.has_pending_prefix());
}

#[cfg(unix)]
#[test]
fn wait_readable_times_out_on_an_idle_pipe() {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    let (reader, mut writer) = std::io::pipe().expect("pipe");
    assert!(!wait_readable(
        reader.as_raw_fd(),
        Duration::from_millis(10)
    ));
    writer.write_all(b"x").expect("write");
    assert!(wait_readable(reader.as_raw_fd(), Duration::from_millis(10)));
}

#[test]
fn invalid_marker_json_passes_through_and_is_recorded() {
    let out = feed_all(&[b"::gsdv {\"op\":\"set\",\"id\":\"p\",\"value\":.5}\nok\n"]);
    assert_eq!(
        out.passthrough,
        b"::gsdv {\"op\":\"set\",\"id\":\"p\",\"value\":.5}\nok\n"
    );
    assert!(out.events.is_empty());
    assert_eq!(out.invalid.len(), 1);
    assert!(
        out.invalid[0].contains("invalid panel event JSON"),
        "{:?}",
        out.invalid
    );
    assert!(out.invalid[0].contains("\"value\":.5"), "{:?}", out.invalid);
}

#[cfg(unix)]
#[test]
fn invalid_events_are_summarised_once_with_the_first_error() {
    let outbox = outbox(false, None);
    assert!(outbox.invalid_summary().is_none());
    outbox.push(FilterOutput {
        events: vec![json!({"op": "progress", "id": "p"})],
        ..FilterOutput::default()
    });
    outbox.push(FilterOutput {
        invalid: vec!["bad json".into()],
        ..FilterOutput::default()
    });
    let summary = outbox.invalid_summary().unwrap();
    assert!(summary.contains("2 panel event line(s)"), "{summary}");
    assert!(summary.contains("unknown op `progress`"), "{summary}");
}
