use super::*;

/// A CLI started from a Codex shell command reports a session other than the thread whose shell
/// started it; gsdv's own Agents get a blank `CODEX_THREAD_ID`.
#[test]
fn nested_in_codex_shell_only_for_an_inherited_other_thread() {
    let session = |id: &str| json!({ "hook_event_name": "Stop", "session_id": id });
    assert!(nested_in_codex_shell("t-outer", &session("t-inner")));
    assert!(nested_in_codex_shell("t-outer", &json!({})));
    assert!(!nested_in_codex_shell("", &session("t-agent")));
    assert!(!nested_in_codex_shell("t-agent", &session("t-agent")));
}

/// `CLAUDE_PID` names the Claude running the hook; its parent covers a non-exec wrapper.
#[cfg(unix)]
#[test]
fn claude_pids_names_the_process_and_its_parent() {
    let own = std::process::id();
    let parent = std::os::unix::process::parent_id();
    assert_eq!(claude_pids(&own.to_string()), vec![own, parent]);
    assert!(claude_pids("").is_empty());
    assert!(claude_pids("not-a-pid").is_empty());
}
