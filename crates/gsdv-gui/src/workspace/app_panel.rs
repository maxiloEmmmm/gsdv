//! Live Panel 事件合并与后台工作派发（TUI / GUI 共用）。

use super::*;
use crate::workspace::panel::model::WorkspacePanels;

#[cfg(test)]
#[path = "app_panel_test.rs"]
mod app_panel_test;

pub(super) use shared::panel_actions::*;
