use super::*;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) static ENV_LOCK: Mutex<()> = Mutex::new(());

/// 保存 rail 状态（无关闭中的 NMK、无全局默认值），测试专用。
///
/// 例：`save_workspace_store(&[ws], 0, false, false, &{}, false)` -> store 里只有 `ws`。
fn save_workspace_store(
    workspaces: &[WorkspaceViewData],
    active: usize,
    rail_collapsed: bool,
    focus_filter_enabled: bool,
    spotlight_agents: &BTreeMap<String, u8>,
    spotlight_rank_mode: bool,
) {
    save_workspace_store_and_defaults(
        workspaces,
        active,
        rail_collapsed,
        focus_filter_enabled,
        spotlight_agents,
        spotlight_rank_mode,
        &BTreeMap::new(),
        None,
    )
    .unwrap();
}

#[test]
fn load_initial_gui_data_allows_zero_workspaces() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("zero_workspaces");
    let store = root.join("store.json");
    fs::write(&store, r#"{"active":0,"workspaces":[]}"#).unwrap();
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }

    let data = load_initial_gui_data(AgentKind::Codex);

    assert!(data.workspaces.is_empty());
    assert_eq!(data.active_workspace, 0);

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn default_agent_kind_round_trips_through_store() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("default_agent_kind");
    let store = root.join("store.json");
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }

    assert_eq!(load_default_agent_kind(), None);

    save_default_agent_kind(AgentKind::Claude).unwrap();

    assert_eq!(load_default_agent_kind(), Some(AgentKind::Claude));

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

/// 验证 workspace terminal 历史按 workspace 粒度独立读写。
#[test]
fn workspace_terminal_history_round_trips_by_workspace() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("workspace_terminal_history");
    let store = root.join("store.json");
    let workspace = root.join("repo");
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }

    save_workspace_terminal_history(&workspace, "pwd\n/tmp/repo").unwrap();

    assert_eq!(
        load_workspace_terminal_history(&workspace),
        "pwd\n/tmp/repo"
    );

    delete_workspace_terminal_history(&workspace).unwrap();
    assert_eq!(load_workspace_terminal_history(&workspace), "");

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

/// 验证 workspace 粒度文件统一落到同一个 hash 目录。
#[test]
fn workspace_scoped_files_share_workspace_store_dir() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("workspace_store_dir");
    let store = root.join("store.json");
    let workspace = root.join("repo");
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }

    let gws = workspace_store_dir(&workspace).unwrap();

    assert_eq!(
        workspace_memo_path(&workspace).unwrap(),
        gws.join("memo.md")
    );
    assert_eq!(
        workspace_terminal_history_path(&workspace).unwrap(),
        gws.join("terminal.txt")
    );
    assert_eq!(
        workspace_recent_markdowns_path(&workspace).unwrap(),
        gws.join("recent-markdowns.json")
    );
    assert_eq!(gws.parent().unwrap(), root.join("workspaces"));

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

/// 验证 workspace 最近编辑 Markdown 记录走独立 sidecar。
#[test]
fn workspace_recent_markdowns_round_trips_by_workspace() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("workspace_recent_markdowns");
    let store = root.join("store.json");
    let workspace = root.join("repo");
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }
    let recent = vec![RecentMarkdownEntry {
        path: PathBuf::from("docs/a.md"),
        edited_at_ms: 42,
    }];

    save_workspace_recent_markdowns(&workspace, &recent).unwrap();

    assert_eq!(load_workspace_recent_markdowns(&workspace), recent);

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn theme_mode_round_trips_through_store() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("theme_mode");
    let store = root.join("store.json");
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }

    assert_eq!(load_theme_mode(), None);

    save_theme_mode(ThemeMode::Light).unwrap();

    assert_eq!(load_theme_mode(), Some(ThemeMode::Light));

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

/// 验证界面语言会写入全局 store 并可重新读取。
#[test]
fn app_language_round_trips_through_store() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("app_language");
    let store = root.join("store.json");
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }

    assert_eq!(load_app_language(), AppLanguage::English);

    save_app_language(AppLanguage::Japanese).unwrap();

    assert_eq!(load_app_language(), AppLanguage::Japanese);

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn font_settings_round_trips_through_store() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("font_settings");
    let store = root.join("store.json");
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }

    let settings = FontSettings {
        default_fonts: FontSurfaceSettings::default(),
        agent: FontSurfaceSettings {
            family: FontFamilySetting::System,
            size: 14.5,
            system_name: Some("Agent Font".to_string()),
            system_path: Some("/tmp/agent-font.ttf".to_string()),
            fallback_system_name: Some("Agent Fallback".to_string()),
            fallback_system_path: Some("/tmp/agent-fallback.ttf".to_string()),
        },
        terminal: FontSurfaceSettings {
            family: FontFamilySetting::Monospace,
            size: 13.5,
            system_name: None,
            system_path: None,
            fallback_system_name: None,
            fallback_system_path: None,
        },
        editor: FontSurfaceSettings {
            family: FontFamilySetting::System,
            size: 16.0,
            system_name: Some("Demo Font".to_string()),
            system_path: Some("/tmp/demo-font.ttf".to_string()),
            fallback_system_name: None,
            fallback_system_path: None,
        },
    };
    save_font_settings(&settings).unwrap();

    assert_eq!(load_font_settings(), settings);

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn home_codex_markdown_is_visible_by_default() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("home_codex_outline");
    let workspace = root.join("workspace");
    let codex = root.join(".codex");
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&codex).unwrap();
    fs::write(codex.join("AGENTS.md"), "# Agents\n").unwrap();
    let previous_home = env::var_os("HOME");
    unsafe {
        env::set_var("HOME", &root);
    }

    let outline = build_outline(&workspace, &[]);

    assert!(outline_contains_file(&outline, &codex.join("AGENTS.md")));

    unsafe {
        match previous_home {
            Some(home) => env::set_var("HOME", home),
            None => env::remove_var("HOME"),
        }
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn attached_outline_directory_is_visible_beside_workspace_root() {
    let root = test_root("attached_outline_visible");
    let workspace = root.join("workspace");
    let attached = root.join("notes");
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&attached).unwrap();
    fs::write(attached.join("README.md"), "# Notes\n").unwrap();

    let outline = build_outline(&workspace, std::slice::from_ref(&attached));

    assert!(outline_contains_file(&outline, &attached.join("README.md")));
    assert!(outline.iter().any(|node| matches!(
        node,
        OutlineNode::Root {
            root_kind: OutlineRootKind::Attached,
            key,
            ..
        } if key == &attached
    )));

    let _ = fs::remove_dir_all(root);
}

/// 验证 outline 刷新不会重新展开用户刚折叠的选中文件父级。
#[test]
fn refresh_workspace_outline_preserves_collapsed_selected_parent() {
    let root = test_root("outline_preserves_collapsed_selected_parent");
    let workspace = root.join("workspace");
    fs::create_dir_all(workspace.join("src/nested")).unwrap();
    fs::write(workspace.join("src/nested/README.md"), "# Nested\n").unwrap();
    let selected = PathBuf::from("src/nested/README.md");
    let mut outline = build_outline(&workspace, &[]);
    assert!(set_outline_dir_expanded(
        &mut outline,
        Path::new("src"),
        false
    ));
    let mut workspace_data = test_workspace_data(workspace.clone(), Some(selected), outline);

    let (_, outline, selected_file) = refresh_workspace_outline_parts(
        &workspace_data.path,
        &workspace_data.attached_outline_dirs,
        &workspace_data.outline,
        workspace_data.selected_file.clone(),
    );
    workspace_data.outline = outline;
    workspace_data.selected_file = selected_file;

    let src = find_outline_dir(&workspace_data.outline, Path::new("src")).unwrap();
    match src {
        OutlineNode::Dir { expanded, .. } => assert!(!expanded),
        _ => panic!("expected src dir"),
    }

    let _ = fs::remove_dir_all(root);
}

/// 验证 outline 刷新不会把用户折叠的 workspace root 写回展开。
#[test]
fn refresh_workspace_outline_preserves_collapsed_root() {
    let root = test_root("outline_preserves_collapsed_root");
    let workspace = root.join("workspace");
    fs::create_dir_all(workspace.join("src")).unwrap();
    fs::write(workspace.join("src/README.md"), "# Src\n").unwrap();
    let mut outline = build_outline(&workspace, &[]);
    if let Some(OutlineNode::Root { expanded, .. }) = outline.get_mut(0) {
        *expanded = false;
    }
    let mut workspace_data = test_workspace_data(
        workspace.clone(),
        Some(PathBuf::from("src/README.md")),
        outline,
    );

    let (_, outline, selected_file) = refresh_workspace_outline_parts(
        &workspace_data.path,
        &workspace_data.attached_outline_dirs,
        &workspace_data.outline,
        workspace_data.selected_file.clone(),
    );
    workspace_data.outline = outline;
    workspace_data.selected_file = selected_file;

    match &workspace_data.outline[0] {
        OutlineNode::Root { expanded, .. } => assert!(!expanded),
        _ => panic!("expected workspace root"),
    }

    let _ = fs::remove_dir_all(root);
}

#[test]
fn network_settings_round_trip_through_store() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("network_settings");
    let store = root.join("store.json");
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }

    let settings = NetworkSettings {
        proxy_enabled: true,
        proxy: "http://proxy.local:8080".to_string(),
        no_proxy: "example.com 127.0.0.1/8,.internal".to_string(),
        mirror_proxy_protocol: false,
    };
    save_network_settings(&settings).unwrap();

    let loaded = load_network_settings();
    assert_eq!(loaded, settings);
    assert_eq!(
        loaded.env_vars(),
        vec![
            (
                "http_proxy".to_string(),
                "http://proxy.local:8080".to_string()
            ),
            (
                "https_proxy".to_string(),
                "http://proxy.local:8080".to_string()
            ),
            (
                "no_proxy".to_string(),
                "192.168.0.0/16,127.0.0.1/8,example.com,.internal".to_string()
            ),
        ]
    );

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn default_network_settings_leave_proxy_empty() {
    let settings = NetworkSettings::default();

    assert!(settings.proxy.is_empty());
    assert!(settings.no_proxy.is_empty());
    assert!(!settings.proxy_enabled);
    assert!(settings.env_vars().is_empty());
}

#[test]
fn network_settings_preserve_local_proxy() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("local_proxy_settings");
    let store = root.join("store.json");
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }

    let settings = NetworkSettings {
        proxy_enabled: true,
        proxy: "http://127.0.0.1:7890".to_string(),
        no_proxy: String::new(),
        mirror_proxy_protocol: false,
    };
    save_network_settings(&settings).unwrap();

    let loaded = load_network_settings();

    assert_eq!(loaded, settings);
    assert_eq!(
        loaded.env_vars(),
        vec![
            (
                "http_proxy".to_string(),
                "http://127.0.0.1:7890".to_string()
            ),
            (
                "https_proxy".to_string(),
                "http://127.0.0.1:7890".to_string()
            ),
            (
                "no_proxy".to_string(),
                "192.168.0.0/16,127.0.0.1/8".to_string()
            ),
        ]
    );

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

/// 验证开启互补协议后 HTTP 代理会额外生成 SOCKS env。
#[test]
fn network_settings_mirror_http_proxy_to_socks_env() {
    let settings = NetworkSettings {
        proxy_enabled: true,
        proxy: "http://127.0.0.1:7890".to_string(),
        no_proxy: String::new(),
        mirror_proxy_protocol: true,
    };

    assert_eq!(
        settings.env_vars(),
        vec![
            (
                "http_proxy".to_string(),
                "http://127.0.0.1:7890".to_string()
            ),
            (
                "https_proxy".to_string(),
                "http://127.0.0.1:7890".to_string()
            ),
            (
                "all_proxy".to_string(),
                "socks5://127.0.0.1:7890".to_string()
            ),
            (
                "no_proxy".to_string(),
                "192.168.0.0/16,127.0.0.1/8".to_string()
            ),
        ]
    );
}

/// 验证开启互补协议后 SOCKS 代理会额外生成 HTTP env。
#[test]
fn network_settings_mirror_socks_proxy_to_http_env() {
    let settings = NetworkSettings {
        proxy_enabled: true,
        proxy: "socks5://127.0.0.1:7891".to_string(),
        no_proxy: String::new(),
        mirror_proxy_protocol: true,
    };

    assert_eq!(
        settings.env_vars(),
        vec![
            (
                "all_proxy".to_string(),
                "socks5://127.0.0.1:7891".to_string()
            ),
            (
                "http_proxy".to_string(),
                "http://127.0.0.1:7891".to_string()
            ),
            (
                "https_proxy".to_string(),
                "http://127.0.0.1:7891".to_string()
            ),
            (
                "no_proxy".to_string(),
                "192.168.0.0/16,127.0.0.1/8".to_string()
            ),
        ]
    );
}

#[test]
fn save_workspace_store_preserves_default_agent_kind() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("preserve_default_agent_kind");
    let store = root.join("store.json");
    fs::write(
            &store,
            r#"{"default_agent_kind":"claude","theme_mode":"light","network_settings":{"proxy":"http://proxy.local:8080","no_proxy":"example.com","mirror_proxy_protocol":true},"runtime_settings":{"max_frame_rate":45,"agent_busy_auto_go_minutes":7,"pomodoro_enabled":false,"pomodoro_work_minutes":30,"pomodoro_rest_minutes":9},"font_settings":{"terminal":{"family":"monospace","size":13.0},"editor":{"family":"proportional","size":15.0}},"workspaces":[]}"#,
        )
        .unwrap();
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }
    let workspace = WorkspaceViewData {
        nmk: Default::default(),
        outline_panel_collapsed: false,
        focused: false,
        helix_work_dir: None,
        agent_rows: Vec::new(),
        agent_focus: None,
        name: "repo".to_string(),
        path: root.join("repo"),
        agent_kind: AgentKind::Codex,
        agent_model: None,
        agent_model_provider: None,
        agent_effort: None,
        agent_fast_mode: None,
        agent_work_dir: None,
        agent_id: "agent".to_string(),
        session_id: None,
        subagents: Vec::new(),
        activity: WorkspaceActivity::Unknown,
        center_mode: CenterMode::Agent,
        previous_center_mode: CenterMode::Agent,
        selected_file: None,
        outline: Vec::new(),
        outline_favorites: BTreeSet::new(),
        attached_outline_dirs: Vec::new(),
        recent_markdowns: Vec::new(),
        markdown_outline_collapsed: false,
        memo: String::new(),
    };

    save_workspace_store(&[workspace], 0, false, false, &BTreeMap::new(), false);

    let content = fs::read_to_string(&store).unwrap();
    assert!(content.contains(r#""default_agent_kind": "claude""#));
    assert!(content.contains(r#""theme_mode": "light""#));
    assert!(content.contains(r#""proxy": "http://proxy.local:8080""#));
    assert!(content.contains(r#""no_proxy": "example.com""#));
    assert!(content.contains(r#""mirror_proxy_protocol": true"#));
    assert!(content.contains(r#""max_frame_rate": 45"#));
    assert!(content.contains(r#""agent_busy_auto_go_minutes": 7"#));
    assert!(content.contains(r#""pomodoro_enabled": false"#));
    assert!(content.contains(r#""pomodoro_work_minutes": 30"#));
    assert!(content.contains(r#""pomodoro_rest_minutes": 9"#));
    assert!(content.contains(r#""pomodoro_warning_remaining_percent": 20"#));
    assert!(content.contains(r#""font_settings""#));
    assert!(content.contains(r#""family": "proportional""#));

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn load_initial_gui_data_restores_persisted_workspace_state() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("restore_workspace_state");
    let workspace = root.join("repo");
    fs::create_dir_all(workspace.join("docs")).unwrap();
    fs::write(workspace.join("docs").join("plan.md"), "# Plan\n").unwrap();
    let store = root.join("store.json");
    let content = format!(
        r#"{{
                "active": 0,
                "workspaces": [{{
                    "path": "{}",
                    "session_id": "session-123",
                    "reviewer_mode": "gsd",
                    "markdown_outline_collapsed": true
                }}]
            }}"#,
        workspace.display()
    );
    fs::write(&store, content).unwrap();
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }

    let data = load_initial_gui_data(AgentKind::Codex);

    assert_eq!(data.workspaces.len(), 1);
    let workspace = &data.workspaces[0];
    assert_eq!(workspace.session_id.as_deref(), Some("session-123"));
    assert_eq!(
        workspace.selected_file.as_deref(),
        Some(Path::new("docs/plan.md"))
    );
    assert_eq!(workspace.agent_kind, AgentKind::Codex);
    assert!(workspace.markdown_outline_collapsed);

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn load_initial_gui_data_restores_persisted_agent_kind() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("restore_persisted_agent_kind");
    let workspace = root.join("repo");
    fs::create_dir_all(&workspace).unwrap();
    let store = root.join("store.json");
    let content = format!(
        r#"{{
                "active": 0,
                "workspaces": [{{
                    "path": "{}",
                    "agent_kind": "codex",
                    "session_id": "codex-session"
                }}]
            }}"#,
        workspace.display()
    );
    fs::write(&store, content).unwrap();
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
        env::remove_var("GSDV_AGENT_STATUS_PATH");
    }

    let data = load_initial_gui_data(AgentKind::Claude);

    assert_eq!(data.workspaces.len(), 1);
    assert_eq!(data.workspaces[0].agent_kind, AgentKind::Codex);
    assert_eq!(
        data.workspaces[0].session_id.as_deref(),
        Some("codex-session")
    );

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn save_workspace_store_persists_agent_kind() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("save_agent_kind");
    let store = root.join("store.json");
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }
    let workspace = WorkspaceViewData {
        nmk: Default::default(),
        outline_panel_collapsed: false,
        focused: false,
        helix_work_dir: None,
        agent_rows: Vec::new(),
        agent_focus: None,
        name: "repo".to_string(),
        path: root.join("repo"),
        agent_kind: AgentKind::Claude,
        agent_model: None,
        agent_model_provider: None,
        agent_effort: None,
        agent_fast_mode: None,
        agent_work_dir: None,
        agent_id: "agent".to_string(),
        session_id: None,
        subagents: Vec::new(),
        activity: WorkspaceActivity::Unknown,
        center_mode: CenterMode::Agent,
        previous_center_mode: CenterMode::Agent,
        selected_file: None,
        outline: Vec::new(),
        outline_favorites: BTreeSet::new(),
        attached_outline_dirs: Vec::new(),
        recent_markdowns: Vec::new(),
        markdown_outline_collapsed: true,
        memo: String::new(),
    };

    save_workspace_store(&[workspace], 0, false, false, &BTreeMap::new(), false);

    let content = fs::read_to_string(&store).unwrap();
    assert!(content.contains(r#""agent_kind": "claude""#));
    assert!(!content.contains("session_id"));
    assert!(!content.contains("selected_file"));
    assert!(!content.contains("center_mode"));
    assert!(!content.contains("reviewer_mode"));
    assert!(content.contains(r#""markdown_outline_collapsed": true"#));

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn save_workspace_store_persists_attached_outline_dirs() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("save_attached_outline_dirs");
    let store = root.join("store.json");
    let attached = root.join("notes");
    fs::create_dir_all(&attached).unwrap();
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }
    let mut workspace = test_workspace_data(root.join("repo"), None, Vec::new());
    workspace.attached_outline_dirs = vec![attached.clone()];

    save_workspace_store(&[workspace], 0, false, false, &BTreeMap::new(), false);

    let content = fs::read_to_string(&store).unwrap();
    assert!(content.contains("attached_outline_dirs"));
    assert!(content.contains(&attached.to_string_lossy().to_string()));

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn save_workspace_store_persists_non_empty_session_id() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("save_session_id");
    let store = root.join("store.json");
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }
    let workspace = WorkspaceViewData {
        nmk: Default::default(),
        outline_panel_collapsed: false,
        focused: false,
        helix_work_dir: None,
        agent_rows: Vec::new(),
        agent_focus: None,
        name: "repo".to_string(),
        path: root.join("repo"),
        agent_kind: AgentKind::Codex,
        agent_model: None,
        agent_model_provider: None,
        agent_effort: None,
        agent_fast_mode: None,
        agent_work_dir: None,
        agent_id: "agent".to_string(),
        session_id: Some("session-abc".to_string()),
        subagents: Vec::new(),
        activity: WorkspaceActivity::Unknown,
        center_mode: CenterMode::Agent,
        previous_center_mode: CenterMode::Agent,
        selected_file: None,
        outline: Vec::new(),
        outline_favorites: BTreeSet::new(),
        attached_outline_dirs: Vec::new(),
        recent_markdowns: Vec::new(),
        markdown_outline_collapsed: false,
        memo: String::new(),
    };

    save_workspace_store(&[workspace], 0, false, false, &BTreeMap::new(), false);

    let content = fs::read_to_string(&store).unwrap();
    assert!(content.contains(r#""session_id": "session-abc""#));

    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}

fn test_root(name: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = env::temp_dir().join(format!("gsdv-data-{name}-{unique}"));
    fs::create_dir_all(&root).unwrap();
    root
}

fn outline_contains_file(nodes: &[OutlineNode], expected: &Path) -> bool {
    nodes.iter().any(|node| match node {
        OutlineNode::Root { children, .. } | OutlineNode::Dir { children, .. } => {
            outline_contains_file(children, expected)
        }
        OutlineNode::File { path, .. } => path == expected,
    })
}

fn find_outline_dir<'a>(nodes: &'a [OutlineNode], expected: &Path) -> Option<&'a OutlineNode> {
    for node in nodes {
        match node {
            OutlineNode::Root { children, .. } => {
                if let Some(found) = find_outline_dir(children, expected) {
                    return Some(found);
                }
            }
            OutlineNode::Dir { key, children, .. } => {
                if key == expected {
                    return Some(node);
                }
                if let Some(found) = find_outline_dir(children, expected) {
                    return Some(found);
                }
            }
            OutlineNode::File { .. } => {}
        }
    }
    None
}

/// Sets a directory expansion flag by its stable outline key.
fn set_outline_dir_expanded(nodes: &mut [OutlineNode], expected: &Path, value: bool) -> bool {
    for node in nodes {
        match node {
            OutlineNode::Root { children, .. } => {
                if set_outline_dir_expanded(children, expected, value) {
                    return true;
                }
            }
            OutlineNode::Dir {
                key,
                expanded,
                children,
                ..
            } => {
                if key == expected {
                    *expanded = value;
                    return true;
                }
                if set_outline_dir_expanded(children, expected, value) {
                    return true;
                }
            }
            OutlineNode::File { .. } => continue,
        }
    }
    false
}

/// Builds a minimal workspace record for outline refresh tests.
fn test_workspace_data(
    path: PathBuf,
    selected_file: Option<PathBuf>,
    outline: Vec<OutlineNode>,
) -> WorkspaceViewData {
    WorkspaceViewData {
        nmk: Default::default(),
        outline_panel_collapsed: false,
        focused: false,
        helix_work_dir: None,
        agent_rows: Vec::new(),
        agent_focus: None,
        name: "workspace".to_string(),
        path,
        agent_kind: AgentKind::Codex,
        agent_model: None,
        agent_model_provider: None,
        agent_effort: None,
        agent_fast_mode: None,
        agent_work_dir: None,
        agent_id: "agent".to_string(),
        session_id: None,
        subagents: Vec::new(),
        activity: WorkspaceActivity::Unknown,
        center_mode: CenterMode::Agent,
        previous_center_mode: CenterMode::Agent,
        selected_file,
        outline,
        outline_favorites: BTreeSet::new(),
        attached_outline_dirs: Vec::new(),
        recent_markdowns: Vec::new(),
        markdown_outline_collapsed: false,
        memo: String::new(),
    }
}

/// 验证 Codex 配置中的 model provider 表名可被解析。
#[test]
fn codex_model_provider_names_reads_top_level_provider_tables() {
    let content = r#"
[model_providers.example-provider]
base_url = "https://provider.example"

[model_providers.never]
base_url = "http://never.example"

[model_providers.example-provider.headers]
authorization = "redacted"
"#;

    assert_eq!(
        codex_model_provider_names_from_config(content),
        vec!["example-provider".to_string(), "never".to_string()]
    );
}

#[test]
fn isolated_store_defaults_remote_server_off_but_keeps_explicit_setting() {
    use std::ffi::OsStr;
    // Real user (no GSDV_STORE_PATH): unchanged default.
    assert_eq!(
        default_remote_server_enabled_for(None),
        DEFAULT_REMOTE_SERVER_ENABLED
    );
    assert_eq!(
        default_remote_server_enabled_for(Some(OsStr::new(""))),
        DEFAULT_REMOTE_SERVER_ENABLED
    );
    // Isolated run: off when the store says nothing.
    assert!(!default_remote_server_enabled_for(Some(OsStr::new(
        "/tmp/gsdv-store"
    ))));
    // An explicit store setting is kept either way (the serde default only fills a missing field).
    let on: RuntimeSettings = serde_json::from_str(r#"{"remote_server_enabled": true}"#).unwrap();
    assert!(on.remote_server_enabled);
    let off: RuntimeSettings = serde_json::from_str(r#"{"remote_server_enabled": false}"#).unwrap();
    assert!(!off.remote_server_enabled);
}

#[test]
fn atomic_store_write_replaces_content_and_leaves_no_temp_files() {
    let root = test_root("atomic_write");
    let store = root.join("store");
    fs::write(&store, "old").unwrap();
    write_file_atomic(&store, "{\"active\":0}").unwrap();
    assert_eq!(fs::read_to_string(&store).unwrap(), "{\"active\":0}");
    let names: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("store")]);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn atomic_store_write_respects_read_only_store() {
    let root = test_root("atomic_write_readonly");
    let store = root.join("store");
    fs::write(&store, "keep").unwrap();
    let mut permissions = fs::metadata(&store).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&store, permissions).unwrap();
    let error = write_file_atomic(&store, "new").unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
    assert_eq!(fs::read_to_string(&store).unwrap(), "keep");
    let mut permissions = fs::metadata(&store).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&store, permissions).unwrap();
    let _ = fs::remove_dir_all(root);
}

/// 读不了的 store（这里是旧台账：字符串形式的 `waits_for` 与 `"merged"`）保持原样：载入、设置保存、
/// workspace 保存之后文件逐字节不变，两种保存都返回 Err，`store_error` 带路径与行列；目录里不多出副本。
#[test]
fn unreadable_store_is_kept_byte_identical_and_every_save_is_refused() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("unreadable_store");
    let workspace = root.join("ws");
    fs::create_dir_all(&workspace).unwrap();
    let store = root.join("store");
    let change = serde_json::json!({
        "source_n": "n-ws", "manager": "m1", "kind": "development", "text": "old",
        "workers": ["k1"], "results": {"k1": "done"},
        "merges": {"k1": {"merged": {"files": ["a.rs"]}}},
        "blocks": [{"id": 1, "action": "land", "reason": "wait", "since": 0, "waits_for": "c7"}]
    });
    let original = serde_json::to_string_pretty(&serde_json::json!({
        "active": 0, "theme_mode": "dark",
        "workspaces": [{"path": workspace, "nmk": {"enabled": true, "changes": {"c1": change}}}]
    }))
    .unwrap();
    fs::write(&store, &original).unwrap();
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }

    let data = load_initial_gui_data(AgentKind::Codex);
    let settings = save_theme_mode(ThemeMode::Light);
    let mut open = test_workspace_data(workspace.clone(), None, Vec::new());
    open.session_id = Some("session-new".into());
    let workspaces = save_workspace_store_and_defaults(
        &[open],
        0,
        false,
        false,
        &BTreeMap::new(),
        false,
        &BTreeMap::new(),
        None,
    );
    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }

    assert!(data.workspaces.is_empty());
    let reason = data.store_error.expect("the reason is reported");
    assert!(reason.contains(&store.display().to_string()), "{reason}");
    assert!(
        reason.contains("line") && reason.contains("column"),
        "{reason}"
    );
    assert!(settings.is_err(), "the settings save wrote the store");
    assert!(workspaces.is_err(), "the workspace save wrote the store");
    assert_eq!(fs::read_to_string(&store).unwrap(), original);
    let names: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("store"))
        .collect();
    assert_eq!(names, ["store"], "no copy beside the kept file");
    let _ = fs::remove_dir_all(root);
}

/// Load an old workspace and its Markdown, dispatch a change, then reopen the actual store and resume both providers.
#[test]
fn nmk_workflow_assignment_decision_and_provider_resume_survive_reload() {
    use super::super::{
        nmk_model::{NmkTaskKind, nmk_requirements},
        workflow_test::load_workflow_tree,
    };
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("nmk-store");
    let workspace = root.join("workspace");
    let project = workspace.join("gsdv-spec/ps/pp01.project");
    let task = project.join("tt01.task-route.md");
    fs::create_dir_all(&project).unwrap();
    fs::write(workspace.join("gsdv-spec/rr01.root.md"), "# Workspace").unwrap();
    fs::write(project.join("root.md"), "# Project").unwrap();
    let body = "## [ ]parent Review\n### [ ]nested Check\n\n```md\n#### [ ]sample Example\n```\n";
    fs::write(&task, body).unwrap();
    let store = root.join("store.json");
    fs::write(
        &store,
        serde_json::json!({"workspaces":[{"path":workspace}]}).to_string(),
    )
    .unwrap();
    let previous = env::var_os("GSDV_STORE_PATH");
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }
    let mut loaded = load_initial_gui_data(AgentKind::Codex);
    let requirements = nmk_requirements(
        &load_workflow_tree(&workspace).unwrap(),
        &Default::default(),
    );
    // A step has no child steps: `###` headings in its body are text, not nodes.
    let step = requirements.iter().find(|n| n.label == "Review").unwrap();
    // The workspace N, then repo / project / task / step.
    assert_eq!(requirements.len(), 5);
    assert_eq!(requirements[0].id, crate::nmk_model::WORKSPACE_N);
    assert!(!step.has_children);
    assert!(
        requirements
            .iter()
            .all(|n| n.label != "Check" && n.label != "Example")
    );
    let state = &mut loaded.workspaces[0].nmk;
    // Development is only for a step; a task is refused.
    let task_node = requirements
        .iter()
        .find(|n| n.kind == crate::data::WorkflowAgentTargetKind::Task)
        .unwrap();
    assert_eq!(step.parent.as_ref(), Some(&task_node.id));
    assert!(
        state
            .submit_change(
                task_node,
                "n-i-review",
                NmkTaskKind::Development,
                "Implement",
                Some("review")
            )
            .is_err()
    );
    // One M per intent line: the first intent of a fresh workspace goes to the empty m1.
    let (change, created) = state
        .submit_change(
            step,
            "n-i-review",
            NmkTaskKind::Development,
            "Implement",
            Some("review"),
        )
        .unwrap();
    assert_eq!(created, None);
    // The change belongs to the intent's N and names its step.
    assert_eq!(state.changes[&change].source_n, "n-i-review");
    assert_eq!(state.changes[&change].target(), step.id);
    let manager = "m1";
    assert_eq!(state.changes[&change].manager, manager);
    assert_eq!(state.managers[manager], "review");
    let worker = state.create_worker(manager).unwrap();
    state.dispatch(manager, &change, &worker, None).unwrap();
    let decision = state.ask(manager, &change, "Choose a route").unwrap();
    assert!(
        state
            .answer(&task_node.id, &decision, "Wrong origin")
            .is_err()
    );
    state.answer("n-i-review", &decision, "Proceed").unwrap();
    state.set_session(&step.id, AgentKind::Codex, "codex-thread".to_owned());
    state.set_session(&step.id, AgentKind::Claude, "claude-session".to_owned());
    state.set_provider(&step.id, AgentKind::Claude);
    state.mode = crate::nmk_model::WorkspaceMode::Nmk;
    save_workspace_store(
        &loaded.workspaces,
        0,
        false,
        false,
        &Default::default(),
        false,
    );
    let restored = load_initial_gui_data(AgentKind::Codex);
    let state = &restored.workspaces[0].nmk;
    assert_eq!(state.mode, crate::nmk_model::WorkspaceMode::Nmk);
    assert_eq!(state.decisions[&decision].source_n, "n-i-review");
    assert_eq!(state.decisions[&decision].manager, manager);
    assert_eq!(
        state.decisions[&decision].answer.as_deref(),
        Some("Proceed")
    );
    assert_eq!(
        state.session(&step.id, AgentKind::Codex),
        Some("codex-thread")
    );
    assert_eq!(
        state.session(&step.id, AgentKind::Claude),
        Some("claude-session")
    );
    assert_eq!(
        state.provider(&step.id, AgentKind::Codex),
        AgentKind::Claude
    );
    // Closing the last workspace must persist the newer dirty snapshot even though the rail is empty.
    let mut latest = state.clone();
    latest.set_session(&step.id, AgentKind::Claude, "final-before-close".into());
    let closed = BTreeMap::from([(workspace.clone(), std::sync::Arc::new(latest))]);
    save_workspace_store_and_defaults(&[], 0, false, false, &BTreeMap::new(), false, &closed, None)
        .unwrap();
    assert!(
        load_initial_gui_data(AgentKind::Codex)
            .workspaces
            .is_empty()
    );
    let reopened = new_workspace(workspace.clone(), AgentKind::Codex);
    assert_eq!(
        reopened.nmk.session(&step.id, AgentKind::Claude),
        Some("final-before-close")
    );
    let other_workspace = new_workspace(root.clone(), AgentKind::Codex);
    assert!(!other_workspace.nmk.mode.is_nmk());
    save_workspace_store(&[reopened], 0, false, false, &BTreeMap::new(), false);
    assert!(load_store().closed_nmk.is_empty());
    fs::write(&task, body.replace("Review", "Renamed")).unwrap();
    let renamed = nmk_requirements(
        &load_workflow_tree(&workspace).unwrap(),
        &Default::default(),
    );
    assert_eq!(
        renamed.iter().find(|n| n.label == "Renamed").unwrap().id,
        step.id
    );
    unsafe {
        if let Some(previous) = previous {
            env::set_var("GSDV_STORE_PATH", previous);
        } else {
            env::remove_var("GSDV_STORE_PATH");
        }
    }
    fs::remove_dir_all(root).unwrap();
}

/// 验证 workspace sidecar 目录名与改用固定 SipHash 前（std `DefaultHasher`）逐位一致。
///
/// 这些值由旧实现算出；变了就会找不到已有的 `~/.gsdv/workspaces/<h>`。
#[test]
fn stable_path_hash_keeps_existing_directory_names() {
    for (path, name) in [
        ("/nonexistent/gsdv/ws", "e242cc1f8d488805"),
        ("/", "cf1d3eb93fcb5a7a"),
        ("/nonexistent/gsdv pin/with space", "f622b987885e397f"),
        ("/nonexistent/gsdv-pin/中文", "3f1cd84b2bf7a6bc"),
    ] {
        assert_eq!(stable_path_hash(Path::new(path)), name, "{path}");
    }
    assert_eq!(
        new_agent_id(Path::new("/nonexistent/gsdv/ws")),
        "gsdv-e242cc1f8d488805"
    );
}

/// 没迁移过的旧 store（旧字段都是空值）照常载入，得到与当年迁移相同的默认值，而不是解析失败、
/// 被当成损坏的 store 备份重置：format 1 的空 models、`codex_nm` / `codex_k` / `claude` 分组的
/// nmk_defaults、v1 形状的空台账、`terminal` 中心视图、`spotlight_agent_ids`、带 `columns: []`
/// 的 subagent 侧车。
#[test]
fn unmigrated_old_store_loads_to_defaults() {
    let _guard = ENV_LOCK.lock().unwrap();
    let root = test_root("unmigrated_old_store");
    let workspace = root.join("ws");
    fs::create_dir_all(workspace.join("docs")).unwrap();
    fs::write(workspace.join("docs").join("plan.md"), "# Plan\n").unwrap();
    let store = root.join("store.json");
    let group = serde_json::json!({"model": "", "effort": ""});
    let models = serde_json::json!({
        "format_version": 1, "model_provider": "",
        "agent_n": null, "agent_m": null, "agent_k": null,
        "codex_n": "", "codex_m": "", "codex_k": "",
        "claude_n": "", "claude_m": "", "claude_k": "",
        "codex_n_effort": null, "codex_m_effort": null, "codex_k_effort": null,
        "claude_n_effort": null, "claude_m_effort": null, "claude_k_effort": null,
        "claude_effort": null,
        "codex_n_provider": "", "codex_m_provider": "", "codex_k_provider": ""
    });
    let ledger = serde_json::json!({
        "enabled": true, "models": models, "managers": {"m1": "M1"},
        "workers": {}, "changes": {}, "decisions": {}, "providers": {}, "sessions": {},
        "ws_created": [], "multi_repo": false, "git_native": false,
        "steps_own_changes": false, "legacy_trunks": {}, "trunk": null, "integration": null,
        "land_queue": []
    });
    let json = serde_json::json!({
        "nmk_defaults": {"agent": null, "provider": "", "codex_nm": group, "codex_k": group, "claude": group},
        "active": 0,
        "spotlight_agent_ids": [],
        "workspaces": [{
            "path": workspace, "nmk": ledger,
            "center_mode": "terminal", "selected_file": "docs/missing.md"
        }]
    });
    fs::write(&store, json.to_string()).unwrap();
    unsafe {
        env::set_var("GSDV_STORE_PATH", &store);
    }
    let sidecar = workspace_subagents_path(&workspace).unwrap();
    fs::create_dir_all(sidecar.parent().unwrap()).unwrap();
    let file = serde_json::json!({"subagents": [], "columns": [], "rows": [], "focus": null});
    fs::write(&sidecar, file.to_string()).unwrap();

    let data = load_initial_gui_data(AgentKind::Codex);
    let defaults = load_nmk_defaults();

    assert_eq!(defaults, crate::nmk_model::NmkDefaults::default());
    assert_eq!(data.workspaces.len(), 1);
    let loaded = &data.workspaces[0];
    assert_eq!(loaded.center_mode, CenterMode::Agent);
    assert_eq!(loaded.previous_center_mode, CenterMode::Agent);
    assert_eq!(
        loaded.selected_file.as_deref(),
        Some(Path::new("docs/plan.md"))
    );
    assert!(data.spotlight_agents.is_empty());
    let nmk = &loaded.nmk;
    assert!(nmk.mode.is_nmk());
    assert_eq!(nmk.models, crate::nmk_model::NmkWorkspaceModels::default());
    assert_eq!(nmk.managers.keys().collect::<Vec<_>>(), ["m1"]);
    assert!(nmk.changes.is_empty() && nmk.lanes.is_empty() && nmk.handoffs.is_empty());
    // An empty sidecar layout is the default one: Main alone in one column.
    assert_eq!(loaded.agent_rows.len(), 1);
    assert_eq!(loaded.agent_rows[0].columns.len(), 1);
    assert_eq!(
        loaded.agent_rows[0].columns[0].tabs,
        [AgentColumnSlot::Main]
    );
    unsafe {
        env::remove_var("GSDV_STORE_PATH");
    }
    let _ = fs::remove_dir_all(root);
}
