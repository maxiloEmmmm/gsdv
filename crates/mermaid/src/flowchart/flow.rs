//! 边流动的预设（mermaid 11 `e1@{ animate: true }` / `animation: fast | slow`）。
//!
//! mermaid 的样式（`styles.ts`）：`.edge-animation-fast` / `-slow` 都是 `stroke-dasharray: 9,5`、
//! `stroke-dashoffset: 900 → 0`，`linear infinite`，fast 20 s、slow 50 s。偏移从 900 减到 0，虚线沿路径
//! 从起点流向终点，速度 900 px / 20 s = 45 px/s、900 px / 50 s = 18 px/s。
//!
//! 示例：`preset("slow") -> Some(Flow { dash: [9, 5], speed: 18 })`；`preset("medium") -> None`。

use vizshape::motion::Flow;

/// `animate: true` 与 `animation: fast`。
pub(super) const FAST: Flow = Flow {
    dash: [9.0, 5.0],
    speed: 45.0,
};

/// `animation: slow`。
pub(super) const SLOW: Flow = Flow {
    dash: [9.0, 5.0],
    speed: 18.0,
};

/// `animation` 的值 → 流动；不认识返回 `None`（调用方警告）。
///
/// 示例：`preset("fast") -> Some(FAST)`；`preset("x") -> None`。
pub(super) fn preset(name: &str) -> Option<Flow> {
    match name {
        "fast" => Some(FAST),
        "slow" => Some(SLOW),
        _ => None,
    }
}
