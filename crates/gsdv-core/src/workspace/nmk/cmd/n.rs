//! N's commands: spec writes, submit (smoke / research), fact, branch, amend, cancel, and the
//! verdict on its own smoke / research (accept, return).
use super::{Caller, Handled, not_implemented, not_yours};
use crate::nmk_cli::Command;
use crate::workspace::nmk::WorkspaceRuntime;

/// Run an N command. Example: `spec edit …` -> not implemented in this build; `inbox` ->
/// refused (an N has no mailbox).
pub(super) fn handle(_rt: &mut WorkspaceRuntime, caller: &Caller, command: Command) -> Handled {
    match command {
        Command::SpecEdit { .. }
        | Command::SpecAddStep { .. }
        | Command::SpecAddTask { .. }
        | Command::SpecAddProject { .. }
        | Command::SpecInit { .. }
        | Command::SpecDrop { .. }
        | Command::Submit { .. }
        | Command::Fact { .. }
        | Command::Branch { .. }
        | Command::Amend { .. }
        | Command::Cancel { .. }
        | Command::Accept { .. }
        | Command::Return { .. } => Err(not_implemented(&command)),
        other => Err(not_yours(&other, caller)),
    }
}
