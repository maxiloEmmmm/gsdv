//! GUI E2E: the Escape that closes a dialog belongs to the dialog only; the Agent terminal
//! underneath never receives the ESC byte (one consumer per input).

mod common;

use common::*;
use egui::Key;
use egui_kittest::kittest::Queryable;
use serde_json::json;

/// Open Help over the Agent view and close it with Escape, several rounds (the leak was a
/// same-frame race); the stub agent's raw PTY log must hold exactly the typed text.
///
/// Example: type `a`, 3 x (Help -> Escape), type `b` -> the agent received `ab`, no `^[`.
#[test]
fn escape_closing_help_never_reaches_the_agent_terminal() {
    let sandbox = Sandbox::new("esc");
    let workspace = sandbox.dir("escws");
    std::fs::write(workspace.join("README.md"), "# Escape\n").unwrap();
    let keylog = sandbox.root.join("agent-keys.bin");
    // Raw PTY: every byte is appended to the log at once and echoed `cat -v` style.
    let stub = format!(
        "#!/bin/sh\nstty raw -echo\nprintf 'KEYLOG READY\\r\\n'\nexec perl -e 'open(my $f, \">>\", $ARGV[0]) or die; \
         binmode $f; $| = 1; while (sysread(STDIN, my $b, 1)) {{ syswrite($f, $b); syswrite(STDOUT, $b eq \"\\e\" ? \"^[\" : $b); }}' '{}'\n",
        keylog.display()
    );
    sandbox.stub("codex", &stub);
    sandbox.stub("claude", &stub);
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex"}]
    }));
    let received = || std::fs::read(&keylog).unwrap_or_default();

    let mut gui = sandbox.launch();
    wait_for(&mut gui, "stub agent ready", 30, |h| {
        find(h, "KEYLOG READY")
    });
    type_text(&mut gui, "a");
    wait_for(&mut gui, "the agent received a", 10, |_| {
        (received() == b"a").then_some(())
    });

    for round in 1..=3 {
        gui.get_by_label("Help").click();
        wait_for(&mut gui, &format!("Help dialog (round {round})"), 10, |h| {
            find(h, "Esc closes it")
        });
        key(&mut gui, Key::Escape);
        wait_for(&mut gui, &format!("Help closed (round {round})"), 10, |h| {
            find(h, "Esc closes it").is_none().then_some(())
        });
        settle(&mut gui, 3);
    }

    type_text(&mut gui, "b");
    wait_for(&mut gui, "the agent received b", 10, |_| {
        received().ends_with(b"b").then_some(())
    });
    let bytes = received();
    assert_eq!(
        bytes,
        b"ab",
        "the dialog's Escape leaked into the Agent PTY: {:?}",
        String::from_utf8_lossy(&bytes).replace('\u{1b}', "^[")
    );
    close(gui);
}
