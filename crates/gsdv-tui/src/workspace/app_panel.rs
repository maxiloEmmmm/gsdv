//! Live Panel 事件合并与后台工作派发（TUI / GUI 共用）。

use super::*;
use crate::workspace::panel::host::PanelAppEvent;
use crate::workspace::panel::model::{PanelWork, WorkspacePanels};

impl WorkspaceApp {
    /// Reconcile the current panel with its workspace's stack entry. Stream updates preserve its ID.
    pub(super) fn sync_live_panel_overlay(&mut self) {
        let route = self.common.router.current();
        let available = route.page.is_some() || (!route.spotlight);
        let next = self
            .active_workspace_panels()
            .and_then(WorkspacePanels::visible)
            .filter(|panel| available && self.common.panel_modal_fit.is_modal(panel.layout()))
            .map(|panel| panel.id.as_str());
        let old = match self.layer(LayerKind::LivePanel) {
            Some(AppLayer::LivePanel(id)) => Some(id.as_str()),
            _ => None,
        };
        if old != next {
            let layer = next.map(|id| AppLayer::LivePanel(id.to_owned()));
            self.set_layer(LayerKind::LivePanel, layer);
            self.common.render_dirty = true;
        }
    }
}

impl WorkspaceApp {
    /// 运行中且可见的面板每秒刷新一次时长。
    pub(super) fn next_live_panel_tick_delay(&self) -> Option<Duration> {
        let workspace = self.current_workspace()?;
        self.common
            .panels
            .has_running_visible(&workspace.path)
            .then_some(Duration::from_secs(1))
    }
}

pub(super) use shared::panel_actions::*;
