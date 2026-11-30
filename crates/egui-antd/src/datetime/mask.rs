use std::ops::Range;

use egui::{Event, EventFilter, Id, Key, Popup, Response, Role, Sense, Ui, WidgetInfo, pos2, vec2};

use super::{
    Date, DateEra, DatePickerBehavior, DatePickerOptions, DateTime, DateTimePickerOptions,
    FieldAppearance, TemporalFieldOptions, date_preset_preview, date_time::show_date_time_popup,
    show_date_popup,
};
use crate::{Theme, ThemeMetrics};

/// Edit a date by segment and pick from the same calendar. Example: YYYY-MM-DD.
pub fn date_picker_masked(
    ui: &mut Ui,
    id: Id,
    placeholder: &str,
    initial_month: Date,
    selected: &mut Option<Date>,
    options: DatePickerOptions<'_>,
    behavior: DatePickerBehavior<'_>,
) -> Response {
    let preset_preview = date_preset_preview(ui, id, options, behavior);
    let before = *selected;
    let (response, state) = masked_field(
        ui,
        id,
        placeholder,
        selected,
        options.enabled,
        options.field,
        options.format,
        "%Y-%m-%d",
        behavior.locale.picker_era(options.era).era,
        false,
        behavior.allow_clear,
        preset_preview,
        |date| {
            options.min.is_none_or(|min| date >= min)
                && options.max.is_none_or(|max| date <= max)
                && behavior
                    .disabled_date
                    .is_none_or(|disabled| !disabled(date))
        },
    );
    if before != *selected
        && let Some(notify) = behavior.on_change
    {
        notify(*selected);
    }
    if state.cleared
        && let Some(notify) = behavior.on_clear
    {
        notify();
    }
    show_date_popup(
        ui,
        id,
        response,
        initial_month,
        selected,
        options,
        behavior,
        Some(state),
    )
}

/// Edit a date and time by segment. Example: YYYY-MM-DD HH:mm:ss.
pub fn date_time_picker_masked(
    ui: &mut Ui,
    id: Id,
    placeholder: &str,
    initial_month: Date,
    selected: &mut Option<DateTime>,
    options: DateTimePickerOptions<'_>,
) -> Response {
    let before = *selected;
    let (response, state) = masked_field(
        ui,
        id,
        placeholder,
        selected,
        options.date.enabled && options.time.enabled,
        options.date.field,
        options.format,
        "%Y-%m-%d %H:%M:%S",
        options.calendar.locale.picker_era(options.date.era).era,
        true,
        options.calendar.allow_clear,
        None,
        |value: DateTime| {
            let date = value.date();
            let time = value.time();
            options.date.min.is_none_or(|min| date >= min)
                && options.date.max.is_none_or(|max| date <= max)
                && options
                    .calendar
                    .disabled_date
                    .is_none_or(|disabled| !disabled(date))
                && options.time.allows(time)
                && options
                    .disabled_time
                    .is_none_or(|disabled| !disabled(date, time))
        },
    );
    if state.cleared
        && let Some(notify) = options.on_calendar_change
    {
        notify(None);
    }
    if before != *selected
        && let Some(notify) = options.on_change
    {
        notify(*selected);
    }
    if state.cleared
        && let Some(notify) = options.on_clear
    {
        notify();
    }
    show_date_time_popup(
        ui,
        id,
        response,
        initial_month,
        selected,
        options,
        Some(state),
    )
}

/// A numeric portion of a date mask and its valid display range.
#[derive(Clone)]
struct Segment {
    /// Range in the ASCII display template.
    positions: Range<usize>,
    /// Lowest value accepted by arrow navigation.
    min: u32,
    /// Highest value accepted by arrow navigation.
    max: u32,
}

/// Parsed numeric template. Example: the segments of YYYY-MM-DD are year, month and day.
struct Mask {
    /// Chrono parser format used to validate input.
    format: String,
    /// Year numbers represented in the editor. Example: Buddhist 2567 maps to 2024.
    era: DateEra,
    /// Template painted before a digit is entered.
    placeholder: String,
    /// Segments in visual order, including non-calendar time segments.
    segments: Vec<Segment>,
}

impl Mask {
    /// Accept fixed-width numeric Chrono directives and ASCII separators.
    fn new(format: &str, era: DateEra) -> Option<Self> {
        if !format.is_ascii() {
            return None;
        }
        let mut mask = Self {
            format: format.to_owned(),
            era,
            placeholder: String::new(),
            segments: Vec::new(),
        };
        let mut chars = format.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                if c.is_ascii_alphanumeric() {
                    return None;
                }
                mask.placeholder.push(c);
                continue;
            }
            let directive = chars.next()?;
            let (label, min, max) = match directive {
                'Y' => ("YYYY", 0, 9999),
                'm' => ("MM", 1, 12),
                'd' => ("DD", 1, 31),
                'H' => ("HH", 0, 23),
                'M' => ("mm", 0, 59),
                'S' => ("ss", 0, 59),
                _ => return None,
            };
            let start = mask.placeholder.len();
            mask.placeholder.push_str(label);
            mask.segments.push(Segment {
                positions: start..mask.placeholder.len(),
                min,
                max,
            });
        }
        (!mask.segments.is_empty()).then_some(mask)
    }

    /// Keep separators intact. Example: 2026-11-15 fits YYYY-MM-DD.
    fn fits(&self, text: &str) -> bool {
        if text.len() != self.placeholder.len() || !text.is_ascii() {
            return false;
        }
        text.bytes()
            .zip(self.placeholder.bytes())
            .all(|(value, mask)| {
                if mask.is_ascii_alphabetic() {
                    value.is_ascii_digit()
                } else {
                    value == mask
                }
            })
    }

    /// Find the segment nearest the clicked text character.
    fn nearest(&self, cursor: usize) -> usize {
        self.segments
            .iter()
            .enumerate()
            .min_by_key(|(_, segment)| {
                cursor
                    .clamp(segment.positions.start, segment.positions.end)
                    .abs_diff(cursor)
            })
            .map_or(0, |(index, _)| index)
    }
}

/// A plain date or combined date-time value accepted by the mask.
pub(super) trait MaskedValue: Copy + PartialEq + Send + Sync + 'static {
    /// Format this value using the mask's Chrono directives.
    fn format_mask(self, format: &str, era: DateEra) -> String;
    /// Validate and parse a date or date and time. Example: invalid February dates fail.
    fn parse_mask(text: &str, format: &str, era: DateEra) -> Option<Self>;
}

impl MaskedValue for Date {
    /// Format a plain date. Example: the ISO directives yield 2026-11-15.
    fn format_mask(self, format: &str, era: DateEra) -> String {
        era.format_date(self, format)
    }
    /// Parse a date without a clock value.
    fn parse_mask(text: &str, format: &str, era: DateEra) -> Option<Self> {
        era.parse_date(text, format)
    }
}

impl MaskedValue for DateTime {
    /// Format both date and time segments.
    fn format_mask(self, format: &str, era: DateEra) -> String {
        era.format_datetime(self, format)
    }
    /// Parse a populated date and time field.
    fn parse_mask(text: &str, format: &str, era: DateEra) -> Option<Self> {
        era.parse_datetime(text, format)
    }
}

/// A draft remains separate from the committed date while the field is focused.
#[derive(Clone)]
struct MaskDraft<T> {
    /// Caller value when the draft was created.
    source: Option<T>,
    /// Last valid date entered during this edit.
    candidate: Option<T>,
    /// Template after local editing.
    text: String,
    /// Selected segment.
    active: usize,
    /// Digits accumulated for the current segment.
    digits: String,
}

impl<T: MaskedValue> MaskDraft<T> {
    /// Restore a controlled value or initialize the unfilled template.
    fn new(source: Option<T>, mask: &Mask) -> Self {
        let text = source
            .map(|value| value.format_mask(&mask.format, mask.era))
            .filter(|value| mask.fits(value))
            .unwrap_or_else(|| mask.placeholder.clone());
        Self {
            source,
            candidate: source,
            text,
            active: 0,
            digits: String::new(),
        }
    }

    /// Apply digit entry and advance when the current segment is filled.
    fn type_digits(&mut self, mask: &Mask, text: &str, allowed: &impl Fn(T) -> bool) {
        for char in text.chars().filter(char::is_ascii_digit) {
            let positions = mask.segments[self.active].positions.clone();
            self.digits.push(char);
            let width = positions.len();
            self.text
                .replace_range(positions, &format!("{:0>width$}", self.digits));
            self.update_candidate(mask, allowed);
            if self.digits.len() == width {
                self.step(mask, 1);
            }
        }
    }

    /// Keep the last valid edit when a digit makes a date invalid.
    fn update_candidate(&mut self, mask: &Mask, allowed: &impl Fn(T) -> bool) {
        if mask.fits(&self.text)
            && let Some(value) =
                T::parse_mask(&self.text, &mask.format, mask.era).filter(|value| allowed(*value))
        {
            self.candidate = Some(value);
        }
    }

    /// Move one position without stepping beyond the first or last segment.
    fn step(&mut self, mask: &Mask, delta: isize) {
        self.active = self
            .active
            .saturating_add_signed(delta)
            .min(mask.segments.len() - 1);
        self.digits.clear();
    }

    /// Handle editing keys and wrap numeric changes inside the current segment bounds.
    fn key(&mut self, mask: &Mask, key: Key) {
        let segment = &mask.segments[self.active];
        match key {
            Key::ArrowLeft => self.step(mask, -1),
            Key::ArrowRight => self.step(mask, 1),
            Key::Backspace | Key::Delete => {
                self.text.replace_range(
                    segment.positions.clone(),
                    &mask.placeholder[segment.positions.clone()],
                );
                self.digits.clear();
            }
            Key::ArrowUp | Key::ArrowDown => {
                let up = key == Key::ArrowUp;
                let text = &self.text[segment.positions.clone()];
                let value = text
                    .parse::<u32>()
                    .ok()
                    .filter(|v| (segment.min..=segment.max).contains(v));
                let next = match value {
                    Some(value) if up && value < segment.max => value + 1,
                    Some(value) if !up && value > segment.min => value - 1,
                    _ if up => segment.min,
                    _ => segment.max,
                };
                let width = segment.positions.len();
                self.text
                    .replace_range(segment.positions.clone(), &format!("{next:0width$}"));
                self.digits.clear();
            }
            _ => {}
        }
    }

    /// Handle one editor event. Enter or Tab confirms the current candidate.
    fn edit_event(&mut self, mask: &Mask, event: &Event, allowed: &impl Fn(T) -> bool) -> bool {
        match event {
            Event::Text(text) => self.type_digits(mask, text, allowed),
            Event::Paste(text) if mask.fits(text) => {
                if let Some(value) =
                    T::parse_mask(text, &mask.format, mask.era).filter(|value| allowed(*value))
                {
                    self.text.clone_from(text);
                    self.candidate = Some(value);
                    self.digits.clear();
                }
            }
            Event::Key {
                key: Key::Enter | Key::Tab,
                pressed: true,
                ..
            } => return true,
            Event::Key {
                key, pressed: true, ..
            } => {
                self.key(mask, *key);
                self.update_candidate(mask, allowed);
            }
            _ => {}
        }
        false
    }
}

/// Masked endpoint text and its active segment.
pub(super) struct MaskText {
    /// Digits and template text to paint in the range.
    pub(super) text: String,
    /// Selected segment in the template.
    pub(super) segment: Range<usize>,
}

impl MaskText {
    /// Paint the selected segment before the caller draws the text.
    pub(super) fn paint_selection(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        galley: &egui::Galley,
        origin: egui::Pos2,
    ) {
        let x = |index| {
            galley
                .pos_from_cursor(egui::text::CCursor::new(index))
                .min
                .x
                + origin.x
        };
        let selection = egui::Rect::from_min_max(
            pos2(x(self.segment.start), origin.y),
            pos2(x(self.segment.end), origin.y + galley.size().y),
        );
        painter.rect_filled(selection, 0, Theme::current(ui).primary.background);
    }
}

/// Result of editing one end of a range.
pub(super) struct RangeMaskEdit<T> {
    /// Text and selection to paint for the active field.
    pub(super) display: MaskText,
    /// Newly entered valid candidate for the common range draft.
    pub(super) preview: Option<T>,
    /// Confirmed numeric value when Enter or Tab was pressed.
    pub(super) submitted: Option<T>,
}

/// Edit one focused endpoint using the same numeric segments as a single-date mask.
pub(super) fn edit_range_mask<T: MaskedValue>(
    ui: &Ui,
    response: &Response,
    field: egui::Rect,
    font: egui::FontId,
    value: Option<T>,
    format: &str,
    fallback: &str,
    era: DateEra,
    allowed: impl Fn(T) -> bool,
) -> Option<RangeMaskEdit<T>> {
    if !response.has_focus() {
        return None;
    }
    let mask = Mask::new(format, era)
        .unwrap_or_else(|| Mask::new(fallback, era).expect("built-in mask format"));
    let id = response.id.with(("range-mask", &mask.format, era));
    let mut draft = ui
        .data(|data| data.get_temp::<MaskDraft<T>>(id))
        .filter(|draft| draft.source == value && !response.gained_focus())
        .unwrap_or_else(|| MaskDraft::new(value, &mask));
    if response.clicked()
        && let Some(point) = response.interact_pointer_pos()
    {
        let galley = ui
            .painter()
            .layout_no_wrap(draft.text.clone(), font, Theme::current(ui).text);
        let origin = pos2(field.left(), field.center().y - galley.size().y * 0.5);
        draft.active = mask.nearest(galley.cursor_from_pos(point - origin).index.into());
        draft.digits.clear();
    }
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            response.id,
            EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
                ..Default::default()
            },
        )
    });
    let events = ui.input(|input| input.events.clone());
    let mut submit = false;
    for event in &events {
        submit |= draft.edit_event(&mask, event, &allowed);
    }
    let candidate = draft.candidate.filter(|value| allowed(*value));
    let preview = candidate.filter(|_| candidate != value);
    let submitted = candidate.filter(|_| submit);
    let display = MaskText {
        text: draft.text.clone(),
        segment: mask.segments[draft.active].positions.clone(),
    };
    draft.source = preview.or(value);
    ui.data_mut(|data| data.insert_temp(id, draft));
    Some(RangeMaskEdit {
        display,
        preview,
        submitted,
    })
}

/// Open request and typed value that the popup can preview.
#[derive(Clone, Copy)]
pub(super) struct MaskPopup<T> {
    /// Whether an interaction opens the popup.
    pub(super) open: bool,
    /// Last valid value being edited.
    pub(super) preview: Option<T>,
    /// Whether the clear button has been activated.
    cleared: bool,
}

/// Draw an accessible text field with custom segment selection and reusable popup anchoring.
fn masked_field<T: MaskedValue>(
    ui: &mut Ui,
    id: Id,
    placeholder: &str,
    selected: &mut Option<T>,
    enabled: bool,
    options: TemporalFieldOptions,
    format: &str,
    fallback: &str,
    era: DateEra,
    combined: bool,
    allow_clear: bool,
    preset_preview: Option<T>,
    allowed: impl Fn(T) -> bool,
) -> (Response, MaskPopup<T>) {
    let mask = Mask::new(format, era)
        .unwrap_or_else(|| Mask::new(fallback, era).expect("built-in mask format"));
    let draft_id = id.with(("mask", &mask.format, era));
    let mut draft = ui
        .data(|data| data.get_temp::<MaskDraft<T>>(draft_id))
        .filter(|draft| draft.source == *selected)
        .unwrap_or_else(|| MaskDraft::new(*selected, &mask));
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let appearance = FieldAppearance::new(ui, options);
    let enabled = enabled && ui.is_enabled();
    let font = metrics.font(appearance.size);
    let inset = appearance.inset();
    let reserve = ui
        .painter()
        .layout_no_wrap(mask.placeholder.clone(), font.clone(), theme.text)
        .size()
        .x;
    let base = if combined { 225.0 } else { 137.0 };
    let width = appearance
        .width
        .unwrap_or(
            (reserve + inset * 2.0 + 24.0).max(base)
                + appearance.prefix_width()
                + appearance.suffix_width()
                - 14.0,
        )
        .min(ui.available_width().max(55.0));
    let (_, bounds) = ui.allocate_space(vec2(width, appearance.height(metrics)));
    let suffix_center = pos2(
        bounds.right() - inset - appearance.suffix_width() * 0.5,
        bounds.center().y,
    );
    let can_clear = enabled && allow_clear && draft.candidate.is_some();
    let field = if can_clear {
        egui::Rect::from_min_max(
            bounds.min,
            pos2(
                (suffix_center.x - appearance.suffix_width() * 0.5 - 5.0).max(bounds.left()),
                bounds.bottom(),
            ),
        )
    } else {
        bounds
    };
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let mut response = ui
        .interact(field, id.with("field"), sense)
        .on_hover_cursor(if enabled {
            egui::CursorIcon::Text
        } else {
            egui::CursorIcon::NotAllowed
        });
    let clear = can_clear.then(|| {
        let target = egui::Rect::from_min_max(field.right_top(), bounds.max);
        let clear = ui.interact(target, id.with("clear"), Sense::click());
        clear.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Clear"));
        clear
    });
    let cleared = clear.as_ref().is_some_and(Response::clicked);
    response.rect = bounds;
    let popup_id = id.with("popup");
    let open = enabled
        && (response.clicked() || response.gained_focus())
        && !Popup::is_id_open(ui.ctx(), popup_id);
    if enabled && response.clicked() && !response.has_focus() {
        response.request_focus();
    }
    let focused = enabled && response.has_focus();
    let active_before = enabled && (focused || response.lost_focus());
    let mut commit = active_before && ui.input(|input| input.key_pressed(Key::Tab));
    commit |= enabled && response.lost_focus() && !Popup::is_id_open(ui.ctx(), popup_id);
    let mut cancel = false;
    if focused && !cleared {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                response.id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                    ..Default::default()
                },
            )
        });
        let events = ui.input(|input| input.events.clone());
        for event in &events {
            if matches!(
                event,
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                }
            ) {
                cancel = true;
            } else {
                commit |= draft.edit_event(&mask, event, &allowed);
            }
        }
    }
    if cleared || cancel || commit {
        let value = if cleared {
            None
        } else if commit && !cancel {
            draft.candidate
        } else {
            *selected
        };
        if *selected != value {
            *selected = value;
            response.mark_changed();
        }
        draft = MaskDraft::new(*selected, &mask);
        Popup::close_id(ui.ctx(), popup_id);
        response.surrender_focus();
    }
    let focused = focused && !commit && !cancel && !cleared;
    appearance.paint(
        ui,
        bounds,
        enabled,
        focused || Popup::is_id_open(ui.ctx(), popup_id),
    );
    let preview_text = preset_preview.map(|value| value.format_mask(&mask.format, era));
    let content = if let Some(preview_text) = preview_text.as_deref() {
        preview_text
    } else if focused || selected.is_some() {
        draft.text.as_str()
    } else {
        placeholder
    };
    let foreground = if enabled && preset_preview.is_none() && (focused || selected.is_some()) {
        theme.text
    } else {
        theme.muted
    };
    let galley = appearance.layout_text(ui, content, font, foreground);
    appearance.paint_prefix(ui, bounds, enabled);
    let origin = pos2(
        bounds.left() + inset + appearance.prefix_width(),
        bounds.center().y - galley.size().y * 0.5,
    );
    let clip = egui::Rect::from_min_max(
        bounds.min,
        pos2(
            (bounds.right() - inset - appearance.suffix_width() - 5.0).max(bounds.left()),
            bounds.bottom(),
        ),
    );
    let painter = ui.painter().with_clip_rect(clip);
    if focused && preset_preview.is_none() {
        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            draft.active = mask.nearest(galley.cursor_from_pos(pos - origin).index.into());
            draft.digits.clear();
        }
        MaskText {
            text: String::new(),
            segment: mask.segments[draft.active].positions.clone(),
        }
        .paint_selection(ui, &painter, &galley, origin);
    }
    painter.galley(origin, galley, foreground);
    let clearing = can_clear && (focused || ui.rect_contains_pointer(bounds));
    appearance.paint_suffix(ui, suffix_center, "calendar", clearing, enabled);
    response.widget_info(|| WidgetInfo::labeled(Role::TextInput, enabled, placeholder));
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_value(content));
    let state = MaskPopup {
        open: open && !commit && !cancel && !cleared,
        cleared,
        preview: draft
            .candidate
            .filter(|_| focused && draft.candidate != draft.source),
    };
    ui.data_mut(|data| data.insert_temp(draft_id, draft));
    (response, state)
}
