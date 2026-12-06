//! Commands accepted by the gsdv executable and by its agent hooks.

/// Result of dispatching the process arguments, e.g. `tui --fps 4` requests a terminal session.
pub enum Invocation {
    /// A command has completed with this process exit status.
    Exit(i32),
    /// Start the desktop workspace.
    Gui,
    /// Start the terminal workspace with the requested maximum frame rate.
    Tui(u16),
}

/// Handle shell commands before selecting a workspace frontend, e.g. `nmk list` exits after its reply.
pub fn dispatch() -> Invocation {
    let first_arg = std::env::args().nth(1);
    if first_arg.as_deref() == Some("agent-status-hook") {
        if let Err(error) = crate::agent_status_hook::run_from_stdin() {
            eprintln!("{error:#}");
            return Invocation::Exit(1);
        }
        return Invocation::Exit(0);
    }
    if first_arg.as_deref() == Some("watch") {
        return Invocation::Exit(crate::panel::watch::run_watch(std::env::args_os().skip(2)));
    }
    if first_arg.as_deref() == Some("panel") {
        return Invocation::Exit(crate::panel::cli::run_panel(std::env::args().skip(2)));
    }
    if first_arg.as_deref() == Some("nmk") {
        return Invocation::Exit(crate::nmk_socket::run_cli(std::env::args().skip(2)));
    }
    if first_arg.as_deref() == Some("chart-check") {
        return Invocation::Exit(crate::chart_check::run(std::env::args().skip(2)));
    }
    if first_arg.as_deref() == Some("hook-client") {
        if let Err(error) = crate::hook::run_hook_client_from_args(std::env::args().skip(2)) {
            eprintln!("{error:#}");
            return Invocation::Exit(1);
        }
        return Invocation::Exit(0);
    }
    // 只打印用法 / 版本：不安装全局 hook / skill、不启动 GUI（agent 常用 `--help` 探索命令）。
    match info_request(first_arg.as_deref(), std::env::args().skip(1)) {
        Some(InfoRequest::Help) => {
            print!("{USAGE}");
            return Invocation::Exit(0);
        }
        Some(InfoRequest::Version) => {
            println!("gsdv {}", env!("CARGO_PKG_VERSION"));
            return Invocation::Exit(0);
        }
        None => {}
    }
    if let Some(command) = unknown_subcommand(first_arg.as_deref()) {
        eprintln!("gsdv: unknown subcommand `{command}`\n{USAGE}");
        return Invocation::Exit(2);
    }
    if first_arg.as_deref() == Some("tui") {
        match parse_tui_fps(std::env::args().skip(2)) {
            Ok(fps) => Invocation::Tui(fps),
            Err(error) => {
                eprintln!("{error}");
                return Invocation::Exit(2);
            }
        }
    } else {
        Invocation::Gui
    }
}

/// 顶层用法（`gsdv --help`）。
const USAGE: &str = "\
usage:
  gsdv [--agent codex|claude]      start the desktop app (installs ~/.gsdv/hooks and agent skills)
  gsdv tui [--fps N]               start the terminal UI
  gsdv watch [options] -- cmd ...  run a command, forwarding `::gsdv {json}` lines to a Live Panel
  gsdv panel open|set|append|status|close|send ...   one-shot Live Panel updates
  gsdv nmk --help                  list workspace agents, send work and resolve decisions
  gsdv chart-check [--strict] [--render] [--width N] <file.md|spec.json|->...   check ```chart blocks
  gsdv hook-client ...             internal: agent hook forwarding

`gsdv watch --help`, `gsdv panel --help` and `gsdv chart-check --help` describe each command.
";

#[derive(Debug, PartialEq, Eq)]
enum InfoRequest {
    Help,
    Version,
}

/// `gsdv --help` / `-h` / `help` / `--version`（GUI / `tui` 的 flag 之后出现也算）。
/// 其他子命令自己处理 `--help`。
fn info_request(
    first: Option<&str>,
    args: impl IntoIterator<Item = String>,
) -> Option<InfoRequest> {
    if first == Some("help") {
        return Some(InfoRequest::Help);
    }
    if first.is_some_and(|arg| arg != "tui" && SUBCOMMANDS.contains(&arg)) {
        return None;
    }
    args.into_iter().find_map(|arg| match arg.as_str() {
        "--help" | "-h" => Some(InfoRequest::Help),
        "--version" | "-V" => Some(InfoRequest::Version),
        _ => None,
    })
}

/// 已知子命令；GUI 自己的参数都是 `--` 开头的 flag。
const SUBCOMMANDS: [&str; 7] = [
    "agent-status-hook",
    "watch",
    "panel",
    "nmk",
    "chart-check",
    "hook-client",
    "tui",
];

/// 第一个参数既不是已知子命令、也不是 flag 时返回它（拼错的子命令不应静默启动 GUI）。
fn unknown_subcommand(first: Option<&str>) -> Option<&str> {
    first.filter(|arg| !arg.starts_with('-') && !SUBCOMMANDS.contains(arg))
}

/// 解析 TUI 专用帧率参数。
///
/// 适用场景：`gsdv tui --fps 4`。示例：未传参数 -> 4。
fn parse_tui_fps(args: impl IntoIterator<Item = String>) -> std::result::Result<u16, String> {
    let mut fps = 4_u16;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let value = if let Some(value) = arg.strip_prefix("--fps=") {
            Some(value.to_string())
        } else if arg == "--fps" {
            args.next()
        } else {
            None
        };
        let Some(value) = value else {
            continue;
        };
        fps = value
            .parse::<u16>()
            .map_err(|_| format!("invalid TUI fps: {value}"))?;
    }
    if !(1..=60).contains(&fps) {
        return Err(format!("TUI fps must be between 1 and 60, got {fps}"));
    }
    Ok(fps)
}

#[cfg(test)]
#[path = "cli_test.rs"]
mod tests;
