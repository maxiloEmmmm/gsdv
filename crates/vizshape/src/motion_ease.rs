//! [`crate::motion`] 的实现：缓动名解析与求值、默认动效表。（接口骨架：由 core agent 实现。）

use crate::motion::{Ease, Motion};

/// 缓动名 → 缓动。示例：`"linear"` -> `Some(Ease::Linear)`。
pub(crate) fn parse(name: &str) -> Option<Ease> {
    match name.trim() {
        "linear" => Some(Ease::Linear),
        _ => None,
    }
}

/// 缓动求值。示例：`at(Ease::Linear, 0.3) -> 0.3`。
pub(crate) fn at(ease: Ease, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    match ease {
        Ease::Linear => x,
        _ => todo!("motion_ease::at"),
    }
}

/// G6 默认动效表。示例：见 [`Motion::g6_default`]。
pub(crate) fn g6_default() -> Motion {
    todo!("motion_ease::g6_default")
}

/// mermaid 默认过渡。示例：见 [`Motion::mermaid_default`]。
pub(crate) fn mermaid_default() -> Motion {
    todo!("motion_ease::mermaid_default")
}
