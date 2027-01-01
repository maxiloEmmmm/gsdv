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
    let first = std::env::args().nth(1);
    // 子命令的其余参数只在它自己的解析里读取：`watch` 需要 OsString（参数可能不是 UTF-8）。
    match route(first.as_deref(), std::env::args().skip(2)) {
        Route::Command(command) => Invocation::Exit(run_subcommand(command)),
        // 只打印用法 / 版本：不安装全局 hook / skill、不启动 GUI（agent 常用 `--help` 探索命令）。
        Route::Info(InfoRequest::Help) => {
            print!("{USAGE}");
            Invocation::Exit(0)
        }
        Route::Info(InfoRequest::Version) => {
            println!("gsdv {}", env!("CARGO_PKG_VERSION"));
            Invocation::Exit(0)
        }
        Route::Unknown(command) => {
            eprintln!("gsdv: unknown subcommand `{command}`\n{USAGE}");
            Invocation::Exit(2)
        }
        Route::Tui => match parse_tui_fps(std::env::args().skip(2)) {
            Ok(fps) => Invocation::Tui(fps),
            Err(error) => {
                eprintln!("{error}");
                Invocation::Exit(2)
            }
        },
        Route::Gui => Invocation::Gui,
    }
}

/// 运行一个自己处理参数（含 `--help`）的子命令并返回退出码。
///
/// 适用场景：`dispatch` 已确定子命令。示例：`Nmk` + `["list"]` -> 0。
fn run_subcommand(command: Subcommand) -> i32 {
    match command {
        Subcommand::AgentStatusHook => exit_status(crate::agent_status_hook::run_from_stdin()),
        Subcommand::Watch => crate::panel::watch::run_watch(std::env::args_os().skip(2)),
        Subcommand::Panel => crate::panel::cli::run_panel(std::env::args().skip(2)),
        Subcommand::Nmk => crate::nmk_cli::run_cli(std::env::args().skip(2)),
        Subcommand::Lease => crate::lease_cli::run(std::env::args().skip(2)),
        Subcommand::Verify => crate::verify::cli::run(std::env::args().skip(2)),
        Subcommand::Spec => crate::spec_cli::run(std::env::args().skip(2)),
        Subcommand::ChartCheck => crate::chart_check::run(std::env::args().skip(2)),
        Subcommand::HookClient => exit_status(crate::hook::run_hook_client_from_args(
            std::env::args().skip(2),
        )),
        // route 把这两个分到 Info / Tui，不会走到这里。
        Subcommand::Help | Subcommand::Tui => unreachable!("handled by route"),
    }
}

/// 把子命令结果变成退出码，并打印错误。示例：`Err("boom")` -> 打印后 1。
fn exit_status(result: anyhow::Result<()>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error:#}");
            1
        }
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
  gsdv lease list|acquire|take|release ...   test-machine leases of the workspace (.gsdv/machines.json)
  gsdv lease setup gsdv|local                record how the workspace uses test machines
  gsdv verify list|run|show ...              run the tests of a repository as gsdv does for NMK
  gsdv verify setup gsdv                     record that gsdv runs the workspace's tests itself
  gsdv spec graph [--format json|g6]   read-only relation graph of every repo's gsdv-spec
  gsdv chart-check [--strict] [--render] [--width N] <file.md|spec.json|->...   check ```chart blocks
  gsdv hook-client ...             internal: agent hook forwarding

`gsdv watch --help`, `gsdv panel --help` and `gsdv chart-check --help` describe each command.
";

/// 已知子命令；GUI 自己的参数都是 `--` 开头的 flag。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subcommand {
    /// Agent 状态 hook（stdin 读事件）。
    AgentStatusHook,
    /// 运行命令并把 `::gsdv` 行转发到 Live Panel。
    Watch,
    /// 一次性 Live Panel 更新。
    Panel,
    /// NMK 协议命令。
    Nmk,
    /// 工作区测试机租约。
    Lease,
    /// 反复跑仓库的测试。
    Verify,
    /// 规格命令（`spec graph`）。
    Spec,
    /// 校验 ```chart 块。
    ChartCheck,
    /// 内部：agent hook 转发。
    HookClient,
    /// 启动终端前端。
    Tui,
    /// 打印顶层用法。
    Help,
}

impl Subcommand {
    /// 解析第一个参数。示例：`"panel"` -> `Some(Panel)`；`"pannel"` / `"--agent"` -> `None`。
    fn parse(arg: &str) -> Option<Self> {
        Some(match arg {
            "agent-status-hook" => Self::AgentStatusHook,
            "watch" => Self::Watch,
            "panel" => Self::Panel,
            "nmk" => Self::Nmk,
            "lease" => Self::Lease,
            "verify" => Self::Verify,
            "spec" => Self::Spec,
            "chart-check" => Self::ChartCheck,
            "hook-client" => Self::HookClient,
            "tui" => Self::Tui,
            "help" => Self::Help,
            _ => return None,
        })
    }
}

/// 进程参数的去向。
#[derive(Debug, PartialEq, Eq)]
enum Route<'a> {
    /// 交给子命令（它自己处理 `--help`）。
    Command(Subcommand),
    /// 只打印用法或版本。
    Info(InfoRequest),
    /// 拼错的子命令：不应静默启动 GUI。
    Unknown(&'a str),
    /// 启动终端前端。
    Tui,
    /// 启动桌面前端。
    Gui,
}

/// `gsdv --help` / `-h` / `--version` / `-V` 请求。
#[derive(Debug, PartialEq, Eq)]
enum InfoRequest {
    /// 打印顶层用法。
    Help,
    /// 打印版本。
    Version,
}

/// 按第一个参数和其余参数决定去向；`rest` 只在 GUI / `tui` / 未知参数时读取。
///
/// 适用场景：`dispatch`。示例：`("tui", ["-h"])` -> `Info(Help)`；`("watch", ["--help"])` -> `Command(Watch)`。
fn route<'a>(first: Option<&'a str>, rest: impl IntoIterator<Item = String>) -> Route<'a> {
    let command = first.and_then(Subcommand::parse);
    match command {
        Some(Subcommand::Help) => return Route::Info(InfoRequest::Help),
        Some(Subcommand::Tui) | None => {}
        Some(command) => return Route::Command(command),
    }
    // GUI / `tui` 的 flag 之后出现的 `--help` / `--version` 也算。
    let info = first
        .map(str::to_string)
        .into_iter()
        .chain(rest)
        .find_map(|arg| match arg.as_str() {
            "--help" | "-h" => Some(InfoRequest::Help),
            "--version" | "-V" => Some(InfoRequest::Version),
            _ => None,
        });
    if let Some(info) = info {
        return Route::Info(info);
    }
    match (first, command) {
        (_, Some(Subcommand::Tui)) => Route::Tui,
        (Some(arg), None) if !arg.starts_with('-') => Route::Unknown(arg),
        _ => Route::Gui,
    }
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
