//! TUI 右键菜单树和二级菜单渲染。

use super::*;

/// 构造直接动作菜单项。
///
/// 适用场景：重复菜单声明。示例：Stop -> Queue。
pub(super) fn menu_queue(label: &str, action: TuiAppAction) -> MenuItem {
    MenuItem {
        label: label.to_string(),
        action: Some(MenuAction::Queue(action)),
    }
}

/// 构造危险动作确认菜单项。
///
/// 适用场景：关闭和重启。示例：Close row -> Confirm。
pub(super) fn menu_confirm(label: &str, message: &str, action: TuiAppAction) -> MenuItem {
    MenuItem {
        label: label.to_string(),
        action: Some(MenuAction::Confirm {
            message: message.to_string(),
            action,
        }),
    }
}

/// 构造一个保持父菜单可见的二级菜单入口。
///
/// 适用场景：专注等级、Effort、Fast mode 等分类。示例：`Effort -> [low, high]`。
pub(super) fn menu_submenu(label: &str, icon: quick_icons::Icon, items: Vec<MenuItem>) -> MenuItem {
    MenuItem {
        label: label.to_string(),
        action: Some(MenuAction::Submenu { icon, items }),
    }
}

/// Copy session ID for an Agent slot or NMK node: the id gsdv recorded for it goes out through
/// OSC 52; without one the dimmed "(after chat)" entry (rule shared with the GUI in gsdv-core).
///
/// Example: main Agent with session `s-42` -> "Copy session ID" -> copies `s-42` and toasts
/// "Session ID copied"; a node without a session -> disabled "Copy session ID (after chat)".
pub(super) fn copy_session_menu(
    owner: &AgentMenuOwner,
    app: &WorkspaceApp,
    kind: Option<AgentKind>,
) -> MenuItem {
    let session = match owner {
        AgentMenuOwner::Slot(target) => app
            .ctl
            .agent_slot_session_id(target.workspace_index, &target.slot),
        AgentMenuOwner::Node(path, id) => kind.and_then(|kind| {
            app.ctl
                .workspace
                .slots
                .iter()
                .find(|slot| slot.data.path == *path)
                .and_then(|slot| slot.data.nmk.session(id, kind))
        }),
    };
    let entry = gsdv_core::workspace::model::copy_session_entry(app.ctl.app_language, session);
    MenuItem {
        label: entry.label.to_string(),
        action: Some(match entry.session_id {
            Some(text) => MenuAction::CopyText {
                text,
                notice: "Session ID copied",
            },
            None => MenuAction::Unavailable {
                icon: quick_icons::COPY,
            },
        }),
    }
}

/// 构造菜单分隔线，键盘导航会自动跳过。
///
/// 适用场景：把进程、配置和布局动作分组。示例：两个动作组之间 -> 不可选横线。
pub(super) fn menu_separator() -> MenuItem {
    MenuItem {
        label: String::new(),
        action: None,
    }
}
