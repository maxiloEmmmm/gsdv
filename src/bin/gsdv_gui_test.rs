use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

/// 验证 agent status hook 脚本会执行给定 gsdv 二进制。
#[test]
fn agent_status_hook_script_execs_given_binary_path() {
    let script = agent_status_hook_script(Path::new("/tmp/gsdv current/bin/gsdv"));

    assert_eq!(
        script,
        "#!/bin/sh\nexec '/tmp/gsdv current/bin/gsdv' agent-status-hook\n"
    );
}

/// 验证 Claude hook 安装会替换旧 gsdv hook。
#[test]
fn claude_hook_event_replaces_existing_gsdv_hook() {
    let mut root = serde_json::json!({
        "hooks": {
            "SessionEnd": [{
                "hooks": [
                    {
                        "type": "command",
                        "command": "'/old/agent-status-hook'",
                        "timeout": 5
                    },
                    {
                        "type": "command",
                        "command": "other-hook",
                        "timeout": 5
                    }
                ]
            }]
        }
    });

    install_claude_hook_event(&mut root, "SessionEnd", None, "'/new/agent-status-hook'");

    let groups = root["hooks"]["SessionEnd"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0]["hooks"].as_array().unwrap().len(), 1);
    assert_eq!(groups[0]["hooks"][0]["command"], "other-hook");
    assert_eq!(groups[1]["hooks"][0]["command"], "'/new/agent-status-hook'");
}

/// 验证 Codex feature 会迁移到新版 hooks key。
#[test]
fn codex_feature_migrates_deprecated_codex_hooks_key() {
    let updated = set_toml_feature_bool_removing_aliases(
        "[model]\nname = \"gpt-5\"\n\n[features]\ncodex_hooks = true\n",
        "hooks",
        true,
        &["codex_hooks"],
    );

    assert!(updated.contains("[features]\nhooks = true\n"));
    assert!(!updated.contains("codex_hooks"));
}

/// 验证 Codex hook 清理会移除 recent 遗留的工具事件。
#[test]
fn codex_hook_cleanup_removes_obsolete_tool_events() {
    let mut root = serde_json::json!({
        "hooks": {
            "PreToolUse": [{
                "matcher": "apply_patch|Write|Edit",
                "hooks": [{
                    "type": "command",
                    "command": "'/old/agent-status-hook'",
                    "timeout": 5
                }]
            }],
            "PostToolUse": [{
                "matcher": "apply_patch|Write|Edit",
                "hooks": [
                    {
                        "type": "command",
                        "command": "'/old/agent-status-hook'",
                        "timeout": 5
                    },
                    {
                        "type": "command",
                        "command": "other-hook",
                        "timeout": 5
                    }
                ]
            }]
        }
    });

    remove_codex_hook_event(&mut root, "PreToolUse");
    remove_codex_hook_event(&mut root, "PostToolUse");

    assert!(root["hooks"].get("PreToolUse").is_none());
    let groups = root["hooks"]["PostToolUse"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["hooks"].as_array().unwrap().len(), 1);
    assert_eq!(groups[0]["hooks"][0]["command"], "other-hook");
}

/// 验证 gsdv 计算出的信任 hash 与 Codex normalized identity 一致。
#[test]
fn codex_hook_trusted_hash_matches_normalized_identity() {
    let hash = codex_command_hook_hash(
        "session_start",
        None,
        "'/Users/test/.gsdv/hooks/agent-status-hook'",
        CODEX_AGENT_STATUS_HOOK_TIMEOUT,
        Some(CODEX_AGENT_STATUS_MESSAGE),
    );

    assert_eq!(
        hash,
        "sha256:a44aef407be1d22870fb19677d4381978bb4d50711a4700f111173b872e77a07"
    );
}

/// 验证安装 Codex hook 后会同步写入 hooks.state 信任状态。
#[test]
fn codex_hook_trust_state_is_written_after_install() {
    let root = unique_temp_dir("codex-hook-trust");
    fs::create_dir_all(&root).unwrap();
    let hooks_path = root.join("hooks.json");
    let config_path = root.join("config.toml");
    fs::write(&config_path, "[features]\nhooks = true\n").unwrap();

    let entries = install_codex_hooks_json(&hooks_path).unwrap();
    trust_installed_codex_hooks(&config_path, &entries).unwrap();

    let content = fs::read_to_string(&config_path).unwrap();
    assert!(content.contains("[hooks.state]"));
    assert!(content.contains("session_start:0:0"));
    assert!(content.contains("user_prompt_submit:0:0"));
    assert!(content.contains("stop:0:0"));
    // hook 命令里是当前 HOME 下的绝对路径，hash 随机器变化；hash 规则本身由
    // `codex_hook_trusted_hash_matches_normalized_identity` 钉住。
    let command = agent_status_hook_command(
        &gsdv_home_dir()
            .unwrap()
            .join("hooks")
            .join("agent-status-hook"),
    );
    let expected = codex_command_hook_hash(
        "session_start",
        None,
        &command,
        CODEX_AGENT_STATUS_HOOK_TIMEOUT,
        Some(CODEX_AGENT_STATUS_MESSAGE),
    );
    assert!(content.contains(&expected), "{expected} not in {content}");

    let _ = fs::remove_dir_all(root);
}

/// 测试用：按名字取内置 skill。
fn bundled_skill(name: &str) -> &'static BundledSkill {
    BUNDLED_SKILLS
        .iter()
        .find(|skill| skill.name == name)
        .unwrap()
}

/// 验证内置 skill 会写入目标目录。
#[test]
fn install_skill_writes_gsdv_wf_skill() {
    let root = unique_temp_dir("install-skill");
    let skill_dir = root.join("skills/gsdv-wf");

    install_bundled_skill(&skill_dir, bundled_skill("gsdv-wf")).unwrap();

    let content = fs::read_to_string(skill_dir.join("SKILL.md")).unwrap();
    assert!(content.contains("name: gsdv-wf"));
    assert_eq!(content, ensure_trailing_newline(GSDV_WF_SKILL));

    let _ = fs::remove_dir_all(root);
}

/// 验证内置 skill 会覆盖已有目标文件。
#[test]
fn install_skill_overwrites_existing_skill_file() {
    let root = unique_temp_dir("install-skill-overwrite");
    let skill_dir = root.join("skills/gsdv-wf");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(skill_dir.join("SKILL.md"), "old skill\n").unwrap();

    install_bundled_skill(&skill_dir, bundled_skill("gsdv-wf")).unwrap();

    let content = fs::read_to_string(skill_dir.join("SKILL.md")).unwrap();
    assert!(content.contains("name: gsdv-wf"));
    assert!(!content.contains("old skill"));

    let _ = fs::remove_dir_all(root);
}

/// 验证 gsdv-chart skill 带上参考文件、完整作图指南与 JSON Schema。
#[test]
fn install_chart_skill_writes_guide_and_schema_next_to_skill() {
    let root = unique_temp_dir("install-chart-skill");
    let skill_dir = root.join("skills/gsdv-chart");

    install_bundled_skill(&skill_dir, bundled_skill("gsdv-chart")).unwrap();

    let skill = fs::read_to_string(skill_dir.join("SKILL.md")).unwrap();
    assert!(skill.contains("name: gsdv-chart"));
    assert!(skill.contains("\"${GSDV_BIN:-$HOME/.gsdv/hooks/gsdv}\" chart-check"));
    let guide = fs::read_to_string(skill_dir.join("chart-authoring.md")).unwrap();
    assert!(guide.contains("```chart"));
    let schema: Value =
        serde_json::from_str(&fs::read_to_string(skill_dir.join("spec.schema.json")).unwrap())
            .unwrap();
    assert!(schema["$defs"]["nodeType"]["enum"].is_array());
    for reference in [
        "patterns.md",
        "files.md",
        "layout.md",
        "relations.md",
        "diagrams.md",
        "graphs.md",
        "g6.schema.json",
    ] {
        assert!(skill_dir.join(reference).is_file(), "{reference}");
    }

    let _ = fs::remove_dir_all(root);
}

/// 每个 `assets/skills/<name>/` 下的文件都要被打包安装，SKILL.md 引用的参考文件都要存在。
#[test]
fn bundled_skills_cover_every_asset_file() {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/skills");
    let mut asset_dirs = fs::read_dir(&assets)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .collect::<Vec<_>>();
    asset_dirs.sort();
    let mut bundled = BUNDLED_SKILLS
        .iter()
        .map(|skill| skill.name.to_string())
        .collect::<Vec<_>>();
    bundled.sort();
    assert_eq!(asset_dirs, bundled);
    for skill in &BUNDLED_SKILLS {
        for entry in fs::read_dir(assets.join(skill.name)).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().to_string();
            assert!(
                skill.files.iter().any(|(file, _)| *file == name),
                "{}/{name} is not installed",
                skill.name
            );
        }
        let main = skill
            .files
            .iter()
            .find(|(file, _)| *file == "SKILL.md")
            .unwrap()
            .1;
        for (file, _) in skill.files.iter().filter(|(file, _)| *file != "SKILL.md") {
            assert!(
                main.contains(&format!("`{file}`")),
                "{}/SKILL.md does not reference {file}",
                skill.name
            );
        }
    }
}

/// 上次安装过、现已下线的参考文件会被删除；用户自己放的文件和目录外的路径不动。
#[test]
fn install_skill_removes_retired_files_from_previous_install() {
    let root = unique_temp_dir("install-skill-retired");
    let skill_dir = root.join("skills/gsdv-panel");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(skill_dir.join("old-guide.md"), "retired\n").unwrap();
    fs::write(skill_dir.join("notes.md"), "user file\n").unwrap();
    fs::write(root.join("outside.md"), "outside\n").unwrap();
    fs::write(
        skill_dir.join(SKILL_MANIFEST_FILE),
        "SKILL.md\nold-guide.md\n../../outside.md\n",
    )
    .unwrap();

    install_bundled_skill(&skill_dir, bundled_skill("gsdv-panel")).unwrap();

    assert!(!skill_dir.join("old-guide.md").exists());
    assert!(skill_dir.join("notes.md").exists());
    assert!(root.join("outside.md").exists());
    assert!(skill_dir.join("explain.md").is_file());
    let manifest = fs::read_to_string(skill_dir.join(SKILL_MANIFEST_FILE)).unwrap();
    assert!(manifest.lines().any(|line| line == "explain.md"));
    assert!(!manifest.contains("old-guide.md"));

    let _ = fs::remove_dir_all(root);
}

/// 验证 chart-check hook 把全部参数转发给 `gsdv chart-check`。
#[test]
fn chart_check_hook_forwards_all_arguments() {
    let script = chart_check_hook_script(Path::new("/opt/gsdv bin/gsdv"));
    assert!(script.starts_with("#!/bin/sh\n"));
    assert!(script.contains("exec '/opt/gsdv bin/gsdv' chart-check \"$@\""));
}

/// 生成不会和并发测试互相覆盖的临时目录。
fn unique_temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("gsdv-{name}-{nanos}"))
}

/// 指定独立 store 的运行（测试、演示、worktree 里的临时构建）不改用户全局的 hook 与 skill。
#[test]
fn isolated_store_skips_global_hook_install() {
    use std::ffi::OsStr;
    assert!(skip_global_install_for(Some(OsStr::new(
        "/tmp/gsdv-test/store.json"
    ))));
    assert!(!skip_global_install_for(Some(OsStr::new(""))));
    assert!(!skip_global_install_for(None));
}

/// 已下线的 skill：只删 gsdv 装的（SKILL.md 声明同名），用户自己的同名目录保留。
#[test]
fn retired_skill_cleanup_removes_only_gsdv_installed_dirs() {
    let root = std::env::temp_dir().join(format!(
        "gsdv-retired-skill-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let ours = root.join("ours");
    let theirs = root.join("theirs");
    fs::create_dir_all(&ours).unwrap();
    fs::create_dir_all(&theirs).unwrap();
    fs::write(
        ours.join("SKILL.md"),
        "---\nname: gsdv-image\ndescription: \"Show a local image\"\n---\n\nbody\n",
    )
    .unwrap();
    fs::write(theirs.join("SKILL.md"), "---\nname: my-image\n---\n").unwrap();
    remove_retired_skill(&ours, "gsdv-image").unwrap();
    remove_retired_skill(&theirs, "gsdv-image").unwrap();
    remove_retired_skill(&root.join("missing"), "gsdv-image").unwrap();
    assert!(!ours.exists());
    assert!(theirs.join("SKILL.md").exists());
    let _ = fs::remove_dir_all(root);
}

/// 已下线的 show-image hook：只删 gsdv 生成的 `image.show` 脚本。
#[test]
fn retired_hook_cleanup_removes_only_matching_gsdv_script() {
    let root = std::env::temp_dir().join(format!(
        "gsdv-retired-hook-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let ours = root.join("show-image");
    let theirs = root.join("other");
    fs::write(
        &ours,
        "#!/bin/sh\nexec '/x/gsdv' hook-client --endpoint \"$E\" --key image.show --data \"$1\"\n",
    )
    .unwrap();
    fs::write(&theirs, "#!/bin/sh\necho mine\n").unwrap();
    remove_retired_hook(&ours, "image.show").unwrap();
    remove_retired_hook(&theirs, "image.show").unwrap();
    assert!(!ours.exists());
    assert!(theirs.exists());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn unknown_subcommand_is_rejected_but_flags_and_known_commands_pass() {
    assert_eq!(unknown_subcommand(Some("pannel")), Some("pannel"));
    assert_eq!(unknown_subcommand(Some("panel")), None);
    assert_eq!(unknown_subcommand(Some("tui")), None);
    assert_eq!(unknown_subcommand(Some("--agent")), None);
    assert_eq!(unknown_subcommand(None), None);
}

#[test]
fn gsdv_shim_forwards_all_arguments() {
    let script = gsdv_shim_script(Path::new("/opt/gsdv bin/gsdv"));
    assert!(script.starts_with("#!/bin/sh\n"));
    assert!(
        script.contains("exec '/opt/gsdv bin/gsdv' \"$@\""),
        "{script}"
    );
}

#[test]
fn retired_asset_cleanup_failure_is_not_fatal() {
    assert!(!nonfatal(
        "remove retired assets",
        Err(anyhow::anyhow!("denied"))
    ));
    assert!(nonfatal("remove retired assets", Ok(())));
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
