//! A K's commands, run inside its M with `--as kNN`: inbox, worktree, result, depend, ask,
//! withdraw, halt.
use super::{Caller, Handled, not_implemented, not_yours};
use crate::nmk_cli::Command;
use crate::workspace::nmk::WorkspaceRuntime;

/// Run a K command. Example: `--as k13 inbox` -> not implemented in this build; `--as k13
/// declare …` -> refused (declarations are the M's).
pub(super) fn handle(_rt: &mut WorkspaceRuntime, caller: &Caller, command: Command) -> Handled {
    match command {
        Command::Inbox
        | Command::Worktree { .. }
        | Command::Result { .. }
        | Command::Depend { .. }
        | Command::Ask { .. }
        | Command::Withdraw { .. }
        | Command::Halt { .. } => Err(not_implemented(&command)),
        other => Err(not_yours(&other, caller)),
    }
}
