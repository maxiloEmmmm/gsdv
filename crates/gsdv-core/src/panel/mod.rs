//! Live Panel：agent 从外部打开面板、放内容并实时更新（见 docs/live-panel-design.md）。
//!
//! - [`protocol`]：事件协议类型与解析（CLI / TUI / GUI 共用）。

pub mod ack;
pub mod canvas;
pub mod cli;
pub mod client;
pub mod doc_file;
pub mod figure;
pub mod host;
pub mod measure;
pub mod model;
pub mod protocol;
pub mod refs;
pub mod saved;
pub mod sync;
pub mod watch;
