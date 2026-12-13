use super::*;
use crate::workspace::panel::client::PANEL_KEY;
use crate::workspace::panel::host::PanelAppEvent;
use gsdv_core::hook;
use gsdv_core::workspace::controller::tasks::{pump_panel_frames, serve_panel_connection};

fn frame(data: &str) -> Vec<u8> {
    hook::encode_hook_frame(PANEL_KEY, data).expect("frame")
}

fn pump(bytes: Vec<u8>) -> (Option<bool>, Vec<PanelAppEvent>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let mut seen = Vec::new();
    let clean = runtime.block_on(pump_panel_frames(bytes.as_slice(), 7, |event| {
        seen.push(event);
        true
    }));
    (clean, seen)
}

fn event_count(events: &[PanelAppEvent]) -> usize {
    events
        .iter()
        .map(|event| match event {
            PanelAppEvent::Batch { events, .. } => events.len(),
            _ => 0,
        })
        .sum()
}

#[test]
fn oversized_frame_still_delivers_events_parsed_before_it() {
    let mut bytes = frame(r#"{"op":"layout","title":"a"}"#);
    bytes.extend(frame(r#"{"op":"status","state":"running"}"#));
    // 超长帧：只有长度前缀。
    bytes.extend(((hook::MAX_HOOK_PAYLOAD_LEN + 1) as u32).to_be_bytes());
    let (clean, events) = pump(bytes);
    assert_eq!(clean, Some(false));
    assert_eq!(event_count(&events), 2, "{events:?}");
}

#[test]
fn truncated_payload_still_delivers_earlier_events() {
    let mut bytes = frame(r#"{"op":"layout","title":"a"}"#);
    bytes.extend(100_u32.to_be_bytes());
    bytes.extend(b"short");
    let (_, events) = pump(bytes);
    assert_eq!(event_count(&events), 1, "{events:?}");
}

#[test]
fn bye_frame_marks_clean_disconnect() {
    let mut bytes = frame(r#"{"op":"layout","title":"a"}"#);
    bytes.extend(frame(r#"{"bye":true}"#));
    let (clean, events) = pump(bytes);
    assert_eq!(clean, Some(true));
    assert_eq!(event_count(&events), 1);
}

/// 测试用 app：把面板事件交给 `PanelHost`（与 drain 里一样）。
struct PanelHostApp(crate::workspace::panel::host::PanelHost);

impl uiloop::Handler<AppEvent> for PanelHostApp {
    fn handle(&mut self, event: AppEvent, _ctx: &mut uiloop::Ctx<'_, AppEvent>) {
        if let AppEvent::Workspace(WorkspaceEvent::Panel(event)) = event {
            let workspace = std::path::Path::new("/ws");
            self.0
                .handle(event, &[workspace], Some(workspace), Instant::now());
        }
    }
}

fn hello_json(ack: bool) -> String {
    crate::workspace::panel::client::PanelHello {
        scope: None,
        panel: "plan".into(),
        producer: "panel".into(),
        oneshot: true,
        cwd: None,
        ack,
    }
    .to_value()
    .to_string()
}

/// 跑一次单次连接：先不 drain，确认只有 hello 回执；drain 之后才写回结果。
fn ack_round_trip(ack: bool, events: &str) -> (Vec<String>, Vec<String>) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let mut loop_events = uiloop::Runtime::<AppEvent>::new(uiloop::Config::default());
    let tx = loop_events.sender();
    let mut app = PanelHostApp(Default::default());
    runtime.block_on(async {
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (server_read, server_write) = tokio::io::split(server);
        let hello = hello_json(ack);
        let task = tokio::spawn(async move {
            serve_panel_connection(
                server_read,
                server_write,
                &hello,
                shared::AppEventSender(Arc::new(move |event| tx.send(AppEvent::Workspace(event)))),
                Duration::from_secs(2),
            )
            .await;
        });
        let (client_read, mut client_write) = tokio::io::split(client);
        client_write.write_all(&frame(events)).await.unwrap();
        client_write
            .write_all(&frame(r#"{"bye":{}}"#))
            .await
            .unwrap();
        client_write.shutdown().await.unwrap();
        let mut lines = BufReader::new(client_read).lines();
        let mut before = Vec::new();
        while let Some(line) = read_line_within(&mut lines).await {
            before.push(line);
        }
        // app 处理事件（drain）：Disconnected 里交回回执。
        loop_events.drain(&mut app, Duration::from_secs(1));
        let mut after = Vec::new();
        while let Some(line) = read_line_within(&mut lines).await {
            after.push(line);
        }
        task.await.unwrap();
        (before, after)
    })
}

async fn read_line_within<R: tokio::io::AsyncBufRead + Unpin>(
    lines: &mut tokio::io::Lines<R>,
) -> Option<String> {
    tokio::time::timeout(Duration::from_millis(200), lines.next_line())
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
}

#[test]
fn acked_connection_writes_results_only_after_app_applied_events() {
    let events = r#"[{"op":"layout","blocks":[{"id":"log","type":"log"}]},
        {"op":"append","id":"lgo","lines":["x"]}]"#;
    let (before, after) = ack_round_trip(true, events);
    assert_eq!(
        before,
        vec![crate::workspace::panel::ack::HELLO_ACK_LINE.to_string()]
    );
    assert_eq!(after.len(), 3, "{after:?}");
    assert_eq!(after[0], r#"{"i":0,"ok":true}"#);
    assert!(after[1].contains(r#""ok":false"#), "{}", after[1]);
    assert!(after[1].contains("did you mean `log`?"), "{}", after[1]);
    assert_eq!(after[2], crate::workspace::panel::ack::DONE_LINE);
}

#[test]
fn legacy_connection_without_ack_gets_no_reply() {
    let (before, after) = ack_round_trip(false, r#"{"op":"layout"}"#);
    assert!(
        before.is_empty() && after.is_empty(),
        "{before:?} {after:?}"
    );
}
