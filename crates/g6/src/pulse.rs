//! 节点循环动效：G6 官方示例的 `breathing-circle` / `ripple-circle` 节点类型与 gsdv 扩展的样式键
//! `breathe` / `ripple`（[`Pulse`]，长度单位 px）。
//!
//! - `breathing-circle`：圆 + 光晕宽度在 0 和 20 之间往返（示例：halo `lineWidth 0 → 20`、1000 ms、`alternate`）。
//!   示例要配 `halo: true` 才有光晕；这里类型本身就呼吸。光晕色取 `haloStroke`，没写时用节点填充色。
//! - `ripple-circle`：圆 + 5 个圆环，各 5000 ms、依次错开 1000 ms（周期 / 环数）、外扩 25 px、透明度 0.5 → 0。
//! - 样式键（数据 `style`、选项 `node.style`、状态样式都能写）：`breathe: true | { period, width, color }`、
//!   `ripple: true | { period, rings, spread, color }`、`false` 关掉（类型自带的也关）；可以写在任何形状上。
//!
//! 示例：`{type: "ripple-circle"}` -> `[Ripple { period: 5000, rings: 5, spread: 25, color: None }]`；
//! `{breathe: {width: 8}}` -> `[Breathe { period: 1000, width: 8, color: None }]`。

use crate::color;
use crate::node::warn_style;
use crate::style::Ctx;
use crate::theme::Kind;
use crate::value::{num, text};
use serde_json::{Map, Value};
use vizshape::motion::Pulse;
use vizshape::style::Rgb;

/// 官方示例的呼吸节点类型名。
pub const BREATHING_CIRCLE: &str = "breathing-circle";

/// 官方示例的涟漪节点类型名。
pub const RIPPLE_CIRCLE: &str = "ripple-circle";

/// `breathing-circle` 的默认：1000 ms 单程、最大宽 20 px。
const BREATHE: (f32, f32) = (1_000.0, 20.0);

/// `ripple-circle` 的默认：每环 5000 ms、5 环、外扩 25 px。
const RIPPLE: (f32, u8, f32) = (5_000.0, 5, 25.0);

/// 周期范围（毫秒，不可信输入）。
const PERIOD_RANGE: (f64, f64) = (50.0, 600_000.0);

/// 光晕宽度 / 外扩距离的上限（px）。
const MAX_LENGTH: f64 = 1_000.0;

/// 圆环数上限。
const MAX_RINGS: f64 = 16.0;

/// 一个节点的循环动效（呼吸在前、涟漪在后，最多各一个）。`ty` 是节点类型，`m` 是合并后的样式。
///
/// 示例：`ty = "breathing-circle"` -> `[Breathe { 1000, 20, None }]`；`ty = "circle"`、`{ripple: true, breathe: true}`
/// -> `[Breathe, Ripple]`；`ty = "ripple-circle"`、`{ripple: false}` -> `[]`。
pub fn pulses(ctx: &mut Ctx, ty: &str, m: &Map<String, Value>) -> Vec<Pulse> {
    let mut out = Vec::new();
    let halo = m.get("haloStroke").and_then(rgb);
    if pick(ctx, m, "breathe", ty == BREATHING_CIRCLE) {
        let o = m.get("breathe").and_then(Value::as_object);
        let get = |k: &str| o.and_then(|o| o.get(k));
        out.push(Pulse::Breathe {
            period: period(get("period")).unwrap_or(BREATHE.0),
            width: length(get("width")).unwrap_or(BREATHE.1),
            color: get("color").and_then(rgb).or(halo),
        });
        unknown_keys(ctx, o, "breathe", &["period", "width", "color"]);
    }
    if pick(ctx, m, "ripple", ty == RIPPLE_CIRCLE) {
        let o = m.get("ripple").and_then(Value::as_object);
        let get = |k: &str| o.and_then(|o| o.get(k));
        out.push(Pulse::Ripple {
            period: period(get("period")).unwrap_or(RIPPLE.0),
            rings: get("rings")
                .and_then(num)
                .map_or(RIPPLE.1, |r| r.clamp(1.0, MAX_RINGS) as u8),
            spread: length(get("spread")).unwrap_or(RIPPLE.2),
            color: get("color").and_then(rgb),
        });
        unknown_keys(ctx, o, "ripple", &["period", "rings", "spread", "color"]);
    }
    out
}

/// 样式键 `key`（`breathe` / `ripple`）开不开：没写时看类型（`typed`），`false` 关、`true` 或对象开，其他值警告后
/// 按类型。
///
/// 示例：`{breathe: {}}` -> true；`{breathe: false}`、`typed` -> false；`{breathe: 3}` -> 警告、返回 `typed`。
fn pick(ctx: &mut Ctx, m: &Map<String, Value>, key: &str, typed: bool) -> bool {
    match m.get(key) {
        None | Some(Value::Null) => typed,
        Some(Value::Bool(b)) => *b,
        Some(Value::Object(_)) => true,
        Some(other) => {
            let message =
                format!("node style `{key}` {other} must be true, false or an object; ignored");
            warn_style(ctx, Kind::Node, key, message);
            typed
        }
    }
}

/// 对象里不认识的键给警告。示例：`breathe: {speed: 1}` -> "node style `breathe.speed` is unknown"。
fn unknown_keys(ctx: &mut Ctx, o: Option<&Map<String, Value>>, key: &str, known: &[&str]) {
    for k in o.into_iter().flat_map(|o| o.keys()) {
        if !known.contains(&k.as_str()) {
            let message = format!("node style `{key}.{k}` is unknown; ignored");
            warn_style(ctx, Kind::Node, key, message);
        }
    }
}

/// 周期（毫秒，限在 [`PERIOD_RANGE`]）。示例：`2000` -> `Some(2000)`；`"x"` -> `None`。
fn period(v: Option<&Value>) -> Option<f32> {
    v.and_then(num)
        .map(|x| x.clamp(PERIOD_RANGE.0, PERIOD_RANGE.1) as f32)
}

/// 长度（px，限在 0..=[`MAX_LENGTH`]）。示例：`8` -> `Some(8)`；`-3` -> `Some(0)`。
fn length(v: Option<&Value>) -> Option<f32> {
    v.and_then(num).map(|x| x.clamp(0.0, MAX_LENGTH) as f32)
}

/// 颜色（透明度不预混：动效自己有透明度变化）。示例：`"#f00"` -> `Some(Rgb(255, 0, 0))`。
fn rgb(v: &Value) -> Option<Rgb> {
    color::parse(&text(v)?).map(|(c, _)| c)
}

#[cfg(test)]
#[path = "pulse_test.rs"]
mod tests;
