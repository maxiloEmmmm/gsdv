//! `joint STEP --wait STEP…` / `joint STEP --off`: which step of a feature puts all its parts together
//! and tries them ([`WorkspaceRuntime::nmk_set_joint`]). A main dialogue or any N, of any NS, as the
//! user agreed in its conversation; an M or a K only reads it.
use super::{Caller, Handled, Out, refuse};
use crate::nmk_spec::JOINT_CASE;
use crate::workspace::nmk::WorkspaceRuntime;
use serde_json::json;

/// Run it; no `parts`: `--off`. Example: (n3, "web#a1b2c3", ["api#d4e5f6"]) -> "web#p1/t1/a1b2c3「页面」
/// 负责联合验收，等 api#p1/t1/d4e5f6「接口」合入后才能交付；已告诉 m1".
pub(super) fn run(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    step: &str,
    parts: &[String],
) -> Handled {
    let done = rt
        .nmk_set_joint(caller.index, step, parts, &caller.agent)
        .map_err(refuse)?;
    let name = |step: &String| rt.nmk_step_name(caller.index, step);
    let mut text = match done.parts.is_empty() {
        true => format!("{} 不再负责联合验收", name(&done.step)),
        false => format!(
            "{} 负责联合验收，等 {} 合入后才能交付，开发不用等",
            name(&done.step),
            done.parts.iter().map(name).collect::<Vec<_>>().join("、")
        ),
    };
    match &done.told {
        Some(m) => text.push_str(&format!("；已告诉 {m}")),
        None => text.push_str("；还没开始做或没有 M，没有发信"),
    }
    if done.no_case {
        text.push_str(&format!(
            "\n它还没有「{JOINT_CASE}」开头的 case：写上要一起验什么，没有就不能开工"
        ));
    }
    Ok(Out {
        text,
        json: json!({"step": done.step, "waits": done.parts, "told": done.told,
            "no_case": done.no_case}),
    })
}
