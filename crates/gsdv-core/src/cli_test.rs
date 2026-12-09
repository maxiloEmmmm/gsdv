use super::*;

/// 测试辅助：把字符串切片变成参数列表。示例：`["-h"]` -> `vec!["-h"]`。
fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| arg.to_string()).collect()
}

#[test]
fn unknown_subcommand_is_rejected_but_flags_and_known_commands_pass() {
    assert_eq!(route(Some("pannel"), args(&[])), Route::Unknown("pannel"));
    assert_eq!(
        route(Some("panel"), args(&["open"])),
        Route::Command(Subcommand::Panel)
    );
    assert_eq!(route(Some("tui"), args(&[])), Route::Tui);
    assert_eq!(route(Some("--agent"), args(&["claude"])), Route::Gui);
    assert_eq!(route(None, args(&[])), Route::Gui);
}

#[test]
fn help_and_version_flags_never_start_the_app() {
    let help = Route::Info(InfoRequest::Help);
    assert_eq!(route(Some("--help"), args(&[])), help);
    assert_eq!(route(Some("help"), args(&[])), help);
    assert_eq!(route(Some("--agent"), args(&["claude", "-h"])), help);
    assert_eq!(route(Some("tui"), args(&["-h"])), help);
    assert_eq!(
        route(Some("--version"), args(&[])),
        Route::Info(InfoRequest::Version)
    );
    // A misspelled command asking for help still gets the usage.
    assert_eq!(route(Some("pannel"), args(&["--help"])), help);
    // Other subcommands print their own usage.
    assert_eq!(
        route(Some("watch"), args(&["--help"])),
        Route::Command(Subcommand::Watch)
    );
    assert_eq!(
        route(Some("panel"), args(&["-h"])),
        Route::Command(Subcommand::Panel)
    );
}
