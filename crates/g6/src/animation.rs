//! 过渡选项（G6 v5 `animation`）→ 动画 IR [`Motion`]，合并规则同 G6 `getElementAnimationOptions`：
//!
//! - 图级 `animation: false` 关掉全部过渡（`None`）；`true` / 没写 / 时序对象都开，时序对象是所有元素动效的
//!   基础时序：每条动效 = 元素默认（1000 ms、`cubic-bezier(0.25, 0.46, 0.45, 0.94)`、1 次）← 图级时序对象
//!   ← 动效自己写的时序。
//! - 元素级 `node` / `edge` / `combo` 的 `animation`：`false` 关掉这类元素的全部阶段；对象按阶段覆盖主题默认
//!   （`Motion::g6_default()`），没写的阶段仍用主题的。阶段值：`false` 不动画；命名动画串（`fade`、
//!   `translate`、`path-in` ……，见 `Effect::named`）；或 `[{ fields, shape, duration, delay, easing,
//!   iterations, direction }]`。
//! - 不认识的阶段、命名动画、字段、缓动、子图形给带位置的警告。不认识的命名动画与 G6 一样让这个阶段不动画；
//!   只有不认识的字段时丢掉那个字段；作用于不支持的子图形（`halo` 等）的动效整条丢掉。
//! - 首次显示播 enter（G6 `render` 的行为），图级 `animation: false` 时不播。
//!
//! 示例：`{"animation": {"duration": 300}, "node": {"animation": {"enter": false}}}` -> 节点不播 enter，其余阶段
//! 按主题默认、时长 300 ms。

use crate::parse::pointer_key;
use crate::theme::Kind;
use crate::value::{num, text};
use crate::warn::Warnings;
use diagram::diag::WarningKind;
use serde_json::{Map, Value};
use vizshape::motion::{Ease, Effect, Fields, Motion, Part, STAGES, Stage, StageEffects, Timing};

/// 阶段名 → 阶段（G6 `AnimationStage` 与主题里用到的 `translate`）。
const STAGE_NAMES: [(&str, Stage); STAGES] = [
    ("enter", Stage::Enter),
    ("exit", Stage::Exit),
    ("update", Stage::Update),
    ("show", Stage::Show),
    ("hide", Stage::Hide),
    ("collapse", Stage::Collapse),
    ("expand", Stage::Expand),
    ("translate", Stage::Translate),
];

/// 时长 / 延迟的上限（毫秒）：不可信输入里的极端值不让过渡卡住几个小时。
const MAX_MS: f64 = 600_000.0;

/// 重复次数的上限（有限值；`"Infinity"` 另算）。
const MAX_ITERATIONS: f64 = 1.0e6;

/// 动效对象里认识的键（时序之外：`fields`、`shape`；`fill` / `states` 不影响 gsdv 的过渡，安静忽略）。
const EFFECT_KEYS: &[&str] = &[
    "fields",
    "shape",
    "duration",
    "delay",
    "easing",
    "iterations",
    "direction",
    "fill",
    "states",
];

/// 时序对象里认识的键。
const TIMING_KEYS: &[&str] = &[
    "duration",
    "delay",
    "easing",
    "iterations",
    "direction",
    "fill",
];

/// 顶层选项 → 过渡配置；图级 `animation: false` 时 `None`。
///
/// 示例：`{}` -> `Some(Motion::g6_default())`；`{"animation": false}` -> `None`；
/// `{"edge": {"animation": {"enter": "path-in"}}}` -> 边的 enter 是 `[PATH]`。
pub fn motion(top: &Map<String, Value>, w: &mut Warnings) -> Option<Motion> {
    let base = match top.get("animation") {
        Some(Value::Bool(false)) => return None,
        None | Some(Value::Null) | Some(Value::Bool(true)) => Timing::G6_DEFAULT,
        Some(Value::Object(o)) => timing(o, Timing::G6_DEFAULT, "/animation", TIMING_KEYS, w),
        Some(_) => {
            w.push_at(
                WarningKind::Unknown,
                "/animation".into(),
                "`animation` must be true, false or a timing object; using the defaults",
            );
            Timing::G6_DEFAULT
        }
    };
    let mut m = Motion::g6_default();
    // 主题的动效都没写时序：合并结果就是图级基础时序。
    for s in [&mut m.node, &mut m.edge, &mut m.combo] {
        retime(s, base);
    }
    for (kind, stages) in [
        (Kind::Node, &mut m.node),
        (Kind::Edge, &mut m.edge),
        (Kind::Combo, &mut m.combo),
    ] {
        if let Some(v) = top.get(kind.key()).and_then(|s| s.get("animation")) {
            element(v, kind, base, stages, w);
        }
    }
    Some(m)
}

/// 把一类元素的全部动效的时序换成 `t`。示例：`retime(&mut s, 300 ms)` -> 每条动效 `duration == 300`。
fn retime(s: &mut StageEffects, t: Timing) {
    for effects in s.stages.iter_mut().flatten() {
        for e in effects {
            e.timing = t;
        }
    }
}

/// 元素级 `animation`（`node.animation` 等）覆盖这类元素的阶段。
///
/// 示例：`false` -> 全部阶段 `None`；`{"enter": "fade", "exit": false}` -> enter 淡入、exit 不动画、其余不变。
fn element(v: &Value, kind: Kind, base: Timing, s: &mut StageEffects, w: &mut Warnings) {
    let at = format!("/{}/animation", kind.key());
    let o = match v {
        Value::Bool(false) => {
            *s = StageEffects::default();
            return;
        }
        Value::Null | Value::Bool(true) => return,
        Value::Object(o) => o,
        _ => {
            w.push_at(
                WarningKind::Unknown,
                at,
                format!(
                    "{}.animation must be false or an object of stages; ignored",
                    kind.key()
                ),
            );
            return;
        }
    };
    for (k, v) in o {
        let ptr = format!("{at}/{}", pointer_key(k));
        let Some(&(_, stage)) = STAGE_NAMES.iter().find(|(n, _)| n == k) else {
            w.push_at(
                WarningKind::Unknown,
                ptr,
                format!(
                    "unknown animation stage `{k}`; use enter, exit, update, show, hide, collapse, expand or translate"
                ),
            );
            continue;
        };
        match v {
            Value::Bool(false) => s.set(stage, None),
            Value::Null | Value::Bool(true) => {}
            Value::String(name) => match Effect::named(name, base) {
                Some(effects) => s.set(stage, Some(effects)),
                None => {
                    // G6：没注册的命名动画返回空列表，这个阶段不动画。
                    w.push_at(
                        WarningKind::Unknown,
                        ptr,
                        format!("unknown animation `{name}`; `{k}` does not animate"),
                    );
                    s.set(stage, None);
                }
            },
            Value::Array(items) => {
                let effects: Vec<Effect> = items
                    .iter()
                    .enumerate()
                    .filter_map(|(i, item)| effect(item, base, &format!("{ptr}/{i}"), w))
                    .collect();
                s.set(stage, (!effects.is_empty()).then_some(effects));
            }
            _ => w.push_at(
                WarningKind::Unknown,
                ptr,
                format!(
                    "animation stage `{k}` must be false, an animation name or an array of effects; ignored"
                ),
            ),
        }
    }
}

/// 一条动效 `{ fields, shape, duration, … }`；没有可插值的字段或作用于不支持的子图形时 `None`（已警告）。
///
/// 示例：`{"fields": ["x", "y"], "duration": 300}` -> `Effect { fields: POSITION, part: All, timing: 300 ms }`；
/// `{"fields": ["badgeFill"]}` -> `None`。
fn effect(v: &Value, base: Timing, at: &str, w: &mut Warnings) -> Option<Effect> {
    let Value::Object(o) = v else {
        w.push_at(
            WarningKind::Unknown,
            at.into(),
            "an animation effect must be an object like {\"fields\": [\"opacity\"]}; ignored",
        );
        return None;
    };
    let mut fields = Fields::NONE;
    match o.get("fields") {
        Some(Value::Array(names)) => {
            for (j, f) in names.iter().enumerate() {
                match text(f).as_deref().and_then(Fields::from_g6) {
                    Some(x) => fields |= x,
                    None => w.push_at(
                        WarningKind::Unknown,
                        format!("{at}/fields/{j}"),
                        format!("animation field {f} is not animated; ignored"),
                    ),
                }
            }
        }
        Some(_) => w.push_at(
            WarningKind::Unknown,
            format!("{at}/fields"),
            "animation `fields` must be an array of style names; effect ignored",
        ),
        None => w.push_at(
            WarningKind::Unknown,
            at.into(),
            "animation effect without `fields`; ignored",
        ),
    }
    let part = match o.get("shape").map(text) {
        None => Part::All,
        Some(Some(name)) => match Part::from_g6(&name) {
            Some(p) => p,
            None => {
                w.push_at(
                    WarningKind::Ignored,
                    format!("{at}/shape"),
                    format!("animating the `{name}` sub-shape is not supported; effect ignored"),
                );
                return None;
            }
        },
        Some(None) => {
            w.push_at(
                WarningKind::Unknown,
                format!("{at}/shape"),
                "animation `shape` must be a string; effect ignored",
            );
            return None;
        }
    };
    let timing = timing(o, base, at, EFFECT_KEYS, w);
    (!fields.is_empty()).then_some(Effect {
        fields,
        part,
        timing,
    })
}

/// 时序对象：`base` ← 对象里写了的 `duration` / `delay` / `easing` / `iterations` / `direction`。`keys` 之外的键
/// 给警告。
///
/// 示例：`{"duration": 300, "easing": "linear"}`、基础默认 -> `Timing { duration: 300, ease: Linear, .. }`；
/// `{"easing": "wobble"}` -> 缓动保持基础的（警告）。
fn timing(
    o: &Map<String, Value>,
    base: Timing,
    at: &str,
    keys: &[&str],
    w: &mut Warnings,
) -> Timing {
    let mut t = base;
    for (k, v) in o {
        let ptr = format!("{at}/{}", pointer_key(k));
        let ms = |v: &Value| num(v).filter(|x| *x >= 0.0).map(|x| x.min(MAX_MS) as f32);
        let bad = |w: &mut Warnings, what: &str| {
            w.push_at(
                WarningKind::Unknown,
                ptr.clone(),
                format!("animation `{k}` {what}; ignored"),
            )
        };
        match k.as_str() {
            "duration" => match ms(v) {
                Some(x) => t.duration = x,
                None => bad(w, "must be a non-negative number of milliseconds"),
            },
            "delay" => match ms(v) {
                Some(x) => t.delay = x,
                None => bad(w, "must be a non-negative number of milliseconds"),
            },
            "easing" => match text(v).as_deref().and_then(Ease::parse) {
                Some(e) => t.ease = e,
                None => bad(w, &format!("{v} is not a known easing")),
            },
            "iterations" => match iterations(v) {
                Some(x) => t.iterations = x,
                None => bad(w, "must be a non-negative number or \"Infinity\""),
            },
            "direction" => match text(v).as_deref() {
                Some("normal") => t.alternate = false,
                Some("alternate") => t.alternate = true,
                Some(d @ ("reverse" | "alternate-reverse")) => {
                    t.alternate = d == "alternate-reverse";
                    w.push_at(
                        WarningKind::Degraded,
                        ptr.clone(),
                        format!("animation direction `{d}` plays forward"),
                    );
                }
                _ => bad(w, "must be normal or alternate"),
            },
            _ if keys.contains(&k.as_str()) => {}
            _ => w.push_at(
                WarningKind::Unknown,
                ptr.clone(),
                format!("unknown animation option `{k}`; ignored"),
            ),
        }
    }
    t
}

/// `iterations`：非负数（限在 [`MAX_ITERATIONS`]）或 `"Infinity"` / `"infinite"`（无限）。
///
/// 示例：`2` -> `Some(2.0)`；`"Infinity"` -> `Some(f32::INFINITY)`；`-1` -> `None`。
fn iterations(v: &Value) -> Option<f32> {
    match v {
        Value::String(s) if matches!(s.as_str(), "Infinity" | "infinite") => Some(f32::INFINITY),
        _ => num(v)
            .filter(|x| *x >= 0.0)
            .map(|x| x.min(MAX_ITERATIONS) as f32),
    }
}

#[cfg(test)]
#[path = "animation_test.rs"]
mod tests;
