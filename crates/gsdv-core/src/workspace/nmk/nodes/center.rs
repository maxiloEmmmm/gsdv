//! What the center of a workspace's NMK view shows: one agent's terminal, one spec node's
//! document, the revision of one document change or the overview page. The one writer of
//! [`WorkspaceNodes::center`] (only desktop actions reach it; each change is journaled as
//! `center`); the terminal shown is the one whose output repaints the frame.
use super::*;
use crate::nmk_journal::NmkEvent;
use crate::nmk_view::Center;

impl WorkspaceRuntime {
    /// Show `center` in the workspace at `index`: the terminal shown before stops repainting
    /// the frame, the new one starts. Example: (0, Doc("shop#p1")) while n1 is shown -> n1
    /// keeps running unshown, its document is in the center; journal `center` {"doc":"shop#p1"}.
    pub(in crate::workspace::nmk) fn nmk_show(&mut self, index: usize, center: Center) {
        let path = self.slots[index].data.path.clone();
        let view = self.slots[index].nmk.get_or_insert_default();
        let previous = std::mem::replace(&mut view.center, center);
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
        self.mark_render_dirty();
    }
}
