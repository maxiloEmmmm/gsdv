//! [`crate::motion`] 的表：G6 主题默认动效、mermaid 默认过渡、G6 命名动画、G6 字段名。
//!
//! G6 的合并规则（`getElementAnimationOptions`）：每条动效 = `DEFAULT_ELEMENTS_ANIMATION_OPTIONS`（1000 ms、
//! `cubic-bezier(0.25, 0.46, 0.45, 0.94)`、1 次）← 图级 `animation` 对象 ← 动效自身 ← 局部。图级未设置时
//! 就是元素默认时序，所以 [`g6_default`] 全用 [`Timing::G6_DEFAULT`]；前端按图级配置改时序。
//!
//! 示例：`named("fade", t) -> Some([Effect { fields: OPACITY, part: All, timing: t }])`；
//! `field("sourceNode") -> Some(Fields::PATH)`。

use crate::motion::{Ease, Effect, Fields, Motion, Part, Stage, StageEffects, Timing};

/// mermaid 平移 / 变色的时长（毫秒）。
const MERMAID_MOVE_MS: f32 = 400.0;
/// mermaid 淡入淡出的时长（毫秒）。
const MERMAID_FADE_MS: f32 = 300.0;

/// 一条整元素动效。示例：`all(OPACITY, t)` -> `Effect { fields: OPACITY, part: All, timing: t }`。
fn all(fields: Fields, timing: Timing) -> Effect {
    Effect {
        fields,
        part: Part::All,
        timing,
    }
}

/// 一条只作用于主图形的动效（G6 `shape: 'key'`）。示例：`key(STROKE, t)` -> `part: Key`。
fn key(fields: Fields, timing: Timing) -> Effect {
    Effect {
        fields,
        part: Part::Key,
        timing,
    }
}

/// G6 命名动画 → 动效列表（内置 `fade`、`translate`、`path-in`、`path-out`、`node-collapse`、`node-expand`、
/// `combo-collapse`、`combo-expand`，gsdv 扩展 `zoom-in` / `zoom-out`）；不认识返回 `None`。
/// 方向由阶段决定：`zoom-in` 放在 enter 上从近 0 尺寸长出来，`zoom-out` 放在 exit 上缩到近 0。
///
/// 示例：`named("node-collapse", t) -> Some([all(POSITION, t)])`；`named("zoom-in", t) -> Some([all(SIZE | OPACITY, t)])`；
/// `named("wave", t) -> None`。
pub(crate) fn named(name: &str, timing: Timing) -> Option<Vec<Effect>> {
    let fields = match name.trim() {
        "fade" => Fields::OPACITY,
        "translate" | "node-collapse" | "node-expand" => Fields::POSITION,
        "path-in" | "path-out" => Fields::PATH,
        "combo-collapse" | "combo-expand" => Fields::POSITION | Fields::PATH,
        "zoom-in" | "zoom-out" => Fields::SIZE | Fields::OPACITY,
        _ => return None,
    };
    Some(vec![all(fields, timing)])
}

/// G6 动效 `fields` 里的一个样式名 → 属性；不参与过渡的名字返回 `None`（调用方忽略或警告）。
///
/// 示例：`"x"` -> `POSITION`；`"childrenNode"` -> `PATH`；`"labelFill"` -> `TEXT`；`"badgeFill"` -> `None`。
pub(crate) fn field(name: &str) -> Option<Fields> {
    Some(match name.trim() {
        "opacity" | "fillOpacity" | "strokeOpacity" => Fields::OPACITY,
        "x" | "y" | "z" | "cx" | "cy" => Fields::POSITION,
        "size" | "width" | "height" | "r" | "radius" => Fields::SIZE,
        "fill" | "color" => Fields::FILL,
        "stroke" => Fields::STROKE,
        "lineWidth" => Fields::LINE_WIDTH,
        "sourceNode" | "targetNode" | "childrenNode" | "d" | "path" | "points" => Fields::PATH,
        "labelFill" | "labelColor" => Fields::TEXT,
        _ => return None,
    })
}

/// 四个可见性阶段（enter / exit / show / hide）都设成同一组动效。
///
/// 示例：`fades(&mut s, vec![fade])` -> `s.get(Stage::Hide) == Some(&[fade][..])`。
fn fades(s: &mut StageEffects, effects: Vec<Effect>) {
    for stage in [Stage::Enter, Stage::Exit, Stage::Show, Stage::Hide] {
        s.set(stage, Some(effects.clone()));
    }
}

/// G6 v5 `themes/base.ts` 的元素默认动效（图级 `animation` 未设置时的合并结果）。
///
/// 示例：`g6_default().edge.get(Stage::Update)` -> `[all(PATH), key(STROKE)]`；`initial_enter == true`。
pub(crate) fn g6_default() -> Motion {
    let t = Timing::G6_DEFAULT;
    let fade = vec![all(Fields::OPACITY, t)];
    let mut node = StageEffects::default();
    fades(&mut node, fade.clone());
    node.set(Stage::Collapse, Some(vec![all(Fields::POSITION, t)]));
    node.set(Stage::Expand, Some(vec![all(Fields::POSITION, t)]));
    node.set(
        Stage::Update,
        Some(vec![all(
            Fields::POSITION | Fields::FILL | Fields::STROKE,
            t,
        )]),
    );
    node.set(Stage::Translate, Some(vec![all(Fields::POSITION, t)]));

    let mut edge = StageEffects::default();
    fades(&mut edge, fade.clone());
    edge.set(Stage::Collapse, Some(vec![all(Fields::PATH, t)]));
    edge.set(Stage::Expand, Some(vec![all(Fields::PATH, t)]));
    edge.set(
        Stage::Update,
        Some(vec![all(Fields::PATH, t), key(Fields::STROKE, t)]),
    );
    edge.set(Stage::Translate, Some(vec![all(Fields::PATH, t)]));

    let mut combo = StageEffects::default();
    fades(&mut combo, fade);
    let fold = Fields::POSITION | Fields::PATH;
    combo.set(Stage::Collapse, Some(vec![all(fold, t)]));
    combo.set(Stage::Expand, Some(vec![all(fold, t)]));
    combo.set(
        Stage::Update,
        Some(vec![
            all(Fields::POSITION, t),
            key(Fields::FILL | Fields::STROKE | Fields::LINE_WIDTH, t),
        ]),
    );
    combo.set(Stage::Translate, Some(vec![all(Fields::POSITION, t)]));

    Motion {
        initial_enter: true,
        node,
        edge,
        combo,
    }
}

/// mermaid 块重写的过渡（gsdv 自定）：update 平移 + 变尺寸 + 变色 400 ms、translate 平移 400 ms、
/// enter / exit / show / hide 淡入淡出 300 ms、collapse / expand 同 G6 的属性 400 ms；首次显示不播。
///
/// 示例：`mermaid_default().node.get(Stage::Enter)` -> `[all(OPACITY, 300 ms)]`；`initial_enter == false`。
pub(crate) fn mermaid_default() -> Motion {
    let timing = |duration| Timing {
        duration,
        delay: 0.0,
        ease: Ease::G6_DEFAULT,
        iterations: 1.0,
        alternate: false,
    };
    let (mv, fd) = (timing(MERMAID_MOVE_MS), timing(MERMAID_FADE_MS));
    let paint = Fields::FILL | Fields::STROKE | Fields::LINE_WIDTH | Fields::TEXT;
    // 每类元素：(update 的属性, translate / collapse / expand 的属性)。
    let stages = |update: Fields, moves: Fields| {
        let mut s = StageEffects::default();
        fades(&mut s, vec![all(Fields::OPACITY, fd)]);
        s.set(Stage::Update, Some(vec![all(update, mv)]));
        for stage in [Stage::Translate, Stage::Collapse, Stage::Expand] {
            s.set(stage, Some(vec![all(moves, mv)]));
        }
        s
    };
    Motion {
        initial_enter: false,
        node: stages(Fields::POSITION | Fields::SIZE | paint, Fields::POSITION),
        edge: stages(Fields::PATH | paint, Fields::PATH),
        combo: stages(
            Fields::POSITION | Fields::PATH | paint,
            Fields::POSITION | Fields::PATH,
        ),
    }
}

#[cfg(test)]
#[path = "motion_table_test.rs"]
mod tests;
