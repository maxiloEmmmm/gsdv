//! What the user took off tab N of an NS ([`crate::nmk_ledger::Ledger::unlist`]) as the views show it:
//! nothing, until the box 「显示已完成和已移除」 is ticked; then its rows at the end of the tab. Also the
//! entry of a row's menu that takes it off or puts it back.
use super::n_tab::{Folds, NLine, NTab};
use super::{MenuEntry, NmkAction, NmkView, NsView};
use crate::data::AppLanguage;
use crate::i18n;
use crate::nmk_ledger::{AgentRole, Ledger};
use crate::nmk_tree::{Row, visible};

/// One row the user took off a tab N; what went along under it is not listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removed {
    /// A document, by its row in [`NmkView::tree`].
    Document(usize),
    /// An N without a document, e.g. "n4".
    Agent(String),
}

/// What NS `ns` lost from its tab, documents first, in their order. A document that belongs to
/// another NS by now is that one's; one that is nobody's stays here. Example: shop#p1/t1 and n4
/// taken off -> [Document(2), Agent("n4")].
pub(super) fn removed(tree: &[Row], ledger: &Ledger, ns: &str) -> Vec<Removed> {
    let Some(tops) = ledger.unlisted.get(ns) else {
        return Vec::new();
    };
    let here = visible(tree, |row| row.of_ns(ns) || row.ns.is_none());
    let documents = tree
        .iter()
        .enumerate()
        .filter(|(at, row)| here[*at] && !row.reference && tops.contains(&row.node));
    let agents = tops.iter().filter(|top| {
        let agent = ledger.agents.get(*top);
        agent.is_some_and(|agent| agent.role == AgentRole::N && agent.ns == ns)
    });
    let documents = documents.map(|(at, _)| Removed::Document(at));
    documents
        .chain(agents.map(|id| Removed::Agent(id.clone())))
        .collect()
}

impl NmkView {
    /// The rows the user took off `tab`, as the end of the tab shows them while its box is ticked:
    /// marked 「已移除」, nothing folds under them. Example: shop#p1/t1 taken off -> ["shop / 导出"
    /// (Removed)].
    pub(super) fn removed_lines(
        &self,
        tab: &NTab,
        folds: Folds<'_>,
        language: AppLanguage,
    ) -> Vec<NLine> {
        let lines = tab.removed.iter().filter_map(|one| {
            let line = match one {
                Removed::Document(at) => NLine {
                    // Out of its place, so its path names it.
                    text: self.tree[*at].path.clone(),
                    ..self.document_line(tab, *at, (None, folds), language)
                },
                Removed::Agent(id) => self.agent_line(id)?,
            };
            Some(NLine {
                depth: 0,
                done: false,
                removed: true,
                active: false,
                no_m: false,
                no_m_below: false,
                state: Some(i18n::text(language, "Removed").to_owned()),
                ..line
            })
        });
        lines.collect()
    }

    /// The entry that takes a row off tab N of `ns` or puts it back: that of `row`, else of N `agent`
    /// without a document; None for what the tab does not list. Example: task 导出 listed -> "Remove
    /// from the N list"; taken off -> "Put back in the list"; a step gone with its task, m1 -> None.
    pub(super) fn listing_entry(
        &self,
        ns: &NsView,
        (row, agent): (Option<&Row>, Option<&str>),
        language: AppLanguage,
    ) -> Option<MenuEntry> {
        let (key, removed) = match (row, agent) {
            (Some(row), _) => {
                let mut tops = ns.n_tab.removed.iter();
                let top = tops.any(
                    |one| matches!(one, Removed::Document(at) if self.tree[*at].node == row.node),
                );
                // (Nor is there a list to take one off that nobody claimed.)
                if !top && (row.unlisted_from(&ns.id) || row.ns.is_none()) {
                    return None;
                }
                (&row.node, top)
            }
            (None, Some(id)) => {
                let mut tops = ns.n_tab.removed.iter();
                let top = tops.any(|one| matches!(one, Removed::Agent(one) if one == id));
                let key = &ns.n.iter().find(|n| n.id == id)?.id;
                (key, top)
            }
            (None, None) => return None,
        };
        let label = match removed {
            true => "Put back in the list",
            false => "Remove from the N list",
        };
        let action = NmkAction::SetListed {
            ns: ns.id.clone(),
            key: key.clone(),
            on: removed,
        };
        Some(MenuEntry::act(i18n::text(language, label), action))
    }
}
