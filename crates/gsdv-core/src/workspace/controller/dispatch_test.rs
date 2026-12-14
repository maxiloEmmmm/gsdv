use super::*;

/// 没有工作区的控制器，事件投递丢弃，测试专用。
///
/// 例：`controller()` -> `render_dirty == true`（首帧待画）。
fn controller() -> WorkspaceController {
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("runtime"),
    );
    WorkspaceController::new(
        InitialGuiData {
            active_workspace: 0,
            workspaces: Vec::new(),
            rail_collapsed: false,
            focus_filter_enabled: false,
            spotlight_agents: BTreeMap::new(),
            spotlight_rank_mode: false,
            store_error: None,
        },
        crate::agent::AgentLaunchConfig::default(),
        ThemeMode::Light,
        runtime,
        AppEventSender(Arc::new(|_| Ok(()))),
        LayerMask::of(&[]),
    )
}

/// 终端输出只留 damage 提示；其它 workspace 事件都标记重绘。
#[test]
fn workspace_event_marks_render_dirty_except_terminal_output() {
    let mut ctl = controller();
    ctl.render_dirty = false;
    let output = TerminalRuntimeEvent {
        id: 7,
        kind: TerminalRuntimeEventKind::Output,
    };
    ctl.handle_workspace_event(AppEvent::TerminalRuntime(output));
    assert!(!ctl.render_dirty, "PTY output alone does not redraw");
    assert!(ctl.terminal_output_pending);

    ctl.terminal_output_pending = false;
    let changed = TerminalRuntimeEvent {
        id: 7,
        kind: TerminalRuntimeEventKind::StateChanged,
    };
    ctl.handle_workspace_event(AppEvent::TerminalRuntime(changed));
    assert!(ctl.render_dirty, "a title or exit change redraws");
    assert!(!ctl.terminal_output_pending);

    ctl.render_dirty = false;
    ctl.handle_workspace_event(AppEvent::ProcessPomodoroState);
    assert!(ctl.render_dirty, "any other workspace event redraws");
}
