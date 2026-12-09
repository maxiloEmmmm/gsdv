use crate::data::*;
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotificationReturnContext {
    /// Workspace that was on screen when the notifications opened.
    pub workspace: crate::workspace::controller::WorkspaceId,
    pub center_mode: CenterMode,
    pub previous_center_mode: CenterMode,
    pub workspace_terminal_open: bool,
    pub helix_open: bool,
}

/// 通知内容与滚动状态。例如收到脚本输出后将日志滚到末尾。
#[derive(Default)]
pub struct NotificationCenter {
    /// 只保存最近的通知行。
    pub lines: VecDeque<String>,
    /// 下次绘制时将最新通知滚入视野。
    pub scroll_to_bottom: bool,
}

impl NotificationCenter {
    pub fn clear(&mut self) {
        self.lines.clear();
        self.scroll_to_bottom = true;
    }

    pub fn push_line(&mut self, line: impl Into<String>) {
        self.lines.push_back(line.into());
        while self.lines.len() > NOTIFICATION_MAX_LINES {
            self.lines.pop_front();
        }
        self.scroll_to_bottom = true;
    }
}
pub const NOTIFICATION_MAX_LINES: usize = 2000;
