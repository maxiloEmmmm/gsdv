use super::*;
use crate::gui::panel::client::PANEL_KEY;
use crate::gui::panel::host::PanelAppEvent;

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
