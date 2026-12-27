//! 前端无关的 Markdown 文档规则：GUI（egui）与 TUI（termframe）共用同一份，保证两端解析一致。
//!
//! - [`parse`]：解析入口（唯一来源）：pulldown-cmark 选项加公式规则，所有消费者都从这里取事件。
//! - [`fence`]：围栏代码块的稳定标识与收集。
//! - [`events`]：对解析事件的修正（字段行保持分行、任务项序号）与任务标记字形。
//! - [`layout`]：报告布局（`:::: row` / `::: col` / `::: box`）的布局树与列宽分配。
//! - [`math`]：公式在终端里的占位文字。
//! - [`refs`]：文档里由 gsdv 打开的引用：别的 Markdown 文件与存下的面板。
//! - [`svg`]：```` ```svg ```` 围栏（画板）：识别。
//! - [`tikz`]：```` ```tikz ```` 围栏（TikZ 图块）：识别、交给 TeX 的源码。
//! - [`typst`]：```` ```typst ```` 围栏（Typst 块）：识别。
//! - [`track`]：修订标记（`<ins>` 插入、`<del>` 删除）的写法与识别。

#![warn(missing_docs)]

pub mod events;
pub mod fence;
pub mod layout;
pub mod math;
mod options;
pub mod parse;
pub mod refs;
pub mod svg;
pub mod tikz;
pub mod track;
pub mod typst;
