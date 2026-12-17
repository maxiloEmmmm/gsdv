//! The reply Live Panel, docked right, the one panel the reply list opens: a document change
//! row's diff (clicking a feed row, which marks it read; the diff is read in the background and
//! comes back as [`ReplyPanelEvent::Diff`]) or an N's questions for the user (clicking its
//! question row: question, choices, pick and the `--detail-file` Markdown). Questions follow
//! the ledger while shown. Drain-side only: building the Markdown is string formatting.
use super::*;
use crate::panel::protocol::parse_event;
use crate::workspace::nmk::doc_change::{DocDiffJob, read_diff};
use serde_json::json;

/// Panel id of the reply panel in every workspace.
pub const PANEL: &str = "nmk-reply";

/// Panel block id of the Markdown.
const BLOCK: &str = "body";

/// A reply panel request.
pub enum ReplyPanelEvent {
    /// Show row `id`'s diff, e.g. the user clicked 「导出按钮：导出只保留 CSV」.
    Doc {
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
    /// Show N `n`'s questions for the user, e.g. the user clicked 「问题 [详情] 任务存哪？」.
    Questions {
        /// Workspace root.
        workspace: PathBuf,
        /// The N that asks, e.g. "n-…-ab12".
        n: String,
    },
}

/// What the panel shows.
#[derive(Clone)]
enum Shown {
    /// A document change row (its Markdown without the diff).
    Doc(crate::nmk_doc_change::NmkDocChange),
    /// An N's questions: the N and the Markdown delivered last.
    Questions {
        /// The N, e.g. "n-…-ab12".
        n: String,
        /// The panel text delivered last, to skip unchanged refreshes.
        text: String,
    },
}

/// What the reply panel shows (runtime state, not persisted).
#[derive(Default)]
pub struct ReplyPanel {
    /// (workspace, content) shown last; None while closed.
    shown: Option<(PathBuf, Shown)>,
    /// Ledger revision the questions were built at.
    seen: u64,
}

impl WorkspaceController {
    /// Handle a reply panel request (drain: memory only; git runs in the background).
    /// Example: Doc(/w, 17) -> row 17 read, the panel shows its title and 「正在读取差异…」, then
    /// Diff(/w, 17, Ok(text)) -> the diff block; Questions(/w, n-a) -> 「问题 · Storage」 with
    /// its questions and their details.
    pub fn handle_reply_panel_event(&mut self, event: ReplyPanelEvent) {
        match event {
            ReplyPanelEvent::Doc { workspace, id } => {
                let Some(job) = self.workspace.nmk_open_doc_change(&workspace, id) else {
                    return;
                };
                let loading = crate::i18n::text(self.app_language, "Loading diff…");
                let text = job
                    .row
                    .markdown("")
                    .replace("（这次提交没有文本差异）", loading);
                let title = self.reply_title("Document changes", &job.row.label);
                self.reply_panel.shown = Some((workspace.clone(), Shown::Doc(job.row.clone())));
                self.deliver_reply(&workspace, title, text, true);
                self.spawn_doc_diff(workspace, id, job);
            }
            ReplyPanelEvent::Diff {
                workspace,
                id,
                diff,
            } => {
                // Closed meanwhile, or something else opened: the late diff goes nowhere.
                let Some((shown, Shown::Doc(row))) = self.reply_panel.shown.clone() else {
                    return;
                };
                if shown != workspace || row.id != id || !self.reply_open(&workspace) {
                    return;
                }
                let text = match diff {
                    Ok(diff) => row.markdown(&diff),
                    Err(error) => row.markdown(&format!("git: {error}")),
                };
                let title = self.reply_title("Document changes", &row.label);
                self.deliver_reply(&workspace, title, text, false);
            }
            ReplyPanelEvent::Questions { workspace, n } => {
                self.reply_panel.seen = self.workspace.ledger_rev;
                let Some((title, text)) = self.questions_view(&workspace, &n) else {
                    return;
                };
                self.reply_panel.shown = Some((
                    workspace.clone(),
                    Shown::Questions {
                        n,
                        text: text.clone(),
                    },
                ));
                self.deliver_reply(&workspace, title, text, true);
            }
        }
    }

    /// After each drain event: a questions panel follows the ledger (answered or withdrawn
    /// questions leave, new ones join); a closed panel is forgotten. Example: the N answers d7
    /// while its panel is open -> the panel reads 「没有要你回答的问题」.
    pub fn observe_reply_panel(&mut self) {
        if self.reply_panel.seen == self.workspace.ledger_rev {
            return;
        }
        self.reply_panel.seen = self.workspace.ledger_rev;
        let Some((workspace, Shown::Questions { n, text })) = self.reply_panel.shown.clone() else {
            return;
        };
        if !self.reply_open(&workspace) {
            self.reply_panel.shown = None;
            return;
        }
        let Some((title, fresh)) = self.questions_view(&workspace, &n) else {
            return;
        };
        if fresh != text {
            self.reply_panel.shown = Some((
                workspace.clone(),
                Shown::Questions {
                    n,
                    text: fresh.clone(),
                },
            ));
            self.deliver_reply(&workspace, title, fresh, false);
        }
    }

    /// The title and Markdown of N `n`'s questions; None when the workspace is not open.
    /// Example: (/w, n-a with d7) -> ("问题 · Storage", "## 任务存哪？…").
    fn questions_view(&self, workspace: &Path, n: &str) -> Option<(String, String)> {
        let index = self.workspace.slot_index_by_path(workspace)?;
        let state = &self.workspace.slots[index].data.nmk;
        let label = self
            .workspace
            .nmk_view(workspace)
            .and_then(|view| view.requirements.iter().find(|node| node.id == n))
            .map_or(n, |node| node.label.as_str());
        let mut text = crate::nmk_replies::questions_markdown(self.app_language, state, n);
        if text.is_empty() {
            text = crate::i18n::text(self.app_language, "No questions for you").to_owned();
        }
        Some((self.reply_title("Question", label), text))
    }

    /// The panel title: a kind and what it is about. Example: ("Question", "Storage") ->
    /// 「问题 · Storage」.
    fn reply_title(&self, kind: &'static str, label: &str) -> String {
        format!("{} · {label}", crate::i18n::text(self.app_language, kind))
    }

    /// Whether the reply panel of `workspace` is still open (the user may close it).
    fn reply_open(&self, workspace: &Path) -> bool {
        self.panels
            .workspace(workspace)
            .and_then(|panels| panels.panel(PANEL))
            .is_some()
    }

    /// Read one row's diff off the drain; the result comes back as [`ReplyPanelEvent::Diff`].
    fn spawn_doc_diff(&self, workspace: PathBuf, id: u64, job: DocDiffJob) {
        let tx = self.events.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let diff = read_diff(&job).await;
            let _ = tx.send(AppEvent::NmkReplyPanel(ReplyPanelEvent::Diff {
                workspace,
                id,
                diff,
            }));
        });
    }

    /// Lay the panel out with one Markdown block under `title`; `select` brings it to the
    /// front (a click). Example: ("文档变更 · 导出按钮", "## 导出按钮 …", true) -> a right-docked
    /// panel 「文档变更 · 导出按钮」.
    fn deliver_reply(&mut self, workspace: &Path, title: String, text: String, select: bool) {
        let blocks = [json!({"id": BLOCK, "type": "md", "text": text, "autoFit": true})];
        let event = json!({"op": "layout", "title": title, "layout": "right", "blocks": blocks});
        let events: Vec<_> = parse_event(&event).into_iter().collect();
        let (work, errors) = self
            .panels
            .apply_owned(workspace, PANEL, events, Instant::now());
        for error in errors {
            log::warn!("nmk reply panel: {error}");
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
