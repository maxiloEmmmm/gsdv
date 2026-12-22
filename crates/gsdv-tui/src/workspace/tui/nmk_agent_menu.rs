//! The menu of one NMK agent in the TUI (restart, new session, stop): from its row's `⋯`, a
//! right click on the row, `m` in the list, or a right click in its open terminal.
use super::*;
use gsdv_core::nmk_view::{NmkAction, NmkView};

/// The entries of agent `id`; what ends work asks first. Example: ("m1") with c34 open ->
/// ["Restart" -> confirm, "New session…" -> confirm, "Stop" -> confirm]; an unknown agent ->
/// [].
pub(super) fn items(
    model: &NmkView,
    workspace: &Path,
    id: &str,
    language: AppLanguage,
) -> Vec<MenuItem> {
    model
        .agent_ops(id, language)
        .into_iter()
        .map(|entry| {
            let action = TuiAppAction::Nmk(
                workspace.to_owned(),
                NmkAction::Agent {
                    id: id.to_owned(),
                    op: entry.op,
                    confirmed: entry.confirm.is_some(),
                },
            );
            match entry.confirm {
                Some(message) => menu_confirm(entry.label, &message, action),
                None => menu_queue(entry.label, action),
            }
        })
        .collect()
}
