//! The runtime's side of the NMK view model ([`crate::nmk_view`]): each agent's process as the
//! reads see it, and the view built from what the runtime holds, reused while its inputs stay
//! the same.
use super::*;
use crate::data::WorkspaceActivity;
use crate::nmk_read::{Live, Marks};
use crate::nmk_view::{NmkView, ViewSource};
use std::hash::{Hash, Hasher};

impl WorkspaceNodes {
    /// The revision the center shows, e.g. center Revision(17) -> row 17's; Agent("n1") -> None.
    fn shown_revision(&self) -> Option<&Arc<crate::nmk_doc_diff::Revision>> {
        let id = self.center.revision()?;
        self.revision.as_ref().filter(|shown| shown.row.id == id)
    }
}

impl WorkspaceRuntime {
    /// Each ledger agent's process in the workspace at `index`, e.g. {"c-main": running idle,
    /// "m1": not running}; an unreadable ledger gives none.
    pub(super) fn nmk_live(&self, index: usize) -> BTreeMap<String, Live> {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return BTreeMap::new();
        };
        let nodes = self.slots[index].nmk.as_ref();
        ledger
            .agents
            .keys()
            .map(|id| {
                let node = nodes.and_then(|view| view.live.get(id));
                let running = nodes.is_some_and(|view| view.running(id));
                let live = Live {
                    running,
                    unconnected: running && node.is_some_and(|node| node.unconnected),
                    activity: node.map(|node| node.activity).unwrap_or_default(),
                    spinning: node.is_some_and(|node| node.spinning),
                };
                (id.clone(), live)
            })
            .collect()
    }

    /// What goes on in the N:M:K of the workspace at `index`, for places outside its view: the most
    /// pressing activity of its agents and how many items wait for the user. Example: m1 busy, n1
    /// idle, d1 pending -> (Busy, 1); NMK never started -> (Unknown, 0).
    pub fn nmk_brief(&self, index: usize) -> (WorkspaceActivity, usize) {
        let activity = self
            .nmk_live(index)
            .values()
            .filter(|live| live.running)
            .map(|live| live.activity)
            .fold(WorkspaceActivity::Unknown, WorkspaceActivity::min);
        let asked = self
            .nmk_ledger(index)
            .map_or(0, |ledger| ledger.pending(None).len());
        (activity, asked)
    }

    /// What the runtime found beside the ledger for the M rows of the workspace at `index`, e.g.
    /// {no_identity: {m1: "…"}, behind: {}}.
    pub(super) fn nmk_marks(&self, index: usize) -> Marks {
        Marks {
            no_identity: self.nmk_identity_marks(index),
            behind: self.nmk_behind_marks(index),
            verifying: self.nmk_verifying(index),
        }
    }

    /// Why the ledger of the workspace at `path` cannot be read, for the place the NMK view
    /// would be. Example: a ledger.json with an unknown field type -> Some("<dir>/ledger.json:
    /// missing field `branch` …"); a readable or fresh ledger -> None.
    pub fn nmk_ledger_unreadable(&self, path: &Path) -> Option<String> {
        let index = self.slot_index_by_path(path)?;
        self.slots[index]
            .data
            .nmk_ledger
            .get()
            .err()
            .map(str::to_owned)
    }

    /// The NMK view of the workspace at `path`, rebuilt only when the ledger, the loaded tree,
    /// a process, a status, the center or a mark changed.
    /// Example: two frames with
    /// nothing new -> the same `Arc`; a closed workspace or unreadable ledger -> None.
    pub fn nmk_view_model(&mut self, path: &Path) -> Option<Arc<NmkView>> {
        let index = self.slot_index_by_path(path)?;
        let live = self.nmk_live(index);
        let slot = &self.slots[index];
        let ledger = slot.data.nmk_ledger.get().ok()?;
        let view = slot.nmk.as_ref()?;
        let mut hasher = std::hash::DefaultHasher::new();
        slot.data.nmk_ledger.rev().hash(&mut hasher);
        view.loads.hash(&mut hasher);
        for (id, live) in &live {
            (id, live).hash(&mut hasher);
        }
        view.statuses.hash(&mut hasher);
        view.identity.hash_into(&mut hasher);
        view.remotes.hash_into(&mut hasher);
        view.center.hash(&mut hasher);
        self.nmk_verifying(index).hash(&mut hasher);
        let revision = view.shown_revision();
        revision.map(|shown| shown.stamp()).hash(&mut hasher);
        let key = hasher.finish();
        if let Some((cached, model)) = &view.view_cache
            && *cached == key
        {
            return Some(model.clone());
        }
        let marks = self.nmk_marks(index);
        let model = Arc::new(crate::nmk_view::build(&ViewSource {
            ledger,
            live: &live,
            marks: &marks,
            requirements: &view.requirements,
            graph: &view.facts.graph,
            statuses: &view.statuses,
            center: &view.center,
            revision,
        }));
        self.slots[index].nmk.as_mut()?.view_cache = Some((key, model.clone()));
        Some(model)
    }
}
