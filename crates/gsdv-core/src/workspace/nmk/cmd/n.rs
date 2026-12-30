//! N's commands: the document commands ([`super::doc`]: spec writes, fact, branch, amend,
//! cancel), and what the user agreed to in its conversation: an M for its documents
//! ([`super::hand`]), rows off its list ([`super::listing`]), its own bindings; and the 待确认 items of its document ([`super::answer`]). An
//! N never raises one.
use super::{Caller, Handled, Later, answer, doc, hand, joint, listing, not_yours, refuse};
use crate::nmk_cli::Command;
use crate::workspace::nmk::WorkspaceRuntime;

/// Run an N command; a document command takes the reply (`later`) and answers through it,
/// now or once its background work is done. Example: `spec edit …` -> after the load with
/// its commit; `inbox` -> refused (an N has no mailbox).
pub(super) fn handle(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    command: Command,
    later: &mut Option<Later>,
) -> Handled {
    if !doc::owns(&command) {
        return match command {
            Command::Answer { id, body } => answer::run(rt, caller, id, body, later),
            Command::Assign { node, to } => hand::assign(rt, caller, &node, to),
            Command::Activate { node, on } => hand::activate(rt, caller, &node, on),
            Command::Joint { step, parts } => joint::run(rt, caller, &step, &parts),
            Command::Listing { items, on } => listing::run(rt, caller, items, on),
            Command::Bind { n, m } => hand::bind(rt, caller, &n, &m, true),
            Command::Unbind { n, m } => hand::bind(rt, caller, &n, &m, false),
            other => Err(not_yours(&other, caller)),
        };
    }
    let Some(later) = later.take() else {
        return Err(refuse("this reply cannot wait"));
    };
    doc::handle(rt, caller, command, later);
    Ok(super::Out {
        text: String::new(),
        json: serde_json::json!({}),
    })
}
