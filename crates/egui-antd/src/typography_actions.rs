use std::{sync::Arc, time::Duration};

use egui::{
    Color32, CursorIcon, Event, EventFilter, Galley, Id, ImeEvent, Key, Modifiers, Rect, Response,
    Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2,
    text::{CCursor, LayoutJob, TextFormat},
    vec2,
};

use crate::{
    IconColors, IconStyle, Input, OfficialIcon, TextKind, Theme, display::typography_format,
    tooltip,
};

/// Copy settings for interactive Typography.
#[derive(Clone, Copy)]
pub struct TypographyCopy<'a> {
    /// Override the clipboard text while retaining the visible content.
    pub text: Option<&'a str>,
    /// Show the normal and success tooltips.
    pub tooltips: bool,
}

impl Default for TypographyCopy<'_> {
    /// Copy the full text and show feedback. Example: copied text shows a green check.
    fn default() -> Self {
        Self {
            text: None,
            tooltips: true,
        }
    }
}

/// Which action starts editing the text.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum TypographyEditTrigger {
    /// Start when the pencil is selected.
    #[default]
    Icon,
    /// Start when the text itself is selected.
    Text,
    /// Accept either trigger.
    Both,
}

/// Editing settings for interactive Typography.
#[derive(Clone, Copy)]
pub struct TypographyEdit {
    /// Choose the pencil, text, or both as a trigger.
    pub trigger: TypographyEditTrigger,
    /// Limit the number of editable Unicode characters.
    pub max_length: Option<usize>,
    /// Show the pencil tooltip.
    pub tooltip: bool,
    /// Show the Enter affordance inside the editor.
    pub enter_icon: bool,
}

impl Default for TypographyEdit {
    /// Enable pencil editing. Example: click the pencil, type, and press Enter.
    fn default() -> Self {
        Self {
            trigger: TypographyEditTrigger::Icon,
            max_length: None,
            tooltip: true,
            enter_icon: true,
        }
    }
}

/// Whether truncated text can be revealed and collapsed.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum TypographyExpand {
    /// Clip overflowing text without a control.
    #[default]
    None,
    /// Let the user reveal the whole passage.
    Expandable,
    /// Let the user reveal and collapse the passage.
    Collapsible,
}

/// Truncation settings for interactive Typography.
#[derive(Clone, Copy)]
pub struct TypographyEllipsis<'a> {
    /// Limit the number of visible rows.
    pub rows: usize,
    /// Choose whether content can expand and collapse.
    pub expandable: TypographyExpand,
    /// Preserve a suffix when clipping text from the middle.
    pub suffix: &'a str,
    /// Show the full content on hover when truncated.
    pub tooltip: bool,
    /// Label of the expansion action.
    pub expand_label: &'a str,
    /// Label of the collapse action.
    pub collapse_label: &'a str,
    /// Initial expansion state when no controlled state is provided.
    pub default_expanded: bool,
    /// Caller-owned expansion state.
    pub expanded: Option<bool>,
}

impl Default for TypographyEllipsis<'_> {
    /// Limit the text to one line. Example: a long paragraph becomes its prefix plus an ellipsis.
    fn default() -> Self {
        Self {
            rows: 1,
            expandable: TypographyExpand::None,
            suffix: "",
            tooltip: false,
            expand_label: "Expand",
            collapse_label: "Collapse",
            default_expanded: false,
            expanded: None,
        }
    }
}

/// Optional copy, edit and truncation behavior for one text block.
#[derive(Clone, Copy, Default)]
pub struct TypographyOptions<'a> {
    /// Restrict wrapping to this width in points.
    pub width: Option<f32>,
    /// Enable clipboard feedback.
    pub copyable: Option<TypographyCopy<'a>>,
    /// Enable in-place editing.
    pub editable: Option<TypographyEdit>,
    /// Truncate overflowing lines.
    pub ellipsis: Option<TypographyEllipsis<'a>>,
    /// Position inline copy, edit and expansion actions before or after the content.
    pub action_placement: TypographyActionPlacement,
}

/// Position for the action controls in an Ant Design Typography block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TypographyActionPlacement {
    /// Append the actions to the last visible line.
    #[default]
    End,
    /// Place actions at the start of the first visible line.
    Start,
}

/// Interaction and visible state of one Typography block.
pub struct TypographyResponse {
    /// Response of the rendered text or its active editor.
    pub response: Response,
    /// True when this pass copied text.
    pub copied: bool,
    /// True when this pass started editing.
    pub edit_started: bool,
    /// True when this pass saved an edit.
    pub edit_saved: bool,
    /// True when this pass discarded the edit.
    pub edit_cancelled: bool,
    /// Current expanded state after any local toggle.
    pub expanded: bool,
    /// New requested expanded value when the action activates.
    pub expanded_changed: Option<bool>,
    /// Whether this pass displayed an ellipsis.
    pub truncated: bool,
}

/// Draft and feedback preserved while a Typography block is on screen.
#[derive(Clone, Default)]
struct TypographyState {
    /// Timestamp at which the confirmation returns to Copy.
    copied_until: Option<f64>,
    /// The current editable text when editing is active.
    draft: Option<EditDraft>,
    /// Last locally chosen expansion value.
    expanded: Option<bool>,
    /// Action to focus when leaving the editor.
    restore_focus: bool,
}

/// Text currently being edited.
#[derive(Clone)]
struct EditDraft {
    /// Text editor buffer.
    text: String,
    /// Whether an input method is composing a candidate.
    composing: bool,
}

/// Name, value and shape of one inline action.
struct Action<'a> {
    /// Stable identifier suffix and accessible name.
    name: &'a str,
    /// Text when the action is a link.
    label: Option<&'a str>,
    /// Official icon and its current color when the action is an icon.
    icon: Option<(&'static str, Color32)>,
}

/// Text and controls laid out together so an action stays alongside the last visible row.
struct Lines {
    /// Painted text, linked labels and invisible icon spacing.
    galley: Arc<Galley>,
    /// Bounds of each inline action in layout coordinates.
    actions: Vec<Rect>,
}

/// Draw actionable text. Example: `typography_actions(ui, id, TextKind::Body, &mut notes, options)`.
pub fn typography_actions(
    ui: &mut Ui,
    id: Id,
    kind: TextKind,
    text: &mut String,
    options: TypographyOptions<'_>,
) -> TypographyResponse {
    let theme = Theme::current(ui);
    let format = typography_format(ui, kind);
    let width = options
        .width
        .filter(|value| value.is_finite())
        .unwrap_or_else(|| ui.available_width())
        .min(ui.available_width())
        .max(1.0);
    let mut state = ui
        .data_mut(|data| data.remove_temp::<TypographyState>(id))
        .unwrap_or_default();
    let expanded = options.ellipsis.is_some_and(|ellipsis| {
        ellipsis
            .expanded
            .or(state.expanded)
            .unwrap_or(ellipsis.default_expanded)
    });
    if let Some(editable) = options.editable
        && state.draft.is_some()
    {
        let result = edit_typography(ui, id, text, &mut state, editable, &format, width, expanded);
        ui.data_mut(|data| data.insert_temp(id, state));
        return result;
    }
    state.draft = None;
    let now = ui.input(|input| input.time);
    let confirmed = state.copied_until.is_some_and(|deadline| now < deadline);
    let editing_by_text = options
        .editable
        .is_some_and(|edit| edit.trigger != TypographyEditTrigger::Icon);
    let editing_by_icon = options
        .editable
        .is_some_and(|edit| edit.trigger != TypographyEditTrigger::Text);
    let mut actions = Vec::with_capacity(3);
    if editing_by_icon {
        actions.push(Action {
            name: "Edit",
            label: None,
            icon: Some(("edit", theme.primary.normal)),
        });
    }
    if options.copyable.is_some() {
        actions.push(Action {
            name: if confirmed { "Copied" } else { "Copy" },
            label: None,
            icon: Some(if confirmed {
                ("check", theme.success.normal)
            } else {
                ("copy", theme.primary.normal)
            }),
        });
    }
    let ellipsis = options.ellipsis.unwrap_or_default();
    let placement = options.action_placement;
    let full = typography_lines(
        ui,
        text,
        ellipsis.suffix,
        &actions,
        &format,
        width,
        placement,
    );
    let clipped = options.ellipsis.is_some() && full.galley.rows.len() > ellipsis.rows.max(1);
    let truncated = clipped && !expanded;
    let reveal = clipped
        && match ellipsis.expandable {
            TypographyExpand::None => false,
            TypographyExpand::Expandable => !expanded,
            TypographyExpand::Collapsible => true,
        };
    if reveal {
        actions.insert(
            0,
            Action {
                name: if expanded { "Collapse" } else { "Expand" },
                label: Some(if expanded {
                    ellipsis.collapse_label
                } else {
                    ellipsis.expand_label
                }),
                icon: None,
            },
        );
    }
    let lines = if truncated {
        truncate_lines(ui, text, ellipsis, &actions, &format, width, placement)
    } else if reveal {
        typography_lines(
            ui,
            text,
            ellipsis.suffix,
            &actions,
            &format,
            width,
            placement,
        )
    } else {
        full
    };

    let (_, area) = ui.allocate_space(lines.galley.size());
    let mut response = ui.interact(
        area,
        id.with("text"),
        if editing_by_text {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| {
        WidgetInfo::labeled(
            if editing_by_text {
                Role::Button
            } else {
                Role::Label
            },
            ui.is_enabled(),
            text.as_str(),
        )
    });
    ui.painter().galley(area.min, lines.galley, theme.text);
    if truncated && ellipsis.tooltip {
        response = tooltip(response, &format!("{text}{}", ellipsis.suffix));
    }
    let mut start_edit = editing_by_text && response.clicked();
    if start_edit {
        state.restore_focus = true;
    }
    if state.restore_focus && !editing_by_icon && editing_by_text {
        response.request_focus();
        state.restore_focus = false;
    }
    let mut copied = false;
    let mut expanded_changed = None;
    for (action, rect) in actions.into_iter().zip(lines.actions) {
        let rect = rect.translate(area.min.to_vec2());
        // Keep Copy's id after its localized label switches to "Copied".
        let action_id = id.with(if action.name == "Copied" {
            "Copy"
        } else {
            action.name
        });
        let button = paint_action(ui, action_id, rect, &action, theme);
        match action.name {
            "Edit" => {
                if state.restore_focus {
                    button.request_focus();
                    state.restore_focus = false;
                }
                start_edit |= button.clicked();
                if options.editable.is_some_and(|edit| edit.tooltip) {
                    tooltip(button, "Edit");
                }
            }
            "Copy" | "Copied" => {
                if let Some(copy) = options.copyable {
                    if button.clicked() {
                        ui.ctx().copy_text(copy.text.unwrap_or(text).to_owned());
                        state.copied_until = Some(now + 3.0);
                        ui.ctx().request_repaint();
                        ui.ctx().request_repaint_after(Duration::from_secs(3));
                        copied = true;
                    }
                    if copy.tooltips {
                        tooltip(button, action.name);
                    }
                }
            }
            "Expand" | "Collapse" if button.clicked() => {
                if ellipsis.expanded.is_none() {
                    state.expanded = Some(!expanded);
                }
                expanded_changed = Some(!expanded);
                ui.ctx().request_repaint();
            }
            _ => {}
        }
    }
    if start_edit {
        state.draft = Some(EditDraft {
            text: text.clone(),
            composing: false,
        });
        ui.memory_mut(|memory| memory.request_focus(id.with("editor")));
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(id, state));
    TypographyResponse {
        response,
        copied,
        edit_started: start_edit,
        edit_saved: false,
        edit_cancelled: false,
        expanded: if ellipsis.expanded.is_some() {
            expanded
        } else {
            expanded_changed.unwrap_or(expanded)
        },
        expanded_changed,
        truncated,
    }
}

/// Show or finish the active edit. Example: press Escape to discard the draft.
fn edit_typography(
    ui: &mut Ui,
    id: Id,
    text: &mut String,
    state: &mut TypographyState,
    editable: TypographyEdit,
    format: &TextFormat,
    width: f32,
    expanded: bool,
) -> TypographyResponse {
    let draft = state.draft.as_mut().expect("active Typography draft");
    let editor = id.with("editor");
    let focused = ui.memory(|memory| memory.has_focus(editor));
    let mut composing = draft.composing;
    let (save, cancel) = if focused {
        ui.input_mut(|input| {
            let mut ime_event = false;
            for event in &input.events {
                match event {
                    Event::Ime(ImeEvent::Preedit { text, .. }) => {
                        composing = !text.is_empty();
                        ime_event = true;
                    }
                    Event::Ime(ImeEvent::Commit(_)) => {
                        composing = false;
                        ime_event = true;
                    }
                    _ => {}
                }
            }
            let mut save = false;
            let mut cancel = false;
            input.events.retain_mut(|event| {
                match event {
                    Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        save |= modifiers.matches_exact(Modifiers::NONE);
                        // The browser strips hard line breaks. Consume modified
                        // Enter as well so a multiline engine cannot insert one.
                        return false;
                    }
                    Event::Key {
                        key: Key::Escape,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.matches_exact(Modifiers::NONE) => {
                        cancel = true;
                        return false;
                    }
                    Event::Paste(text) | Event::Text(text) | Event::Ime(ImeEvent::Commit(text)) => {
                        text.retain(|ch| !matches!(ch, '\r' | '\n'));
                    }
                    _ => {}
                }
                true
            });
            let finish = !ime_event && !composing;
            (save && finish, cancel && finish)
        })
    } else {
        (false, false)
    };
    draft.composing = composing;
    let font_size = format.font_id.size;
    let trailing = if editable.enter_icon { 26.0 } else { 0.0 };
    let width = width.max(40.0 + trailing);
    let row_height = font_size + 8.0;
    let mut job = LayoutJob::default();
    job.wrap.max_width = (width - trailing - 24.0).max(1.0);
    job.append(&draft.text, 0.0, format.clone());
    let max_rows = ((ui.ctx().content_rect().height() - 10.0) / row_height).max(1.0) as usize;
    let rows = ui.painter().layout_job(job).rows.len().clamp(1, max_rows);
    let height = rows as f32 * row_height + 10.0;
    let mut edit = Input::new(&mut draft.text)
        .editor_id(editor)
        .width(width)
        .multiline(rows)
        .compact_text(font_size, 12)
        .event_filter(EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
            ..Default::default()
        });
    if let Some(limit) = editable.max_length {
        edit = edit.max_length(limit);
    }
    if editable.enter_icon {
        edit = edit.trailing_reserved(trailing);
    }
    let (_, slot) = ui.allocate_space(vec2(width, height - 5.0));
    // Offset the outline by its padding so the edited glyphs stay in place.
    // Reserve the visible trailing height to keep the next paragraph clear.
    let bounds = Rect::from_min_size(slot.min - vec2(12.0, 5.0), vec2(width, height));
    let label = format!("Edit {text}");
    let mut response = ui.place(bounds, edit).accessible_name(label);
    if editable.enter_icon
        && let Some(icon) = OfficialIcon::find("enter", IconStyle::Outlined)
    {
        let parent = response.rect;
        let icon_rect = Rect::from_center_size(
            pos2(parent.right() - 16.0, parent.bottom() - 15.0),
            vec2(14.0, 14.0),
        );
        let theme = Theme::current(ui);
        icon.paint(
            ui,
            icon_rect,
            IconColors {
                primary: theme.secondary_text(),
                secondary: Color32::TRANSPARENT,
            },
        );
    }
    let commit = (save || response.lost_focus()) && !cancel;
    if response.changed() {
        // The current pass was measured before processing input. Lay it out
        // again immediately so a paste or a deletion resizes the editor.
        ui.ctx().request_repaint();
    }
    if commit {
        let value = draft.text.replace(['\r', '\n'], "");
        let value = value.trim();
        if value != text {
            text.clear();
            text.push_str(value);
            response.mark_changed();
        }
    }
    if commit || cancel {
        state.draft = None;
        state.restore_focus = save || cancel;
        response.surrender_focus();
        ui.ctx().request_repaint();
    }
    TypographyResponse {
        response,
        copied: false,
        edit_started: false,
        edit_saved: commit,
        edit_cancelled: cancel,
        expanded,
        expanded_changed: None,
        truncated: false,
    }
}

/// Fit a text prefix and its final actions into the requested number of rows.
fn truncate_lines(
    ui: &Ui,
    text: &str,
    ellipsis: TypographyEllipsis<'_>,
    actions: &[Action<'_>],
    format: &TextFormat,
    width: f32,
    placement: TypographyActionPlacement,
) -> Lines {
    let mut ends: Vec<_> = text.char_indices().map(|(index, _)| index).collect();
    ends.push(text.len());
    let mut low = 0;
    let mut high = ends.len() - 1;
    let rows = ellipsis.rows.max(1);
    let suffix = format!("...{}", ellipsis.suffix);
    while low < high {
        let middle = (low + high).div_ceil(2);
        let line = typography_lines(
            ui,
            text[..ends[middle]].trim_end(),
            &suffix,
            actions,
            format,
            width,
            placement,
        );
        if line.galley.rows.len() <= rows {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    typography_lines(
        ui,
        text[..ends[low]].trim_end(),
        &suffix,
        actions,
        format,
        width,
        placement,
    )
}

/// Lay text, suffix and inline actions in one galley. Example: `Hello... Expand` shares a baseline.
fn typography_lines(
    ui: &Ui,
    text: &str,
    suffix: &str,
    actions: &[Action<'_>],
    format: &TextFormat,
    width: f32,
    placement: TypographyActionPlacement,
) -> Lines {
    let theme = Theme::current(ui);
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let at_start = placement == TypographyActionPlacement::Start;
    if !at_start {
        job.append(text, 0.0, format.clone());
        job.append(suffix, 0.0, format.clone());
    }
    let mut locations = Vec::with_capacity(actions.len());
    let mut offset = if at_start {
        0
    } else {
        text.chars().count() + suffix.chars().count()
    };
    for action in actions {
        let mut control = format.clone();
        control.background = Color32::TRANSPARENT;
        control.color = theme.primary.normal;
        let chars = if let Some(label) = action.label {
            // Reserve one separator, placing it toward the content at either edge.
            let label = label.replace(' ', "\u{a0}");
            if at_start {
                job.append(&label, 0.0, control.clone());
                job.append(" ", 0.0, control);
            } else {
                job.append(" ", 0.0, control.clone());
                job.append(&label, 0.0, control);
            }
            label.chars().count() + 1
        } else {
            // Transparent space reserves the icon width in the text layout.
            control.color = Color32::TRANSPARENT;
            job.append(
                if at_start {
                    "\u{2007}\u{2007} "
                } else {
                    " \u{2007}\u{2007}"
                },
                0.0,
                control,
            );
            3
        };
        locations.push(offset..offset + chars);
        offset += chars;
    }
    if at_start {
        job.append(text, 0.0, format.clone());
        job.append(suffix, 0.0, format.clone());
    }
    let galley = ui.painter().layout_job(job);
    let mut bounds = Vec::with_capacity(locations.len());
    for range in locations {
        let mut cursor = CCursor::new(range.start + usize::from(!at_start));
        cursor.prefer_next_row = true;
        let start = galley.pos_from_cursor(cursor);
        let end = galley.pos_from_cursor(CCursor::new(range.end - usize::from(at_start)));
        let left = if start.top() < end.top() {
            0.0
        } else {
            start.left()
        };
        bounds.push(Rect::from_min_max(
            pos2(left.min(end.left()), end.top()),
            pos2(end.left().max(left + 10.0), end.bottom()),
        ));
    }
    Lines {
        galley,
        actions: bounds,
    }
}

/// Draw the inline control and expose its keyboard/accessibility target. Example: Copy uses a blue 14-point icon.
fn paint_action(ui: &Ui, id: Id, rect: Rect, action: &Action<'_>, theme: Theme) -> Response {
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| {
        WidgetInfo::labeled(
            if action.label.is_some() {
                Role::Link
            } else {
                Role::Button
            },
            ui.is_enabled(),
            action.name,
        )
    });
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(1.0),
            4,
            Stroke::new(2.0, theme.primary.border_hover),
            StrokeKind::Inside,
        );
    }
    if let Some((name, color)) = action.icon
        && let Some(icon) = OfficialIcon::find(name, IconStyle::Outlined)
    {
        let color = if color == theme.primary.normal && response.hovered() {
            theme.primary.hover
        } else {
            color
        };
        let bounds = Rect::from_center_size(rect.center(), vec2(14.0, 14.0));
        icon.paint(
            ui,
            bounds,
            IconColors {
                primary: color,
                secondary: Color32::TRANSPARENT,
            },
        );
    }
    response
}
