use super::*;
use crate::workspace::data::{AgentColumnViewData, AgentFocusViewData};
use std::sync::Once;

/// 进程级隔离：临时 HOME / store，PATH 上的 `codex` 是回显桩（不碰用户的 ~/.gsdv、~/.codex）。
static SANDBOX: Once = Once::new();

/// 设置一次隔离环境。例：`sandbox()` -> `GSDV_STORE_PATH=/tmp/gsdv-tui-key-target-<pid>/store.json`。
fn sandbox() -> PathBuf {
    let root = std::env::temp_dir().join(format!("gsdv-tui-key-target-{}", std::process::id()));
    SANDBOX.call_once(|| {
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let codex = bin.join("codex");
        std::fs::write(&codex, "#!/bin/sh\nexec cat\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: set once before any app of this test binary exists; the other TUI unit tests
        // neither read these variables nor spawn processes.
        unsafe {
            std::env::set_var("HOME", root.join("home"));
            std::env::set_var("GSDV_STORE_PATH", root.join("store.json"));
            std::env::set_var("PATH", format!("{}:/usr/bin:/bin", bin.display()));
        }
    });
    root
}

/// 一个工作区、一行两列：第 0 列 main，第 1 列子 Agent `second`（加入 Spotlight）；焦点在第 1 列。
///
/// 例：`app_with_two_columns("normal")` -> (app, main 目标, second 目标)。
fn app_with_two_columns(tag: &str) -> (WorkspaceApp, AgentTarget, AgentTarget) {
    let root = sandbox();
    let path = root.join(tag);
    std::fs::create_dir_all(&path).unwrap();
    let mut workspace = data::new_workspace(path.clone(), AgentKind::Codex);
    let second = data::new_subagent(
        &path,
        "second".to_string(),
        AgentKind::Codex,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    );
    let slot = AgentSlotId::Subagent(second.id.clone());
    let spotlight = BTreeMap::from([(second.agent_id.clone(), 2)]);
    workspace.subagents.push(second);
    workspace.agent_rows[0].columns.push(AgentColumnViewData {
        id: "col-second".to_string(),
        tabs: vec![slot.to_column_slot()],
        active_slot: slot.to_column_slot(),
        width_weight: 1.0,
        collapsed: false,
    });
    workspace.agent_focus = Some(AgentFocusViewData {
        row_index: 0,
        column_index: 1,
    });
    let data = data::InitialGuiData {
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: spotlight,
        spotlight_rank_mode: false,
        store_error: None,
    };
    let mut app = WorkspaceApp::new(data, AgentLaunchConfig::default());
    app.set_tui_page(Page::Agents);
    let main = AgentTarget {
        workspace_index: 0,
        slot: AgentSlotId::Main,
    };
    let second = AgentTarget {
        workspace_index: 0,
        slot,
    };
    (app, main, second)
}

/// 普通网格：键盘目标就是 core `agent_focus` 指向的 pane；点击 pane 在本批内就改了 core 焦点。
#[test]
fn key_target_follows_agent_focus_and_click_applies_in_the_same_batch() {
    let (mut app, main, second) = app_with_two_columns("normal");
    let mut tui = TuiState::new(60, (120, 40), termframe::Capabilities::default());
    tui.visible_panes = tui.compute_pane_layout(&app).panes;
    assert_eq!(tui.visible_panes.len(), 2);
    assert_eq!(tui.key_target(&app), Some(second.clone()));

    app.ctl.set_agent_focus(0, 0, 0);
    assert_eq!(tui.key_target(&app), Some(main.clone()));

    // 点击第二列后、同一批里的下一个按键已经发给它（没有排队的 SelectAgent）。
    tui.apply_hit_action(
        HitAction::SelectAgent {
            target: second.clone(),
            row_index: 0,
            column_index: 1,
        },
        0,
        0,
        &mut app,
    );
    assert_eq!(tui.key_target(&app), Some(second.clone()));
    assert_eq!(app.ctl.active_agent_slot(), second.slot);
}

/// Spotlight：键盘目标是 core 当前 Agent（是成员时）；Alt+Down 换目标也经过 core。
#[test]
fn spotlight_key_target_is_the_core_agent_when_it_is_a_member() {
    let (mut app, _main, second) = app_with_two_columns("spotlight");
    let mut tui = TuiState::new(60, (120, 40), termframe::Capabilities::default());
    app.ctl.set_spotlight_route(true);
    assert_eq!(tui.key_target(&app), Some(second.clone()));

    // main 不是 Spotlight 成员：没有键盘目标。
    app.ctl.set_agent_focus(0, 0, 0);
    app.ctl.set_active_agent_slot(0, AgentSlotId::Main);
    assert_eq!(tui.key_target(&app), None);

    // Alt+Down 选中唯一成员，并经由 core 焦点成为键盘目标。
    tui.cycle_agent(&mut app, true);
    assert_eq!(tui.key_target(&app), Some(second.clone()));
    let layout = tui.compute_pane_layout(&app);
    assert_eq!(layout.panes.first().map(|pane| &pane.target), Some(&second));
}
