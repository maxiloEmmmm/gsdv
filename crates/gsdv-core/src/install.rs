//! Hook and skill installation shared by both frontend entry points.
use crate::shell::shell_quote;
use anyhow::{Context, Result};
use serde_json::Map;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

/// 一个内置 skill：目录名 + 目录里的全部文件（相对路径、内容；含 SKILL.md）。
///
/// SKILL.md 保持简短，细节放在同目录的参考文件里，agent 按需读取（progressive disclosure）。
struct BundledSkill {
    name: &'static str,
    files: &'static [(&'static str, &'static str)],
}

const GSDV_WF_SKILL: &str = include_str!("../../../assets/skills/gsdv-wf/SKILL.md");

/// 安装到 `~/.codex/skills/<name>` 与 `~/.claude/skills/<name>` 的内置 skill。
/// 新增 `assets/skills/<name>/` 下的文件时要加到这里（`bundled_skills_cover_every_asset_file` 会检查）。
const BUNDLED_SKILLS: [BundledSkill; 7] = [
    BundledSkill {
        name: "gsdv-wf",
        files: &[("SKILL.md", GSDV_WF_SKILL)],
    },
    BundledSkill {
        name: "gsdv-wf-view",
        files: &[
            (
                "SKILL.md",
                include_str!("../../../assets/skills/gsdv-wf-view/SKILL.md"),
            ),
            (
                "c.md",
                include_str!("../../../assets/skills/gsdv-wf-view/c.md"),
            ),
            (
                "n.md",
                include_str!("../../../assets/skills/gsdv-wf-view/n.md"),
            ),
            (
                "m.md",
                include_str!("../../../assets/skills/gsdv-wf-view/m.md"),
            ),
            (
                "k.md",
                include_str!("../../../assets/skills/gsdv-wf-view/k.md"),
            ),
        ],
    },
    BundledSkill {
        name: "gsdv-nmk-handoff",
        files: &[(
            "SKILL.md",
            include_str!("../../../assets/skills/gsdv-nmk-handoff/SKILL.md"),
        )],
    },
    BundledSkill {
        name: "gsdv-ask-me",
        files: &[(
            "SKILL.md",
            include_str!("../../../assets/skills/gsdv-ask-me/SKILL.md"),
        )],
    },
    BundledSkill {
        name: "gsdv-ELI5",
        files: &[(
            "SKILL.md",
            include_str!("../../../assets/skills/gsdv-ELI5/SKILL.md"),
        )],
    },
    BundledSkill {
        name: "gsdv-chart",
        files: &[
            (
                "SKILL.md",
                include_str!("../../../assets/skills/gsdv-chart/SKILL.md"),
            ),
            (
                "patterns.md",
                include_str!("../../../assets/skills/gsdv-chart/patterns.md"),
            ),
            (
                "files.md",
                include_str!("../../../assets/skills/gsdv-chart/files.md"),
            ),
            (
                "layout.md",
                include_str!("../../../assets/skills/gsdv-chart/layout.md"),
            ),
            (
                "relations.md",
                include_str!("../../../assets/skills/gsdv-chart/relations.md"),
            ),
            (
                "motion.md",
                include_str!("../../../assets/skills/gsdv-chart/motion.md"),
            ),
            (
                "diagrams.md",
                include_str!("../../../assets/skills/gsdv-chart/diagrams.md"),
            ),
            (
                "graphs.md",
                include_str!("../../../assets/skills/gsdv-chart/graphs.md"),
            ),
            // 完整作图指南与 spec 的 JSON Schema：仓库里的唯一来源，安装时放到 skill 旁边。
            (
                "chart-authoring.md",
                include_str!("../../../docs/chart-authoring.md"),
            ),
            (
                "spec.schema.json",
                include_str!("../../../crates/termchart/schema/spec.schema.json"),
            ),
            (
                "g6.schema.json",
                include_str!("../../../crates/g6/schema/options.schema.json"),
            ),
        ],
    },
    BundledSkill {
        name: "gsdv-panel",
        files: &[
            (
                "SKILL.md",
                include_str!("../../../assets/skills/gsdv-panel/SKILL.md"),
            ),
            (
                "explain.md",
                include_str!("../../../assets/skills/gsdv-panel/explain.md"),
            ),
            (
                "blocks.md",
                include_str!("../../../assets/skills/gsdv-panel/blocks.md"),
            ),
            (
                "watch.md",
                include_str!("../../../assets/skills/gsdv-panel/watch.md"),
            ),
            (
                "troubleshooting.md",
                include_str!("../../../assets/skills/gsdv-panel/troubleshooting.md"),
            ),
        ],
    },
];

/// skill 目录里记录 gsdv 上次写入了哪些文件；下次安装时删掉其中已下线的文件。
const SKILL_MANIFEST_FILE: &str = ".gsdv-files";
/// Events older versions registered in the user's hook files to tell busy from idle; an agent's
/// terminal reports that itself now, so gsdv's own entries for them are taken out again.
const RETIRED_HOOK_EVENTS: [&str; 6] = [
    "UserPromptSubmit",
    "PreModelRequest",
    "PostModelRequest",
    "PreToolUse",
    "Stop",
    "SessionEnd",
];
const CODEX_AGENT_STATUS_HOOK_TIMEOUT: u64 = 5;
const CODEX_AGENT_STATUS_MESSAGE: &str = "updating gsdv agent status";

/// Install the hooks and bundled skills for a frontend launch, e.g. an isolated store skips installation.
pub fn install_self() -> Result<()> {
    // 指定了独立 store（测试、演示、agent 在 worktree 里验证）就是隔离运行：不改用户全局的
    // ~/.gsdv/hooks、~/.claude、~/.codex。否则临时构建会把全局 hook 指到随后被删掉的二进制，
    // 之后每个 agent 会话的 hook 都报错。
    if skip_global_install() {
        return Ok(());
    }
    let current = crate::self_exe::path()
        .map(Path::to_path_buf)
        .context("failed to resolve current executable")?;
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

/// 在 Unix 上给 hook 脚本增加执行权限。
///
/// 适用场景：安装 shell hook。例：0644 -> 0755。
#[cfg(unix)]
fn set_hook_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions)?;
    Ok(())
}

/// 非 Unix 平台没有执行位，hook 文件保持原样。
///
/// 适用场景：Windows 上安装 hook。例：任意文件 -> Ok(())，不改动。
#[cfg(not(unix))]
fn set_hook_executable(_path: &Path) -> Result<()> {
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
    let trust_entry = install_codex_hooks_json(&hooks_path)?;
    trust_installed_codex_hook(&config_path, &trust_entry)?;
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

/// Put gsdv's SessionStart hook into Codex's hooks.json, take its retired ones out, and return
/// the trust entry of the installed one.
/// Example: {Stop: [gsdv, user's]} -> {Stop: [(empty), user's], SessionStart: [gsdv]}.
fn install_codex_hooks_json(hooks_path: &Path) -> Result<CodexHookTrustEntry> {
    let command = installed_hook_command()?;
    let mut group_index = 0;
    edit_hooks(hooks_path, |hooks| {
        for event in RETIRED_HOOK_EVENTS.iter().chain(&["PostToolUse"]) {
            set_gsdv_hook(hooks, event, None, true)?;
        }
        let group = serde_json::json!({
            "hooks": [{
                "type": "command",
                "command": command,
                "timeout": CODEX_AGENT_STATUS_HOOK_TIMEOUT,
                "statusMessage": CODEX_AGENT_STATUS_MESSAGE
            }]
        });
        group_index = set_gsdv_hook(hooks, "SessionStart", Some(group), true)?;
        Ok(())
    })?;
    Ok(CodexHookTrustEntry::new(
        hooks_path,
        "SessionStart",
        group_index,
        0,
        &command,
    ))
}

/// 把启动安装的 Codex hook 当前定义写入 hooks.state，并删掉 gsdv 以前写入的条目。
/// Example: old lines for `…:stop:0:0` with gsdv's hash -> gone; the user's lines stay.
fn trust_installed_codex_hook(config_path: &Path, entry: &CodexHookTrustEntry) -> Result<()> {
    let command = installed_hook_command()?;
    let own_hashes = RETIRED_HOOK_EVENTS
        .iter()
        .chain(&["SessionStart"])
        .filter_map(|event| codex_hook_event_key(event))
        .map(|key| gsdv_codex_hook_hash(key, &command))
        .collect::<Vec<_>>();
    let content = fs::read_to_string(config_path).unwrap_or_default();
    let updated = set_toml_hook_trusted_hash(&content, entry, &own_hashes);
    if updated != content {
        fs::write(config_path, updated)
            .with_context(|| format!("failed to write {}", config_path.display()))?;
    }
    Ok(())
}

/// 更新 TOML 中 gsdv 自己维护的 Codex hook 信任 hash：同一 key 的行和带 `own_hashes` 的行换成 `entry`。
/// Example: a `…:stop:0:0` line with one of `own_hashes` -> removed; `entry` -> the last line.
fn set_toml_hook_trusted_hash(
    content: &str,
    entry: &CodexHookTrustEntry,
    own_hashes: &[String],
) -> String {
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
            && (toml_line_assigns_quoted_key(trimmed, &entry.escaped_key())
                || own_hashes
                    .iter()
                    .any(|hash| trimmed.contains(hash.as_str())))
        {
            lines.remove(index);
            continue;
        }
        index += 1;
    }

    let trust_line = format!(
        "\"{}\" = {{ trusted_hash = \"{}\" }}",
        entry.escaped_key(),
        entry.trusted_hash
    );
    if saw_hooks_state {
        lines.insert(insert_at.unwrap_or(lines.len()), trust_line);
    } else {
        if !lines.is_empty() && lines.last().is_some_and(|line| !line.is_empty()) {
            lines.push(String::new());
        }
        lines.push("[hooks.state]".to_string());
        lines.push(trust_line);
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

/// Where Codex says hooks given with `-c` come from: its session-flags layer, which names the
/// trust key of each such hook, e.g. "/<session-flags>/config.toml:session_start:0:0".
const CODEX_SESSION_FLAGS_SOURCE: &str = "/<session-flags>/config.toml";

/// Codex `-c` overrides that give one launch its own SessionStart hook running `command`,
/// trusted for that launch only (its trust entry is in the same override, keyed by the
/// session-flags layer); the user's config and hooks.json are not touched.
/// Example: "gsdv agent-status-hook --nmk" -> ["-c", "hooks={SessionStart=[{hooks=[{type=
/// \"command\",command=\"gsdv agent-status-hook --nmk\",…}]}],state={…={trusted_hash=…}}}"].
pub fn codex_session_start_hook_args(command: &str) -> Vec<String> {
    let event = codex_hook_event_key("SessionStart").expect("known codex hook event");
    let hash = gsdv_codex_hook_hash(event, command);
    let quote = |text: &str| format!("\"{}\"", toml_basic_string_escape(text));
    let key = format!("{CODEX_SESSION_FLAGS_SOURCE}:{event}:0:0");
    vec![
        "-c".to_owned(),
        format!(
            "hooks={{SessionStart=[{{hooks=[{{type=\"command\",command={},timeout={CODEX_AGENT_STATUS_HOOK_TIMEOUT},statusMessage={}}}]}}],state={{{}={{trusted_hash={}}}}}}}",
            quote(command),
            quote(CODEX_AGENT_STATUS_MESSAGE),
            quote(&key),
            quote(&hash),
        ),
    ]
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
            trusted_hash: gsdv_codex_hook_hash(event_key, command),
        }
    }

    /// 返回可放进 TOML 双引号 key 的转义文本。
    fn escaped_key(&self) -> String {
        toml_basic_string_escape(&self.key)
    }
}

/// The trust hash of a gsdv command hook for one event key, e.g. ("session_start", command) ->
/// "sha256:a44a…".
fn gsdv_codex_hook_hash(event_key: &str, command: &str) -> String {
    codex_command_hook_hash(
        event_key,
        None,
        command,
        CODEX_AGENT_STATUS_HOOK_TIMEOUT,
        Some(CODEX_AGENT_STATUS_MESSAGE),
    )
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

/// Put gsdv's hooks into Claude's settings.json — the session (SessionStart) and the files its
/// write tools touched (PostToolUse) — and take its retired ones out.
/// Example: {Stop: [gsdv]} -> {SessionStart: [gsdv], PostToolUse: [gsdv]}.
fn install_claude_settings_hooks(settings_path: &Path) -> Result<()> {
    let command = installed_hook_command()?;
    let hook = serde_json::json!({"type": "command", "command": command, "timeout": 5});
    edit_hooks(settings_path, |hooks| {
        for event in RETIRED_HOOK_EVENTS {
            set_gsdv_hook(hooks, event, None, false)?;
        }
        let session = serde_json::json!({"hooks": [hook]});
        set_gsdv_hook(hooks, "SessionStart", Some(session), false)?;
        let writes = serde_json::json!({
            "matcher": "Write|Edit|MultiEdit|NotebookEdit",
            "hooks": [hook]
        });
        set_gsdv_hook(hooks, "PostToolUse", Some(writes), false)?;
        Ok(())
    })
}

/// Edit the `hooks` object of a user's JSON file, written back only when something changed. A
/// file that is not a JSON object is left as it is.
/// Example: a missing file -> written with gsdv's hooks; `{"hooks": …` cut off -> an error.
fn edit_hooks(path: &Path, edit: impl FnOnce(&mut Map<String, Value>) -> Result<()>) -> Result<()> {
    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            return Err(error).with_context(|| format!("failed to read {}", path.display()));
        }
    };
    let before: Value = if content.trim().is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_str(&content)
            .with_context(|| format!("{} is not valid JSON", path.display()))?
    };
    let mut root = before.clone();
    let hooks = root
        .as_object_mut()
        .map(|root| {
            root.entry("hooks")
                .or_insert_with(|| Value::Object(Map::new()))
        })
        .and_then(Value::as_object_mut)
        .with_context(|| format!("{}: `hooks` is not an object", path.display()))?;
    edit(hooks)?;
    if root != before {
        fs::write(path, serde_json::to_string_pretty(&root)? + "\n")
            .with_context(|| format!("failed to write {}", path.display()))?;
    }
    Ok(())
}

/// Make `wanted` gsdv's only hook group of an event (None: no gsdv hook there) and return its
/// index; the user's groups keep their content and order. `keep_index` leaves an empty group
/// where gsdv's stood before a user's one: Codex trusts a hook by its position in the list.
/// Example: ([gsdv old, user's], None, true) -> [(empty), user's]; ([gsdv old], None, _) -> the
/// event goes.
fn set_gsdv_hook(
    hooks: &mut Map<String, Value>,
    event: &str,
    wanted: Option<Value>,
    keep_index: bool,
) -> Result<usize> {
    if wanted.is_none() && !hooks.contains_key(event) {
        return Ok(0);
    }
    let groups = hooks
        .entry(event)
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .with_context(|| format!("hooks of {event} are not a list"))?;
    let mut removed = false;
    for index in (0..groups.len()).rev() {
        if wanted.as_ref() == Some(&groups[index]) {
            continue;
        }
        let Some(entries) = groups[index].get_mut("hooks").and_then(Value::as_array_mut) else {
            continue;
        };
        let count = entries.len();
        entries.retain(|hook| !is_gsdv_agent_status_hook(hook));
        if entries.len() == count {
            continue;
        }
        removed = true;
        if entries.is_empty() && !(keep_index && index + 1 < groups.len()) {
            groups.remove(index);
        }
    }
    let Some(wanted) = wanted else {
        if removed && groups.is_empty() {
            hooks.remove(event);
        }
        return Ok(0);
    };
    if let Some(index) = groups.iter().position(|group| *group == wanted) {
        return Ok(index);
    }
    groups.push(wanted);
    Ok(groups.len() - 1)
}

/// Whether a hook entry is one gsdv wrote: its command is the installed script and nothing else,
/// quoted or not, `sh`-prefixed on Windows. Example: "'/Users/a/.gsdv/hooks/agent-status-hook'"
/// -> true; "/opt/my-agent-status-hook" -> false.
fn is_gsdv_agent_status_hook(hook: &Value) -> bool {
    hook.get("type").and_then(Value::as_str) == Some("command")
        && hook
            .get("command")
            .and_then(Value::as_str)
            .is_some_and(|command| {
                let command = command.trim();
                let script = command.strip_prefix("sh ").unwrap_or(command);
                let script = script.trim_matches(['\'', '"']);
                script.ends_with("/.gsdv/hooks/agent-status-hook")
                    && !script.contains(['\'', '"', ';', '|', '&'])
            })
}

/// The command that runs the installed hook script, as the hook files hold it, e.g.
/// "/Users/a/.gsdv/hooks/agent-status-hook".
fn installed_hook_command() -> Result<String> {
    let script = gsdv_home_dir()?.join("hooks").join("agent-status-hook");
    Ok(agent_status_hook_command(&script))
}

fn gsdv_home_dir() -> Result<PathBuf> {
    Ok(home_dir().context("HOME is not set")?.join(".gsdv"))
}

fn home_dir() -> Option<PathBuf> {
    crate::home::home_dir()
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
pub fn agent_hook_shell_path(path: &Path) -> String {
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

#[cfg(test)]
#[path = "install_test.rs"]
mod tests;
