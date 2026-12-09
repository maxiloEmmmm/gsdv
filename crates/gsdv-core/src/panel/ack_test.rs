use super::*;

#[test]
fn closest_picks_small_typos_and_ignores_unrelated_ids() {
    let ids = ["progress", "status", "log"];
    assert_eq!(closest("progres", &ids), Some("progress"));
    assert_eq!(closest("STATUS", &ids), Some("status"));
    assert_eq!(closest("chart", &ids), None);
}

#[test]
fn unknown_panel_hint_lists_open_panels_and_how_to_create() {
    let hint = unknown_panel_hint("plna", &["plan", "bench"]);
    assert!(hint.starts_with("did you mean `plan`?"), "{hint}");
    assert!(hint.contains("`plan`, `bench`"), "{hint}");
    assert!(hint.contains("gsdv panel open --id plna"), "{hint}");
    let empty = unknown_panel_hint("x", &[]);
    assert!(empty.contains("no panels are open"), "{empty}");
}

#[test]
fn acks_round_trip_through_lines() {
    let acks = vec![
        EventAck::ok(),
        EventAck::rejected("set: unknown block id `x`", Some("blocks: `a`".into())),
    ];
    let text = encode_acks(&AckReport {
        acks: acks.clone(),
        viewport: None,
    });
    let lines = text.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2], DONE_LINE);
    let parsed = lines[..2]
        .iter()
        .map(|line| EventAck::from_value(&serde_json::from_str(line).unwrap()).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(parsed, acks);
}

#[test]
fn ack_sender_delivers_only_once() {
    let (sender, mut receiver) = AckSender::channel();
    let clone = sender.clone();
    let report = AckReport {
        acks: vec![EventAck::ok()],
        viewport: None,
    };
    sender.send(report.clone());
    clone.send(AckReport::default());
    assert_eq!(receiver.try_recv().unwrap(), report);
}
