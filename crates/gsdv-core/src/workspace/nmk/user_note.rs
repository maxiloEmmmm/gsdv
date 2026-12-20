//! The user's words about a document node (the TUI tree's 「改」): one note for the N that owns
//! the node, through the normal mailbox path (an N that is not running gets it when it starts).
use super::*;
use crate::nmk_model::WORKSPACE_N;

impl WorkspaceRuntime {
    /// Send `text` the user typed about node `id` to its owner N ([`Self::nmk_owner_of`]; the
    /// workspace N when the load has no such node) as one undeduplicated note naming the node.
    /// Example: ("n-…-t001", "先做后端") on task orbitws#p001/t001 「fav」 under `意图：fav-delete`
    /// -> n-i-fav-delete reads 「用户对 orbitws#p001/t001 fav 说：先做后端」.
    pub(super) fn nmk_user_note(&mut self, index: usize, id: &str, text: &str) {
        let node = self.nmk_requirement(index, id);
        let name = node.map_or_else(
            || id.to_owned(),
            |node| {
                let place = if node.spec_id.is_empty() {
                    &node.path
                } else {
                    &node.spec_id
                };
                format!("{place} {}", node.label)
            },
        );
        let owner = self
            .nmk_owner_of(index, id)
            .unwrap_or_else(|| WORKSPACE_N.to_owned());
        self.nmk_notify_news(index, &owner, format!("用户对 {name} 说：{text}"));
    }
}
