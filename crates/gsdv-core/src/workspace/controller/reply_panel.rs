//! The reply Live Panel, docked right, the one panel the reply list opens. Every reply-list
//! row is a [`ReplyItem`]: the front ends select its N (the center terminal) and send
//! [`ReplyPanelEvent::Open`], which shows a document change row's track-changes view (marking
//! it read; the versions are read and compared in the background and come back as
//! [`ReplyPanelEvent::Diff`], opened at the first change) or an N's
//! questions for the user (question, choices, pick and the `--detail-file` Markdown). Opening
//! another item replaces the content in place; the item already shown is left as it is.
//! Questions follow the ledger while shown. Drain-side only: the Markdown is string formatting.
use super::*;
use crate::nmk_doc_diff::TrackedView;
use crate::panel::protocol::parse_event;
use crate::workspace::nmk::doc_change::{DocDiffJob, read_versions};
use serde_json::json;

/// Panel id of the reply panel in every workspace.
pub const PANEL: &str = "nmk-reply";

/// Panel block id of the Markdown (a question, or a change's header and unchanged lead).
const BLOCK: &str = "body";

/// Panel block id of a change from the block of its first change on; the panel scrolls there
/// when the head is longer than [`SHORT_HEAD`].
const CHANGES: &str = "changes";

/// Head lines (header and unchanged lead) the panel shows above the first change without
/// scrolling, so the reason stays in view; a longer head is scrolled past, e.g. 12.
const SHORT_HEAD: usize = 12;

/// What one reply-list row stands for: the N it brings to the center and what the panel shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyItem {
    /// The questions for the user of the agent that asked them (an N, M or K), e.g.
    /// Questions("n-…-ab12"), Questions("k1").
    Questions(String),
    /// A document change row and the N that wrote it, e.g. Doc { id: 17, n: "n-…-cd34" }.
    Doc {
        /// The feed row.
        id: u64,
        /// The N whose spec commit it is.
        n: String,
    },
}

impl ReplyItem {
    /// The agent the row brings to the center: the agent that asks (an N, M or K), or the N
    /// that committed the change (not the document's own N). Example: Doc { id: 17, n: "n-a" }
    /// -> "n-a"; Questions("k1") -> "k1".
    pub fn n(&self) -> &str {
        match self {
            Self::Questions(n) | Self::Doc { n, .. } => n,
        }
    }
}

/// A reply panel request.
pub enum ReplyPanelEvent {
    /// Show an item, e.g. the user clicked 「导出按钮：导出只保留 CSV」 or 「问题 [详情] 任务存哪？」.
    Open {
        /// Workspace root.
        workspace: PathBuf,
        /// The clicked row.
        item: ReplyItem,
    },
    /// The background read of a row's change finished.
    Diff {
        /// Workspace root.
        workspace: PathBuf,
        /// The feed row.
        id: u64,
        /// Its track-changes view (or why git could not read it, as the head).
        view: TrackedView,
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
    /// Example: Open(/w, Doc 17) -> row 17 read, the panel shows its title and 「正在读取差异…」,
    /// then Diff(/w, 17, Ok(text)) -> the diff block; Open(/w, Questions n-a) -> 「问题 ·
    /// Storage」 with its questions and details; Open of the item shown -> nothing changes.
    pub fn handle_reply_panel_event(&mut self, event: ReplyPanelEvent) {
        match event {
            ReplyPanelEvent::Open { workspace, item } if self.reply_shows(&workspace, &item) => {}
            ReplyPanelEvent::Open {
                workspace,
                item: ReplyItem::Doc { id, .. },
            } => {
                let Some(job) = self.workspace.nmk_open_doc_change(&workspace, id) else {
                    return;
                };
                let text = crate::nmk_doc_diff::loading(self.app_language, &job.row);
                let title = self.reply_title("Document changes", &job.row.label);
                self.reply_panel.shown = Some((workspace.clone(), Shown::Doc(job.row.clone())));
                let view = TrackedView {
                    head: text,
                    changes: String::new(),
                };
                self.deliver_reply(&workspace, title, view, true);
                self.spawn_doc_diff(workspace, id, job);
            }
            ReplyPanelEvent::Diff {
                workspace,
                id,
                view,
            } => {
                // Closed meanwhile, or something else opened: the late diff goes nowhere.
                let Some((shown, Shown::Doc(row))) = self.reply_panel.shown.clone() else {
                    return;
                };
                if shown != workspace || row.id != id || !self.reply_open(&workspace) {
                    return;
                }
                let title = self.reply_title("Document changes", &row.label);
                self.deliver_reply(&workspace, title, view, false);
            }
            ReplyPanelEvent::Open {
                workspace,
                item: ReplyItem::Questions(n),
            } => {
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
                let view = TrackedView {
                    head: text,
                    changes: String::new(),
                };
                self.deliver_reply(&workspace, title, view, true);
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
            let view = TrackedView {
                head: fresh,
                changes: String::new(),
            };
            self.deliver_reply(&workspace, title, view, false);
        }
    }

    /// The caption of NMK agent `n` as the tree names it; None when the workspace is not open.
    /// Example: (/w, n-i-storage) -> "N · storage"; (/w, k1) -> "K1 ui"; (/w, n-ws) -> the
    /// workspace title.
    pub fn nmk_agent_label(&self, workspace: &Path, n: &str) -> Option<String> {
        use crate::data::WorkflowAgentTargetKind as Kind;
        let index = self.workspace.slot_index_by_path(workspace)?;
        let state = &self.workspace.slots[index].data.nmk;
        let label = self
            .workspace
            .nmk_view(workspace)
            .and_then(|view| view.requirements.iter().find(|node| node.id == n))
            .map_or_else(
                // An M or K that asked: its tree caption, e.g. 「K1 ui」.
                || crate::nmk_canvas::agent_title(state, n),
                |node| match node.kind {
                    Kind::Intent => crate::nmk_canvas::intent_caption(&node.label),
                    Kind::Workspace => {
                        crate::nmk_canvas::workspace_title(self.app_language, &node.label)
                    }
                    _ => node.label.clone(),
                },
            );
        Some(label)
    }

    /// The title and Markdown of agent `n`'s questions; None when the workspace is not open.
    /// Example: (/w, n-i-storage with d7) -> ("问题 · N · storage", "## 任务存哪？…"); (/w, k1)
    /// -> ("问题 · K1", …).
    fn questions_view(&self, workspace: &Path, n: &str) -> Option<(String, String)> {
        let index = self.workspace.slot_index_by_path(workspace)?;
        let state = &self.workspace.slots[index].data.nmk;
        let label = self.nmk_agent_label(workspace, n)?;
        let mut text = crate::nmk_replies::questions_markdown(self.app_language, state, n);
        if text.is_empty() {
            text = crate::i18n::text(self.app_language, "No questions for you").to_owned();
        }
        Some((self.reply_title("Question", &label), text))
    }

    /// The panel title: a kind and what it is about. Example: ("Question", "Storage") ->
    /// 「问题 · Storage」.
    fn reply_title(&self, kind: &'static str, label: &str) -> String {
        format!("{} · {label}", crate::i18n::text(self.app_language, kind))
    }

    /// Whether the open panel of `workspace` already shows `item`. Example: Doc 17 shown and
    /// Doc 17 clicked again -> true; the panel closed meanwhile -> false.
    fn reply_shows(&self, workspace: &Path, item: &ReplyItem) -> bool {
        let same = match (&self.reply_panel.shown, item) {
            (Some((shown, Shown::Doc(row))), ReplyItem::Doc { id, .. }) => {
                shown == workspace && row.id == *id
            }
            (Some((shown, Shown::Questions { n, .. })), ReplyItem::Questions(asked)) => {
                shown == workspace && n == asked
            }
            _ => false,
        };
        same && self.reply_open(workspace)
    }

    /// Whether the reply panel of `workspace` is still open (the user may close it).
    fn reply_open(&self, workspace: &Path) -> bool {
        self.panels
            .workspace(workspace)
            .and_then(|panels| panels.panel(PANEL))
            .is_some()
    }

    /// Read one row's versions and build its track-changes view off the drain; the result
    /// comes back as [`ReplyPanelEvent::Diff`].
    fn spawn_doc_diff(&self, workspace: PathBuf, id: u64, job: DocDiffJob) {
        let tx = self.events.clone();
        let language = self.app_language;
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let view = match read_versions(&job).await {
                Ok(files) => crate::nmk_doc_diff::tracked(language, &job.row, &files),
                Err(error) => TrackedView {
                    head: crate::nmk_doc_diff::unreadable(&job.row, &error),
                    changes: String::new(),
                },
            };
            let _ = tx.send(AppEvent::NmkReplyPanel(ReplyPanelEvent::Diff {
                workspace,
                id,
                view,
            }));
        });
    }

    /// Lay the panel out under `title`: the head block, and when there are changes their block,
    /// scrolled to the top of the panel when the head is long; `select` brings it to the front
    /// (a click). Example: ("文档变更 · 导出按钮", 30 head lines + changes, true) -> a
    /// right-docked panel 「文档变更 · 导出按钮」 opened at the paragraph of the first change.
    fn deliver_reply(&mut self, workspace: &Path, title: String, view: TrackedView, select: bool) {
        let block =
            |id: &str, text: &str| json!({"id": id, "type": "md", "text": text, "autoFit": true});
        let mut blocks = vec![block(BLOCK, &view.head)];
        if !view.changes.is_empty() {
            blocks.push(block(CHANGES, &view.changes));
        }
        let layout = json!({"op": "layout", "title": title, "layout": "right", "blocks": blocks});
        let mut events: Vec<_> = parse_event(&layout).into_iter().collect();
        if !view.changes.is_empty() && view.head.lines().count() > SHORT_HEAD {
            events.extend(parse_event(&json!({"op": "scroll", "block": CHANGES})));
        }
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
