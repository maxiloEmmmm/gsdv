//! The open panels of each workspace on disk, so they are back after gsdv restarts:
//! `<store dir>/workspaces/<key>/panels/<panel>.json` plus `index.json` (tab order and the front
//! panel). A panel the user closes loses its file; a closed workspace loses the folder.
//!
//! One background task owns the files and works through its jobs in order. The controller only
//! notices what changed since the last write, at most every [`SAVE_EVERY`].
use super::*;
use crate::panel::model::Panel;
use crate::panel::protocol::PanelLayout;
use crate::panel::saved::{SavedPanel, SavedPanels};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// Shortest time between two writes; a killed gsdv loses at most this much.
const SAVE_EVERY: Duration = Duration::from_secs(2);
/// How long quitting waits for the last write.
const EXIT_WAIT: Duration = Duration::from_secs(1);
/// Name of the file with the tab order.
const INDEX: &str = "index.json";

/// The tab order of a workspace's panels, e.g. {order: ["plan", "bench"], active: "plan"}.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Index {
    /// Panel IDs in tab order.
    order: Vec<String>,
    /// The one in front.
    active: Option<String>,
}

/// What of a panel its file depends on: when it differs, the panel is written again.
#[derive(Debug, Clone, PartialEq)]
struct Mark {
    /// Content revision.
    rev: u64,
    /// Folded away.
    hidden: bool,
    /// Where the user moved it.
    layout: Option<PanelLayout>,
    /// The share the user dragged it to.
    split: Option<f32>,
    /// The terminal that wrote it.
    terminal: Option<String>,
}

impl Mark {
    /// The mark of `panel` as it is now, e.g. rev 7, shown, never moved.
    fn of(panel: &Panel) -> Self {
        Self {
            rev: panel.rev,
            hidden: panel.hidden,
            layout: panel.user_layout,
            split: panel.user_split,
            terminal: panel.terminal.clone(),
        }
    }
}

/// One open workspace.
#[derive(Debug, Default)]
struct Space {
    /// Its files were read: only from then on may they be written.
    ready: bool,
    /// Panels that have a file; None is one to write again in any case.
    files: HashMap<String, Option<Mark>>,
    /// The index on disk.
    index: Index,
}

/// What the task does, in order.
enum Job {
    /// Read a workspace's panels and send them as [`PanelAppEvent::Restored`].
    Load {
        /// The workspace, e.g. "/w".
        workspace: PathBuf,
        /// Its panel folder.
        dir: PathBuf,
        /// The app event queue.
        events: AppEventSender,
    },
    /// Write the changed panels, remove the closed ones, then the index.
    Save {
        /// Panel folder.
        dir: PathBuf,
        /// Panels to write; their chart rows are shared, not copied.
        panels: Vec<Panel>,
        /// IDs of panels closed since the last write.
        closed: Vec<String>,
        /// The new index.
        index: Index,
    },
    /// The workspace was closed: drop its folder.
    Remove(PathBuf),
    /// Say that everything before this is done.
    Flush(oneshot::Sender<()>),
}

/// The controller's side: what is on disk, and the way to the task.
#[derive(Default)]
pub struct PanelStore {
    /// The task's queue, from the first workspace on.
    jobs: Option<UnboundedSender<Job>>,
    /// Open workspaces by path.
    spaces: HashMap<PathBuf, Space>,
    /// Host revision looked at last.
    seen: u64,
    /// When the oldest change not written yet was noticed.
    dirty_at: Option<Instant>,
}

impl PanelStore {
    /// A workspace's files were read. They count as outdated, so what came back is written once
    /// in its new state (a running panel is an interrupted one now) and what did not come back
    /// loses its file. Example: ("/w", [plan]) -> "/w" ready.
    pub(super) fn restored(&mut self, workspace: &Path, saved: &SavedPanels) {
        if let Some(space) = self.spaces.get_mut(workspace) {
            space.ready = true;
            space.files = saved
                .panels
                .iter()
                .map(|panel| (panel.id.clone(), None))
                .collect();
        }
    }

    /// The workspace was closed: its panels are gone for good. Example: "/w" -> folder removed.
    pub(super) fn forget(&mut self, workspace: &Path) {
        if self.spaces.remove(workspace).is_some()
            && let (Some(jobs), Some(dir)) = (&self.jobs, folder(workspace))
        {
            let _ = jobs.send(Job::Remove(dir));
        }
    }

    /// Queue what changed in `workspace` since its last write, e.g. one panel edited and one
    /// closed -> Save {panels: [edited], closed: [id]}; nothing changed -> no job.
    fn save(&mut self, workspace: &Path, panels: Option<&WorkspacePanels>) {
        let (Some(jobs), Some(dir), Some(space)) = (
            &self.jobs,
            folder(workspace),
            self.spaces.get_mut(workspace),
        ) else {
            return;
        };
        if !space.ready {
            return;
        }
        let open = panels.map(WorkspacePanels::panels).unwrap_or_default();
        let index = Index {
            order: open.iter().map(|panel| panel.id.clone()).collect(),
            active: panels
                .and_then(WorkspacePanels::active_id)
                .map(str::to_owned),
        };
        let mut changed = Vec::new();
        for panel in open {
            let mark = Some(Mark::of(panel));
            if space.files.get(&panel.id) != Some(&mark) {
                changed.push(panel.clone());
                space.files.insert(panel.id.clone(), mark);
            }
        }
        let closed: Vec<String> = space
            .files
            .keys()
            .filter(|id| !index.order.contains(id))
            .cloned()
            .collect();
        for id in &closed {
            space.files.remove(id);
        }
        if changed.is_empty() && closed.is_empty() && index == space.index {
            return;
        }
        space.index = index.clone();
        let _ = jobs.send(Job::Save {
            dir,
            panels: changed,
            closed,
            index,
        });
    }
}

/// Shared panel persistence operations for a workspace event loop.
impl WorkspaceController {
    /// Read the panels of workspaces that opened, and write what changed once it is due.
    /// Example: two workspaces at start -> two Load jobs; a panel edited 2 s ago -> one Save.
    pub fn process_panel_store(&mut self) {
        for slot in &self.workspace.slots {
            let path = &slot.data.path;
            if self.panel_store.spaces.contains_key(path) {
                continue;
            }
            self.panel_store
                .spaces
                .insert(path.clone(), Space::default());
            if let Some(dir) = folder(path) {
                let runtime = &self.workspace.background_runtime;
                let jobs = self.panel_store.jobs.get_or_insert_with(|| {
                    let (tx, rx) = unbounded_channel();
                    crate::task::spawn_on(runtime, run(rx));
                    tx
                });
                let _ = jobs.send(Job::Load {
                    workspace: path.clone(),
                    dir,
                    events: self.events.clone(),
                });
            }
        }
        let rev = self.panels.rev();
        if self.panel_store.seen != rev {
            self.panel_store.seen = rev;
            self.panel_store.dirty_at.get_or_insert_with(Instant::now);
        }
        if self
            .panel_store
            .dirty_at
            .is_some_and(|at| at.elapsed() >= SAVE_EVERY)
        {
            self.save_panels();
        }
    }

    /// Time until the next write, e.g. a change 500 ms ago -> 1.5 s; nothing changed -> None.
    pub fn next_panel_store_delay(&self) -> Option<Duration> {
        let store = &self.panel_store;
        match store.dirty_at {
            Some(at) => Some(SAVE_EVERY.saturating_sub(at.elapsed())),
            None => (store.seen != self.panels.rev()).then_some(SAVE_EVERY),
        }
    }

    /// Queue the changes of every open workspace.
    fn save_panels(&mut self) {
        self.panel_store.dirty_at = None;
        for slot in &self.workspace.slots {
            let path = &slot.data.path;
            self.panel_store.save(path, self.panels.workspace(path));
        }
    }

    /// Write what is left and wait for it when gsdv ends. Example: a panel opened half a second
    /// before quitting -> its file is there.
    pub(super) fn flush_panel_store(&mut self) {
        self.save_panels();
        let Some(jobs) = &self.panel_store.jobs else {
            return;
        };
        let (done, written) = oneshot::channel();
        if jobs.send(Job::Flush(done)).is_ok() {
            let _ = self
                .workspace
                .background_runtime
                .block_on(async move { tokio::time::timeout(EXIT_WAIT, written).await });
        }
    }
}

/// The panel folder of a workspace, e.g. /w -> ~/.gsdv/workspaces/3c8f…/panels; None where nothing
/// is stored (tests).
fn folder(workspace: &Path) -> Option<PathBuf> {
    Some(data::workspace_store_dir(workspace)?.join("panels"))
}

/// The file of panel `id`; IDs are free text, so its name is a hash, e.g. "plan" -> "91c0….json".
fn file_name(id: &str) -> String {
    format!("{:016x}.json", xxhash_rust::xxh3::xxh3_64(id.as_bytes()))
}

/// Work through the jobs until the controller is gone.
async fn run(mut jobs: UnboundedReceiver<Job>) {
    while let Some(job) = jobs.recv().await {
        match job {
            Job::Load {
                workspace,
                dir,
                events,
            } => {
                let saved = load(&dir).await;
                let _ = events.send(AppEvent::Panel(PanelAppEvent::Restored {
                    workspace,
                    saved,
                }));
            }
            Job::Save {
                dir,
                panels,
                closed,
                index,
            } => {
                if let Err(error) = save(&dir, panels, &closed, &index).await {
                    log::warn!("panels in {} were not saved: {error}", dir.display());
                }
            }
            Job::Remove(dir) => {
                let _ = tokio::fs::remove_dir_all(&dir).await;
            }
            Job::Flush(done) => {
                let _ = done.send(());
            }
        }
    }
}

/// Read the panels in `dir` in tab order; a file that cannot be read stays where it is and is
/// left out. Example: no folder -> nothing.
async fn load(dir: &Path) -> SavedPanels {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return SavedPanels::default();
    };
    let mut panels = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json") || path.ends_with(INDEX) {
            continue;
        }
        match read::<SavedPanel>(&path).await {
            Ok(panel) => panels.push(panel),
            Err(error) => log::warn!("saved panel {}: {error}", path.display()),
        }
    }
    let index = read::<Index>(&dir.join(INDEX)).await.unwrap_or_default();
    let place = |id: &str| index.order.iter().position(|one| one == id);
    panels.sort_by_key(|panel| place(&panel.id).unwrap_or(usize::MAX));
    SavedPanels {
        panels,
        active: index.active,
    }
}

/// Write `panels` and the index and remove the closed ones' files, each file whole or not at all.
async fn save(
    dir: &Path,
    panels: Vec<Panel>,
    closed: &[String],
    index: &Index,
) -> std::io::Result<()> {
    tokio::fs::create_dir_all(dir).await?;
    for panel in panels {
        let path = dir.join(file_name(&panel.id));
        // Building the JSON of thousands of rows is CPU work.
        let text = crate::task::spawn_blocking(move || {
            serde_json::to_vec(&SavedPanel::of(&panel, Instant::now()))
        })
        .await
        .map_err(std::io::Error::other)??;
        write(&path, &text).await?;
    }
    for id in closed {
        let _ = tokio::fs::remove_file(dir.join(file_name(id))).await;
    }
    write(&dir.join(INDEX), &serde_json::to_vec(index)?).await
}

/// Read one JSON file, e.g. index.json -> Index.
async fn read<T: serde::de::DeserializeOwned>(path: &Path) -> std::io::Result<T> {
    Ok(serde_json::from_slice(&tokio::fs::read(path).await?)?)
}

/// Replace `path` with `text` through a temporary file beside it.
async fn write(path: &Path, text: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension("tmp");
    tokio::fs::write(&temporary, text).await?;
    tokio::fs::rename(&temporary, path).await
}
