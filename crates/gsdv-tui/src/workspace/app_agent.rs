//! Agent、主题切换和 terminal-backed session 重启业务。
//!
//! 本模块管理 agent slot 会话、主题切换后的重启，以及代理设置变化后的
//! 已打开终端重启。

use super::*;

pub(super) use shared::agent::*;
