//! Frontend work a core transition leaves behind; the frontend drains it after each event.
use super::*;

/// How an NMK git problem is presented. Example: `TooOld` on entry -> `EntryError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NmkNoticeKind {
    /// Opening the N:M:K view failed: a dismissable modal owned by that workspace.
    EntryError,
    /// A background start failed: a notice while the Agents view goes on.
    EngineUnavailable,
}

/// One frontend-owned side effect of a core state change, applied in the same drain.
///
/// Example: `Presentation::Models("/r")` -> `Effect::NmkModels("/r")` -> GUI opens its dialog.
#[derive(Debug)]
pub enum Effect {
    /// Present an NMK git problem in the frontend's own surface.
    NmkNotice {
        /// Workspace the problem belongs to.
        path: PathBuf,
        /// Message already worded in the app language.
        message: String,
        /// Modal on entry or notice for a background start.
        kind: NmkNoticeKind,
    },
    /// Open the NMK model settings of this workspace.
    NmkModels(PathBuf),
    /// Restyle the frontend for this theme, e.g. spotlight forces Dark.
    Theme(ThemeMode),
    /// Wake the frontend after this delay for a business deadline (GUI only; the TUI loop
    /// registers its own deadlines).
    WakeAfter(Duration),
    /// Stat the files charts read (`file=`, fetch data) and rebuild the changed blocks.
    CheckChartFiles(FileCheckMode),
    /// A workspace joined the rail; the GUI applies its runtime fonts.
    WorkspaceOpened(WorkspaceId),
    /// The workspace root changed; the frontend drops what it derived from the old root.
    WorkspaceReset(WorkspaceId),
    /// The workspace left the rail at this rail position; the frontend drops its derived state
    /// and retargets index-addressed native layers.
    WorkspaceClosed {
        /// Id of the removed workspace.
        ws: WorkspaceId,
        /// Rail position it had, e.g. closing the middle of three -> 1.
        position: usize,
    },
    /// The open document of this workspace was dropped (its file was deleted); the frontend
    /// drops its editor and preview of it.
    DocumentReset(WorkspaceId),
    /// Pixels for this path are ready; the GUI uploads a texture.
    ImageReady(PathBuf),
    /// Pixels for this path left the cache (evicted, released or failed); the GUI drops its texture.
    ImageEvicted(PathBuf),
    /// Read and parse a Markdown document off the UI thread; the frontend's own task (the GUI
    /// also lays out its preview) reports `DocumentLoaded`.
    LoadDocument {
        /// Workspace whose document loads.
        ws: WorkspaceId,
        /// Workspace-relative path, e.g. `docs/a.md`.
        path: PathBuf,
        /// Absolute path to read, e.g. `/r/docs/a.md`.
        absolute: PathBuf,
        /// Outline collapse state to apply with the result.
        collapsed: bool,
    },
}

impl WorkspaceController {
    /// Leave work for the frontend's next drain. Example: entry error -> `NmkNotice`.
    pub(crate) fn push_effect(&mut self, effect: Effect) {
        self.effects.push(effect);
    }

    /// Hand every pending effect to the frontend, oldest first. Example: two notices -> both, queue empty.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    /// Whether effects wait for the frontend. Example: right after `take_effects` -> false.
    pub fn has_effects(&self) -> bool {
        !self.effects.is_empty()
    }
}
