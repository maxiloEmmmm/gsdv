//! What the center of a workspace's NMK view shows: one agent's terminal, one spec node's
//! document, the revision of one document change or the overview page. The one writer of
//! [`WorkspaceNodes::center`] (only desktop actions reach it; each change is journaled as
//! `center`); the terminal shown is the one whose output repaints the frame.
use super::*;
use crate::nmk_journal::NmkEvent;
use crate::nmk_ledger::{AgentRole, at_or_below};
use crate::nmk_model::NsTab;
use crate::nmk_tree::Level;
use crate::nmk_view::{Center, DONE_KEY, NmkAction, starts_open};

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
        if let Some(id) = center.agent() {
            self.nmk_note_opened(index, id);
        }
        let view = self.slots[index].nmk.get_or_insert_default();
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

    /// Agent `id` shows in the center: the latest of its NS, in place of the one of its role before.
    /// Example: {"main": ["m1", "n1"]} and n5 -> ["n5", "m1"].
    fn nmk_note_opened(&mut self, index: usize, id: &str) {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let Some(agent) = ledger.agents.get(id) else {
            return;
        };
        let role = |id: &str| ledger.agents.get(id).map(|agent| agent.role);
        let before = self.slots[index]
            .data
            .nmk_settings
            .place
            .opened
            .get(&agent.ns);
        let others = before.into_iter().flatten().filter(|one| {
            let other = role(one);
            other.is_some() && other != Some(agent.role)
        });
        let opened = std::iter::once(id.to_owned()).chain(others.cloned());
        let (ns, opened) = (agent.ns.clone(), opened.collect());
        let place = &mut self.slots[index].data.nmk_settings.place;
        place.opened.insert(ns, opened);
    }

    /// Agent `id` as NS `ns` has it now, with its tab: None when it is gone, belongs elsewhere or was
    /// taken off the list, and for a main dialogue, which has no tab. The rows above the document of
    /// an N unfold, so that its row shows. Example: ("main", "n5") -> Some(("n5", N)).
    fn nmk_opened_tab(&mut self, index: usize, ns: &str, id: String) -> Option<(String, NsTab)> {
        let ledger = self.nmk_ledger(index).ok()?;
        let agent = ledger.agents.get(&id).filter(|agent| agent.ns == ns)?;
        let (tab, node) = (tab_of(agent.role)?, agent.node.clone());
        if ledger
            .unlisted_by(node.as_deref().unwrap_or(&id), ns)
            .is_some()
        {
            return None;
        }
        if let Some(node) = node {
            self.nmk_unfold_above(index, &node);
        }
        Some((id, tab))
    }

    /// The user came back to `tab` of NS `ns`: the agent last opened of it, for the front end to
    /// return to; None when nothing was, or it is gone, off the list or in the center already. Tab N has
    /// the main dialogue too: whichever of it and the N showed last. An M that does not run was stopped
    /// on purpose, so it stays so. Example: n5 opened, then m1 from tab M, now (…, "main", N) ->
    /// Some("n5"); c-main opened after n5, then m1 -> Some("c-main"); (…, Documents) -> None.
    pub fn nmk_come_back(&mut self, path: &Path, ns: &str, tab: NsTab) -> Option<String> {
        let index = self.slot_index_by_path(path)?;
        let agents = &self.nmk_ledger(index).ok()?.agents;
        let opened = self.slots[index].data.nmk_settings.place.opened.get(ns)?;
        let role = |id: &String| agents.get(id).map(|one| one.role);
        let of_tab =
            |id: &&String| role(id).is_some_and(|it| tab_of(it).unwrap_or(NsTab::N) == tab);
        let id = opened.iter().find(of_tab)?.clone();
        let main = role(&id) == Some(AgentRole::Main);
        let view = self.slots[index].nmk.as_ref()?;
        if tab == NsTab::M && !view.running(&id) {
            return None;
        }
        let shown = view.center.agent() == Some(id.as_str());
        if !main {
            // Gone or off the list: nothing to return to.
            self.nmk_opened_tab(index, ns, id.clone())?;
        }
        (!shown).then_some(id)
    }

    /// The user switched to NS `ns`: the N or M the center showed last of it and its tab, for the
    /// front end to return to; None when that is its main dialogue, nothing yet, or gone. Example: n5
    /// opened in main, then a look at shop, now (…, "main") -> Some(("n5", N)).
    pub fn nmk_back_to_ns(&mut self, path: &Path, ns: &str) -> Option<(String, NsTab)> {
        let index = self.slot_index_by_path(path)?;
        let opened = self.slots[index].data.nmk_settings.place.opened.get(ns)?;
        let id = opened.first()?.clone();
        self.nmk_opened_tab(index, ns, id)
    }

    /// Whether agent `id` runs when the user comes back to it: it does already, or gsdv ended it only
    /// because they had left it. Example: n1 parked -> true; n1 stopped by the user, or not started
    /// since gsdv was -> false.
    pub(in crate::workspace::nmk) fn nmk_comes_back_running(&self, index: usize, id: &str) -> bool {
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return false;
        };
        view.running(id) || (view.parked.contains(id) && !view.live.contains_key(id))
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
    /// rows of documents that are gone are forgotten with it. The box 「显示已完成」 ticked lists down to
    /// the tasks: each closes, whatever was open before. Example: (/w, N, "shop#p1/t1") -> its steps
    /// show, also after a restart.
    pub fn nmk_turn_fold(&mut self, path: &Path, tab: NsTab, key: &str) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let slot = &mut self.slots[index];
        let folds = &mut slot.data.nmk_settings.place.folds;
        folds.turn(tab, key);
        if let Some(view) = &slot.nmk
            && tab == NsTab::N
            && key == DONE_KEY
            && folds.n_open(DONE_KEY, false)
        {
            let tasks: std::collections::BTreeSet<&str> = view
                .requirements
                .iter()
                .filter(|row| Level::of(row.kind) == Level::Task)
                .map(|row| row.spec_id.as_str())
                .collect();
            folds.close_tasks(|key| tasks.contains(key));
        }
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
