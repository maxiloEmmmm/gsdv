//! GUI E2E: the web page's user name and password in Settings: the defaults show, a typed password is
//! stored, the server takes it at once and drops who was connected with the old one.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;
use std::io::{Read, Write};

/// The status of a plain GET of a WebSocket address with `login` as HTTP Basic (base64), which the server
/// answers by itself. Example: a wrong one -> Some(401), the right one -> Some(400); nobody listens ->
/// None.
fn status(port: u16, login: &str) -> Option<u16> {
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
    let wait = Some(std::time::Duration::from_millis(500));
    stream.set_read_timeout(wait).ok()?;
    let request = format!(
        "GET /api/workspace/ws HTTP/1.1\r\nHost: x\r\nAuthorization: Basic {login}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut head = [0; 12];
    stream.read_exact(&mut head).ok()?;
    std::str::from_utf8(&head[9..]).ok()?.parse().ok()
}

/// Example: "7" typed behind "123123" -> the store has "1231237", the old password gets 401.
#[test]
fn the_web_password_is_changed_in_settings() {
    let sandbox = Sandbox::new("weblogin");
    sandbox.stub("codex", "#!/bin/sh\nexec cat\n");
    let port = {
        let free = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        free.local_addr().unwrap().port()
    };
    let workspace = sandbox.dir("ws");
    sandbox.write_store(&json!({
        "active": 0, "language": "english", "rail_collapsed": false,
        "runtime_settings": {"remote_server_enabled": true, "remote_server_host": "127.0.0.1",
            "remote_server_port": port, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex"}],
    }));
    let mut gui = sandbox.launch();
    let settings = wait_for(&mut gui, "Settings in the rail", 30, |h| {
        find_exact(h, "Settings", 0.0..400.0)
    });
    // A page connected with the old password.
    let mut page = std::net::TcpStream::connect(("127.0.0.1", port)).expect("the server listens");
    page.set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    click(&mut gui, settings.center());
    let field = wait_for(&mut gui, "the default password", 30, |h| {
        let found = find_exact(h, "123123", 0.0..WINDOW.x);
        if found.is_none() {
            wheel(h, (WINDOW / 2.0).to_pos2(), 0.0, -80.0);
        }
        found
    });
    // The wheel goes on for a few frames.
    settle(&mut gui, 30);
    let field = find_exact(&gui, "123123", field.left() - 1.0..WINDOW.x).expect("still in sight");
    assert!(find_exact(&gui, "admin", 0.0..WINDOW.x).is_some());
    shot(&mut gui, "settings_web_login");
    // Behind its last digit.
    click(&mut gui, egui::pos2(field.right() + 12.0, field.center().y));
    settle(&mut gui, 3);
    type_text(&mut gui, "7");
    wait_for(&mut gui, "the store has it", 20, |_| {
        let store = sandbox.read_store();
        (store["runtime_settings"]["remote_server_password"] == "1231237").then_some(())
    });
    // "admin:1231237", then the old one.
    wait_for(&mut gui, "the server takes the new one", 20, |_| {
        (status(port, "YWRtaW46MTIzMTIzNw==") == Some(400)).then_some(())
    });
    assert_eq!(status(port, "YWRtaW46MTIzMTIz"), Some(401));
    let left = page.read(&mut [0; 1]);
    assert_eq!(left.expect("ended, not waiting"), 0, "the old page is off");
    println!("PASS settings: the web password is stored and used at once");
    close(gui);
}
