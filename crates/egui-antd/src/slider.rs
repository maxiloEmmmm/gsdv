use std::ops::RangeInclusive;

use egui::{
    Align2, Color32, CursorIcon, EventFilter, Id, Key, PointerButton, Pos2, Rect, Response, Sense,
    Ui, Vec2, WidgetInfo, pos2, vec2,
};

use crate::{Size, Theme, ThemeMetrics, overlays::popup_arrow};

mod points;
pub use points::{SliderPointsOptions, slider_points};

/// Label and position for a Slider mark.
pub struct SliderMark<'a> {
    /// Value associated with the mark.
    pub value: f64,
    /// Text displayed beside the rail.
    pub label: &'a str,
}

/// Styling for a slider's track and handle.
#[derive(Clone, Copy, Debug, Default)]
pub struct SliderStyle {
    /// Track colors from top to bottom.
    pub track_gradient: Option<[Color32; 2]>,
    /// Handle outline color for all enabled states.
    pub handle_color: Option<Color32>,
    /// Shadow behind the handle.
    pub handle_shadow: Option<egui::epaint::Shadow>,
}

/// Interaction and presentation for either kind of slider.
pub struct SliderOptions<'a> {
    /// Change increment. Marks and endpoints supply the values when this is unset.
    pub step: Option<f64>,
    /// Labeled stops in the value range.
    pub marks: &'a [SliderMark<'a>],
    /// Draw the rail vertically with low values at the bottom.
    pub vertical: bool,
    /// Reverse the value axis.
    pub reverse: bool,
    /// Paint the selected range of the rail.
    pub included: bool,
    /// Paint a dot at each discrete step.
    pub dots: bool,
    /// Start the single-handle track at this value instead of the minimum.
    pub start_point: Option<f64>,
    /// Disable pointer, keyboard and accessibility input.
    pub disabled: bool,
    /// Disable individual handles in an ordered range.
    pub disabled_handles: [bool; 2],
    /// Enable the arrow and endpoint keys.
    pub keyboard: bool,
    /// Rail length including handle padding.
    pub length: Option<f32>,
    /// Display a tooltip with the current value.
    pub tooltip: bool,
    /// Override tooltip visibility for all handles. None follows the handle interaction.
    pub tooltip_open: Option<bool>,
    /// Format a tooltip, or omit it by returning no text.
    pub tooltip_formatter: Option<&'a dyn Fn(f64) -> Option<String>>,
    /// Preferred tooltip placement. Defaults to above horizontal sliders and right of vertical sliders.
    pub tooltip_placement: Option<egui::RectAlign>,
    /// Allow the tooltip to flip when its preferred side leaves the viewport.
    pub tooltip_adjust_overflow: bool,
    /// Override the text styling of individual marks.
    pub mark_format: Option<&'a dyn Fn(f64) -> Option<egui::text::TextFormat>>,
    /// Move both handles together when dragging the selected range.
    pub draggable_track: bool,
    /// Receive the current values after a pointer or keyboard edit is completed.
    pub on_change_complete: Option<&'a dyn Fn(&[f64])>,
    /// Customize the visible track and handle while retaining their hit areas.
    pub style: SliderStyle,
}

impl Default for SliderOptions<'_> {
    /// Use Ant Design's horizontal single-step defaults.
    fn default() -> Self {
        Self {
            step: Some(1.0),
            marks: &[],
            vertical: false,
            reverse: false,
            included: true,
            dots: false,
            start_point: None,
            disabled: false,
            disabled_handles: [false; 2],
            keyboard: true,
            length: None,
            tooltip: true,
            tooltip_open: None,
            tooltip_formatter: None,
            tooltip_placement: None,
            tooltip_adjust_overflow: true,
            mark_format: None,
            draggable_track: false,
            on_change_complete: None,
            style: SliderStyle::default(),
        }
    }
}

/// Operate one horizontal Ant Design slider with the default step.
pub fn slider(ui: &mut Ui, label: &str, value: &mut f64, range: RangeInclusive<f64>) -> Response {
    slider_with(ui, label, value, range, SliderOptions::default())
}

/// Paint and operate a single-handle slider, including marks and vertical or reversed layouts.
pub fn slider_with(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    range: RangeInclusive<f64>,
    options: SliderOptions<'_>,
) -> Response {
    let before = value.to_bits();
    let (id, rect) = ui.allocate_space(slider_size(ui, &options));
    let axis = Axis::new(rect, range, &options);
    let enabled = ui.is_enabled() && !options.disabled && axis.valid();
    let mut response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let mark = enabled
        .then(|| clicked_mark(ui, id, &axis, &options))
        .flatten();
    if enabled {
        if (mark.is_some() || response.clicked() || response.drag_started())
            && !response.has_focus()
        {
            response.request_focus();
        }
        if let Some(number) = mark.or_else(|| input_value(ui, &response, *value, &axis, &options)) {
            *value = number;
        }
    }
    let handle = axis.position(*value);
    let active = enabled && (response.hovered() || response.is_pointer_button_down_on());
    paint_rail(
        ui,
        &axis,
        axis.position(
            options
                .start_point
                .filter(|value| value.is_finite())
                .unwrap_or(axis.min),
        ),
        handle,
        enabled,
        active,
        &options,
    );
    let handle_hovered = response
        .hover_pos()
        .is_some_and(|mouse| mouse.distance_sq(handle) <= 100.0);
    paint_handle(
        ui,
        handle,
        enabled,
        handle_hovered || response.is_pointer_button_down_on(),
        response.has_focus(),
        options.style,
    );
    identify(
        ui,
        &response,
        label,
        *value,
        enabled,
        &axis,
        options.keyboard,
    );
    if value.to_bits() != before {
        response.mark_changed();
    }
    slider_tooltip(
        &response,
        handle,
        *value,
        &options,
        enabled && (handle_hovered || pointer_active(&response) || response.has_focus()),
    );
    if enabled
        && let Some(complete) = options.on_change_complete
        && (mark.is_some()
            || pointer_complete(&response)
            || keyboard_complete(ui, &response, &options))
    {
        complete(std::slice::from_ref(value));
    }
    response
}

/// Paint and operate an ordered range. Either handle can be moved independently.
pub fn slider_range(
    ui: &mut Ui,
    labels: [&str; 2],
    values: &mut [f64; 2],
    range: RangeInclusive<f64>,
    options: SliderOptions<'_>,
) -> Response {
    let before = values.map(f64::to_bits);
    let size = slider_size(ui, &options);
    let (rail_id, rect) = ui.allocate_space(size);
    let axis = Axis::new(rect, range, &options);
    let enabled = ui.is_enabled() && !options.disabled && axis.valid();
    let handle_enabled = options
        .disabled_handles
        .map(|disabled| enabled && !disabled);
    let enabled = handle_enabled.into_iter().any(|enabled| enabled);
    let track_dragging = options.draggable_track
        && handle_enabled.into_iter().all(|enabled| enabled)
        && options
            .step
            .is_some_and(|step| step.is_finite() && step > 0.0);
    let response = ui.interact(
        rect,
        rail_id,
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let handles = [0, 1].map(|index| {
        ui.interact(
            Rect::from_center_size(axis.position(values[index]), Vec2::splat(20.0)),
            rail_id.with(index),
            if handle_enabled[index] {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        )
    });
    let pointer_id = rail_id.with("drag-handle");
    let track_id = rail_id.with("drag-track");
    let mut track = ui.data_mut(|data| data.remove_temp::<RangeTrackDrag>(track_id));
    let mut moving = ui.data_mut(|data| data.remove_temp::<usize>(pointer_id));
    let mut complete_edit = enabled && track.is_some() && pointer_complete(&response);
    if enabled {
        let mark = clicked_mark(ui, rail_id, &axis, &options);
        let pointer_owns_edit = |target: &Response| {
            pointer_active(target) || target.drag_stopped_by(PointerButton::Primary)
        };
        let pointed_handle = handles.iter().position(pointer_owns_edit);
        let pointer_source = pointed_handle
            .map(|index| &handles[index])
            .or_else(|| pointer_owns_edit(&response).then_some(&response));
        if let Some(mark) = mark {
            if let Some(index) = nearest_handle(&axis, values, axis.position(mark), handle_enabled)
            {
                let active = update_range(values, index, mark, handle_enabled);
                handles[active].request_focus();
                complete_edit = true;
            }
        } else if let Some((source, pointer)) = pointer_source.and_then(|source| {
            source
                .interact_pointer_pos()
                .map(|pointer| (source, pointer))
        }) {
            if track_dragging && pointed_handle.is_none() && moving.is_none() {
                let pointer_value = axis.pointer_value(pointer);
                if track.is_none()
                    && response.is_pointer_button_down_on()
                    && values[0] <= pointer_value
                    && pointer_value <= values[1]
                {
                    track = Some(RangeTrackDrag {
                        pointer: pointer_value,
                        values: *values,
                    });
                }
            }
            if let Some(grab) = track.filter(|_| track_dragging) {
                *values = grab.translate(&axis, pointer, &options);
                complete_edit |= pointer_complete(source);
                if source.is_pointer_button_down_on() || source.dragged() {
                    ui.data_mut(|data| data.insert_temp(track_id, grab));
                }
            } else if let Some(index) = moving
                .or(pointed_handle)
                .or_else(|| nearest_handle(&axis, values, pointer, handle_enabled))
                .filter(|index| handle_enabled[*index])
            {
                let number = axis.snap(axis.pointer_value(pointer), &options);
                let index = update_range(values, index, number, handle_enabled);
                moving = Some(index);
                complete_edit = pointer_complete(source);
                if source.is_pointer_button_down_on() || source.dragged() {
                    // egui keeps the original response ID during a drag. Track the ordered
                    // index separately so a crossing doesn't start moving the other value.
                    ui.data_mut(|data| data.insert_temp(pointer_id, index));
                } else {
                    handles[index].request_focus();
                }
            }
        } else if let Some(index) = moving.take()
            && (pointer_complete(&response) || handles.iter().any(pointer_complete))
        {
            handles[index].request_focus();
            complete_edit = true;
        } else {
            for (index, knob) in handles.iter().enumerate() {
                if handle_enabled[index]
                    && let Some(number) =
                        non_pointer_value(ui, knob, values[index], &axis, &options)
                {
                    let active = update_range(values, index, number, handle_enabled);
                    if active != index && knob.has_focus() {
                        handles[active].request_focus();
                    }
                    break;
                }
            }
        }
    }
    if let Some(complete) = options.on_change_complete
        && (complete_edit
            || handles.iter().enumerate().any(|(index, knob)| {
                handle_enabled[index] && keyboard_complete(ui, knob, &options)
            }))
    {
        complete(values);
    }
    paint_rail(
        ui,
        &axis,
        axis.position(values[0]),
        axis.position(values[1]),
        enabled,
        response.hovered()
            || handles.iter().any(Response::hovered)
            || moving.is_some()
            || track.is_some(),
        &options,
    );
    for (index, knob) in handles.into_iter().enumerate() {
        let handle = axis.position(values[index]);
        identify(
            ui,
            &knob,
            labels[index],
            values[index],
            handle_enabled[index],
            &axis,
            options.keyboard,
        );
        paint_handle(
            ui,
            handle,
            handle_enabled[index],
            moving.map_or_else(|| knob.hovered(), |active| index == active),
            moving.map_or_else(|| knob.has_focus(), |active| index == active),
            options.style,
        );
        let active = moving.map_or_else(
            || knob.hovered() || pointer_active(&knob) || knob.has_focus(),
            |moving| moving == index,
        );
        slider_tooltip(
            &knob,
            handle,
            values[index],
            &options,
            handle_enabled[index] && active,
        );
    }
    let mut response = response;
    if values.map(f64::to_bits) != before {
        response.mark_changed();
    }
    response
}

/// Find the closest movable knob. Example: a click directly on the disabled knob has no target.
fn nearest_handle(
    axis: &Axis,
    values: &[f64; 2],
    pointer: Pos2,
    enabled: [bool; 2],
) -> Option<usize> {
    let distances = values.map(|value| axis.position(value).distance_sq(pointer));
    if (0..2).any(|index| !enabled[index] && distances[index] <= 100.0) {
        return None;
    }
    (0..2)
        .filter(|index| enabled[*index])
        .min_by(|left, right| distances[*left].total_cmp(&distances[*right]))
}

/// Anchor formatted help to the knob. Example: value 35 is displayed as "35%".
fn slider_tooltip(
    response: &Response,
    handle: Pos2,
    value: f64,
    options: &SliderOptions<'_>,
    active: bool,
) {
    if options.tooltip
        && options.tooltip_open.unwrap_or(active)
        && let Some(text) = options
            .tooltip_formatter
            .map_or_else(|| Some(value.to_string()), |format| format(value))
    {
        let mut anchor = response.clone();
        anchor.rect = Rect::from_center_size(handle, Vec2::splat(14.0));
        anchor.interact_rect = anchor.rect;
        let placement = options.tooltip_placement.unwrap_or(if options.vertical {
            egui::RectAlign::RIGHT
        } else {
            egui::RectAlign::TOP
        });
        let fill = Color32::from_gray(46);
        let frame = egui::Frame::new()
            .fill(fill)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .corner_radius(6);
        // Use the handle's current hit box as the anchor. A controlled tooltip stays
        // visible during pointer events and Escape, until the caller closes it.
        let mut popup = egui::Popup::from_response(&anchor)
            .id(anchor.id.with("slider tooltip"))
            .info(egui::UiStackInfo::new(egui::UiKind::Tooltip))
            .interactable(false)
            .open(true)
            .frame(frame)
            .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
            .align(placement)
            .gap(10.0);
        if !options.tooltip_adjust_overflow {
            popup = popup.align_alternatives(&[]);
        }
        if let Some(popup) = popup.show(|ui| {
            crate::stacking::register(
                ui.ctx(),
                ui.layer_id(),
                Some(anchor.layer_id),
                crate::stacking::PopupType::Tooltip,
            );
            crate::paint_text(
                ui,
                &text,
                ThemeMetrics::current(ui).font(Size::Middle),
                Color32::WHITE,
            );
        }) {
            popup_arrow(&anchor, &popup.response, fill);
        }
    }
}

/// Original positions for translating an entire track while keeping its width.
#[derive(Clone, Copy, Default)]
struct RangeTrackDrag {
    /// Value beneath the pointer at the start of the grab.
    pointer: f64,
    /// Range before the grab.
    values: [f64; 2],
}

impl RangeTrackDrag {
    /// Apply the step and move both values. Example: `[20, 50]` plus `10` gives `[30, 60]`.
    fn translate(self, axis: &Axis, pointer: Pos2, options: &SliderOptions<'_>) -> [f64; 2] {
        let distance = axis.pointer_value(pointer) - self.pointer;
        let step = options.step.unwrap_or(1.0);
        let offset = ((distance / step).round() * step).clamp(
            (axis.min - self.values[0]).min(0.0),
            (axis.max - self.values[1]).max(0.0),
        );
        self.values.map(|value| value + offset)
    }
}

/// Reserve padding for labeled marks only when marks are present.
fn slider_size(ui: &Ui, options: &SliderOptions<'_>) -> Vec2 {
    let length = options
        .length
        .filter(|length| length.is_finite() && *length >= 24.0)
        .unwrap_or_else(|| {
            if options.vertical {
                140.0
            } else {
                (ui.available_width() * 0.7).clamp(64.0, 240.0)
            }
        });
    let cross = if options.marks.is_empty() {
        24.0
    } else if options.vertical {
        66.0
    } else {
        42.0
    };
    if options.vertical {
        vec2(cross, length)
    } else {
        vec2(length, cross)
    }
}

/// Ordered range endpoints and their visible rail.
struct Axis {
    /// Minimum permitted value.
    min: f64,
    /// Maximum permitted value.
    max: f64,
    /// Physical rail before marks and selection are applied.
    rail: Rect,
    /// Whether position is computed along the Y axis.
    vertical: bool,
    /// Whether the displayed axis is reversed relative to its default.
    reverse: bool,
}

impl Axis {
    /// Convert the allocated rectangle into the Ant Design four-point rail.
    fn new(rect: Rect, range: RangeInclusive<f64>, options: &SliderOptions<'_>) -> Self {
        let first = *range.start();
        let last = *range.end();
        let rail = if options.vertical {
            Rect::from_min_max(
                pos2(rect.left() + 10.0, rect.top() + 6.0),
                pos2(rect.left() + 14.0, rect.bottom() - 6.0),
            )
        } else {
            Rect::from_min_max(
                pos2(rect.left() + 6.0, rect.top() + 10.0),
                pos2(rect.right() - 6.0, rect.top() + 14.0),
            )
        };
        Self {
            min: first.min(last),
            max: first.max(last),
            rail,
            vertical: options.vertical,
            reverse: options.reverse,
        }
    }

    /// Reject endpoint pairs that cannot safely produce a normalized ratio.
    fn valid(&self) -> bool {
        self.min.is_finite()
            && self.max.is_finite()
            && self.min < self.max
            && (self.max - self.min).is_finite()
    }

    /// Convert one value to a point on the rail.
    fn position(&self, value: f64) -> Pos2 {
        let fraction = if self.valid() && value.is_finite() {
            ((value - self.min) / (self.max - self.min)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let fraction = if self.vertical != self.reverse {
            1.0 - fraction
        } else {
            fraction
        };
        if self.vertical {
            pos2(
                self.rail.center().x,
                self.rail.top() + fraction * self.rail.height(),
            )
        } else {
            pos2(
                self.rail.left() + fraction * self.rail.width(),
                self.rail.center().y,
            )
        }
    }

    /// Read an unquantized value under the mouse.
    fn pointer_value(&self, point: Pos2) -> f64 {
        let fraction = if self.vertical {
            (point.y - self.rail.top()) / self.rail.height()
        } else {
            (point.x - self.rail.left()) / self.rail.width()
        };
        let fraction = if self.vertical != self.reverse {
            1.0 - fraction
        } else {
            fraction
        };
        self.min + (self.max - self.min) * f64::from(fraction.clamp(0.0, 1.0))
    }

    /// Position the mark label on the cross-axis. Example: a horizontal label starts below the dot.
    fn mark_anchor(&self, value: f64) -> (Pos2, Align2) {
        let point = self.position(value);
        if self.vertical {
            (point + vec2(10.0, 0.0), Align2::LEFT_CENTER)
        } else {
            (point + vec2(0.0, 10.0), Align2::CENTER_TOP)
        }
    }

    /// Check that a mark can be displayed on the rail. Example: NaN has no label or dot.
    fn valid_mark(&self, value: f64) -> bool {
        self.valid() && (self.min..=self.max).contains(&value)
    }

    /// Pick the nearest accepted step, mark or endpoint.
    fn snap(&self, value: f64, options: &SliderOptions<'_>) -> f64 {
        let value = value.clamp(self.min, self.max);
        let step = options.step.filter(|step| step.is_finite() && *step > 0.0);
        let stepped = step.map(|step| {
            ((value - self.min) / step)
                .round()
                .mul_add(step, self.min)
                .clamp(self.min, self.max)
        });
        [Some(self.min), Some(self.max), stepped]
            .into_iter()
            .flatten()
            .chain(
                options
                    .marks
                    .iter()
                    .map(|mark| mark.value)
                    .filter(|mark| *mark >= self.min && *mark <= self.max),
            )
            .min_by(|a, b| (*a - value).abs().total_cmp(&(*b - value).abs()))
            .unwrap_or(value)
    }
}

/// Resolve one pointer, keyboard or assistive input value.
fn input_value(
    ui: &Ui,
    response: &Response,
    value: f64,
    axis: &Axis,
    options: &SliderOptions<'_>,
) -> Option<f64> {
    if (pointer_active(response) || response.drag_stopped_by(PointerButton::Primary))
        && let Some(pointer) = response.interact_pointer_pos()
    {
        return Some(axis.snap(axis.pointer_value(pointer), options));
    }
    non_pointer_value(ui, response, value, axis, options)
}

/// Identify the response owning a pointer gesture. Example: pressing a knob returns true.
fn pointer_active(response: &Response) -> bool {
    response.is_pointer_button_down_on() || response.clicked() || response.dragged()
}

/// Check for the end of a primary-pointer edit. Example: releasing a knob commits its value.
fn pointer_complete(response: &Response) -> bool {
    response.clicked_by(PointerButton::Primary) || response.drag_stopped_by(PointerButton::Primary)
}

/// Check for the end of a focused keyboard edit. Example: a held arrow commits upon release.
fn keyboard_complete(ui: &Ui, response: &Response, options: &SliderOptions<'_>) -> bool {
    options.keyboard
        && response.has_focus()
        && ui.input(|input| {
            [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::Home,
                Key::End,
            ]
            .into_iter()
            .any(|key| input.key_released(key))
        })
}

/// Resolve keyboard navigation or accessibility value changes. Example: Home selects the minimum.
fn non_pointer_value(
    ui: &Ui,
    response: &Response,
    value: f64,
    axis: &Axis,
    options: &SliderOptions<'_>,
) -> Option<f64> {
    // Focus reads context input internally. Read it before locking the input snapshot.
    let focused = response.has_focus();
    ui.input(|input| {
        if let Some(next) = input
            .accesskit_action_requests(response.id, egui::accesskit::Action::SetValue)
            .find_map(|request| match request.data {
                Some(egui::accesskit::ActionData::NumericValue(next)) if next.is_finite() => {
                    Some(next)
                }
                _ => None,
            })
        {
            return Some(axis.snap(next, options));
        }
        if !focused || !options.keyboard {
            return None;
        }
        if input.key_pressed(Key::Home) {
            return Some(axis.min);
        }
        if input.key_pressed(Key::End) {
            return Some(axis.max);
        }
        let down = input.key_pressed(Key::ArrowLeft) || input.key_pressed(Key::ArrowDown);
        let up = input.key_pressed(Key::ArrowRight) || input.key_pressed(Key::ArrowUp);
        let direction = i32::from(up) - i32::from(down);
        let direction = if options.reverse {
            -direction
        } else {
            direction
        };
        if direction == 0 {
            return None;
        }
        if let Some(step) = options.step.filter(|step| step.is_finite() && *step > 0.0) {
            return Some(axis.snap(value + step * f64::from(direction), options));
        }
        let stops = [axis.min, axis.max]
            .into_iter()
            .chain(options.marks.iter().map(|mark| mark.value))
            .filter(|stop| {
                *stop >= axis.min
                    && *stop <= axis.max
                    && if direction > 0 {
                        *stop > value
                    } else {
                        *stop < value
                    }
            });
        stops.min_by(|a, b| (*a - value).abs().total_cmp(&(*b - value).abs()))
    })
}

/// Return the edited handle's new index. Example: editing the low value above the high value returns 1.
fn update_range(values: &mut [f64; 2], index: usize, edited: f64, enabled: [bool; 2]) -> usize {
    let neighbor = 1 - index;
    values[index] = if enabled[neighbor] {
        edited
    } else if index == 0 {
        edited.min(values[neighbor])
    } else {
        edited.max(values[neighbor])
    };
    if values[0] > values[1] {
        values.swap(0, 1);
        1 - index
    } else {
        index
    }
}

/// Supply accessible numeric bounds for the painted slider.
fn identify(
    ui: &Ui,
    response: &Response,
    label: &str,
    value: f64,
    enabled: bool,
    axis: &Axis,
    keyboard: bool,
) {
    response.widget_info(|| WidgetInfo::slider(enabled, value, label));
    if enabled {
        // A focused Slider owns the arrow keys until Tab moves to another control.
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                response.id,
                EventFilter {
                    horizontal_arrows: keyboard,
                    vertical_arrows: keyboard,
                    ..EventFilter::default()
                },
            );
        });
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_min_numeric_value(axis.min);
            node.set_max_numeric_value(axis.max);
            node.add_action(egui::accesskit::Action::SetValue);
        });
    }
}

/// Select the Ant Design rail and selected track colors for the current state.
fn paint_rail(
    ui: &Ui,
    axis: &Axis,
    start: Pos2,
    end: Pos2,
    enabled: bool,
    active: bool,
    options: &SliderOptions<'_>,
) {
    let theme = Theme::current(ui);
    ui.painter().rect_filled(
        axis.rail,
        2,
        if active {
            theme.hover_fill
        } else {
            theme.disabled_fill
        },
    );
    let color = slider_color(theme, enabled, active);
    if options.included && start != end {
        let track = if axis.vertical {
            Rect::from_min_max(
                pos2(axis.rail.left(), start.y.min(end.y)),
                pos2(axis.rail.right(), start.y.max(end.y)),
            )
        } else {
            Rect::from_min_max(
                pos2(start.x.min(end.x), axis.rail.top()),
                pos2(start.x.max(end.x), axis.rail.bottom()),
            )
        };
        if let Some(colors) = options.style.track_gradient.filter(|_| enabled) {
            paint_track_gradient(ui, track, colors);
        } else {
            ui.painter().rect_filled(track, 2, color);
        }
    }
    if options.dots
        && axis.valid()
        && let Some(step) = options.step.filter(|step| step.is_finite() && *step > 0.0)
    {
        let steps = ((axis.max - axis.min) / step).floor();
        let length = if axis.vertical {
            axis.rail.height()
        } else {
            axis.rail.width()
        };
        // Subpixel dots overlap. Sample the same lattice sparsely once individual dots are too dense to resolve.
        let stride = (steps / f64::from(length.max(1.0)).min(4096.0))
            .ceil()
            .max(1.0);
        if steps.is_finite() {
            let count = (steps / stride).floor() as usize;
            for index in 0..=count {
                paint_dot(
                    ui,
                    axis,
                    (index as f64 * stride).mul_add(step, axis.min),
                    start,
                    end,
                    enabled,
                    options.included,
                );
            }
        }
    }
    for mark in options
        .marks
        .iter()
        .filter(|mark| axis.valid_mark(mark.value))
    {
        let marked = paint_dot(ui, axis, mark.value, start, end, enabled, options.included);
        let (label, align) = axis.mark_anchor(mark.value);
        let galley = mark_galley(
            ui,
            mark,
            options,
            if marked && options.included {
                theme.text
            } else {
                theme.secondary_text()
            },
        );
        ui.painter().galley(
            align.anchor_size(label, galley.size()).min,
            galley,
            theme.text,
        );
    }
}

/// Read a label click as its discrete value. Example: clicking the right edge of `37°C` selects 37.
fn clicked_mark(ui: &Ui, id: Id, axis: &Axis, options: &SliderOptions<'_>) -> Option<f64> {
    let mut selected = None;
    for (index, mark) in options.marks.iter().enumerate() {
        if !axis.valid_mark(mark.value) || mark.label.is_empty() {
            continue;
        }
        let (anchor, align) = axis.mark_anchor(mark.value);
        let galley = mark_galley(ui, mark, options, Color32::PLACEHOLDER);
        let bounds = align.anchor_size(anchor, galley.size());
        let response = ui
            .interact(bounds, id.with(("mark", index)), Sense::CLICK | Sense::DRAG)
            .on_hover_cursor(CursorIcon::PointingHand);
        if response.clicked() {
            selected = Some(mark.value);
        }
    }
    selected
}

/// Lay out a mark once using its requested style. Example: a 20-point mark has a matching hit region.
fn mark_galley(
    ui: &Ui,
    mark: &SliderMark<'_>,
    options: &SliderOptions<'_>,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    let format = options
        .mark_format
        .and_then(|format| format(mark.value))
        .unwrap_or_else(|| {
            egui::text::TextFormat::simple(ThemeMetrics::current(ui).font(Size::Middle), color)
        });
    ui.painter()
        .layout_job(egui::text::LayoutJob::simple_format(
            mark.label.to_owned(),
            format,
        ))
}

/// Paint one step marker and report whether it falls on the selected track.
fn paint_dot(
    ui: &Ui,
    axis: &Axis,
    value: f64,
    start: Pos2,
    end: Pos2,
    enabled: bool,
    included: bool,
) -> bool {
    let theme = Theme::current(ui);
    let point = axis.position(value);
    let marked = if axis.vertical {
        (start.y.min(end.y)..=start.y.max(end.y)).contains(&point.y)
    } else {
        (start.x.min(end.x)..=start.x.max(end.x)).contains(&point.x)
    };
    let mark_color = if marked && included && enabled {
        theme.primary.background_active
    } else {
        theme.disabled_fill
    };
    ui.painter().circle_filled(point, 4.0, mark_color);
    ui.painter().circle_filled(point, 2.0, theme.surface);
    marked
}

/// Draw the circular handle and keyboard focus outline.
fn paint_handle(
    ui: &Ui,
    center: Pos2,
    enabled: bool,
    active: bool,
    focused: bool,
    style: SliderStyle,
) {
    let theme = Theme::current(ui);
    let enlarged = enabled && (active || focused);
    let painter = ui.painter();
    if enlarged && (active || ThemeMetrics::current(ui).focus_outline) {
        painter.circle_filled(center, 14.5, theme.primary.normal.gamma_multiply(0.2));
    }
    let (outer, inner, color): (f32, f32, Color32) = if enlarged {
        (8.5, 6.0, theme.primary.normal)
    } else {
        (7.0, 5.0, slider_color(theme, enabled, false))
    };
    if let Some(shadow) = style.handle_shadow.filter(|_| enabled) {
        painter.add(shadow.as_shape(
            Rect::from_center_size(center, Vec2::splat(2.0 * outer)),
            egui::CornerRadius::same(outer.round() as u8),
        ));
    }
    let color = style.handle_color.filter(|_| enabled).unwrap_or(color);
    painter.circle_filled(center, outer, color);
    painter.circle_filled(center, inner, theme.surface);
}

/// Paint a gradient over the rounded selected track. Example: blue above purple.
fn paint_track_gradient(ui: &Ui, rect: Rect, colors: [Color32; 2]) {
    let mut path = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(
        &mut path,
        egui::epaint::RoundedRect::new(rect, egui::CornerRadius::same(2)),
    );
    if path.len() < 3 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    for point in path {
        let position = (point.y - rect.top()) / rect.height();
        mesh.colored_vertex(point, colors[0].lerp_to_gamma(colors[1], position));
    }
    for index in 1..mesh.vertices.len() as u32 - 1 {
        mesh.add_triangle(0, index, index + 1);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Return the color shared by tracks and handles.
fn slider_color(theme: Theme, enabled: bool, active: bool) -> Color32 {
    if !enabled {
        theme.border
    } else if active {
        theme.primary.hover
    } else {
        theme.primary.background_active
    }
}
