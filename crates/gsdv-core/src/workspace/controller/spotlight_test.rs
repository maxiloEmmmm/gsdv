use super::*;
use crate::data::data_test::ENV_LOCK;

/// 两个工作区（各自 main Agent 都加入 Spotlight、都 Busy），停在工作区 0 的 Spotlight 等级模式。
///
/// 例：`rank_controller()` -> (控制器, 工作区 1 的 main agent_id)。
fn rank_controller() -> (WorkspaceController, String) {
    let root = std::env::temp_dir().join(format!("gsdv-spotlight-rank-{}", std::process::id()));
    // SAFETY: ENV_LOCK is held by the caller; only store-path readers share this variable.
    unsafe {
        std::env::set_var("GSDV_STORE_PATH", root.join("store.json"));
    }
    let mut workspaces = Vec::new();
    for name in ["a", "b"] {
        let path = root.join(name);
        std::fs::create_dir_all(&path).unwrap();
        let mut workspace = crate::data::new_workspace(path, AgentKind::Codex);
        workspace.activity = WorkspaceActivity::Busy;
        workspaces.push(workspace);
    }
    let spotlight_agents = workspaces
        .iter()
        .map(|workspace| (workspace.agent_id.clone(), 2))
        .collect();
    let leader = workspaces[1].agent_id.clone();
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("runtime"),
    );
    let mut ctl = WorkspaceController::new(
        InitialGuiData {
            active_workspace: 0,
            workspaces,
            rail_collapsed: false,
            focus_filter_enabled: false,
            spotlight_agents,
            spotlight_rank_mode: true,
            store_error: None,
        },
        crate::agent::AgentLaunchConfig::default(),
        ThemeMode::Light,
        runtime,
        AppEventSender(Arc::new(|_| Ok(()))),
        LayerMask::of(&[]),
    );
    ctl.set_spotlight_route(true);
    (ctl, leader)
}

/// 等级模式下首位变化：core 把焦点移到新首位，且不写路由历史（Back 不会回到跟随前的位置）。
#[test]
fn rank_leader_change_moves_focus_without_history() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut ctl, leader) = rank_controller();
    assert_eq!(ctl.active_workspace(), 0);
    assert!(!ctl.router.can_back());

    // 工作区 1 的 Agent 停下来：它成为首位。
    ctl.workspace.slots[1].data.activity = WorkspaceActivity::Idle;
    ctl.sync_spotlight_hook_activity(&leader, WorkspaceActivity::Idle);

    assert_eq!(ctl.active_workspace(), 1, "focus follows the new leader");
    assert_eq!(ctl.active_agent_slot(), AgentSlotId::Main);
    assert!(ctl.router.current().spotlight);
    assert!(!ctl.router.can_back(), "rank-follow adds no history entry");
    unsafe {
        std::env::remove_var("GSDV_STORE_PATH");
    }
}
