use egui::{
    Align2, Color32, CursorIcon, Id, Key, Rect, Response, Role, Sense, TextEdit, Ui, WidgetInfo,
    pos2, vec2,
};

use crate::{
    Button, ButtonVariant, ComponentDefaults, ComponentTokens, FormFeedback, IconColors, IconStyle,
    Input, InputStatus, InputVariant, OfficialIcon, Size, SpaceCompactOptions, Theme, ThemeMetrics,
    layout::CompactItem, space_compact,
};

/// Reason for a search submission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchAction {
    /// Enter or the search button submitted the text.
    Submit,
    /// The clear control removed the text.
    Clear,
}

/// Configure the Search field and its callbacks.
pub struct SearchOptions<'a> {
    /// Visible search button caption. None shows an icon-only button.
    pub submit: Option<&'a str>,
    /// Accessible name for the icon-only search button.
    pub submit_label: &'a str,
    /// Override the official search glyph.
    pub search_icon: Option<OfficialIcon>,
    /// Render a joined control after the search button.
    pub addon_after: Option<&'a mut dyn FnMut(&mut Ui)>,
    /// Disable text editing and submission.
    pub disabled: bool,
    /// Show progress and block Enter and the search button.
    pub loading: bool,
    /// Show a clear button with a localized name.
    pub clear_label: Option<&'a str>,
    /// Include the clear button in Tab navigation.
    pub clear_tab_stop: bool,
    /// Placeholder in the query field.
    pub placeholder: &'a str,
    /// Width of the input, without the adjacent button.
    pub width: f32,
    /// Explicit widget size.
    pub size: Option<Size>,
    /// Explicit input variant.
    pub variant: Option<InputVariant>,
    /// Receive the current query and the cause of the search.
    pub on_search: Option<&'a dyn Fn(&str, SearchAction)>,
    /// Receive Enter submissions before the search callback.
    pub on_press_enter: Option<&'a dyn Fn(&str)>,
}

impl Default for SearchOptions<'_> {
    /// Use a standard outlined search field. Example: the button displays a magnifier.
    fn default() -> Self {
        Self {
            submit: None,
            submit_label: "Search",
            search_icon: None,
            addon_after: None,
            disabled: false,
            loading: false,
            clear_label: None,
            clear_tab_stop: true,
            placeholder: "",
            width: 204.0,
            size: None,
            variant: None,
            on_search: None,
            on_press_enter: None,
        }
    }
}

/// Render a search field with an adjacent submit button. Example: Enter or Search returns `Submit`.
pub fn input_search(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    submit: &str,
    loading: bool,
) -> Option<SearchAction> {
    input_search_with(
        ui,
        label,
        value,
        SearchOptions {
            submit: Some(submit),
            clear_label: Some("Clear search"),
            loading,
            ..Default::default()
        },
    )
}

/// Render Search and call its handlers. Example: an empty query reaches the callback with `Clear`.
pub fn input_search_with(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    mut options: SearchOptions<'_>,
) -> Option<SearchAction> {
    let defaults = ComponentDefaults::current(ui);
    let compact = CompactItem::current(ui);
    let size = options
        .size
        .or(compact.and_then(|item| item.size))
        .or(defaults.size)
        .unwrap_or_default();
    let variant = options
        .variant
        .or(defaults.input_variant)
        .unwrap_or_default();
    let enabled = ui.is_enabled() && !options.disabled;
    let mut field = Input::new(value)
        .enabled(enabled)
        .width(options.width)
        .placeholder(options.placeholder)
        .size(size)
        .variant(variant)
        .keep_focus_on_enter(true)
        .joined_right();
    if let Some(clear) = options.clear_label {
        field = field
            .allow_clear(clear)
            .clear_tab_stop(options.clear_tab_stop);
    }
    let button = if let Some(caption) = options.submit {
        Button::primary(caption)
    } else {
        let icon = options
            .search_icon
            .or_else(|| OfficialIcon::find("search", IconStyle::Outlined));
        icon.map_or_else(
            || Button::new(options.submit_label),
            |icon| Button::icon_only(options.submit_label, icon),
        )
    };
    let button = if variant == InputVariant::Outlined {
        button
    } else {
        button.variant(ButtonVariant::Text)
    };
    let button = button
        .size(size)
        .enabled(enabled)
        .loading(options.loading)
        .filled_search(variant == InputVariant::Filled)
        .joined_left();
    let (response, submit) = if let Some(addon) = options.addon_after.take() {
        let height_id = ui.auto_id_with("search addon height");
        let previous_height = ui
            .data(|data| data.get_temp::<f32>(height_id))
            .unwrap_or_default();
        let mut field = Some(field.joined_min_height(previous_height));
        let mut button = Some(button);
        let mut response = None;
        let mut submit = None;
        let mut addon_height = 0.0;
        // The shared Compact layout joins the search button to the add-on as well
        // as the input. Keep the add-on independent of Search's edit/loading state.
        ui.horizontal(|ui| {
            space_compact(
                ui,
                3,
                SpaceCompactOptions::default(),
                |index, ui| match index {
                    0 => {
                        response = field
                            .take()
                            .map(|field| ui.add(field).accessible_name(label))
                    }
                    1 => submit = button.take().map(|button| ui.add(button)),
                    _ => {
                        addon(ui);
                        addon_height = ui.min_rect().height();
                    }
                },
            );
        });
        if addon_height != previous_height {
            // The add-on is a caller-rendered widget measured after the editor.
            // Resize the editor next frame without rendering that widget twice.
            ui.data_mut(|data| data.insert_temp(height_id, addon_height));
            ui.ctx().request_repaint();
        }
        (
            response.expect("search field"),
            submit.expect("search button"),
        )
    } else if compact.is_some() {
        let mut field = Some(field);
        let mut button = Some(button);
        let mut response = None;
        let mut submit = None;
        // A composite occupies one outer slot. Its two inner members preserve
        // the outer corners and share only their actual adjoining borders.
        space_compact(
            ui,
            2,
            SpaceCompactOptions {
                size: Some(size),
                ..Default::default()
            },
            |index, ui| {
                if index == 0 {
                    response = field
                        .take()
                        .map(|field| ui.add(field).accessible_name(label));
                } else {
                    submit = button.take().map(|button| ui.add(button));
                }
            },
        );
        (
            response.expect("search field"),
            submit.expect("search button"),
        )
    } else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            (ui.add(field).accessible_name(label), ui.add(button))
        })
        .inner
    };
    if variant == InputVariant::Filled {
        // The filled surfaces share their corners, but the button keeps a low-contrast seam.
        let theme = Theme::current(ui);
        ui.painter().vline(
            submit.rect.left() + 0.5,
            submit.rect.y_range(),
            egui::Stroke::new(1.0, theme.border.gamma_multiply(0.35)),
        );
    }
    let focused = response.has_focus() || response.lost_focus();
    let pass = ui.ctx().cumulative_pass_nr();
    let (cleared, composing) = ui.data(|data| {
        let is_current = |name| data.get_temp::<u64>(response.id.with(name)) == Some(pass);
        (
            is_current("ant-input-cleared"),
            is_current("ant-input-composition-submit"),
        )
    });
    let enter =
        response.has_focus() && !composing && ui.input(|input| input.key_pressed(Key::Enter));
    let action = if cleared {
        Some(SearchAction::Clear)
    } else if enabled && !options.loading && (submit.clicked() || enter) {
        if enter && let Some(callback) = options.on_press_enter {
            callback(value);
        }
        if submit.clicked_by(egui::PointerButton::Primary) && focused && !response.has_focus() {
            response.request_focus();
        }
        Some(SearchAction::Submit)
    } else {
        None
    };
    if let Some(action) = action
        && let Some(callback) = options.on_search
    {
        callback(value, action);
    }
    action
}

/// Control Password visibility, customization and events.
pub struct PasswordOptions<'a> {
    /// Show the visibility button.
    pub visibility_toggle: bool,
    /// Toggle on pointer entry. Keyboard activation remains available.
    pub toggle_on_hover: bool,
    /// Names for the hidden and revealed states.
    pub toggle_labels: [&'a str; 2],
    /// Include the visibility button in sequential keyboard navigation.
    pub toggle_tab_stop: bool,
    /// Choose custom icon artwork for each visibility state.
    pub icon_render: Option<&'a dyn Fn(bool) -> Option<OfficialIcon>>,
    /// Notify the caller when the visibility button changes the state.
    pub on_visible_change: Option<&'a dyn Fn(bool)>,
    /// Disable editing and the visibility button.
    pub disabled: bool,
    /// Width of the complete field.
    pub width: f32,
    /// Explicit control size, or the size inherited by Input.
    pub size: Option<Size>,
    /// Explicit input surface, or the variant inherited by Input.
    pub variant: Option<InputVariant>,
    /// Validation state shown using Input's status styling.
    pub status: InputStatus,
    /// Placeholder while the password is empty.
    pub placeholder: &'a str,
    /// Text before the password.
    pub prefix: &'a str,
    /// Official icon in place of the prefix text.
    pub prefix_icon: Option<OfficialIcon>,
    /// Text after the visibility button.
    pub suffix: &'a str,
    /// Optional Form.Item validation indicator next to the visibility button.
    pub feedback: FormFeedback,
}

impl Default for PasswordOptions<'_> {
    /// Show the standard click-to-reveal eye and leave the field enabled.
    fn default() -> Self {
        Self {
            visibility_toggle: true,
            toggle_on_hover: false,
            toggle_labels: ["Show password", "Hide password"],
            toggle_tab_stop: true,
            icon_render: None,
            on_visible_change: None,
            disabled: false,
            width: 220.0,
            size: None,
            variant: None,
            status: InputStatus::Normal,
            placeholder: "",
            prefix: "",
            prefix_icon: None,
            suffix: "",
            feedback: FormFeedback::None,
        }
    }
}

/// Paint a password input with a controlled visibility button. Example: the eye reveals the password on click.
pub fn input_password(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    visible: &mut bool,
) -> Response {
    input_password_with(ui, label, value, visible, PasswordOptions::default())
}

/// Render a password field and report visibility changes. Example: clicking Show calls the handler with true.
pub fn input_password_with(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    visible: &mut bool,
    options: PasswordOptions<'_>,
) -> Response {
    let theme = Theme::current(ui);
    let size = options
        .size
        .or(CompactItem::current(ui).and_then(|item| item.size))
        .or(ComponentDefaults::current(ui).size)
        .unwrap_or_default();
    let font = ThemeMetrics::current(ui).font(size);
    let padding = ComponentTokens::current(ui)
        .input
        .and_then(|tokens| tokens.padding_inline)
        .unwrap_or(if size == Size::Small { 7 } else { 11 })
        .min(127);
    let enabled = ui.is_enabled() && !options.disabled;
    let suffix_color = if !enabled {
        theme.muted
    } else {
        match options.status {
            InputStatus::Normal => theme.text,
            InputStatus::Warning => theme.warning.normal,
            InputStatus::Error => theme.error.normal,
        }
    };
    let suffix = (!options.suffix.is_empty()).then(|| {
        ui.painter()
            .layout_no_wrap(options.suffix.to_owned(), font.clone(), suffix_color)
    });
    let suffix_width = suffix.as_ref().map_or(0.0, |text| text.size().x + 8.0);
    let feedback_width = if options.feedback == FormFeedback::None {
        0.0
    } else {
        font.size + 8.0
    };
    let mut field = Input::new(value)
        .password(!*visible)
        .enabled(enabled)
        .width(options.width)
        .size(size)
        .status(options.status)
        .placeholder(options.placeholder)
        .prefix(options.prefix)
        .trailing_reserved(
            suffix_width
                + feedback_width
                + if options.visibility_toggle {
                    font.size + 4.0
                } else {
                    0.0
                },
        );
    if let Some(variant) = options.variant {
        field = field.variant(variant);
    }
    if let Some(icon) = options.prefix_icon {
        field = field.prefix_icon(icon);
    }
    let mut response = ui.add(field).accessible_name(label);
    if feedback_width > 0.0 {
        crate::data_entry::paint_form_feedback(
            ui,
            response.rect,
            options.feedback,
            size,
            font.size,
        );
    }
    let right = response.rect.right() - f32::from(padding) - feedback_width;
    if let Some(suffix) = suffix {
        let position = Align2::RIGHT_CENTER
            .anchor_size(pos2(right, response.rect.center().y), suffix.size())
            .min;
        ui.painter()
            .with_clip_rect(response.rect)
            .galley(position, suffix, suffix_color);
    }
    if !options.visibility_toggle {
        return response;
    }
    let center = pos2(
        right - suffix_width - font.size * 0.5,
        response.rect.center().y,
    );
    let hit = Rect::from_center_size(center, vec2(font.size + 8.0, response.rect.height()))
        .intersect(response.rect);
    let button = ui.interact(
        hit,
        response.id.with("password-visible"),
        if !enabled {
            Sense::hover()
        } else if options.toggle_tab_stop {
            Sense::click()
        } else {
            Sense::CLICK
        },
    );
    let button = if enabled {
        button.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        button
    };
    button.widget_info(|| {
        WidgetInfo::selected(
            Role::Button,
            enabled,
            *visible,
            options.toggle_labels[usize::from(*visible)],
        )
    });
    let pointer_click = button.clicked_by(egui::PointerButton::Primary);
    let hover = button.hovered();
    let hover_entry = if options.toggle_on_hover {
        ui.data_mut(|data| {
            let was_hovered = data.get_temp::<bool>(button.id).unwrap_or(false);
            data.insert_temp(button.id, hover);
            hover && !was_hovered
        })
    } else {
        false
    };
    let previous_focus = ui
        .ctx()
        .read_response(response.id)
        .is_some_and(|response| response.has_focus() || response.lost_focus());
    let next = if !enabled {
        *visible
    } else if button.clicked() && (!options.toggle_on_hover || !pointer_click) {
        !*visible
    } else if hover_entry {
        !*visible
    } else {
        *visible
    };
    if next != *visible {
        *visible = next;
        ui.ctx().request_repaint();
        if let Some(callback) = options.on_visible_change {
            callback(next);
        }
        if pointer_click && previous_focus && !response.has_focus() {
            response.request_focus();
        }
        response.mark_changed();
    }
    if let Some(icon) = options.icon_render.map_or_else(
        || {
            OfficialIcon::find(
                if *visible { "eye" } else { "eye-invisible" },
                IconStyle::Outlined,
            )
        },
        |render| render(*visible),
    ) {
        icon.paint(
            ui,
            Rect::from_center_size(center, vec2(font.size, font.size)),
            IconColors {
                primary: if button.hovered() {
                    theme.text
                } else {
                    theme.muted
                },
                secondary: theme.surface,
            },
        );
    }
    response
}

/// Options for a controlled OTP editor.
pub struct OtpOptions<'a> {
    /// Number of visible character cells.
    pub length: usize,
    /// Accessible name of the editor.
    pub label: &'a str,
    /// Optional format function, applied before values are stored.
    pub formatter: Option<&'a dyn Fn(&str) -> String>,
    /// Whether the editor accepts input.
    pub enabled: bool,
}

/// Visual options for an OTP editor.
#[derive(Clone, Copy, Default)]
pub struct OtpAppearance<'a> {
    /// Size of each cell.
    pub size: Size,
    /// Surface treatment shared by the cells.
    pub variant: InputVariant,
    /// Validation accent displayed on the cells.
    pub status: InputStatus,
    /// Optional character substituted for a filled cell.
    pub mask: Option<char>,
    /// Text between adjacent cells.
    pub separator: Option<&'a str>,
    /// Replace the separator after a zero-based cell with styled text.
    pub separator_render: Option<&'a dyn Fn(usize) -> Option<(String, Color32)>>,
    /// Resting outline color of an enabled cell.
    pub border_color: Option<Color32>,
}

/// Render numeric or textual OTP cells with one keyboard editor. Example: pasted "123456" fills six cells.
pub fn input_otp(ui: &mut Ui, id: Id, value: &mut String, options: OtpOptions<'_>) -> Response {
    input_otp_with(ui, id, value, options, OtpAppearance::default())
}

/// Render configured OTP cells. Example: a mask of `'*'` hides each filled cell.
pub fn input_otp_with(
    ui: &mut Ui,
    id: Id,
    value: &mut String,
    options: OtpOptions<'_>,
    appearance: OtpAppearance<'_>,
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let before = value.clone();
    let cells = options.length;
    let height = metrics.height(appearance.size);
    let font = metrics.font(appearance.size);
    let gap = 8.0;
    let separators: Vec<_> = (0..cells.saturating_sub(1))
        .map(|index| {
            let (text, color) = if let Some(render) = appearance.separator_render {
                render(index)?
            } else {
                (appearance.separator?.to_owned(), theme.text)
            };
            Some(ui.painter().layout_no_wrap(text, font.clone(), color))
        })
        .collect();
    let mut positions = Vec::with_capacity(cells);
    let mut width = 0.0;
    for index in 0..cells {
        positions.push(width);
        width += height;
        if index + 1 < cells {
            width += gap
                + separators[index]
                    .as_ref()
                    .map_or(0.0, |text| text.size().x + gap);
        }
    }
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(id));
    // The editor owns IME, paste, and keyboard events. The visible OTP cells below
    // draw each character using Ant Design geometry rather than the editor's text layout.
    child.set_opacity(0.0);
    child.visuals_mut().text_cursor.blink = false;
    let enabled = options.enabled && cells > 0 && ui.is_enabled();
    let output = TextEdit::singleline(value)
        .id(id)
        .interactive(enabled)
        .frame(egui::Frame::NONE)
        .text_color(egui::Color32::TRANSPARENT)
        .password(appearance.mask.is_some())
        .char_limit(cells)
        .desired_width(rect.width())
        .min_size(rect.size())
        .show(&mut child);
    let mut response = output.response.response.accessible_name(options.label);
    if !enabled {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_disabled());
    }
    if response.changed()
        && let Some(formatter) = options.formatter
    {
        *value = formatter(value).chars().take(cells).collect();
    }
    let filled = value.chars().count().min(cells);
    let mut selection = output.cursor_range;
    if enabled
        && response.clicked()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        // TextEdit's hidden characters are contiguous. Map the click to the visible
        // cell so the next key edits that cell instead of moving to the end.
        let x = pointer.x - rect.left();
        let index = positions
            .windows(2)
            .position(|pair| x < (pair[0] + height + pair[1]) * 0.5)
            .unwrap_or(cells.saturating_sub(1))
            .min(filled);
        let range = egui::text::CCursorRange::two(
            egui::text::CCursor::new(index),
            egui::text::CCursor::new((index + 1).min(filled)),
        );
        let mut state = output.state;
        state.cursor.set_char_range(Some(range));
        TextEdit::store_state(ui.ctx(), id, state);
        selection = Some(range);
    }
    let selection = selection.filter(|_| response.has_focus());
    let focus = selection.map(|range| {
        let [first, last] = range.sorted_cursors();
        (if range.is_empty() { last } else { first })
            .index
            .0
            .min(cells.saturating_sub(1))
    });
    let accent = match appearance.status {
        InputStatus::Normal => theme.primary,
        InputStatus::Warning => theme.warning,
        InputStatus::Error => theme.error,
    };
    let radius = metrics.radius(appearance.size);
    // The documented lock mask needs a visible glyph even on hosts with no emoji font.
    // Keep an unavailable custom mask opaque so the underlying value stays concealed.
    let missing_mask = appearance
        .mask
        .filter(|mask| !ui.fonts_mut(|fonts| fonts.has_glyph(&font, *mask)));
    let lock_icon = missing_mask
        .filter(|mask| *mask == '🔒')
        .and_then(|_| OfficialIcon::find("lock", IconStyle::TwoTone));
    let mut text = value.chars();
    for (index, left) in positions.into_iter().enumerate() {
        let left = rect.left() + left;
        let cell = Rect::from_min_size(pos2(left, rect.top()), vec2(height, height));
        let focused = focus == Some(index);
        let hovered = enabled && ui.rect_contains_pointer(cell);
        let border = if focused || appearance.status != InputStatus::Normal {
            accent.normal
        } else if hovered {
            accent.hover
        } else {
            appearance
                .border_color
                .filter(|_| enabled)
                .unwrap_or(theme.border)
        };
        let fill = if !enabled {
            theme.disabled_fill
        } else if appearance.variant == InputVariant::Filled && !focused {
            if hovered {
                theme.hover_fill
            } else {
                theme.disabled_fill
            }
        } else {
            theme.surface
        };
        if focused && metrics.focus_outline && appearance.variant == InputVariant::Outlined {
            ui.painter()
                .rect_filled(cell.expand(2.0), radius + 2, accent.outline);
        }
        match appearance.variant {
            InputVariant::Outlined | InputVariant::Filled => {
                let show_border = appearance.variant != InputVariant::Filled || focused;
                ui.painter().rect(
                    cell,
                    radius,
                    fill,
                    if show_border {
                        egui::Stroke::new(1.0, border)
                    } else {
                        egui::Stroke::NONE
                    },
                    egui::StrokeKind::Inside,
                );
            }
            InputVariant::Underlined => {
                ui.painter().hline(
                    cell.x_range(),
                    cell.bottom() - 0.5,
                    egui::Stroke::new(1.0, border),
                );
            }
            InputVariant::Borderless => {}
        }
        if let Some(ch) = text.next() {
            let glyph = if missing_mask.is_some() {
                '•'
            } else {
                appearance.mask.unwrap_or(ch)
            };
            let color = if enabled { theme.text } else { theme.muted };
            let galley = lock_icon.is_none().then(|| {
                ui.painter()
                    .layout_no_wrap(glyph.to_string(), font.clone(), color)
            });
            if selection.is_some_and(|range| {
                range
                    .as_sorted_char_range()
                    .contains(&egui::text::CCursor::new(index).index)
            }) {
                let size = galley
                    .as_ref()
                    .map_or_else(|| vec2(font.size, font.size), |text| text.size());
                ui.painter().rect_filled(
                    Rect::from_center_size(cell.center(), size),
                    0,
                    accent.background_active,
                );
            }
            if let Some(icon) = lock_icon {
                icon.paint(
                    ui,
                    Rect::from_center_size(cell.center(), vec2(font.size, font.size)),
                    IconColors {
                        primary: Color32::from_rgb(170, 114, 28),
                        secondary: Color32::from_rgb(255, 214, 102),
                    },
                );
            } else if let Some(galley) = galley {
                ui.painter()
                    .galley(cell.center() - galley.size() * 0.5, galley, color);
            }
        }
        if focused
            && selection.is_none_or(|range| range.is_empty())
            && ui.input(|input| input.focused)
        {
            let caret = cell.center()
                + vec2(
                    if filled == cells && index == cells - 1 {
                        font.size * 0.35
                    } else {
                        0.0
                    },
                    0.0,
                );
            ui.painter().vline(
                caret.x,
                egui::Rangef::new(caret.y - font.size * 0.6, caret.y + font.size * 0.6),
                egui::Stroke::new(1.0, theme.text),
            );
        }
        if let Some(Some(separator)) = separators.get(index) {
            ui.painter().galley(
                pos2(
                    cell.right() + gap,
                    cell.center().y - separator.size().y * 0.5,
                ),
                separator.clone(),
                theme.text,
            );
        }
    }
    response.flags.remove(egui::response::Flags::CHANGED);
    if *value != before {
        response.mark_changed();
    }
    response
}
