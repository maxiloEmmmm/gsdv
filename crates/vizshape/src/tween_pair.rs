//! [`crate::tween`] 的实现：配对、规范化、逐帧插值。（接口骨架：由 core agent 实现。）

use crate::geom::Geometry;
use crate::tween::{Cause, Tween, TweenOpts};

/// 建过渡。示例：见 [`crate::tween::tween`]。
pub(crate) fn build(
    _from: &Geometry,
    _to: &Geometry,
    _cause: Cause,
    _opts: TweenOpts,
) -> Option<Tween> {
    todo!("tween_pair::build")
}

/// 逐帧插值。示例：见 [`Tween::frame_into`]。
pub(crate) fn frame_into(_tw: &Tween, _t: f32, _out: &mut Geometry, _alpha: &mut Vec<f32>) {
    todo!("tween_pair::frame_into")
}
