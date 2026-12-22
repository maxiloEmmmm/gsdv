//! The runtime's side of the overview page ([`crate::nmk_overview`]): its model, built from what
//! the runtime holds and reused while that stays the same.
use super::*;
use crate::data::AppLanguage;
use crate::nmk_overview::{Overview, OverviewSource, build};
use std::hash::{Hash, Hasher};

impl WorkspaceRuntime {
    /// The overview of the workspace at `path` in `language`, rebuilt only when the ledger, the
    /// loaded documents, a process, a mark or a phase changed. Example: two frames with nothing
    /// new -> the same `Arc`; a closed workspace or unreadable ledger -> None.
    pub fn nmk_overview_model(
        &mut self,
        path: &Path,
        language: AppLanguage,
    ) -> Option<Arc<Overview>> {
        let index = self.slot_index_by_path(path)?;
        let live = self.nmk_live(index);
        let slot = &self.slots[index];
        let ledger = slot.data.nmk_ledger.get().ok()?;
        let view = slot.nmk.as_ref()?;
        let (history, rev) = view.phases.history();
        let mut hasher = std::hash::DefaultHasher::new();
        slot.data.nmk_ledger.rev().hash(&mut hasher);
        Arc::as_ptr(&view.facts.graph).hash(&mut hasher);
        view.requirements.len().hash(&mut hasher);
        live.hash(&mut hasher);
        view.statuses.hash(&mut hasher);
        view.identity.hash_into(&mut hasher);
        view.remotes.hash_into(&mut hasher);
        view.lease_gate.passed().hash(&mut hasher);
        (rev, language as u8).hash(&mut hasher);
        let key = hasher.finish();
        if let Some((cached, model)) = &view.overview_cache
            && *cached == key
        {
            return Some(model.clone());
        }
        let started = std::time::Instant::now();
        let model = Arc::new(build(&OverviewSource {
            ledger,
            requirements: &view.requirements,
            graph: &view.facts.graph,
            live: &live,
            history,
            stages: &self.nmk_stages(index),
            language,
        }));
        crate::perf_log::duration_us("nmk.overview.build_us", started.elapsed());
        crate::perf_log::count("nmk.overview.build");
        self.slots[index].nmk.as_mut()?.overview_cache = Some((key, model.clone()));
        Some(model)
    }
}
