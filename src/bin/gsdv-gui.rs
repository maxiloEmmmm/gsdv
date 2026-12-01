// egui render helpers and terminal/TUI painters deliberately take the borrowed
// pieces of state they need (ui, theme, rects, ids, callbacks) as plain
// arguments; bundling them into ad-hoc structs across ~50 call sites would add
// churn without clarity.
#![allow(clippy::too_many_arguments)]
// `AppEvent` carries wgpu handles (`ChartGpuReady`); proving it `Send + Sync`
// walks wgpu-core's nested types deeper than the default limit of 128.
#![recursion_limit = "256"]

#[allow(dead_code, unused_imports, unused_variables)]
#[path = "../ai/mod.rs"]
mod ai;
#[allow(dead_code, unused_imports, unused_variables)]
#[path = "../common/mod.rs"]
mod common;
#[allow(dead_code, unused_imports, unused_variables)]
#[path = "../gui/mod.rs"]
mod gui;
#[allow(dead_code, unused_imports, unused_variables)]
#[path = "../home.rs"]
mod home;
#[allow(dead_code, unused_imports, unused_variables)]
#[path = "../internal.rs"]
mod internal;
#[allow(dead_code, unused_imports, unused_variables)]
#[path = "../reviewer/mod.rs"]
mod reviewer;
#[allow(dead_code, unused_imports, unused_variables)]
#[path = "../scrolling.rs"]
mod scrolling;

use anyhow::{Context, Result};
use serde_json::Map;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(feature = "pprof-run")]
#[global_allocator]
static GLOBAL_ALLOCATOR: pprof_alloc::PprofAlloc = pprof_alloc::PprofAlloc::new()
    .with_pprof_sample_rate_from_env(pprof_alloc::DEFAULT_PPROF_SAMPLE_RATE)
    .with_stats();

/// 一个内置 skill：目录名 + 目录里的全部文件（相对路径、内容；含 SKILL.md）。
///
/// SKILL.md 保持简短，细节放在同目录的参考文件里，agent 按需读取（progressive disclosure）。
struct BundledSkill {
    name: &'static str,
    files: &'static [(&'static str, &'static str)],
}

const GSDV_WF_SKILL: &str = include_str!("../../assets/skills/gsdv-wf/SKILL.md");

/// 安装到 `~/.codex/skills/<name>` 与 `~/.claude/skills/<name>` 的内置 skill。
/// 新增 `assets/skills/<name>/` 下的文件时要加到这里（`bundled_skills_cover_every_asset_file` 会检查）。
const BUNDLED_SKILLS: [BundledSkill; 4] = [
    BundledSkill {
        name: "gsdv-wf",
        files: &[("SKILL.md", GSDV_WF_SKILL)],
    },
    BundledSkill {
        name: "gsdv-wf-view",
        files: &[
            (
                "SKILL.md",
                include_str!("../../assets/skills/gsdv-wf-view/SKILL.md"),
            ),
            (
                "n.md",
                include_str!("../../assets/skills/gsdv-wf-view/n.md"),
            ),
            (
                "m.md",
                include_str!("../../assets/skills/gsdv-wf-view/m.md"),
            ),
            (
                "k.md",
                include_str!("../../assets/skills/gsdv-wf-view/k.md"),
            ),
        ],
    },
    BundledSkill {
        name: "gsdv-chart",
        files: &[
            (
                "SKILL.md",
                include_str!("../../assets/skills/gsdv-chart/SKILL.md"),
            ),
            (
                "patterns.md",
                include_str!("../../assets/skills/gsdv-chart/patterns.md"),
            ),
            (
                "files.md",
                include_str!("../../assets/skills/gsdv-chart/files.md"),
            ),
            (
                "layout.md",
                include_str!("../../assets/skills/gsdv-chart/layout.md"),
            ),
            (
                "relations.md",
                include_str!("../../assets/skills/gsdv-chart/relations.md"),
            ),
            (
                "diagrams.md",
                include_str!("../../assets/skills/gsdv-chart/diagrams.md"),
            ),
            (
                "graphs.md",
                include_str!("../../assets/skills/gsdv-chart/graphs.md"),
            ),
            // 完整作图指南与 spec 的 JSON Schema：仓库里的唯一来源，安装时放到 skill 旁边。
            (
                "chart-authoring.md",
                include_str!("../../docs/chart-authoring.md"),
            ),
            (
                "spec.schema.json",
                include_str!("../../crates/termchart/schema/spec.schema.json"),
            ),
            (
                "g6.schema.json",
                include_str!("../../crates/g6/schema/options.schema.json"),
            ),
        ],
    },
    BundledSkill {
        name: "gsdv-panel",
        files: &[
            (
                "SKILL.md",
                include_str!("../../assets/skills/gsdv-panel/SKILL.md"),
            ),
            (
                "explain.md",
                include_str!("../../assets/skills/gsdv-panel/explain.md"),
            ),
            (
                "blocks.md",
                include_str!("../../assets/skills/gsdv-panel/blocks.md"),
            ),
            (
                "watch.md",
                include_str!("../../assets/skills/gsdv-panel/watch.md"),
            ),
            (
                "troubleshooting.md",
                include_str!("../../assets/skills/gsdv-panel/troubleshooting.md"),
            ),
        ],
    },
];

/// skill 目录里记录 gsdv 上次写入了哪些文件；下次安装时删掉其中已下线的文件。
const SKILL_MANIFEST_FILE: &str = ".gsdv-files";
const CODEX_AGENT_STATUS_HOOK_EVENTS: [&str; 5] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreModelRequest",
    "PostModelRequest",
    "Stop",
];
const CODEX_AGENT_STATUS_HOOK_TIMEOUT: u64 = 5;
const CODEX_AGENT_STATUS_MESSAGE: &str = "updating gsdv agent status";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchInfo {
    pub label: String,
    pub checkout: BranchCheckout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchCheckout {
    Local(String),
    Remote { remote: String, local: String },
}

#[allow(dead_code)]
pub(crate) fn debug_log(_args: std::fmt::Arguments<'_>) {}

fn main() -> eframe::Result<()> {
    let first_arg = std::env::args().nth(1);
    if first_arg.as_deref() == Some("agent-status-hook") {
        if let Err(error) = gui::agent_status_hook::run_from_stdin() {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if first_arg.as_deref() == Some("watch") {
        std::process::exit(gui::panel::watch::run_watch(std::env::args_os().skip(2)));
    }
    if first_arg.as_deref() == Some("panel") {
        std::process::exit(gui::panel::cli::run_panel(std::env::args().skip(2)));
    }
    if first_arg.as_deref() == Some("nmk") {
        std::process::exit(gui::nmk_socket::run_cli(std::env::args().skip(2)));
    }
    if first_arg.as_deref() == Some("chart-check") {
        std::process::exit(gui::chart_check::run(std::env::args().skip(2)));
    }
    if first_arg.as_deref() == Some("hook-client") {
        if let Err(error) = gui::hook::run_hook_client_from_args(std::env::args().skip(2)) {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return Ok(());
    }
    // 只打印用法 / 版本：不安装全局 hook / skill、不启动 GUI（agent 常用 `--help` 探索命令）。
    match info_request(first_arg.as_deref(), std::env::args().skip(1)) {
        Some(InfoRequest::Help) => {
            print!("{USAGE}");
            return Ok(());
        }
        Some(InfoRequest::Version) => {
            println!("gsdv {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        None => {}
    }
    if let Some(command) = unknown_subcommand(first_arg.as_deref()) {
        eprintln!("gsdv: unknown subcommand `{command}`\n{USAGE}");
        std::process::exit(2);
    }
    let tui_fps = if first_arg.as_deref() == Some("tui") {
        match parse_tui_fps(std::env::args().skip(2)) {
            Ok(fps) => Some(fps),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(2);
            }
        }
    } else {
        None
    };
    // App modes only: hooks and CLI helpers above run per agent event and must stay silent.
    gui::file_log::install();
    if let Err(error) = install_self() {
        eprintln!("failed to install gsdv integration: {error:#}");
        std::process::exit(1);
    }
    internal::spawn_internal_server();
    if let Some(fps) = tui_fps {
        if let Err(error) = gui::run_tui(fps) {
            eprintln!("gsdv tui failed: {error:#}");
            std::process::exit(1);
        }
        Ok(())
    } else {
        gui::run()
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

fn install_self() -> Result<()> {
    // 指定了独立 store（测试、演示、agent 在 worktree 里验证）就是隔离运行：不改用户全局的
    // ~/.gsdv/hooks、~/.claude、~/.codex。否则临时构建会把全局 hook 指到随后被删掉的二进制，
    // 之后每个 agent 会话的 hook 都报错。
    if skip_global_install() {
        return Ok(());
    }
    let current = std::env::current_exe().context("failed to resolve current executable")?;
    // 每一步失败都只记日志：只读的 ~/.claude/settings.json、~/.codex/hooks.json 或受管目录
    // 不能让 gsdv 整个起不来（以前直接 exit 1）。没有 hook 时 agent 状态点不更新，其余照常。
    // hook 脚本没写成功就不在 agent 配置里登记它：否则每次 hook 都会报 command not found。
    if nonfatal(
        "install agent status hook",
        install_agent_status_hook(&current),
    ) {
        nonfatal("install codex hooks", install_codex_hooks());
        nonfatal("install claude hooks", install_claude_hooks());
    }
    nonfatal(
        "install chart-check hook",
        install_chart_check_hook(&current),
    );
    nonfatal("install gsdv shim", install_gsdv_shim(&current));
    nonfatal("install agent skills", install_agent_skills());
    nonfatal("remove retired assets", remove_retired_assets());
    Ok(())
}

/// 可选的安装步骤：失败只记日志，不让 gsdv 启动失败。返回是否成功。
fn nonfatal(step: &str, result: Result<()>) -> bool {
    match result {
        Ok(()) => true,
        Err(error) => {
            eprintln!("gsdv: {step} failed (ignored): {error:#}");
            false
        }
    }
}

/// 安装 `~/.gsdv/hooks/gsdv`：PATH 里没有 gsdv 时 agent 也能用这个固定路径调用（`gsdv panel` /
/// `gsdv watch`）。gsdv 启动的终端另外注入 `GSDV_BIN` 并把私有 shim 目录放进 PATH。
fn install_gsdv_shim(gsdv_exe: &Path) -> Result<()> {
    let hook_dir = gsdv_home_dir()?.join("hooks");
    fs::create_dir_all(&hook_dir)
        .with_context(|| format!("failed to create {}", hook_dir.display()))?;
    let hook_path = hook_dir.join("gsdv");
    fs::write(&hook_path, gsdv_shim_script(gsdv_exe))
        .with_context(|| format!("failed to write {}", hook_path.display()))?;
    set_hook_executable(&hook_path)
}

/// gsdv shim 脚本：转发全部参数。
fn gsdv_shim_script(gsdv_exe: &Path) -> String {
    let exe = shell_quote(&agent_hook_shell_path(gsdv_exe));
    format!("#!/bin/sh\nexec {exe} \"$@\"\n")
}

/// 已下线、但旧版本装过的 skill 目录名。
const RETIRED_SKILLS: [&str; 1] = ["gsdv-image"];

/// 删除旧版本安装、现已下线的 skill 与 hook（`gsdv-image` skill 与它用的 `show-image` hook）。
///
/// 只删 gsdv 自己写的东西：skill 目录的 SKILL.md 要声明同名 `name:`，hook 脚本要是 gsdv 生成的
/// `image.show` 调用；用户自己放的同名文件不动。
fn remove_retired_assets() -> Result<()> {
    let home = home_dir().context("HOME is not set")?;
    for agent in [".codex", ".claude"] {
        for name in RETIRED_SKILLS {
            remove_retired_skill(&home.join(agent).join("skills").join(name), name)?;
        }
    }
    remove_retired_hook(
        &gsdv_home_dir()?.join("hooks").join("show-image"),
        "image.show",
    )
}

fn remove_retired_skill(dir: &Path, name: &str) -> Result<()> {
    let Ok(skill) = fs::read_to_string(dir.join("SKILL.md")) else {
        return Ok(());
    };
    if !is_gsdv_skill(&skill, name) {
        return Ok(());
    }
    fs::remove_dir_all(dir).with_context(|| format!("failed to remove {}", dir.display()))
}

/// SKILL.md 开头（front matter 所在的前几行）是否声明了 `name: <name>`。
fn is_gsdv_skill(skill: &str, name: &str) -> bool {
    let wanted = format!("name: {name}");
    skill.lines().take(10).any(|line| line.trim() == wanted)
}

fn remove_retired_hook(path: &Path, key: &str) -> Result<()> {
    let Ok(script) = fs::read_to_string(path) else {
        return Ok(());
    };
    if !(script.contains("hook-client") && script.contains(&format!("--key {key}"))) {
        return Ok(());
    }
    fs::remove_file(path).with_context(|| format!("failed to remove {}", path.display()))
}

/// 隔离运行（设置了 `GSDV_STORE_PATH`）时不安装全局 hook / skill。
fn skip_global_install() -> bool {
    skip_global_install_for(std::env::var_os("GSDV_STORE_PATH").as_deref())
}

fn skip_global_install_for(store_path: Option<&std::ffi::OsStr>) -> bool {
    store_path.is_some_and(|path| !path.is_empty())
}

fn install_agent_status_hook(gsdv_exe: &Path) -> Result<()> {
    let hook_dir = gsdv_home_dir()?.join("hooks");
    fs::create_dir_all(&hook_dir)
        .with_context(|| format!("failed to create {}", hook_dir.display()))?;
    let hook_path = hook_dir.join("agent-status-hook");
    fs::write(&hook_path, agent_status_hook_script(gsdv_exe))
        .with_context(|| format!("failed to write {}", hook_path.display()))?;
    set_hook_executable(&hook_path)
}

/// 在 Unix 上给 hook 脚本增加执行权限，其他平台保持文件原样。
///
/// 适用场景：安装 shell hook。例：0644 -> 0755。
fn set_hook_executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path)?.permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

fn agent_status_hook_script(gsdv_exe: &Path) -> String {
    let gsdv_exe = shell_quote(&agent_hook_shell_path(gsdv_exe));
    format!("#!/bin/sh\nexec {gsdv_exe} agent-status-hook\n")
}

/// 安装 `~/.gsdv/hooks/chart-check`：agent 在任何仓库里都能用它检查 Markdown 的 ```chart 块。
fn install_chart_check_hook(gsdv_exe: &Path) -> Result<()> {
    let hook_dir = gsdv_home_dir()?.join("hooks");
    fs::create_dir_all(&hook_dir)
        .with_context(|| format!("failed to create {}", hook_dir.display()))?;
    let hook_path = hook_dir.join("chart-check");
    fs::write(&hook_path, chart_check_hook_script(gsdv_exe))
        .with_context(|| format!("failed to write {}", hook_path.display()))?;
    set_hook_executable(&hook_path)
}

/// chart-check hook 脚本：转发全部参数给 `gsdv chart-check`。
fn chart_check_hook_script(gsdv_exe: &Path) -> String {
    let exe = shell_quote(&agent_hook_shell_path(gsdv_exe));
    format!("#!/bin/sh\nexec {exe} chart-check \"$@\"\n")
}

/// 安装 Codex hooks，并把 gsdv 自己写入的 hook 标记为已信任。
fn install_codex_hooks() -> Result<()> {
    let codex_dir = home_dir().context("HOME is not set")?.join(".codex");
    fs::create_dir_all(&codex_dir)
        .with_context(|| format!("failed to create {}", codex_dir.display()))?;
    let config_path = codex_dir.join("config.toml");
    let hooks_path = codex_dir.join("hooks.json");
    enable_codex_hooks_feature(&config_path)?;
    let trust_entries = install_codex_hooks_json(&hooks_path)?;
    trust_installed_codex_hooks(&config_path, &trust_entries)?;
    Ok(())
}

/// 开启 Codex hooks feature，兼容并清理旧版 codex_hooks 别名。
fn enable_codex_hooks_feature(config_path: &Path) -> Result<()> {
    let content = fs::read_to_string(config_path).unwrap_or_default();
    let updated = set_toml_feature_bool_removing_aliases(&content, "hooks", true, &["codex_hooks"]);
    if updated != content {
        fs::write(config_path, updated)
            .with_context(|| format!("failed to write {}", config_path.display()))?;
    }
    Ok(())
}

/// 写入 Codex feature 开关，并移除已经废弃的同义 key。
fn set_toml_feature_bool_removing_aliases(
    content: &str,
    key: &str,
    value: bool,
    removed_keys: &[&str],
) -> String {
    let target = format!("{key} = {value}");
    let mut lines = content.lines().map(str::to_string).collect::<Vec<_>>();
    let mut in_features = false;
    let mut saw_features = false;
    let mut wrote = false;
    let mut insert_at = None;

    let mut index = 0;
    while index < lines.len() {
        let trimmed = lines[index].trim();
        if trimmed == "[features]" {
            in_features = true;
            saw_features = true;
            index += 1;
            continue;
        }
        if in_features && trimmed.starts_with('[') && trimmed.ends_with(']') {
            insert_at = Some(index);
            break;
        }
        if in_features && toml_line_assigns_key(trimmed, key) {
            lines[index] = target.clone();
            wrote = true;
            index += 1;
            continue;
        }
        if in_features
            && removed_keys
                .iter()
                .any(|removed_key| toml_line_assigns_key(trimmed, removed_key))
        {
            // 触发条件：Codex CLI 0.129.0 起把 codex_hooks 改名为 hooks。
            // 不能保留旧 key：0.130.0 会持续输出 deprecated 警告。
            // 防止回归：启动 gsdv 后 Codex 仍提示旧 feature 配置。
            lines.remove(index);
            continue;
        }
        index += 1;
    }

    if !wrote {
        if saw_features {
            lines.insert(insert_at.unwrap_or(lines.len()), target);
        } else {
            if !lines.is_empty() && lines.last().is_some_and(|line| !line.is_empty()) {
                lines.push(String::new());
            }
            lines.push("[features]".to_string());
            lines.push(target);
        }
    }

    let mut updated = lines.join("\n");
    updated.push('\n');
    updated
}

/// 判断一行 TOML 是否是指定 key 的赋值。
fn toml_line_assigns_key(trimmed: &str, key: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix(key) else {
        return false;
    };
    rest.trim_start().starts_with('=')
}

/// 写入 Codex hooks.json，并返回这些 hook 对应的信任状态条目。
fn install_codex_hooks_json(hooks_path: &Path) -> Result<Vec<CodexHookTrustEntry>> {
    let hook_path = gsdv_home_dir()?.join("hooks").join("agent-status-hook");
    let command = agent_status_hook_command(&hook_path);
    let content = fs::read_to_string(hooks_path).unwrap_or_default();
    let mut root = serde_json::from_str::<Value>(&content).unwrap_or_else(|_| {
        serde_json::json!({
            "hooks": {}
        })
    });
    if !root.is_object() {
        root = serde_json::json!({
            "hooks": {}
        });
    }
    if !root.get("hooks").is_some_and(Value::is_object) {
        root["hooks"] = serde_json::json!({});
    }
    let mut trust_entries = Vec::new();
    for event in CODEX_AGENT_STATUS_HOOK_EVENTS {
        let group_index = install_codex_hook_event(&mut root, event, None, &command);
        trust_entries.push(CodexHookTrustEntry::new(
            hooks_path,
            event,
            group_index,
            0,
            &command,
        ));
    }
    for event in ["PreToolUse", "PostToolUse"] {
        remove_codex_hook_event(&mut root, event);
    }
    let updated = serde_json::to_string_pretty(&root)? + "\n";
    if updated != content {
        fs::write(hooks_path, updated)
            .with_context(|| format!("failed to write {}", hooks_path.display()))?;
    }
    Ok(trust_entries)
}

/// 把启动安装的 Codex hook 当前定义写入 hooks.state。
fn trust_installed_codex_hooks(config_path: &Path, entries: &[CodexHookTrustEntry]) -> Result<()> {
    let content = fs::read_to_string(config_path).unwrap_or_default();
    let updated = set_toml_hook_trusted_hashes(&content, entries);
    if updated != content {
        fs::write(config_path, updated)
            .with_context(|| format!("failed to write {}", config_path.display()))?;
    }
    Ok(())
}

/// 更新 TOML 中 gsdv 自己维护的 Codex hook 信任 hash。
fn set_toml_hook_trusted_hashes(content: &str, entries: &[CodexHookTrustEntry]) -> String {
    if entries.is_empty() {
        return ensure_trailing_newline(content);
    }

    let mut lines = content.lines().map(str::to_string).collect::<Vec<_>>();
    let mut in_hooks_state = false;
    let mut saw_hooks_state = false;
    let mut insert_at = None;
    let mut index = 0;
    while index < lines.len() {
        let trimmed = lines[index].trim();
        if trimmed == "[hooks.state]" {
            in_hooks_state = true;
            saw_hooks_state = true;
            index += 1;
            continue;
        }
        if in_hooks_state && trimmed.starts_with('[') && trimmed.ends_with(']') {
            insert_at = Some(index);
            break;
        }
        if in_hooks_state
            && entries
                .iter()
                .any(|entry| toml_line_assigns_quoted_key(trimmed, &entry.escaped_key()))
        {
            lines.remove(index);
            continue;
        }
        index += 1;
    }

    let trust_lines = entries
        .iter()
        .map(|entry| {
            format!(
                "\"{}\" = {{ trusted_hash = \"{}\" }}",
                entry.escaped_key(),
                entry.trusted_hash
            )
        })
        .collect::<Vec<_>>();
    if saw_hooks_state {
        let at = insert_at.unwrap_or(lines.len());
        for (offset, line) in trust_lines.into_iter().enumerate() {
            lines.insert(at + offset, line);
        }
    } else {
        if !lines.is_empty() && lines.last().is_some_and(|line| !line.is_empty()) {
            lines.push(String::new());
        }
        lines.push("[hooks.state]".to_string());
        lines.extend(trust_lines);
    }

    let mut updated = lines.join("\n");
    updated.push('\n');
    updated
}

/// 判断一行 TOML 是否是指定双引号 key 的赋值。
fn toml_line_assigns_quoted_key(trimmed: &str, escaped_key: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix('"') else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(escaped_key) else {
        return false;
    };
    let Some(rest) = rest.strip_prefix('"') else {
        return false;
    };
    rest.trim_start().starts_with('=')
}

/// Codex 单个 hook handler 的信任状态写入项。
#[derive(Debug, Clone, PartialEq, Eq)]
struct CodexHookTrustEntry {
    /// Codex 持久化到 hooks.state 的 handler key。
    key: String,
    /// 当前 handler 规范化定义对应的 sha256 hash。
    trusted_hash: String,
}

impl CodexHookTrustEntry {
    /// 基于 Codex 持久化 key 和当前 hook 定义创建信任条目。
    fn new(
        hooks_path: &Path,
        event: &str,
        group_index: usize,
        handler_index: usize,
        command: &str,
    ) -> Self {
        let event_key = codex_hook_event_key(event).expect("known codex hook event");
        Self {
            key: format!(
                "{}:{event_key}:{group_index}:{handler_index}",
                hooks_path.display()
            ),
            trusted_hash: codex_command_hook_hash(
                event_key,
                None,
                command,
                CODEX_AGENT_STATUS_HOOK_TIMEOUT,
                Some(CODEX_AGENT_STATUS_MESSAGE),
            ),
        }
    }

    /// 返回可放进 TOML 双引号 key 的转义文本。
    fn escaped_key(&self) -> String {
        toml_basic_string_escape(&self.key)
    }
}

/// 返回 Codex 用于 hooks.state key 和 hash identity 的事件名。
fn codex_hook_event_key(event: &str) -> Option<&'static str> {
    match event {
        "PreToolUse" => Some("pre_tool_use"),
        "PermissionRequest" => Some("permission_request"),
        "PostToolUse" => Some("post_tool_use"),
        "PreCompact" => Some("pre_compact"),
        "PostCompact" => Some("post_compact"),
        "SessionStart" => Some("session_start"),
        "UserPromptSubmit" => Some("user_prompt_submit"),
        "PreModelRequest" => Some("pre_model_request"),
        "PostModelRequest" => Some("post_model_request"),
        "Stop" => Some("stop"),
        _ => None,
    }
}

/// 按 Codex 的 normalized hook identity 规则计算 command hook hash。
fn codex_command_hook_hash(
    event_key: &str,
    matcher: Option<&str>,
    command: &str,
    timeout: u64,
    status_message: Option<&str>,
) -> String {
    let mut hook = Map::new();
    hook.insert("async".to_string(), Value::Bool(false));
    hook.insert("command".to_string(), Value::String(command.to_string()));
    if let Some(status_message) = status_message {
        hook.insert(
            "statusMessage".to_string(),
            Value::String(status_message.to_string()),
        );
    }
    hook.insert("timeout".to_string(), Value::from(timeout));
    hook.insert("type".to_string(), Value::String("command".to_string()));

    let mut identity = Map::new();
    identity.insert(
        "event_name".to_string(),
        Value::String(event_key.to_string()),
    );
    identity.insert("hooks".to_string(), Value::Array(vec![Value::Object(hook)]));
    if let Some(matcher) = matcher {
        identity.insert("matcher".to_string(), Value::String(matcher.to_string()));
    }
    version_for_json(&Value::Object(identity))
}

/// 复刻 Codex config::version_for_toml 的 JSON 排序和 sha256 输出格式。
fn version_for_json(value: &Value) -> String {
    let canonical = canonical_json(value);
    let serialized = serde_json::to_vec(&canonical).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(serialized);
    let hash = hasher.finalize();
    let hex = hash
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("sha256:{hex}")
}

/// 递归排序 JSON object key，保证 hash 与 Codex 稳定规则一致。
fn canonical_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut sorted = Map::new();
            let mut keys = map.keys().cloned().collect::<Vec<_>>();
            keys.sort();
            for key in keys {
                if let Some(value) = map.get(&key) {
                    sorted.insert(key, canonical_json(value));
                }
            }
            Value::Object(sorted)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical_json).collect()),
        other => other.clone(),
    }
}

/// 转义 TOML basic string 中不能直接出现的字符。
fn toml_basic_string_escape(value: &str) -> String {
    let mut escaped = String::new();
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            character => escaped.push(character),
        }
    }
    escaped
}

/// Installs user-level Claude Code hooks for gsdv agent status tracking.
fn install_claude_hooks() -> Result<()> {
    let claude_dir = home_dir().context("HOME is not set")?.join(".claude");
    fs::create_dir_all(&claude_dir)
        .with_context(|| format!("failed to create {}", claude_dir.display()))?;
    install_claude_settings_hooks(&claude_dir.join("settings.json"))
}

/// 安装 gsdv 内置 skill 到支持的 agent 目录。
fn install_agent_skills() -> Result<()> {
    let home = home_dir().context("HOME is not set")?;
    for agent in [".codex", ".claude"] {
        for skill in &BUNDLED_SKILLS {
            install_bundled_skill(&home.join(agent).join("skills").join(skill.name), skill)?;
        }
    }
    Ok(())
}

/// 写入一个内置 skill 的全部文件，并删除上次安装过、现已下线的文件。
///
/// 每次启动都覆盖，不能按内容相同跳过：用户可能手改了目标文件或权限状态，
/// 防止 agent 继续读到旧版 / 魔改版内置 skill。只删 manifest 里记录的 gsdv 自己写过的文件。
fn install_bundled_skill(skill_dir: &Path, skill: &BundledSkill) -> Result<()> {
    fs::create_dir_all(skill_dir)
        .with_context(|| format!("failed to create {}", skill_dir.display()))?;
    for (name, content) in skill.files {
        let path = skill_dir.join(name);
        fs::write(&path, ensure_trailing_newline(content))
            .with_context(|| format!("failed to write {}", path.display()))?;
    }
    let manifest_path = skill_dir.join(SKILL_MANIFEST_FILE);
    if let Ok(previous) = fs::read_to_string(&manifest_path) {
        for retired in previous.lines().map(str::trim).filter(|name| {
            is_plain_skill_file_name(name) && !skill.files.iter().any(|(file, _)| file == name)
        }) {
            let path = skill_dir.join(retired);
            if path.is_file() {
                fs::remove_file(&path)
                    .with_context(|| format!("failed to remove {}", path.display()))?;
            }
        }
    }
    let manifest = skill
        .files
        .iter()
        .map(|(name, _)| format!("{name}\n"))
        .collect::<String>();
    fs::write(&manifest_path, manifest)
        .with_context(|| format!("failed to write {}", manifest_path.display()))
}

/// manifest 里只接受同目录的普通文件名（不跟随路径，防止误删 skill 目录外的文件）。
fn is_plain_skill_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != SKILL_MANIFEST_FILE
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
}

/// 确保嵌入文本写入后以换行结尾。
fn ensure_trailing_newline(content: &str) -> String {
    if content.ends_with('\n') {
        content.to_string()
    } else {
        format!("{content}\n")
    }
}

/// Updates ~/.claude/settings.json without disturbing unrelated settings.
fn install_claude_settings_hooks(settings_path: &Path) -> Result<()> {
    let hook_path = gsdv_home_dir()?.join("hooks").join("agent-status-hook");
    let command = agent_status_hook_command(&hook_path);
    let content = fs::read_to_string(settings_path).unwrap_or_default();
    let mut root =
        serde_json::from_str::<Value>(&content).unwrap_or_else(|_| serde_json::json!({}));
    if !root.is_object() {
        root = serde_json::json!({});
    }
    if !root.get("hooks").is_some_and(Value::is_object) {
        root["hooks"] = serde_json::json!({});
    }
    for event in ["SessionStart", "UserPromptSubmit", "Stop", "SessionEnd"] {
        install_claude_hook_event(&mut root, event, None, &command);
    }
    for event in ["PreToolUse", "PostToolUse"] {
        install_claude_hook_event(
            &mut root,
            event,
            Some("Write|Edit|MultiEdit|NotebookEdit"),
            &command,
        );
    }
    let updated = serde_json::to_string_pretty(&root)? + "\n";
    if updated != content {
        fs::write(settings_path, updated)
            .with_context(|| format!("failed to write {}", settings_path.display()))?;
    }
    Ok(())
}

/// Adds one Claude Code command hook group for an event.
fn install_claude_hook_event(root: &mut Value, event: &str, matcher: Option<&str>, command: &str) {
    let hooks = root
        .get_mut("hooks")
        .and_then(Value::as_object_mut)
        .expect("hooks object exists");
    let entry = hooks
        .entry(event.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !entry.is_array() {
        *entry = Value::Array(Vec::new());
    }
    let groups = entry.as_array_mut().expect("event hooks are an array");
    for group in groups.iter_mut() {
        if let Some(hooks) = group.get_mut("hooks").and_then(Value::as_array_mut) {
            hooks.retain(|hook| !is_gsdv_agent_status_hook(hook));
        }
    }
    groups.retain(|group| {
        group
            .get("hooks")
            .and_then(Value::as_array)
            .is_some_and(|hooks| !hooks.is_empty())
    });
    let mut group = serde_json::json!({
        "hooks": [{
            "type": "command",
            "command": command,
            "timeout": 5
        }]
    });
    if let Some(matcher) = matcher {
        group["matcher"] = Value::from(matcher);
    }
    groups.push(group);
}

/// 写入单个 Codex command hook，并返回新 group 的下标。
fn install_codex_hook_event(
    root: &mut Value,
    event: &str,
    matcher: Option<&str>,
    command: &str,
) -> usize {
    let hooks = root
        .get_mut("hooks")
        .and_then(Value::as_object_mut)
        .expect("hooks object exists");
    let entry = hooks
        .entry(event.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !entry.is_array() {
        *entry = Value::Array(Vec::new());
    }
    let groups = entry.as_array_mut().expect("event hooks are an array");
    for group in groups.iter_mut() {
        if let Some(hooks) = group.get_mut("hooks").and_then(Value::as_array_mut) {
            hooks.retain(|hook| !is_gsdv_agent_status_hook(hook));
        }
    }
    groups.retain(|group| {
        group
            .get("hooks")
            .and_then(Value::as_array)
            .is_some_and(|hooks| !hooks.is_empty())
    });
    let mut group = serde_json::json!({
    "hooks": [{
        "type": "command",
        "command": command,
        "timeout": 5,
        "statusMessage": "updating gsdv agent status"
    }]
    });
    if let Some(matcher) = matcher {
        group["matcher"] = Value::from(matcher);
    }
    let group_index = groups.len();
    groups.push(group);
    group_index
}

/// 移除 Codex 指定事件里的 gsdv 状态 hook。
fn remove_codex_hook_event(root: &mut Value, event: &str) {
    let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) else {
        return;
    };
    let should_remove_event = {
        let Some(groups) = hooks.get_mut(event).and_then(Value::as_array_mut) else {
            return;
        };
        for group in groups.iter_mut() {
            if let Some(hooks) = group.get_mut("hooks").and_then(Value::as_array_mut) {
                hooks.retain(|hook| !is_gsdv_agent_status_hook(hook));
            }
        }
        groups.retain(|group| {
            group
                .get("hooks")
                .and_then(Value::as_array)
                .is_some_and(|hooks| !hooks.is_empty())
        });
        groups.is_empty()
    };
    if should_remove_event {
        hooks.remove(event);
    }
}

fn is_gsdv_agent_status_hook(hook: &Value) -> bool {
    hook.get("type").and_then(Value::as_str) == Some("command")
        && hook
            .get("command")
            .and_then(Value::as_str)
            .is_some_and(|command| command.contains("agent-status-hook"))
}

fn gsdv_home_dir() -> Result<PathBuf> {
    Ok(home_dir().context("HOME is not set")?.join(".gsdv"))
}

fn home_dir() -> Option<PathBuf> {
    home::home_dir()
}

/// 生成 agent 状态 hook 在 Codex/Claude 配置里的命令。
///
/// 适用场景：hook runner 通过 sh/bash 执行 command。
/// 示例：`C:\Users\a\.gsdv\hooks\agent-status-hook` -> `sh '/c/Users/a/.gsdv/hooks/agent-status-hook'`。
fn agent_status_hook_command(hook_path: &Path) -> String {
    let hook_path = shell_quote(&agent_hook_shell_path(hook_path));
    if cfg!(windows) {
        format!("sh {hook_path}")
    } else {
        hook_path
    }
}

/// 返回 sh/bash 能识别的 agent hook 路径。
///
/// 适用场景：把 gsdv 生成的 hook 脚本或可执行文件写进 shell 命令。
/// 示例：`C:\tools\gsdv.exe` -> `/c/tools/gsdv.exe`。
fn agent_hook_shell_path(path: &Path) -> String {
    #[cfg(windows)]
    {
        windows_path_for_msys_shell(path)
    }
    #[cfg(not(windows))]
    {
        path.to_string_lossy().into_owned()
    }
}

/// 把 Windows 本机路径转换成 Git Bash/MSYS sh 可执行的路径。
///
/// 适用场景：Codex/Claude 在 Windows 上用 `/usr/bin/bash` 执行 hook。
/// 示例：`C:\Users\a\b` -> `/c/Users/a/b`。
#[cfg(windows)]
fn windows_path_for_msys_shell(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        let rest = raw[2..].trim_start_matches('/');
        return format!("/{drive}/{rest}");
    }
    raw
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
#[path = "gsdv_gui_test.rs"]
mod gsdv_gui_test;
