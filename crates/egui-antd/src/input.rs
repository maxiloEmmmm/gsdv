use egui::{
    Align, Align2, AtomExt, AtomKind, Color32, CursorIcon, Event, Frame, Id, IdSalt, ImeEvent,
    Layout, Margin, Pos2, Rect, Response, RichText, Role, Sense, Shape, Stroke, StrokeKind,
    TextEdit, Ui, UiBuilder, Widget, WidgetInfo, pos2,
    text::{CCursor, LayoutJob, TextFormat},
    text_selection::CCursorRange,
    vec2,
};

use crate::{
    ComponentDefaults, ComponentTokens, IconColors, IconStyle, OfficialIcon, Size, Theme,
    ThemeMetrics,
};

/// Validation state for an outlined input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputStatus {
    /// No validation message.
    #[default]
    Normal,
    /// Warning.
    Warning,
    /// Error.
    Error,
}

/// Surface treatment used by Ant Design's text inputs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputVariant {
    /// Bordered field on the theme surface.
    #[default]
    Outlined,
    /// Subtle filled field that gains a border on focus.
    Filled,
    /// Transparent field.
    Borderless,
    /// Field with a bottom border.
    Underlined,
}

/// A single-line Ant Design input backed by egui's native text editor.
#[must_use = "Add the input to an egui Ui"]
pub struct Input<'a> {
    /// Editable value owned by the caller.
    value: &'a mut String,
    /// Shared visual tokens.
    theme: Option<&'a Theme>,
    /// Hint shown while the value is empty.
    placeholder: String,
    /// Accessible name supplied by a visible label.
    label: Option<Id>,
    /// Explicit control size, or the provider default when unset.
    size: Option<Size>,
    /// Validation border and focus color.
    status: InputStatus,
    /// Optional radius for the field surface.
    corner_radius: Option<egui::CornerRadius>,
    /// Overall control width in points.
    width: Option<f32>,
    /// Minimum surface height when a joined control is taller.
    joined_min_height: f32,
    /// Font size and padding for compact editors embedded in another widget.
    compact_text: Option<(f32, u8)>,
    /// Whether the value can be selected or edited.
    enabled: bool,
    /// Whether selection and copying remain available without editing.
    read_only: bool,
    /// Accessible clear button label, when enabled.
    clear_label: Option<String>,
    /// Custom artwork for the clear action.
    clear_icon: Option<OfficialIcon>,
    /// Include the clear action when tabbing between controls.
    clear_tab_stop: bool,
    /// Explicit surface treatment, or the provider default when unset.
    variant: Option<InputVariant>,
    /// Maximum number of Unicode scalar values accepted from editing.
    max_length: Option<usize>,
    /// Display the input's character count.
    show_count: bool,
    /// Override the enabled counter's normal text color.
    count_color: Option<Color32>,
    /// Advisory maximum separate from the editor's hard limit.
    count_max: Option<usize>,
    /// Count with the caller's unit, such as grapheme clusters.
    count_strategy: Option<&'a dyn Fn(&str) -> usize>,
    /// Format a visible counter using the value, count, and optional limit.
    count_formatter: Option<&'a dyn Fn(&str, usize, Option<usize>) -> String>,
    /// Rewrite an edit exceeding the count maximum.
    count_exceed_formatter: Option<&'a dyn Fn(&str, usize) -> String>,
    /// Whether to obscure the value and prevent copying.
    password: bool,
    /// Non-editable text shown before the value.
    prefix: String,
    /// Official icon occupying the prefix slot.
    prefix_icon: Option<OfficialIcon>,
    /// Non-editable text shown after the value.
    suffix: String,
    /// Width of a control painted by the caller inside the trailing edge.
    trailing_reserved: f32,
    /// Reserve the trailing space only while the input is active.
    trailing_reserved_when_active: bool,
    /// Width of each side control in a centered editor.
    centered_side_width: Option<f32>,
    /// Optional visible rows for a multiline editor.
    rows: Option<usize>,
    /// Explicit textarea height in egui points.
    textarea_height: Option<f32>,
    /// Minimum and optional maximum rows for a content-sized editor.
    auto_size: Option<(usize, Option<usize>)>,
    /// Allow a manual height adjustment on a multiline editor.
    resizable: bool,
    /// Whether the right edge meets a trailing action.
    joined_right: bool,
    /// Stable editor ID for a picker that routes keyboard events before drawing it.
    editor_id: Option<Id>,
    /// Keys held by the editor while a suggestion list is open.
    event_filter: Option<egui::EventFilter>,
    /// Keep focus when the enclosing component handles Enter.
    keep_focus_on_enter: bool,
    /// Keep the normal text color when validation styling is applied.
    keep_normal_status_text: bool,
}

impl<'a> Input<'a> {
    /// Create an outlined input. Example: `Input::new(&mut name)`.
    pub fn new(value: &'a mut String) -> Self {
        Self {
            value,
            theme: None,
            placeholder: String::new(),
            label: None,
            size: None,
            status: InputStatus::Normal,
            corner_radius: None,
            width: None,
            joined_min_height: 0.0,
            compact_text: None,
            enabled: true,
            read_only: false,
            clear_label: None,
            clear_icon: None,
            clear_tab_stop: true,
            variant: None,
            max_length: None,
            show_count: false,
            count_color: None,
            count_max: None,
            count_strategy: None,
            count_formatter: None,
            count_exceed_formatter: None,
            password: false,
            prefix: String::new(),
            prefix_icon: None,
            suffix: String::new(),
            trailing_reserved: 0.0,
            trailing_reserved_when_active: false,
            centered_side_width: None,
            rows: None,
            textarea_height: None,
            auto_size: None,
            resizable: true,
            joined_right: false,
            editor_id: None,
            event_filter: None,
            keep_focus_on_enter: false,
            keep_normal_status_text: false,
        }
    }

    /// Use an explicit palette. Example: `.theme(&theme)`.
    pub fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }

    /// Show a hint when empty. Example: `.placeholder("Jane Doe")`.
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// Use a visible label as the accessible name. Example: `.labelled_by(label.id)`.
    pub fn labelled_by(mut self, id: Id) -> Self {
        self.label = Some(id);
        self
    }

    /// Give a composite widget a stable handle to its text editor.
    pub(crate) fn editor_id(mut self, id: Id) -> Self {
        self.editor_id = Some(id);
        self
    }

    /// Route selected navigation keys to the editor's owning composite widget.
    pub(crate) fn event_filter(mut self, filter: egui::EventFilter) -> Self {
        self.event_filter = Some(filter);
        self
    }

    /// Keep focus after a composite control commits. Example: Enter commits a number, then Down steps it.
    pub(crate) fn keep_focus_on_enter(mut self, keep: bool) -> Self {
        self.keep_focus_on_enter = keep;
        self
    }

    /// Set the control size. Example: `.size(Size::Large)`.
    pub fn size(mut self, size: Size) -> Self {
        self.size = Some(size);
        self
    }

    /// Set the validation state. Example: `.status(InputStatus::Error)`.
    pub fn status(mut self, status: InputStatus) -> Self {
        self.status = status;
        self
    }

    /// Set the field's corner radius. Example: `.corner_radius(4)` rounds all four corners.
    pub fn corner_radius(mut self, radius: impl Into<egui::CornerRadius>) -> Self {
        self.corner_radius = Some(radius.into());
        self
    }

    /// Set the preferred total width in egui points. Example: `.width(240.0)`.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Disable interaction. Example: `.enabled(false)`.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Allow selection and copying without editing. Example: `.read_only(true)`.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Add a clear button with a localized accessible name. Example: `.allow_clear("Clear name")`.
    pub fn allow_clear(mut self, label: impl Into<String>) -> Self {
        self.clear_label = Some(label.into());
        self
    }

    /// Enable clearing with custom artwork. Example: `.allow_clear_icon("Clear name", close)`.
    pub fn allow_clear_icon(mut self, label: impl Into<String>, icon: OfficialIcon) -> Self {
        self.clear_label = Some(label.into());
        self.clear_icon = Some(icon);
        self
    }

    /// Include the clear button in Tab navigation. Example: `.clear_tab_stop(false)` keeps pointer clearing.
    pub fn clear_tab_stop(mut self, tab_stop: bool) -> Self {
        self.clear_tab_stop = tab_stop;
        self
    }

    /// Change the surface treatment. Example: `.variant(InputVariant::Underlined)`.
    pub fn variant(mut self, variant: InputVariant) -> Self {
        self.variant = Some(variant);
        self
    }

    /// Limit additions made by the editor. Example: `.max_length(20)`.
    pub fn max_length(mut self, limit: usize) -> Self {
        self.max_length = Some(limit);
        self
    }

    /// Show the character count, including any limit. Example: three characters with a limit of 20 display `3 / 20`.
    pub fn show_count(mut self, show: bool) -> Self {
        self.show_count = show;
        self
    }

    /// Color the enabled counter. Example: `.count_color(Color32::BLUE)`.
    pub fn count_color(mut self, color: Color32) -> Self {
        self.count_color = Some(color);
        self
    }

    /// Mark the value over this count in red. Example: `.count_max(10)` still accepts an eleventh character.
    pub fn count_max(mut self, max: usize) -> Self {
        self.count_max = Some(max);
        self
    }

    /// Set the unit counted by the advisory limit and counter. Example: `.count_strategy(&|text| text.split_whitespace().count())`.
    pub fn count_strategy(mut self, strategy: &'a dyn Fn(&str) -> usize) -> Self {
        self.count_strategy = Some(strategy);
        self
    }

    /// Render a custom counter. Example: `.count_formatter(&|_, count, _| format!("{count} words"))`.
    pub fn count_formatter(
        mut self,
        formatter: &'a dyn Fn(&str, usize, Option<usize>) -> String,
    ) -> Self {
        self.count_formatter = Some(formatter);
        self.show_count = true;
        self
    }

    /// Rewrite user edits that exceed the advisory maximum. Example: `.count_exceed_formatter(&|text, max| text.chars().take(max).collect())`.
    pub fn count_exceed_formatter(mut self, formatter: &'a dyn Fn(&str, usize) -> String) -> Self {
        self.count_exceed_formatter = Some(formatter);
        self
    }

    /// Use the native editor's password behavior. Example: `.password(true)`.
    pub fn password(mut self, password: bool) -> Self {
        self.password = password;
        self
    }

    /// Show non-editable text before the value. Example: `.prefix("@")`.
    pub fn prefix(mut self, prefix: impl Into<String>) -> Self {
        self.prefix = prefix.into();
        self.prefix_icon = None;
        self
    }

    /// Paint an official icon before the value. Example: `.prefix_icon(search_icon)`.
    pub fn prefix_icon(mut self, icon: OfficialIcon) -> Self {
        self.prefix.clear();
        self.prefix_icon = Some(icon);
        self
    }

    /// Show non-editable text after the value. Example: `.suffix(".com")`.
    pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
        self.suffix = suffix.into();
        self
    }

    /// Display a multiline text area. Example: `.multiline(4)` shows four editable lines.
    pub fn multiline(mut self, rows: usize) -> Self {
        self.rows = Some(rows.max(1));
        self.auto_size = None;
        self
    }

    /// Show a textarea with a fixed height. Example: `.textarea_height(50.0)` uses 50 points.
    pub fn textarea_height(mut self, height: f32) -> Self {
        self.rows.get_or_insert(1);
        self.textarea_height = (height.is_finite() && height > 0.0).then_some(height);
        self
    }

    /// Fit a multiline control to wrapped text. Example: `.auto_size(2, Some(6))` grows from two to six rows.
    pub fn auto_size(mut self, min_rows: usize, max_rows: Option<usize>) -> Self {
        let min_rows = min_rows.max(1);
        self.rows = Some(min_rows);
        self.auto_size = Some((min_rows, max_rows.map(|max| max.max(min_rows))));
        self
    }

    /// Allow vertical resizing for a fixed-row text area. Example: `.resizable(false)` hides the grip.
    pub fn resizable(mut self, enabled: bool) -> Self {
        self.resizable = enabled;
        self
    }

    /// Reserve space for a trailing control. Example: InputNumber embeds its two step buttons.
    pub(crate) fn trailing_reserved(mut self, width: f32) -> Self {
        self.trailing_reserved = width;
        self
    }

    /// Give a composite control room for its actions only on hover or focus.
    pub(crate) fn trailing_reserved_when_active(mut self, width: f32) -> Self {
        self.trailing_reserved = width;
        self.trailing_reserved_when_active = true;
        self
    }

    /// Center the value and make room for side controls. Example: a spinner reserves 37 points at each edge.
    pub(crate) fn centered(mut self, side_width: f32) -> Self {
        self.centered_side_width = Some(side_width);
        self
    }

    /// Color the validation border without tinting the contents. Example: a warning numeric value stays black.
    pub(crate) fn keep_normal_status_text(mut self) -> Self {
        self.keep_normal_status_text = true;
        self
    }

    /// Fit a compact editor inside a composite control. Example: `100%` in a 44-point field.
    pub(crate) fn compact_text(mut self, font_size: f32, padding: u8) -> Self {
        self.compact_text = Some((font_size, padding));
        self
    }

    /// Join the right edge to an adjacent action.
    pub(crate) fn joined_right(mut self) -> Self {
        self.joined_right = true;
        self
    }

    /// Stretch a joined input to its row height. Example: a small query grows to 32 points.
    pub(crate) fn joined_min_height(mut self, height: f32) -> Self {
        self.joined_min_height = height;
        self
    }
}

impl Widget for Input<'_> {
    /// Paint the frame and let TextEdit handle input. Example: `ui.add(Input::new(&mut value))`.
    fn ui(self, ui: &mut Ui) -> Response {
        let tokens = ComponentTokens::current(ui).input.unwrap_or_default();
        let theme = self.theme.copied().unwrap_or_else(|| {
            let theme = Theme::current(ui);
            tokens
                .primary
                .map_or(theme, |primary| primary.resolve(theme))
        });
        let metrics = ThemeMetrics::current(ui);
        let defaults = ComponentDefaults::current(ui);
        let compact = crate::layout::CompactItem::current(ui);
        let size = self
            .size
            .or(compact.and_then(|item| item.size))
            .or(defaults.size)
            .unwrap_or_default();
        let variant = self.variant.or(defaults.input_variant).unwrap_or_default();
        let enabled = self.enabled && ui.is_enabled();
        let rtl = crate::AntDirection::current(ui) == crate::AntDirection::Rtl;
        let clear_label = self.clear_label.filter(|_| enabled && !self.read_only);
        let clear_width = if clear_label.is_some() { 24.0 } else { 0.0 };
        let side_width = self.centered_side_width.unwrap_or_default();
        let width = self
            .width
            .unwrap_or_else(|| {
                if compact.is_some_and(|item| item.full_width) {
                    ui.available_width()
                } else {
                    ui.spacing().text_edit_width
                }
            })
            .min(ui.available_width())
            .max(40.0 + self.trailing_reserved + clear_width + 2.0 * side_width);
        let mut font = metrics.font(size);
        if let Some((font_size, _)) = self.compact_text {
            font.size = font_size;
        }
        let padding = self
            .compact_text
            .map(|(_, padding)| padding)
            .or(tokens.padding_inline)
            .unwrap_or(if size == Size::Small { 7 } else { 11 });
        let padding = padding.min(127) as i8;
        let line_height = (font.size * 22.0 / 14.0).round();
        let textarea_padding = if self.auto_size.is_some() {
            ((metrics.height(size) - line_height) * 0.5)
                .max(1.0)
                .round() as i8
        } else {
            5
        };
        let base_height = if let Some(height) = self.textarea_height {
            height
        } else if let Some((min_rows, max_rows)) = self.auto_size {
            let inner_width =
                width - 2.0 * f32::from(padding) - clear_width - self.trailing_reserved;
            let rows = ui
                .painter()
                .layout(
                    self.value.clone(),
                    font.clone(),
                    Color32::PLACEHOLDER,
                    inner_width.max(1.0),
                )
                .rows
                .len();
            let rows = rows.clamp(min_rows, max_rows.unwrap_or(usize::MAX));
            line_height * rows as f32 + 2.0 * f32::from(textarea_padding)
        } else {
            self.rows.map_or(metrics.height(size), |rows| {
                (font.size + 8.0) * rows as f32 + 10.0
            })
        }
        .max(self.joined_min_height);
        let resize_id = self
            .editor_id
            .unwrap_or_else(|| ui.next_auto_id())
            .with("textarea resize");
        let can_resize = self.rows.is_some() && self.auto_size.is_none() && self.resizable;
        let minimum_height = metrics.height(size).max(self.joined_min_height);
        let height = if can_resize {
            ui.data(|data| data.get_temp::<f32>(resize_id))
                .map_or(base_height, |offset| {
                    (base_height + offset).max(minimum_height)
                })
        } else {
            base_height
        };
        let count_below = self.show_count && self.rows.is_some();
        let count_height = if count_below {
            (font.size * 22.0 / 14.0).round()
        } else {
            0.0
        };
        let (id, bounds) = ui.allocate_space(vec2(width, height + count_height));
        let rect = Rect::from_min_size(bounds.min, vec2(width, height));
        let editor_id = self.editor_id.unwrap_or_else(|| id.with("text"));
        let track_composition = self.keep_focus_on_enter || self.count_exceed_formatter.is_some();
        let composing = track_composition && input_composing(ui, editor_id);
        let trailing_reserved = if self.trailing_reserved_when_active
            && !ui.rect_contains_pointer(rect)
            && !ui.memory(|memory| memory.has_focus(editor_id))
        {
            0.0
        } else {
            self.trailing_reserved
        };
        let mut edit_rect = rect;
        // The clear button follows the regional inline end. Reserve its hit area
        // outside the editor on the same side so it can receive the pointer press.
        edit_rect.min.x += side_width + if rtl { clear_width } else { 0.0 };
        edit_rect.max.x -= trailing_reserved + side_width + if rtl { 0.0 } else { clear_width };
        let editor_left = edit_rect.left();
        let count_galley = self.show_count.then(|| {
            ui.painter().layout_no_wrap(
                input_count(
                    self.value,
                    self.count_max.or(self.max_length),
                    self.count_strategy,
                    self.count_formatter,
                ),
                font.clone(),
                theme.secondary_text(),
            )
        });
        let editor_right = edit_rect.right();
        let count_width = count_galley.as_ref().map_or(0.0, |galley| {
            if count_below {
                0.0
            } else {
                galley.size().x + 4.0
            }
        });
        edit_rect.max.x = (edit_rect.right() - count_width).max(edit_rect.left() + 1.0);
        let painter = ui.painter().clone();
        // Reserve a shape before TextEdit paints, so the border and fill can use this frame's
        // focus result without covering the text or selection.
        let focus_shape = painter.add(Shape::Noop);
        let frame_shape = painter.add(Shape::Noop);
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(id)
                .max_rect(edit_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        // TextEdit inherits this floor before applying its own minimum size.
        // Keep the editor's hit region inside the component's configured height.
        child.spacing_mut().interact_size.y = edit_rect.height();
        if self.auto_size.is_some() {
            // Use the same line height for measurement and editing so wrapped lines fit
            // inside the field and the caret's scroll target uses the visible row positions.
            let row_height = child.fonts_mut(|fonts| fonts.row_height(&font));
            child.spacing_mut().extra_text_line_spacing = line_height - row_height;
            child.style_mut().scroll_animation = egui::style::ScrollAnimation::none();
        }
        let accent = match self.status {
            InputStatus::Normal => theme.primary,
            InputStatus::Warning => theme.warning,
            InputStatus::Error => theme.error,
        };
        let text_color = if !enabled {
            theme.muted
        } else if !self.keep_normal_status_text
            && variant != InputVariant::Outlined
            && self.status != InputStatus::Normal
        {
            accent.normal
        } else {
            theme.text
        };
        let visuals = child.visuals_mut();
        // TextEdit returns its selection inside the galley mesh. Make that fill
        // transparent so a visible selection can only come from our painter.
        visuals.selection.bg_fill = Color32::TRANSPARENT;
        visuals.selection.stroke = Stroke::new(1.0, text_color);
        visuals.text_cursor.stroke = Stroke::NONE;
        visuals.text_cursor.blink = false;
        let mut read_only_value = self.value.as_str();
        let buffer: &mut dyn egui::TextBuffer = if self.read_only {
            &mut read_only_value
        } else {
            self.value
        };
        let mut edit = if let Some(rows) = self.rows {
            // The outer control owns the visible size after dragging. Avoid imposing the original
            // row count as a lower bound on TextEdit because the user can shrink that viewport.
            TextEdit::multiline(buffer).desired_rows(if can_resize { 1 } else { rows })
        } else {
            TextEdit::singleline(buffer)
        };
        edit = edit
            .id(editor_id)
            .frame(Frame::NONE.inner_margin(Margin::symmetric(
                padding,
                if self.rows.is_some() {
                    textarea_padding
                } else {
                    0
                },
            )))
            .min_size(edit_rect.size())
            .desired_width(edit_rect.width())
            .font(font.clone())
            .align(if self.rows.is_some() {
                Align2::LEFT_TOP
            } else if self.centered_side_width.is_some() {
                Align2::CENTER_CENTER
            } else {
                Align2::LEFT_CENTER
            })
            .text_color(text_color)
            .hint_text(RichText::new(&self.placeholder).color(theme.muted))
            .password(self.password)
            .interactive(enabled);
        if let Some(filter) = self.event_filter {
            edit = edit.event_filter(filter);
        }
        if self.keep_focus_on_enter {
            edit = edit.return_key(None::<egui::KeyboardShortcut>);
        }
        if let Some(limit) = self.max_length {
            edit = edit.char_limit(limit);
        }
        let affix_size = vec2(font.size, font.size);
        if self.prefix_icon.is_some() {
            edit = edit.prefix(
                AtomKind::Empty
                    .atom_size(affix_size)
                    .atom_id(IdSalt::new("ant-prefix")),
            );
        } else if !self.prefix.is_empty() {
            edit = edit.prefix(
                RichText::new(&self.prefix)
                    .font(font.clone())
                    .atom_id(IdSalt::new("ant-prefix")),
            );
        }
        if !self.suffix.is_empty() {
            edit = edit.suffix(
                RichText::new(&self.suffix)
                    .font(font.clone())
                    .atom_id(IdSalt::new("ant-suffix")),
            );
        }
        // Keep the engine interactive so IME, keyboard and selection still work. Its
        // painter is transparent because the visible editor is drawn below from its layout.
        child.set_opacity(0.0);
        child.spacing_mut().scroll.fade.strength = 0.0;
        if self.compact_text.is_some() {
            child.spacing_mut().item_spacing.x = 0.0;
        }
        let mut output = if self.rows.is_some() {
            egui::ScrollArea::vertical()
                .id_salt(id.with("textarea-scroll"))
                .max_height(height)
                .min_scrolled_height(height)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut child, |ui| edit.show(ui))
                .inner
        } else {
            edit.show(&mut child)
        };
        if output.response.changed()
            && !composing
            && let (Some(max), Some(formatter)) = (self.count_max, self.count_exceed_formatter)
            && count_value(self.value, self.count_strategy) > max
        {
            let formatted = formatter(self.value, max);
            if formatted != *self.value {
                *self.value = formatted;
                let length = self.value.chars().count();
                let position = output
                    .cursor_range
                    .map_or(length, |range| range.primary.index.0.min(length));
                let range = CCursorRange::one(CCursor::new(position));
                output.cursor_range = Some(range);
                output.state.cursor.set_char_range(Some(range));
                output.state.clone().store(ui.ctx(), editor_id);
                // Replace the galley for this pass so discarded text never reaches the screen.
                let visible = if self.password {
                    "•".repeat(length)
                } else {
                    self.value.clone()
                };
                let mut job = LayoutJob::single_section(
                    visible,
                    output.galley.job.sections.first().map_or_else(
                        || TextFormat::simple(font.clone(), text_color),
                        |section| section.format.clone(),
                    ),
                );
                job.break_on_newline = self.rows.is_some();
                job.wrap = output.galley.job.wrap.clone();
                job.halign = output.galley.job.halign;
                output.galley = ui.painter().layout_job(job);
            }
        }
        let out_of_range = self
            .count_max
            .is_some_and(|max| count_value(self.value, self.count_strategy) > max);
        let display_color = if enabled && out_of_range {
            theme.error.normal
        } else {
            text_color
        };
        let text_rect = output.text_clip_rect.intersect(edit_rect);
        let text_painter = painter.with_clip_rect(text_rect);
        let origin = output.galley_pos - vec2(output.galley.rect.left(), 0.0);
        let active_editor =
            enabled && output.response.has_focus() && ui.input(|input| input.focused);
        if active_editor && let Some(range) = output.cursor_range.filter(|range| !range.is_empty())
        {
            paint_selection(
                &text_painter,
                &output.galley,
                origin,
                range,
                accent.background_active,
            );
        }
        if output.galley.text().is_empty() && !self.placeholder.is_empty() {
            let inner = edit_rect.shrink2(vec2(
                f32::from(padding),
                if self.rows.is_some() { 5.0 } else { 0.0 },
            ));
            let start = output
                .response
                .rect(IdSalt::new("ant-prefix"))
                .map_or(inner.left(), |rect| rect.right() + 4.0);
            let end = output
                .response
                .rect(IdSalt::new("ant-suffix"))
                .map_or(inner.right(), |rect| rect.left() - 4.0);
            let hint_rect = Rect::from_min_max(
                pos2(start, inner.top()),
                pos2(end.max(start), inner.bottom()),
            );
            let alignment = if self.rows.is_some() {
                Align2::LEFT_TOP
            } else {
                Align2::LEFT_CENTER
            };
            let point = if self.rows.is_some() {
                hint_rect.left_top()
            } else {
                hint_rect.left_center()
            };
            painter.with_clip_rect(hint_rect).text(
                point,
                alignment,
                &self.placeholder,
                font.clone(),
                theme.muted,
            );
        } else {
            text_painter.galley_with_override_text_color(
                origin,
                output.galley.clone(),
                display_color,
            );
        }
        if let Some(icon) = self.prefix_icon
            && let Some(area) = output.response.rect(IdSalt::new("ant-prefix"))
        {
            icon.paint(
                ui,
                Rect::from_center_size(area.center(), affix_size),
                IconColors {
                    primary: theme.muted,
                    secondary: theme.surface,
                },
            );
        }
        for (affix, name) in [(&self.prefix, "ant-prefix"), (&self.suffix, "ant-suffix")] {
            if !affix.is_empty()
                && let Some(rect) = output.response.rect(IdSalt::new(name))
            {
                painter.with_clip_rect(rect.intersect(edit_rect)).text(
                    rect.left_center(),
                    Align2::LEFT_CENTER,
                    affix,
                    font.clone(),
                    display_color,
                );
            }
        }
        if active_editor
            && !self.read_only
            && let Some(range) = output.cursor_range
        {
            let caret = output
                .galley
                .pos_from_cursor(range.primary)
                .translate(origin.to_vec2());
            text_painter.vline(caret.left(), caret.y_range(), Stroke::new(1.0, text_color));
        }
        let mut response = output.response.response;
        if let Some(label) = self.label {
            response = response.labelled_by(label);
        }
        if can_resize && enabled {
            resize_textarea(
                ui,
                resize_id,
                rect,
                base_height,
                minimum_height,
                theme.muted,
            );
        }

        let mut clear_hovered = false;
        let mut clear_focused = false;
        if let Some(label) = clear_label.as_deref()
            && !self.value.is_empty()
        {
            let clear_rect = if self.rows.is_some() {
                let center = pos2(
                    if rtl {
                        rect.left() + f32::from(padding) + 7.0
                    } else {
                        rect.right() - trailing_reserved - f32::from(padding) - 7.0
                    },
                    rect.top() + 14.0,
                );
                Rect::from_center_size(center, vec2(20.0, 20.0)).intersect(rect)
            } else if rtl {
                Rect::from_min_max(
                    pos2(editor_left - clear_width, rect.top()),
                    pos2(editor_left, rect.bottom()),
                )
            } else {
                Rect::from_min_max(
                    pos2(editor_right, rect.top()),
                    pos2(editor_right + clear_width, rect.bottom()),
                )
            };
            let clear = ui
                .interact(
                    clear_rect,
                    id.with("clear"),
                    if self.clear_tab_stop {
                        Sense::click()
                    } else {
                        Sense::CLICK
                    },
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            clear.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
            clear_hovered = clear.hovered();
            clear_focused = clear.has_focus();
            let ink = if clear.is_pointer_button_down_on() {
                theme.text
            } else {
                let alpha = if clear_hovered || clear_focused {
                    115
                } else {
                    64
                };
                if theme.is_dark() {
                    Color32::from_white_alpha(alpha)
                } else {
                    Color32::from_black_alpha(alpha)
                }
            };
            paint_clear(ui, clear_rect.center(), &theme, ink, self.clear_icon);
            if clear_focused && metrics.focus_outline {
                let icon = Rect::from_center_size(clear_rect.center(), vec2(12.0, 12.0));
                ui.painter().rect_stroke(
                    icon.expand(1.0),
                    metrics.radius(Size::Small),
                    Stroke::new(1.0, theme.primary.background_active),
                    StrokeKind::Outside,
                );
            }
            if clear.clicked() {
                self.value.clear();
                response.mark_changed();
                let pass = ui.ctx().cumulative_pass_nr();
                ui.data_mut(|data| data.insert_temp(response.id.with("ant-input-cleared"), pass));
                // The clear button temporarily owns focus on click or keyboard activation.
                // Restore focus once so typing can continue and IME composition stays intact.
                response.request_focus();
                ui.ctx().request_repaint();
            }
        }

        let focused = enabled && (response.has_focus() || clear_focused);
        let hovered = enabled && (response.hovered() || clear_hovered);
        let focus_border = if self.status == InputStatus::Normal {
            tokens.focus_border.unwrap_or(accent.normal)
        } else {
            accent.normal
        };
        let border = if focused {
            focus_border
        } else if hovered && self.status == InputStatus::Normal {
            tokens.hover_border.unwrap_or(accent.hover)
        } else if hovered {
            accent.border_hover
        } else if self.status == InputStatus::Normal {
            theme.border
        } else {
            accent.normal
        };
        let mut radius = self.corner_radius.unwrap_or_else(|| metrics.radius(size));
        if self.joined_right {
            radius.ne = 0;
            radius.se = 0;
        }
        if let Some(compact) = compact {
            radius = compact.round(radius);
        }
        let outline_width = tokens
            .focus_outline_width
            .filter(|width| width.is_finite())
            .unwrap_or(2.0)
            .max(0.0);
        if focused
            && metrics.focus_outline
            && outline_width > 0.0
            && variant == InputVariant::Outlined
        {
            painter.set(
                focus_shape,
                Shape::rect_filled(
                    rect.expand(outline_width),
                    radius + outline_width as u8,
                    accent.outline,
                ),
            );
        }
        let (fill, stroke) = match variant {
            InputVariant::Outlined => {
                let fill = if enabled {
                    theme.surface
                } else {
                    theme.disabled_fill
                };
                (fill, border)
            }
            InputVariant::Filled if !enabled => (theme.disabled_fill, theme.border),
            InputVariant::Filled if focused => (theme.surface, focus_border),
            InputVariant::Filled => {
                let fill = match (self.status, hovered) {
                    (InputStatus::Normal, false) => theme.disabled_fill,
                    (InputStatus::Normal, true) => theme.hover_fill,
                    (_, false) => accent.background,
                    (_, true) => accent.background_hover,
                };
                (fill, Color32::TRANSPARENT)
            }
            InputVariant::Borderless | InputVariant::Underlined => {
                (Color32::TRANSPARENT, Color32::TRANSPARENT)
            }
        };
        painter.set(
            frame_shape,
            Shape::Rect(egui::epaint::RectShape::new(
                rect,
                radius,
                fill,
                Stroke::new(1.0, stroke),
                StrokeKind::Inside,
            )),
        );
        if variant == InputVariant::Underlined {
            painter.hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                Stroke::new(1.0, border),
            );
        }
        if focused && metrics.focus_outline && variant == InputVariant::Borderless {
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(2.0, accent.normal),
                StrokeKind::Inside,
            );
        }
        if self.show_count {
            let inset = f32::from(padding);
            let (point, alignment) = if count_below {
                (rect.right_bottom(), Align2::RIGHT_TOP)
            } else {
                (
                    pos2(editor_right - inset, rect.center().y),
                    Align2::RIGHT_CENTER,
                )
            };
            painter.with_clip_rect(bounds).text(
                point,
                alignment,
                input_count(
                    self.value,
                    self.count_max.or(self.max_length),
                    self.count_strategy,
                    self.count_formatter,
                ),
                font,
                if enabled
                    && self
                        .count_max
                        .is_some_and(|max| count_value(self.value, self.count_strategy) > max)
                {
                    theme.error.normal
                } else if enabled {
                    self.count_color.unwrap_or_else(|| theme.secondary_text())
                } else {
                    theme.muted
                },
            );
        }
        response.rect = rect;
        if (self.auto_size.is_some() || self.show_count) && response.changed() {
            // The layout uses the value at frame start, so an edit becomes measurable next pass.
            ui.ctx().request_repaint();
        }
        response
    }
}

/// Read the current IME state before TextEdit consumes input. Example: preedit "ni" is active until commit.
fn input_composing(ui: &Ui, id: Id) -> bool {
    let composition_id = id.with("ant-input-composition");
    let submission_id = id.with("ant-input-composition-submit");
    let focused = ui.memory(|memory| memory.has_focus(id));
    let previous = focused
        && ui
            .data(|data| data.get_temp::<bool>(composition_id))
            .unwrap_or(false);
    let current = if focused {
        ui.input(|input| {
            input
                .events
                .iter()
                .fold(previous, |active, event| match event {
                    Event::Ime(ImeEvent::Preedit { text, .. }) => !text.is_empty(),
                    Event::Ime(ImeEvent::Commit(_)) => false,
                    _ => active,
                })
        })
    } else {
        false
    };
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|data| {
        data.insert_temp(composition_id, current);
        if current || previous {
            data.insert_temp(submission_id, pass);
        }
    });
    current
}

/// Count text in the configured unit. Example: counting words in "one two" returns 2.
fn count_value(text: &str, strategy: Option<&dyn Fn(&str) -> usize>) -> usize {
    strategy.map_or_else(|| text.chars().count(), |strategy| strategy(text))
}

/// Format the count beside the editor. Example: two characters against a limit of five display `2 / 5`.
fn input_count(
    text: &str,
    limit: Option<usize>,
    strategy: Option<&dyn Fn(&str) -> usize>,
    formatter: Option<&dyn Fn(&str, usize, Option<usize>) -> String>,
) -> String {
    let count = count_value(text, strategy);
    formatter.map_or_else(
        || limit.map_or_else(|| count.to_string(), |limit| format!("{count} / {limit}")),
        |format| format(text, count, limit),
    )
}

/// Paint the selected area of each laid-out row. Example: selecting across a newline fills both lines.
fn paint_selection(
    painter: &egui::Painter,
    galley: &egui::Galley,
    origin: Pos2,
    range: CCursorRange,
    color: Color32,
) {
    let [start, end] = range
        .sorted_cursors()
        .map(|cursor| galley.layout_from_cursor(cursor));
    for index in start.row..=end.row {
        let Some(row) = galley.rows.get(index) else {
            break;
        };
        let left = if index == start.row {
            row.x_offset(start.column)
        } else {
            0.0
        };
        let right = if index == end.row {
            row.x_offset(end.column)
        } else {
            // Include part of the blank area when a hard line break is selected.
            row.size.x
                + if row.ends_with_newline {
                    row.size.y * 0.5
                } else {
                    0.0
                }
        };
        let top_left = origin + row.pos.to_vec2();
        painter.rect_filled(
            Rect::from_min_max(
                top_left + vec2(left, 0.0),
                top_left + vec2(right, row.size.y),
            ),
            0,
            color,
        );
    }
}

/// Draw a 12-point clear glyph. Example: an uncustomized field displays CloseCircleFilled.
fn paint_clear(ui: &Ui, center: Pos2, theme: &Theme, color: Color32, icon: Option<OfficialIcon>) {
    if let Some(icon) = icon.or_else(|| OfficialIcon::find("close-circle", IconStyle::Filled)) {
        icon.paint(
            ui,
            Rect::from_center_size(center, vec2(12.0, 12.0)),
            IconColors {
                primary: color,
                secondary: theme.surface,
            },
        );
    }
}

/// Paint and operate the vertical grip. Example: moving the bottom edge down 20 points grows a 50-point field to 70.
fn resize_textarea(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    base_height: f32,
    minimum_height: f32,
    ink: Color32,
) {
    let end = rect.right_bottom() - vec2(2.0, 2.0);
    let hit = Rect::from_min_max(end - vec2(13.0, 13.0), rect.right_bottom());
    let grip = ui
        .interact(hit, id, Sense::DRAG)
        .on_hover_and_drag_cursor(CursorIcon::ResizeVertical);
    let delta = grip.drag_delta().y;
    if delta != 0.0 {
        // Stay at the minimum while dragging upward. Store the offset from the configured
        // height so a provider size change still updates the original row dimensions.
        let height = (rect.height() + delta).max(minimum_height);
        ui.data_mut(|data| data.insert_temp(id, height - base_height));
        ui.ctx().request_repaint();
    }
    for length in [7.0, 4.0] {
        ui.painter().line_segment(
            [end - vec2(length, 0.0), end - vec2(0.0, length)],
            Stroke::new(1.0, ink),
        );
    }
}
