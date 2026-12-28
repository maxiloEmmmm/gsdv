//! What the center of a workspace's NMK view shows: one agent's terminal, one spec node's
//! document, the revision of one document change or the overview page. The one writer of
//! [`WorkspaceNodes::center`] (only desktop actions reach it; each change is journaled as
//! `center`); the terminal shown is the one whose output repaints the frame.
use super::*;
use crate::nmk_journal::NmkEvent;
use crate::nmk_ledger::{AgentRole, at_or_below};
use crate::nmk_model::NsTab;
use crate::nmk_tree::Level;
use crate::nmk_view::{Center, NmkAction, starts_open};

/// The tab that lists agents of `role`; a main dialogue has none. Example: N -> Some(NsTab::N).
fn tab_of(role: AgentRole) -> Option<NsTab> {
    match role {
        AgentRole::N => Some(NsTab::N),
        AgentRole::M => Some(NsTab::M),
        AgentRole::Main => None,
    }
}

impl WorkspaceRuntime {
    /// Show `center` in the workspace at `index`: the terminal shown before stops repainting
    /// the frame, the new one starts. Example: (0, Doc("shop#p1")) while n1 is shown -> n1
    /// keeps running unshown, its document is in the center; journal `center` {"doc":"shop#p1"}.
    pub(in crate::workspace::nmk) fn nmk_show(&mut self, index: usize, center: Center) {
        let path = self.slots[index].data.path.clone();
        let tab = center.agent().and_then(|id| {
            let agent = self.nmk_ledger(index).ok()?.agents.get(id)?;
            Some((agent.ns.clone(), tab_of(agent.role)?))
        });
        let view = self.slots[index].nmk.get_or_insert_default();
        if let (Some(tab), Some(id)) = (tab, center.agent()) {
            view.tab_agents.insert(tab, id.to_owned());
        }
        let previous = std::mem::replace(&mut view.center, center);
        match (previous.agent(), view.center.document()) {
            (Some(agent), true) => view.behind = Some(agent.to_owned()),
            (_, true) => {}
            (_, false) => view.behind = None,
        }
        if previous != view.center {
            let fields = match &view.center {
                Center::Agent(id) => serde_json::json!({"agent": id}),
                Center::Doc(node) => serde_json::json!({"doc": node}),
                Center::Revision(id) => serde_json::json!({"revision": id}),
                Center::Overview => serde_json::json!({"overview": true}),
                Center::Empty => serde_json::json!({}),
            };
            crate::nmk_journal::record(&path, NmkEvent::Center, fields);
        }
        if let Some(previous) = previous.agent()
            && view.center.agent() != Some(previous)
            && let Some(host) = view.live.get(previous).and_then(|node| node.host.as_ref())
        {
            host.set_event_repaint_enabled(false);
        }
        if let Some(id) = view.center.agent()
            && let Some(host) = view.live.get(id).and_then(|node| node.host.as_ref())
        {
            host.set_event_repaint_enabled(true);
        }
        self.slots[index].data.nmk_settings.place.center = self.slots[index]
            .nmk
            .as_ref()
            .map(|view| view.center.clone())
            .unwrap_or_default();
        self.mark_workspace_store_dirty();
        self.mark_render_dirty();
    }

    /// Close the document, revision or overview in the center: the agent it was opened over shows
    /// again, else nothing. Example: n1, then Doc("shop#p1"), closed -> Agent("n1"); n1 stopped
    /// meanwhile -> Empty; an agent in the center -> stays.
    pub(in crate::workspace::nmk) fn nmk_close_page(&mut self, index: usize) {
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        if !view.center.document() {
            return;
        }
        let behind = view.behind.take().filter(|id| view.live.contains_key(id));
        self.nmk_show(index, behind.map_or(Center::Empty, Center::Agent));
    }

    /// The user came back to `tab` of NS `ns`: the agent last opened of it, for the front end to
    /// open; None when nothing was, or it is gone, off the list or in the center already. An M that does not run
    /// was stopped on purpose, so it stays so. The rows above the document of an N unfold, so that its
    /// row shows. Example: n5 opened, then m1 from tab M, now (…, "main", N) -> Some("n5"); (…,
    /// Documents) -> None.
    pub fn nmk_come_back(&mut self, path: &Path, ns: &str, tab: NsTab) -> Option<String> {
        let index = self.slot_index_by_path(path)?;
        let view = self.slots[index].nmk.as_ref()?;
        let id = view.tab_agents.get(&(ns.to_owned(), tab))?.clone();
        if tab == NsTab::M && !view.running(&id) {
            return None;
        }
        let shown = view.center.agent() == Some(id.as_str());
        let ledger = self.nmk_ledger(index).ok()?;
        let node = ledger.agents.get(&id)?.node.clone();
        if ledger
            .unlisted_by(node.as_deref().unwrap_or(&id), ns)
            .is_some()
        {
            return None;
        }
        if let Some(node) = node {
            self.nmk_unfold_above(index, &node);
        }
        (!shown).then_some(id)
    }

    /// Open every closed row of tab N above document `node` and remember it. Example: step
    /// "shop#p1/t1/a1" with its task closed -> the task open.
    fn nmk_unfold_above(&mut self, index: usize, node: &str) {
        let slot = &mut self.slots[index];
        let Some(view) = slot.nmk.as_ref() else {
            return;
        };
        let folds = &mut slot.data.nmk_settings.place.folds;
        let closed: Vec<&str> = view
            .requirements
            .iter()
            .filter(|row| row.spec_id != node && at_or_below(node, &row.spec_id))
            .filter(|row| !folds.n_open(&row.spec_id, starts_open(Level::of(row.kind))))
            .map(|row| row.spec_id.as_str())
            .collect();
        if closed.is_empty() {
            return;
        }
        for key in closed {
            folds.turn(NsTab::N, key);
        }
        self.mark_workspace_store_dirty();
        self.mark_render_dirty();
    }

    /// Remember which NS and tab the front end shows in the workspace at `path`. Example: (/w,
    /// "shop", M) after a click on tab M -> stored; the same again -> nothing written.
    pub fn nmk_remember_tab(&mut self, path: &Path, ns: &str, tab: NsTab) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let place = &mut self.slots[index].data.nmk_settings.place;
        if place.ns != ns || place.tab != tab {
            place.ns = ns.to_owned();
            place.tab = tab;
            self.mark_workspace_store_dirty();
        }
    }

    /// Remember how wide the user dragged the left part of the NMK view. Example: (/w, 420)
    /// -> stored; the same again -> nothing written.
    pub fn nmk_remember_side_width(&mut self, path: &Path, points: u16) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let place = &mut self.slots[index].data.nmk_settings.place;
        if place.side_width != Some(points) {
            place.side_width = Some(points);
            self.mark_workspace_store_dirty();
        }
    }

    /// Fold or unfold row `key` in `tab` of the NMK view of the workspace at `path` and remember it;
    /// rows of documents that are gone are forgotten with it. Example: (/w, N, "shop#p1/t1") -> its
    /// steps show, also after a restart.
    pub fn nmk_turn_fold(&mut self, path: &Path, tab: NsTab, key: &str) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let slot = &mut self.slots[index];
        let folds = &mut slot.data.nmk_settings.place.folds;
        folds.turn(tab, key);
        // Before the first load nothing is known to be gone.
        if let Some(view) = slot.nmk.as_ref().filter(|view| view.loads > 0) {
            folds.keep(|node| view.requirements.iter().any(|row| row.spec_id == node));
        }
        self.mark_workspace_store_dirty();
    }

    /// Show what the center showed when gsdv last ran: an M resumes its work, a main dialogue or N
    /// waits for the user to start it. Example: stored Agent("c-shop") -> its title and how to start
    /// it; an agent the ledger no longer has, or a revision -> the center stays empty.
    pub(in crate::workspace::nmk) fn nmk_restore_center(&mut self, index: usize) {
        let shown = self.slots[index]
            .nmk
            .as_ref()
            .is_some_and(|view| view.center != Center::Empty);
        if shown {
            return;
        }
        let action = match self.slots[index].data.nmk_settings.place.center.clone() {
            Center::Agent(id) => {
                let agents = self.nmk_ledger(index).ok().map(|ledger| &ledger.agents);
                match agents
                    .and_then(|agents| agents.get(&id))
                    .map(|one| one.role)
                {
                    None => return,
                    Some(AgentRole::M) => NmkAction::OpenAgent(id),
                    Some(AgentRole::Main | AgentRole::N) => {
                        return self.nmk_show(index, Center::Agent(id));
                    }
                }
            }
            Center::Doc(node) => NmkAction::OpenDoc(node),
            Center::Overview => NmkAction::OpenOverview,
            Center::Revision(_) | Center::Empty => return,
        };
        let path = self.slots[index].data.path.clone();
        self.nmk_action(&path, action);
    }
}
