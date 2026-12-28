//! Which rows of the NMK lists the user folded or unfolded, stored with the workspace
//! ([`super::NmkPlace`]). Each tab has its own set, and it holds only the rows turned from how
//! their tab starts them ([`crate::nmk_view`] owns those starts), so a new task starts closed.
use super::NsTab;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The turned rows by fold key (a spec ID, "shop docs", the box 「显示已完成」). Example: task t1
/// opened in tab N, repository shop opened in 文档 -> {n: {"shop#p1/t1"}, documents: {"shop"}}.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NmkFolds {
    /// Those of tab N.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    n: BTreeSet<String>,
    /// Those of 文档.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    documents: BTreeSet<String>,
}

impl NmkFolds {
    /// Whether row `key` of tab N is open; `start`: how it starts. Example: a task (false) the user
    /// opened -> true; a repository (true) the user closed -> false.
    pub fn n_open(&self, key: &str, start: bool) -> bool {
        start != self.n.contains(key)
    }

    /// Whether row `key` of 文档 is open, where every row starts closed. Example: "shop" opened
    /// there -> true, also while tab N has it closed.
    pub fn document_open(&self, key: &str) -> bool {
        self.documents.contains(key)
    }

    /// Turn row `key` of `tab` over: open to closed or back. M has no rows that fold. Example: (N,
    /// "shop") -> n: {"shop"}, closed; again -> {}, open as it starts.
    pub fn turn(&mut self, tab: NsTab, key: &str) {
        let turned = match tab {
            NsTab::N => &mut self.n,
            NsTab::Documents => &mut self.documents,
            NsTab::M => return,
        };
        if !turned.remove(key) {
            turned.insert(key.to_owned());
        }
    }

    /// Forget the rows of nodes that are gone; `exists` knows a spec ID. Example: "shop#p1/t1" and
    /// "shop docs", only shop left -> {"shop docs"}; the box and 「已移除」 stay.
    pub fn keep(&mut self, exists: impl Fn(&str) -> bool) {
        let kept = |key: &String| {
            // A `docs/` folder's key is its document's and " docs"; no spec ID has a space.
            let node = key.split(' ').next().unwrap_or(key);
            let own = [crate::nmk_view::DONE_KEY, crate::nmk_view::REMOVED_KEY];
            own.contains(&key.as_str()) || exists(node)
        };
        self.n.retain(kept);
        self.documents.retain(kept);
    }
}
