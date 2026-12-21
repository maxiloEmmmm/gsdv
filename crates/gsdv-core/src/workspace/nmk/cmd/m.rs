//! M's own commands: inbox, start, declare, declarations, ask, withdraw, accept, return,
//! review, block, continue, halt.
use super::{Caller, Handled, Out, not_implemented, not_yours, refuse};
use crate::nmk_cli::Command;
use crate::workspace::nmk::WorkspaceRuntime;
use serde_json::json;

/// Run an M command (without `--as`). Example: `inbox` -> its new mail; `declare k13 c34` ->
/// not implemented in this build; `spec edit …` -> refused (documents are N's and the main
/// dialogue's).
pub(super) fn handle(rt: &mut WorkspaceRuntime, caller: &Caller, command: Command) -> Handled {
    match command {
        Command::Inbox => inbox(rt, caller),
        Command::Start { .. }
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

/// `inbox`: the M's own new mail in full and one wake line per K with new mail; all of it is
/// read afterwards. Example: a Resume mail and 2 on c34 (k13) -> "#7 resume …\n叫醒 k13：c34 未读 2".
fn inbox(rt: &mut WorkspaceRuntime, caller: &Caller) -> Handled {
    let inbox = rt
        .nmk_ledger_mut(caller.index)
        .map_err(refuse)?
        .read_inbox_m(&caller.agent);
    let mut lines: Vec<String> = inbox
        .mail
        .iter()
        .map(|mail| {
            let on = mail
                .change
                .as_deref()
                .map_or_else(String::new, |change| format!(" {change}"));
            format!("#{} {:?}{on}：{}", mail.seq, mail.kind, mail.text)
        })
        .collect();
    lines.extend(
        inbox
            .wake
            .iter()
            .map(|wake| format!("叫醒 {}：{} 未读 {}", wake.k, wake.change, wake.unread)),
    );
    if lines.is_empty() {
        lines.push("没有新信".to_owned());
    }
    Ok(Out {
        text: lines.join("\n"),
        json: json!({
            "mail": inbox.mail.iter().map(|mail| json!({"seq": mail.seq, "kind": mail.kind,
                "change": mail.change, "text": mail.text})).collect::<Vec<_>>(),
            "wake": inbox.wake.iter().map(|wake| json!({"k": wake.k, "change": wake.change,
                "unread": wake.unread})).collect::<Vec<_>>(),
        }),
    })
}
