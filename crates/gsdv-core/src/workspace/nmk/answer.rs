//! The one place an answered agent command goes on the record: its `cmd` journal row and the
//! agent's last command in the ledger ([`NmkState::last_commands`]), which M's recovery summary
//! lists after a restart.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_last_command::NmkLastCommand;
use crate::nmk_socket::Reply;
use serde_json::{Value, json};

/// A command answered off the drain (a spec commit), handed back to go on the record.
pub struct Answered {
    /// Workspace the command ran in.
    pub(super) workspace: PathBuf,
    /// The agent that ran it, e.g. "n-ws".
    pub(super) agent: String,
    /// The command as sent, e.g. {"op":"spec_edit",…}.
    pub(super) command: Value,
    /// Its outcome.
    pub(super) result: Reply,
    /// Rows its outcome adds, journaled after its `cmd` row, e.g. [(Spec, {"commit":…})].
    pub(super) rows: Vec<(NmkEvent, Value)>,
}

impl WorkspaceRuntime {
    /// Journal an agent command with its outcome and keep it as the agent's last command
    /// (the only writer of [`NmkState::last_commands`]).
    /// Example: n-i-x `branch shop feat/x` refused -> a `cmd` row with ok false and
    /// last_commands["n-i-x"] = {at, "branch branch=feat/x node=shop", error: "shop 里…"}.
    pub(super) fn nmk_answered(
        &mut self,
        workspace: &Path,
        agent: &str,
        command: Value,
        result: &Reply,
    ) {
        let last = NmkLastCommand::of(&command, result, crate::file_sink::now_ms());
        nmk_journal::record(
            workspace,
            NmkEvent::Cmd,
            json!({"agent": agent, "command": command, "ok": result.is_ok(),
                "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
        );
        let Some(index) = self.slot_index_by_path(workspace) else {
            return;
        };
        self.slots[index]
            .data
            .nmk
            .last_commands
            .insert(agent.to_owned(), last);
        self.mark_workspace_store_dirty();
    }

    /// Put a command answered off the drain on the record, then the rows it adds.
    /// Example: n-ws `spec edit` committed -> `cmd`, then `spec` and `spec_untick` rows.
    pub(super) fn nmk_answered_later(&mut self, answered: Answered) {
        let Answered {
            workspace,
            agent,
            command,
            result,
            rows,
        } = answered;
        self.nmk_answered(&workspace, &agent, command, &result);
        for (event, row) in rows {
            nmk_journal::record(&workspace, event, row);
        }
    }
}
