use egui::{Color32, Event, Painter, PointerButton, Pos2, Response, TouchPhase, Ui};

/// A gesture or collapse operation produced by a Splitter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SplitterEventKind {
    /// The pointer began a resize gesture.
    ResizeStart,
    /// A live drag, keyboard resize, or collapse changed panel sizes.
    Resize,
    /// The pointer released or a collapse control applied its change.
    ResizeEnd,
    /// A collapse control changed the folded panels.
    Collapse,
    /// The primary pointer double-clicked the separator.
    DraggerDoubleClick,
}

/// Observed panel sizes and state at the time of an event.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitterEvent {
    /// The event that occurred.
    pub kind: SplitterEventKind,
    /// Zero-based separator index, from the first panel.
    pub separator: usize,
    /// Panel sizes in points along the main axis.
    pub sizes: Vec<f32>,
    /// Whether each panel has zero size, in panel order.
    pub collapsed: Vec<bool>,
}

/// Coordinates and visual state for a custom grip.
#[derive(Clone, Copy, Debug)]
pub struct SplitterDragger {
    /// Zero-based separator index, from the first panel.
    pub separator: usize,
    /// Center of the visible separator.
    pub center: Pos2,
    /// Whether the panels are stacked.
    pub vertical: bool,
    /// Whether a pointer drag is active.
    pub active: bool,
    /// Theme ink for the grip.
    pub color: Color32,
}

/// Visual state for painting a custom collapse or restore arrow.
#[derive(Clone, Copy, Debug)]
pub struct SplitterCollapseArrow {
    /// Rectangle reserved for the icon.
    pub rect: egui::Rect,
    /// Whether the pointer hovers over the arrow.
    pub hovered: bool,
    /// Whether the pointer is pressing the arrow.
    pub pressed: bool,
    /// Whether activating the arrow restores a collapsed panel.
    pub restoring: bool,
    /// Theme text ink for the arrow.
    pub color: Color32,
}

/// Custom content and optional accessible name for one physical arrow direction.
#[derive(Clone, Copy)]
pub struct SplitterCollapseIcon<'a> {
    /// Overrides the default accessible label when supplied and nonempty.
    pub label: Option<&'a str>,
    /// Draws the arrow on the supplied painter. Example: paint a 16-point caret.
    pub paint: &'a dyn Fn(&Painter, SplitterCollapseArrow),
}

/// Optional resize observation and visual dragger content.
#[derive(Default)]
pub struct SplitterPresentation<'a> {
    /// Receive events in gesture order. Example: remember sizes on ResizeEnd.
    pub on_event: Option<&'a mut dyn FnMut(SplitterEvent)>,
    /// Replace the default grip. Example: draw a themed icon around the supplied center.
    pub dragger: Option<&'a dyn Fn(&Painter, SplitterDragger)>,
    /// Override the collapse animation for this Splitter.
    pub collapse_motion: Option<bool>,
    /// Icons for the start and end directions. Restoring a panel uses the opposite direction.
    pub collapse_icons: [Option<SplitterCollapseIcon<'a>>; 2],
    /// Remove panel contents when their committed size reaches zero.
    pub destroy_on_hidden: bool,
    /// Per-panel overrides for `destroy_on_hidden`, in panel order.
    pub panel_destroy_on_hidden: &'a [Option<bool>],
    /// Release caller-owned state when a panel is destroyed. Example: `forms[index] = None`.
    pub on_panel_destroy: Option<&'a mut dyn FnMut(usize)>,
}

/// Identity of a pane's content across collapse and restore.
#[derive(Clone, Copy, Default)]
struct SplitterPanelIdentity {
    /// Increases on each destruction to start restored widgets with fresh state.
    generation: u64,
    /// Whether the panel contents have been mounted during this tenure.
    mounted: bool,
}

impl SplitterPresentation<'_> {
    /// Deliver a snapshot only for a registered listener. Example: a zero-size panel is marked collapsed.
    pub(super) fn emit(
        &mut self,
        kind: SplitterEventKind,
        separator: usize,
        sizes: impl IntoIterator<Item = f32>,
    ) {
        if let Some(notify) = &mut self.on_event {
            let sizes: Vec<_> = sizes.into_iter().collect();
            let collapsed = sizes.iter().map(|&size| size == 0.0).collect();
            notify(SplitterEvent {
                kind,
                separator,
                sizes,
                collapsed,
            });
        }
    }

    /// Resolve the panel content identity. Example: remounting after a fold uses a new ID.
    pub(super) fn panel_id(
        &mut self,
        ui: &Ui,
        id: egui::Id,
        index: usize,
        collapsed: bool,
    ) -> Option<egui::Id> {
        let destroy = self
            .panel_destroy_on_hidden
            .get(index)
            .copied()
            .flatten()
            .unwrap_or(self.destroy_on_hidden);
        let (generation, removed) = ui.data_mut(|data| {
            let state = data.get_temp_mut_or_default::<SplitterPanelIdentity>(id);
            let removed = destroy && collapsed && state.mounted;
            if removed {
                state.generation = state.generation.wrapping_add(1);
                state.mounted = false;
            } else if !destroy || !collapsed {
                state.mounted = true;
            }
            (state.generation, removed)
        });
        if removed && let Some(notify) = &mut self.on_panel_destroy {
            notify(index);
        }
        (!(destroy && collapsed)).then(|| {
            if generation == 0 {
                id
            } else {
                id.with(generation)
            }
        })
    }
}

/// State tracked across frames for one separator.
#[derive(Clone, Copy, Default)]
struct SplitterPointer {
    /// Last accepted mouse down, in seconds.
    last_pressed: Option<f64>,
    /// Whether this separator owns the current press.
    held: bool,
    /// Whether the held press falls in the double-click window.
    blocked: bool,
}

/// Return resize start, resize end, and drag suppression for a separator.
/// Example: a second press within 300 ms suppresses a new resize.
pub(super) fn pointer_events(ui: &Ui, response: &Response, enabled: bool) -> (bool, bool, bool) {
    let (now, down, pressed, touch) = ui.input(|input| {
        (
            input.time,
            input.pointer.primary_down(),
            input.pointer.primary_pressed(),
            input.events.iter().any(|event| {
                matches!(
                    event,
                    Event::Touch {
                        phase: TouchPhase::Start,
                        ..
                    }
                )
            }),
        )
    });
    let held = enabled && down && response.is_pointer_button_down_on();
    let tapped = enabled && pressed && response.clicked_by(PointerButton::Primary);
    let id = response.id.with("primary resize");
    ui.data_mut(|data| {
        let Some(previous) = data
            .get_temp::<SplitterPointer>(id)
            .or_else(|| (held || tapped).then(SplitterPointer::default))
        else {
            return (false, false, false);
        };
        let mut state = previous;
        let entered = !previous.held && (held || tapped);
        if entered {
            // Ant Design reserves a quick second mouse press for double-click.
            // Raw touch starts bypass this mouse-only interval.
            state.blocked = !touch
                && state
                    .last_pressed
                    .is_some_and(|last| now > last && now - last < 0.3);
            if !touch && !state.blocked {
                state.last_pressed = Some(now);
            }
        }
        state.held = held;
        let start = entered && !state.blocked;
        let end = !held && !state.blocked && (previous.held || tapped);
        let blocked = held && state.blocked;
        data.insert_temp(id, state);
        (start, end, blocked)
    })
}

/// Convert a two-panel fraction to event sizes. Example: 25% of 400 points gives [100, 300].
pub(super) fn extent_sizes(fraction: f32, extent: f32) -> [f32; 2] {
    [fraction * extent, (1.0 - fraction) * extent]
}
