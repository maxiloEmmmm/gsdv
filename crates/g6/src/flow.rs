//! 边流动：G6 官方示例的 `ant-line` 边类型与 gsdv 扩展的样式键 `flow`（[`Flow`]，长度单位 px）。
//!
//! - `edge.type: "ant-line"`（官方示例里自定义的边）：直线 + 虚线（`lineDash`，默认 `[10, 10]`）+ 流动。示例的
//!   动画是 `lineDashOffset: -20 → 0`、500 ms 一轮，即 20 px / 0.5 s = 40 px/s。
//! - 样式键 `flow`（数据 `style`、选项 `edge.style`、状态样式都能写，按 G6 的样式合并规则）：`true`（40 px/s）、
//!   数字（px/s，负数反向，0 不流动）、`{ speed, dash }`、`false`（关掉，`ant-line` 也不流）。虚线没写时取
//!   `lineDash`，再没有是 `[10, 10]`。
//! - 方向：gsdv 统一"正速度 = source → target"。官方 `ant-line` 的偏移从 -20 增到 0，按 Canvas / SVG 的
//!   `lineDashOffset` 语义虚线是朝路径起点（source）退的；这里有意让 `ant-line` 从 source 流向 target
//!   （与箭头方向一致），要反向写 `flow: -40`。
//!
//! 示例：`{type: "ant-line"}` -> `Flow { dash: [10, 10], speed: 40 }`；`{flow: -20, lineDash: [4, 2]}` ->
//! `Flow { dash: [4, 2], speed: -20 }`。

use crate::node::warn_style;
use crate::style::Ctx;
use crate::theme::Kind;
use crate::value::num;
use serde_json::{Map, Value};
use vizshape::motion::Flow;

/// 官方示例的流动边类型名。
pub const ANT_LINE: &str = "ant-line";

/// `ant-line` / `flow: true` 的速度（px/s）：示例 500 ms 走 20 px。
const SPEED: f32 = 40.0;

/// 默认虚线（px）：示例的 `lineDash: [10, 10]`。
const DASH: [f32; 2] = [10.0, 10.0];

/// 速度上限（px/s，不可信输入）。
const MAX_SPEED: f64 = 10_000.0;

/// 虚线段的范围（px）。
const DASH_RANGE: (f64, f64) = (0.5, 1_000.0);

/// 一条边的流动：`ty` 是边类型，`m` 是合并后的样式；不流动时 `None`。
///
/// 示例：`ty = "line"`、`{flow: true}` -> `Some(Flow { dash: [10, 10], speed: 40 })`；`ty = "ant-line"`、
/// `{flow: false}` -> `None`；`{flow: {speed: 80, dash: 6}}` -> `Some(Flow { dash: [6, 6], speed: 80 })`。
pub fn flow(ctx: &mut Ctx, ty: &str, m: &Map<String, Value>) -> Option<Flow> {
    let dash = m.get("lineDash").and_then(dash).unwrap_or(DASH);
    let base = (ty == ANT_LINE).then_some(Flow { dash, speed: SPEED });
    match m.get("flow") {
        None | Some(Value::Null) => base,
        Some(Value::Bool(false)) => None,
        Some(Value::Bool(true)) => Some(Flow { dash, speed: SPEED }),
        Some(v @ Value::Number(_)) => {
            let speed = num(v).filter(|s| *s != 0.0)?;
            Some(Flow {
                dash,
                speed: speed.clamp(-MAX_SPEED, MAX_SPEED) as f32,
            })
        }
        Some(Value::Object(o)) => {
            let speed = o
                .get("speed")
                .and_then(num)
                .map_or(SPEED, |s| s.clamp(-MAX_SPEED, MAX_SPEED) as f32);
            let custom = o.get("dash").and_then(self::dash);
            for k in o.keys().filter(|k| !matches!(k.as_str(), "speed" | "dash")) {
                let message = format!("edge style `flow.{k}` is unknown; ignored");
                warn_style(ctx, Kind::Edge, "flow", message);
            }
            (speed != 0.0).then_some(Flow {
                dash: custom.unwrap_or(dash),
                speed,
            })
        }
        Some(other) => {
            let message = format!(
                "edge style `flow` {other} must be true, false, a speed or {{speed, dash}}; ignored"
            );
            warn_style(ctx, Kind::Edge, "flow", message);
            base
        }
    }
}

/// 虚线：正数 `n` → `[n, n]`；数组取前两个正数（只有一个时实空相同）；没有正数时 `None`。
///
/// 示例：`4` -> `[4, 4]`；`[10, 5, 2]` -> `[10, 5]`；`[3]` -> `[3, 3]`；`0` -> `None`。
fn dash(v: &Value) -> Option<[f32; 2]> {
    let fit = |x: f64| x.clamp(DASH_RANGE.0, DASH_RANGE.1) as f32;
    match v {
        Value::Array(a) => {
            let mut it = a.iter().filter_map(num).filter(|x| *x > 0.0);
            let on = fit(it.next()?);
            Some([on, it.next().map_or(on, fit)])
        }
        _ => num(v).filter(|x| *x > 0.0).map(|x| [fit(x), fit(x)]),
    }
}

#[cfg(test)]
#[path = "flow_test.rs"]
mod tests;
