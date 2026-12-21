//! N's commands: the document commands ([`super::doc`]: spec writes, fact, branch, amend,
//! cancel, submit smoke / research), and the verdict on its own smoke / research (accept,
//! return). An N never raises a 待确认.
use super::{Caller, Handled, Later, doc, not_yours, refuse};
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
        return Err(not_yours(&command, caller));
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
