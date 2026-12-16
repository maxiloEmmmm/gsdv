//! The drafts Live Panel: the detail of one N's drafts, each a Markdown block in the order its
//! `done` runs them (title, 给你, where it comes from, the original text), opened by clicking a
//! draft above the N's terminal and scrolled to it. One panel, docked right, following the N
//! last clicked; kept current in place when the drafts change; closed when the queue empties.
//! Drain-side only: building the Markdown is string formatting of a few drafts.
use super::*;
use crate::panel::protocol::parse_event;
use serde_json::json;

/// Panel id of the drafts panel in every workspace.
pub const PANEL: &str = "nmk-drafts";

/// Drafts panel request from a frontend.
pub enum DraftsPanelEvent {
    /// Show N `n`'s drafts and scroll to `draft`, e.g. the user clicked draft 7 of n-ws.
    Open {
        /// Workspace root.
        workspace: PathBuf,
        /// The N whose drafts it shows.
        n: String,
        /// The clicked draft.
        draft: u64,
    },
}

/// What the drafts panel follows and what it last showed (runtime state, not persisted).
#[derive(Default)]
pub struct DraftsPanel {
    /// (workspace, N) it follows; None while closed.
    follows: Option<(PathBuf, String)>,
    /// Blocks last delivered: (block id, Markdown), in run order; empty before the first.
    shown: Vec<(String, String)>,
    /// Ledger revision last looked at.
    seen: u64,
}

/// Panel block id of a draft. Example: 7 -> "d-7".
pub fn block_id(draft: u64) -> String {
    format!("d-{draft}")
}

impl WorkspaceController {
    /// Handle a drafts panel request (drain: memory only).
    /// Example: Open(n-ws, 7) -> the panel shows n-ws's drafts and scrolls to draft 7.
    pub fn handle_drafts_panel_event(&mut self, event: DraftsPanelEvent) {
        match event {
            DraftsPanelEvent::Open {
                workspace,
                n,
                draft,
            } => {
                if self.drafts_panel.follows.as_ref() != Some(&(workspace.clone(), n.clone())) {
                    self.drafts_panel.shown.clear();
                }
                self.drafts_panel.follows = Some((workspace, n));
                self.deliver_drafts_panel(Some(draft));
            }
        }
    }

    /// After each drain event: when the ledger moved, bring the panel up to date; forget it
    /// once the user closed it.
    /// Example: the N drafts another answer -> a new block appears in place.
    pub fn observe_drafts_panel(&mut self) {
        let Some((workspace, _)) = &self.drafts_panel.follows else {
            return;
        };
        let open = self
            .panels
            .workspace(workspace)
            .and_then(|panels| panels.panel(PANEL))
            .is_some();
        if !open {
            self.drafts_panel = DraftsPanel::default();
            return;
        }
        if self.drafts_panel.seen != self.workspace.ledger_rev {
            self.deliver_drafts_panel(None);
        }
    }

    /// Build the followed N's blocks and apply what changed: the first time (or after the
    /// list of drafts changed) a whole `layout`, else `set` on changed blocks; `scroll` to
    /// `draft` when given; `close` when the queue is empty.
    /// Example: one draft's text changed -> one `set`.
    fn deliver_drafts_panel(&mut self, draft: Option<u64>) {
        self.drafts_panel.seen = self.workspace.ledger_rev;
        let Some((workspace, n)) = self.drafts_panel.follows.clone() else {
            return;
        };
        let Some(index) = self.workspace.slot_index_by_path(&workspace) else {
            self.drafts_panel = DraftsPanel::default();
            return;
        };
        let state = &self.workspace.slots[index].data.nmk;
        let nodes = self.workspace.nmk_requirements(index);
        let blocks: Vec<(String, String)> = crate::nmk_replies::drafts_of(state, &n)
            .iter()
            .enumerate()
            .map(|(at, row)| (block_id(row.id), row.markdown(at + 1, state, nodes)))
            .collect();
        let title = format!("待发出 · {}", crate::nmk_draft::name(state, nodes, &n));
        let mut events = Vec::new();
        if blocks.is_empty() {
            events.push(json!({"op": "close"}));
            self.drafts_panel = DraftsPanel::default();
        } else {
            let same_ids = blocks.len() == self.drafts_panel.shown.len()
                && blocks
                    .iter()
                    .zip(&self.drafts_panel.shown)
                    .all(|(new, old)| new.0 == old.0);
            if same_ids {
                for ((id, text), (_, old)) in blocks.iter().zip(&self.drafts_panel.shown) {
                    if text != old {
                        events.push(json!({"op": "set", "id": id, "text": text}));
                    }
                }
            } else {
                let items: Vec<_> = blocks
                    .iter()
                    .map(
                        |(id, text)| json!({"id": id, "type": "md", "text": text, "autoFit": true}),
                    )
                    .collect();
                events.push(
                    json!({"op": "layout", "title": title, "layout": "right", "blocks": items}),
                );
            }
            if let Some(draft) =
                draft.filter(|draft| blocks.iter().any(|(id, _)| *id == block_id(*draft)))
            {
                events.push(json!({"op": "scroll", "block": block_id(draft)}));
            }
            self.drafts_panel.shown = blocks;
        }
        let events: Vec<_> = events
            .iter()
            .filter_map(|event| parse_event(event).ok())
            .collect();
        if events.is_empty() {
            return;
        }
        let (work, errors) = self
            .panels
            .apply_owned(&workspace, PANEL, events, Instant::now());
        for error in errors {
            log::warn!("nmk drafts panel: {error}");
        }
        // A click shows it even when another panel was in front.
        if draft.is_some() && self.workspace.slots[self.active_workspace()].data.path == workspace {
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
