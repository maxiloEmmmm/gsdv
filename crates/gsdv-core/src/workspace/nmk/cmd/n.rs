//! N's commands: the document commands ([`super::doc`]: spec writes, fact, branch, amend,
//! cancel, submit smoke / research), and the verdict on its own smoke / research (accept,
//! return). An N never raises a 待确认.
use super::{Caller, Responder, doc, not_implemented, not_yours};
use crate::nmk_cli::Command;
use crate::workspace::nmk::WorkspaceRuntime;

/// Run an N command; the reply goes to `responder`. Example: `spec edit …` -> after the load
/// with its commit; `inbox` -> refused (an N has no mailbox).
pub(super) fn handle(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    command: Command,
    responder: Responder,
) {
    if doc::owns(&command) {
        return doc::handle(rt, caller, command, responder);
    }
    let handled = match command {
        Command::Accept { .. } | Command::Return { .. } => Err(not_implemented(&command)),
        other => Err(not_yours(&other, caller)),
    };
    rt.nmk_respond(responder, handled);
}
