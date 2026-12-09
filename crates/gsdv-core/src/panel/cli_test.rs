use super::*;

fn parse(args: &[&str]) -> Result<PanelCommand, String> {
    parse_panel_args(args.iter().map(|arg| arg.to_string()), || {
        Ok("{\"op\":\"close\",\"panel\":\"s\"}".to_string())
    })
}

#[test]
fn open_with_md_file_binds_absolute_path() {
    let command = parse(&[
        "open",
        "--id",
        "plan",
        "--title",
        "计划",
        "--layout",
        "right",
        "--md-file",
        "plan.md",
    ])
    .unwrap();
    assert_eq!(command.panel, "plan");
    let event = &command.events[0];
    assert_eq!(event["op"], "layout");
    assert_eq!(event["layout"], "right");
    let file = event["blocks"][0]["file"].as_str().unwrap();
    assert!(Path::new(file).is_absolute() && file.ends_with("plan.md"));
}

#[test]
fn set_append_status_close_build_events() {
    let set = parse(&[
        "set", "--id", "p", "--block", "s", "--value", "0.5", "--label", "half",
    ])
    .unwrap();
    assert_eq!(
        set.events[0],
        json!({"op": "set", "id": "s", "value": 0.5, "label": "half"})
    );
    let append = parse(&[
        "append",
        "--id",
        "b",
        "--block",
        "l",
        "--rows",
        "[{\"t\":1}]",
    ])
    .unwrap();
    assert_eq!(append.events[0]["rows"], json!([{"t": 1}]));
    let lines = parse(&[
        "append", "--id", "b", "--block", "l", "--line", "a", "--line", "b",
    ])
    .unwrap();
    assert_eq!(lines.events[0]["lines"], json!(["a", "b"]));
    let status = parse(&["status", "--id", "b", "--state", "ok"]).unwrap();
    assert_eq!(status.events[0], json!({"op": "status", "state": "ok"}));
    assert_eq!(
        parse(&["close", "--id", "b"]).unwrap().events[0],
        json!({"op": "close"})
    );
}

#[test]
fn send_validates_raw_events_and_reads_stdin() {
    let command = parse(&["send", "-"]).unwrap();
    assert_eq!(command.panel, "s");
    let error = parse(&["send", "--id", "x", "{\"op\":\"boom\"}"]).unwrap_err();
    assert!(error.contains("unknown op `boom`"), "{error}");
}

#[test]
fn missing_required_flags_report_usage() {
    assert!(
        parse(&["set", "--id", "p", "--value", "1"])
            .unwrap_err()
            .contains("--block")
    );
    assert!(parse(&["close"]).unwrap_err().contains("--id"));
    assert!(
        parse(&["fly"])
            .unwrap_err()
            .contains("unknown panel action")
    );
}

/// `panel send` 的 stdin 读到 EOF 就返回全部内容。
#[test]
fn send_stdin_reads_until_eof() {
    let text = read_with_idle_timeout(
        std::io::Cursor::new(b"{\"op\":\"close\"}".to_vec()),
        Duration::from_secs(5),
    )
    .unwrap();
    assert_eq!(text, "{\"op\":\"close\"}");
}

/// stdin 一直不关（没有数据也没有 EOF）时报错，而不是永远挂着。
#[test]
fn send_stdin_without_eof_times_out() {
    struct NeverReady;
    impl Read for NeverReady {
        fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
            std::thread::sleep(Duration::from_secs(3600));
            Ok(0)
        }
    }
    let started = std::time::Instant::now();
    let error = read_with_idle_timeout(NeverReady, Duration::from_millis(50)).unwrap_err();
    assert!(error.contains("no end of input"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// stdin 读取错误（例如终端检测后的读取失败）原样作为 send 错误返回。
#[test]
fn send_stdin_error_is_reported() {
    let error = parse_panel_args(["send".to_string(), "--id".into(), "x".into()], || {
        Err("send: stdin is a terminal".to_string())
    })
    .unwrap_err();
    assert!(error.contains("stdin is a terminal"));
}

/// gsdv-panel skill 文档里每个 `panel …` heredoc 示例都必须是合法事件；讲解示例要用多种块。
#[test]
fn skill_heredoc_send_examples_are_valid_events() {
    let docs = [
        include_str!("../../../../assets/skills/gsdv-panel/SKILL.md"),
        include_str!("../../../../assets/skills/gsdv-panel/explain.md"),
        include_str!("../../../../assets/skills/gsdv-panel/blocks.md"),
        include_str!("../../../../assets/skills/gsdv-panel/watch.md"),
        include_str!("../../../../assets/skills/gsdv-panel/troubleshooting.md"),
    ];
    let mut examples = 0;
    let mut explain_seen = false;
    for doc in docs {
        for (index, _) in doc.match_indices("<<'JSON'") {
            let line_start = doc[..index].rfind('\n').map_or(0, |at| at + 1);
            let args = doc[line_start..index]
                .split_whitespace()
                .skip(1)
                .map(str::to_string)
                .collect::<Vec<_>>();
            if args.first().map(String::as_str) != Some("panel") {
                continue;
            }
            let rest = &doc[index..];
            let rest = &rest[rest.find('\n').expect("heredoc body") + 1..];
            let body = &rest[..rest.find("\nJSON\n").expect("heredoc end")];
            if body.contains('…') {
                continue; // 语法示意（`…blocks…`），不是可运行示例
            }
            let command = parse_panel_args(args.into_iter().skip(1), || Ok(body.to_string()))
                .unwrap_or_else(|error| panic!("invalid skill example: {error}\n{body}"));
            examples += 1;
            if command.panel == "explain" {
                explain_seen = true;
                for block in ["row", "md", "chart", "stat", "steps", "table"] {
                    assert!(
                        body.contains(&format!("\"type\":\"{block}\"")),
                        "explain example lacks {block}"
                    );
                }
            }
        }
    }
    assert!(examples >= 3, "found {examples} heredoc examples");
    assert!(explain_seen);
}

use super::client::AckOutcome;
use crate::panel::ack::EventAck;

fn report(outcome: &AckOutcome, events: &[Value]) -> (i32, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = report_outcome(outcome, "plan", events, &mut stdout, &mut stderr);
    (code, String::from_utf8(stderr).unwrap())
}

#[test]
fn rejected_event_exits_1_with_error_and_hint() {
    let outcome = AckOutcome::Acked {
        acks: vec![EventAck::rejected(
        "set: unknown panel id `plna`",
        Some("did you mean `plan`? open panels: `plan`; use `gsdv panel open --id plna` (or a `layout` event) to create it".into()),
    )],
        viewport: None,
    };
    let (code, stderr) = report(&outcome, &[json!({"op": "set"})]);
    assert_eq!(code, EXIT_REJECTED);
    assert_eq!(
        stderr,
        "gsdv panel: error: set: unknown panel id `plna`\n  hint: did you mean `plan`? open panels: `plan`; use `gsdv panel open --id plna` (or a `layout` event) to create it\n"
    );
}

#[test]
fn multi_event_errors_name_the_event_index_and_op() {
    let outcome = AckOutcome::Acked {
        acks: vec![
            EventAck::ok(),
            EventAck::rejected("append: unknown block id `x`", None),
        ],
        viewport: None,
    };
    let events = [json!({"op": "layout"}), json!({"op": "append"})];
    let (code, stderr) = report(&outcome, &events);
    assert_eq!(code, EXIT_REJECTED);
    assert_eq!(
        stderr,
        "gsdv panel: error: event 1 (append): append: unknown block id `x`\n"
    );
}

#[test]
fn accepted_unsupported_and_timeout_exit_0() {
    assert_eq!(
        report(
            &AckOutcome::Acked {
                acks: vec![EventAck::ok()],
                viewport: None,
            },
            &[]
        ),
        (0, String::new())
    );
    assert_eq!(report(&AckOutcome::Unsupported, &[]), (0, String::new()));
    let (code, stderr) = report(&AckOutcome::TimedOut, &[]);
    assert_eq!(code, 0);
    assert!(stderr.contains("no acknowledgement from gsdv"), "{stderr}");
}

#[test]
fn read_acks_parses_hello_results_and_done() {
    let text = "{\"ack\":\"hello\",\"v\":1}\n{\"i\":0,\"ok\":false,\"error\":\"e\",\"hint\":\"h\"}\n{\"done\":true}\n";
    let outcome = client::read_acks(
        &mut std::io::Cursor::new(text),
        |_| {},
        Duration::from_secs(1),
        Duration::from_secs(2),
    );
    assert_eq!(
        outcome,
        AckOutcome::Acked {
            acks: vec![EventAck::rejected("e", Some("h".into()))],
            viewport: None,
        }
    );
    let eof_after_hello = client::read_acks(
        &mut std::io::Cursor::new("{\"ack\":\"hello\"}\n"),
        |_| {},
        Duration::from_secs(1),
        Duration::from_secs(2),
    );
    assert_eq!(eof_after_hello, AckOutcome::TimedOut);
    let old_server = client::read_acks(
        &mut std::io::Cursor::new(""),
        |_| {},
        Duration::from_secs(1),
        Duration::from_secs(2),
    );
    assert_eq!(old_server, AckOutcome::Unsupported);
}

/// 假 gsdv：读完客户端的帧（直到 EOF）后按 `reply` 回写，再保持连接 `hold` 不关。
#[cfg(unix)]
fn fake_server(
    reply: &'static str,
    hold: Duration,
) -> (std::path::PathBuf, std::thread::JoinHandle<()>) {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!(
        "gsdv-ack-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hook.sock");
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut sink = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stream, &mut sink);
        let _ = stream.write_all(reply.as_bytes());
        std::thread::sleep(hold);
    });
    (path, handle)
}

#[cfg(unix)]
#[test]
fn old_gsdv_that_never_acks_times_out_quietly() {
    let (path, server) = fake_server("", Duration::from_millis(800));
    let started = std::time::Instant::now();
    let outcome = client::send_oneshot_with(
        path.to_str().unwrap(),
        "p",
        &[json!({"op": "layout"})],
        Duration::from_millis(300),
        Duration::from_millis(600),
    )
    .unwrap();
    assert_eq!(outcome, AckOutcome::Unsupported);
    assert!(started.elapsed() < Duration::from_millis(700));
    assert_eq!(report(&outcome, &[]).0, 0);
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[cfg(unix)]
#[test]
fn busy_gsdv_that_acks_hello_only_reports_no_acknowledgement() {
    let (path, server) = fake_server("{\"ack\":\"hello\",\"v\":1}\n", Duration::from_millis(900));
    let outcome = client::send_oneshot_with(
        path.to_str().unwrap(),
        "p",
        &[json!({"op": "layout"})],
        Duration::from_millis(300),
        Duration::from_millis(600),
    )
    .unwrap();
    assert_eq!(outcome, AckOutcome::TimedOut);
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}
