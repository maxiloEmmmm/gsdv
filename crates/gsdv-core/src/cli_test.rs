use super::*;

#[test]
fn unknown_subcommand_is_rejected_but_flags_and_known_commands_pass() {
    assert_eq!(unknown_subcommand(Some("pannel")), Some("pannel"));
    assert_eq!(unknown_subcommand(Some("panel")), None);
    assert_eq!(unknown_subcommand(Some("tui")), None);
    assert_eq!(unknown_subcommand(Some("--agent")), None);
    assert_eq!(unknown_subcommand(None), None);
}

#[test]
fn help_and_version_flags_never_start_the_app() {
    let args = |list: &[&str]| list.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
    assert_eq!(
        info_request(Some("--help"), args(&["--help"])),
        Some(InfoRequest::Help)
    );
    assert_eq!(
        info_request(Some("help"), args(&["help"])),
        Some(InfoRequest::Help)
    );
    assert_eq!(
        info_request(Some("--agent"), args(&["--agent", "claude", "-h"])),
        Some(InfoRequest::Help)
    );
    assert_eq!(
        info_request(Some("tui"), args(&["tui", "-h"])),
        Some(InfoRequest::Help)
    );
    assert_eq!(
        info_request(Some("--version"), args(&["--version"])),
        Some(InfoRequest::Version)
    );
    assert_eq!(info_request(None, args(&[])), None);
    assert_eq!(
        info_request(Some("--agent"), args(&["--agent", "codex"])),
        None
    );
    // Other subcommands print their own usage.
    assert_eq!(
        info_request(Some("watch"), args(&["watch", "--help"])),
        None
    );
    assert_eq!(info_request(Some("panel"), args(&["panel", "-h"])), None);
}
