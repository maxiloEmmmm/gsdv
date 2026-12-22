//! When each change, and each mark of an M, enters another phase of the overview: noticed after
//! every event, whatever caused it, written as one journal row (`phase`) and kept in memory. The
//! one writer of [`WorkspaceNodes::phases`] and of the journal's phase rows; the past is read
//! from the journal once, when an overview first shows.
use super::*;
use crate::nmk_history::History;
use crate::nmk_journal::NmkEvent;
use crate::nmk_ledger::{AgentRole, QState};
use crate::nmk_read::{Down, Phase, Stage, Why, asked, change_state, m_rows, stage};
use crate::workspace::nmk_entry::EngineStage;
use crate::workspace_env::Gate;
use std::hash::{Hash, Hasher};

/// The phases of one workspace, e.g. {seen: {"c34": Dev}, history: c34 [Dev 10:00-]}.
#[derive(Default)]
pub struct Phases {
    /// Where everything stood at the last look, by change ID or M mark.
    seen: BTreeMap<String, Stage>,
    /// Hash of what the last look depended on; the same again needs no look.
    key: Option<u64>,
    /// What this gsdv noted, after what the journal held once that was read.
    history: History,
    /// The read of the journal was started; it happens once.
    asked: bool,
    /// Counts what changed in `history`, so a view built from it knows it is old.
    rev: u64,
}

impl Phases {
    /// The past as far as known, with its revision, e.g. (c34 [Dev, Verify], 7).
    pub(super) fn history(&self) -> (&History, u64) {
        (&self.history, self.rev)
    }
}

impl WorkspaceRuntime {
    /// The M that cannot work and why, by ID; one gsdv is about to start is not listed. Example:
    /// m1 stopped by its main dialogue, m2 at a login dialog -> {m1: Stopped, m2: Unconnected}.
    fn nmk_down(&self, index: usize) -> BTreeMap<String, Down> {
        let (Ok(ledger), Some(view)) = (self.nmk_ledger(index), self.slots[index].nmk.as_ref())
        else {
            return BTreeMap::new();
        };
        let identity = self.nmk_identity_marks(index);
        ledger
            .agents
            .iter()
            .filter(|(_, agent)| agent.role == AgentRole::M)
            .filter_map(|(id, agent)| {
                let down = if view.running(id) {
                    view.live
                        .get(id)
                        .is_some_and(|node| node.unconnected)
                        .then_some(Down::Unconnected)
                } else if agent.stopped_by_main {
                    Some(Down::Stopped)
                } else if identity.contains_key(id) {
                    Some(Down::Identity)
                } else if let Some(status) = view.statuses.get(id) {
                    Some(Down::Exited(status.clone()))
                } else {
                    (view.lease_gate == Gate::Discussing).then_some(Down::Lease)
                };
                down.map(|down| (id.clone(), down))
            })
            .collect()
    }

    /// Where every open change and every mark of an M stands now. Example: d7 pending on c34,
    /// m1's target branch behind -> {"c34": You because …, "m1/behind": Stuck because …}.
    pub(super) fn nmk_stages(&self, index: usize) -> BTreeMap<String, Stage> {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return BTreeMap::new();
        };
        let down = self.nmk_down(index);
        let case = |node: &str, id: &str| self.nmk_case_title(index, node, id);
        let mut stages: BTreeMap<String, Stage> = ledger
            .changes
            .iter()
            .filter_map(|(id, change)| Some((id.clone(), stage(ledger, &down, &case, id, change)?)))
            .collect();
        for row in m_rows(ledger, &self.nmk_live(index), &self.nmk_marks(index), None) {
            let behind: Vec<String> = row.behind.iter().map(|behind| behind.note()).collect();
            let marks = [
                (
                    "unconnected",
                    crate::nmk_read::unconnected_note(row.live, &row.id),
                ),
                (
                    "identity",
                    row.no_identity
                        .as_deref()
                        .map(crate::nmk_read::identity_note),
                ),
                ("behind", (!behind.is_empty()).then(|| behind.join("；"))),
            ];
            for (mark, note) in marks {
                if let Some(note) = note {
                    let stage = Stage::because(Phase::Stuck, Why::Mark(note));
                    stages.insert(format!("{}/{mark}", row.id), stage);
                }
            }
        }
        stages
    }

    /// The title of case `id` in step `node`'s loaded document, without the word every case
    /// title ends with. Example: ("shop#p1/t1/a1b2c3", "r4p2") -> Some("重名"); unknown -> None.
    fn nmk_case_title(&self, index: usize, node: &str, id: &str) -> Option<String> {
        let (_, text) = self.nmk_doc_text(index, node)?;
        let mark = format!("{{#{id}}}");
        let line = text.lines().find(|line| line.trim_end().ends_with(&mark))?;
        let title = line.trim_end().strip_suffix(&mark)?;
        let title = title.trim_start_matches('#').trim();
        Some(title.strip_suffix(" case").unwrap_or(title).to_owned())
    }

    /// Note what entered another phase since the last look, once the M processes are in line with
    /// the ledger (before that every M looks down). Example: c34's `--cmd` failed on 「重名」 -> a
    /// row {"of":"c34","phase":"dev","why":{"case":"重名"}}; c34 landed -> {"of":"c34",
    /// "phase":null}; nothing new -> nothing.
    pub(super) fn nmk_note_phases(&mut self, index: usize) {
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return;
        };
        let settled = match view.lease_gate {
            Gate::Unchecked => false,
            Gate::Passed => view.reconciled.is_some(),
            Gate::Discussing => true,
        };
        if view.engine() != EngineStage::Ready || !settled {
            return;
        }
        let mut hasher = std::hash::DefaultHasher::new();
        self.slots[index].data.nmk_ledger.rev().hash(&mut hasher);
        self.nmk_down(index).hash(&mut hasher);
        view.identity.hash_into(&mut hasher);
        view.remotes.hash_into(&mut hasher);
        let key = Some(hasher.finish());
        if view.phases.key == key {
            return;
        }
        let started = std::time::Instant::now();
        let stages = self.nmk_stages(index);
        crate::perf_log::duration_us("nmk.phases.look_us", started.elapsed());
        crate::perf_log::count("nmk.phases.look");
        let seen = &view.phases.seen;
        let now = crate::file_sink::now_ms();
        let mut rows: Vec<(String, Option<u64>, Option<Stage>)> = Vec::new();
        for (of, stage) in &stages {
            if seen.get(of) != Some(stage) {
                let since = match seen.contains_key(of) {
                    true => None,
                    false => self.nmk_phase_since(index, of, stage),
                };
                rows.push((of.clone(), since, Some(stage.clone())));
            }
        }
        let over = seen.keys().filter(|of| !stages.contains_key(*of));
        rows.extend(over.map(|of| (of.clone(), None, None)));
        let path = self.slots[index].data.path.clone();
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        let phases = &mut view.phases;
        phases.key = key;
        phases.seen = stages;
        phases.rev += u64::from(!rows.is_empty());
        for (of, since, stage) in rows {
            let mut row = serde_json::json!({
                "of": of,
                "phase": stage.as_ref().map(|stage| stage.phase),
            });
            if let Some(why) = stage.as_ref().and_then(|stage| stage.why.as_ref()) {
                row["why"] = serde_json::json!(why);
            }
            if let Some(since) = since {
                row["since"] = since.into();
            }
            crate::nmk_journal::record_at(&path, NmkEvent::Phase, now, row);
            phases.history.note(&of, now, since, stage);
        }
    }

    /// Since when the ledger says change `of` is where it is, for the first row about it.
    /// Example: d7 asked on it at 10:40 -> 10:40; an M mark -> None.
    fn nmk_phase_since(&self, index: usize, of: &str, stage: &Stage) -> Option<u64> {
        let ledger = self.nmk_ledger(index).ok()?;
        let change = ledger.changes.get(of)?;
        if stage.phase == Phase::You {
            let question = ledger.questions.get(asked(ledger, of, change)?)?;
            return (question.state == QState::Pending).then_some(question.at);
        }
        change_state(ledger, of, change).1
    }

    /// Read the past from the journal in the background, the first time an overview shows it.
    /// Example: the click on 概览 -> a job, then [`RuntimeEvent::History`]; the next click ->
    /// nothing.
    pub fn nmk_want_history(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        let phases = &mut self.slots[index].nmk.get_or_insert_default().phases;
        if std::mem::replace(&mut phases.asked, true) {
            return;
        }
        let Some(dir) = crate::nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let journal = dir.join("events.jsonl");
            let read = crate::task::spawn_blocking(move || crate::nmk_history::read(&journal));
            match read.await {
                Ok(Ok(history)) => {
                    (tx)(RuntimeEvent::History(path, history));
                }
                Ok(Err(error)) => log::warn!("NMK could not read its journal: {error}"),
                Err(error) => log::warn!("NMK could not read its journal: {error}"),
            }
        });
    }

    /// Put the past the journal held before what this gsdv noted. Example: c31 landed yesterday
    /// -> its bars show.
    pub(super) fn nmk_history_read(&mut self, path: &Path, history: History) {
        if let Some(view) = self.nmk_view_mut(path) {
            view.phases.history.absorb(history);
            view.phases.rev += 1;
        }
        self.mark_render_dirty();
    }

    /// The journal's last row of the workspace at `index`: gsdv quits or closes it, and nothing
    /// moves until its next `open`. Example: quit at 22:10 with c34 in Dev -> its bar ends at
    /// 22:10.
    pub fn nmk_let_go(&mut self, index: usize) {
        let slot = &self.slots[index];
        let runs = slot
            .nmk
            .as_ref()
            .is_some_and(|view| view.engine() == EngineStage::Ready);
        if runs {
            let row = serde_json::json!({});
            crate::nmk_journal::record(&slot.data.path, NmkEvent::Close, row);
        }
    }
}
