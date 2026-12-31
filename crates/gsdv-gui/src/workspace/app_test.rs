use super::*;
use crate::workspace::app::app_dialogs::recent_helix_target_label;
use crate::workspace::app::app_input::read_base_route_command_for_input;
use crate::workspace::data::{
    OutlineRootKind, SubagentViewData, WorkflowAgentTarget, WorkflowAgentTargetKind,
};
use gsdv_core::hook;
use gsdv_core::workflow::WorkflowAgentBinding;
use gsdv_core::workspace::controller::commands::normalize_helix_current_hook_data;
use gsdv_core::workspace::extra_tools::{ExtraToolType, parse_extra_tool_metadata};
use gsdv_core::workspace::model::files::helix_spec_needs_spawn;
use std::{env, thread};

/// Builds the default single main-agent row that loaded workspaces start with.
fn test_agent_rows() -> Vec<crate::workspace::data::AgentRowViewData> {
    use crate::workspace::data::{AgentColumnSlot, AgentColumnViewData, AgentRowViewData};
    vec![AgentRowViewData {
        columns: vec![AgentColumnViewData {
            id: "main".to_string(),
            tabs: vec![AgentColumnSlot::Main],
            active_slot: AgentColumnSlot::Main,
            width_weight: 1.0,
            collapsed: false,
        }],
        height_weight: 1.0,
        collapsed: false,
    }]
}

fn test_workspace() -> WorkspaceViewData {
    WorkspaceViewData {
        nmk_settings: Default::default(),
        nmk_ledger: gsdv_core::nmk_ledger::LedgerFile::load(Path::new("/nonexistent/gsdv-test")),
        outline_panel_collapsed: false,
        focused: false,
        helix_work_dir: None,
        agent_rows: test_agent_rows(),
        agent_focus: Some(crate::workspace::data::AgentFocusViewData {
            row_index: 0,
            column_index: 0,
        }),
        name: "demo".to_string(),
        path: PathBuf::from("/tmp/demo"),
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
    }
}

fn key_input(key: egui::Key, modifiers: egui::Modifiers) -> egui::InputState {
    let mut input = egui::InputState::default();
    input.modifiers = modifiers;
    input.events.push(egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    });
    input
}

/// Returns a per-test temporary directory path.
fn app_test_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("gsdv_app_test_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

/// 构造 logical/physical key 不一致的快捷键输入。
fn physical_key_input(
    logical_key: egui::Key,
    physical_key: egui::Key,
    modifiers: egui::Modifiers,
) -> egui::InputState {
    let mut input = egui::InputState::default();
    input.modifiers = modifiers;
    input.events.push(egui::Event::Key {
        key: logical_key,
        physical_key: Some(physical_key),
        pressed: true,
        repeat: false,
        modifiers,
    });
    input
}

#[test]
fn normalize_rename_name_preserves_markdown_extension() {
    assert_eq!(
        normalize_rename_name(Path::new("release-plan.md"), "notes"),
        "notes.md"
    );
    assert_eq!(
        normalize_rename_name(Path::new("release-plan.md"), "notes.md"),
        "notes.md"
    );
    assert_eq!(
        normalize_rename_name(Path::new("release-plan.md"), "   "),
        "release-plan.md"
    );
}

/// Verifies Markdown outline extraction keeps real ATX headings only.
#[test]
fn markdown_outline_entries_skip_code_fences_and_plain_hashes() {
    let entries = markdown_outline_entries(
        "# Title\n\
         text\n\
         ### Deep title ###\n\
         ```\n\
         # Not a heading\n\
         ```\n\
         ####### Too deep\n\
         #NoSpace\n",
    );

    assert_eq!(
        entries,
        vec![
            MarkdownOutlineEntry {
                level: 1,
                line: 0,
                title: "Title".to_string(),
            },
            MarkdownOutlineEntry {
                level: 3,
                line: 2,
                title: "Deep title".to_string(),
            },
        ]
    );
}

/// Verifies outline scroll targets move downward with source lines.
#[test]
fn markdown_outline_scroll_y_uses_source_line() {
    assert_eq!(markdown_outline_scroll_y(0, None), 0.0);
    assert_eq!(markdown_outline_scroll_y(2, None), 0.0);
    assert!(markdown_outline_scroll_y(12, None) > markdown_outline_scroll_y(2, None));
    assert_eq!(markdown_outline_scroll_y(40, Some(&72.0)), 24.0);
    assert_eq!(markdown_scroll_max_y(900.0, 240.0), 660.0);
    assert_eq!(markdown_scroll_max_y(120.0, 240.0), 0.0);
}

/// Verifies the active outline entry follows the heading closest to the viewport.
#[test]
fn markdown_outline_active_index_uses_nearest_heading_to_scroll() {
    let entries = markdown_outline_entries("# One\nbody\n## Two\nbody\n## Three\n");

    assert_eq!(markdown_outline_active_index(&entries, None, 0.0), Some(0));
    assert_eq!(markdown_outline_active_index(&entries, None, 23.0), Some(0));
    assert_eq!(markdown_outline_active_index(&entries, None, 25.0), Some(1));
    assert_eq!(markdown_outline_active_index(&entries, None, 47.0), Some(1));
    assert_eq!(markdown_outline_active_index(&entries, None, 73.0), Some(2));
    assert_eq!(
        markdown_outline_active_index(&entries, None, 120.0),
        Some(2)
    );
    assert_eq!(
        markdown_outline_active_index(&entries, Some(&[0.0, 300.0, 360.0]), 280.0),
        Some(1)
    );
}

#[test]
fn app_icon_data_loads_embedded_png() {
    let icon = app_icon_data();

    assert_eq!(icon.width, 1024);
    assert_eq!(icon.height, 1024);
    assert_eq!(icon.rgba.len(), 1024 * 1024 * 4);
}

#[test]
fn about_metadata_strings_are_populated() {
    assert_eq!(APP_NAME, "gsdv");
    assert!(!APP_VERSION.is_empty());
    assert!(APP_DESCRIPTION.contains("egui"));
    assert!(APP_DESCRIPTION.contains("workspace"));
    assert!(APP_COPYRIGHT.contains("gsdv"));
}

/// Verifies terminal surfaces inherit the global default font size.
#[test]
fn terminal_font_size_for_kind_resolves_default_fonts() {
    let default_fonts = data::FontSurfaceSettings {
        family: data::FontFamilySetting::System,
        size: 17.0,
        system_name: Some("Primary".to_string()),
        system_path: Some("/tmp/primary.ttf".to_string()),
        ..data::FontSurfaceSettings::default()
    };
    let settings = FontSettings {
        default_fonts: default_fonts.clone(),
        agent: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            ..data::FontSurfaceSettings::default()
        },
        terminal: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            ..data::FontSurfaceSettings::default()
        },
        editor: data::FontSurfaceSettings::default(),
    };

    assert_eq!(
        terminal_font_size_for_kind(&settings, TerminalSurfaceKind::Agent),
        default_fonts.size
    );
    assert_eq!(
        terminal_font_size_for_kind(&settings, TerminalSurfaceKind::Workspace),
        default_fonts.size
    );
    assert_eq!(
        terminal_font_size_for_kind(&settings, TerminalSurfaceKind::Helix),
        default_fonts.size
    );
}

/// 验证 Markdown editor 继承默认字体链时仍使用自己的字号。
#[test]
fn effective_editor_font_id_resolves_default_fonts() {
    let settings = FontSettings {
        default_fonts: data::FontSurfaceSettings {
            family: data::FontFamilySetting::System,
            size: 18.0,
            system_name: Some("Primary".to_string()),
            system_path: Some("/tmp/primary.ttf".to_string()),
            ..data::FontSurfaceSettings::default()
        },
        editor: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            size: 15.0,
            ..data::FontSurfaceSettings::default()
        },
        agent: data::FontSurfaceSettings::default(),
        terminal: data::FontSurfaceSettings::default(),
    };

    let font = effective_editor_font_id(&settings);

    assert_eq!(font.size, 15.0);
    assert_eq!(font.family, theme::editor_system_font_family());
}

/// 验证 surface 会继承全局 fallback 字体。
#[test]
fn effective_font_surface_settings_inherits_default_fallback() {
    let settings = FontSettings {
        default_fonts: data::FontSurfaceSettings {
            family: data::FontFamilySetting::System,
            size: 17.0,
            system_name: Some("Primary".to_string()),
            system_path: Some("/tmp/primary.ttf".to_string()),
            fallback_system_name: Some("Fallback".to_string()),
            fallback_system_path: Some("/tmp/fallback.ttf".to_string()),
            fallback_picked: false,
        },
        agent: data::FontSurfaceSettings {
            family: data::FontFamilySetting::System,
            size: 15.0,
            system_name: Some("Agent".to_string()),
            system_path: Some("/tmp/agent.ttf".to_string()),
            ..data::FontSurfaceSettings::default()
        },
        terminal: data::FontSurfaceSettings::default(),
        editor: data::FontSurfaceSettings::default(),
    };

    let resolved = effective_font_surface_settings(&settings, &settings.agent);

    assert_eq!(resolved.system_path.as_deref(), Some("/tmp/agent.ttf"));
    assert_eq!(
        resolved.fallback_system_path.as_deref(),
        Some("/tmp/fallback.ttf")
    );
}

/// Verifies first-run font settings select primary and CJK fallback defaults.
#[test]
fn initial_font_settings_selects_primary_and_cjk_fallback() {
    let fonts = vec![
        SystemFontEntry {
            name: "NotoSansCJK VF".to_string(),
            path: PathBuf::from("/usr/share/fonts/NotoSansCJK-VF.ttc"),
            size_bytes: 120_000_000,
            search_key: "notosanscjk vf".to_string(),
        },
        SystemFontEntry {
            name: "FiraCode Regular".to_string(),
            path: PathBuf::from("/usr/share/fonts/FiraCode-Regular.ttf"),
            size_bytes: 2_000_000,
            search_key: "firacode regular".to_string(),
        },
    ];

    let settings = initial_font_settings(&fonts);

    assert_eq!(
        settings.default_fonts.family,
        data::FontFamilySetting::System
    );
    assert_eq!(
        settings.default_fonts.system_path.as_deref(),
        Some("/usr/share/fonts/FiraCode-Regular.ttf")
    );
    assert_eq!(
        settings.default_fonts.fallback_system_path.as_deref(),
        Some("/usr/share/fonts/NotoSansCJK-VF.ttc")
    );
    assert_eq!(settings.agent.family, data::FontFamilySetting::Default);
    assert_eq!(settings.terminal.family, data::FontFamilySetting::Default);
    assert_eq!(settings.editor.family, data::FontFamilySetting::Default);
}

/// 验证 CJK fallback 沿用旧 fallback 的集合字体优先级。
#[test]
fn preferred_fallback_font_matches_old_fallback_priority() {
    let fonts = vec![
        SystemFontEntry {
            name: "NotoSansCJK VF".to_string(),
            path: PathBuf::from("/usr/share/fonts/NotoSansCJK-VF.ttc"),
            size_bytes: 120_000_000,
            search_key: "notosanscjk vf".to_string(),
        },
        SystemFontEntry {
            name: "NotoSansSC Regular".to_string(),
            path: PathBuf::from("/usr/share/fonts/NotoSansSC-Regular.otf"),
            size_bytes: 12_000_000,
            search_key: "notosanssc regular".to_string(),
        },
        SystemFontEntry {
            name: "FiraCode Regular".to_string(),
            path: PathBuf::from("/usr/share/fonts/FiraCode-Regular.ttf"),
            size_bytes: 2_000_000,
            search_key: "firacode regular".to_string(),
        },
    ];

    let selected = preferred_fallback_font(&fonts).unwrap();

    assert_eq!(selected.name, "NotoSansCJK VF");
}

/// 验证旧 fallback 逻辑不会在同关键字里按文件大小重排。
#[test]
fn preferred_fallback_font_keeps_first_match_for_same_keyword() {
    let fonts = vec![
        SystemFontEntry {
            name: "NotoSansCJK Large".to_string(),
            path: PathBuf::from("/usr/share/fonts/NotoSansCJK-Large.ttc"),
            size_bytes: 120_000_000,
            search_key: "notosanscjk large".to_string(),
        },
        SystemFontEntry {
            name: "NotoSansCJK Small".to_string(),
            path: PathBuf::from("/usr/share/fonts/NotoSansCJK-Small.ttc"),
            size_bytes: 12_000_000,
            search_key: "notosanscjk small".to_string(),
        },
    ];

    let selected = preferred_fallback_font(&fonts).unwrap();

    assert_eq!(selected.name, "NotoSansCJK Large");
}

/// macOS 上选冬青黑体，不选无关的 Noto，也不选以前选的 Arial Unicode。
#[test]
fn preferred_fallback_font_includes_macos_history_names() {
    let fonts = vec![
        SystemFontEntry {
            name: "NotoSansSiddham Regular".to_string(),
            path: PathBuf::from("/System/Library/Fonts/Supplemental/NotoSansSiddham-Regular.otf"),
            size_bytes: 2_000_000,
            search_key: "notosanssiddham regular".to_string(),
        },
        SystemFontEntry {
            name: "Hiragino Sans GB".to_string(),
            path: PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"),
            size_bytes: 20_000_000,
            search_key: "hiragino sans gb".to_string(),
        },
        SystemFontEntry {
            name: "Arial Unicode".to_string(),
            path: PathBuf::from("/System/Library/Fonts/Supplemental/Arial Unicode.ttf"),
            size_bytes: 23_000_000,
            search_key: "arial unicode".to_string(),
        },
    ];

    let selected = preferred_fallback_font(&fonts).unwrap();

    assert_eq!(selected.name, "Hiragino Sans GB");
}

/// 验证 normalize 不覆盖已经明确选择的 system 字体。
#[test]
fn normalize_font_settings_preserves_selected_system_font() {
    let fonts = vec![SystemFontEntry {
        name: "NotoSansSC Regular".to_string(),
        path: PathBuf::from("/usr/share/fonts/NotoSansSC-Regular.otf"),
        size_bytes: 12_000_000,
        search_key: "notosanssc regular".to_string(),
    }];
    let mut settings = FontSettings {
        default_fonts: data::FontSurfaceSettings {
            family: data::FontFamilySetting::System,
            system_name: Some("NotoSansSC Regular".to_string()),
            system_path: Some("/usr/share/fonts/NotoSansSC-Regular.otf".to_string()),
            ..data::FontSurfaceSettings::default()
        },
        agent: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            ..data::FontSurfaceSettings::default()
        },
        terminal: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            ..data::FontSurfaceSettings::default()
        },
        editor: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            ..data::FontSurfaceSettings::default()
        },
    };

    assert!(normalize_font_settings(&mut settings, &fonts));

    assert_eq!(
        settings.default_fonts.system_path.as_deref(),
        Some("/usr/share/fonts/NotoSansSC-Regular.otf")
    );
    assert_eq!(
        settings.default_fonts.fallback_system_path.as_deref(),
        Some("/usr/share/fonts/NotoSansSC-Regular.otf")
    );
}

/// 验证已有 store 缺 fallback 时会自动补上 CJK fallback。
#[test]
fn normalize_font_settings_adds_missing_default_fallback() {
    let fonts = vec![SystemFontEntry {
        name: "Arial Unicode".to_string(),
        path: PathBuf::from("/System/Library/Fonts/Supplemental/Arial Unicode.ttf"),
        size_bytes: 23_000_000,
        search_key: "arial unicode".to_string(),
    }];
    let mut settings = FontSettings {
        default_fonts: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Monospace,
            ..data::FontSurfaceSettings::default()
        },
        agent: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            ..data::FontSurfaceSettings::default()
        },
        terminal: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            ..data::FontSurfaceSettings::default()
        },
        editor: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            ..data::FontSurfaceSettings::default()
        },
    };

    assert!(normalize_font_settings(&mut settings, &fonts));

    assert_eq!(
        settings.default_fonts.fallback_system_path.as_deref(),
        Some("/System/Library/Fonts/Supplemental/Arial Unicode.ttf")
    );
}

/// gsdv 自己选的旧 fallback 换成现在选的；用户在设置里挑的不动。
#[test]
fn normalize_font_settings_improves_only_its_own_fallback() {
    let font = |name: &str, file: &str| SystemFontEntry {
        name: name.to_string(),
        path: PathBuf::from(format!("/usr/share/fonts/{file}")),
        size_bytes: 1,
        search_key: name.to_lowercase(),
    };
    let fonts = vec![
        font("DroidSansFallbackFull", "DroidSansFallbackFull.ttf"),
        font("NotoSansCJK Black", "NotoSansCJK-Black.ttc"),
        font("NotoSansCJK Regular", "NotoSansCJK-Regular.ttc"),
    ];
    let after = |picked: bool, file: &str| {
        let mut settings = initial_font_settings(&fonts);
        settings.default_fonts.fallback_system_path = Some(format!("/usr/share/fonts/{file}"));
        settings.default_fonts.fallback_picked = picked;
        normalize_font_settings(&mut settings, &fonts);
        settings.default_fonts.fallback_system_path.unwrap()
    };
    let (droid, noto) = ("DroidSansFallbackFull.ttf", "NotoSansCJK-Regular.ttc");
    assert!(after(false, droid).ends_with(noto));
    assert!(after(true, droid).ends_with(droid));
    // Not what gsdv ever chose: the user's, from before it was written down who picked it.
    assert!(after(false, "NotoSansCJK-Black.ttc").ends_with("NotoSansCJK-Black.ttc"));
}

/// 验证跨平台旧 fallback 路径不可用时会换成当前系统字体。
#[test]
fn normalize_font_settings_replaces_unavailable_default_fallback() {
    let fonts = vec![SystemFontEntry {
        name: "msyh".to_string(),
        path: PathBuf::from("C:/Windows/Fonts/msyh.ttc"),
        size_bytes: 18_000_000,
        search_key: "msyh".to_string(),
    }];
    let mut settings = FontSettings {
        default_fonts: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Monospace,
            fallback_system_name: Some("PingFang".to_string()),
            fallback_system_path: Some("/System/Library/Fonts/PingFang.ttc".to_string()),
            ..data::FontSurfaceSettings::default()
        },
        agent: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            ..data::FontSurfaceSettings::default()
        },
        terminal: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            ..data::FontSurfaceSettings::default()
        },
        editor: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            ..data::FontSurfaceSettings::default()
        },
    };

    assert!(normalize_font_settings(&mut settings, &fonts));

    assert_eq!(
        settings.default_fonts.fallback_system_name.as_deref(),
        Some("msyh")
    );
    assert_eq!(
        settings.default_fonts.fallback_system_path.as_deref(),
        Some("C:/Windows/Fonts/msyh.ttc")
    );
}

/// 验证 default surface 会清理不该保留的字体路径。
#[test]
fn normalize_font_settings_clears_stale_default_surface_paths() {
    let fonts = Vec::new();
    let mut settings = FontSettings {
        default_fonts: data::FontSurfaceSettings::default(),
        agent: data::FontSurfaceSettings {
            family: data::FontFamilySetting::Default,
            system_name: Some("Old".to_string()),
            system_path: Some("/tmp/old.ttf".to_string()),
            fallback_system_name: Some("Fallback".to_string()),
            fallback_system_path: Some("/tmp/fallback.ttf".to_string()),
            ..data::FontSurfaceSettings::default()
        },
        terminal: data::FontSurfaceSettings::default(),
        editor: data::FontSurfaceSettings::default(),
    };

    assert!(normalize_font_settings(&mut settings, &fonts));

    assert_eq!(settings.agent.system_path, None);
    assert_eq!(settings.agent.fallback_system_path, None);
}

#[cfg(target_os = "macos")]
#[test]
fn macos_about_metadata_can_be_configured() {
    configure_platform_about_metadata();
}

#[test]
fn normalize_rename_name_does_not_force_extension_for_directories() {
    assert_eq!(
        normalize_rename_name(Path::new("docs"), "archive"),
        "archive"
    );
}

#[test]
fn opening_document_preserves_preview_mode_only() {
    assert_eq!(document_open_mode(CenterMode::Preview), CenterMode::Preview);
    assert_eq!(document_open_mode(CenterMode::Editor), CenterMode::Editor);
    assert_eq!(document_open_mode(CenterMode::Agent), CenterMode::Editor);
    assert_eq!(document_open_mode(CenterMode::Terminal), CenterMode::Editor);
}

#[test]
fn agent_markdown_toggle_preserves_last_markdown_mode() {
    assert_eq!(
        agent_markdown_toggle_modes(CenterMode::Preview, CenterMode::Agent),
        (CenterMode::Agent, CenterMode::Preview)
    );
    assert_eq!(
        agent_markdown_toggle_modes(CenterMode::Agent, CenterMode::Preview),
        (CenterMode::Preview, CenterMode::Preview)
    );
    assert_eq!(
        agent_markdown_toggle_modes(CenterMode::Agent, CenterMode::Agent),
        (CenterMode::Editor, CenterMode::Agent)
    );
}

/// 验证工作预警哈基米复用休息模式的弹跳移动。
#[test]
fn pomodoro_warning_cat_uses_rest_bounce_motion() {
    let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(800.0, 600.0));
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    let start = Instant::now();
    app.pomodoro_anim.cat_pos = egui::pos2(200.0, 160.0);
    app.pomodoro_anim.cat_velocity = Vec2::new(100.0, 50.0);
    app.pomodoro_anim.last_animation_at = start;

    app.animate_pomodoro_cat(screen, start + Duration::from_millis(50));

    assert!(app.pomodoro_anim.cat_pos.x > 200.0);
    assert!(app.pomodoro_anim.cat_pos.y > 160.0);
}

/// 验证哈基米预警阈值按剩余百分比换算。
#[test]
fn pomodoro_warning_progress_uses_remaining_percent() {
    let mut settings = RuntimeSettings {
        pomodoro_warning_remaining_percent: 20,
        ..RuntimeSettings::default()
    };

    assert_eq!(pomodoro_warning_progress(&settings), 0.8);

    settings.pomodoro_warning_remaining_percent = 35;
    assert_eq!(pomodoro_warning_progress(&settings), 0.65);
}

/// 验证工作末段提示文字围绕哈基米旋转。
#[test]
fn pomodoro_peek_orbit_text_positions_spin_around_cat() {
    let cat_rect = Rect::from_min_size(egui::pos2(100.0, 100.0), POMODORO_CAT_SIZE);

    let first = pomodoro_peek_orbit_text_positions(cat_rect, Duration::from_millis(100));
    let second = pomodoro_peek_orbit_text_positions(cat_rect, Duration::from_millis(900));

    assert_eq!(first.len(), POMODORO_PEEK_ORBIT_TEXT.chars().count());
    assert_eq!(second.len(), POMODORO_PEEK_ORBIT_TEXT.chars().count());
    assert_ne!(first, second);
}

/// 验证工作自动到点后直接开始休息。
#[test]
fn pomodoro_work_timeout_starts_rest_directly() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    // New stores start with the pomodoro off; these tests drive an enabled timer.
    app.ctl.runtime_settings.pomodoro_enabled = true;
    app.ctl.pomodoro.phase_started_at =
        Instant::now() - pomodoro_work_duration(&app.ctl.runtime_settings) - Duration::from_secs(1);

    app.ctl.process_pomodoro_state();

    assert_eq!(app.ctl.pomodoro.phase, PomodoroPhase::Resting);
}

/// 验证休息前冷静期结束后才重置并开始休息。
#[test]
fn pomodoro_quiet_wait_starts_rest_after_ten_silent_seconds() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    // New stores start with the pomodoro off; these tests drive an enabled timer.
    app.ctl.runtime_settings.pomodoro_enabled = true;
    app.ctl
        .pomodoro
        .wait_for_rest_quiet(Instant::now() - POMODORO_REST_QUIET_DURATION);

    app.ctl.process_pomodoro_state();

    assert_eq!(app.ctl.pomodoro.phase, PomodoroPhase::Resting);
    assert!(app.ctl.pomodoro.phase_started_at.elapsed() < Duration::from_secs(1));
}

/// 验证休息期间任意输入会回到等待安静。
#[test]
fn pomodoro_resting_input_returns_to_quiet_wait() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    // New stores start with the pomodoro off; these tests drive an enabled timer.
    app.ctl.runtime_settings.pomodoro_enabled = true;
    app.ctl
        .pomodoro
        .start_resting(Instant::now() - Duration::from_secs(30));
    let ctx = egui::Context::default();
    ctx.input_mut(|input| {
        input
            .events
            .push(egui::Event::PointerMoved(egui::pos2(1.0, 1.0)));
    });

    let mut request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    request.terminal_surface_owns_input = false;
    let events = process_input_runtime_request(request);
    assert!(events.iter().any(|event| matches!(
        event,
        AppEvent::Workspace(WorkspaceEvent::PomodoroInputDetected)
    )));
    for event in events {
        app.handle_app_event(&ctx, event);
    }

    assert_eq!(app.ctl.pomodoro.phase, PomodoroPhase::WaitingForRestQuiet);
    assert!(app.ctl.pomodoro.phase_started_at.elapsed() < Duration::from_secs(1));
}

/// 验证 Cmd+B 只在 Agent 主界面打开外置工具。
#[test]
fn extra_tools_shortcut_only_opens_from_agent_workspace() {
    let mut workspace = test_workspace();
    workspace.center_mode = CenterMode::Agent;
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });
    let ctx = egui::Context::default();
    ctx.input_mut(|input| {
        *input = key_input(egui::Key::B, egui::Modifiers::COMMAND);
    });

    let mut request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    request.terminal_surface_owns_input = false;
    let events = process_input_runtime_request(request);
    assert!(
        events.iter().any(|event| {
            matches!(event, AppEvent::InputUiCommand(UiCommand::ToggleExtraTools))
        })
    );

    app.ctl.set_workspace_mode(0, CenterMode::Editor);
    let mut request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    request.terminal_surface_owns_input = false;
    let events = process_input_runtime_request(request);
    assert!(
        !events.iter().any(|event| {
            matches!(event, AppEvent::InputUiCommand(UiCommand::ToggleExtraTools))
        })
    );

    app.ctl.set_workspace_mode(0, CenterMode::Agent);
    app.ctl
        .set_layer(LayerKind::Terminal, Some(AppLayer::Terminal));
    let mut request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    request.terminal_surface_owns_input = false;
    let events = process_input_runtime_request(request);
    assert!(
        !events.iter().any(|event| {
            matches!(event, AppEvent::InputUiCommand(UiCommand::ToggleExtraTools))
        })
    );
}

/// 验证 Extra Tools 抽屉保留 T/W 两个抽屉级快捷键。
#[test]
fn extra_tools_drawer_keeps_terminal_and_agent_shortcuts() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    app.ctl
        .set_layer(LayerKind::ExtraTools, Some(AppLayer::ExtraTools));
    let ctx = egui::Context::default();

    ctx.input_mut(|input| {
        *input = key_input(egui::Key::T, egui::Modifiers::COMMAND);
    });
    let request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    let events = process_input_runtime_request(request);
    assert!(events.iter().any(|event| {
        matches!(
            event,
            AppEvent::InputUiCommand(UiCommand::ToggleWorkspaceTerminal)
        )
    }));

    ctx.input_mut(|input| {
        *input = key_input(egui::Key::W, egui::Modifiers::COMMAND);
    });
    let request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    let events = process_input_runtime_request(request);
    assert!(events.iter().any(|event| {
        matches!(
            event,
            AppEvent::InputUiCommand(UiCommand::AgentMarkdownShortcut)
        )
    }));
}

/// 验证外置工具 metadata 协议字段可按文本解析。
#[test]
fn extra_tool_metadata_parses_protocol_text() {
    let metadata = parse_extra_tool_metadata(
        "type: card\n\
         action.1.key: stop\n\
         input_need: true\n\
         input_value: seed\n\
         input_rows: 3\n\
         refresh: 2.5\n\
         action.0.key: start\n",
    )
    .unwrap();

    assert_eq!(metadata.tool_type, ExtraToolType::Card);
    assert_eq!(
        metadata.actions,
        vec!["start".to_string(), "stop".to_string()]
    );
    assert!(metadata.input_need);
    assert_eq!(metadata.input_value, "seed");
    assert_eq!(metadata.input_rows, 3);
    assert_eq!(metadata.refresh, 2.5);
}

/// 验证 switch 类型的 metadata 可解析。
#[test]
fn extra_tool_metadata_parses_switch_type() {
    let metadata = parse_extra_tool_metadata(
        "type: switch\n\
         input_need: false\n\
         refresh: 10\n",
    )
    .unwrap();

    assert_eq!(metadata.tool_type, ExtraToolType::Switch);
    assert_eq!(metadata.actions, Vec::<String>::new());
    assert!(!metadata.input_need);
    assert_eq!(metadata.refresh, 10.0);
}

/// 验证冷静期不会打断哈基米的弹跳移动。
#[test]
fn pomodoro_quiet_wait_keeps_cat_moving() {
    let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(800.0, 600.0));
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    let start = Instant::now();
    app.ctl.pomodoro.start_resting(start);
    app.pomodoro_anim.sync(&app.ctl.pomodoro);
    app.pomodoro_anim.cat_pos = egui::pos2(200.0, 160.0);
    app.pomodoro_anim.cat_velocity = Vec2::new(100.0, 50.0);
    app.pomodoro_anim.last_animation_at = start;
    app.ctl
        .pomodoro
        .wait_for_rest_quiet(start + Duration::from_millis(10));
    app.pomodoro_anim.sync(&app.ctl.pomodoro);

    app.animate_pomodoro_cat(screen, start + Duration::from_millis(60));

    assert!(app.pomodoro_anim.cat_pos.x > 200.0);
    assert!(app.pomodoro_anim.cat_pos.y > 160.0);
}

/// 验证冷静期输入只重置倒计时，不重置问号动画。
#[test]
fn pomodoro_quiet_wait_input_keeps_question_animation_clock() {
    let mut state = PomodoroState::new(Instant::now());
    let mut anim = PomodoroAnim::new(&state);
    let start = Instant::now();
    state.start_resting(start);
    anim.sync(&state);
    state.wait_for_rest_quiet(start + Duration::from_millis(10));
    anim.sync(&state);
    let animation_started_at = anim.rest_quiet_animation_started_at;

    state.wait_for_rest_quiet(start + Duration::from_millis(600));
    anim.sync(&state);

    assert_eq!(state.phase, PomodoroPhase::WaitingForRestQuiet);
    assert_eq!(state.phase_started_at, start + Duration::from_millis(600));
    assert_eq!(anim.rest_quiet_animation_started_at, animation_started_at);
}

/// 验证等待安静阶段直接显示 5 个旋转问号。
#[test]
fn pomodoro_rest_quiet_questions_are_five_and_spin() {
    let cat_rect = Rect::from_min_size(egui::pos2(100.0, 100.0), POMODORO_CAT_SIZE);

    let first = pomodoro_rest_quiet_question_positions(cat_rect, Duration::from_millis(100));
    let second = pomodoro_rest_quiet_question_positions(cat_rect, Duration::from_millis(900));

    assert_eq!(first.len(), POMODORO_REST_QUIET_QUESTION_COUNT);
    assert_eq!(second.len(), POMODORO_REST_QUIET_QUESTION_COUNT);
    assert_ne!(first, second);
}

/// 验证休息结束后输入会先进入 3 秒退场动画。
#[test]
fn pomodoro_ready_input_starts_return_animation_before_working() {
    let now = Instant::now();
    let mut state = PomodoroState::new(now);
    state.wait_for_work_input(now);

    state.start_returning_to_work(now + Duration::from_millis(10));

    assert_eq!(state.phase, PomodoroPhase::ReturningToWork);
}

/// 验证退场动画前段最多爬到 5 个问号。
#[test]
fn pomodoro_return_question_count_ramps_to_five() {
    assert_eq!(pomodoro_return_question_count(Duration::ZERO), 1);
    assert_eq!(
        pomodoro_return_question_count(Duration::from_millis(300)),
        2
    );
    assert_eq!(
        pomodoro_return_question_count(Duration::from_millis(600)),
        3
    );
    assert_eq!(
        pomodoro_return_question_count(Duration::from_millis(900)),
        4
    );
    assert_eq!(
        pomodoro_return_question_count(POMODORO_RETURN_QUESTION_RAMP),
        POMODORO_RETURN_QUESTION_COUNT
    );
    assert_eq!(
        pomodoro_return_question_count(POMODORO_RETURN_TO_WORK_DURATION),
        POMODORO_RETURN_QUESTION_COUNT
    );
}

/// 验证退场动画后段 5 个问号围成一圈并随时间旋转。
#[test]
fn pomodoro_return_question_positions_spin_after_ramp() {
    let cat_rect = Rect::from_min_size(egui::pos2(100.0, 100.0), POMODORO_CAT_SIZE);
    let first = pomodoro_return_question_positions(cat_rect, Duration::from_millis(1_300));
    let second = pomodoro_return_question_positions(cat_rect, Duration::from_millis(1_650));

    assert_eq!(first.len(), POMODORO_RETURN_QUESTION_COUNT);
    assert_eq!(second.len(), POMODORO_RETURN_QUESTION_COUNT);
    assert_ne!(first, second);
}

#[test]
fn notification_center_keeps_latest_two_thousand_lines() {
    let mut notifications = NotificationCenter::default();

    for index in 0..(NOTIFICATION_MAX_LINES + 3) {
        notifications.push_line(format!("line {index}"));
    }

    assert_eq!(notifications.lines.len(), NOTIFICATION_MAX_LINES);
    assert_eq!(notifications.lines.front().unwrap(), "line 3");
    assert_eq!(
        notifications.lines.back().unwrap(),
        &format!("line {}", NOTIFICATION_MAX_LINES + 2)
    );
    assert!(notifications.scroll_to_bottom);
}

#[test]
fn notification_toggle_opens_at_bottom() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    app.toggle_notifications();
    assert!(app.ctl.layer(LayerKind::Notifications).is_some());
    assert!(app.ctl.notifications.scroll_to_bottom);
    app.toggle_notifications();
    assert!(app.ctl.layer(LayerKind::Notifications).is_none());
}

#[test]
fn ui_command_reader_keeps_event_consumption_separate_from_routing() {
    let mut modifiers = egui::Modifiers::NONE;
    modifiers.alt = true;
    let input = key_input(egui::Key::T, modifiers);

    assert_eq!(
        read_ui_command(&input, false, false, false),
        Some(UiCommand::ToggleWorkspaceTerminal)
    );
}

#[test]
fn ui_command_reader_accepts_editor_preview_toggle_shortcut() {
    let mut modifiers = egui::Modifiers::NONE;
    modifiers.alt = true;
    let input = key_input(egui::Key::E, modifiers);

    assert_eq!(
        read_ui_command(&input, false, false, false),
        Some(UiCommand::ToggleMarkdownEditorPreview)
    );
}

#[test]
fn editor_preview_toggle_shortcut_uses_event_modifiers_before_text_routing() {
    let mut modifiers = egui::Modifiers::NONE;
    modifiers.alt = true;
    let mut input = egui::InputState::default();
    input.events.push(egui::Event::Key {
        key: egui::Key::E,
        physical_key: Some(egui::Key::E),
        pressed: true,
        repeat: false,
        modifiers,
    });
    input.events.push(egui::Event::Text("e".to_string()));

    assert_eq!(
        read_ui_command(&input, false, false, false),
        Some(UiCommand::ToggleMarkdownEditorPreview)
    );
}

#[test]
fn ui_command_reader_does_not_consume_escape_without_closeable_layer() {
    let input = key_input(egui::Key::Escape, egui::Modifiers::NONE);

    assert_eq!(read_ui_command(&input, false, false, false), None);
    assert_eq!(
        read_ui_command(&input, true, false, false),
        Some(UiCommand::CloseTopLayer)
    );
}

#[test]
fn helix_shortcut_uses_key_chord_not_text_cut_event() {
    let mut modifiers = egui::Modifiers::NONE;
    modifiers.command = true;
    let input = key_input(egui::Key::X, modifiers);

    assert_eq!(
        read_ui_command(&input, false, true, false),
        Some(UiCommand::ToggleHelix)
    );

    let mut cut_input = egui::InputState::default();
    cut_input.events.push(egui::Event::Cut);
    assert_eq!(read_ui_command(&cut_input, false, true, false), None);

    let mut cut_key_input = key_input(egui::Key::X, modifiers);
    cut_key_input.events.insert(0, egui::Event::Cut);
    assert_eq!(
        read_ui_command(&cut_key_input, false, true, false),
        Some(UiCommand::ToggleHelix)
    );

    let mut cut_only_input = egui::InputState::default();
    cut_only_input.modifiers = modifiers;
    cut_only_input.events.push(egui::Event::Cut);
    assert_eq!(
        read_ui_command(&cut_only_input, false, true, false),
        Some(UiCommand::ToggleHelix)
    );

    let mut mac_cmd_modifiers = egui::Modifiers::NONE;
    mac_cmd_modifiers.mac_cmd = true;
    let mac_cmd_input = key_input(egui::Key::X, mac_cmd_modifiers);
    assert_eq!(
        read_ui_command(&mac_cmd_input, false, true, false),
        Some(UiCommand::ToggleHelix)
    );
}

#[test]
fn text_edit_pre_global_consumes_cut_before_route_shortcuts() {
    let mut modifiers = egui::Modifiers::NONE;
    modifiers.command = true;
    let input = key_input(egui::Key::X, modifiers);
    let mut ctrl_modifiers = egui::Modifiers::NONE;
    ctrl_modifiers.ctrl = true;
    let ctrl_input = key_input(egui::Key::X, ctrl_modifiers);
    let undo_input = key_input(egui::Key::Z, modifiers);
    let mut alt_modifiers = egui::Modifiers::NONE;
    alt_modifiers.alt = true;
    let alt_undo_input = key_input(egui::Key::Z, alt_modifiers);

    assert!(text_edit_pre_global_shortcut_consumed(&input, true));
    assert!(text_edit_pre_global_shortcut_consumed(&ctrl_input, true));
    assert!(text_edit_pre_global_shortcut_consumed(&undo_input, true));
    assert!(!text_edit_pre_global_shortcut_consumed(
        &alt_undo_input,
        true
    ));
    assert!(!text_edit_pre_global_shortcut_consumed(&input, false));
}

#[test]
fn text_edit_pre_global_does_not_consume_alt_x_helix_shortcut() {
    let mut modifiers = egui::Modifiers::NONE;
    modifiers.alt = true;
    let input = key_input(egui::Key::X, modifiers);

    assert!(!text_edit_pre_global_shortcut_consumed(&input, true));
}

/// Verifies base route shortcuts are handled before Agent tab fallback.
#[test]
fn base_route_consumes_route_switching_shortcuts_before_agent_tab() {
    let app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    for (key, command) in [
        (egui::Key::T, UiCommand::ToggleWorkspaceTerminal),
        (egui::Key::W, UiCommand::AgentMarkdownShortcut),
        (egui::Key::Z, UiCommand::ToggleOutlineWorkflowTab),
        (egui::Key::K, UiCommand::ToggleNotifications),
        (egui::Key::X, UiCommand::ToggleHelix),
    ] {
        let mut modifiers = egui::Modifiers::NONE;
        modifiers.alt = true;
        let input = key_input(key, modifiers);

        assert_eq!(
            read_base_route_command_for_input(&input, app.app_fullscreen),
            Some(command)
        );
    }

    let mut input = egui::InputState::default();
    input.events.push(egui::Event::Cut);
    assert_eq!(
        read_base_route_command_for_input(&input, app.app_fullscreen),
        None
    );
}

/// 验证 Cmd/Alt+Z 可以切换 Outline 和 Work-flow tab。
#[test]
fn outline_workflow_shortcut_toggles_tab_and_center_surface() {
    let mut workspace = test_workspace();
    workspace.center_mode = CenterMode::Agent;
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });
    let task_path = PathBuf::from("gsdv-spec/ps/project1/task-a.md");
    app.ctl.workspace.slots[0].workflow.tree = Some(WorkflowTree {
        id: "wfroot".to_string(),
        repo_path: PathBuf::new(),
        spec_path: PathBuf::from("gsdv-spec"),
        root_path: PathBuf::from("gsdv-spec/root.md"),
        content: String::new(),
        projects: vec![WorkflowProjectNode {
            id: "proj1".to_string(),
            content: String::new(),
            key: "project1".to_string(),
            label: "project1".to_string(),
            root_path: PathBuf::from("gsdv-spec/ps/project1/root.md"),
            docs: Vec::new(),
            tasks: vec![WorkflowTaskNode {
                id: "task1".to_string(),
                label: "a".to_string(),
                path: task_path.clone(),
                desc: "Task intro\n".to_string(),
                references: String::new(),
                steps: vec![WorkflowStepNode {
                    id: "step1".to_string(),
                    path: vec![0],
                    title: "step one".to_string(),
                    checked: false,
                    checkable: true,
                    desc: "step desc".to_string(),
                    children: Vec::new(),
                }],
            }],
        }],
        docs: Vec::new(),
        docs_stamp: 0,
        agents: Vec::new(),
        sub_workflows: Vec::new(),
    });
    app.ctl.workspace.slots[0].workflow.last_task_surface_target =
        Some(WorkflowSelectionTarget::Step {
            task_path: task_path.clone(),
            step_path: vec![0],
        });
    let ctx = egui::Context::default();

    assert_eq!(
        app.ctl.workspace.slots[0].outline_tab,
        OutlinePanelTab::Outline
    );
    app.dispatch_ui_command(&ctx, UiCommand::ToggleOutlineWorkflowTab);
    assert_eq!(
        app.ctl.workspace.slots[0].outline_tab,
        OutlinePanelTab::Workflow
    );
    assert_eq!(
        app.ctl.workspace.slots[0].data.center_mode,
        CenterMode::Editor
    );
    assert_eq!(
        app.ctl.workspace.slots[0].workflow.selected,
        Some(WorkflowSelectionTarget::Step {
            task_path: task_path.clone(),
            step_path: vec![0],
        })
    );
    assert!(app.ctl.workspace.slots[0].workflow.editor.is_some());
    assert!(app.workflow_task_surface_visible());

    app.dispatch_ui_command(&ctx, UiCommand::ToggleOutlineWorkflowTab);
    assert_eq!(
        app.ctl.workspace.slots[0].outline_tab,
        OutlinePanelTab::Outline
    );
    assert_eq!(
        app.ctl.workspace.slots[0].data.center_mode,
        CenterMode::Agent
    );

    app.dispatch_ui_command(&ctx, UiCommand::ToggleOutlineWorkflowTab);
    assert_eq!(
        app.ctl.workspace.slots[0].workflow.selected,
        Some(WorkflowSelectionTarget::Step {
            task_path,
            step_path: vec![0],
        })
    );
}

/// 验证编辑器焦点下 Cmd+Z 仍归文本编辑器撤销处理。
#[test]
fn outline_workflow_command_z_does_not_override_editor_undo() {
    let mut workspace = test_workspace();
    workspace.center_mode = CenterMode::Editor;
    let app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });
    let ctx = egui::Context::default();
    ctx.input_mut(|input| {
        *input = key_input(egui::Key::Z, egui::Modifiers::COMMAND);
    });
    let mut request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    request.wants_keyboard_input = true;

    let events = process_input_runtime_request(request);

    assert!(!events.iter().any(|event| {
        matches!(
            event,
            AppEvent::InputUiCommand(UiCommand::ToggleOutlineWorkflowTab)
        )
    }));
}

/// 验证 Cmd/Alt+1 会按物理数字键切换 active workspace。
#[test]
fn base_route_switches_active_workspace_from_physical_num1() {
    let app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });

    for modifiers in [egui::Modifiers::COMMAND, egui::Modifiers::ALT] {
        let input = physical_key_input(egui::Key::Exclamationmark, egui::Key::Num1, modifiers);

        assert_eq!(
            read_base_route_command_for_input(&input, app.app_fullscreen),
            Some(UiCommand::SwitchActiveWorkspace)
        );
    }
}

/// 验证最近编辑 Markdown tree 会保留目录并按编辑时间排序。
#[test]
fn recent_markdown_outline_tree_sorts_by_edit_time() {
    let nodes = vec![OutlineNode::Root {
        root_kind: OutlineRootKind::Workspace,
        key: PathBuf::new(),
        label: "root".to_string(),
        expanded: true,
        children: vec![
            OutlineNode::Dir {
                key: PathBuf::from("docs"),
                label: "docs".to_string(),
                expanded: false,
                children: vec![
                    OutlineNode::File {
                        path: PathBuf::from("docs/a.md"),
                        label: "a.md".to_string(),
                    },
                    OutlineNode::File {
                        path: PathBuf::from("docs/b.md"),
                        label: "b.md".to_string(),
                    },
                ],
            },
            OutlineNode::File {
                path: PathBuf::from("root.md"),
                label: "root.md".to_string(),
            },
        ],
    }];
    let recent = vec![
        data::RecentMarkdownEntry {
            path: PathBuf::from("docs/a.md"),
            edited_at_ms: 10,
        },
        data::RecentMarkdownEntry {
            path: PathBuf::from("root.md"),
            edited_at_ms: 20,
        },
        data::RecentMarkdownEntry {
            path: PathBuf::from("docs/b.md"),
            edited_at_ms: 30,
        },
    ];

    let tree = recent_markdown_outline_nodes(&nodes, &recent);

    let OutlineNode::Root { children, .. } = &tree[0] else {
        panic!("recent tree root missing");
    };
    assert!(matches!(&children[0], OutlineNode::Dir { label, .. } if label == "docs"));
    assert!(matches!(&children[1], OutlineNode::File { label, .. } if label == "root.md"));
    let OutlineNode::Dir {
        children: docs_children,
        expanded,
        ..
    } = &children[0]
    else {
        panic!("docs dir missing");
    };
    assert!(*expanded);
    assert!(matches!(&docs_children[0], OutlineNode::File { label, .. } if label == "b.md"));
    assert!(matches!(&docs_children[1], OutlineNode::File { label, .. } if label == "a.md"));
}

/// F1 在哪里都投递切换视图；F5 只在基础 outline 可见时投递最近编辑 modal 命令。
#[test]
fn f1_switches_the_view_and_f5_opens_recent_markdown_beside_a_visible_outline() {
    let workspace = test_workspace();
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });
    let ctx = egui::Context::default();
    for (key, hit) in [(egui::Key::F1, true), (egui::Key::F5, false)] {
        ctx.input_mut(|input| *input = key_input(key, egui::Modifiers::NONE));
        let request = app.input_runtime_request(&ctx, ctx.input(Clone::clone));
        let events = process_input_runtime_request(request.unwrap());
        let switches =
            |event: &AppEvent| matches!(event, AppEvent::InputUiCommand(UiCommand::SwitchView));
        assert_eq!(events.iter().any(switches), hit, "{key:?}");
    }

    let request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    let events = process_input_runtime_request(request);
    assert!(events.iter().any(|event| {
        matches!(
            event,
            AppEvent::InputUiCommand(UiCommand::ToggleRecentMarkdownOutline)
        )
    }));

    app.app_fullscreen = true;
    let request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    let events = process_input_runtime_request(request);
    assert!(!events.iter().any(|event| {
        matches!(
            event,
            AppEvent::InputUiCommand(UiCommand::ToggleRecentMarkdownOutline)
        )
    }));
}

/// 验证 Cmd/Alt+D 打开最近 Agent Helix 目标弹窗。
#[test]
fn command_or_alt_d_opens_recent_agent_helix_targets() {
    for modifiers in [egui::Modifiers::COMMAND, egui::Modifiers::ALT] {
        let input = key_input(egui::Key::D, modifiers);
        assert_eq!(
            read_base_route_command_for_input(&input, false),
            Some(UiCommand::ToggleRecentAgentHelixTargets)
        );
    }
}

/// 验证 Cmd+D 在最近 Agent Helix modal 打开时执行关闭 toggle。
#[test]
fn command_d_toggles_recent_agent_helix_targets_dialog_closed() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    app.ctl
        .set_active_app_dialog(Some(AppDialog::RecentAgentHelixTargets));
    let ctx = egui::Context::default();
    ctx.input_mut(|input| {
        *input = key_input(egui::Key::D, egui::Modifiers::COMMAND);
    });

    let request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    let events = process_input_runtime_request(request);

    assert!(events.iter().any(|event| {
        matches!(
            event,
            AppEvent::InputUiCommand(UiCommand::ToggleRecentAgentHelixTargets)
        )
    }));
}

/// 验证 hook 帧使用 4 字节 big-endian 长度。
#[test]
fn hook_frame_uses_big_endian_length_prefix() {
    let frame = hook::encode_hook_frame("helix.current", "/tmp/demo/src/lib.rs:7").unwrap();
    let payload = b"helix.current:/tmp/demo/src/lib.rs:7";

    assert_eq!(&frame[..4], &(payload.len() as u32).to_be_bytes());
    assert_eq!(&frame[4..], payload);
}

/// 验证 hook payload key 后面的冒号保留在 data 中。
#[test]
fn hook_payload_keeps_colons_after_key() {
    let event = hook::parse_hook_payload(b"helix.current:/tmp/demo/src/lib.rs:7").unwrap();

    assert_eq!(event.key, "helix.current");
    assert_eq!(event.data, "/tmp/demo/src/lib.rs:7");
}

/// 验证 Helix hook 临时配置写入 Cmd/Alt+d keymap。
#[test]
fn helix_hook_config_uses_alt_d_keymap() {
    let config = hook::helix_hook_config("/tmp/gsdv-hook.sock", Path::new("/tmp/gsdv binary/gsdv"));

    assert!(config.contains("[keys.normal]"));
    assert!(config.contains("[keys.insert]"));
    assert!(config.contains("[keys.select]"));
    assert!(config.contains("A-d = "));
    assert!(config.contains("Cmd-d = "));
    assert!(config.contains("hook-client"));
    assert!(config.contains("'/tmp/gsdv binary/gsdv' hook-client"));
    assert!(!config.contains(":sh gsdv hook-client"));
    assert!(config.contains("--key helix.current"));
    assert!(config.contains("%{buffer_name}:%{cursor_line}"));
}

/// 验证 Helix hook 配置复用已有 keymap 表。
#[test]
fn helix_hook_config_merges_existing_key_tables() {
    let bindings = vec![
        "A-d = \":sh '/tmp/current gsdv' hook-client\"".to_string(),
        "Cmd-d = \":sh '/tmp/current gsdv' hook-client\"".to_string(),
    ];
    let config = hook::merge_helix_key_bindings(
        "[theme]\nname = \"base16\"\n\n[keys.insert]\nA-d = \":noop\"\n\"Cmd-d\" = \"@*v\"\nj = \"normal_mode\"\n\n[keys.normal]\nA-d = \":noop\"\n\"Cmd-d\" = \"@*v\"\nC-s = \":write\"\n",
        &bindings,
    );

    assert_eq!(config.matches("[keys.normal]").count(), 1);
    assert_eq!(config.matches("[keys.insert]").count(), 1);
    assert_eq!(config.matches("[keys.select]").count(), 1);
    assert_eq!(
        config
            .matches("A-d = \":sh '/tmp/current gsdv' hook-client\"")
            .count(),
        3
    );
    assert!(config.contains("A-d = \":sh '/tmp/current gsdv' hook-client\""));
    assert_eq!(
        config
            .matches("Cmd-d = \":sh '/tmp/current gsdv' hook-client\"")
            .count(),
        3
    );
    assert!(config.contains("Cmd-d = \":sh '/tmp/current gsdv' hook-client\""));
    assert!(!config.contains(":sh gsdv hook-client"));
    assert!(!config.contains("A-d = \":noop\""));
    assert!(!config.contains("\"Cmd-d\" = \"@*v\""));
    assert!(config.contains("C-s = \":write\""));
    assert!(config.contains("j = \"normal_mode\""));
}

/// 验证 Helix current hook 数据可保留绝对路径和行号。
#[test]
fn helix_current_hook_data_preserves_absolute_file_line() {
    assert_eq!(
        normalize_helix_current_hook_data("/tmp/demo/src/lib.rs:7"),
        Some("/tmp/demo/src/lib.rs:7".to_string())
    );
}

/// 验证 hook client 会把 Helix 相对 file 转为绝对路径。
#[test]
fn hook_client_normalizes_helix_current_file_to_absolute() {
    let current = std::env::current_dir().unwrap();

    assert_eq!(
        hook::normalize_client_data("helix.current", "src/lib.rs:7"),
        format!("{}:7", current.join("src/lib.rs").display())
    );
}

/// 验证 socket 直达的会话登记会更新主 Agent。
#[test]
fn agent_session_report_updates_main_agent() {
    let mut workspace = test_workspace();
    workspace.path = app_test_root("agent_status_socket_main");
    workspace.agent_id = "agent-main".to_string();
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });

    app.ctl.apply_agent_session(AgentSessionHookData {
        agent_id: "agent-main".to_string(),
        workspace: app.ctl.workspace.slots[0].data.path.clone(),
        session_id: "session-main".to_string(),
        launch: String::new(),
        agent_pids: Vec::new(),
    });

    assert_eq!(
        app.ctl.workspace.slots[0].data.session_id.as_deref(),
        Some("session-main")
    );
}

/// 验证 socket 直达的会话登记会更新 subagent。
#[test]
fn agent_session_report_updates_subagent() {
    let mut workspace = test_workspace();
    workspace.path = app_test_root("agent_status_socket_subagent");
    workspace.subagents.push(SubagentViewData {
        helix_work_dir: None,
        workflow_target: None,
        workflow_sidecar_path: None,
        bootstrap_pending: false,
        id: "subagent-one".to_string(),
        name: "one".to_string(),
        agent_kind: AgentKind::Codex,
        agent_model: None,
        agent_model_provider: None,
        agent_effort: None,
        agent_fast_mode: None,
        agent_work_dir: None,
        agent_id: "agent-sub".to_string(),
        session_id: None,
        activity: WorkspaceActivity::Unknown,
    });
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });

    app.ctl.apply_agent_session(AgentSessionHookData {
        agent_id: "agent-sub".to_string(),
        workspace: app.ctl.workspace.slots[0].data.path.clone(),
        session_id: "session-sub".to_string(),
        launch: String::new(),
        agent_pids: Vec::new(),
    });

    let subagent = &app.ctl.workspace.slots[0].data.subagents[0];
    assert_eq!(subagent.session_id.as_deref(), Some("session-sub"));
}

/// Only the slot's current process may report: an older launch, a report without a launch once
/// the slot was launched, and another agent id in the same workspace all change nothing.
#[test]
fn agent_session_report_counts_only_from_the_current_launch_of_its_agent() {
    let mut workspace = test_workspace();
    workspace.path = app_test_root("agent_status_launch");
    workspace.agent_id = "agent-main".to_string();
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
        store_error: None,
    });
    let path = app.ctl.workspace.slots[0].data.path.clone();
    let report = |agent_id: &str, launch: &str, session_id: &str| AgentSessionHookData {
        agent_id: agent_id.to_string(),
        workspace: path.clone(),
        session_id: session_id.to_string(),
        launch: launch.to_string(),
        agent_pids: Vec::new(),
    };
    let older = app.ctl.workspace.slots[0]
        .terminals
        .agents
        .entry(AgentSlotId::Main)
        .or_default()
        .begin_launch();
    let current = app.ctl.workspace.slots[0]
        .terminals
        .agents
        .entry(AgentSlotId::Main)
        .or_default()
        .begin_launch();

    app.ctl
        .apply_agent_session(report("agent-main", &older, "session-old"));
    app.ctl
        .apply_agent_session(report("agent-main", "", "session-unlabeled"));
    app.ctl
        .apply_agent_session(report("agent-elsewhere", "", "session-same-path"));
    assert_eq!(app.ctl.workspace.slots[0].data.session_id, None);

    app.ctl
        .apply_agent_session(report("agent-main", &current, "session-current"));
    assert_eq!(
        app.ctl.workspace.slots[0].data.session_id.as_deref(),
        Some("session-current")
    );
}

/// Verifies Agent tab local handling does not steal base route shortcuts.
#[test]
fn agent_tab_does_not_consume_route_switching_shortcuts_locally() {
    for key in [egui::Key::T, egui::Key::W, egui::Key::K, egui::Key::X] {
        let mut modifiers = egui::Modifiers::NONE;
        modifiers.alt = true;
        let input = key_input(key, modifiers);

        assert!(!agent_tab_own_shortcut_pressed(&input));
    }
}

/// 验证关闭 active workspace 后会切到左侧 workspace。
#[test]
fn close_active_workspace_selects_left_neighbor() {
    let mut left = test_workspace();
    left.name = "left".to_string();
    left.path = PathBuf::from("/tmp/left");
    let mut middle = test_workspace();
    middle.name = "middle".to_string();
    middle.path = PathBuf::from("/tmp/middle");
    let mut right = test_workspace();
    right.name = "right".to_string();
    right.path = PathBuf::from("/tmp/right");
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 1,
        workspaces: vec![left, middle, right],
        rail_collapsed: false,
    });

    let middle = app.ctl.workspace.slots[1].id;
    app.ctl.close_workspace_done(middle, Ok(()));
    app.apply_effects(&egui::Context::default());

    assert_eq!(app.ctl.workspace.slots.len(), 2);
    assert_eq!(app.ctl.active_workspace(), 0);
    assert_eq!(
        app.ctl.workspace.slots[app.ctl.active_workspace()]
            .data
            .name,
        "left"
    );
}

/// 验证关闭左侧非 active workspace 后 active 索引左移。
#[test]
fn close_left_workspace_shifts_active_index() {
    let mut left = test_workspace();
    left.name = "left".to_string();
    left.path = PathBuf::from("/tmp/left");
    let mut right = test_workspace();
    right.name = "right".to_string();
    right.path = PathBuf::from("/tmp/right");
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 1,
        workspaces: vec![left, right],
        rail_collapsed: false,
    });

    let left = app.ctl.workspace.slots[0].id;
    app.ctl.close_workspace_done(left, Ok(()));
    app.apply_effects(&egui::Context::default());

    assert_eq!(app.ctl.workspace.slots.len(), 1);
    assert_eq!(app.ctl.active_workspace(), 0);
    assert_eq!(app.ctl.workspace.slots[0].data.name, "right");
    assert!(app.active_app_dialog().is_none());
}

/// 验证关闭中间 workspace 后，按 id 记录的脏标记与待建 Agent 目标仍属于原 workspace，被关闭的丢弃。
#[test]
fn close_workspace_keeps_id_keyed_state() {
    let workspaces = ["left", "middle", "right"]
        .into_iter()
        .map(|name| {
            let mut workspace = test_workspace();
            workspace.name = name.to_string();
            workspace.path = PathBuf::from(format!("/tmp/{name}"));
            workspace
        })
        .collect();
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 2,
        workspaces,
        rail_collapsed: false,
    });
    let binding = WorkflowAgentBinding {
        selection: WorkflowSelectionTarget::WorkspaceRoot {
            root_path: PathBuf::from("/tmp/right/gsdv-spec/root.md"),
        },
        target: WorkflowAgentTarget {
            kind: WorkflowAgentTargetKind::Repo,
            repo_path: PathBuf::new(),
            repo_id: "r001".to_string(),
            project_id: None,
            task_id: None,
            step_id: None,
        },
        sidecar_path: PathBuf::from("gsdv-spec/agents.json"),
        label: "Repo r001".to_string(),
    };
    let (left, middle, right) = (
        app.ctl.workspace.slots[0].id,
        app.ctl.workspace.slots[1].id,
        app.ctl.workspace.slots[2].id,
    );
    app.ctl.workspace.slots[0].file_check.pending = Some(FileCheckMode::Stat);
    app.ctl.workspace.slots[2].file_check.pending = Some(FileCheckMode::Force);
    app.ctl.workspace.slots[1].file_check.workflow_reload = true;
    app.ctl.pending_workflow_agent_binding = Some((right, binding));

    app.ctl.close_workspace_done(middle, Ok(()));
    app.apply_effects(&egui::Context::default());

    // right keeps its own pending check after moving to rail position 1; middle's is gone with its slot.
    let pending: Vec<_> = app
        .ctl
        .workspace
        .slots
        .iter()
        .map(|slot| {
            (
                slot.id,
                slot.file_check.pending,
                slot.file_check.workflow_reload,
            )
        })
        .collect();
    assert_eq!(
        pending,
        vec![
            (left, Some(FileCheckMode::Stat), false),
            (right, Some(FileCheckMode::Force), false),
        ]
    );
    assert_eq!(
        app.ctl
            .pending_workflow_agent_binding
            .as_ref()
            .map(|(ws, _)| *ws),
        Some(right)
    );

    // Closing the binding's own workspace drops it instead of pointing at a neighbour.
    app.ctl.close_workspace_done(right, Ok(()));
    app.apply_effects(&egui::Context::default());
    assert!(app.ctl.pending_workflow_agent_binding.is_none());
    assert_eq!(app.ctl.workspace.slots.len(), 1);
    assert_eq!(
        app.ctl.workspace.slots[0].file_check.pending,
        Some(FileCheckMode::Stat)
    );
}

/// 验证终端文件 Helix workdir 优先使用文件最近的 git 根目录。
#[test]
fn terminal_file_helix_workdir_uses_nearest_git_root() {
    let root = std::env::temp_dir().join(format!(
        "gsdv-terminal-file-helix-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let workspace = root.join("workspace");
    let nested = workspace.join("apps/demo");
    let file = nested.join("src/main.rs");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(nested.join(".git"), "gitdir: ../../.git/modules/demo").unwrap();

    assert_eq!(terminal_file_helix_workdir(&workspace, &file), nested);

    let _ = std::fs::remove_dir_all(root);
}

/// 验证终端文件 Helix workdir 在没有 git 根时回退 workspace。
#[test]
fn terminal_file_helix_workdir_falls_back_to_workspace_without_git() {
    let root = std::env::temp_dir().join(format!(
        "gsdv-terminal-file-helix-fallback-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let workspace = root.join("workspace");
    let file = workspace.join("src/main.rs");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();

    assert_eq!(terminal_file_helix_workdir(&workspace, &file), workspace);

    let _ = std::fs::remove_dir_all(root);
}

/// Verifies Agent tab still lets normal paste flow to the terminal.
#[test]
fn agent_tab_does_not_consume_plain_paste_events() {
    let mut input = egui::InputState::default();
    input.events.push(egui::Event::Paste("hello".to_string()));

    assert!(!agent_tab_own_shortcut_pressed(&input));
}

/// 验证中文 IME commit 会进入 Markdown editor fallback。
#[test]
fn markdown_editor_ime_commit_events_are_collected() {
    let events = vec![egui::Event::Ime(egui::ImeEvent::Commit(
        "中文，了".to_string(),
    ))];

    assert_eq!(
        markdown_editor_ime_commit_texts_from_events(&events),
        vec!["中文，了".to_string()]
    );
}

/// 验证已有 Text 事件时 IME fallback 不会重复插入。
#[test]
fn markdown_editor_ime_commit_events_skip_matching_text_event() {
    let events = vec![
        egui::Event::Ime(egui::ImeEvent::Commit("中文".to_string())),
        egui::Event::Text("中文".to_string()),
    ];

    assert!(markdown_editor_ime_commit_texts_from_events(&events).is_empty());
}

/// 验证文件检查发现当前文档的版本戳变了时，干净的文档从磁盘重载；第一次检查只建立基线。
#[test]
fn file_check_reloads_clean_selected_markdown_document() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = env::temp_dir().join(format!("gsdv-md-reload-{unique}"));
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("note.md"), "old text\n").unwrap();
    let mut workspace = test_workspace();
    workspace.path = root.clone();
    workspace.selected_file = Some(PathBuf::from("note.md"));
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });
    app.ctl.workspace.slots[0].document.path = Some(PathBuf::from("note.md"));
    app.ctl.workspace.slots[0].document.text = "old text\n".to_string();
    app.ctl.workspace.slots[0].document.saved_text = "old text\n".to_string();
    let ctx = egui::Context::default();
    let ws = app.ctl.workspace.slots[0].id;
    let drain_until = |app: &mut GsdvGuiApp, done: &dyn Fn(&GsdvGuiApp) -> bool| {
        for _ in 0..100 {
            app.drain_app_events(&ctx, Instant::now(), Duration::from_millis(20));
            if done(app) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
    };

    app.ctl.check_files(ws, FileCheckMode::Stat);
    drain_until(&mut app, &|app| {
        !app.ctl.workspace.slots[0].file_check.running
    });
    assert_eq!(app.ctl.workspace.slots[0].document.text, "old text\n");

    fs::write(root.join("note.md"), "newer text\n").unwrap();
    app.ctl.check_files(ws, FileCheckMode::Stat);
    drain_until(&mut app, &|app| {
        app.ctl.workspace.slots[0].document.text == "newer text\n"
    });

    assert_eq!(app.ctl.workspace.slots[0].document.text, "newer text\n");
    assert_eq!(
        app.ctl.workspace.slots[0].document.saved_text,
        "newer text\n"
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn workspace_terminal_shortcut_closes_notifications_before_opening_drawer() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    app.open_notifications();

    app.route_to_workspace_terminal_drawer();

    assert!(app.ctl.layer(LayerKind::Notifications).is_none());
    assert!(app.ctl.workspace_terminal_drawer_is_open());
    assert!(app.ctl.notification_return_context.is_none());
}

#[test]
fn editor_preview_toggle_only_changes_markdown_modes() {
    let mut workspace = test_workspace();
    workspace.center_mode = CenterMode::Editor;
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });

    app.toggle_markdown_editor_preview();
    assert_eq!(
        app.ctl.current_workspace().unwrap().center_mode,
        CenterMode::Preview
    );
    app.toggle_markdown_editor_preview();
    assert_eq!(
        app.ctl.current_workspace().unwrap().center_mode,
        CenterMode::Editor
    );

    app.ctl.set_workspace_mode(0, CenterMode::Agent);
    app.toggle_markdown_editor_preview();
    assert_eq!(
        app.ctl.current_workspace().unwrap().center_mode,
        CenterMode::Agent
    );
}

#[test]
fn agent_markdown_shortcut_routes_to_agent_from_overlays() {
    let mut workspace = test_workspace();
    workspace.center_mode = CenterMode::Editor;
    workspace.previous_center_mode = CenterMode::Preview;
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });
    app.open_notifications();
    app.ctl
        .set_layer(LayerKind::Terminal, Some(AppLayer::Terminal));
    app.ctl.set_layer(LayerKind::Helix, Some(AppLayer::Helix));

    app.route_agent_markdown_shortcut();

    let workspace = app.ctl.current_workspace().unwrap();
    assert_eq!(workspace.center_mode, CenterMode::Agent);
    assert!(app.ctl.layer(LayerKind::Notifications).is_none());
    assert!(!app.ctl.workspace_terminal_drawer_is_open());
    assert!(!app.ctl.helix_drawer_is_open());
}

#[test]
fn closing_notifications_restores_context_from_when_it_opened() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    app.open_notifications();
    app.ctl.replace_workspace_page(0, CenterMode::Preview);

    app.ctl.close_notifications_restoring_route();

    let workspace = app.ctl.current_workspace().unwrap();
    assert_eq!(workspace.center_mode, CenterMode::Agent);
    assert!(app.ctl.notification_return_context.is_none());
}

#[test]
fn closing_notifications_restores_editor_and_drawer() {
    let mut workspace = test_workspace();
    workspace.center_mode = CenterMode::Editor;
    workspace.previous_center_mode = CenterMode::Preview;
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });
    app.ctl
        .set_layer(LayerKind::Terminal, Some(AppLayer::Terminal));
    app.open_notifications();
    app.ctl.replace_workspace_page(0, CenterMode::Agent);
    app.ctl.set_layer(LayerKind::Terminal, None);

    app.ctl.close_notifications_restoring_route();

    let workspace = app.ctl.current_workspace().unwrap();
    assert_eq!(workspace.center_mode, CenterMode::Editor);
    assert_eq!(workspace.previous_center_mode, CenterMode::Preview);
    assert!(app.ctl.workspace_terminal_drawer_is_open());
}

#[test]
fn tree_row_content_width_grows_with_depth_and_label() {
    let shallow = tree_row_content_width_from_label_width(0, 18.0, 40.0, false);
    let deep = tree_row_content_width_from_label_width(4, 18.0, 40.0, false);
    let long_label = tree_row_content_width_from_label_width(0, 18.0, 180.0, false);

    assert!(deep > shallow);
    assert!(long_label > shallow);
}

#[test]
fn collapse_outline_to_first_level_opens_only_depth_zero_dirs() {
    let mut nodes = vec![OutlineNode::Dir {
        key: PathBuf::from("crates"),
        label: "crates".to_string(),
        expanded: false,
        children: vec![OutlineNode::Dir {
            key: PathBuf::from("crates/read_2d"),
            label: "read_2d".to_string(),
            expanded: true,
            children: vec![OutlineNode::Dir {
                key: PathBuf::from("crates/read_2d/src"),
                label: "src".to_string(),
                expanded: true,
                children: Vec::new(),
            }],
        }],
    }];

    collapse_outline_to_first_level(&mut nodes);

    let OutlineNode::Dir {
        expanded, children, ..
    } = &nodes[0]
    else {
        panic!("expected dir");
    };
    assert!(*expanded);
    let OutlineNode::Dir {
        expanded, children, ..
    } = &children[0]
    else {
        panic!("expected child dir");
    };
    assert!(!*expanded);
    let OutlineNode::Dir { expanded, .. } = &children[0] else {
        panic!("expected nested dir");
    };
    assert!(!*expanded);
}

#[test]
fn help_shortcut_event_accepts_physical_period() {
    let event = egui::Event::Key {
        key: egui::Key::Period,
        physical_key: Some(egui::Key::Period),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            command: true,
            ..Default::default()
        },
    };

    assert!(help_shortcut_event_pressed(&event, false));
}

#[test]
fn help_shortcut_event_uses_current_modifiers_when_event_modifiers_lag() {
    let event = egui::Event::Key {
        key: egui::Key::Period,
        physical_key: Some(egui::Key::Period),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };

    assert!(help_shortcut_event_pressed(&event, true));
}

#[test]
fn outline_panel_needs_workspace() {
    let workspace = WorkspaceViewData {
        nmk_settings: Default::default(),
        nmk_ledger: gsdv_core::nmk_ledger::LedgerFile::load(Path::new("/nonexistent/gsdv-test")),
        outline_panel_collapsed: false,
        focused: false,
        helix_work_dir: None,
        agent_rows: test_agent_rows(),
        agent_focus: Some(crate::workspace::data::AgentFocusViewData {
            row_index: 0,
            column_index: 0,
        }),
        name: "demo".to_string(),
        path: PathBuf::from("/tmp/demo"),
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

    assert!(should_show_outline_panel(Some(&workspace)));

    assert!(!should_show_outline_panel(None));
}

#[test]
fn workspace_terminal_drawer_opens() {
    let workspace = WorkspaceViewData {
        nmk_settings: Default::default(),
        nmk_ledger: gsdv_core::nmk_ledger::LedgerFile::load(Path::new("/nonexistent/gsdv-test")),
        outline_panel_collapsed: false,
        focused: false,
        helix_work_dir: None,
        agent_rows: test_agent_rows(),
        agent_focus: Some(crate::workspace::data::AgentFocusViewData {
            row_index: 0,
            column_index: 0,
        }),
        name: "demo".to_string(),
        path: PathBuf::from("/tmp/demo"),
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
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });
    app.ctl
        .set_layer(LayerKind::Terminal, Some(AppLayer::Terminal));

    assert!(app.ctl.workspace_terminal_drawer_is_open());
}

/// Verifies generic Helix launch uses the main agent work-dir override.
#[test]
fn workspace_helix_workdir_uses_active_main_agent_work_dir() {
    let root = app_test_root("main_agent_helix_workdir");
    let agent_dir = root.join("agent-dir");
    std::fs::create_dir_all(&agent_dir).unwrap();
    let mut workspace = test_workspace();
    workspace.path = root;
    workspace.agent_work_dir = Some(agent_dir.clone());
    let app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });

    assert_eq!(
        app.ctl.active_agent_or_workspace_work_dir(),
        Some(agent_dir)
    );
}

/// Verifies generic Helix launch follows the selected subagent work-dir.
#[test]
fn workspace_helix_workdir_uses_active_subagent_work_dir() {
    let root = app_test_root("subagent_helix_workdir");
    let main_dir = root.join("main-dir");
    let subagent_dir = root.join("subagent-dir");
    std::fs::create_dir_all(&main_dir).unwrap();
    std::fs::create_dir_all(&subagent_dir).unwrap();
    let mut workspace = test_workspace();
    workspace.path = root;
    workspace.agent_work_dir = Some(main_dir);
    workspace.subagents.push(SubagentViewData {
        helix_work_dir: None,
        workflow_target: None,
        workflow_sidecar_path: None,
        bootstrap_pending: false,
        id: "subagent-one".to_string(),
        name: "one".to_string(),
        agent_kind: AgentKind::Codex,
        agent_model: None,
        agent_model_provider: None,
        agent_effort: None,
        agent_fast_mode: None,
        agent_work_dir: Some(subagent_dir.clone()),
        agent_id: "subagent-one-agent".to_string(),
        session_id: None,
        activity: WorkspaceActivity::Unknown,
    });
    // The focused Agent column decides the active slot, so select the subagent there.
    let column = &mut workspace.agent_rows[0].columns[0];
    column
        .tabs
        .push(crate::workspace::data::AgentColumnSlot::Subagent(
            "subagent-one".to_string(),
        ));
    column.active_slot =
        crate::workspace::data::AgentColumnSlot::Subagent("subagent-one".to_string());
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });
    app.ctl
        .set_active_agent_slot(0, AgentSlotId::Subagent("subagent-one".to_string()));

    assert_eq!(
        app.ctl.active_agent_or_workspace_work_dir(),
        Some(subagent_dir)
    );
}

/// 验证普通 Helix 打开在相同 workdir 下复用现有会话。
#[test]
fn workspace_helix_reuse_ignores_file_and_line_for_same_workdir() {
    let workdir = PathBuf::from("/tmp/demo");
    let current = HelixLaunchSpec {
        workdir: workdir.clone(),
        file: Some(PathBuf::from("src/lib.rs")),
        line: Some(10),
    };
    let requested = HelixLaunchSpec {
        workdir,
        file: None,
        line: None,
    };

    assert!(!helix_spec_needs_spawn(
        Some(&current),
        &requested,
        HelixReusePolicy::SameWorkdir,
    ));
}

/// 验证普通 Helix 打开在 workdir 不同时启动新会话。
#[test]
fn workspace_helix_reuse_respawns_for_different_workdir() {
    let current = HelixLaunchSpec {
        workdir: PathBuf::from("/tmp/demo"),
        file: Some(PathBuf::from("src/lib.rs")),
        line: Some(10),
    };
    let requested = HelixLaunchSpec {
        workdir: PathBuf::from("/tmp/other"),
        file: None,
        line: None,
    };

    assert!(helix_spec_needs_spawn(
        Some(&current),
        &requested,
        HelixReusePolicy::SameWorkdir,
    ));
}

/// 验证 Agent 文件行打开 Helix 时，文件和行号都一致才复用。
#[test]
fn exact_helix_reuse_requires_file_and_line_to_match() {
    let workdir = PathBuf::from("/tmp/demo");
    let current = HelixLaunchSpec {
        workdir: workdir.clone(),
        file: Some(PathBuf::from("src/lib.rs")),
        line: Some(10),
    };
    let requested = HelixLaunchSpec {
        workdir,
        file: Some(PathBuf::from("src/lib.rs")),
        line: Some(20),
    };

    assert!(helix_spec_needs_spawn(
        Some(&current),
        &requested,
        HelixReusePolicy::ExactTarget,
    ));
}

/// 验证最近 Agent Helix 目标按最近打开排序并去重。
#[test]
fn recent_agent_helix_targets_move_existing_entry_to_front() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    let first = HelixLaunchSpec {
        workdir: PathBuf::from("/tmp/demo"),
        file: Some(PathBuf::from("src/a.rs")),
        line: Some(1),
    };
    let second = HelixLaunchSpec {
        workdir: PathBuf::from("/tmp/demo"),
        file: None,
        line: None,
    };

    app.ctl.record_recent_agent_helix_target(first.clone());
    app.ctl.record_recent_agent_helix_target(second.clone());
    app.ctl.record_recent_agent_helix_target(first);

    let targets = &app.ctl.workspace.slots[0].helix_recent;
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0].file, Some(PathBuf::from("src/a.rs")));
    assert_eq!(targets[0].line, Some(1));
    assert_eq!(targets[1].file, None);
}

/// 验证最近 Agent Helix 目标最多保留十条。
#[test]
fn recent_agent_helix_targets_keep_latest_ten() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });

    for index in 0..12 {
        app.ctl.record_recent_agent_helix_target(HelixLaunchSpec {
            workdir: PathBuf::from("/tmp/demo"),
            file: Some(PathBuf::from(format!("src/{index}.rs"))),
            line: Some(index + 1),
        });
    }

    let targets = &app.ctl.workspace.slots[0].helix_recent;
    assert_eq!(targets.len(), 10);
    assert_eq!(targets[0].file, Some(PathBuf::from("src/11.rs")));
    assert_eq!(targets[9].file, Some(PathBuf::from("src/2.rs")));
}

/// 验证最近 Helix 目标展示 workdir 时使用相对 workspace 路径。
#[test]
fn recent_helix_target_label_shows_workspace_relative_workdir() {
    let target = RecentHelixTarget {
        workdir: PathBuf::from("/tmp/demo/crate-a"),
        file: Some(PathBuf::from("src/lib.rs")),
        line: Some(9),
    };

    assert_eq!(
        recent_helix_target_label(Path::new("/tmp/demo"), &target),
        "[crate-a] src/lib.rs:9"
    );
}

/// 验证最近 Helix 目标展示 file 时相对该项 workdir。
#[test]
fn recent_helix_target_label_shows_workdir_relative_file() {
    let target = RecentHelixTarget {
        workdir: PathBuf::from("/tmp/demo/crate-a"),
        file: Some(PathBuf::from("/tmp/demo/crate-a/src/lib.rs")),
        line: Some(9),
    };

    assert_eq!(
        recent_helix_target_label(Path::new("/tmp/demo"), &target),
        "[crate-a] src/lib.rs:9"
    );
}

/// 验证 workdir 是 workspace 时绝对 file 仍显示为短相对路径。
#[test]
fn recent_helix_target_label_shortens_file_when_workdir_is_workspace() {
    let target = RecentHelixTarget {
        workdir: PathBuf::from("/tmp/demo"),
        file: Some(PathBuf::from("/tmp/demo/src/gui/app_test.rs")),
        line: Some(1),
    };

    assert_eq!(
        recent_helix_target_label(Path::new("/tmp/demo"), &target),
        "[.] src/gui/app_test.rs:1"
    );
}

/// Verifies covered center surfaces cannot keep consuming keyboard text.
#[test]
fn center_surface_input_is_blocked_by_top_keyboard_routes() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });

    // Ownership is taken at the frame's input snapshot.
    app.capture_frame_input_layer();
    assert!(app.center_surface_accepts_keyboard_input());

    app.ctl
        .set_layer(LayerKind::Terminal, Some(AppLayer::Terminal));
    app.capture_frame_input_layer();
    assert!(!app.center_surface_accepts_keyboard_input());

    app.ctl.set_layer(LayerKind::Terminal, None);
    app.open_notifications();
    app.capture_frame_input_layer();
    assert!(!app.center_surface_accepts_keyboard_input());

    app.ctl.close_notifications_without_restore();
    app.ctl.set_active_app_dialog(Some(AppDialog::Help));
    app.capture_frame_input_layer();
    assert!(!app.center_surface_accepts_keyboard_input());
    // Escape closing Help in the drain leaves this frame's keys with Help, not the terminal.
    app.ctl.set_active_app_dialog(None);
    assert!(!app.center_surface_accepts_keyboard_input());
}

#[test]
fn default_terminal_input_routes_to_workspace_terminal_when_drawer_is_open() {
    let mut workspace = test_workspace();

    assert_eq!(
        default_terminal_input_target(&workspace, false, false),
        Some(TerminalSurfaceKind::Agent)
    );
    assert_eq!(
        default_terminal_input_target(&workspace, true, false),
        Some(TerminalSurfaceKind::Workspace)
    );
    assert_eq!(
        default_terminal_input_target(&workspace, false, true),
        Some(TerminalSurfaceKind::Helix)
    );
    workspace.center_mode = CenterMode::Editor;
    assert_eq!(
        default_terminal_input_target(&workspace, false, false),
        None
    );
}

/// 验证 workspace terminal 抽屉只把抽屉级快捷键留给 app。
#[test]
fn workspace_terminal_drawer_forwards_non_terminal_shortcuts() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    app.ctl
        .set_layer(LayerKind::Terminal, Some(AppLayer::Terminal));
    let ctx = egui::Context::default();
    ctx.input_mut(|input| {
        *input = key_input(
            egui::Key::X,
            egui::Modifiers {
                alt: true,
                ..egui::Modifiers::NONE
            },
        );
    });

    let mut request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    request.terminal_surface_owns_input = false;
    let events = process_input_runtime_request(request);

    assert!(
        !events
            .iter()
            .any(|event| { matches!(event, AppEvent::InputUiCommand(UiCommand::ToggleHelix)) })
    );
    assert!(events.iter().any(|event| {
        matches!(
            event,
            AppEvent::Workspace(WorkspaceEvent::InputTerminalBytes {
                target: TerminalSurfaceKind::Workspace,
                bytes,
                ..
            }) if bytes == b"\x1bx"
        )
    }));
}

/// 验证 workspace terminal 抽屉仍能打开最近 Helix 目标。
#[test]
fn workspace_terminal_drawer_keeps_recent_helix_modal_shortcut() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    app.ctl
        .set_layer(LayerKind::Terminal, Some(AppLayer::Terminal));
    let ctx = egui::Context::default();
    ctx.input_mut(|input| {
        *input = key_input(egui::Key::D, egui::Modifiers::ALT);
    });

    let request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    let events = process_input_runtime_request(request);

    assert!(events.iter().any(|event| {
        matches!(
            event,
            AppEvent::InputUiCommand(UiCommand::ToggleRecentAgentHelixTargets)
        )
    }));
}

/// 验证 Helix 抽屉不抢 Alt+D，留给 Helix keymap。
#[test]
fn helix_drawer_leaves_alt_d_to_helix() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    app.ctl.set_layer(LayerKind::Helix, Some(AppLayer::Helix));
    let ctx = egui::Context::default();
    ctx.input_mut(|input| {
        *input = key_input(egui::Key::D, egui::Modifiers::ALT);
    });

    let request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    let events = process_input_runtime_request(request);

    assert!(!events.iter().any(|event| {
        matches!(
            event,
            AppEvent::InputUiCommand(UiCommand::ToggleRecentAgentHelixTargets)
        )
    }));
}

/// 验证 input runtime 在 kitty 协议下不会把 Esc 降级成裸字节。
#[test]
fn input_runtime_forwards_escape_as_csi_u_when_terminal_uses_kitty() {
    let app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    let ctx = egui::Context::default();
    ctx.input_mut(|input| {
        *input = key_input(egui::Key::Escape, egui::Modifiers::NONE);
    });

    let mut request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    request.terminal_kitty_keyboard_protocol = true;
    request.terminal_surface_owns_input = false;
    let events = process_input_runtime_request(request);

    assert!(events.iter().any(|event| {
        matches!(
            event,
            AppEvent::Workspace(WorkspaceEvent::InputTerminalBytes {
                target: TerminalSurfaceKind::Agent,
                bytes,
                ..
            }) if bytes == b"\x1b[27u"
        )
    }));
}

/// 验证可见 terminal 接管输入时，input runtime 不再重复写 PTY。
#[test]
fn input_runtime_skips_terminal_bytes_when_surface_owns_input() {
    let app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    let ctx = egui::Context::default();
    ctx.input_mut(|input| {
        *input = key_input(egui::Key::Escape, egui::Modifiers::NONE);
    });

    let mut request = app
        .input_runtime_request(&ctx, ctx.input(Clone::clone))
        .unwrap();
    request.terminal_kitty_keyboard_protocol = true;
    request.terminal_surface_owns_input = true;
    let events = process_input_runtime_request(request);

    assert!(!events.iter().any(|event| {
        matches!(
            event,
            AppEvent::Workspace(WorkspaceEvent::InputTerminalBytes {
                target: TerminalSurfaceKind::Agent,
                ..
            })
        )
    }));
}

#[test]
fn network_settings_change_tip_tracks_dialog_open_baseline() {
    let baseline = NetworkSettings {
        proxy_enabled: true,
        proxy: "http://proxy-a.local:8080".to_string(),
        no_proxy: "example.com".to_string(),
        mirror_proxy_protocol: false,
    };
    let changed = NetworkSettings {
        proxy_enabled: true,
        proxy: "http://proxy-b.local:8080".to_string(),
        no_proxy: "example.com".to_string(),
        mirror_proxy_protocol: false,
    };

    assert!(!network_settings_changed_since(None, &changed));
    assert!(!network_settings_changed_since(Some(&baseline), &baseline));
    assert!(network_settings_changed_since(Some(&baseline), &changed));
    assert!(!network_settings_changed_since(Some(&baseline), &baseline));
}

#[test]
fn helix_drawer_is_workspace_scoped() {
    let workspace = WorkspaceViewData {
        nmk_settings: Default::default(),
        nmk_ledger: gsdv_core::nmk_ledger::LedgerFile::load(Path::new("/nonexistent/gsdv-test")),
        outline_panel_collapsed: false,
        focused: false,
        helix_work_dir: None,
        agent_rows: test_agent_rows(),
        agent_focus: Some(crate::workspace::data::AgentFocusViewData {
            row_index: 0,
            column_index: 0,
        }),
        name: "demo".to_string(),
        path: PathBuf::from("/tmp/demo"),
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
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });
    app.ctl.set_layer(LayerKind::Helix, Some(AppLayer::Helix));

    assert!(app.ctl.helix_drawer_is_open());
}

#[test]
fn helix_toggle_closes_drawer() {
    let workspace = WorkspaceViewData {
        nmk_settings: Default::default(),
        nmk_ledger: gsdv_core::nmk_ledger::LedgerFile::load(Path::new("/nonexistent/gsdv-test")),
        outline_panel_collapsed: false,
        focused: false,
        helix_work_dir: None,
        agent_rows: test_agent_rows(),
        agent_focus: Some(crate::workspace::data::AgentFocusViewData {
            row_index: 0,
            column_index: 0,
        }),
        name: "demo".to_string(),
        path: PathBuf::from("/tmp/demo"),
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
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    });
    app.ctl.set_layer(LayerKind::Helix, Some(AppLayer::Helix));

    app.toggle_helix_drawer();

    assert!(!app.ctl.helix_drawer_is_open());
}

/// 校验各 terminal surface 使用自己的启动中提示。
#[test]
fn terminal_pending_message_matches_surface_kind() {
    assert_eq!(
        super::app_terminal_ui::terminal_pending_message_for_kind(TerminalSurfaceKind::Agent),
        "Starting Agent terminal..."
    );
    assert_eq!(
        super::app_terminal_ui::terminal_pending_message_for_kind(TerminalSurfaceKind::Workspace),
        "Starting workspace terminal..."
    );
    assert_eq!(
        super::app_terminal_ui::terminal_pending_message_for_kind(TerminalSurfaceKind::Helix),
        "Starting Helix..."
    );
}

/// 校验 Helix 失败时不会复用 Codex/shell 的排查文案。
#[test]
fn terminal_error_hint_matches_surface_kind() {
    assert_eq!(
        super::app_terminal_ui::terminal_error_hint_for_kind(TerminalSurfaceKind::Agent),
        "Check that the configured shell or Codex command is available."
    );
    assert_eq!(
        super::app_terminal_ui::terminal_error_hint_for_kind(TerminalSurfaceKind::Workspace),
        "Check that the configured shell is available."
    );
    assert_eq!(
        super::app_terminal_ui::terminal_error_hint_for_kind(TerminalSurfaceKind::Helix),
        "Check that the Helix executable `hx` is available."
    );
}

/// 大图的场景（布局 + 细分）走后台：`BuildScene` 命令标记进行中，`ChartSceneReady` 只换入；
/// 失败结果清掉进行中的标记，过期 / 别的块的结果丢弃。
#[test]
fn markdown_chart_scene_builds_in_background_and_is_accepted() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    let ctx = egui::Context::default();
    ctx.run_ui(egui::RawInput::default(), |_| {})
        .textures_delta
        .clear();
    let spec = r#"{"type":"line","data":[{"x":1,"y":2},{"x":2,"y":4}],"encode":{"x":"x","y":"y"}}"#;
    let text = format!("```chart\n{spec}\n```\n");
    app.ctl.workspace.slots[0].document.text = text.clone();
    app.handle_app_event(
        &ctx,
        AppEvent::MarkdownParsed {
            ws: app.ctl.workspace.slots[0].id,
            source_hash: markdown_text_hash(&text),
            outline_entries: Vec::new(),
            preview_blocks: markdown_preview::parse(&text),
        },
    );
    let id = app
        .docs
        .entry(app.ctl.workspace.slots[0].id)
        .or_default()
        .markdown_charts
        .ids()[0];
    let background: std::sync::Arc<str> = std::sync::Arc::from("#ffffff");
    app.docs
        .entry(app.ctl.workspace.slots[0].id)
        .or_default()
        .markdown_charts
        .begin_prepare(id, &background);
    app.handle_app_event(
        &ctx,
        AppEvent::MarkdownChartPrepared {
            workspace: app.ctl.workspace.slots[0].data.path.clone(),
            id,
            background: background.clone(),
            result: markdown_chart::PreparedChart::build(spec, &background),
            deps: Vec::new(),
        },
    );
    let job = |app: &mut GsdvGuiApp| {
        let chart = app
            .docs
            .entry(app.ctl.workspace.slots[0].id)
            .or_default()
            .markdown_charts
            .chart_mut(id)
            .unwrap();
        chart
            .scene_job(
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0)),
                &termchart::ChartState::default(),
                1.0,
                std::time::Instant::now(),
            )
            .expect("stale scene")
    };
    let first = job(&mut app);
    let owner = markdown_chart::ChartSceneOwner::Markdown {
        workspace: app.ctl.workspace.slots[0].data.path.clone(),
        id,
    };
    app.handle_app_event(
        &ctx,
        AppEvent::MarkdownChartCommand {
            ws: app.ctl.workspace.slots[0].id,
            id,
            command: markdown_chart::MarkdownChartCommand::BuildScene(Box::new(first.clone())),
        },
    );
    let chart = app
        .docs
        .entry(app.ctl.workspace.slots[0].id)
        .or_default()
        .markdown_charts
        .chart_mut(id)
        .unwrap();
    assert!(chart.is_building(), "BuildScene marks the build in flight");
    assert!(chart.scene().is_none());

    // 失败：清掉进行中的标记（下一帧重新请求）。
    app.handle_app_event(
        &ctx,
        AppEvent::ChartSceneReady {
            owner: owner.clone(),
            generation: first.generation(),
            scene: None,
        },
    );
    assert!(
        !app.docs
            .entry(app.ctl.workspace.slots[0].id)
            .or_default()
            .markdown_charts
            .chart_mut(id)
            .unwrap()
            .is_building()
    );

    let second = job(&mut app);
    app.handle_app_event(
        &ctx,
        AppEvent::MarkdownChartCommand {
            ws: app.ctl.workspace.slots[0].id,
            id,
            command: markdown_chart::MarkdownChartCommand::BuildScene(Box::new(second.clone())),
        },
    );
    let generation = second.generation();
    let built = Box::new(second.build(&ctx));
    // 别的块的结果：丢弃。
    app.handle_app_event(
        &ctx,
        AppEvent::ChartSceneReady {
            owner: markdown_chart::ChartSceneOwner::Markdown {
                workspace: app.ctl.workspace.slots[0].data.path.clone(),
                id: id ^ 1,
            },
            generation,
            scene: Some(Box::new(first.build(&ctx))),
        },
    );
    assert!(
        app.docs
            .entry(app.ctl.workspace.slots[0].id)
            .or_default()
            .markdown_charts
            .chart_mut(id)
            .unwrap()
            .scene()
            .is_none()
    );
    app.handle_app_event(
        &ctx,
        AppEvent::ChartSceneReady {
            owner,
            generation,
            scene: Some(built),
        },
    );
    let chart = app
        .docs
        .entry(app.ctl.workspace.slots[0].id)
        .or_default()
        .markdown_charts
        .chart_mut(id)
        .unwrap();
    assert!(!chart.is_building());
    assert_eq!(chart.scene().unwrap().generation, generation);
    assert_eq!(chart.plan().unwrap().size, egui::vec2(400.0, 300.0));
}

/// 验证 ```chart 块的事件流：解析同步 -> Prepare 派发 -> 结果合并 -> 源码视图，且都让预览重新测量。
#[test]
fn markdown_chart_events_sync_prepare_and_merge_results() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    let ctx = egui::Context::default();
    let spec = r#"{"type":"line","data":[{"x":1,"y":2}],"encode":{"x":"x","y":"y"}}"#;
    let text = format!("# Chart\n\n```chart\n{spec}\n```\n");
    app.ctl.workspace.slots[0].document.text = text.clone();
    app.handle_app_event(
        &ctx,
        AppEvent::MarkdownParsed {
            ws: app.ctl.workspace.slots[0].id,
            source_hash: markdown_text_hash(&text),
            outline_entries: Vec::new(),
            preview_blocks: markdown_preview::parse(&text),
        },
    );
    let id = app
        .docs
        .entry(app.ctl.workspace.slots[0].id)
        .or_default()
        .markdown_charts
        .ids()[0];
    let entry = app
        .docs
        .entry(app.ctl.workspace.slots[0].id)
        .or_default()
        .markdown_charts
        .entry(id)
        .unwrap();
    assert!(!entry.is_ready());

    let background: std::sync::Arc<str> = std::sync::Arc::from("#ffffff");
    app.handle_app_event(
        &ctx,
        AppEvent::MarkdownChartCommand {
            ws: app.ctl.workspace.slots[0].id,
            id,
            command: markdown_chart::MarkdownChartCommand::Prepare {
                background: background.clone(),
            },
        },
    );
    assert!(
        app.docs
            .entry(app.ctl.workspace.slots[0].id)
            .or_default()
            .markdown_charts
            .begin_prepare(id, &background)
            .is_none(),
        "Prepare handler must mark the block as requested"
    );

    app.docs
        .entry(app.ctl.workspace.slots[0].id)
        .or_default()
        .markdown_preview_metrics = Some(Default::default());
    app.handle_app_event(
        &ctx,
        AppEvent::MarkdownChartPrepared {
            workspace: app.ctl.workspace.slots[0].data.path.clone(),
            id,
            background: background.clone(),
            result: markdown_chart::PreparedChart::build(spec, &background),
            deps: Vec::new(),
        },
    );
    assert!(
        app.docs
            .entry(app.ctl.workspace.slots[0].id)
            .or_default()
            .markdown_charts
            .entry(id)
            .unwrap()
            .is_ready()
    );
    assert!(
        app.docs
            .entry(app.ctl.workspace.slots[0].id)
            .or_default()
            .markdown_preview_metrics
            .is_none()
    );

    // 结果到了别的文档序号或已消失的块：丢弃，不影响当前文档。
    app.docs
        .entry(app.ctl.workspace.slots[0].id)
        .or_default()
        .markdown_preview_metrics = Some(Default::default());
    app.handle_app_event(
        &ctx,
        AppEvent::MarkdownChartPrepared {
            workspace: app.ctl.workspace.slots[0].data.path.clone(),
            id: id ^ 1,
            background: background.clone(),
            result: Err("stale".to_string()),
            deps: Vec::new(),
        },
    );
    assert!(
        app.docs
            .entry(app.ctl.workspace.slots[0].id)
            .or_default()
            .markdown_preview_metrics
            .is_some()
    );

    // 只改其他段落：块标识不变，已 prepare 的结果保留。
    let edited = text.replace("# Chart", "# Edited chart");
    app.ctl.workspace.slots[0].document.text = edited.clone();
    app.handle_app_event(
        &ctx,
        AppEvent::MarkdownParsed {
            ws: app.ctl.workspace.slots[0].id,
            source_hash: markdown_text_hash(&edited),
            outline_entries: Vec::new(),
            preview_blocks: markdown_preview::parse(&edited),
        },
    );
    assert_eq!(
        app.docs
            .entry(app.ctl.workspace.slots[0].id)
            .or_default()
            .markdown_charts
            .ids(),
        &[id]
    );
    assert!(
        app.docs
            .entry(app.ctl.workspace.slots[0].id)
            .or_default()
            .markdown_charts
            .entry(id)
            .unwrap()
            .is_ready()
    );
}

/// Live Panel 测试复用的 workspace。
pub(super) fn test_workspace_for_live_panel() -> WorkspaceViewData {
    test_workspace()
}

#[test]
fn document_dirty_state_is_cached_and_tracks_edits() {
    let mut document = DocumentState {
        path: Some(PathBuf::from("/tmp/doc.md")),
        text: "abc".to_string(),
        saved_text: "abc".to_string(),
        ..DocumentState::default()
    };
    assert!(!document.is_dirty());
    // 长度变化：缓存键变化，不需要显式失效。
    document.text.push('d');
    assert!(document.is_dirty());
    document.text.pop();
    document.invalidate_dirty();
    assert!(!document.is_dirty());
    // 同长度原地改动：编辑器路径显式失效后才看得到。
    document.text.replace_range(0..1, "x");
    document.invalidate_dirty();
    assert!(document.is_dirty());
    document.path = None;
    assert!(!document.is_dirty());
}

/// 关闭 workspace：面板、连接与 md 轮询一起清掉；按路径路由的异步结果不会落到移位后的文档上。
#[test]
fn closing_workspace_drops_its_panels_and_reroutes_async_results_by_path() {
    use crate::workspace::panel::client::PanelHello;
    use crate::workspace::panel::host::{PanelAppEvent, scope_value};
    let mut left = test_workspace();
    left.name = "left".to_string();
    left.path = PathBuf::from("/tmp/left");
    let mut right = test_workspace();
    right.name = "right".to_string();
    right.path = PathBuf::from("/tmp/right");
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![left, right],
        rail_collapsed: false,
    });
    let scope = scope_value(Path::new("/tmp/left"), "agent:1");
    app.ctl.handle_panel_event(PanelAppEvent::Connected {
        conn: 1,
        hello: PanelHello {
            scope: Some(scope),
            panel: "plan".into(),
            producer: "watch".into(),
            oneshot: false,
            cwd: Some("/tmp/left".into()),
            ack: false,
        },
    });
    app.ctl.handle_panel_event(PanelAppEvent::Batch {
        conn: 1,
        events: vec![crate::workspace::panel::protocol::parse_event(
            &serde_json::json!(
                {"op": "layout", "blocks": [{"id": "m", "type": "md", "file": "plan.md"}]}
            ),
        )],
    });
    assert!(app.ctl.panels.workspace(Path::new("/tmp/left")).is_some());
    assert_eq!(app.ctl.panel_files.len(), 1);

    let left = app.ctl.workspace.slots[0].id;
    app.ctl.close_workspace_done(left, Ok(()));
    app.apply_effects(&egui::Context::default());
    assert!(app.ctl.panels.workspace(Path::new("/tmp/left")).is_none());
    assert!(app.ctl.panel_files.is_empty());
    assert_eq!(app.workspace_document_index(Path::new("/tmp/left")), None);
    assert_eq!(
        app.workspace_document_index(Path::new("/tmp/right")),
        Some(0)
    );
}

/// TUI 只在 render_dirty 时出帧：外部增删文件刷新 outline 后必须标脏，不能等下一次按键。
#[test]
fn outline_refresh_result_marks_render_dirty() {
    let ctx = egui::Context::default();
    let mut app = GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
    });
    app.ctl.render_dirty = false;
    let workspace_path = app.ctl.workspace.slots[0].data.path.clone();
    app.handle_app_event(
        &ctx,
        AppEvent::Workspace(WorkspaceEvent::WorkspaceOutlineRefreshed {
            ws: app.ctl.workspace.slots[0].id,
            workspace_path,
            outline: Vec::new(),
            selected_file: None,
        }),
    );
    assert!(app.ctl.render_dirty);
}

/// Verifies headings inside report-layout columns stay in the outline, in document order,
/// and that each outline entry gets a rendered jump offset.
#[test]
fn markdown_outline_includes_headings_inside_layout_columns() {
    let markdown = include_str!("../../../../examples/report-layout.md");
    let entries = markdown_outline_entries(markdown);
    let titles: Vec<&str> = entries.iter().map(|entry| entry.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Weekly service report",
            "Latency",
            "What changed",
            "Capacity",
            "Notes"
        ]
    );

    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1400.0, 4000.0),
        )),
        ..Default::default()
    };
    ctx.run_ui(input.clone(), |_| {}).textures_delta.clear();
    let blocks = crate::workspace::markdown_preview::parse(markdown);
    let mut offsets = Vec::new();
    let mut output = ctx.run_ui(input, |ui| {
        offsets = crate::workspace::markdown_preview::render_blocks_with_heading_offsets(
            ui,
            &blocks,
            1200.0,
            theme::ThemeMode::Light,
        );
    });
    output.textures_delta.clear();
    assert_eq!(offsets.len(), entries.len(), "{offsets:?}");
    assert!(
        offsets.windows(2).all(|pair| pair[0] < pair[1]),
        "{offsets:?}"
    );
}

#[path = "markdown_editor_e2e_test.rs"]
mod markdown_editor_e2e;

#[path = "router_e2e_test.rs"]
mod router_e2e;

#[path = "overlay_e2e_test.rs"]
mod overlay_e2e;
