//! Background upkeep of the NMK runtime: the periodic tick and keeping the host awake while an
//! agent works.
use super::*;

impl WorkspaceRuntime {
    /// Start the tick and the sleep guard once the agent socket is up. Example: SocketReady ->
    /// a `Tick` every `GSDV_NMK_TICK_MS` and one `hold_awake` task watching the busy flag.
    pub(super) fn start_nmk_guards(&mut self) {
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let interval = crate::nmk_guard::tick_interval();
            loop {
                tokio::time::sleep(interval).await;
                if !(tx)(RuntimeEvent::Tick) {
                    return;
                }
            }
        });
        crate::task::spawn_on(
            &self.background_runtime,
            crate::nmk_guard::hold_awake(self.nmk_awake.subscribe()),
        );
    }

    /// Repaint once a minute while a workspace shows its NMK view, so "N 分钟前" stays true with
    /// nothing else happening. Example: ticks at 10:00:58 and 10:01:03 -> one repaint.
    fn nmk_age_views(&mut self) {
        let minute = crate::file_sink::now_ms() / 60_000;
        if minute == self.nmk_age_minute {
            return;
        }
        self.nmk_age_minute = minute;
        if self
            .slots
            .iter()
            .any(|slot| slot.data.nmk_settings.mode.is_nmk())
        {
            self.mark_render_dirty();
        }
    }

    /// The upkeep of one tick: idle N stop, M that are due get their nudge, 待确认
    /// items left lying are clicked, the shown ages move on; and in each workspace whose NMK runs, processes that
    /// never registered are marked, repositories without a git identity are asked again, due
    /// remotes and the spec branches' local heads are looked at and expired evidence goes. Everything slow runs in the background.
    /// Example: a workspace that never used NMK -> nothing.
    pub(super) fn nmk_tick(&mut self) {
        self.nmk_park_idle();
        self.nmk_nudge_due();
        self.nmk_click_due();
        self.nmk_age_views();
        for index in 0..self.slots.len() {
            if !self.nmk_line_ready(index) {
                continue;
            }
            self.nmk_mark_unconnected(index);
            self.nmk_check_identity(index);
            self.nmk_watch_remotes(index);
            self.nmk_watch_specs(index);
            self.nmk_watch_docs(index);
            self.nmk_sweep_evidence(index);
        }
    }

    /// Hold the system awake while any NMK agent is busy, e.g. m1's turn running -> awake.
    pub(super) fn nmk_publish_awake(&self) {
        let busy = self
            .slots
            .iter()
            .filter_map(|slot| slot.nmk.as_ref())
            .any(WorkspaceNodes::any_busy);
        self.nmk_awake.send_if_modified(|current| {
            let changed = *current != busy;
            *current = busy;
            changed
        });
    }
}
