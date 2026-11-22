use super::*;
use crate::gui::panel::model::Lifecycle;
use crate::gui::panel::protocol::parse_event;
use serde_json::json;

fn hello(panel: &str, scope: Option<&str>, oneshot: bool) -> PanelHello {
    PanelHello {
        scope: scope.map(str::to_string),
        panel: panel.to_string(),
        producer: if oneshot { "panel" } else { "watch" }.to_string(),
        oneshot,
        cwd: Some("/cwd".into()),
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
        },
    );
    let panel = host.workspace(Path::new(A)).unwrap().panel("w").unwrap();
    assert_eq!(panel.lifecycle, Lifecycle::Interrupted);
}

#[test]
fn oneshot_disconnect_keeps_panel_live_and_resolves_relative_files() {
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
        },
    );
    let panel = host.workspace(Path::new(A)).unwrap().panel("plan").unwrap();
    assert_eq!(panel.lifecycle, Lifecycle::Live);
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
