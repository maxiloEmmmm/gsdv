//! Live Panel：agent 从外部打开面板、放内容并实时更新（见 docs/live-panel-design.md）。
//!
//! - [`protocol`]：事件协议类型与解析（CLI / TUI / GUI 共用）。

pub(crate) mod ack;
pub(crate) mod cli;
pub(crate) mod client;
pub(crate) mod host;
pub(crate) mod model;
pub(crate) mod protocol;
pub(crate) mod sync;
pub(crate) mod watch;
