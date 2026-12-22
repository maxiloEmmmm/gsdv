//! The user's edit of one spec node's text inside its document: a repository or project root is
//! its whole file, a task the text before its first step, a step its body. This is the text the
//! document views show; everything around it stays byte for byte.
use crate::data::WorkflowAgentTargetKind::{Step, Task};
use crate::nmk_model::NmkRequirement;
use crate::workflow::is_step_heading;
use std::ops::Range;

/// Why a save is refused when the node's text is no longer the one the edit began from.
pub const CHANGED: &str = "The document changed since editing began";

/// Whether two texts of a node say the same: case IDs are gsdv's bookkeeping, which it may write
/// while the user edits, and do not count. Example: ("…#### 导出 case {#k3f9}", "…#### 导出 case")
/// -> true; ("正文", "正文。") -> false.
pub fn same(a: &str, b: &str) -> bool {
    let plain = crate::nmk_spec::without_case_ids;
    equal(&plain(a), &plain(b))
}

/// Whether two texts are equal, blank space at the end and CRLF not counted.
/// Example: ("正文\r\n\n", "正文") -> true; ("a case {#k3f9}", "a case") -> false.
pub(crate) fn equal(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim_end(), b.trim_end());
    a == b || a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

/// Where a node's own text is in `doc`; None for a step that is gone. Example:
/// ("引言\n## [ ]a1b2c3 x\n正文\n", step a1b2c3) -> the range of "正文\n".
pub(crate) fn own_text(doc: &str, node: &NmkRequirement) -> Option<Range<usize>> {
    match node.kind {
        Step => {
            let id = node.id.rsplit('-').next().unwrap_or(&node.id);
            let body = crate::nmk_spec::step_body(doc, id)?;
            let start = body.as_ptr() as usize - doc.as_ptr() as usize;
            Some(start..start + body.len())
        }
        Task => {
            let mut end = 0;
            for line in doc.split_inclusive('\n') {
                if is_step_heading(line) {
                    break;
                }
                end += line.len();
            }
            Some(0..end)
        }
        _ => Some(0..doc.len()),
    }
}

/// `doc` with the node's text `base` replaced by `next`; the blank lines before the next node
/// stay. A step's new cases get their IDs and changed cases untick it, as with `spec edit`
/// ([`crate::nmk_spec::put_step_body`]); a case `next` shows without the ID it has by now keeps
/// it. Refused when the node's text is not `base` any more ([`same`]), or when `next` would make
/// or remove a step. Example: ("## [ ]a1b2c3 x\n旧\n\n## [ ]d4e5f6 y\n", step a1b2c3, "旧", "新") ->
/// Ok("## [ ]a1b2c3 x\n新\n\n## [ ]d4e5f6 y\n"); base "更旧" -> Err([`CHANGED`]).
pub fn replace(doc: &str, node: &NmkRequirement, base: &str, next: &str) -> Result<String, String> {
    let range = own_text(doc, node).ok_or(CHANGED)?;
    let own = &doc[range.clone()];
    if !same(own, base) {
        return Err(CHANGED.to_owned());
    }
    if matches!(node.kind, Step | Task) && next.lines().any(|line| line.starts_with("## [")) {
        return Err("A task or step text cannot contain step headings (## [ ])".to_owned());
    }
    let (before, after) = (&doc[..range.start], &doc[range.end..]);
    let next = next.trim_end();
    let mut text = String::new();
    if !next.is_empty() && !before.is_empty() && !before.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(next);
    text.push_str(
        match (next.is_empty(), own.trim().is_empty(), after.is_empty()) {
            // The first text of a node that had none.
            (false, true, true) => "\n",
            (false, true, false) => "\n\n",
            _ => &own[own.trim_end().len()..],
        },
    );
    if node.kind != Step {
        return Ok(format!("{before}{text}{after}"));
    }
    let text = crate::nmk_spec::keep_case_ids(&text, own);
    let (changed, _) = crate::nmk_spec::put_step_body(doc, range.clone(), &text, None)
        .map_err(|error| format!("{error:#}"))?;
    if !crate::nmk_spec::same_boundaries(doc, &changed) {
        return Err(format!(
            "A step text cannot contain the task's {} heading",
            crate::spec_refs::DOC_REFERENCES
        ));
    }
    Ok(changed)
}
