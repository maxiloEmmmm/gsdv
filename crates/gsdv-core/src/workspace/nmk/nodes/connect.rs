//! The 没连上 mark: a process that runs but never registered its CLI session, e.g. held by a
//! trust or login dialog. Only agents that register without the user's help are judged: an M
//! gets its first prompt from gsdv, and Claude reports its session as soon as it is up. A Codex
//! N or main dialogue registers at its first turn, so without a session it may just be waiting
//! for the user's first message: never marked.
use super::*;
use std::time::Duration;

/// Time a process has to register its session, e.g. `GSDV_NMK_CONNECT_TIMEOUT_SECS=2` in E2E ->
/// 2 s; 60 s by default.
fn connect_timeout() -> Duration {
    Duration::from_secs(
        std::env::var("GSDV_NMK_CONNECT_TIMEOUT_SECS")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(60),
    )
}

impl LiveNode {
    /// Whether its session registers without a message from the user. Example: a Codex M or a
    /// Claude N -> true; a Codex N -> false.
    fn registers_alone(&self) -> bool {
        self.role == AgentRole::M || self.kind == AgentKind::Claude
    }
}

impl WorkspaceRuntime {
    /// Mark the workspace's processes that should have registered by now (on each tick), once
    /// per process; [`WorkspaceRuntime::nmk_register_session`] clears the mark. Example: m1 at a
    /// login dialog for a minute -> marked, journal `not_ready`; n1 (Codex) untouched as long ->
    /// not marked.
    pub(in crate::workspace::nmk) fn nmk_mark_unconnected(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        let timeout = connect_timeout();
        let mut marked = false;
        for (id, live) in &mut view.live {
            let up = live.host.as_ref().is_some_and(|host| !host.has_exited());
            if live.unconnected
                || !up
                || live.session.is_some()
                || !live.registers_alone()
                || live.launched.elapsed() < timeout
            {
                continue;
            }
            live.unconnected = true;
            marked = true;
            crate::nmk_journal::record(
                &path,
                NmkEvent::NotReady,
                serde_json::json!({"agent": id, "after_secs": live.launched.elapsed().as_secs()}),
            );
        }
        if marked {
            self.mark_render_dirty();
        }
    }
}
