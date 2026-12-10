use super::*;
/// Full-screen page of the terminal frontend; the desktop frontend never sets one.
///
/// 适用场景：TUI 底栏在 Agent、Workflow 与 workspace terminal 间切换。示例：F2 -> `Workflow`。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    /// 多 Agent 主视图。
    #[default]
    Agents,
    /// 只读 Workflow 浏览器。
    Workflow,
    /// Finder 风格的 Markdown 目录浏览器。
    Directory,
    /// 当前 workspace 的交互式 terminal。
    Terminal,
    /// 当前 workspace 的嵌入式 Helix。
    Helix,
}
/// A workspace history entry retaining its native location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppRoute {
    /// Workspace shown by this entry; [`NO_WORKSPACE`] before any workspace opens.
    pub workspace: WorkspaceId,
    /// Center view of the workspace, e.g. Editor.
    pub mode: CenterMode,
    /// Whether the spotlight surface covers the workspace.
    pub spotlight: bool,
    /// Terminal page of this entry; `None` in the desktop frontend and before the first TUI page.
    pub page: Option<Page>,
}
impl AppRoute {
    /// Route to a workspace's last page. Example: entry 1 left in Editor -> `{ ws1, Editor }`.
    pub fn remembered(index: usize, slots: &[WorkspaceSlot]) -> Self {
        Self {
            workspace: slots.get(index).map_or(NO_WORKSPACE, |slot| slot.id),
            mode: slots
                .get(index)
                .map_or(CenterMode::Agent, |slot| slot.data.center_mode),
            spotlight: false,
            page: None,
        }
    }
    /// Center view of this entry. Example: `{ ws1, Editor }` -> Editor.
    pub fn center_mode(&self) -> CenterMode {
        self.mode
    }
}
