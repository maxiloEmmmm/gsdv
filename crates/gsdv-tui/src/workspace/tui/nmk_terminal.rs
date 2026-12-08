//! Terminal viewport for one NMK node. The interactive provider owns all visible cells.

use super::*;

/// Current node's emulator snapshot and subscription. Closing this view releases only the subscription.
#[derive(Default)]
pub(super) struct NodeTerminal {
    /// Read-only screen and damage source belonging to the selected process instance.
    cache: Option<PaneCache>,
}

impl NodeTerminal {
    /// Mount the process screen and project its cursor. Example: a resize updates both the PTY and viewport.
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        rect: TuiRect,
        host: &mut WorkspaceTerminalHost,
        notify: Option<&(tokio::runtime::Handle, uiloop::Coalescer<AppEvent>)>,
    ) -> Option<(u16, u16)> {
        if rect.is_empty() {
            return None;
        }
        let size = (rect.width, rect.height);
        if self.cache.as_ref().is_none_or(|c| c.host_id != host.id()) {
            host.resize_remote_grid(size.0, size.1);
            let source = host.tui_output_source();
            let watch = notify.map(|(runtime, signal)| {
                let signal = signal.clone();
                source.watch_changes(runtime, move || {
                    signal.trigger();
                })
            });
            let (screen, output_state) = source.frame(0);
            self.cache = Some(PaneCache {
                host_id: host.id(),
                source,
                _output_watch: watch,
                output_state,
                frame: screen,
                grid_size: size,
                scroll_offset: 0,
            });
        }
        let cache = self.cache.as_mut()?;
        if cache.grid_size != size {
            host.resize_remote_grid(size.0, size.1);
            cache.grid_size = size;
            cache.source.update(
                &mut cache.output_state,
                &mut cache.frame,
                cache.scroll_offset,
            );
        }
        draw_terminal_tui_frame(frame, rect, &cache.frame, None);
        terminal_tui_cursor_position(rect, &cache.frame)
    }

    /// Consume emulator damage on a PTY wakeup, e.g. an asynchronous CLI reply changes one row.
    pub(super) fn update(&mut self) -> bool {
        self.cache.as_mut().is_some_and(|c| {
            c.source
                .update(&mut c.output_state, &mut c.frame, c.scroll_offset)
        })
    }

    /// Return to the live screen when typing. Example: an edit dismisses scrollback.
    pub(super) fn live(&mut self) {
        if let Some(c) = self.cache.as_mut() {
            snap_terminal_to_live(&c.source, &mut c.scroll_offset, &mut c.frame);
        }
    }

    /// Match a reference in the displayed scrollback row, e.g. `src/lib.rs:8` → a file click.
    pub(super) fn output_at(
        &self,
        area: TuiRect,
        event: MouseEvent,
    ) -> Option<TerminalOutputClick> {
        if event.kind != MouseEventKind::Down(MouseButton::Left) {
            return None;
        }
        let cache = self.cache.as_ref()?;
        let row = cache
            .frame
            .rows
            .get(usize::from(event.row.checked_sub(area.y)?))?;
        Some(
            cache
                .source
                .output_match_in_row(row, usize::from(event.column.checked_sub(area.x)?))?
                .click,
        )
    }

    /// Forward a pointer using the pane's cell origin, or scroll local history if the CLI leaves scrolling to us.
    pub(super) fn mouse(
        &mut self,
        host: &mut WorkspaceTerminalHost,
        area: TuiRect,
        event: MouseEvent,
    ) {
        let Some(cache) = self.cache.as_mut().filter(|c| c.host_id == host.id()) else {
            return;
        };
        let column = event.column.saturating_sub(area.x);
        let row = event.row.saturating_sub(area.y);
        let modes = cache.source.mouse_modes();
        if let Some(bytes) =
            termframe::input::encode_mouse(event.kind, event.modifiers, column, row, modes)
        {
            host.write_bytes(&bytes);
        } else if matches!(
            event.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        ) {
            let up = event.kind == MouseEventKind::ScrollUp;
            if cache.frame.terminal_scroll {
                host.scroll_direct(if up { 3 } else { -3 }, Some((column, row)));
            } else {
                cache.scroll_offset = if up {
                    cache.scroll_offset.saturating_add(3)
                } else {
                    cache.scroll_offset.saturating_sub(3)
                }
                .min(cache.frame.max_scroll_offset);
                cache.frame = cache.source.view(cache.scroll_offset);
            }
        }
    }
}
