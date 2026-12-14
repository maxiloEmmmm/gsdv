//! GUI E2E: the Escape that closes a dialog belongs to the dialog only; the Agent terminal
//! underneath never receives the ESC byte (one consumer per input). Once the child turns on mouse
//! reporting, the wheel reaches it on both axes with modifiers, and press / drag / release arrive
//! as exact SGR and normal-mode reports.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Event, Key, Modifiers, PointerButton};
use egui_kittest::kittest::Queryable;
use serde_json::json;

/// Open Help over the Agent view and close it with Escape, several rounds (the leak was a
/// same-frame race); the stub agent's raw PTY log must hold exactly the typed text. Then the stub
/// turns on SGR mouse reporting and wheel events over the terminal arrive as reports.
///
/// Example: type `a`, 3 x (Help -> Escape), type `b` -> the agent received `ab`, no `^[`;
/// type `m` (stub enables mouse 1000 + 1006) -> wheel right -> `ESC[<67;…M`, wheel left -> 66,
/// Shift+horizontal (macOS Shift+wheel) -> 70, Shift+vertical -> 68 / 69, plain down -> 65;
/// left press at cell 1 / drag to cell 5 / release -> `ESC[<0;1;1M ESC[<32;5;1M ESC[<0;5;1m`;
/// type `n` (SGR off) -> the same drag in normal encoding, release as button 3.
#[test]
fn escape_closing_help_never_reaches_the_agent_terminal_and_the_wheel_does() {
    let sandbox = Sandbox::new("esc");
    let workspace = sandbox.dir("escws");
    std::fs::write(workspace.join("README.md"), "# Escape\n").unwrap();
    let keylog = sandbox.root.join("agent-keys.bin");
    // Raw PTY: every byte is appended to the log at once and echoed `cat -v` style.
    let stub = format!(
        "#!/bin/sh\nstty raw -echo\nprintf 'KEYLOG READY\\r\\n'\nexec perl -e 'open(my $f, \">>\", $ARGV[0]) or die; \
         binmode $f; $| = 1; while (sysread(STDIN, my $b, 1)) {{ syswrite($f, $b); syswrite(STDOUT, $b eq \"\\e\" ? \"^[\" : $b); \
         syswrite(STDOUT, \"\\e[?1000h\\e[?1002h\\e[?1006h\") if $b eq \"m\"; \
         syswrite(STDOUT, \"\\e[?1006l\") if $b eq \"n\"; }}' '{}'\n",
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

    // `m` makes the stub turn on SGR mouse reporting; from then on the wheel is the child's.
    type_text(&mut gui, "m");
    wait_for(&mut gui, "the agent received m", 10, |_| {
        received().ends_with(b"m").then_some(())
    });
    settle(&mut gui, 10);
    let over = find(&gui, "KEYLOG READY").expect("terminal text").center();
    // (dx, dy, modifiers, SGR button): egui's raw wheel keeps the platform's axis.
    let cases = [
        (-120.0, 0.0, Modifiers::NONE, 67),
        (120.0, 0.0, Modifiers::NONE, 66),
        (120.0, 0.0, Modifiers::SHIFT, 70),
        (0.0, 120.0, Modifiers::SHIFT, 68),
        (0.0, -120.0, Modifiers::SHIFT, 69),
        (0.0, -120.0, Modifiers::NONE, 65),
    ];
    for (dx, dy, modifiers, button) in cases {
        let seen = received().len();
        wheel_with(&mut gui, over, dx, dy, modifiers);
        let report = format!("\u{1b}[<{button};");
        wait_for(&mut gui, &format!("wheel report {button}"), 10, |_| {
            let fresh = String::from_utf8_lossy(&received()[seen..]).into_owned();
            (fresh.starts_with(&report) && fresh.ends_with('M')).then_some(())
        });
    }

    // Press, drag and release with the left button, in SGR and then in normal (X11) encoding.
    // The first painted row starts at the grid origin; its 12 monospace cells give the cell size.
    let text = find(&gui, "KEYLOG READY").expect("terminal text");
    let cell = egui::vec2(text.width() / 12.0, text.height());
    let at = |column: f32| text.min + egui::vec2((column + 0.5) * cell.x, 0.5 * cell.y);
    let (from, to) = (at(0.0), at(4.0));
    let drag = |gui: &mut egui_kittest::Harness<'static, Gui>, expected: &[u8], what: &str| {
        let seen = received().len();
        gui.event(Event::PointerMoved(from));
        gui.event(Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        gui.step();
        gui.event(Event::PointerMoved(to));
        gui.step();
        gui.event(Event::PointerButton {
            pos: to,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        gui.step();
        wait_for(gui, what, 10, |_| {
            (received().len() >= seen + expected.len()).then_some(())
        });
        settle(gui, 3);
        let fresh = received()[seen..].to_vec();
        assert_eq!(
            fresh,
            expected,
            "{what}: {:?}",
            String::from_utf8_lossy(&fresh).replace('\u{1b}', "^[")
        );
    };
    // SGR: press `M`, drag = 32 + button, release `m` with the released button (xterm ctlseqs).
    drag(
        &mut gui,
        b"\x1b[<0;1;1M\x1b[<32;5;1M\x1b[<0;5;1m",
        "SGR press / drag / release",
    );
    // `n` makes the stub turn SGR off: normal encoding, 32 + code / column / row in one byte each,
    // release reported as button 3.
    type_text(&mut gui, "n");
    wait_for(&mut gui, "the agent received n", 10, |_| {
        received().ends_with(b"n").then_some(())
    });
    settle(&mut gui, 10);
    drag(
        &mut gui,
        b"\x1b[M\x20\x21\x21\x1b[M\x40\x25\x21\x1b[M\x23\x25\x21",
        "normal press / drag / release",
    );
    close(gui);
}
