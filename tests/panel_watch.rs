//! `gsdv watch` / `gsdv panel` 端到端：真实二进制 + 假 hook socket。
#![cfg(unix)]

use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn temp_dir(name: &str) -> PathBuf {
    // unix socket 路径有长度上限：放在 /tmp 下的短目录。
    let dir = PathBuf::from(format!("/tmp/gsdvpt-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn gsdv(home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_gsdv"));
    command
        .env("HOME", home)
        .env("GSDV_STORE_PATH", home.join("store"))
        .env_remove("GSDV_HOOK_ENDPOINT")
        .env_remove("GSDV_PANEL_SCOPE");
    command
}

fn sh(home: &Path, script: &str, watch_args: &[&str]) -> Output {
    let mut command = gsdv(home);
    command
        .arg("watch")
        .args(watch_args)
        .args(["--", "sh", "-c", script]);
    command.output().unwrap()
}

/// 一条连接收到的全部帧（payload 去掉 `panel:` 前缀后的 JSON）与首帧到达时间。
#[derive(Debug, Clone)]
struct Connection {
    frames: Vec<Value>,
    first_at: Instant,
}

/// 假 hook server：记录每条连接的帧。
struct FakeHook {
    endpoint: PathBuf,
    connections: Arc<Mutex<Vec<Connection>>>,
}

impl FakeHook {
    fn start(dir: &Path) -> Self {
        let endpoint = dir.join("hook.sock");
        let listener = UnixListener::bind(&endpoint).unwrap();
        let connections = Arc::new(Mutex::new(Vec::new()));
        let shared = connections.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let shared = shared.clone();
                std::thread::spawn(move || {
                    let index = {
                        let mut connections = shared.lock().unwrap();
                        connections.push(Connection {
                            frames: Vec::new(),
                            first_at: Instant::now(),
                        });
                        connections.len() - 1
                    };
                    loop {
                        let mut len = [0_u8; 4];
                        if stream.read_exact(&mut len).is_err() {
                            return;
                        }
                        let mut payload = vec![0_u8; u32::from_be_bytes(len) as usize];
                        if stream.read_exact(&mut payload).is_err() {
                            return;
                        }
                        let text = String::from_utf8(payload).unwrap();
                        let json = text.strip_prefix("panel:").expect("panel key");
                        shared.lock().unwrap()[index]
                            .frames
                            .push(serde_json::from_str(json).unwrap());
                    }
                });
            }
        });
        Self {
            endpoint,
            connections,
        }
    }

    fn connections(&self) -> Vec<Connection> {
        // 等连接上的最后一帧落地。
        std::thread::sleep(Duration::from_millis(150));
        self.connections.lock().unwrap().clone()
    }
}

/// 连接里除 hello / bye 外的全部事件。
fn events(connection: &Connection) -> Vec<Value> {
    connection
        .frames
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .cloned()
        .collect()
}

fn ops(connection: &Connection) -> Vec<String> {
    events(connection)
        .iter()
        .map(|event| event["op"].as_str().unwrap_or("").to_string())
        .collect()
}

#[test]
fn watch_passes_stdout_and_stderr_through_byte_exact_minus_markers() {
    let home = temp_dir("fidelity");
    let script = r#"printf 'a\n'; printf '::gsdv {"op":"close"}\n'; printf '\377\000bin\r\n';
printf '::gsdv not-json\n' >&2; printf 'err ' >&2; printf 'tail-no-newline'"#;
    let output = sh(&home, script, &[]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"a\n\xff\x00bin\r\ntail-no-newline");
    assert_eq!(output.stderr, b"::gsdv not-json\nerr ");
}

#[test]
fn watch_passes_stdin_through() {
    let home = temp_dir("stdin");
    let mut child = gsdv(&home)
        .args(["watch", "--", "cat"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"line1\n::gsdv {\"op\":\"close\"}\nline2")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.stdout, b"line1\nline2");
}

#[test]
fn watch_reports_exit_codes_and_signals_like_a_shell() {
    let home = temp_dir("exit");
    assert_eq!(sh(&home, "exit 7", &[]).status.code(), Some(7));
    assert_eq!(sh(&home, "kill -TERM $$", &[]).status.code(), Some(143));
    let missing = gsdv(&home)
        .args(["watch", "--", "/definitely/not/a/command"])
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(127));
}

#[test]
fn watch_degrades_silently_when_socket_is_unreachable() {
    let home = temp_dir("degrade");
    let output = gsdv(&home)
        .env("GSDV_HOOK_ENDPOINT", home.join("missing.sock"))
        .args(["watch", "--panel", "--", "sh", "-c"])
        .arg("echo one; echo '::gsdv {\"op\":\"close\"}'; exit 3")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout, b"one\n");
    assert!(output.stderr.is_empty(), "{:?}", output.stderr);
}

#[test]
fn watch_without_panel_flag_opens_nothing_for_plain_commands() {
    let home = temp_dir("plain");
    let hook = FakeHook::start(&home);
    let output = gsdv(&home)
        .env("GSDV_HOOK_ENDPOINT", &hook.endpoint)
        .args(["watch", "--", "sh", "-c", "echo hi; sleep 0.3; echo bye"])
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"hi\nbye\n");
    assert!(hook.connections().is_empty());
}

#[test]
fn watch_panel_flag_opens_default_panel_immediately_with_log_and_status() {
    let home = temp_dir("default");
    let hook = FakeHook::start(&home);
    let started = Instant::now();
    let output = gsdv(&home)
        .env("GSDV_HOOK_ENDPOINT", &hook.endpoint)
        .env("GSDV_PANEL_SCOPE", "{\"workspace\":\"/w\"}")
        .args(["watch", "--panel", "--id", "t", "--", "sh", "-c"])
        .arg("echo hi; sleep 0.5; echo bye; exit 1")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let connections = hook.connections();
    assert_eq!(connections.len(), 1);
    let connection = &connections[0];
    assert!(connection.first_at.duration_since(started) < Duration::from_millis(400));
    let hello = &connection.frames[0]["hello"];
    assert_eq!(hello["panel"], "t");
    assert_eq!(hello["producer"], "watch");
    assert_eq!(hello["scope"], "{\"workspace\":\"/w\"}");
    assert!(connection.frames.last().unwrap().get("bye").is_some());
    let events = events(connection);
    assert_eq!(events[0]["op"], "layout");
    assert_eq!(events[0]["blocks"][1]["id"], "_log");
    let logged = events
        .iter()
        .filter(|event| event["op"] == "append")
        .flat_map(|event| event["lines"].as_array().unwrap().clone())
        .collect::<Vec<_>>();
    let initial = events[0]["blocks"][1]["text"].as_array().unwrap().clone();
    let all = initial.into_iter().chain(logged).collect::<Vec<_>>();
    assert_eq!(all, vec![Value::from("hi"), Value::from("bye")]);
    let status = events.iter().find(|event| event["op"] == "status").unwrap();
    assert_eq!(status["state"], "failed");
}

#[test]
fn watch_panel_delay_skips_quick_commands_and_defers_slow_ones() {
    let home = temp_dir("delay");
    let hook = FakeHook::start(&home);
    let quick = gsdv(&home)
        .env("GSDV_HOOK_ENDPOINT", &hook.endpoint)
        .args([
            "watch",
            "--panel",
            "--delay",
            "1500",
            "--",
            "sh",
            "-c",
            "echo fast",
        ])
        .output()
        .unwrap();
    assert_eq!(quick.stdout, b"fast\n");
    assert!(hook.connections().is_empty(), "quick command opens nothing");

    let started = Instant::now();
    gsdv(&home)
        .env("GSDV_HOOK_ENDPOINT", &hook.endpoint)
        .args([
            "watch",
            "--panel",
            "--delay",
            "400",
            "--",
            "sh",
            "-c",
            "echo slow; sleep 1",
        ])
        .output()
        .unwrap();
    let connections = hook.connections();
    assert_eq!(connections.len(), 1);
    let opened_after = connections[0].first_at.duration_since(started);
    assert!(
        opened_after >= Duration::from_millis(350),
        "{opened_after:?}"
    );
    assert_eq!(events(&connections[0])[0]["blocks"][1]["text"][0], "slow");
}

#[test]
fn watch_script_events_from_markers_and_side_fd_interleave_in_order() {
    let home = temp_dir("events");
    let hook = FakeHook::start(&home);
    let script = r#"
echo '::gsdv {"op":"layout","title":"demo","blocks":[{"id":"p","type":"progress","value":0},{"id":"l","type":"log"}]}'
echo out1
echo '::gsdv {"op":"append","id":"l","lines":["from-stderr"]}' >&2
echo '{"op":"append","id":"l","lines":["from-fd"]}' >&$GSDV_PANEL_FD
echo '{"op":"append","id":"l","lines":["from-pipe"]}' > "$GSDV_PANEL_PIPE"
echo '::gsdv {"op":"set","id":"p","value":1}'
echo out2
"#;
    let output = gsdv(&home)
        .env("GSDV_HOOK_ENDPOINT", &hook.endpoint)
        .args(["watch", "--", "sh", "-c", script])
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"out1\nout2\n");
    assert!(output.stderr.is_empty());
    let connections = hook.connections();
    assert_eq!(connections.len(), 1);
    let ops = ops(&connections[0]);
    assert_eq!(ops[0], "layout", "watch's own title layout first: {ops:?}");
    assert_eq!(ops.iter().filter(|op| *op == "layout").count(), 2);
    assert_eq!(ops.iter().filter(|op| *op == "append").count(), 3);
    assert!(ops.contains(&"set".to_string()));
    assert_eq!(ops.last().unwrap(), "status");
}

#[test]
fn panel_cli_sends_oneshot_hello_and_events() {
    let home = temp_dir("cli");
    let hook = FakeHook::start(&home);
    let output = gsdv(&home)
        .env("GSDV_HOOK_ENDPOINT", &hook.endpoint)
        .current_dir(&home)
        .args(["panel", "open", "--id", "plan", "--md-file", "plan.md"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let connections = hook.connections();
    let connection = &connections[0];
    assert_eq!(connection.frames[0]["hello"]["oneshot"], true);
    let event = &events(connection)[0];
    assert_eq!(
        event["blocks"][0]["file"],
        home.canonicalize()
            .unwrap()
            .join("plan.md")
            .display()
            .to_string()
    );
    // 不在 gsdv 里：静默成功。
    let outside = gsdv(&home)
        .args(["panel", "close", "--id", "plan"])
        .output()
        .unwrap();
    assert_eq!(outside.status.code(), Some(0));
    assert!(outside.stderr.is_empty());
    // 参数错误：非零并给出用法。
    let bad = gsdv(&home)
        .args(["panel", "set", "--id", "x"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
}
