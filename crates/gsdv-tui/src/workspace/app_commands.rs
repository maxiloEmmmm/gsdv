//! 输入命令 dispatch 和 route 切换 glue。
//!
//! 本模块把 input runtime 产出的 UI 命令路由到业务 owner；
//! 它只做轻量状态切换或派发后台任务。

use super::*;
