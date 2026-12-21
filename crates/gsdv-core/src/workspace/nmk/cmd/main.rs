//! The main dialogue's commands: propose, answer, withdraw, assign, `m stop|start`, cancel, and
//! the document commands it shares with N (spec, submit).
use super::{Caller, Handled, not_implemented, not_yours};
use crate::nmk_cli::Command;
use crate::workspace::nmk::WorkspaceRuntime;

/// Run a main-dialogue command. Example: `propose bind n1 m2 "…"` -> not implemented in this
/// build; `inbox` -> refused (not a command of the main dialogue).
pub(super) fn handle(_rt: &mut WorkspaceRuntime, caller: &Caller, command: Command) -> Handled {
    match command {
        Command::Propose { .. }
        | Command::Answer { .. }
        | Command::Withdraw { .. }
        | Command::Assign { .. }
        | Command::MStop { .. }
        | Command::MStart { .. }
        | Command::Cancel { .. }
        | Command::SpecEdit { .. }
        | Command::SpecAddStep { .. }
        | Command::SpecAddTask { .. }
        | Command::SpecAddProject { .. }
        | Command::SpecInit { .. }
        | Command::SpecDrop { .. }
        | Command::Submit { .. } => Err(not_implemented(&command)),
        other => Err(not_yours(&other, caller)),
    }
}
