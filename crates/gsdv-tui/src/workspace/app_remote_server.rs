//! remote server listener 和 HTTP API 接入。
//!
//! HTTP handler 只能解析协议、投递 `AppEvent` 并等待结果；所有影响 GUI
//! 状态或 terminal host 的动作都必须回到 app event drain。

use super::*;
pub(super) use gsdv_core::workspace::remote::*;

pub(super) use shared::remote_server::*;
