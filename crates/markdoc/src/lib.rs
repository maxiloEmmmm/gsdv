//! 前端无关的 Markdown 文档规则：GUI（egui）与 TUI（termframe）共用同一份，保证两端解析一致。
//!
//! - [`options`]：pulldown-cmark 解析选项（唯一来源）。
//! - [`fence`]：围栏代码块的稳定标识与收集。
//! - [`events`]：对解析事件的修正（字段行保持分行、任务项序号）与任务标记字形。
//! - [`layout`]：报告布局（`:::: row` / `::: col` / `::: box`）的布局树与列宽分配。

#![warn(missing_docs)]

pub mod events;
pub mod fence;
pub mod layout;
pub mod options;
