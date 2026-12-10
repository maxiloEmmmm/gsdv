//! Workspace、route 和 agent slot 状态业务。
//!
//! 本模块只修改 app 内存状态并按需标记 store dirty；持久化写盘仍交给
//! store writer 合并处理。

use super::*;

pub(super) use shared::workspaces::*;
