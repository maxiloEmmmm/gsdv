//! M's own commands: inbox, start, declare, declarations, ask, withdraw, accept, return,
//! review, block, continue, halt.
use super::{Caller, Handled, not_implemented, not_yours};
use crate::nmk_cli::Command;
use crate::workspace::nmk::WorkspaceRuntime;

/// Run an M command (without `--as`). Example: `declare k13 c34` -> not implemented in this
/// build; `spec edit …` -> refused (documents are N's and the main dialogue's).
pub(super) fn handle(_rt: &mut WorkspaceRuntime, caller: &Caller, command: Command) -> Handled {
    match command {
        Command::Inbox
        | Command::Start { .. }
        | Command::Declare { .. }
        | Command::Declarations
        | Command::Ask { .. }
        | Command::Withdraw { .. }
        | Command::Accept { .. }
        | Command::Return { .. }
        | Command::Review { .. }
        | Command::Block { .. }
        | Command::BlockHold { .. }
        | Command::Continue { .. }
        | Command::Halt { .. } => Err(not_implemented(&command)),
        other => Err(not_yours(&other, caller)),
    }
}
