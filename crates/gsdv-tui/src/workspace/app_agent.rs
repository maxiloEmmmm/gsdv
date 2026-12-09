//! Agent、主题切换和 terminal-backed session 重启业务。
//!
//! 本模块管理 agent slot 会话、主题切换后的重启，以及代理设置变化后的
//! 已打开终端重启。

use super::*;

impl WorkspaceApp {
    /// 立即停止 Agent 进程，同时保留 tab、配置和 session id。
    ///
    /// 适用场景：用户点击 tab 右键菜单。示例：running -> stopped panel。
    pub(super) fn stop_agent_slot(&mut self, index: usize, slot: AgentSlotId) {
        if !self.agent_slot_exists(index, &slot) {
            return;
        }
        self.mark_agent_slot_idle_after_terminal_exit(index, &slot);
        if let Some(hosts) = self
            .common
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
        {
            let host_slot = hosts.agents.entry(slot.clone()).or_default();
            host_slot.manually_stopped = true;
            host_slot.error = None;
            if let Some(mut host) = host_slot.host.take() {
                host.stop_process();
            }
        }
        self.sync_spotlight_slot_stop_order(index, &slot);
        if let Some(states) = self
            .common
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.busy_watchdogs)
        {
            states.remove(&slot);
        }
        self.request_app_repaint();
    }
}

pub(super) use shared::agent::*;
