use std::str::FromStr;

pub use bigdecimal::BigDecimal as Decimal;
use bigdecimal::RoundingMode;
use egui::{
    Id, Key, Modifiers, Response, Role, TextEdit, Ui,
    text::{CCursor, CCursorRange},
};

use crate::{
    ComponentDefaults, Input, InputNumberFieldOptions, InputNumberMode, InputNumberStepSource,
    InputStatus, InputVariant, OfficialIcon, Size, TextKind, ThemeMetrics,
    controls::numeric_steps_with_width, typography,
};

/// Exact numeric field options. Parse a string literal to construct the step or a bound.
pub struct DecimalInputOptions<'a> {
    /// Step added or subtracted without floating-point conversion.
    pub step: &'a Decimal,
    /// Lower bound applied to user edits.
    pub min: Option<&'a Decimal>,
    /// Upper bound applied to user edits.
    pub max: Option<&'a Decimal>,
    /// Decimal places to retain, using half-up rounding.
    pub precision: Option<u32>,
    /// Whether the field can change.
    pub enabled: bool,
    /// Whether increment and decrement buttons appear.
    pub controls: bool,
    /// Accessible name of the clear button.
    pub clear_label: Option<&'a str>,
}

/// Format and parse a value while retaining its exact digits.
#[derive(Clone, Copy)]
pub struct DecimalInputFormat<'a> {
    /// Format the controlled number. Example: prepend a currency code.
    pub format: &'a dyn Fn(&Decimal) -> String,
    /// Read edited text. Example: remove the currency code before parsing.
    pub parse: &'a dyn Fn(&str) -> Option<Decimal>,
}

/// The result of an exact increment or decrement.
pub struct DecimalInputStep<'a> {
    /// New number after the step and bounds are applied.
    pub value: &'a Decimal,
    /// Positive requested step, including the Shift multiplier.
    pub offset: &'a Decimal,
    /// Whether the action increases the number.
    pub increase: bool,
    /// Input that issued the step.
    pub source: InputNumberStepSource,
}

/// Appearance and interaction options for a string-mode InputNumber.
#[derive(Clone, Copy)]
pub struct DecimalFieldOptions<'a> {
    /// Explicit input size, or the inherited ConfigProvider size.
    pub size: Option<Size>,
    /// Explicit surface treatment, or the inherited ConfigProvider variant.
    pub variant: Option<InputVariant>,
    /// Warning or error appearance.
    pub status: InputStatus,
    /// Text displayed before the value.
    pub prefix: &'a str,
    /// Official icon in place of the prefix text.
    pub prefix_icon: Option<OfficialIcon>,
    /// Text displayed after the value.
    pub suffix: &'a str,
    /// Hint shown while the editor is empty.
    pub placeholder: &'a str,
    /// Width excluding the caption.
    pub width: f32,
    /// Hide the visible caption and keep the accessible name.
    pub hide_label: bool,
    /// Allow selection without changing the value.
    pub read_only: bool,
    /// Enable the up and down arrow keys.
    pub keyboard: bool,
    /// Commit and constrain the draft when the editor loses focus.
    pub change_on_blur: bool,
    /// Step the value when the focused field receives a wheel gesture.
    pub change_on_wheel: bool,
    /// Placement of the numeric controls.
    pub mode: InputNumberMode,
    /// Replace the increase glyph.
    pub up_icon: Option<OfficialIcon>,
    /// Replace the decrease glyph.
    pub down_icon: Option<OfficialIcon>,
    /// Replace the clear glyph when a clear action is configured.
    pub clear_icon: Option<OfficialIcon>,
    /// Include the clear button in Tab navigation.
    pub clear_tab_stop: bool,
    /// Decimal separator for the default formatter and parser.
    pub decimal_separator: Option<char>,
    /// Custom formatter and parser.
    pub format: Option<DecimalInputFormat<'a>>,
    /// Receive a committed value on Enter.
    pub on_press_enter: Option<&'a dyn Fn(Option<&Decimal>)>,
    /// Receive activation of the clear action.
    pub on_clear: Option<&'a dyn Fn()>,
    /// Receive the exact result of a step.
    pub on_step: Option<&'a dyn Fn(DecimalInputStep<'_>)>,
}

impl Default for DecimalFieldOptions<'_> {
    /// Match the standard 90-point InputNumber. Example: an optionless field inherits size and variant.
    fn default() -> Self {
        Self {
            size: None,
            variant: None,
            status: InputStatus::Normal,
            prefix: "",
            prefix_icon: None,
            suffix: "",
            placeholder: "",
            width: 90.0,
            hide_label: false,
            read_only: false,
            keyboard: true,
            change_on_blur: true,
            change_on_wheel: false,
            mode: InputNumberMode::Input,
            up_icon: None,
            down_icon: None,
            clear_icon: None,
            clear_tab_stop: true,
            decimal_separator: None,
            format: None,
            on_press_enter: None,
            on_clear: None,
            on_step: None,
        }
    }
}

/// Draft state that preserves incomplete edits while the field has focus.
#[derive(Clone, Default)]
struct DecimalDraft {
    /// Text as typed, including a trailing decimal separator.
    text: String,
    /// Last controlled value seen by the draft.
    source: Option<Decimal>,
    /// Whether the editor held focus on the preceding frame.
    focused: bool,
    /// Wheel distance accumulated for the next step.
    wheel_distance: f32,
    /// Time of the previous wheel event.
    wheel_time: f64,
}

/// Edit an optional exact decimal. Example: a step of 0.00000000000001 changes 1 to 1.00000000000001.
pub fn input_decimal(
    ui: &mut Ui,
    id: Id,
    label: &str,
    value: &mut Option<Decimal>,
    options: DecimalInputOptions<'_>,
) -> Response {
    render_decimal(
        ui,
        id,
        label,
        value,
        options,
        DecimalFieldOptions {
            width: 190.0,
            ..Default::default()
        },
        false,
    )
}

/// Edit a string-mode InputNumber. Example: setting spinner mode places decrement and increment on opposite sides.
pub fn input_decimal_with(
    ui: &mut Ui,
    id: Id,
    label: &str,
    value: &mut Option<Decimal>,
    options: DecimalInputOptions<'_>,
    appearance: DecimalFieldOptions<'_>,
) -> Response {
    render_decimal(ui, id, label, value, options, appearance, true)
}

/// Share the exact editor across the original and configurable entry points.
fn render_decimal(
    ui: &mut Ui,
    id: Id,
    label: &str,
    value: &mut Option<Decimal>,
    options: DecimalInputOptions<'_>,
    appearance: DecimalFieldOptions<'_>,
    immediate: bool,
) -> Response {
    let before = value.clone();
    let mut draft = ui
        .data_mut(|data| data.remove_temp::<DecimalDraft>(id))
        .unwrap_or_default();
    let display = |value: Option<&Decimal>| format_decimal(value, options.precision, &appearance);
    if !draft.focused || draft.source != *value {
        draft.text = display(value.as_ref());
        draft.source.clone_from(value);
    }
    let (min, max) = match (options.min, options.max) {
        (Some(min), Some(max)) if min > max => (Some(max), Some(min)),
        other => other,
    };
    let enabled = options.enabled && ui.is_enabled();
    let editable = enabled && !appearance.read_only;
    let has_controls = options.controls && !appearance.read_only;
    let defaults = ComponentDefaults::current(ui);
    let size = appearance
        .size
        .or(crate::layout::CompactItem::current(ui).and_then(|item| item.size))
        .or(defaults.size)
        .unwrap_or_default();
    let variant = appearance
        .variant
        .or(defaults.input_variant)
        .unwrap_or_default();
    let metrics = ThemeMetrics::current(ui);
    let width = if appearance.mode == InputNumberMode::Spinner {
        let padding = if size == Size::Small { 7.0 } else { 11.0 };
        metrics.font(Size::Middle).size + padding * 2.0 + 1.0
    } else {
        (metrics.height(Size::Small) - 2.0).max(10.0)
    };
    let inline = appearance.hide_label && crate::layout::CompactItem::current(ui).is_some();
    let draw = |ui: &mut Ui| {
        let caption = (!appearance.hide_label).then(|| typography(ui, TextKind::Body, label));
        let mut field = Input::new(&mut draft.text)
            .enabled(enabled)
            .read_only(appearance.read_only)
            .size(size)
            .variant(variant)
            .status(appearance.status)
            .prefix(appearance.prefix)
            .suffix(appearance.suffix)
            .placeholder(appearance.placeholder)
            .keep_focus_on_enter(true)
            .width(appearance.width);
        if let Some(caption) = caption {
            field = field.labelled_by(caption.id);
        }
        if let Some(icon) = appearance.prefix_icon {
            field = field.prefix_icon(icon);
        }
        if appearance.mode == InputNumberMode::Input {
            field = field.keep_normal_status_text();
        }
        if has_controls {
            field = if appearance.mode == InputNumberMode::Spinner {
                field.centered(width)
            } else if !immediate || options.clear_label.is_some() {
                field.trailing_reserved(width)
            } else {
                field.trailing_reserved_when_active(width)
            };
        }
        if let Some(clear) = options.clear_label {
            field = if let Some(icon) = appearance.clear_icon {
                field.allow_clear_icon(clear, icon)
            } else {
                field.allow_clear(clear)
            }
            .clear_tab_stop(appearance.clear_tab_stop);
        }
        let response = ui.add(field).accessible_name(label);
        let pass = ui.ctx().cumulative_pass_nr();
        let (composing, was_composing, cleared) = ui.data(|data| {
            (
                data.get_temp::<bool>(response.id.with("ant-input-composition"))
                    .unwrap_or(false),
                data.get_temp::<u64>(response.id.with("ant-input-composition-submit"))
                    == Some(pass),
                data.get_temp::<u64>(response.id.with("ant-input-cleared")) == Some(pass),
            )
        });
        let focused = editable && response.has_focus();
        let enter = focused && !was_composing && ui.input(|input| input.key_pressed(Key::Enter));
        let escape = focused && !was_composing && ui.input(|input| input.key_pressed(Key::Escape));
        let commit = enter || appearance.change_on_blur && response.lost_focus();
        if escape {
            draft.text = display(value.as_ref());
            response.surrender_focus();
        } else if editable
            && !composing
            && (commit || response.changed() && (immediate || draft.text.is_empty()))
        {
            if draft.text.trim().is_empty() {
                *value = None;
            } else if let Some(number) = parse_decimal_edit(&draft.text, &appearance)
                && (commit
                    || min.is_none_or(|bound| &number >= bound)
                        && max.is_none_or(|bound| &number <= bound))
            {
                *value = Some(bound_decimal(number, options.precision, min, max));
            }
            if commit {
                draft.text = display(value.as_ref());
            }
        }
        let decrease = editable
            && value
                .as_ref()
                .is_none_or(|number| min.is_none_or(|bound| number > bound));
        let increase = editable
            && value
                .as_ref()
                .is_none_or(|number| max.is_none_or(|bound| number < bound));
        let pointer = if has_controls {
            numeric_steps_with_width(
                ui,
                &response,
                label,
                decrease,
                increase,
                width,
                variant,
                &InputNumberFieldOptions {
                    mode: appearance.mode,
                    up_icon: appearance.up_icon,
                    down_icon: appearance.down_icon,
                    ..Default::default()
                },
            ) as i32
        } else {
            0
        };
        let keyboard = if focused && appearance.keyboard && !was_composing && !escape {
            ui.input_mut(|input| {
                let modifiers = if input.modifiers.shift {
                    Modifiers::SHIFT
                } else {
                    Modifiers::NONE
                };
                i32::from(input.consume_key(modifiers, Key::ArrowUp))
                    - i32::from(input.consume_key(modifiers, Key::ArrowDown))
            })
        } else {
            0
        };
        let wheel = if focused
            && !was_composing
            && !escape
            && appearance.change_on_wheel
            && ui.rect_contains_pointer(response.rect)
        {
            decimal_wheel_step(ui, &mut draft)
        } else {
            draft.wheel_distance = 0.0;
            0
        };
        let multiplier = if ui.input(|input| input.modifiers.shift) {
            10
        } else {
            1
        };
        for (direction, source) in [
            (keyboard, InputNumberStepSource::Keyboard),
            (pointer, InputNumberStepSource::Handler),
            (wheel, InputNumberStepSource::Wheel),
        ] {
            let current = value.as_ref();
            if !(direction > 0
                && editable
                && current.is_none_or(|number| max.is_none_or(|bound| number < bound))
                || direction < 0
                    && editable
                    && current.is_none_or(|number| min.is_none_or(|bound| number > bound)))
            {
                continue;
            }
            let step = if options.step.sign() == bigdecimal::num_bigint::Sign::Plus {
                options.step.clone()
            } else {
                Decimal::from(1)
            };
            let offset = step * Decimal::from(direction.unsigned_abs() * multiplier);
            let base = value.clone().unwrap_or_default();
            let edited = if direction > 0 {
                base + &offset
            } else {
                base - &offset
            };
            *value = Some(bound_decimal(edited, options.precision, min, max));
            draft.text = display(value.as_ref());
            if source == InputNumberStepSource::Handler && !response.has_focus() {
                response.request_focus();
            }
            if let Some(mut edit) = TextEdit::load_state(ui.ctx(), response.id) {
                // Updating the draft outside TextEdit would otherwise retain a selection
                // over the previous value and hide the new value's trailing digits.
                let end = CCursor::new(draft.text.chars().count());
                edit.cursor.set_char_range(Some(CCursorRange::one(end)));
                edit.store(ui.ctx(), response.id);
            }
            if let Some(callback) = appearance.on_step
                && let Some(value) = value.as_ref()
            {
                callback(DecimalInputStep {
                    value,
                    offset: &offset,
                    increase: direction > 0,
                    source,
                });
            }
        }
        if enter && let Some(callback) = appearance.on_press_enter {
            callback(value.as_ref());
        }
        if cleared && let Some(callback) = appearance.on_clear {
            callback();
        }
        draft.focused = response.has_focus() && !escape;
        if immediate {
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_role(Role::SpinButton));
        }
        if commit || pointer != 0 || wheel != 0 || keyboard != 0 || escape {
            ui.ctx().request_repaint();
        }
        response
    };
    let mut response = if inline {
        // Use the full field height when establishing a centered Compact slot.
        // The intrinsic height of a generic horizontal scope is smaller than the editor.
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), metrics.height(size)),
            egui::Layout::left_to_right(egui::Align::Center),
            draw,
        )
    } else {
        ui.horizontal(draw)
    }
    .inner;
    draft.source.clone_from(value);
    ui.data_mut(|data| data.insert_temp(id, draft));
    response.flags.remove(egui::response::Flags::CHANGED);
    if *value != before {
        response.mark_changed();
    }
    response
}

/// Read exact text with the configured separator or parser. Example: `"0,1" -> 0.1`.
fn parse_decimal_edit(text: &str, appearance: &DecimalFieldOptions<'_>) -> Option<Decimal> {
    if let Some(format) = appearance.format {
        (format.parse)(text)
    } else if let Some(separator) = appearance.decimal_separator {
        parse_decimal(&text.replace(separator, "."))
    } else {
        parse_decimal(text)
    }
}

/// Accumulate wheel deltas into signed steps. Example: a 100-point positive scroll produces one step.
fn decimal_wheel_step(ui: &mut Ui, draft: &mut DecimalDraft) -> i32 {
    ui.input_mut(|input| {
        let mut steps = 0;
        let mut consumed = false;
        for event in &input.events {
            let egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            if !delta.y.is_finite() || delta.y == 0.0 || modifiers.command || modifiers.ctrl {
                continue;
            }
            consumed = true;
            let distance = delta.y
                * match unit {
                    egui::MouseWheelUnit::Point => 1.0,
                    egui::MouseWheelUnit::Line => 40.0,
                    egui::MouseWheelUnit::Page => 800.0,
                };
            if input.time - draft.wheel_time > 0.2
                || draft.wheel_distance.signum() != distance.signum()
            {
                draft.wheel_distance = 0.0;
            }
            draft.wheel_time = input.time;
            draft.wheel_distance += distance;
            if draft.wheel_distance.abs() >= 100.0 {
                let direction = draft.wheel_distance.signum();
                steps += direction as i32;
                draft.wheel_distance -= direction * 100.0;
            }
        }
        if consumed {
            input.smooth_scroll_delta.y = 0.0;
        }
        steps
    })
}

/// Format an exact value with custom presentation. Example: `0.1 -> "0,1"`.
fn format_decimal(
    value: Option<&Decimal>,
    precision: Option<u32>,
    appearance: &DecimalFieldOptions<'_>,
) -> String {
    if let (Some(format), Some(value)) = (appearance.format, value) {
        return (format.format)(value);
    }
    let text = display_decimal(value, precision);
    if let Some(separator) = appearance.decimal_separator {
        text.replace('.', &separator.to_string())
    } else {
        text
    }
}

/// Parse ordinary decimal notation as exact data. Example: ".005" is exactly five thousandths.
fn parse_decimal(text: &str) -> Option<Decimal> {
    let text = text.trim();
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    let mut point = false;
    let mut digits = false;
    for byte in unsigned.bytes() {
        match byte {
            b'0'..=b'9' => digits = true,
            b'.' if !point => point = true,
            _ => return None,
        }
    }
    digits.then(|| Decimal::from_str(text).ok()).flatten()
}

/// Round an edit, then apply its bounds. Example: an edit above ten is stored as ten.
fn bound_decimal(
    value: Decimal,
    precision: Option<u32>,
    min: Option<&Decimal>,
    max: Option<&Decimal>,
) -> Decimal {
    let value = if let Some(precision) = precision {
        value.with_scale_round(i64::from(precision), RoundingMode::HalfUp)
    } else {
        value.normalized()
    };
    if let Some(min) = min
        && value < *min
    {
        min.clone()
    } else if let Some(max) = max
        && value > *max
    {
        max.clone()
    } else {
        value
    }
}

/// Display a stored value without rounding it to fit the current editor settings.
fn display_decimal(value: Option<&Decimal>, precision: Option<u32>) -> String {
    value.map_or_else(String::new, |value| {
        if let Some(precision) = precision
            && value.fractional_digit_count() < i64::from(precision)
        {
            value.with_scale(i64::from(precision)).to_plain_string()
        } else {
            value.to_plain_string()
        }
    })
}
