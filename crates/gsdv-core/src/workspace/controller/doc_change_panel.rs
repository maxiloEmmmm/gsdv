//! The document change Live Panel: the diff of one row of the feed, docked right, opened by
//! clicking the row under the reply list. Opening marks the row read (runtime); the diff is
//! read in the background and comes back as [`DocChangeEvent::Diff`]. Drain-side only:
//! building the Markdown is string formatting of one diff.
use super::*;
use crate::panel::protocol::parse_event;
use crate::workspace::nmk::doc_change::{DocDiffJob, read_diff};
use serde_json::json;

/// Panel id of the document change panel in every workspace.
pub const PANEL: &str = "nmk-doc-change";

/// Panel block id of the diff.
const BLOCK: &str = "diff";

/// A document change panel request.
pub enum DocChangeEvent {
    /// Show row `id`'s diff, e.g. the user clicked 「导出按钮：导出只保留 CSV」.
    Open {
        /// Workspace root.
        workspace: PathBuf,
        /// The feed row.
        id: u64,
    },
    /// The background read of a row's diff finished.
    Diff {
        /// Workspace root.
        workspace: PathBuf,
        /// The feed row.
        id: u64,
        /// The diff text, or why git could not read it.
        diff: Result<String, String>,
    },
}

/// Which row the panel shows (runtime state, not persisted).
#[derive(Default)]
pub struct DocChangePanel {
    /// (workspace, row, its Markdown without the diff) shown last; None while closed.
    shown: Option<(PathBuf, crate::nmk_doc_change::NmkDocChange)>,
}

impl WorkspaceController {
    /// Handle a document change panel request (drain: memory only; git runs in the background).
    /// Example: Open(/w, 17) -> row 17 read, the panel shows its title and 「正在读取差异…」, then
    /// Diff(/w, 17, Ok(text)) -> the diff block.
    pub fn handle_doc_change_event(&mut self, event: DocChangeEvent) {
        match event {
            DocChangeEvent::Open { workspace, id } => {
                let Some(job) = self.workspace.nmk_open_doc_change(&workspace, id) else {
                    return;
                };
                let loading = crate::i18n::text(self.app_language, "Loading diff…");
                let text = job
                    .row
                    .markdown("")
                    .replace("（这次提交没有文本差异）", loading);
                self.doc_change_panel.shown = Some((workspace.clone(), job.row.clone()));
                self.deliver_doc_change(&workspace, &job.row.label, text, true);
                self.spawn_doc_diff(workspace, id, job);
            }
            DocChangeEvent::Diff {
                workspace,
                id,
                diff,
            } => {
                let Some((shown, row)) = self.doc_change_panel.shown.clone() else {
                    return;
                };
                // Closed meanwhile, or another row opened: the late diff goes nowhere.
                let open = self
                    .panels
                    .workspace(&workspace)
                    .and_then(|panels| panels.panel(PANEL))
                    .is_some();
                if shown != workspace || row.id != id || !open {
                    return;
                }
                let text = match diff {
                    Ok(diff) => row.markdown(&diff),
                    Err(error) => row.markdown(&format!("git: {error}")),
                };
                self.deliver_doc_change(&workspace, &row.label, text, false);
            }
        }
    }

    /// Read one row's diff off the drain; the result comes back as [`DocChangeEvent::Diff`].
    fn spawn_doc_diff(&self, workspace: PathBuf, id: u64, job: DocDiffJob) {
        let tx = self.events.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let diff = read_diff(&job).await;
            let _ = tx.send(AppEvent::NmkDocChange(DocChangeEvent::Diff {
                workspace,
                id,
                diff,
            }));
        });
    }

    /// Lay the panel out with one Markdown block titled after the row; `select` brings it to
    /// the front (a click).
    /// Example: ("导出按钮", "## 导出按钮 …", true) -> a right-docked panel 「文档变更 · 导出按钮」.
    fn deliver_doc_change(&mut self, workspace: &Path, label: &str, text: String, select: bool) {
        let title = format!(
            "{} · {label}",
            crate::i18n::text(self.app_language, "Document changes")
        );
        let blocks = [json!({"id": BLOCK, "type": "md", "text": text, "autoFit": true})];
        let event = json!({"op": "layout", "title": title, "layout": "right", "blocks": blocks});
        let events: Vec<_> = parse_event(&event).into_iter().collect();
        let (work, errors) = self
            .panels
            .apply_owned(workspace, PANEL, events, Instant::now());
        for error in errors {
            log::warn!("nmk doc change panel: {error}");
        }
        if select && self.workspace.slots[self.active_workspace()].data.path == workspace {
            let select = crate::panel::host::PanelUiCommand::Select(PANEL.to_owned());
            self.handle_panel_event(PanelAppEvent::Ui(select));
        }
        self.sync_live_panel_overlay();
        self.render_dirty = true;
        for (workspace, item) in work {
            self.dispatch_panel_work(workspace, item);
        }
    }
}
