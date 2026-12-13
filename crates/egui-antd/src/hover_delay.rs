use std::time::Duration;

use egui::Context;

/// Pointer presence committed after Ant's `mouseEnterDelay` / `mouseLeaveDelay`.
/// Used by hover-triggered popups: anchored popups, the Tabs more menu and ColorPicker.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HoverDelay {
    /// Presence after the last committed transition.
    pub(crate) hovered: bool,
    /// Input time at which the pending transition commits.
    deadline: Option<f64>,
}

impl HoverDelay {
    /// Track `inside` and commit it once it has held for its delay; returns the committed value.
    /// Re-entering before a pending exit commits cancels the exit.
    /// Example: enter 0.1s, `inside` at t=0 → None (repaint at 0.1), at t=0.1 → Some(true).
    pub(crate) fn update(
        &mut self,
        ctx: &Context,
        now: f64,
        inside: bool,
        enter: Duration,
        leave: Duration,
    ) -> Option<bool> {
        if inside == self.hovered {
            self.deadline = None;
            return None;
        }
        let delay = if inside { enter } else { leave };
        let deadline = *self.deadline.get_or_insert(now + delay.as_secs_f64());
        if now < deadline {
            ctx.request_repaint_after(Duration::from_secs_f64(deadline - now));
            return None;
        }
        self.hovered = inside;
        self.deadline = None;
        Some(inside)
    }

    /// Commit a presence now and cancel any pending transition.
    /// Example: `set(false)` after Escape closes a popup that is still under the pointer.
    pub(crate) fn set(&mut self, hovered: bool) {
        self.hovered = hovered;
        self.deadline = None;
    }
}
