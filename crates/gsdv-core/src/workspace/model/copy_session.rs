//! The Agent menu's "Copy session ID" entry, one rule for the GUI and the TUI.

use crate::data::AppLanguage;
use crate::i18n;

/// What an Agent menu shows for copying the slot's session id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopySessionEntry {
    /// Translated menu label, e.g. "Copy session ID" or "Copy session ID (after chat)".
    pub label: &'static str,
    /// Exact id the entry copies; None keeps the entry disabled until the Agent reports one.
    pub session_id: Option<String>,
}

/// Build the entry from the slot's recorded session id; an empty id counts as none.
///
/// Example: `Some("s-42")` -> enabled "Copy session ID" copying `s-42`;
/// `None` or `Some("")` -> disabled "Copy session ID (after chat)".
pub fn copy_session_entry(language: AppLanguage, session_id: Option<&str>) -> CopySessionEntry {
    match session_id.filter(|session| !session.is_empty()) {
        Some(session) => CopySessionEntry {
            label: i18n::text(language, "Copy session ID"),
            session_id: Some(session.to_owned()),
        },
        None => CopySessionEntry {
            label: i18n::text(language, "Copy session ID (after chat)"),
            session_id: None,
        },
    }
}
