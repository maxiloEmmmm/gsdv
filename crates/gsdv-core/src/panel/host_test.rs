use super::*;
use crate::panel::model::Lifecycle;
use crate::panel::protocol::parse_event;
use serde_json::json;

fn hello(panel: &str, scope: Option<&str>, oneshot: bool) -> PanelHello {
    PanelHello {
        scope: scope.map(str::to_string),
        panel: panel.to_string(),
        producer: if oneshot { "panel" } else { "watch" }.to_string(),
        oneshot,
        cwd: Some("/cwd".into()),
        ack: false,
    }
}

fn batch(conn: u64, values: &[Value]) -> PanelAppEvent {
    PanelAppEvent::Batch {
        conn,
        events: values.iter().map(parse_event).collect(),
    }
}

const A: &str = "/ws/a";
const B: &str = "/ws/b";

fn run(host: &mut PanelHost, event: PanelAppEvent) -> Vec<(PathBuf, PanelWork)> {
    host.handle(
        event,
        &[Path::new(A), Path::new(B)],
        Some(Path::new(A)),
        Instant::now(),
    )
}

#[test]
fn scope_routes_panel_to_originating_workspace() {
    let mut host = PanelHost::default();
    let scope = scope_value(Path::new(B), "agent:1");
    run(
        &mut host,
        PanelAppEvent::Connected {
            conn: 1,
            hello: hello("w", Some(&scope), false),
        },
    );
    run(
        &mut host,
        batch(1, &[json!({"op": "layout", "title": "x"})]),
    );
    assert!(host.workspace(Path::new(A)).is_none());
    assert_eq!(
        host.workspace(Path::new(B))
            .unwrap()
            .active()
            .unwrap()
            .title,
        "x"
    );
}

#[test]
fn unknown_or_missing_scope_falls_back_to_active_workspace() {
    let mut host = PanelHost::default();
    let scope = scope_value(Path::new("/elsewhere"), "agent:1");
    run(
        &mut host,
        PanelAppEvent::Connected {
            conn: 1,
            hello: hello("w", Some(&scope), false),
        },
    );
    run(&mut host, batch(1, &[json!({"op": "layout"})]));
    assert!(host.workspace(Path::new(A)).is_some());
}

#[test]
fn watch_disconnect_without_bye_marks_interrupted() {
    let mut host = PanelHost::default();
    let rev = host.rev();
    run(
        &mut host,
        PanelAppEvent::Connected {
            conn: 1,
            hello: hello("w", None, false),
        },
    );
    run(&mut host, batch(1, &[json!({"op": "layout"})]));
    assert!(host.rev() > rev);
    run(
        &mut host,
        PanelAppEvent::Disconnected {
            conn: 1,
            clean: false,
            ack: None,
        },
    );
    let panel = host.workspace(Path::new(A)).unwrap().panel("w").unwrap();
    assert_eq!(panel.lifecycle, Lifecycle::Interrupted);
}

#[test]
fn oneshot_panel_is_static_without_timer_and_resolves_relative_files() {
    let mut host = PanelHost::default();
    run(
        &mut host,
        PanelAppEvent::Connected {
            conn: 2,
            hello: hello("plan", None, true),
        },
    );
    let work = run(
        &mut host,
        batch(
            2,
            &[json!({"op": "layout", "blocks": [{"id": "m", "type": "md", "file": "plan.md"}]})],
        ),
    );
    assert_eq!(
        work,
        vec![(
            PathBuf::from(A),
            PanelWork::WatchFile {
                panel: "plan".into(),
                path: PathBuf::from("/cwd/plan.md")
            }
        )]
    );
    run(
        &mut host,
        PanelAppEvent::Disconnected {
            conn: 2,
            clean: true,
            ack: None,
        },
    );
    let panel = host.workspace(Path::new(A)).unwrap().panel("plan").unwrap();
    assert_eq!(panel.lifecycle, Lifecycle::Static);
    assert!(panel.finished());
    assert!(!host.has_running_visible(Path::new(A)));
}

#[test]
fn parse_errors_are_counted_on_the_default_panel() {
    let mut host = PanelHost::default();
    run(
        &mut host,
        PanelAppEvent::Connected {
            conn: 1,
            hello: hello("w", None, false),
        },
    );
    run(
        &mut host,
        batch(1, &[json!({"op": "layout"}), json!({"op": "nope"})]),
    );
    let panel = host.workspace(Path::new(A)).unwrap().panel("w").unwrap();
    assert_eq!(panel.invalid_updates, 1);
    // Nobody reads a stream's refusals: they stay on the panel until an update applies again.
    run(&mut host, batch(1, &[json!({"op": "set", "id": "x"})]));
    let panel = host.workspace(Path::new(A)).unwrap().panel("w").unwrap();
    assert_eq!(panel.invalid_updates, 2);
    run(
        &mut host,
        batch(1, &[json!({"op": "status", "state": "running"})]),
    );
    let panel = host.workspace(Path::new(A)).unwrap().panel("w").unwrap();
    assert_eq!((panel.invalid_updates, &panel.last_error), (0, &None));
}

#[test]
fn ui_commands_act_on_active_workspace() {
    let mut host = PanelHost::default();
    run(
        &mut host,
        PanelAppEvent::Connected {
            conn: 1,
            hello: hello("w", None, false),
        },
    );
    run(
        &mut host,
        batch(1, &[json!({"op": "layout", "layout": "modal"})]),
    );
    run(
        &mut host,
        PanelAppEvent::Ui(PanelUiCommand::Hide("w".into())),
    );
    assert!(host.workspace(Path::new(A)).unwrap().visible().is_none());
    run(&mut host, PanelAppEvent::Ui(PanelUiCommand::Show));
    assert!(host.workspace(Path::new(A)).unwrap().visible().is_some());
    let work = run(
        &mut host,
        PanelAppEvent::Ui(PanelUiCommand::Close("w".into())),
    );
    assert_eq!(work.len(), 1);
    assert!(host.workspace(Path::new(A)).is_none());
}

fn connect(host: &mut PanelHost, conn: u64, panel: &str, oneshot: bool) {
    run(
        host,
        PanelAppEvent::Connected {
            conn,
            hello: hello(panel, None, oneshot),
        },
    );
}

#[test]
fn user_closed_panel_does_not_revive_on_the_same_connection() {
    let mut host = PanelHost::default();
    connect(&mut host, 1, "w", false);
    run(
        &mut host,
        batch(1, &[json!({"op": "layout", "title": "x"})]),
    );
    run(
        &mut host,
        PanelAppEvent::Ui(PanelUiCommand::Close("w".into())),
    );
    assert!(host.workspace(Path::new(A)).is_none());
    run(
        &mut host,
        batch(1, &[json!({"op": "status", "state": "running"})]),
    );
    assert!(host.workspace(Path::new(A)).is_none());
    // 新连接（agent 重新打开）仍然可以创建。
    connect(&mut host, 2, "w", true);
    run(
        &mut host,
        batch(2, &[json!({"op": "layout", "title": "y"})]),
    );
    assert!(host.workspace(Path::new(A)).unwrap().panel("w").is_some());
}

#[test]
fn removing_workspace_drops_panels_connections_and_file_watches() {
    let mut host = PanelHost::default();
    connect(&mut host, 1, "w", false);
    run(
        &mut host,
        batch(
            1,
            &[json!({"op": "layout", "blocks": [{"id": "m", "type": "md", "file": "plan.md"}]})],
        ),
    );
    let work = host.remove_workspace(Path::new(A));
    assert!(
        work.contains(&PanelWork::UnwatchPanel { panel: "w".into() }),
        "{work:?}"
    );
    assert!(host.workspace(Path::new(A)).is_none());
    // 旧连接的后续事件不会让面板在重新打开的 workspace 里复活。
    run(
        &mut host,
        batch(1, &[json!({"op": "layout", "title": "x"})]),
    );
    assert!(host.workspace(Path::new(A)).is_none());
}

#[test]
fn closing_panel_releases_data_url_image_unless_another_panel_uses_it() {
    let image = json!({"op": "layout", "blocks": [
        {"id": "i", "type": "image", "data": "data:image/png;base64,AAAA"}]});
    let mut host = PanelHost::default();
    connect(&mut host, 1, "one", true);
    connect(&mut host, 2, "two", true);
    run(&mut host, batch(1, std::slice::from_ref(&image)));
    run(&mut host, batch(2, std::slice::from_ref(&image)));
    let work = run(
        &mut host,
        PanelAppEvent::Ui(PanelUiCommand::Close("one".into())),
    );
    assert!(
        !work
            .iter()
            .any(|(_, item)| matches!(item, PanelWork::ReleaseImage { .. })),
        "still referenced by `two`: {work:?}"
    );
    let work = run(
        &mut host,
        PanelAppEvent::Ui(PanelUiCommand::Close("two".into())),
    );
    assert!(
        work.iter()
            .any(|(_, item)| matches!(item, PanelWork::ReleaseImage { .. })),
        "{work:?}"
    );
}

fn acked_hello(panel: &str) -> PanelHello {
    PanelHello {
        ack: true,
        ..hello(panel, None, true)
    }
}

fn disconnect_with_ack(host: &mut PanelHost, conn: u64) -> Vec<EventAck> {
    let (sender, mut receiver) = AckSender::channel();
    run(
        host,
        PanelAppEvent::Disconnected {
            conn,
            clean: true,
            ack: Some(sender),
        },
    );
    receiver
        .try_recv()
        .expect("acks are sent while handling Disconnected")
        .acks
}

#[test]
fn acked_oneshot_reports_each_event_and_does_not_create_typo_panels() {
    let mut host = PanelHost::default();
    run(
        &mut host,
        PanelAppEvent::Connected {
            conn: 1,
            hello: acked_hello("plan"),
        },
    );
    run(
        &mut host,
        batch(
            1,
            &[
                json!({"op": "layout", "blocks": [{"id": "step", "type": "md", "text": "a"}]}),
                json!({"op": "set", "id": "step", "text": "b"}),
                json!({"op": "set", "id": "stpe", "text": "c"}),
                json!({"op": "append", "panel": "plna", "id": "step", "lines": ["x"]}),
                json!({"op": "bogus"}),
            ],
        ),
    );
    let acks = disconnect_with_ack(&mut host, 1);
    assert_eq!(acks.len(), 5);
    assert!(acks[0].is_ok() && acks[1].is_ok());
    assert_eq!(
        acks[2].error.as_deref(),
        Some("set: unknown block id `stpe`")
    );
    assert!(
        acks[2]
            .hint
            .as_deref()
            .unwrap()
            .contains("did you mean `step`?")
    );
    assert_eq!(
        acks[3].error.as_deref(),
        Some("append: unknown panel id `plna`")
    );
    assert!(
        acks[3]
            .hint
            .as_deref()
            .unwrap()
            .contains("did you mean `plan`?")
    );
    assert!(
        acks[4]
            .error
            .as_deref()
            .unwrap()
            .contains("unknown op `bogus`")
    );
    let panels = host.workspace(Path::new(A)).unwrap();
    assert_eq!(panels.panel_ids(), vec!["plan".to_string()]);
    // The sender was told of each: the panel shows none of it.
    let plan = panels.panel("plan").unwrap();
    assert_eq!((plan.invalid_updates, &plan.last_error), (0, &None));
}

#[test]
fn legacy_oneshot_without_ack_keeps_auto_create() {
    let mut host = PanelHost::default();
    run(
        &mut host,
        PanelAppEvent::Connected {
            conn: 1,
            hello: hello("plan", None, true),
        },
    );
    run(
        &mut host,
        batch(
            1,
            &[json!({"op": "set", "panel": "typo", "id": "x", "value": 1})],
        ),
    );
    assert_eq!(disconnect_with_ack(&mut host, 1), Vec::new());
    assert!(
        host.workspace(Path::new(A))
            .unwrap()
            .panel("typo")
            .is_some()
    );
}

#[test]
fn unknown_connection_still_answers_ack_with_no_results() {
    let mut host = PanelHost::default();
    assert_eq!(disconnect_with_ack(&mut host, 99), Vec::new());
}
