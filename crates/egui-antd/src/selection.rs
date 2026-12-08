use std::collections::{BTreeSet, HashMap, HashSet};

use egui::{
    Align2, Color32, EventFilter, Frame, Id, Key, Modifiers, Popup, Rect, RectAlign, Response,
    Role, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use crate::stacking::{PopupType, is_descendant, register, scoped_parent};
use crate::{
    ComponentDefaults, ConfigProvider, IconColors, IconStyle, Input, InputStatus, InputVariant,
    OfficialIcon, Size, TextKind, Theme, ThemeMetrics, typography,
};

mod checkable_tree;
mod directory_tree;
mod lazy_branch;
mod select_groups;
mod select_render;
mod tree_item;
pub use checkable_tree::{
    TreeCheckConfig, TreeCheckPresentation, TreeCheckedStrategy, TreeNodeCheckState,
    TreeSelectCheckOptions, tree_checkable, tree_checkable_presented, tree_select_checkable,
    tree_select_checkable_with,
};
pub use directory_tree::{
    DirectoryExpandAction, DirectoryTreeOptions, directory_tree, directory_tree_with,
};
use directory_tree::{DirectorySelection, directory_icon, directory_title, multiselect_modifier};
pub use lazy_branch::{BranchLoadState, BranchLoading};
use lazy_branch::{branch_load_state, loading_branch_icon};
pub use select_groups::{SelectGroup, SelectSortItem};
use select_groups::{SelectRow, SelectRows};
pub use select_render::{
    SelectAffix, SelectLabelPainter, SelectLabelRender, SelectOptionPainter, SelectOptionRender,
    SelectPopupRenderer, SelectStyles,
};
pub use tree_item::{TreeItemOptions, tree_item, tree_item_with_title};

/// Make an Ant Design surface for popups. Example: a Select dropdown uses an 8-point radius.
pub(crate) fn picker_popup_frame(ui: &Ui) -> Frame {
    let theme = Theme::current(ui);
    Frame::new()
        .fill(theme.surface)
        .corner_radius(8)
        .inner_margin(4)
        .shadow(egui::epaint::Shadow {
            offset: [0, 6],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(24),
        })
}

/// Scroll popup rows with an explicitly painted Ant Design thumb.
/// Example: time columns scroll by wheel or by dragging the visible thumb.
pub(crate) fn picker_scroll<R>(
    ui: &mut Ui,
    id: Id,
    height: f32,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    picker_scroll_with(ui, id, height, |area, ui| area.show(ui, content))
}

/// Configure a self-painted picker scrollbar with a custom row layout.
/// Example: a virtual list passes `ScrollArea::show_rows` and paints the same thumb.
fn picker_scroll_with<R>(
    ui: &mut Ui,
    id: Id,
    height: f32,
    show: impl FnOnce(egui::ScrollArea, &mut Ui) -> egui::scroll_area::ScrollAreaOutput<R>,
) -> R {
    let offset_id = id.with("drag-offset");
    let mut area = egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(height)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(offset) = ui.data_mut(|data| data.remove_temp::<f32>(offset_id)) {
        area = area.vertical_scroll_offset(offset);
    }
    let output = ui
        .scope(|ui| {
            ui.spacing_mut().scroll.fade.strength = 0.0;
            show(area, ui)
        })
        .inner;
    let viewport = output.inner_rect;
    let overflow = output.content_size.y - viewport.height();
    if overflow > 0.0 && viewport.height() > 0.0 {
        let thumb_height = (viewport.height().powi(2) / output.content_size.y).max(12.0);
        let track = (viewport.height() - thumb_height).max(1.0);
        let y = viewport.top() + output.state.clamped_offset().y / overflow * track;
        let thumb = Rect::from_min_size(pos2(viewport.right() - 7.0, y), vec2(6.0, thumb_height));
        let response = ui.interact(thumb, id.with("thumb"), Sense::drag());
        if response.dragged() {
            let offset = (output.state.clamped_offset().y
                + response.drag_delta().y * overflow / track)
                .clamp(0.0, overflow);
            ui.data_mut(|data| data.insert_temp(offset_id, offset));
            ui.ctx().request_repaint();
        }
        if ui.rect_contains_pointer(viewport) || response.dragged() {
            ui.painter().rect_filled(thumb, 3, Theme::current(ui).muted);
        }
    }
    output.inner
}

/// Render a page-level picker field with its official icon and optional clear affordance.
/// Example: Select shows an outlined control with a muted chevron.
pub(crate) fn picker_trigger(
    ui: &mut Ui,
    display: &str,
    placeholder: bool,
    suffix: &'static str,
    enabled: bool,
    clear_label: Option<&str>,
) -> (Response, bool) {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let compact = crate::layout::CompactItem::current(ui);
    let enabled = enabled && ui.is_enabled();
    let color = if !enabled || placeholder {
        theme.muted
    } else {
        theme.text
    };
    let painter = ui.painter().clone();
    let label = painter.layout_no_wrap(display.to_owned(), metrics.font(Size::Middle), color);
    let width = (label.size().x + 48.0)
        .max(120.0)
        .min(ui.available_width().max(48.0));
    let height = metrics.height(Size::Middle);
    let (id, rect) = ui.allocate_space(vec2(width, height));
    let suffix_rect =
        Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(12.0, 12.0));
    let senses = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let field_rect = if clear_label.is_some() {
        Rect::from_min_max(rect.min, pos2(rect.right() - 28.0, rect.bottom()))
    } else {
        rect
    };
    let response = ui.interact(field_rect, id, senses);
    let clear = clear_label.map(|name| {
        let hit = Rect::from_min_max(pos2(field_rect.right(), rect.top()), rect.max);
        let response = ui.interact(hit, id.with("clear"), senses);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
        response
    });
    let focused = response.has_focus();
    let border = if enabled && focused {
        theme.primary.normal
    } else if enabled && (response.hovered() || clear.as_ref().is_some_and(Response::hovered)) {
        theme.primary.hover
    } else {
        theme.border
    };
    let radius = metrics.radius(Size::Middle);
    let radius = compact.map_or(radius, |item| item.round(radius));
    let background = if enabled {
        theme.surface
    } else {
        theme.disabled_fill
    };
    if enabled && focused && metrics.focus_outline {
        painter.rect_stroke(
            rect.expand(2.0),
            radius,
            Stroke::new(2.0, theme.primary.outline),
            StrokeKind::Inside,
        );
    }
    painter.rect(
        rect,
        radius,
        background,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let label_origin = pos2(rect.left() + 12.0, rect.center().y - label.size().y * 0.5);
    painter
        .with_clip_rect(Rect::from_min_max(
            rect.min,
            pos2(rect.right() - 26.0, rect.bottom()),
        ))
        .galley(label_origin, label, color);
    let clear_visible = clear.as_ref().is_some_and(|clear| {
        response.hovered() || response.has_focus() || clear.hovered() || clear.has_focus()
    });
    let (icon_name, icon_style) = if clear_visible {
        ("close-circle", IconStyle::Filled)
    } else {
        (suffix, IconStyle::Outlined)
    };
    if let Some(icon) = OfficialIcon::find(icon_name, icon_style) {
        icon.paint(
            ui,
            suffix_rect,
            IconColors {
                primary: theme.muted,
                secondary: Color32::TRANSPARENT,
            },
        );
    }
    response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, enabled, display));
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    (response, clear.is_some_and(|clear| clear.clicked()))
}

/// Describe one interactive popup option with an explicit row geometry and selection state.
pub(crate) struct PickerOption<'a> {
    /// Accessible and visible label, unless a different visual label is provided.
    pub label: &'a str,
    /// Optional shorter visible text, such as "08" for the accessible label "Hour 08".
    pub text: Option<&'a str>,
    /// Option selected in the user's value.
    pub selected: bool,
    /// Option currently highlighted by list navigation.
    pub active: bool,
    /// Whether it can be chosen.
    pub enabled: bool,
    /// Row layout in points.
    pub size: Vec2,
    /// Horizontal padding in points.
    pub padding: f32,
    /// Accessibility role for the interaction.
    pub role: Role,
    /// Trailing official icon, when present.
    pub suffix: Option<&'static str>,
}

/// Render an explicit Ant Design option. Example: selected rows get the controlItemBgActive color.
pub(crate) fn picker_option(ui: &mut Ui, option: PickerOption<'_>) -> Response {
    picker_option_style(ui, option, false)
}

/// Paint selectable text with optional strong weight. Example: a selected Select option uses weight 600.
fn picker_option_style(ui: &mut Ui, option: PickerOption<'_>, emphasize: bool) -> Response {
    picker_option_colored(ui, option, emphasize, None)
}

/// Paint an option with an optional foreground override. Example: a matched TreeSelect node is blue.
fn picker_option_colored(
    ui: &mut Ui,
    option: PickerOption<'_>,
    emphasize: bool,
    foreground_override: Option<Color32>,
) -> Response {
    picker_option_with_color(ui, option, emphasize, foreground_override, None)
}

/// Paint an option with independent interactive and foreground states.
/// Example: a TreeSelect node with disabled checking retains its title color.
fn picker_option_with_color(
    ui: &mut Ui,
    option: PickerOption<'_>,
    emphasize: bool,
    foreground_override: Option<Color32>,
    disabled_foreground: Option<Color32>,
) -> Response {
    picker_option_interactive(
        ui,
        option,
        emphasize,
        foreground_override,
        disabled_foreground,
        false,
    )
}

/// Draw a picker option with optional drag input. Example: a Tree row accepts click and drag.
fn picker_option_interactive(
    ui: &mut Ui,
    option: PickerOption<'_>,
    emphasize: bool,
    foreground_override: Option<Color32>,
    disabled_foreground: Option<Color32>,
    draggable: bool,
) -> Response {
    paint_picker_option(
        ui,
        option,
        emphasize,
        foreground_override,
        disabled_foreground,
        draggable,
        None,
    )
}

/// Per-row painter for the label content. Example: draw a name and a count on opposite edges.
type PickerOptionContent<'a> = &'a dyn Fn(&egui::Painter, Rect);

/// Paint picker option chrome and an optional custom content slot.
fn paint_picker_option(
    ui: &mut Ui,
    option: PickerOption<'_>,
    emphasize: bool,
    foreground_override: Option<Color32>,
    disabled_foreground: Option<Color32>,
    draggable: bool,
    custom: Option<PickerOptionContent<'_>>,
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let enabled = option.enabled && ui.is_enabled();
    let sense = if enabled && draggable {
        Sense::click_and_drag()
    } else if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(option.size, sense);
    let fill = if option.selected && !enabled {
        theme.disabled_fill
    } else if option.selected && emphasize && response.hovered() {
        theme.primary.background_hover
    } else if option.selected {
        theme.primary.background
    } else if enabled && (option.active || response.hovered() || response.has_focus()) {
        theme.disabled_fill
    } else {
        Color32::TRANSPARENT
    };
    let foreground = if enabled {
        foreground_override.unwrap_or(theme.text)
    } else {
        disabled_foreground.unwrap_or(theme.muted)
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, metrics.radius(Size::Small), fill);
    if metrics.focus_outline && response.has_focus() {
        painter.rect_stroke(
            rect,
            metrics.radius(Size::Small),
            Stroke::new(1.0, theme.primary.normal),
            StrokeKind::Inside,
        );
    }
    let reserved = if option.suffix.is_some() { 16.0 } else { 0.0 };
    if let Some(render) = custom {
        let content = Rect::from_min_max(
            pos2(rect.left() + option.padding, rect.top()),
            pos2(
                (rect.right() - option.padding - reserved).max(rect.left() + option.padding),
                rect.bottom(),
            ),
        );
        render(&painter.with_clip_rect(content), content);
    } else {
        let text = option.text.unwrap_or(option.label);
        let font = metrics.font(Size::Middle);
        let galley = if emphasize {
            let mut job = egui::text::LayoutJob::default();
            let mut format = egui::text::TextFormat::simple(font, foreground);
            if (enabled && (option.selected || foreground_override.is_some()))
                || (disabled_foreground.is_some() && foreground_override.is_some())
            {
                format.coords.push("wght", 600.0);
            }
            job.wrap.max_width = (rect.width() - 2.0 * option.padding - reserved).max(1.0);
            job.wrap.max_rows = 1;
            job.append(text, 0.0, format);
            painter.layout_job(job)
        } else {
            painter.layout_no_wrap(text.to_owned(), font, foreground)
        };
        painter.galley(
            pos2(
                rect.left() + option.padding,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            foreground,
        );
    }
    if let Some(icon) = option
        .suffix
        .and_then(|name| OfficialIcon::find(name, IconStyle::Outlined))
    {
        let center = pos2(rect.right() - option.padding - 6.0, rect.center().y);
        let icon_rect = Rect::from_center_size(center, Vec2::splat(12.0));
        icon.paint(
            ui,
            icon_rect,
            IconColors {
                primary: if option.selected && option.suffix == Some("check") {
                    theme.primary.normal
                } else if emphasize && option.suffix == Some("right") {
                    theme.secondary_text()
                } else {
                    foreground
                },
                secondary: Color32::TRANSPARENT,
            },
        );
    }
    response.widget_info(|| WidgetInfo::labeled(option.role, enabled, option.label));
    if matches!(option.role, Role::ListBoxOption | Role::TreeItem) {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_selected(option.selected));
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// An option that can be disabled independently of its picker.
#[derive(Clone, Copy, Debug)]
pub struct OptionItem<'a> {
    /// Label displayed to the user.
    pub label: &'a str,
    /// Whether the option can be selected.
    pub enabled: bool,
}

/// Select a single enabled item by index. Example: `select(ui, id, "Country", &options, &mut selected)`.
pub fn select(
    ui: &mut Ui,
    id: Id,
    label: &str,
    choices: &[OptionItem<'_>],
    value: &mut Option<usize>,
) -> Response {
    select_with(ui, id, label, choices, value, SelectOptions::default())
}

/// Options shared by the single- and multiple-selection input.
#[derive(Clone, Copy, Debug)]
pub struct SelectOptions<'a> {
    /// Text displayed when no option is selected.
    pub placeholder: &'a str,
    /// Whether to offer a case-insensitive label filter inside the list.
    pub show_search: bool,
    /// Whether the user can clear all selected options.
    pub allow_clear: bool,
    /// Optional limit on new values in multiple mode.
    pub max_count: Option<usize>,
    /// Whether the picker accepts interaction.
    pub enabled: bool,
}

impl Default for SelectOptions<'_> {
    /// Return an enabled single-picker configuration with optional controls off.
    fn default() -> Self {
        Self {
            placeholder: "Select an option",
            show_search: false,
            allow_clear: false,
            max_count: None,
            enabled: true,
        }
    }
}

/// Layout and local search settings for a Select field.
#[derive(Clone, Copy)]
pub struct SelectPresentation<'a> {
    /// Height, font and corner radius of the field. None inherits the provider's size.
    pub size: Option<Size>,
    /// Surface treatment for the trigger. None inherits the provider's variant.
    pub variant: Option<InputVariant>,
    /// Border and focus color for validation.
    pub status: InputStatus,
    /// Overrides shared by the field and popup. Example: change the suffix color.
    pub styles: SelectStyles,
    /// Label or icon before the selected value or placeholder.
    pub prefix: Option<SelectAffix<'a>>,
    /// Replace the default disclosure glyph with a label or icon.
    pub suffix: Option<SelectAffix<'a>>,
    /// Preferred total width of the field in points. None fits the selection.
    pub field_width: Option<f32>,
    /// Popup height in points.
    pub list_height: f32,
    /// Optional popup width overriding the field width.
    pub popup_width: Option<f32>,
    /// Requested popup alignment around the field.
    pub placement: RectAlign,
    /// Maximum number of individually displayed tags.
    pub max_tag_count: Option<usize>,
    /// Fit tags and the inline search onto one row. `max_tag_count` still caps visible tags.
    pub responsive_tags: bool,
    /// Maximum displayed Unicode characters in a tag.
    pub max_tag_text_length: Option<usize>,
    /// Content displayed when no choices match.
    pub not_found: &'a str,
    /// Render a loading indicator in the popup instead of rows.
    pub loading: bool,
    /// Clear the filter after toggling an option in multiple mode.
    pub auto_clear_search: bool,
    /// Hide selected choices from multiple and tags popups. Their tags can still remove them.
    pub hide_selected: bool,
    /// Split multiple and tags input whenever it contains one of these separators.
    pub token_separators: &'a [&'a str],
    /// Parse multiple and tags input. None from the parser keeps editing the current query.
    pub tokenize: Option<&'a dyn Fn(&str) -> Option<Vec<String>>>,
    /// Override the default case-insensitive filtering. Example: match a prefix.
    pub filter: Option<&'a dyn Fn(&str, OptionItem<'_>) -> bool>,
    /// Compare filtered sibling entries, receiving the current search text.
    pub filter_sort:
        Option<&'a dyn Fn(SelectSortItem<'_>, SelectSortItem<'_>, &str) -> std::cmp::Ordering>,
    /// Receive the query after the user changes it. Example: dispatch a search request.
    pub on_search: Option<&'a dyn Fn(&str)>,
    /// Headings for ranges in the options slice. Selection values use the original indices.
    pub groups: &'a [SelectGroup<'a>],
    /// Paint the content of each drawn dropdown option.
    pub option_render: Option<SelectOptionPainter<'a>>,
    /// Paint the content of each individually displayed tag, reserving space for its remove action.
    pub tag_render: Option<SelectLabelPainter<'a>>,
    /// Paint a selected label. Also supplies the tag content when tag_render is absent.
    pub label_render: Option<SelectLabelPainter<'a>>,
    /// Lay out the Select popup and invoke its virtual list where it belongs.
    /// Example: `&|ui, list| { list(ui); divider(ui, None); }`.
    pub popup_render: Option<SelectPopupRenderer<'a>>,
    /// Control the popup from the caller's state. None stores it in egui memory.
    pub open: Option<bool>,
    /// Initial popup state when open is None.
    pub default_open: bool,
    /// Receive the requested popup state after a trigger, selection or dismissal.
    pub on_open_change: Option<&'a dyn Fn(bool)>,
}

impl Default for SelectPresentation<'_> {
    /// Return the standard outlined middle-size picker with an eight-row popup.
    fn default() -> Self {
        Self {
            size: None,
            variant: None,
            status: InputStatus::Normal,
            styles: SelectStyles::default(),
            prefix: None,
            suffix: None,
            field_width: None,
            list_height: 256.0,
            popup_width: None,
            placement: RectAlign::BOTTOM_START,
            max_tag_count: None,
            responsive_tags: false,
            max_tag_text_length: None,
            not_found: "No matching options",
            loading: false,
            auto_clear_search: true,
            hide_selected: false,
            token_separators: &[],
            tokenize: None,
            filter: None,
            filter_sort: None,
            on_search: None,
            groups: &[],
            option_render: None,
            tag_render: None,
            label_render: None,
            popup_render: None,
            open: None,
            default_open: false,
            on_open_change: None,
        }
    }
}

impl SelectPresentation<'_> {
    /// Respect custom field content even when the default middle outlined surface is requested.
    /// Example: a configured width switches to the field that measures it.
    fn custom_field(self) -> bool {
        self.status != InputStatus::Normal
            || self.field_width.is_some()
            || self.label_render.is_some()
            || self.prefix.is_some()
            || self.suffix.is_some()
            || self.styles != SelectStyles::default()
    }

    /// Resolve inherited field defaults. Example: explicit Middle overrides a Small provider.
    fn field_style(self, ui: &Ui) -> (Size, InputVariant) {
        resolve_picker_style(ui, self.size, self.variant)
    }
}

/// Resolve explicit and provider settings. Example: outside a provider, unset values are Middle and Outlined.
fn resolve_picker_style(
    ui: &Ui,
    size: Option<Size>,
    variant: Option<InputVariant>,
) -> (Size, InputVariant) {
    let defaults = ComponentDefaults::current(ui);
    let compact = crate::layout::CompactItem::current(ui);
    (
        size.or(compact.and_then(|item| item.size))
            .or(defaults.size)
            .unwrap_or_default(),
        variant.or(defaults.input_variant).unwrap_or_default(),
    )
}

/// Select one option, with optional search and clear actions. Example: set `show_search` for a city list.
pub fn select_with(
    ui: &mut Ui,
    id: Id,
    label: &str,
    choices: &[OptionItem<'_>],
    value: &mut Option<usize>,
    options: SelectOptions<'_>,
) -> Response {
    select_configured(
        ui,
        id,
        label,
        choices,
        value,
        options,
        SelectPresentation::default(),
    )
}

/// Select one item using explicit field appearance and popup settings.
pub fn select_configured(
    ui: &mut Ui,
    id: Id,
    label: &str,
    choices: &[OptionItem<'_>],
    value: &mut Option<usize>,
    options: SelectOptions<'_>,
    presentation: SelectPresentation<'_>,
) -> Response {
    select_single(ui, id, label, choices, value, options, presentation, true)
}

/// Embed a single Select with an accessible name and no visible label.
/// Example: `select_inline` places a province selector beside a Compact address input.
pub fn select_inline(
    ui: &mut Ui,
    id: Id,
    label: &str,
    choices: &[OptionItem<'_>],
    value: &mut Option<usize>,
    options: SelectOptions<'_>,
    presentation: SelectPresentation<'_>,
) -> Response {
    select_single(ui, id, label, choices, value, options, presentation, false)
}

/// Route a single optional value through the shared Select.
/// Example: selecting row 2 writes Some(2).
fn select_single(
    ui: &mut Ui,
    id: Id,
    label: &str,
    choices: &[OptionItem<'_>],
    value: &mut Option<usize>,
    options: SelectOptions<'_>,
    presentation: SelectPresentation<'_>,
    show_label: bool,
) -> Response {
    let mut selected = value.iter().copied().collect::<Vec<_>>();
    let response = show_select_presented(
        ui,
        id,
        label,
        choices,
        &mut selected,
        options,
        false,
        SelectSource::Local,
        presentation,
        show_label,
    );
    *value = selected.first().copied();
    response
}

/// Select multiple values using custom tag limits, styles and popup settings.
pub fn select_multiple_configured(
    ui: &mut Ui,
    id: Id,
    label: &str,
    choices: &[OptionItem<'_>],
    selected: &mut Vec<usize>,
    options: SelectOptions<'_>,
    presentation: SelectPresentation<'_>,
) -> Response {
    show_select_presented(
        ui,
        id,
        label,
        choices,
        selected,
        options,
        true,
        SelectSource::Local,
        presentation,
        true,
    )
}

/// Embed a multiple Select without a visible label. Example: attach it to a Compact address field.
pub fn select_multiple_inline(
    ui: &mut Ui,
    id: Id,
    label: &str,
    choices: &[OptionItem<'_>],
    selected: &mut Vec<usize>,
    options: SelectOptions<'_>,
    presentation: SelectPresentation<'_>,
) -> Response {
    show_select_presented(
        ui,
        id,
        label,
        choices,
        selected,
        options,
        true,
        SelectSource::Local,
        presentation,
        false,
    )
}

/// Select a bounded set of options. Example: `max_count: Some(3)` caps additional selections at three.
pub fn select_multiple(
    ui: &mut Ui,
    id: Id,
    label: &str,
    choices: &[OptionItem<'_>],
    selected: &mut Vec<usize>,
    options: SelectOptions<'_>,
) -> Response {
    show_select(
        ui,
        id,
        label,
        choices,
        selected,
        options,
        true,
        SelectSource::Local,
    )
}

/// Stable value and label retained after a remote option is selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectValue {
    /// Stable value from the backend.
    pub value: String,
    /// User-visible label from the backend.
    pub label: String,
}

/// One option returned by a remote lookup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectRemoteOption {
    /// Selection data assigned when clicked.
    pub value: SelectValue,
    /// Whether the option can be selected.
    pub enabled: bool,
}

/// One search request for an application-owned asynchronous worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectRequest {
    /// Identifier that must accompany the response.
    pub id: u64,
    /// Query entered in the dropdown.
    pub query: String,
}

/// State that connects a searchable picker to an application-owned data source.
#[derive(Default, Clone)]
pub struct RemoteSelect {
    /// Current query, kept while the popup is closed.
    query: String,
    /// Monotonic identifier for the latest query.
    latest: u64,
    /// Latest request until handed to the caller.
    outgoing: Option<SelectRequest>,
    /// Whether the most recent query is pending.
    loading: bool,
    /// Results of the most recent completed query.
    choices: Vec<SelectRemoteOption>,
    /// Error for the most recent query.
    error: Option<String>,
}

impl RemoteSelect {
    /// Take the latest queued search. Example: dispatch its ID and query to an async task.
    pub fn take_request(&mut self) -> Option<SelectRequest> {
        self.outgoing.take()
    }

    /// Apply a search result if it matches the latest request. Example: late responses return false.
    pub fn resolve(&mut self, id: u64, result: Result<Vec<SelectRemoteOption>, String>) -> bool {
        if id != self.latest || !self.loading {
            return false;
        }
        self.loading = false;
        match result {
            Ok(options) => self.choices = options,
            Err(error) => self.error = Some(error),
        }
        true
    }

    /// Queue a newly typed search and discard results belonging to the previous query.
    fn search(&mut self, query: &str) {
        let query = query.trim();
        if self.query == query {
            return;
        }
        self.query = query.to_owned();
        self.latest = self.latest.wrapping_add(1);
        self.choices.clear();
        self.error = None;
        self.loading = !query.is_empty();
        self.outgoing = self.loading.then(|| SelectRequest {
            id: self.latest,
            query: query.to_owned(),
        });
    }
}

/// Select remote values by stable keys. Callers dispatch `take_request` and pass the result to `resolve`.
pub fn select_remote(
    ui: &mut Ui,
    id: Id,
    label: &str,
    remote: &mut RemoteSelect,
    selected: &mut Vec<SelectValue>,
    mut options: SelectOptions<'_>,
) -> Response {
    options.show_search = true;
    let mut values = Vec::with_capacity(remote.choices.len() + selected.len());
    for option in &remote.choices {
        if !values
            .iter()
            .any(|(value, _): &(SelectValue, bool)| value.value == option.value.value)
        {
            values.push((option.value.clone(), option.enabled));
        }
    }
    let result_count = values.len();
    let picked = selected
        .iter()
        .map(|choice| {
            if let Some(index) = values
                .iter()
                .position(|(value, _)| value.value == choice.value)
            {
                index
            } else {
                values.push((choice.clone(), true));
                values.len() - 1
            }
        })
        .collect::<Vec<_>>();
    let choices = values
        .iter()
        .map(|(value, enabled)| OptionItem {
            label: &value.label,
            enabled: *enabled,
        })
        .collect::<Vec<_>>();
    let mut changed = picked;
    let response = show_select(
        ui,
        id,
        label,
        &choices,
        &mut changed,
        options,
        true,
        SelectSource::Remote {
            state: remote,
            result_count,
        },
    );
    if response.changed() {
        *selected = changed
            .into_iter()
            .map(|index| values[index].0.clone())
            .collect();
    }
    response
}

/// Select existing or free-text tags. Example: with separators `&[',']`, pasting `"UI,API,"` inserts two tags.
pub fn select_tags(
    ui: &mut Ui,
    id: Id,
    label: &str,
    suggestions: &[OptionItem<'_>],
    selected: &mut Vec<String>,
    separators: &[char],
    options: SelectOptions<'_>,
) -> Response {
    select_tags_configured(
        ui,
        id,
        label,
        suggestions,
        selected,
        separators,
        options,
        SelectPresentation::default(),
    )
}

/// Display free-text tags with custom field, label and option painters.
pub fn select_tags_configured(
    ui: &mut Ui,
    id: Id,
    label: &str,
    suggestions: &[OptionItem<'_>],
    selected: &mut Vec<String>,
    separators: &[char],
    mut options: SelectOptions<'_>,
    presentation: SelectPresentation<'_>,
) -> Response {
    options.show_search = true;
    let mut choices = suggestions.to_vec();
    let mut picked = Vec::with_capacity(selected.len());
    for tag in selected.iter() {
        if let Some(index) = choices.iter().position(|item| item.label == tag) {
            picked.push(index);
        } else {
            picked.push(choices.len());
            choices.push(OptionItem {
                label: tag,
                enabled: true,
            });
        }
    }
    let mut created = Vec::new();
    let mut response = show_select_presented(
        ui,
        id,
        label,
        &choices,
        &mut picked,
        options,
        true,
        SelectSource::Tags {
            created: &mut created,
            separators,
        },
        presentation,
        true,
    );
    let mut result = picked
        .into_iter()
        .map(|index| choices[index].label.to_owned())
        .collect::<Vec<_>>();
    if !created.is_empty() {
        let disabled: HashSet<_> = suggestions
            .iter()
            .filter_map(|item| (!item.enabled).then_some(item.label))
            .collect();
        let mut seen: HashSet<_> = result.iter().map(String::as_str).collect();
        let pending: Vec<_> = created
            .iter()
            .filter(|tag| !disabled.contains(tag.as_str()) && seen.insert(tag.as_str()))
            .take(
                options
                    .max_count
                    .map_or(usize::MAX, |limit| limit.saturating_sub(result.len())),
            )
            .cloned()
            .collect();
        result.extend(pending);
    }
    if *selected != result {
        *selected = result;
        response.mark_changed();
    }
    response
}

/// The source of the options that appear in a selector.
enum SelectSource<'a> {
    /// Locally filtered options.
    Local,
    /// Remote results occupy only the first part of the combined option list.
    Remote {
        /// Pending search and asynchronous data.
        state: &'a mut RemoteSelect,
        /// Results in the supplied options, excluding retained selected values.
        result_count: usize,
    },
    /// Local options and free-text entries.
    Tags {
        /// Newly typed tag values.
        created: &'a mut Vec<String>,
        /// Characters that complete a tag on text entry.
        separators: &'a [char],
    },
}

/// Draw the trigger and searchable option popup used by both selection modes.
fn show_select(
    ui: &mut Ui,
    id: Id,
    label: &str,
    choices: &[OptionItem<'_>],
    selected: &mut Vec<usize>,
    options: SelectOptions<'_>,
    multiple: bool,
    source: SelectSource<'_>,
) -> Response {
    show_select_presented(
        ui,
        id,
        label,
        choices,
        selected,
        options,
        multiple,
        source,
        SelectPresentation::default(),
        true,
    )
}

/// Draw Select with its field appearance and popup settings. Example: a large field can use a short list.
fn show_select_presented(
    ui: &mut Ui,
    id: Id,
    label: &str,
    choices: &[OptionItem<'_>],
    selected: &mut Vec<usize>,
    options: SelectOptions<'_>,
    multiple: bool,
    mut source: SelectSource<'_>,
    presentation: SelectPresentation<'_>,
    show_label: bool,
) -> Response {
    let (size, variant) = presentation.field_style(ui);
    let mut changed = false;
    let popup_id = id.with("popup");
    let state_id = id.with("select-state");
    let field_id = id.with("filter");
    let open_state_id = id.with("select-open");
    let store_open = presentation.open.is_some() || presentation.default_open;
    let previous_open = if store_open {
        ui.data(|data| data.get_temp::<bool>(open_state_id))
    } else {
        None
    };
    let enabled = options.enabled && ui.is_enabled();
    let memory_open = Popup::is_id_open(ui.ctx(), popup_id);
    let opened = enabled
        && presentation
            .open
            .unwrap_or(memory_open || presentation.default_open && previous_open.is_none());
    let presented_opening = opened && !previous_open.unwrap_or(memory_open);
    if presented_opening && options.show_search {
        ui.memory_mut(|memory| memory.request_focus(field_id));
    }
    if opened && presentation.open.is_none() && !memory_open {
        Popup::open_id(ui.ctx(), popup_id);
    }
    let (mut search, mut cursor) = if opened {
        ui.data_mut(|data| data.remove_temp::<(String, usize)>(state_id))
            .unwrap_or_default()
    } else {
        (
            match &source {
                SelectSource::Remote { state, .. } => state.query.clone(),
                _ => String::new(),
            },
            0,
        )
    };
    let configured_tokens = multiple
        && !matches!(source, SelectSource::Remote { .. })
        && (presentation.tokenize.is_some() || !presentation.token_separators.is_empty());
    let has_legacy_tokens =
        matches!(&source, SelectSource::Tags { separators, .. } if !separators.is_empty());
    let composing_id = id.with("select-composing");
    let filter_focus = opened && ui.memory(|memory| memory.has_focus(field_id));
    let (composing, composition_input) = if configured_tokens || has_legacy_tokens {
        select_query_composition(ui, composing_id, filter_focus)
    } else {
        (false, false)
    };
    let keys = if filter_focus && !composition_input {
        option_keys(ui, field_id, true)
    } else {
        OptionKeys::default()
    };
    let newline_tokens = presentation.tokenize.is_some()
        || presentation
            .token_separators
            .iter()
            .any(|separator| separator.contains(['\r', '\n']));
    if configured_tokens && newline_tokens && !composing && filter_focus {
        // A single-line editor replaces clipboard newlines with spaces. Keep
        // separators intact in paste input so tokenization sees the original text.
        ui.input_mut(|input| {
            for event in &mut input.events {
                if let egui::Event::Paste(text) = event
                    && (text.contains('\n') || text.contains('\r'))
                {
                    *event = egui::Event::Text(std::mem::take(text));
                }
            }
        });
    }
    if multiple
        && keys.backspace
        && search.is_empty()
        && let Some(position) = last_removable(choices, selected)
    {
        selected.remove(position);
        changed = true;
    }
    let mut removed_tag = false;
    let mut render_trigger = |ui: &mut Ui| {
        let label_widget = show_label.then(|| typography(ui, TextKind::Body, label));
        let inline_query = (options.show_search && opened).then_some(&mut search);
        let (response, edit, cleared) = if multiple
            || options.show_search
            || size != Size::Middle
            || variant != InputVariant::Outlined
            || presentation.custom_field()
        {
            let SelectField {
                response,
                removed,
                cleared,
                edit,
            } = select_field_presented(
                ui,
                id,
                label,
                choices,
                selected,
                options,
                multiple,
                opened,
                inline_query,
                presentation,
            );
            if let Some(position) = removed {
                selected.remove(position);
                changed = true;
                removed_tag = true;
            }
            (response, edit, cleared)
        } else {
            let display = selected
                .first()
                .and_then(|index| choices.get(*index))
                .map_or(options.placeholder, |item| item.label);
            let clear_label =
                (options.allow_clear && !selected.is_empty()).then(|| format!("Clear {label}"));
            let (response, cleared) = picker_trigger(
                ui,
                display,
                selected.is_empty(),
                "down",
                options.enabled,
                clear_label.as_deref(),
            );
            (response, None, cleared)
        };
        let response = if let Some(label_widget) = label_widget {
            response.labelled_by(label_widget.id)
        } else {
            response.accessible_name(label)
        };
        (response, edit, cleared)
    };
    let (mut response, edit, cleared) = if show_label {
        ui.horizontal_wrapped(render_trigger).inner
    } else {
        render_trigger(ui)
    };
    let trigger_keys = if enabled && response.has_focus() {
        option_keys(ui, response.id, false)
    } else {
        OptionKeys::default()
    };
    let opening = enabled
        && !opened
        && !removed_tag
        && (response.clicked() || trigger_keys.up || trigger_keys.down || trigger_keys.accept);
    let mut requested_open = opened;
    if cleared {
        selected.clear();
        changed = true;
    }
    if !enabled
        || cleared
        || keys.escape
        || trigger_keys.escape
        || (response.clicked() && opened && !trigger_keys.accept && !removed_tag)
    {
        requested_open = false;
        if presentation.open.is_none() {
            Popup::close_id(ui.ctx(), popup_id);
        }
        if (keys.escape || cleared) && !response.has_focus() {
            response.request_focus();
        }
    } else if opening {
        requested_open = true;
        if presentation.open.is_none() {
            Popup::open_id(ui.ctx(), popup_id);
        }
        if options.show_search && presentation.open.is_none() {
            // The active editor is allocated on the next pass. Give it focus once
            // here so subsequent keyboard and IME events retain their editor state.
            ui.memory_mut(|memory| memory.request_focus(field_id));
            ui.ctx().request_repaint();
        }
    }
    if removed_tag
        && opened
        && options.show_search
        && !ui.memory(|memory| memory.has_focus(field_id))
    {
        ui.memory_mut(|memory| memory.request_focus(field_id));
    }
    if multiple
        && trigger_keys.backspace
        && let Some(position) = last_removable(choices, selected)
    {
        selected.remove(position);
        changed = true;
    }
    if edit.as_ref().is_some_and(Response::changed) {
        cursor = 0;
        let tokenized = if configured_tokens && !composing {
            select_tokens(&search, presentation)
        } else {
            None
        };
        if let Some(tokens) = tokenized {
            match &mut source {
                SelectSource::Local => {
                    changed |= select_matching_tokens(choices, selected, tokens, options.max_count)
                }
                SelectSource::Tags { created, .. } => created.extend(tokens),
                SelectSource::Remote { .. } => {}
            }
            search.clear();
            requested_open = false;
            if presentation.open.is_none() {
                Popup::close_id(ui.ctx(), popup_id);
                response.request_focus();
            }
        } else if configured_tokens && newline_tokens && !composing {
            search = search.replace(['\r', '\n'], " ");
        }
        if !composing && let Some(on_search) = presentation.on_search {
            on_search(&search);
        }
        match &mut source {
            SelectSource::Remote { state, .. } => state.search(&search),
            SelectSource::Tags {
                created,
                separators,
            } if !configured_tokens && !composing => {
                // Only the complete segments before the final separator become
                // tags. Preserve the incomplete suffix in the visible editor.
                if let Some(end) = search.rfind(|ch| separators.contains(&ch)) {
                    let suffix_start = end + search[end..].chars().next().map_or(1, char::len_utf8);
                    created.extend(
                        search[..end]
                            .split(|ch| separators.contains(&ch))
                            .map(str::trim)
                            .filter(|tag| !tag.is_empty())
                            .map(str::to_owned),
                    );
                    search.drain(..suffix_start);
                }
            }
            SelectSource::Local | SelectSource::Tags { .. } => {}
        }
    }
    let open = enabled && presentation.open.unwrap_or(requested_open);
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(open));
    let popup_width = presentation
        .popup_width
        .unwrap_or(response.rect.width())
        .max(48.0);
    let popup = Popup::from_response(&response)
        .id(popup_id)
        .width(popup_width)
        .align(presentation.placement)
        .gap(4.0)
        .frame(
            picker_popup_frame(ui).stroke(presentation.styles.popup_border.unwrap_or(Stroke::NONE)),
        )
        .close_behavior(egui::PopupCloseBehavior::IgnoreClicks);
    let popup = if presentation.open.is_some() {
        popup.open(open)
    } else {
        popup.open_memory(None)
    };
    let mut contents = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let metrics = ThemeMetrics::current(ui);
        let up = !opening && (trigger_keys.up || keys.up);
        let down = !opening && (trigger_keys.down || keys.down);
        let accept = !opening && (trigger_keys.accept || keys.accept);
        if presentation.loading {
            crate::spin(ui, "Loading");
            return;
        }
        if let SelectSource::Remote { state, .. } = &source {
            if state.loading {
                crate::spin(ui, "Searching");
                return;
            }
            if let Some(error) = &state.error {
                typography(ui, TextKind::Body, error);
                return;
            }
            if state.query.is_empty() {
                typography(ui, TextKind::Secondary, "Type to search");
                return;
            }
        }
        let query = search.trim().to_lowercase();
        let at_limit = multiple
            && options
                .max_count
                .is_some_and(|limit| selected.len() >= limit);
        let result_count = match source {
            SelectSource::Remote { result_count, .. } => result_count,
            _ => choices.len(),
        };
        // Searches and hidden selections leave gaps in the source indices.
        // Keep those indices so removing a tag restores the original option.
        let hidden = (multiple && presentation.hide_selected && !selected.is_empty())
            .then(|| selected.iter().copied().collect::<HashSet<_>>());
        let mut rows = SelectRows::new(presentation.groups, result_count);
        let remote = matches!(source, SelectSource::Remote { .. });
        let filter_local = !remote && (!query.is_empty() || presentation.filter.is_some());
        if filter_local || hidden.is_some() {
            let ascii_query = query.is_ascii();
            rows.filter(
                |index| {
                    let option = choices[index];
                    !filter_local
                        || presentation.filter.map_or_else(
                            || label_matches(option.label, &query, ascii_query),
                            |filter| filter(&search, option),
                        )
                },
                |label| {
                    filter_local && !query.is_empty() && label_matches(label, &query, ascii_query)
                },
                |index| {
                    hidden
                        .as_ref()
                        .is_none_or(|hidden| !hidden.contains(&index))
                },
            );
        }
        let draft_tag = search.trim();
        if matches!(source, SelectSource::Tags { .. })
            && !at_limit
            && !draft_tag.is_empty()
            && !choices.iter().any(|option| option.label == draft_tag)
        {
            rows.prepend_tag(draft_tag);
        }
        if let Some(sort) = presentation.filter_sort {
            rows.sort(choices, |a, b| sort(a, b, &search));
        }
        let visible_count = rows.len();
        let can_choose = |row: usize| match rows.row(row) {
            Some(SelectRow::Option { index, .. }) => {
                choices[index].enabled && (!at_limit || selected.contains(&index))
            }
            Some(SelectRow::CreateTag(_)) => true,
            _ => false,
        };
        cursor = cursor.min(visible_count.saturating_sub(1));
        if visible_count == 0 {
            if presentation.not_found == SelectPresentation::default().not_found
                && crate::provider::provider_empty(ui, crate::EmptyComponent::Select)
            {
                return;
            }
            if multiple && presentation.hide_selected {
                let message = if presentation.not_found == SelectPresentation::default().not_found {
                    "No data"
                } else {
                    presentation.not_found
                };
                crate::feedback::picker_empty(ui, message);
            } else {
                typography(ui, TextKind::Secondary, presentation.not_found);
            }
            return;
        }
        // Track the visible row, then seek only across disabled neighbors.
        // An idle frame with an enabled active row checks one option.
        if (opening || presented_opening)
            && !options.show_search
            && let Some(&index) = selected.first()
            && let Some(row) = rows.position(index)
            && can_choose(row)
        {
            cursor = row;
        }
        let active = if opening && trigger_keys.up {
            (0..visible_count).rev().find(|&row| can_choose(row))
        } else if up {
            (0..cursor)
                .rev()
                .chain((cursor..visible_count).rev())
                .find(|&row| can_choose(row))
        } else {
            let start = cursor + usize::from(down);
            (start..visible_count)
                .chain(0..start)
                .find(|&row| can_choose(row))
        };
        if let Some(row) = active {
            cursor = row;
        }
        let mut pick = accept.then_some(active).flatten();
        let row_height = metrics.height(size);
        let list_height = presentation.list_height.max(row_height);
        if presentation.hide_selected && multiple {
            // A short filtered list may grow before the popup's next size pass.
            ui.set_min_height((row_height * visible_count as f32).min(list_height));
        }
        let reveal = (opening || presented_opening || up || down)
            .then_some(active)
            .flatten();
        picker_scroll_with(ui, id.with("options"), list_height, |area, ui| {
            let area = if edit.as_ref().is_some_and(Response::changed) {
                area.vertical_scroll_offset(0.0)
            } else {
                area
            };
            area.show_rows(ui, row_height, visible_count, |ui, viewport| {
                if let Some(row) = reveal {
                    // The first or last row can be outside the instantiated range.
                    // Scroll via its content position even when it has no widget.
                    let delta = (row as f32 - viewport.start as f32) * row_height;
                    let target = Rect::from_min_size(
                        ui.max_rect().left_top() + vec2(0.0, delta),
                        vec2(1.0, row_height),
                    );
                    ui.scroll_to_rect_animation(target, None, egui::style::ScrollAnimation::none());
                }
                for row in viewport {
                    let Some(item) = rows.row(row) else {
                        continue;
                    };
                    let (index, grouped) = match item {
                        SelectRow::Group(label) => {
                            paint_select_group(ui, label, row_height);
                            continue;
                        }
                        SelectRow::CreateTag(tag) => {
                            let item = picker_option_style(
                                ui,
                                PickerOption {
                                    label: tag,
                                    text: None,
                                    selected: false,
                                    active: active == Some(row),
                                    enabled: true,
                                    size: vec2(ui.available_width(), row_height),
                                    padding: 12.0,
                                    role: Role::ListBoxOption,
                                    suffix: None,
                                },
                                true,
                            );
                            if item.clicked() {
                                pick = Some(row);
                            }
                            continue;
                        }
                        SelectRow::Option { index, grouped } => (index, grouped),
                    };
                    let option = &choices[index];
                    let is_current = selected.contains(&index);
                    let active = active == Some(row);
                    let enabled = option.enabled && (!at_limit || is_current);
                    let render = |painter: &egui::Painter, rect| {
                        if let Some(render) = presentation.option_render {
                            render(
                                painter,
                                rect,
                                SelectOptionRender {
                                    index,
                                    row,
                                    option: *option,
                                    enabled,
                                    selected: is_current,
                                    active,
                                },
                            );
                        }
                    };
                    let item = paint_picker_option(
                        ui,
                        PickerOption {
                            label: option.label,
                            text: None,
                            selected: is_current,
                            active,
                            enabled,
                            size: vec2(ui.available_width(), row_height),
                            padding: if grouped { 24.0 } else { 12.0 },
                            role: Role::ListBoxOption,
                            suffix: (multiple && is_current).then_some("check"),
                        },
                        true,
                        presentation.styles.option_color,
                        None,
                        false,
                        presentation
                            .option_render
                            .map(|_| &render as PickerOptionContent<'_>),
                    );
                    if item.clicked() {
                        pick = Some(row);
                    }
                }
            })
        });
        let pick = pick.and_then(|row| rows.row(row));
        let chosen_index = match pick {
            Some(SelectRow::Option { index, .. }) => Some(index),
            _ => None,
        };
        if let Some(SelectRow::CreateTag(tag)) = pick
            && let SelectSource::Tags { created, .. } = &mut source
        {
            created.push(tag.to_owned());
            if presentation.auto_clear_search {
                search.clear();
                cursor = 0;
            }
            if !ui.memory(|memory| memory.has_focus(field_id)) {
                ui.memory_mut(|memory| memory.request_focus(field_id));
            }
        }
        if let Some(index) = chosen_index {
            if multiple {
                if let Some(current) = selected.iter().position(|&item| item == index) {
                    selected.remove(current);
                } else {
                    selected.push(index);
                }
                if presentation.auto_clear_search && !matches!(source, SelectSource::Remote { .. })
                {
                    search.clear();
                    if presentation.hide_selected {
                        cursor = 0;
                    }
                }
                changed = true;
            } else {
                changed |= selected.first() != Some(&index);
                selected.clear();
                selected.push(index);
                requested_open = false;
                if presentation.open.is_none() {
                    ui.close();
                }
            }
            if options.show_search && (multiple || presentation.open == Some(true)) {
                ui.memory_mut(|memory| {
                    let field = id.with("filter");
                    if !memory.has_focus(field) {
                        memory.request_focus(field);
                    }
                });
            } else if !response.has_focus() {
                response.request_focus();
            }
        }
    };
    let popup = popup.show(|ui| {
        let layer = ui.layer_id();
        register(
            ui.ctx(),
            layer,
            Some(response.layer_id),
            PopupType::SelectLike,
        );
        ui.set_width(popup_width - 8.0);
        if let Some(render) = presentation.popup_render {
            // A custom layout may omit the list. Drawing it twice would duplicate
            // widget IDs and could apply a single selection event more than once.
            let mut contents = Some(contents);
            let ctx = ui.ctx().clone();
            scoped_parent(&ctx, layer, || {
                render(ui, &mut |ui| {
                    if let Some(contents) = contents.take() {
                        ui.scope(contents);
                    }
                });
            });
        } else {
            contents(ui);
        }
    });
    if let Some(popup) = popup {
        let inside_child = ui
            .ctx()
            .pointer_interact_pos()
            .and_then(|point| ui.ctx().layer_id_at(point))
            .is_some_and(|layer| is_descendant(ui.ctx(), layer, popup.response.layer_id));
        if popup.response.should_close()
            || (!inside_child && response.clicked_elsewhere() && popup.response.clicked_elsewhere())
        {
            requested_open = false;
            if presentation.open.is_none() {
                Popup::close_id(ui.ctx(), popup_id);
            }
            if presentation.popup_render.is_some()
                && ui.input(|input| input.key_pressed(Key::Escape))
                && !response.has_focus()
            {
                response.request_focus();
            }
        }
    }
    let open = enabled && presentation.open.unwrap_or(requested_open);
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(open));
    if store_open {
        ui.data_mut(|data| data.insert_temp(open_state_id, open));
    }
    if requested_open != opened
        && let Some(on_open_change) = presentation.on_open_change
    {
        on_open_change(requested_open);
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(state_id, (search, cursor)));
    if changed {
        response.mark_changed();
        if presentation.hide_selected {
            // The popup's rows can change after its layout pass handles an activation.
            ui.ctx().request_repaint();
        }
    }
    response
}

/// Parse confirmed text. Example: comma tokenization turns `"One,Two"` into two values.
fn select_tokens(search: &str, presentation: SelectPresentation<'_>) -> Option<Vec<String>> {
    let tokens = if let Some(tokenize) = presentation.tokenize {
        let tokens = tokenize(search)?;
        if tokens.is_empty() || tokens.len() == 1 && tokens[0] == search {
            return None;
        }
        tokens
    } else {
        let mut words = Vec::new();
        let mut remaining = search;
        let mut matched = false;
        while let Some((index, separator)) = presentation
            .token_separators
            .iter()
            .filter(|separator| !separator.is_empty())
            .filter_map(|&separator| remaining.find(separator).map(|index| (index, separator)))
            .min_by_key(|&(index, _)| index)
        {
            words.push(remaining[..index].to_owned());
            remaining = &remaining[index + separator.len()..];
            matched = true;
        }
        if !matched {
            return None;
        }
        words.push(remaining.to_owned());
        words
    };
    Some(
        tokens
            .into_iter()
            .filter_map(|token| {
                let token = token.trim();
                (!token.is_empty()).then(|| token.to_owned())
            })
            .collect(),
    )
}

/// Keep keyboard ownership with IME until its commit. Example: preedit with a comma stays uncommitted.
fn select_query_composition(ui: &Ui, id: Id, focused: bool) -> (bool, bool) {
    if !focused {
        ui.data_mut(|data| data.remove::<bool>(id));
        return (false, false);
    }
    let mut composing = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    let mut platform_input = composing;
    ui.input(|input| {
        for event in &input.events {
            match event {
                egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                    composing = !text.is_empty();
                    platform_input = true;
                }
                egui::Event::Ime(egui::ImeEvent::Commit(_)) => composing = false,
                _ => {}
            }
        }
    });
    ui.data_mut(|data| data.insert_temp(id, composing));
    (composing, platform_input)
}

/// Add enabled matching options while preserving insertion order. Example: duplicate pasted names select once.
fn select_matching_tokens(
    choices: &[OptionItem<'_>],
    selected: &mut Vec<usize>,
    tokens: Vec<String>,
    max_count: Option<usize>,
) -> bool {
    let before = selected.len();
    if tokens.is_empty() || max_count.is_some_and(|limit| before >= limit) {
        return false;
    }
    let mut matching: HashMap<_, _> = tokens.iter().map(|token| (token.as_str(), None)).collect();
    for (index, item) in choices.iter().enumerate() {
        if item.enabled
            && let Some(first) = matching.get_mut(item.label)
        {
            first.get_or_insert(index);
        }
    }
    let mut seen: HashSet<_> = selected.iter().copied().collect();
    for token in &tokens {
        if max_count.is_some_and(|limit| selected.len() >= limit) {
            break;
        }
        if let Some(index) = matching.get(token.as_str()).copied().flatten()
            && seen.insert(index)
        {
            selected.push(index);
        }
    }
    selected.len() != before
}

/// Paint a group heading at the same virtual row height as its options.
/// Example: a "Managers" heading precedes its indented options.
fn paint_select_group(ui: &mut Ui, label: &str, row_height: f32) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), row_height), Sense::hover());
    let mut font = ThemeMetrics::current(ui).font(Size::Small);
    font.size = (font.size - 2.0).max(1.0);
    let theme = Theme::current(ui);
    let [red, green, blue, _] = theme.surface.to_srgba_unmultiplied();
    let foreground = if theme.is_dark() { 255.0 } else { 0.0 };
    let [red, green, blue] = [red, green, blue]
        .map(|channel| (f32::from(channel) * 0.55 + foreground * 0.45).round() as u8);
    let color = Color32::from_rgb(red, green, blue);
    ui.painter().with_clip_rect(rect).text(
        rect.left_center() + vec2(12.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, label));
    response
}

/// Paint a link over its own hit target inside a completion row.
/// Example: a group heading can open a More URL without choosing a suggestion.
fn completion_link(ui: &mut Ui, row: &Response, link: CompletionLink<'_>) -> bool {
    let theme = Theme::current(ui);
    let font = ThemeMetrics::current(ui).font(Size::Middle);
    let label = crate::text_metrics::layout_label(ui, link.label, font);
    let x = link.offset.map_or_else(
        || row.rect.right() - 12.0 - label.width,
        |offset| row.rect.left() + 12.0 + offset.max(0.0),
    );
    let rect = Rect::from_center_size(
        pos2(x + label.width * 0.5, row.rect.center().y),
        vec2(label.width, label.galley.size().y),
    )
    .intersect(row.rect);
    let response = ui.interact(rect, row.id.with("completion-link"), Sense::click());
    let ink = if response.hovered() {
        theme.primary.hover
    } else {
        theme.primary.normal
    };
    ui.painter()
        .with_clip_rect(rect)
        .galley(rect.min, label.galley, ink);
    response.widget_info(|| WidgetInfo::labeled(Role::Link, response.enabled(), link.label));
    if response.clicked() {
        ui.ctx().open_url(egui::OpenUrl {
            url: link.href.to_owned(),
            new_tab: true,
        });
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Match a lowercased query against a label. Example: `BERLIN` matches `ber`.
fn label_matches(label: &str, query: &str, ascii_query: bool) -> bool {
    if query.is_empty() {
        return true;
    }
    if ascii_query && label.is_ascii() {
        label
            .as_bytes()
            .windows(query.len())
            .any(|window| window.eq_ignore_ascii_case(query.as_bytes()))
    } else {
        label.to_lowercase().contains(query)
    }
}

/// Keys handled by an open selection list.
#[derive(Default)]
struct OptionKeys {
    /// Move toward the first option.
    up: bool,
    /// Move toward the last option.
    down: bool,
    /// Confirm the highlighted option.
    accept: bool,
    /// Remove the last chip when the search text is empty.
    backspace: bool,
    /// Close the options and keep focus on the control.
    escape: bool,
}

/// Read list movement keys without letting egui move focus to a different widget.
/// Example: ArrowDown changes the selected row inside the same combobox.
fn option_keys(ui: &Ui, id: Id, editing: bool) -> OptionKeys {
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            id,
            EventFilter {
                horizontal_arrows: editing,
                vertical_arrows: true,
                escape: true,
                ..Default::default()
            },
        );
    });
    ui.input_mut(|input| OptionKeys {
        up: input.consume_key(Modifiers::NONE, Key::ArrowUp),
        down: input.consume_key(Modifiers::NONE, Key::ArrowDown),
        accept: input.consume_key(Modifiers::NONE, Key::Enter),
        backspace: input.key_pressed(Key::Backspace),
        escape: input.consume_key(Modifiers::NONE, Key::Escape),
    })
}

/// Find the last enabled chip. Example: Backspace skips a disabled trailing selection.
fn last_removable(choices: &[OptionItem<'_>], selected: &[usize]) -> Option<usize> {
    selected
        .iter()
        .rposition(|index| choices.get(*index).is_some_and(|item| item.enabled))
}

/// Responses of the combined selector, removal controls and optional text editor.
struct SelectField {
    /// Outer box used for popup anchoring and keyboard navigation.
    response: Response,
    /// Chip index to remove after painting this frame.
    removed: Option<usize>,
    /// Whether to clear the entire selection.
    cleared: bool,
    /// The query editor when open and searchable.
    edit: Option<Response>,
}

/// Paint a selector with explicit validation and tag presentation. Example: maxTagCount can render +2.
fn select_field_presented(
    ui: &mut Ui,
    id: Id,
    label: &str,
    choices: &[OptionItem<'_>],
    selected: &[usize],
    options: SelectOptions<'_>,
    multiple: bool,
    open: bool,
    query: Option<&mut String>,
    presentation: SelectPresentation<'_>,
) -> SelectField {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let enabled = options.enabled && ui.is_enabled();
    let (size, variant) = presentation.field_style(ui);
    let mut font = metrics.font(size);
    if let Some(size) = presentation.styles.input_font_size {
        font.size = size;
    }
    let selection = selected
        .first()
        .and_then(|&index| choices.get(index).map(|item| (index, *item)));
    let display = selection.map_or(options.placeholder, |(_, item)| item.label);
    let prefix_width = presentation
        .prefix
        .map_or(0.0, |prefix| prefix.width(ui, &font));
    let suffix_width = presentation
        .suffix
        .map_or(12.0, |suffix| suffix.width(ui, &font));
    let prefix_space = presentation.prefix.map_or(0.0, |_| prefix_width + 8.0);
    let extra_suffix = (suffix_width - 12.0).max(0.0);
    let width = presentation
        .field_width
        .unwrap_or_else(|| {
            if multiple {
                240.0 + prefix_space + extra_suffix
            } else {
                (ui.painter()
                    .layout_no_wrap(display.to_owned(), font.clone(), theme.text)
                    .size()
                    .x
                    + 48.0)
                    .max(120.0)
                    + prefix_space
                    + extra_suffix
            }
        })
        .clamp(44.0, ui.available_width().max(44.0));
    let height = metrics.height(size);
    let chip_height = (height - 8.0).max(12.0);
    let extra_suffix = extra_suffix.min(width - 44.0);
    let content_start = (4.0 + prefix_space).min(width - 40.0 - extra_suffix);
    let content_width = width - content_start - 32.0 - extra_suffix;
    let max_x = content_start + content_width;
    let responsive = multiple && presentation.responsive_tags;
    let query_width = query
        .as_ref()
        .filter(|value| !value.is_empty())
        .map_or(0.0, |value| {
            ui.painter()
                .layout_no_wrap(value.to_string(), font.clone(), theme.text)
                .size()
                .x
                + 6.0
        });
    let max_x_for_tags = if responsive {
        // Leave space for the inline editor. A long query is clipped at the
        // suffix and scrolls within the editor once the summary is all that fits.
        max_x - query_width.min((content_width - 48.0).max(12.0).min(content_width - 4.0))
    } else {
        max_x
    };
    let mut tag_limit = presentation
        .max_tag_count
        .unwrap_or(selected.len())
        .min(selected.len());
    let mut chips = Vec::with_capacity(if responsive { 8 } else { tag_limit + 1 });
    let mut offset = vec2(content_start, 4.0);
    let individually_displayed = selected
        .iter()
        .take(tag_limit)
        .enumerate()
        .filter(|_| multiple)
        .filter_map(|(position, choice)| {
            choices
                .get(*choice)
                .map(|item| (Some(position), item.label, enabled && item.enabled))
        });
    for (position, name, can_remove) in individually_displayed {
        let padding = if can_remove { 27.0 } else { 16.0 };
        let foreground = if can_remove { theme.text } else { theme.muted };
        let mut text = name.to_owned();
        if position.is_some()
            && let Some(limit) = presentation.max_tag_text_length
            && let Some((end, _)) = name.char_indices().nth(limit)
        {
            text.truncate(end);
            text.push_str("...");
        }
        let galley = ui.painter().layout_no_wrap(text, font.clone(), foreground);
        let chip_width = (galley.size().x + padding).min(content_width);
        if offset.x + chip_width > max_x_for_tags {
            if responsive {
                tag_limit = position.unwrap_or(tag_limit);
                break;
            }
            if offset.x > content_start {
                offset.x = content_start;
                offset.y += chip_height + 4.0;
            }
        }
        let rect = Rect::from_min_size(egui::Pos2::ZERO + offset, vec2(chip_width, chip_height));
        chips.push((position, name, can_remove, galley, rect));
        offset.x += chip_width + 4.0;
    }
    let mut hidden = multiple
        .then(|| {
            selected[tag_limit..]
                .iter()
                .filter(|choice| choices.get(**choice).is_some())
                .count()
        })
        .unwrap_or(0);
    let mut overflow_tag = String::new();
    while hidden > 0 {
        overflow_tag = format!("+ {hidden} ...");
        let foreground = if responsive && enabled {
            theme.text
        } else {
            theme.muted
        };
        let galley = ui
            .painter()
            .layout_no_wrap(overflow_tag.clone(), font.clone(), foreground);
        let chip_width = (galley.size().x + 16.0).min(max_x_for_tags - content_start);
        if offset.x + chip_width > max_x_for_tags && offset.x > content_start {
            if responsive {
                // Measure only the visible prefix. A summary that needs more
                // room drops a previously measured tag in constant time.
                let (position, _, _, _, rect) = chips.pop().expect("occupied tag space");
                tag_limit = position.expect("individual tag index");
                offset.x = rect.left();
                hidden += 1;
                continue;
            }
            offset.x = content_start;
            offset.y += chip_height + 4.0;
        }
        let rect = Rect::from_min_size(egui::Pos2::ZERO + offset, vec2(chip_width, chip_height));
        // Resolve the text after the final count because the loop can replace it.
        chips.push((None, "", false, galley, rect));
        offset.x += chip_width + 4.0;
        break;
    }
    // Account for the current query, including IME preedit, before wrapping.
    // The 40-point editing engine may be wider than an empty inline field, so
    // further below its painter and hit testing are clipped at the suffix.
    let has_chips = !chips.is_empty();
    if has_chips && !responsive && query_width > 0.0 && max_x - offset.x < query_width {
        offset.x = content_start;
        offset.y += chip_height + 4.0;
    }
    let (_, rect) = ui.allocate_space(vec2(width, offset.y + chip_height + 4.0));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id.with("trigger"), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, enabled, label));
    if !multiple && let Some((_, item)) = selection {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_value(item.label));
    }
    // A custom popup can contain an editor. Its focus ring belongs to that
    // editor after the user leaves the trigger and the inline search field.
    let popup_focus = open
        && (presentation.popup_render.is_none()
            || ui.memory(|memory| memory.has_focus(id.with("filter"))));
    let focused = enabled && (response.has_focus() || popup_focus);
    let hover = enabled && ui.rect_contains_pointer(rect);
    let accent = match presentation.status {
        InputStatus::Normal => theme.primary,
        InputStatus::Warning => theme.warning,
        InputStatus::Error => theme.error,
    };
    let border = if focused || presentation.status != InputStatus::Normal {
        if hover && !focused {
            accent.hover
        } else {
            accent.normal
        }
    } else if hover {
        accent.hover
    } else {
        theme.border
    };
    let (fill, stroke) = match variant {
        InputVariant::Outlined => (
            (if enabled {
                theme.surface
            } else {
                theme.disabled_fill
            }),
            border,
        ),
        InputVariant::Filled if !enabled => (theme.disabled_fill, theme.border),
        InputVariant::Filled if focused => (theme.surface, border),
        InputVariant::Filled => (
            if presentation.status != InputStatus::Normal {
                if hover {
                    accent.background_hover
                } else {
                    accent.background
                }
            } else if hover {
                theme.hover_fill
            } else {
                theme.disabled_fill
            },
            Color32::TRANSPARENT,
        ),
        InputVariant::Borderless | InputVariant::Underlined => {
            (Color32::TRANSPARENT, Color32::TRANSPARENT)
        }
    };
    let radius = presentation
        .styles
        .field_radius
        .unwrap_or_else(|| metrics.radius(size));
    let radius = crate::layout::CompactItem::current(ui).map_or(radius, |item| item.round(radius));
    if focused && metrics.focus_outline && variant == InputVariant::Outlined {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            radius,
            Stroke::new(2.0, accent.outline),
            StrokeKind::Inside,
        );
    }
    ui.painter().rect(
        rect,
        radius,
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    if variant == InputVariant::Underlined {
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0, border),
        );
    }
    let content_right = (rect.right() - 28.0 - extra_suffix).max(rect.left() + content_start + 8.0);
    if let Some(prefix) = presentation.prefix {
        let left = rect.left() + 12.0;
        let bounds = Rect::from_min_size(
            pos2(left, rect.top() + (height - font.size) / 2.0),
            vec2(prefix_width.min((content_right - left).max(0.0)), font.size),
        );
        prefix.paint(
            ui,
            bounds,
            font.clone(),
            if enabled {
                presentation.styles.prefix_color.unwrap_or(theme.text)
            } else {
                theme.muted
            },
        );
    }
    if !has_chips && query.is_none() {
        let content = Rect::from_min_max(
            pos2(rect.left() + content_start + 8.0, rect.top()),
            pos2(content_right, rect.bottom()),
        );
        if let Some(((index, option), render)) = selection.zip(presentation.label_render) {
            render(
                &ui.painter().with_clip_rect(content),
                content,
                SelectLabelRender {
                    index,
                    option,
                    removable: false,
                },
            );
        } else {
            ui.painter().with_clip_rect(content).text(
                pos2(content.left(), rect.center().y),
                Align2::LEFT_CENTER,
                display,
                font.clone(),
                if selection.is_some() && enabled {
                    theme.text
                } else {
                    theme.muted
                },
            );
        }
    }
    let mut removed = None;
    for (position, name, can_remove, galley, relative_rect) in chips {
        let chip = relative_rect.translate(rect.min.to_vec2());
        ui.painter()
            .rect_filled(chip, metrics.radius(Size::Small), theme.hover_fill);
        let label_rect = Rect::from_min_max(
            pos2(chip.left() + 8.0, chip.top()),
            pos2(
                chip.right() - if can_remove { 19.0 } else { 8.0 },
                chip.bottom(),
            ),
        );
        let render = presentation.tag_render.or(presentation.label_render);
        let painter = ui.painter().with_clip_rect(label_rect);
        if let Some((position, render)) = position.zip(render) {
            let index = selected[position];
            render(
                &painter,
                label_rect,
                SelectLabelRender {
                    index,
                    option: choices[index],
                    removable: can_remove,
                },
            );
        } else {
            let origin = pos2(label_rect.left(), chip.center().y - galley.size().y / 2.0);
            painter.galley(origin, galley, theme.text);
        }
        if let Some(position) = position.filter(|_| can_remove) {
            let button_rect = Rect::from_min_max(pos2(chip.right() - 18.0, chip.top()), chip.max);
            let remove = ui.interact(
                button_rect,
                id.with(("remove", selected[position])),
                Sense::click(),
            );
            remove
                .widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Remove {name}")));
            let color = if remove.hovered() || remove.has_focus() {
                theme.text
            } else {
                theme.secondary_text()
            };
            if let Some(icon) = OfficialIcon::find("close", IconStyle::Outlined) {
                let bounds = Rect::from_center_size(button_rect.center(), Vec2::splat(10.0));
                icon.paint(
                    ui,
                    bounds,
                    IconColors {
                        primary: color,
                        secondary: Color32::TRANSPARENT,
                    },
                );
            }
            if remove.clicked() {
                removed = Some(position);
            }
        } else if position.is_none() {
            let summary = ui.interact(chip, id.with("tag-summary"), Sense::hover());
            summary.widget_info(|| WidgetInfo::labeled(Role::Label, enabled, &overflow_tag));
            if summary.hovered() {
                let labels = selected[tag_limit..]
                    .iter()
                    .filter_map(|choice| choices.get(*choice).map(|item| item.label))
                    .collect::<Vec<_>>()
                    .join("\n");
                crate::tooltip(summary, &labels);
            }
        }
    }
    let suffix = Rect::from_center_size(
        pos2(rect.right() - 16.0, rect.top() + height / 2.0),
        Vec2::splat(12.0),
    );
    let clear = (enabled && options.allow_clear && !selected.is_empty()).then(|| {
        let button = ui.interact(suffix.expand(5.0), id.with("clear"), Sense::click());
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Clear {label}")));
        button
    });
    let clearing = clear
        .as_ref()
        .is_some_and(|button| hover || button.has_focus());
    let (name, style) = if clearing {
        ("close-circle", IconStyle::Filled)
    } else if open && options.show_search {
        ("search", IconStyle::Outlined)
    } else {
        ("down", IconStyle::Outlined)
    };
    if let Some(affix) = presentation.suffix.filter(|_| !clearing) {
        let adjusted_width = suffix_width.min((rect.right() - 10.0 - content_right).max(0.0));
        let bounds = Rect::from_min_size(
            pos2(
                rect.right() - 10.0 - adjusted_width,
                suffix.center().y - font.size / 2.0,
            ),
            vec2(adjusted_width, font.size),
        );
        affix.paint(
            ui,
            bounds,
            font.clone(),
            if enabled {
                presentation.styles.suffix_color.unwrap_or(theme.muted)
            } else {
                theme.muted
            },
        );
    } else if let Some(icon) = OfficialIcon::find(name, style) {
        icon.paint(
            ui,
            suffix,
            IconColors {
                primary: if enabled {
                    presentation.styles.suffix_color.unwrap_or(theme.muted)
                } else {
                    theme.muted
                },
                secondary: Color32::TRANSPARENT,
            },
        );
    }
    let edit = query.map(|query| {
        let left = if has_chips { offset.x } else { content_start };
        let width = (width - left - 28.0 - extra_suffix).max(40.0);
        let editor =
            Rect::from_min_size(rect.min + vec2(left, offset.y - 4.0), vec2(width, height));
        let clip = editor.intersect(Rect::from_min_max(
            rect.min,
            pos2(content_right + 1.0, rect.bottom()),
        ));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(editor));
        child.shrink_clip_rect(clip);
        ConfigProvider::new(theme)
            .show_with_metrics(
                &mut child,
                ThemeMetrics {
                    focus_outline: false,
                    ..metrics
                },
                |ui| {
                    ui.place(
                        editor,
                        Input::new(query)
                            .editor_id(id.with("filter"))
                            .size(size)
                            .variant(InputVariant::Borderless)
                            .compact_text(font.size, if has_chips { 1 } else { 7 })
                            .placeholder(if has_chips { "" } else { display })
                            .width(editor.width())
                            .event_filter(EventFilter {
                                horizontal_arrows: true,
                                vertical_arrows: true,
                                escape: true,
                                ..Default::default()
                            }),
                    )
                    .accessible_name(format!("Search {label}"))
                },
            )
            .inner
    });
    SelectField {
        response,
        removed,
        cleared: clear.is_some_and(|button| button.clicked()),
        edit,
    }
}

/// A completion suggestion with separate display and insertion text.
#[derive(Clone, Copy, Debug)]
pub struct CompletionOption<'a> {
    /// Text shown in the list.
    pub label: &'a str,
    /// Text inserted when selected.
    pub value: &'a str,
    /// Whether it can be selected by pointer or keyboard.
    pub enabled: bool,
}

/// Style overrides for an AutoComplete popup.
#[derive(Clone, Copy, Debug, Default)]
pub struct CompletionPopupStyle {
    /// Outline around the popup surface.
    pub border: Option<Stroke>,
    /// Layer of color behind the suggestion rows.
    pub list_fill: Option<Color32>,
    /// Text color used by enabled choices.
    pub option_color: Option<Color32>,
}

/// Paint a suggestion while retaining its accessible label and selection behavior.
pub type CompletionOptionPainter<'a> = &'a dyn Fn(&egui::Painter, Rect, CompletionOption<'_>);

/// A link inside a suggestion or its group heading.
#[derive(Clone, Copy)]
pub struct CompletionLink<'a> {
    /// Visible link text and accessible name.
    pub label: &'a str,
    /// Destination opened by the host platform.
    pub href: &'a str,
    /// Optional offset from the start of the row content. None places the link on the right.
    pub offset: Option<f32>,
}

/// Search action joined to an AutoComplete editor.
#[derive(Clone, Copy)]
pub struct CompletionSearchButton<'a> {
    /// Accessible name for the magnifier.
    pub label: &'a str,
    /// Use the solid primary appearance of an enterButton.
    pub primary: bool,
    /// Receive the text when the button is activated or Enter submits without an active suggestion.
    pub on_submit: &'a dyn Fn(&str),
}

/// Shared field and popup controls for AutoComplete and Mentions.
#[derive(Clone, Copy)]
pub struct CompletionOptions<'a> {
    /// Text displayed in an empty field.
    pub placeholder: &'a str,
    /// Field and option size. None inherits the provider's size.
    pub size: Option<Size>,
    /// Field validation status.
    pub status: InputStatus,
    /// Field surface treatment. None inherits the provider's variant.
    pub variant: Option<InputVariant>,
    /// Whether the field accepts user edits.
    pub enabled: bool,
    /// Allow clearing non-empty text.
    pub allow_clear: bool,
    /// Static text after the input.
    pub suffix: &'a str,
    /// Text in an empty suggestion popup. None collapses the popup.
    pub not_found: Option<&'a str>,
    /// Highlight the first enabled option upon opening.
    pub default_active_first: bool,
    /// Preview the active option in AutoComplete's input during keyboard navigation.
    pub backfill: bool,
    /// Override filtering. Example: `|query, item| item.value.starts_with(query)`.
    pub filter: Option<&'a dyn Fn(&str, CompletionOption<'_>) -> bool>,
    /// Use the supplied suggestions directly, such as options returned by a remote search.
    pub unfiltered: bool,
    /// Explicit popup width in points.
    pub popup_width: Option<f32>,
    /// Force the AutoComplete popup's visibility, when suggestions exist.
    pub open: Option<bool>,
    /// Receive a change requested by the AutoComplete popup.
    pub on_open_change: Option<&'a dyn Fn(bool)>,
    /// Customize AutoComplete's painted input. Example: `&|input| input.textarea_height(50.0)`.
    pub input: Option<&'a dyn for<'value> Fn(Input<'value>) -> Input<'value>>,
    /// Headings for contiguous AutoComplete options. Keyboard navigation skips the headings.
    pub groups: &'a [SelectGroup<'a>],
    /// Paint a suggestion's custom content inside the existing hit target.
    pub option_render: Option<CompletionOptionPainter<'a>>,
    /// Override the AutoComplete popup's border, list background and option text color.
    pub popup_style: CompletionPopupStyle,
    /// Draw an adjacent control alongside the editor while anchoring the menu to the whole row.
    pub addon_after: Option<&'a dyn Fn(&mut Ui)>,
    /// Include a joined Search button and submit callback.
    pub search_button: Option<CompletionSearchButton<'a>>,
    /// Identify a link for each visible group. Example: heading Libraries has a more link.
    pub group_link: Option<&'a dyn Fn(&str) -> CompletionLink<'a>>,
    /// Identify the inline link inside a visible suggestion, when present.
    pub option_link: Option<&'a dyn Fn(CompletionOption<'_>) -> Option<CompletionLink<'a>>>,
    /// Receive an updated AutoComplete value after typing, clearing, or choosing a different value.
    pub on_change: Option<&'a dyn Fn(&str)>,
    /// Receive user-entered AutoComplete queries. Choosing an option emits no query.
    pub on_search: Option<&'a dyn Fn(&str)>,
    /// Receive the AutoComplete option chosen by pointer or keyboard, including its label and value.
    pub on_select: Option<&'a dyn Fn(CompletionOption<'_>)>,
}

impl Default for CompletionOptions<'_> {
    /// Use an enabled outlined field. Example: typing a partial label displays matches.
    fn default() -> Self {
        Self {
            placeholder: "",
            size: None,
            status: InputStatus::Normal,
            variant: None,
            enabled: true,
            allow_clear: false,
            suffix: "",
            not_found: None,
            default_active_first: true,
            backfill: false,
            filter: None,
            unfiltered: false,
            popup_width: None,
            open: None,
            on_open_change: None,
            input: None,
            groups: &[],
            option_render: None,
            popup_style: CompletionPopupStyle::default(),
            addon_after: None,
            search_button: None,
            group_link: None,
            option_link: None,
            on_change: None,
            on_search: None,
            on_select: None,
        }
    }
}

/// Lay out the Mentions popup around its options. Example: draw a header before calling `menu(ui)`.
pub type MentionsPopupRenderer<'a> = &'a dyn Fn(&mut Ui, &mut dyn FnMut(&mut Ui));

/// Mentions query and insertion settings.
#[derive(Clone, Copy)]
pub struct MentionsOptions<'a> {
    /// Underlying field and popup settings.
    pub field: CompletionOptions<'a>,
    /// Markers that begin a mention. Example: `&["@", "#"]`.
    pub prefixes: &'a [&'a str],
    /// Separator inserted around a completed mention.
    pub split: &'a str,
    /// Fixed visible rows when automatic sizing is disabled.
    pub rows: usize,
    /// Resize the field to its content, with optional row limits.
    pub auto_size: Option<MentionsAutoSize>,
    /// Open the suggestion list above the active marker.
    pub placement_top: bool,
    /// Wrap or replace the suggestion list, loading state, or empty message.
    pub popup_render: Option<MentionsPopupRenderer<'a>>,
    /// Customizes the self-drawn textarea. Example: `&|input| input.width(300.0)`.
    pub input: Option<&'a dyn for<'value> Fn(Input<'value>) -> Input<'value>>,
    /// Icon for the optional clear button. Example: an official close-square icon.
    pub clear_icon: Option<OfficialIcon>,
    /// Run after selecting an option, with the marker that triggered the list.
    pub on_select: Option<&'a dyn Fn(CompletionOption<'_>, &str)>,
    /// Report field geometry after content or the viewport changes it.
    pub on_resize: Option<&'a dyn Fn(Vec2)>,
    /// Accept the current marker and term before opening suggestions.
    pub validate_search: Option<&'a dyn Fn(&str, &str) -> bool>,
    /// Allow reading, selecting and copying the text.
    pub read_only: bool,
    /// Wait for suggestions and display a loading indicator.
    pub loading: bool,
    /// Receive the user's query and active marker for fetching suggestions.
    pub on_search: Option<&'a dyn Fn(&str, &str)>,
}

/// The row bounds of an automatically sized Mentions field.
#[derive(Clone, Copy, Debug)]
pub struct MentionsAutoSize {
    /// Keep at least this many rows visible.
    pub min_rows: usize,
    /// Scroll once the content exceeds this many visible rows. None allows continued growth.
    pub max_rows: Option<usize>,
}

impl Default for MentionsAutoSize {
    /// Size to content starting from one row. Example: two lines grow to two visible rows.
    fn default() -> Self {
        Self {
            min_rows: 1,
            max_rows: None,
        }
    }
}

impl Default for MentionsOptions<'_> {
    /// Use a one-row textarea with @ mentions and space separation.
    fn default() -> Self {
        Self {
            field: CompletionOptions {
                placeholder: "Type @ to mention",
                not_found: Some("Not Found"),
                ..Default::default()
            },
            prefixes: &["@"],
            split: " ",
            rows: 1,
            auto_size: None,
            placement_top: false,
            popup_render: None,
            input: None,
            clear_icon: None,
            on_select: None,
            on_resize: None,
            validate_search: None,
            read_only: false,
            loading: false,
            on_search: None,
        }
    }
}

/// Expand matching options while editing. Example: `auto_complete(ui, "City", &mut text, &["Beijing"])`.
pub fn auto_complete(ui: &mut Ui, label: &str, value: &mut String, items: &[&str]) -> Response {
    completion_input(
        ui,
        label,
        value,
        CompletionOptions::default(),
        None,
        CompletionItems::Text(items),
    )
}

/// Complete a field with independent labels and values. Example: choosing Munich inserts MUC.
pub fn auto_complete_with(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    items: &[CompletionOption<'_>],
    config: CompletionOptions<'_>,
) -> Response {
    completion_input(
        ui,
        label,
        value,
        config,
        None,
        CompletionItems::Options(items),
    )
}

/// Insert an option after the mention marker before the caret. Example: `little@ad` → `little @Ada `.
pub fn mentions(ui: &mut Ui, label: &str, value: &mut String, members: &[&str]) -> Response {
    let config = MentionsOptions::default();
    completion_input(
        ui,
        label,
        value,
        config.field,
        Some(config),
        CompletionItems::Text(members),
    )
}

/// Complete mentions with custom markers and selectable values. Example: `#de` → `#design `.
pub fn mentions_with(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    items: &[CompletionOption<'_>],
    config: MentionsOptions<'_>,
) -> Response {
    completion_input(
        ui,
        label,
        value,
        config.field,
        Some(config),
        CompletionItems::Options(items),
    )
}

/// Extract completed mentions for form validators. Example: `@Ada\n#ui` yields `[("@", "Ada"), ("#", "ui")]`.
pub fn get_mentions<'a>(
    text: &'a str,
    prefixes: &[&str],
    separator: &str,
) -> Vec<(&'a str, &'a str)> {
    let extract = |word: &'a str| {
        let prefix = prefixes
            .iter()
            .find(|prefix| !prefix.is_empty() && word.starts_with(**prefix))?;
        let (marker, value) = word.split_at(prefix.len());
        (!value.is_empty()).then_some((marker, value))
    };
    if separator == " " {
        text.split([' ', '\r', '\n']).filter_map(extract).collect()
    } else {
        text.split(separator).filter_map(extract).collect()
    }
}

/// Source suggestions indexed without copying an unfiltered list.
#[derive(Clone, Copy)]
enum CompletionItems<'a> {
    /// Strings used for both display and selection.
    Text(&'a [&'a str]),
    /// Suggestions with explicit display, selection and disabled state.
    Options(&'a [CompletionOption<'a>]),
}

impl<'a> CompletionItems<'a> {
    /// Count source options. Example: two plain strings yield two rows.
    fn len(self) -> usize {
        match self {
            Self::Text(items) => items.len(),
            Self::Options(items) => items.len(),
        }
    }

    /// Resolve a single source row. Example: a plain string is enabled.
    fn get(self, index: usize) -> CompletionOption<'a> {
        match self {
            Self::Text(items) => CompletionOption {
                label: items[index],
                value: items[index],
                enabled: true,
            },
            Self::Options(items) => items[index],
        }
    }
}

/// Transient text suggestion state for keyboard navigation and dismissal.
#[derive(Clone, Default)]
struct Completion {
    /// Keyboard-highlighted option index.
    active: Option<usize>,
    /// Text that produced the previous suggestions.
    previous: String,
    /// Source byte position distinguishes identical queries occurring on different rows.
    mention_start: Option<usize>,
    /// Most recently dismissed term.
    dismissed: Option<String>,
    /// Whether keyboard input is routed to an open list.
    open: bool,
    /// IME preedit owns navigation and confirmation until the platform commits it.
    composing: bool,
    /// Previous Mentions frame size, when a resize callback is present.
    field_size: Option<Vec2>,
    /// Keyboard preview shown without committing the caller's value.
    backfill: Option<String>,
}

/// Pair an outlined text editor with a painted Ant Design list. Example: Enter chooses Berlin.
fn completion_input<'a>(
    ui: &mut Ui,
    name: &str,
    value: &mut String,
    config: CompletionOptions<'_>,
    mention: Option<MentionsOptions<'_>>,
    input_items: CompletionItems<'a>,
) -> Response {
    let (size, variant) = resolve_picker_style(ui, config.size, config.variant);
    let label = (mention.is_some() || crate::layout::CompactItem::current(ui).is_none())
        .then(|| typography(ui, TextKind::Body, name));
    let id = label.as_ref().map_or_else(
        || ui.auto_id_with(("completion", name)),
        |label| label.id.with("completion"),
    );
    let popup_id = id.with("popup");
    let mut state = ui
        .data(|data| data.get_temp::<Completion>(id))
        .unwrap_or_default();
    let metrics = ThemeMetrics::current(ui);
    let focused = ui.memory(|memory| memory.has_focus(id));
    let enabled = config.enabled && ui.is_enabled();
    let read_only = mention.is_some_and(|config| config.read_only);
    let loading = mention.is_some_and(|config| config.loading);
    let interactive = enabled && !read_only;
    let mut composition_event = false;
    if interactive && focused {
        composition_event = ui.input(|input| {
            let previously_composing = state.composing;
            let mut preedit = false;
            for event in &input.events {
                match event {
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                        state.composing = !text.is_empty();
                        preedit = true;
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
                        state.composing = false;
                    }
                    _ => {}
                }
            }
            previously_composing || preedit
        });
    } else {
        state.composing = false;
    }
    if mention.is_none() && composition_event {
        // The platform owns its candidate navigation. A key event that also reaches
        // egui must not move the composing range or confirm an AutoComplete option.
        ui.input_mut(|input| {
            for key in [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::Enter,
                Key::Escape,
            ] {
                input.consume_key(Modifiers::NONE, key);
            }
        });
    }
    let (up, down, enter, escape) = if interactive && focused && state.open && !composition_event {
        ui.input_mut(|input| {
            (
                input.consume_key(Modifiers::NONE, Key::ArrowUp),
                input.consume_key(Modifiers::NONE, Key::ArrowDown),
                input.consume_key(Modifiers::NONE, Key::Enter),
                input.consume_key(Modifiers::NONE, Key::Escape),
            )
        })
    } else {
        (false, false, false, false)
    };
    let preview_enabled = config.backfill && mention.is_none() && !composition_event;
    if !preview_enabled || !enabled || !focused || escape || state.previous != *value {
        state.backfill = None;
    }
    // The editor can show a keyboard preview without sending it as a change.
    // If the user edits that preview, the editor's value becomes the new query.
    let mut preview = state.backfill.take();
    let mut edit = Input::new(preview.as_mut().unwrap_or(value))
        .placeholder(config.placeholder)
        .variant(variant)
        .status(config.status)
        .suffix(config.suffix)
        .width(270.0);
    if let Some(config) = mention {
        edit = if let Some(bounds) = config.auto_size {
            edit.auto_size(bounds.min_rows, bounds.max_rows)
        } else if config.rows > 1 {
            edit.multiline(config.rows)
        } else {
            // A one-row textarea still accepts newlines and scrolls to its caret.
            edit.auto_size(1, Some(1))
                .textarea_height(metrics.height(size))
        };
    }
    if let Some(customize) = mention.map_or(config.input, |options| options.input) {
        edit = customize(edit);
    }
    if config.allow_clear {
        let label = format!("Clear {name}");
        edit = match mention.and_then(|options| options.clear_icon) {
            Some(icon) => edit.allow_clear_icon(label, icon),
            None => edit.allow_clear(label),
        };
    }
    // The composite owns the editor ID, accessibility label and navigation keys so
    // that a customized editor can still anchor the list and preserve IME focus.
    let search = config.search_button.filter(|_| mention.is_none());
    let edit = edit
        .editor_id(id)
        .enabled(enabled)
        .read_only(read_only)
        .size(size)
        .keep_focus_on_enter(mention.is_none() && (composition_event || search.is_some()))
        .event_filter(EventFilter {
            horizontal_arrows: true,
            vertical_arrows: if mention.is_none() {
                state.open || composition_event
            } else {
                state.open && !composition_event
            },
            escape: state.open || (mention.is_none() && composition_event),
            ..Default::default()
        });
    let edit = if let Some(label) = &label {
        edit.labelled_by(label.id)
    } else {
        edit
    };
    // Keep editing focus when the pointer presses an option in the popup, including for IME.
    let ctx = ui.ctx().clone();
    let pointer_on_popup = state.open
        && ctx
            .pointer_interact_pos()
            .and_then(|point| ctx.layer_id_at(point))
            .is_some_and(|layer| {
                if mention.is_some_and(|options| options.popup_render.is_some()) {
                    is_descendant(
                        &ctx,
                        layer,
                        egui::LayerId::new(egui::Order::Foreground, popup_id),
                    )
                } else {
                    layer.id == popup_id
                }
            });
    let focus_policy = ctx.options(|options| options.input_options.surrender_focus_on);
    if pointer_on_popup {
        ctx.options_mut(|options| {
            options.input_options.surrender_focus_on = egui::SurrenderFocusOn::Never
        });
    }
    let addon = config.addon_after.filter(|_| mention.is_none());
    let (mut response, composite, search_click) = if addon.is_some() || search.is_some() {
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let field = ui.add(edit.joined_right());
            let submit = search.is_some_and(|search| {
                let button = OfficialIcon::find("search", IconStyle::Outlined).map_or_else(
                    || crate::Button::new(search.label),
                    |icon| crate::Button::icon_only(search.label, icon),
                );
                let button = if search.primary {
                    button
                        .color(crate::ButtonColor::Primary)
                        .variant(crate::ButtonVariant::Solid)
                } else {
                    button
                };
                ui.add(
                    button
                        .joined_left()
                        .size(size)
                        .enabled(interactive && !composition_event),
                )
                .clicked()
            });
            if let Some(addon) = addon {
                addon(ui);
            }
            (field, submit)
        });
        (row.inner.0, Some(row.response), row.inner.1)
    } else {
        (ui.add(edit), None, false)
    };
    if label.is_none() {
        response = response.accessible_name(name);
    }
    if mention.is_some() {
        // The text editor uses an immutable buffer for both states. Publish their distinct semantics.
        ctx.accesskit_node_builder(id, |node| {
            if !enabled {
                node.set_disabled();
            }
            if read_only {
                node.set_read_only();
            }
        });
    }
    if let Some(on_resize) = mention.and_then(|config| config.on_resize) {
        let size = response.rect.size();
        if state.field_size.replace(size) != Some(size) {
            on_resize(size);
        }
    }
    if response.changed()
        && let Some(preview) = preview.take()
    {
        *value = preview;
    }
    if pointer_on_popup {
        ctx.options_mut(|options| options.input_options.surrender_focus_on = focus_policy);
    }
    if search_click && !response.has_focus() {
        response.request_focus();
    }
    let range = match mention {
        Some(config) => mention_range(ui, id, value, config),
        None => Some((0..value.len(), "")),
    };
    let word = range
        .as_ref()
        .map_or("", |(range, _)| &value[range.clone()]);
    let mention_start = mention.and_then(|_| range.as_ref().map(|(range, _)| range.start));
    let query_changed = state.previous != word || state.mention_start != mention_start;
    if query_changed {
        state.active = None;
        state.previous = word.to_owned();
        state.mention_start = mention_start;
        state.dismissed = None;
    }
    if interactive {
        if let Some((_, marker)) = range.as_ref()
            && let Some(on_search) = mention.and_then(|mention| mention.on_search)
            && !state.composing
            && (query_changed || composition_event)
            && response.has_focus()
        {
            on_search(&word[marker.len()..], marker);
        } else if mention.is_none() && response.changed() && query_changed {
            // TextEdit applies the IME range to the complete value, including the text
            // before and after it. A selection-only update or identical commit does
            // not change that value and must not emit a second search.
            if let Some(on_change) = config.on_change {
                on_change(word);
            }
            if let Some(on_search) = config.on_search {
                on_search(word);
            }
        }
    }
    if escape {
        state.dismissed = Some(word.to_owned());
    }
    let measuring = interactive && (mention.is_none() || !state.composing) && range.is_some();
    let candidates =
        measuring && (response.has_focus() || mention.is_none() && config.open == Some(true));
    let term = range
        .as_ref()
        .map_or("", |(_, marker)| &word[marker.len()..]);
    // A large unfiltered list stays borrowed. Filtering keeps source indices so that
    // keyboard navigation, the selected value, and the virtual rows use the same mapping.
    let source_count = if candidates && !loading {
        input_items.len()
    } else {
        0
    };
    let groups = if mention.is_none() {
        config.groups
    } else {
        &[]
    };
    let mut rows = SelectRows::new(groups, source_count);
    if source_count != 0 && !config.unfiltered && (!term.is_empty() || config.filter.is_some()) {
        let lowered = term.to_lowercase();
        let ascii = lowered.is_ascii();
        rows.filter(
            |index| {
                let option = input_items.get(index);
                config.filter.map_or_else(
                    || {
                        let text = if mention.is_some() {
                            option.value
                        } else {
                            option.label
                        };
                        label_matches(text, &lowered, ascii)
                    },
                    |filter| filter(term, option),
                )
            },
            |label| config.filter.is_none() && label_matches(label, &lowered, ascii),
            |_| true,
        );
    }
    let count = rows.len();
    let item = |row| match rows.row(row) {
        Some(SelectRow::Option { index, .. }) => Some(input_items.get(index)),
        _ => None,
    };
    let chooseable = |index: &usize| item(*index).is_some_and(|item| item.enabled);
    let current = state.active.filter(chooseable);
    state.active = if up {
        let start = current.unwrap_or(count);
        (0..start)
            .rev()
            .chain((start..count).rev())
            .find(chooseable)
    } else if down {
        let start = current.map_or(0, |index| index + 1);
        (start..count).chain(0..start).find(chooseable)
    } else {
        current.or_else(|| {
            config
                .default_active_first
                .then(|| (0..count).find(chooseable))
                .flatten()
        })
    };
    let mut chosen = if enter && !loading && !search_click {
        state.active
    } else {
        None
    };
    if let Some(search) = search
        && (search_click
            || (!composition_event
                && response.has_focus()
                && chosen.is_none()
                && (enter || ui.input(|input| input.key_pressed(Key::Enter)))))
    {
        (search.on_submit)(word);
    }
    let dismissed = state.dismissed.as_deref() == Some(word);
    let empty = count == 0 && config.not_found.is_some() && candidates && !dismissed && !enter;
    if enter && mention.is_some() && !loading && chosen.is_none() {
        state.dismissed = Some(word.to_owned());
    }
    let requested_open = measuring
        && response.has_focus()
        && !dismissed
        && (!enter || loading)
        && (count != 0 || empty || loading);
    let was_open = state.open;
    state.open = if mention.is_none() {
        config.open.map_or(requested_open, |open| open && count > 0)
    } else {
        requested_open
    };
    if preview_enabled && state.open && !escape {
        if up || down {
            state.backfill = state
                .active
                .and_then(item)
                .map(|item| item.value.to_owned());
            ui.ctx().request_repaint();
        } else {
            state.backfill = preview;
        }
    }
    let anchor = range
        .as_ref()
        .filter(|_| mention.is_some() && state.open)
        .zip(mention)
        .map(|((range, prefix), mention)| {
            mention_anchor(
                ui,
                &response,
                value,
                range.start + prefix.len(),
                size,
                mention,
            )
        });
    let default_width = if config.popup_width.is_none() && mention.is_some() && state.open {
        // Width follows the native compact menu while bounding label measurement
        // independently of the number of suggestions supplied by the caller.
        let limit = count.min(32);
        let maximum = (0..limit)
            .filter_map(item)
            .map(|item| {
                ui.painter()
                    .layout_no_wrap(item.label.to_owned(), metrics.font(size), Color32::WHITE)
                    .size()
                    .x
            })
            .fold(0.0, f32::max);
        (maximum + 24.0).max(100.0) + 8.0
    } else {
        composite.as_ref().unwrap_or(&response).rect.width()
    };
    let width = config
        .popup_width
        .unwrap_or(default_width)
        .max(if mention.is_none() {
            default_width.max(48.0)
        } else {
            48.0
        });
    let max_height = if mention.is_some() { 250.0 } else { 256.0 };
    let popup_style = config.popup_style;
    let popup_anchor = composite.as_ref().unwrap_or(&response);
    Popup::from_response(popup_anchor)
        .anchor(anchor.map_or_else(
            || egui::PopupAnchor::from(popup_anchor),
            egui::PopupAnchor::from,
        ))
        .id(popup_id)
        .open(state.open)
        .align(if mention.is_some_and(|config| config.placement_top) {
            RectAlign::TOP_START
        } else {
            RectAlign::BOTTOM_START
        })
        .gap(4.0)
        .frame(picker_popup_frame(ui).stroke(popup_style.border.unwrap_or(Stroke::NONE)))
        .width(width)
        .show(|ui| {
            let layer = ui.layer_id();
            register(
                ui.ctx(),
                layer,
                Some(response.layer_id),
                PopupType::SelectLike,
            );
            ui.set_width(width - 8.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut contents = |ui: &mut Ui| {
                if loading {
                    crate::spin(ui, "Loading");
                    return;
                }
                if count == 0 {
                    if let Some(text) = config.not_found.filter(|_| empty) {
                        typography(ui, TextKind::Secondary, text);
                    }
                    return;
                }
                let height = metrics.height(if mention.is_some() {
                    size
                } else {
                    Size::Middle
                });
                if mention.is_none() {
                    ui.set_min_height((count as f32 * height).min(max_height));
                }
                let list_background = popup_style
                    .list_fill
                    .map(|color| (ui.painter().add(egui::Shape::Noop), color));
                let list_top = ui.next_widget_position();
                let list_id = id.with("options");
                if query_changed {
                    ui.data_mut(|data| data.insert_temp(list_id.with("drag-offset"), 0.0));
                }
                if (up || down)
                    && let Some(index) = state.active
                {
                    let offset = ((index as f32 + 0.5) * height - max_height * 0.5)
                        .clamp(0.0, (count as f32 * height - max_height).max(0.0));
                    ui.data_mut(|data| data.insert_temp(list_id.with("drag-offset"), offset));
                }
                picker_scroll_with(ui, list_id, max_height, |area, ui| {
                    area.show_rows(ui, height, count, |ui, viewport| {
                        for index in viewport {
                            let grouped = match rows.row(index) {
                                Some(SelectRow::Group(label)) => {
                                    let row = paint_select_group(ui, label, height);
                                    if let Some(link) = config.group_link {
                                        completion_link(ui, &row, link(label));
                                    }
                                    continue;
                                }
                                Some(SelectRow::Option { grouped, .. }) => grouped,
                                _ => continue,
                            };
                            let Some(choice) = item(index) else {
                                continue;
                            };
                            let theme = Theme::current(ui);
                            let render = |painter: &egui::Painter, rect: Rect| {
                                if let Some(render) = config.option_render {
                                    render(painter, rect, choice);
                                } else {
                                    painter.text(
                                        rect.left_center(),
                                        Align2::LEFT_CENTER,
                                        choice.label,
                                        metrics.font(Size::Middle),
                                        if choice.enabled {
                                            popup_style.option_color.unwrap_or(theme.text)
                                        } else {
                                            theme.muted
                                        },
                                    );
                                }
                            };
                            let row = paint_picker_option(
                                ui,
                                PickerOption {
                                    label: choice.label,
                                    text: None,
                                    selected: false,
                                    active: Some(index) == state.active,
                                    enabled: choice.enabled,
                                    size: vec2(ui.available_width(), height),
                                    padding: if grouped { 16.0 } else { 12.0 },
                                    role: Role::ListBoxOption,
                                    suffix: None,
                                },
                                true,
                                None,
                                None,
                                false,
                                (config.option_render.is_some()
                                    || popup_style.option_color.is_some())
                                .then_some(&render as PickerOptionContent<'_>),
                            );
                            let link_clicked = choice.enabled
                                && config
                                    .option_link
                                    .and_then(|link| link(choice))
                                    .is_some_and(|link| completion_link(ui, &row, link));
                            if (row.clicked() || link_clicked) && !composition_event {
                                chosen = Some(index);
                            }
                        }
                    })
                });
                if let Some((shape, color)) = list_background {
                    let rect = Rect::from_min_size(
                        list_top,
                        vec2(width - 8.0, (count as f32 * height).min(max_height)),
                    );
                    ui.painter()
                        .set(shape, egui::Shape::rect_filled(rect, 0.0, color));
                }
            };
            if let Some(render) = mention.and_then(|options| options.popup_render) {
                // Calling the menu twice would register duplicate row IDs and hit targets.
                let mut menu = Some(contents);
                let ctx = ui.ctx().clone();
                scoped_parent(&ctx, layer, || {
                    render(ui, &mut |ui| {
                        if let Some(menu) = menu.take() {
                            ui.scope(menu);
                        }
                    });
                });
            } else {
                contents(ui);
            }
        });
    if mention.is_none()
        && let Some(on_open_change) = config.on_open_change
    {
        let requested = requested_open && chosen.is_none();
        let notify = if let Some(controlled) = config.open {
            (escape
                || enter
                || chosen.is_some()
                || response.lost_focus()
                || response.changed()
                || response.gained_focus())
                && requested != controlled
        } else {
            requested != was_open
        };
        if notify {
            on_open_change(requested);
            ui.ctx().request_repaint();
        }
    }
    if let Some(choice) = chosen.and_then(item)
        && let Some((range, prefix)) = range
    {
        let caret = if let Some(mention) = mention {
            let caret = insert_mention(value, range, prefix, choice.value, mention.split);
            if let Some(on_change) = config.on_change {
                on_change(value);
            }
            if let Some(on_select) = mention.on_select {
                on_select(choice, prefix);
            }
            caret
        } else {
            if value != choice.value {
                value.replace_range(range, choice.value);
                if let Some(on_change) = config.on_change {
                    on_change(value);
                }
            }
            if let Some(on_select) = config.on_select {
                on_select(choice);
            }
            // The selection changes the value without issuing a new query. Store it
            // now so the following frame preserves dismissal until the user edits.
            state.previous.clone_from(value);
            choice.value.chars().count()
        };
        let mut edit_state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        edit_state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(caret),
            )));
        edit_state.store(ui.ctx(), id);
        if !response.has_focus() {
            response.request_focus();
        }
        state.dismissed = Some(if mention.is_some() {
            String::new()
        } else {
            value.clone()
        });
        state.open = mention.is_none() && config.open == Some(true);
        state.backfill = None;
        response.mark_changed();
        ui.ctx().request_repaint();
    } else if mention.is_some()
        && response.changed()
        && let Some(on_change) = config.on_change
    {
        on_change(value);
    }
    ui.data_mut(|data| data.insert_temp(id, state));
    response
}

/// Anchor the popup in the marker's wrapped row. Example: a mention on line 2 opens near line 2.
fn mention_anchor(
    ui: &Ui,
    field: &Response,
    text: &str,
    prefix_end: usize,
    size: Size,
    config: MentionsOptions<'_>,
) -> Rect {
    let metrics = ThemeMetrics::current(ui);
    let theme = Theme::current(ui);
    let tokens = crate::ComponentTokens::current(ui)
        .input
        .unwrap_or_default();
    let padding = f32::from(
        tokens
            .padding_inline
            .unwrap_or(if size == Size::Small { 7 } else { 11 })
            .min(127),
    );
    let clear_width = if config.field.allow_clear { 24.0 } else { 0.0 };
    let font = metrics.font(size);
    let automatic = config.auto_size.is_some() || config.rows <= 1;
    let line_height = automatic.then(|| (font.size * 22.0 / 14.0).round());
    let top_padding = line_height.map_or(5.0, |height| {
        ((metrics.height(size) - height) * 0.5).max(1.0).round()
    });
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (field.rect.width() - 2.0 * padding - clear_width).max(1.0);
    let mut format = egui::text::TextFormat::simple(font, theme.text);
    format.line_height = line_height;
    job.append(text, 0.0, format);
    let galley = ui.painter().layout_job(job);
    let marker =
        galley.pos_from_cursor(egui::text::CCursor::new(text[..prefix_end].chars().count()));
    let transform = ui
        .ctx()
        .layer_transform_to_global(field.layer_id)
        .unwrap_or_default();
    let mut position =
        field.rect.left_top() + vec2(padding + marker.left(), top_padding + marker.top());
    // Translate from the editor's actual caret to the marker, preserving the
    // vertical scroll offset when the textarea reaches its maximum height.
    if let Some(cursor) =
        TextEdit::load_state(ui.ctx(), field.id).and_then(|state| state.cursor.char_range())
        && let Some(ime) = ui.output(|output| output.ime)
        && (transform * field.rect).intersects(ime.rect)
    {
        let primary = galley.pos_from_cursor(cursor.primary);
        let caret = transform.inverse() * ime.cursor_rect;
        position = caret.left_top() + (marker.left_top() - primary.left_top());
    }
    let left = position.x.clamp(
        field.rect.left() + padding,
        (field.rect.right() - padding).max(field.rect.left() + padding),
    );
    let top = position.y.clamp(field.rect.top(), field.rect.bottom());
    let bottom = (position.y + marker.height()).clamp(top, field.rect.bottom());
    transform * Rect::from_min_max(pos2(left, top), pos2(left, bottom))
}

/// Locate the final configured marker before the caret. Example: `Hi #des|` → `#des`.
fn mention_range<'a>(
    ui: &Ui,
    editor: Id,
    value: &str,
    config: MentionsOptions<'a>,
) -> Option<(std::ops::Range<usize>, &'a str)> {
    let cursor = TextEdit::load_state(ui.ctx(), editor).and_then(|state| state.cursor.char_range());
    let caret = cursor.map_or(value.len(), |range| {
        value
            .char_indices()
            .nth(range.sorted_cursors()[0].index.0)
            .map_or(value.len(), |(index, _)| index)
    });
    let (start, prefix) = config
        .prefixes
        .iter()
        .copied()
        .filter(|prefix| !prefix.is_empty())
        .filter_map(|prefix| value[..caret].rfind(prefix).map(|start| (start, prefix)))
        .max_by_key(|(start, prefix)| (*start, prefix.len()))?;
    let term = &value[start + prefix.len()..caret];
    let valid = config.validate_search.map_or_else(
        || config.split.is_empty() || !term.contains(config.split),
        |validate| validate(prefix, term),
    );
    valid.then_some((start..caret, prefix))
}

/// Complete a mention without duplicating its matching suffix. Example: `little@li|test` + light → `little @light test`.
fn insert_mention(
    value: &mut String,
    range: std::ops::Range<usize>,
    marker: &str,
    member: &str,
    split: &str,
) -> usize {
    let query_len = value[range.start + marker.len()..range.end].chars().count();
    let suffix = &value[range.end..];
    let overlap = suffix
        .chars()
        .zip(member.chars().skip(query_len))
        .take_while(|(existing, selected)| {
            !existing.is_whitespace() && existing.to_lowercase().eq(selected.to_lowercase())
        })
        .map(|(existing, _)| existing.len_utf8())
        .sum::<usize>();
    let prefix = &value[..range.start];
    // Replace one separator next to the mention, preserving intentional repeats.
    let prefix = prefix.strip_suffix(split).unwrap_or(prefix);
    let suffix = value[range.end + overlap..]
        .strip_prefix(split)
        .unwrap_or(&value[range.end + overlap..]);
    let mut completed = String::with_capacity(
        prefix.len() + marker.len() + member.len() + suffix.len() + split.len() * 2,
    );
    completed.push_str(prefix);
    if !prefix.is_empty() {
        completed.push_str(split);
    }
    completed.push_str(marker);
    completed.push_str(member);
    completed.push_str(split);
    let caret = completed.chars().count();
    completed.push_str(suffix);
    *value = completed;
    caret
}

/// A nested item shared by Cascader and TreeSelect.
#[derive(Clone, Copy, Debug)]
pub struct Branch<'a> {
    /// Label for this node.
    pub label: &'a str,
    /// Child items shown when the node is expanded.
    pub children: &'a [Branch<'a>],
}

/// Interaction and presentation settings for single-path Cascader.
#[derive(Clone, Copy)]
pub struct CascaderOptions<'a> {
    /// Text for the trigger before a path is selected.
    pub placeholder: Option<&'a str>,
    /// Render a custom clickable trigger for a single-value popup.
    pub trigger: Option<&'a dyn Fn(&mut Ui, &str) -> Response>,
    /// Render a single-value field with access to the actual selected path, or an empty slice.
    pub display_render: Option<&'a dyn Fn(&mut Ui, &[usize], &str) -> Response>,
    /// Provide visible option text by path while keeping canonical labels in search and accessibility.
    pub option_label: Option<&'a dyn Fn(&[usize], &str) -> String>,
    /// Show a clear action when a path is selected.
    pub allow_clear: bool,
    /// Disable trigger and list interaction.
    pub enabled: bool,
    /// Commit an intermediate branch when clicked or confirmed.
    pub change_on_select: bool,
    /// Preview child columns when the pointer hovers over a branch.
    pub expand_on_hover: bool,
    /// Resolve selectable nodes by index path. Example: `[0, 2]` can disable a child.
    pub node_enabled: Option<&'a dyn Fn(&[usize]) -> bool>,
    /// Text shown when a column has no options.
    pub not_found: &'a str,
    /// Show an inline filter and matching full paths.
    pub show_search: bool,
    /// Maximum displayed search results. None allows every match.
    pub search_limit: Option<usize>,
    /// Override matching for a path. Example: inspect only the last label.
    pub search_filter: Option<&'a dyn Fn(&str, &[&str]) -> bool>,
    /// Receive changes to the inline search field.
    pub on_search: Option<&'a dyn Fn(&str)>,
    /// Explicit width of each option column. None fits labels from that column.
    pub column_width: Option<f32>,
    /// Field size, variant, validation and popup positioning.
    pub presentation: SelectPresentation<'a>,
    /// Checked paths represented by the field tags in multiple mode.
    pub checked_strategy: TreeCheckedStrategy,
    /// Caller-managed lazy loading for empty branches.
    pub loading: Option<BranchLoading<'a>>,
}

impl Default for CascaderOptions<'_> {
    /// Use click disclosure and leaf-only selection. Example: clicking a branch opens its children.
    fn default() -> Self {
        Self {
            placeholder: None,
            trigger: None,
            display_render: None,
            option_label: None,
            allow_clear: false,
            enabled: true,
            change_on_select: false,
            expand_on_hover: false,
            node_enabled: None,
            not_found: "No matching options",
            show_search: false,
            search_limit: Some(50),
            search_filter: None,
            on_search: None,
            column_width: None,
            presentation: SelectPresentation::default(),
            checked_strategy: TreeCheckedStrategy::ShowParent,
            loading: None,
        }
    }
}

/// Select a path across successive columns. Example: `cascader(ui, id, "Region", &branches, &mut path)`.
pub fn cascader(
    ui: &mut Ui,
    id: Id,
    label: &str,
    branches: &[Branch<'_>],
    path: &mut Vec<usize>,
) -> Response {
    cascader_with(ui, id, label, branches, path, CascaderOptions::default())
}

/// Select a controlled path with optional hover disclosure and branch selection.
/// Example: `change_on_select` commits Europe while its countries remain visible.
pub fn cascader_with(
    ui: &mut Ui,
    id: Id,
    label: &str,
    branches: &[Branch<'_>],
    path: &mut Vec<usize>,
    config: CascaderOptions<'_>,
) -> Response {
    show_cascader(ui, id, label, branches, path, None, config, false)
}

/// Select associated paths with linked checkboxes. Example: checking a parent checks its enabled leaves.
pub fn cascader_multiple(
    ui: &mut Ui,
    id: Id,
    label: &str,
    branches: &[Branch<'_>],
    checked: &mut BTreeSet<Vec<usize>>,
    config: CascaderOptions<'_>,
) -> Response {
    show_cascader(
        ui,
        id,
        label,
        branches,
        &mut Vec::new(),
        Some(checked),
        config,
        false,
    )
}

/// Embed Cascader columns in the current layout. Example: choosing a leaf keeps its path visible.
pub fn cascader_panel(
    ui: &mut Ui,
    id: Id,
    label: &str,
    branches: &[Branch<'_>],
    path: &mut Vec<usize>,
    config: CascaderOptions<'_>,
) -> Response {
    show_cascader(ui, id, label, branches, path, None, config, true)
}

/// Embed linked Cascader checkboxes. Example: checking a parent checks its enabled children.
pub fn cascader_panel_multiple(
    ui: &mut Ui,
    id: Id,
    label: &str,
    branches: &[Branch<'_>],
    checked: &mut BTreeSet<Vec<usize>>,
    config: CascaderOptions<'_>,
) -> Response {
    show_cascader(
        ui,
        id,
        label,
        branches,
        &mut Vec::new(),
        Some(checked),
        config,
        true,
    )
}

/// Draw either a single-path or linked-check Cascader with the same keyboard and popup layout.
fn show_cascader(
    ui: &mut Ui,
    id: Id,
    label: &str,
    branches: &[Branch<'_>],
    path: &mut Vec<usize>,
    mut checked: Option<&mut BTreeSet<Vec<usize>>>,
    mut config: CascaderOptions<'_>,
    panel: bool,
) -> Response {
    if panel || (config.trigger.is_some() || config.display_render.is_some()) && checked.is_none() {
        config.show_search = false;
    }
    let (size, variant) = config.presentation.field_style(ui);
    use checkable_tree::{LinkedChecks, change_check, row_check};
    let state_id = id.with(if panel { "panel-draft" } else { "draft" });
    let popup_id = id.with("popup");
    let filter_id = id.with("filter");
    let search_id = id.with("cascade-search");
    let mut draft = ui
        .data(|data| data.get_temp::<Vec<usize>>(state_id))
        .unwrap_or_else(|| path.clone());
    let panel_value_changed = if panel && checked.is_none() {
        let changed_id = id.with("panel-value");
        let changed = ui.data_mut(|data| {
            let changed = data.get_temp::<Vec<usize>>(changed_id).as_ref() != Some(path);
            if changed {
                data.insert_temp(changed_id, path.clone());
            }
            changed
        });
        if changed {
            draft.clone_from(path);
        }
        changed
    } else {
        false
    };
    let display = if panel {
        String::new()
    } else {
        branch_labels(branches, path)
    };
    let enabled = config.enabled && ui.is_enabled();
    let was_open = Popup::is_id_open(ui.ctx(), popup_id);
    let open = panel || was_open;
    let multiple = checked.is_some();
    let flags = |path: &[usize]| {
        if cascade_node_enabled(config, path) {
            TreeNodeCheckState::Enabled
        } else {
            TreeNodeCheckState::Disabled
        }
    };
    let check_config = TreeCheckConfig {
        node_state: config
            .node_enabled
            .map(|_| &flags as &dyn Fn(&[usize]) -> TreeNodeCheckState),
        ..Default::default()
    };
    let mut linked = checked
        .as_deref()
        .map(|values| LinkedChecks::new(branches, values, check_config));
    let tags = linked
        .as_ref()
        .filter(|_| !panel)
        .map(|linked| linked.tags(branches, config.checked_strategy))
        .unwrap_or_default();
    let mut search = if open && config.show_search {
        ui.data_mut(|data| data.remove_temp::<String>(search_id))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let filter_keys = (open && config.show_search && ui.memory(|m| m.has_focus(filter_id)))
        .then(|| option_keys(ui, filter_id, true))
        .unwrap_or_default();
    let placeholder = config.placeholder.unwrap_or(label);
    // A press on an unavailable search result still belongs to the popup.
    // Keep the filter focused so the next navigation key reaches the results.
    let ctx = ui.ctx().clone();
    let popup_press = open
        && !search.trim().is_empty()
        && ctx
            .pointer_interact_pos()
            .and_then(|position| ctx.layer_id_at(position))
            .is_some_and(|layer| layer.id == popup_id);
    let previous_focus_policy = ctx.options(|options| options.input_options.surrender_focus_on);
    if popup_press {
        ctx.options_mut(|options| {
            options.input_options.surrender_focus_on = egui::SurrenderFocusOn::Never;
        });
    }
    let (mut response, cleared, edited, removed) = if panel {
        let response = ui.interact(
            Rect::from_min_size(ui.next_widget_position(), vec2(1.0, 1.0)),
            id.with("panel-focus"),
            if enabled && !branches.is_empty() {
                Sense::focusable_noninteractive()
            } else {
                Sense::hover()
            },
        );
        response.widget_info(|| WidgetInfo::labeled(Role::ListBox, enabled, label));
        (response, false, false, None)
    } else if let Some(render) = config.display_render.filter(|_| !multiple) {
        let response = ui
            .add_enabled_ui(enabled, |ui| render(ui, path, &display))
            .inner;
        (response, false, false, None)
    } else if let Some(trigger) = config.trigger.filter(|_| !multiple) {
        let response = ui.add_enabled_ui(enabled, |ui| trigger(ui, &display)).inner;
        (response, false, false, None)
    } else if multiple
        || config.show_search
        || size != Size::Middle
        || config.presentation.custom_field()
        || variant != InputVariant::Outlined
    {
        let choices = if multiple {
            tags.iter()
                .map(|tag| OptionItem {
                    label: tag.label,
                    enabled: tag.state == TreeNodeCheckState::Enabled,
                })
                .collect::<Vec<_>>()
        } else {
            vec![OptionItem {
                label: &display,
                enabled: true,
            }]
        };
        let selected = if multiple || !display.is_empty() {
            (0..choices.len()).collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let field = select_field_presented(
            ui,
            id,
            label,
            &choices,
            &selected,
            SelectOptions {
                placeholder,
                show_search: config.show_search,
                allow_clear: config.allow_clear,
                enabled,
                ..Default::default()
            },
            multiple,
            open,
            (open && config.show_search).then_some(&mut search),
            config.presentation,
        );
        (
            field.response,
            field.cleared,
            field.edit.as_ref().is_some_and(Response::changed),
            field.removed,
        )
    } else {
        let clear = (config.allow_clear && !path.is_empty()).then(|| format!("Clear {label}"));
        let (response, cleared) = picker_trigger(
            ui,
            if display.is_empty() {
                placeholder
            } else {
                &display
            },
            display.is_empty(),
            "down",
            enabled,
            clear.as_deref(),
        );
        (response, cleared, false, None)
    };
    if popup_press {
        ctx.options_mut(|options| {
            options.input_options.surrender_focus_on = previous_focus_policy;
        });
    }
    if edited && let Some(on_search) = config.on_search {
        on_search(&search);
    }
    if let Some(values) = checked.as_deref_mut() {
        if let Some(tag) = removed.and_then(|index| tags.get(index))
            && change_check(branches, &tag.path, values, false, check_config)
        {
            response.mark_changed();
            linked = Some(LinkedChecks::new(branches, values, check_config));
            if open && config.show_search && !ui.memory(|memory| memory.has_focus(filter_id)) {
                ui.memory_mut(|memory| memory.request_focus(filter_id));
            }
        }
        if cleared {
            values.clear();
            response.mark_changed();
        }
    }
    if !panel && (cleared || !enabled) {
        Popup::close_id(ui.ctx(), popup_id);
        if cleared && !path.is_empty() {
            path.clear();
            draft.clear();
            response.mark_changed();
            response.request_focus();
        }
    }
    let keys = if enabled && response.has_focus() && !cleared {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                response.id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                    ..Default::default()
                },
            );
        });
        ui.input_mut(|input| {
            [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::Enter,
                Key::Escape,
            ]
            .map(|key| input.consume_key(Modifiers::NONE, key))
        })
    } else {
        [false; 6]
    };
    let [mut up, mut down, left, right, mut enter, escape] = keys;
    up |= filter_keys.up;
    down |= filter_keys.down;
    enter |= filter_keys.accept;
    if !panel && enabled && !cleared && !open && (response.clicked() || up || down || enter) {
        draft.clone_from(path);
        Popup::open_id(ui.ctx(), popup_id);
        if config.show_search {
            ui.memory_mut(|memory| memory.request_focus(filter_id));
            ui.ctx().request_repaint();
        } else if !response.has_focus() {
            response.request_focus();
        }
    } else if !panel && open && ((response.clicked() && !enter) || escape || filter_keys.escape) {
        Popup::close_id(ui.ctx(), popup_id);
        if filter_keys.escape && !response.has_focus() {
            response.request_focus();
        }
    }
    let query = search.trim();
    let mut columns = cascade_columns(branches, &mut draft);
    let moved = up || down || left || right;
    if query.is_empty() && (panel || Popup::is_id_open(ui.ctx(), popup_id)) && (moved || enter) {
        let branch = draft
            .last()
            .copied()
            .and_then(|index| columns[draft.len() - 1].get(index));
        let lazy = branch.map_or(BranchLoadState::Ready, |branch| {
            branch_load_state(config.loading, &draft, !branch.children.is_empty())
        });
        if up || down {
            let depth = draft.len().saturating_sub(1);
            let count = columns[depth].len();
            let previous = draft.last().copied();
            let parent = &draft[..depth];
            if let Some(index) = cascade_next(config, parent, count, previous, up) {
                draft.truncate(depth);
                draft.push(index);
            }
        } else if (right || enter)
            && lazy != BranchLoadState::Ready
            && cascade_node_enabled(config, &draft)
        {
            if lazy == BranchLoadState::Unloaded
                && let Some(loading) = config.loading
            {
                (loading.request)(&draft);
                ui.ctx().request_repaint();
            }
            if enter && config.change_on_select && !multiple && *path != draft {
                path.clone_from(&draft);
                response.mark_changed();
            }
        } else if right && let Some(branch) = branch {
            if cascade_node_enabled(config, &draft)
                && let Some(index) =
                    cascade_next(config, &draft, branch.children.len(), None, false)
            {
                draft.push(index);
            }
        } else if left && draft.len() > 1 {
            draft.pop();
        } else if left && !panel {
            Popup::close_id(ui.ctx(), popup_id);
        } else if enter
            && open
            && branch.is_some()
            && let Some(values) = checked.as_deref_mut()
        {
            let check = row_check(&draft, linked.as_ref(), values, check_config);
            if change_check(branches, &draft, values, !check.full, check_config) {
                response.mark_changed();
                linked = Some(LinkedChecks::new(branches, values, check_config));
            }
        } else if enter
            && open
            && branch.is_some_and(|branch| branch.children.is_empty() || config.change_on_select)
            && cascade_node_enabled(config, &draft)
        {
            if *path != draft {
                path.clone_from(&draft);
                response.mark_changed();
            }
            if !panel && branch.is_some_and(|branch| branch.children.is_empty()) {
                Popup::close_id(ui.ctx(), popup_id);
            }
        }
        columns = cascade_columns(branches, &mut draft);
    }
    let open = panel || Popup::is_id_open(ui.ctx(), popup_id);
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        if !panel {
            node.set_expanded(open);
        }
    });
    if !open {
        ui.data_mut(|data| data.insert_temp(state_id, draft));
        return response;
    }
    if !query.is_empty() {
        show_cascade_search(
            ui,
            id,
            &mut response,
            branches,
            path,
            checked,
            check_config,
            linked.as_ref(),
            config,
            &mut search,
            edited,
            up,
            down,
            enter,
        );
        ui.data_mut(|data| data.insert_temp(search_id, search));
        return response;
    }
    let maximum_width = (ui.ctx().content_rect().width() / columns.len() as f32).max(40.0);
    let font = ThemeMetrics::current(ui).font(size);
    let widths = columns
        .iter()
        .enumerate()
        .map(|(depth, items)| {
            if let Some(width) = config.column_width {
                return width.clamp(40.0, maximum_width);
            }
            // Measure a bounded set of labels before drawing the virtual column.
            // Include the current option even when it is beyond those leading rows.
            let active = draft
                .get(depth)
                .and_then(|&index| items.get(index).map(|item| (index, item)));
            let mut candidate = draft[..depth].to_vec();
            candidate.push(0);
            items
                .iter()
                .enumerate()
                .take(32)
                .chain(active)
                .map(|(index, item)| {
                    candidate[depth] = index;
                    let label = config
                        .option_label
                        .map(|render| render(&candidate, item.label));
                    let mut job = egui::text::LayoutJob::default();
                    let mut format = egui::text::TextFormat::simple(font.clone(), Color32::WHITE);
                    // Reserve space for the active row's semibold label too.
                    format.coords.push("wght", 600.0);
                    job.append(label.as_deref().unwrap_or(item.label), 0.0, format);
                    let text = ui.painter().layout_job(job);
                    text.size().x
                        + if item.children.is_empty() { 32.0 } else { 48.0 }
                        + if multiple { 24.0 } else { 0.0 }
                })
                .fold(111.0, f32::max)
                .min(maximum_width)
        })
        .collect::<Vec<_>>();
    let popup_width = widths.iter().sum();
    let column_path = draft.clone();
    let row_height = ThemeMetrics::current(ui).height(size);
    let viewport_height = if panel {
        let largest_column = columns
            .iter()
            .map(|items| items.len())
            .max()
            .unwrap_or_default();
        (largest_column.max(1) as f32 * row_height)
            .min(config.presentation.list_height.max(row_height))
    } else {
        172.0
    };
    let popup_anchor = response.clone();
    let contents = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal_top(|ui| {
            let column_count = columns.len();
            for (depth, (options, column_width)) in columns.into_iter().zip(widths).enumerate() {
                let column = egui::Frame::new().inner_margin(4).show(ui, |ui| {
                    ui.vertical(|ui| {
                        let row_width = column_width - 8.0;
                        ui.set_width(row_width);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let height = row_height;
                        let row_count = options.len();
                        let column_id = id.with(("column", depth));
                        if (moved || panel_value_changed || !panel && !was_open)
                            && let Some(&index) = draft.get(depth)
                        {
                            let offset = ((index as f32 + 0.5) * height - viewport_height * 0.5)
                                .clamp(0.0, (row_count as f32 * height - viewport_height).max(0.0));
                            ui.data_mut(|data| {
                                data.insert_temp(column_id.with("drag-offset"), offset)
                            });
                        }
                        if panel {
                            ui.set_height(viewport_height);
                        }
                        picker_scroll_with(ui, column_id, viewport_height, |area, ui| {
                            area.show_rows(ui, height, row_count, |ui, rows| {
                                // A hover can update the draft before the old child column draws.
                                let mut candidate = column_path[..depth].to_vec();
                                candidate.push(0);
                                for index in rows {
                                    let option = &options[index];
                                    candidate[depth] = index;
                                    let selected = draft.get(depth) == Some(&index);
                                    let lazy = branch_load_state(
                                        config.loading,
                                        &candidate,
                                        !option.children.is_empty(),
                                    );
                                    let leaf = option.children.is_empty()
                                        && lazy == BranchLoadState::Ready;
                                    let node_enabled =
                                        enabled && cascade_node_enabled(config, &candidate);
                                    let item = ui
                                        .horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 0.0;
                                            let mut label_width = row_width;
                                            if let Some(values) = checked.as_deref_mut() {
                                                let check = row_check(
                                                    &candidate,
                                                    linked.as_ref(),
                                                    values,
                                                    check_config,
                                                );
                                                let mut full = check.full;
                                                let checkbox = ui
                                                    .add_enabled_ui(
                                                        node_enabled
                                                            && lazy == BranchLoadState::Ready,
                                                        |ui| {
                                                            crate::checkbox_mixed(
                                                                ui,
                                                                "",
                                                                &mut full,
                                                                check.partial,
                                                            )
                                                            .accessible_name(format!(
                                                                "Check {}",
                                                                option.label
                                                            ))
                                                        },
                                                    )
                                                    .inner;
                                                label_width -= checkbox.rect.width();
                                                if checkbox.changed()
                                                    && change_check(
                                                        branches,
                                                        &candidate,
                                                        values,
                                                        full,
                                                        check_config,
                                                    )
                                                {
                                                    response.mark_changed();
                                                    if !leaf {
                                                        draft.clone_from(&candidate);
                                                    }
                                                    ui.ctx().request_repaint();
                                                }
                                            }
                                            let display_label = config
                                                .option_label
                                                .map(|render| render(&candidate, option.label));
                                            let response = picker_option_colored(
                                                ui,
                                                PickerOption {
                                                    label: option.label,
                                                    text: display_label.as_deref(),
                                                    selected,
                                                    active: false,
                                                    enabled: node_enabled,
                                                    size: vec2(label_width, height),
                                                    padding: 12.0,
                                                    role: Role::ListBoxOption,
                                                    suffix: (!leaf
                                                        && lazy != BranchLoadState::Loading)
                                                        .then_some("right"),
                                                },
                                                true,
                                                config.presentation.styles.option_color,
                                            );
                                            if lazy == BranchLoadState::Loading {
                                                let center = pos2(
                                                    response.rect.right() - 14.0,
                                                    response.rect.center().y,
                                                );
                                                loading_branch_icon(
                                                    ui,
                                                    Rect::from_center_size(
                                                        center,
                                                        Vec2::splat(14.0),
                                                    ),
                                                );
                                                ui.ctx().accesskit_node_builder(
                                                    response.id,
                                                    |node| {
                                                        node.set_description("Loading children");
                                                    },
                                                );
                                            }
                                            response
                                        })
                                        .inner;
                                    if node_enabled
                                        && (item.clicked()
                                            || (config.expand_on_hover
                                                && !leaf
                                                && !selected
                                                && item.hovered()))
                                    {
                                        draft.truncate(depth);
                                        draft.push(index);
                                        if lazy == BranchLoadState::Unloaded
                                            && let Some(loading) = config.loading
                                        {
                                            (loading.request)(&candidate);
                                        }
                                        if !multiple
                                            && item.clicked()
                                            && (leaf || config.change_on_select)
                                        {
                                            if *path != draft {
                                                path.clone_from(&draft);
                                                response.mark_changed();
                                            }
                                            if leaf && !panel {
                                                ui.close();
                                            }
                                        }
                                        if item.clicked()
                                            && leaf
                                            && let Some(values) = checked.as_deref_mut()
                                        {
                                            let check = row_check(
                                                &candidate,
                                                linked.as_ref(),
                                                values,
                                                check_config,
                                            );
                                            if change_check(
                                                branches,
                                                &candidate,
                                                values,
                                                !check.full,
                                                check_config,
                                            ) {
                                                response.mark_changed();
                                            }
                                        }
                                        if item.clicked()
                                            && config.show_search
                                            && !ui.memory(|memory| memory.has_focus(filter_id))
                                        {
                                            ui.memory_mut(|memory| memory.request_focus(filter_id));
                                        } else if item.clicked()
                                            && !config.show_search
                                            && !response.has_focus()
                                        {
                                            response.request_focus();
                                        }
                                        ui.ctx().request_repaint();
                                    }
                                }
                                if row_count == 0 {
                                    if config.not_found != CascaderOptions::default().not_found
                                        || !crate::provider::provider_empty(
                                            ui,
                                            crate::EmptyComponent::Cascader,
                                        )
                                    {
                                        typography(ui, TextKind::Secondary, config.not_found);
                                    }
                                }
                            })
                        });
                    });
                });
                if depth + 1 < column_count {
                    let column = column.response.rect;
                    ui.painter().vline(
                        column.right() - 0.5,
                        column.y_range(),
                        Stroke::new(1.0, Theme::current(ui).disabled_fill),
                    );
                }
            }
        });
    };
    if panel {
        let theme = Theme::current(ui);
        let frame = Frame::new()
            .corner_radius(8)
            .stroke(Stroke::new(1.0, theme.disabled_fill))
            .fill(theme.surface);
        let rect = if branches.is_empty() {
            frame
                .inner_margin(4)
                .show(ui, |ui| {
                    let message = if config.not_found == CascaderOptions::default().not_found {
                        "No data"
                    } else {
                        config.not_found
                    };
                    ui.set_width(ui.available_width().min(92.0));
                    ui.add_space(8.0);
                    if config.not_found != CascaderOptions::default().not_found
                        || !crate::provider::provider_empty(ui, crate::EmptyComponent::Cascader)
                    {
                        crate::empty(ui, message);
                    }
                    ui.add_space(8.0);
                })
                .response
                .rect
        } else {
            frame.show(ui, contents).response.rect
        };
        response.rect = rect;
    } else {
        let popup = Popup::from_response(&popup_anchor)
            .open_memory(None)
            .id(popup_id)
            .width(popup_width)
            .align(config.presentation.placement)
            .gap(4.0)
            .frame(
                picker_popup_frame(ui).inner_margin(0).stroke(
                    config
                        .presentation
                        .styles
                        .popup_border
                        .unwrap_or(Stroke::NONE),
                ),
            )
            .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
            .show(|ui| {
                register(
                    ui.ctx(),
                    ui.layer_id(),
                    Some(popup_anchor.layer_id),
                    PopupType::SelectLike,
                );
                if let Some(render) = config.presentation.popup_render {
                    ui.set_width(popup_width);
                    render_cascade_popup(ui, render, contents);
                } else {
                    contents(ui);
                }
            });
        if let Some(popup) = popup
            && response.clicked_elsewhere()
            && popup.response.clicked_elsewhere()
        {
            Popup::close_id(ui.ctx(), popup_id);
        }
    }
    ui.data_mut(|data| data.insert_temp(state_id, draft));
    response
}

/// Let the caller lay out the Cascader menu once inside its popup.
/// Example: `render(ui, menu)` can place a footer after `menu(ui)`.
fn render_cascade_popup(
    ui: &mut Ui,
    render: SelectPopupRenderer<'_>,
    contents: impl FnOnce(&mut Ui),
) {
    let layer = ui.layer_id();
    let ctx = ui.ctx().clone();
    let mut contents = Some(contents);
    scoped_parent(&ctx, layer, || {
        render(ui, &mut |ui| {
            // Repeated calls would reuse IDs and apply input twice in the same frame.
            if let Some(contents) = contents.take() {
                ui.scope(contents);
            }
        });
    });
}

/// Show cascader path matches in the field's popup. Example: "center" shows Germany / Berlin Center.
fn show_cascade_search(
    ui: &mut Ui,
    id: Id,
    response: &mut Response,
    branches: &[Branch<'_>],
    selected: &mut Vec<usize>,
    mut checked: Option<&mut BTreeSet<Vec<usize>>>,
    check_config: TreeCheckConfig<'_>,
    linked: Option<&checkable_tree::LinkedChecks>,
    config: CascaderOptions<'_>,
    search: &mut String,
    edited: bool,
    up: bool,
    down: bool,
    confirm: bool,
) {
    let (size, _) = config.presentation.field_style(ui);
    let query = search.trim();
    let lowered = query.to_lowercase();
    let mut results = Vec::new();
    cascade_matches(
        branches,
        config,
        query,
        &lowered,
        &mut Vec::new(),
        &mut Vec::new(),
        config.change_on_select || checked.is_some(),
        true,
        &mut results,
    );
    let popup_id = id.with("popup");
    let active_id = id.with("search-active");
    let width = config
        .presentation
        .popup_width
        .unwrap_or(response.rect.width())
        .max(120.0);
    let chooseable = |index: &usize| results[*index].enabled;
    let count = results.len();
    let previous = (!edited)
        .then(|| ui.data(|data| data.get_temp::<usize>(active_id)))
        .flatten()
        .filter(|&index| index < count && results[index].enabled);
    let active = if up {
        let start = previous.unwrap_or(count);
        (0..start)
            .rev()
            .chain((start..count).rev())
            .find(chooseable)
    } else if down {
        let start = previous.map_or(0, |index| index + 1);
        (start..count).chain(0..start).find(chooseable)
    } else {
        previous.or_else(|| (0..count).find(chooseable))
    };
    ui.data_mut(|data| {
        if let Some(active) = active {
            data.insert_temp(active_id, active);
        } else {
            data.remove::<usize>(active_id);
        }
    });
    let mut picked = confirm.then_some(active).flatten();
    let viewport = config.presentation.list_height;
    let popup = Popup::from_response(response)
        .open_memory(None)
        .id(popup_id)
        .width(width)
        .align(config.presentation.placement)
        .gap(4.0)
        .frame(
            picker_popup_frame(ui).stroke(
                config
                    .presentation
                    .styles
                    .popup_border
                    .unwrap_or(Stroke::NONE),
            ),
        )
        .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
        .show(|ui| {
            register(
                ui.ctx(),
                ui.layer_id(),
                Some(response.layer_id),
                PopupType::SelectLike,
            );
            ui.set_width(width - 8.0);
            let mut contents = |ui: &mut Ui| {
                if results.is_empty() {
                    if config.not_found != CascaderOptions::default().not_found
                        || !crate::provider::provider_empty(ui, crate::EmptyComponent::Cascader)
                    {
                        typography(ui, TextKind::Secondary, config.not_found);
                    }
                    return;
                }
                ui.spacing_mut().item_spacing.y = 0.0;
                let height = ThemeMetrics::current(ui).height(size);
                let viewport = (count as f32 * height).min(viewport.max(height));
                // The previous popup can be shorter than the current results. Reserve
                // their viewport before ScrollArea chooses its available height.
                ui.set_height(viewport);
                let scroll_id = id.with("search-results");
                if edited || up || down {
                    let offset = active.map_or(0.0, |index| {
                        (height * (index as f32 + 0.5) - viewport * 0.5)
                            .clamp(0.0, (height * count as f32 - viewport).max(0.0))
                    });
                    ui.data_mut(|data| data.insert_temp(scroll_id.with("drag-offset"), offset));
                }
                picker_scroll_with(ui, scroll_id, viewport, |area, ui| {
                    area.show_rows(ui, height, results.len(), |ui, range| {
                        for index in range {
                            let result = &results[index];
                            let check = checked.as_deref().map(|values| {
                                checkable_tree::row_check(
                                    &result.path,
                                    linked,
                                    values,
                                    check_config,
                                )
                            });
                            if paint_cascade_search_row(
                                ui,
                                result,
                                branches,
                                CascadeSearchRow {
                                    query: &lowered,
                                    size,
                                    active: Some(index) == active,
                                    selected: check
                                        .map_or(result.path == *selected, |check| check.full),
                                    check,
                                },
                            ) {
                                picked = Some(index);
                            }
                        }
                    })
                });
            };
            if let Some(render) = config.presentation.popup_render {
                render_cascade_popup(ui, render, contents);
            } else {
                contents(ui);
            }
        });
    if let Some(result) = picked.and_then(|index| results.get(index)) {
        let path = &result.path;
        if let Some(values) = checked.as_deref_mut() {
            let current = checkable_tree::row_check(path, linked, values, check_config);
            if checkable_tree::change_check(branches, path, values, !current.full, check_config) {
                response.mark_changed();
                if config.presentation.auto_clear_search {
                    search.clear();
                }
                ui.ctx().request_repaint();
            }
            let filter = id.with("filter");
            if !ui.memory(|memory| memory.has_focus(filter)) {
                ui.memory_mut(|memory| memory.request_focus(filter));
            }
            return;
        }
        if selected != path {
            selected.clone_from(path);
            response.mark_changed();
        }
        Popup::close_id(ui.ctx(), popup_id);
        response.request_focus();
    } else if let Some(popup) = popup
        && response.clicked_elsewhere()
        && popup.response.clicked_elsewhere()
    {
        Popup::close_id(ui.ctx(), popup_id);
    }
}

/// Appearance and state of one rendered Cascader search result.
struct CascadeSearchRow<'a> {
    /// Lowercased search phrase shared by every visible row.
    query: &'a str,
    /// Height of the popup option.
    size: Size,
    /// Whether keyboard navigation has highlighted this row.
    active: bool,
    /// Whether the value is selected, independent of keyboard focus.
    selected: bool,
    /// Checkbox state for multiple Cascader.
    check: Option<checkable_tree::Check>,
}

/// Paint one virtual row. Example: a checked inactive row has a check mark and a neutral surface.
fn paint_cascade_search_row(
    ui: &mut Ui,
    result: &CascadeSearchResult,
    mut branches: &[Branch<'_>],
    row: CascadeSearchRow<'_>,
) -> bool {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let enabled = result.enabled && ui.is_enabled();
    let active = enabled && row.active;
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), metrics.height(row.size)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let fill = if active {
        theme.primary.background
    } else if enabled && ui.rect_contains_pointer(rect) {
        theme.disabled_fill
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, metrics.radius(Size::Small), fill);
    let foreground = if enabled { theme.text } else { theme.muted };
    let mut format = egui::text::TextFormat::simple(metrics.font(Size::Middle), foreground);
    if active {
        format.coords.push("wght", 600.0);
    }
    let mut keyword_format = format.clone();
    keyword_format.color = theme.error.normal;
    let mut x = rect.left() + 12.0;
    let mut chosen = response.clicked();
    if let Some(check) = row.check {
        let side = metrics.height(Size::Middle) * 0.5;
        let bounds = Rect::from_min_size(pos2(x, rect.center().y - side * 0.5), Vec2::splat(side));
        let mut checkbox =
            ui.new_child(egui::UiBuilder::new().id_salt(response.id).max_rect(bounds));
        let mut full = check.full;
        chosen |= checkbox
            .add_enabled_ui(enabled, |ui| {
                crate::checkbox_mixed(ui, "", &mut full, check.partial)
                    .accessible_name(format!("Check {}", result.label))
            })
            .inner
            .changed();
        x += side + 8.0;
    }
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (rect.right() - 12.0 - x).max(1.0);
    job.wrap.max_rows = 1;
    for (depth, &index) in result.path.iter().enumerate() {
        let branch = &branches[index];
        if depth != 0 {
            job.append(" / ", 0.0, format.clone());
        }
        append_cascade_search_label(&mut job, branch.label, row.query, &format, &keyword_format);
        branches = branch.children;
    }
    let galley = painter.layout_job(job);
    painter.galley(
        pos2(x, rect.center().y - galley.size().y * 0.5),
        galley,
        foreground,
    );
    response.widget_info(|| WidgetInfo::labeled(Role::ListBoxOption, enabled, &result.label));
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_selected(row.selected));
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    chosen
}

/// Append a path segment with marked matches. Example: `Regional` and query `region` mark `Region`.
fn append_cascade_search_label(
    job: &mut egui::text::LayoutJob,
    label: &str,
    lowered_query: &str,
    format: &egui::text::TextFormat,
    keyword_format: &egui::text::TextFormat,
) {
    let lowered = label.to_lowercase();
    let mut matches = lowered.match_indices(lowered_query).peekable();
    if matches.peek().is_none() {
        job.append(label, 0.0, format.clone());
        return;
    }
    // Lowercasing can change the byte length of letters. Map matched bytes back
    // to original glyph boundaries to preserve the label and keep slices valid.
    let folded_boundaries = if label.is_ascii() {
        Vec::new()
    } else {
        let mut folded = 0;
        let mut boundaries = label
            .char_indices()
            .map(|(original, ch)| {
                let boundary = (folded, original);
                folded += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
                boundary
            })
            .collect::<Vec<_>>();
        boundaries.push((folded, label.len()));
        boundaries
    };
    let mut last = 0;
    for (start, matched) in matches {
        let end = start + matched.len();
        let (start, end) = if folded_boundaries.is_empty() {
            (start, end)
        } else {
            let first = folded_boundaries.partition_point(|(folded, _)| *folded <= start) - 1;
            let after = folded_boundaries.partition_point(|(folded, _)| *folded < end);
            (folded_boundaries[first].1, folded_boundaries[after].1)
        };
        let start = start.max(last);
        if last < start {
            job.append(&label[last..start], 0.0, format.clone());
        }
        if start < end {
            job.append(&label[start..end], 0.0, keyword_format.clone());
            last = end;
        }
    }
    if last < label.len() {
        job.append(&label[last..], 0.0, format.clone());
    }
}

/// One visible Cascader match and its inherited interaction state.
struct CascadeSearchResult {
    /// Original indices locating the option in the caller's tree.
    path: Vec<usize>,
    /// Path labels separated by slashes.
    label: String,
    /// Whether this option and all its ancestors allow selecting it.
    enabled: bool,
}

/// Retain matching paths up to the search limit. Example: "west" matches paths with a West label.
fn cascade_matches<'a>(
    branches: &[Branch<'a>],
    config: CascaderOptions<'_>,
    query: &str,
    lowered: &str,
    path: &mut Vec<usize>,
    labels: &mut Vec<&'a str>,
    include_branches: bool,
    ancestors_enabled: bool,
    results: &mut Vec<CascadeSearchResult>,
) {
    let limit = config.search_limit.unwrap_or(usize::MAX);
    for (index, branch) in branches.iter().enumerate() {
        if results.len() >= limit {
            break;
        }
        path.push(index);
        labels.push(branch.label);
        let enabled = ancestors_enabled && cascade_node_enabled(config, path);
        let matches = (branch.children.is_empty() || include_branches)
            && config.search_filter.map_or_else(
                || {
                    labels
                        .iter()
                        .any(|label| label_matches(label, lowered, lowered.is_ascii()))
                },
                |filter| filter(query, labels),
            );
        if matches {
            // Keep unloaded paths visible and wait for their children before
            // allowing selection. Filtering must never trigger lazy requests.
            let ready = enabled
                && branch_load_state(config.loading, path, !branch.children.is_empty())
                    == BranchLoadState::Ready;
            results.push(CascadeSearchResult {
                path: path.clone(),
                label: labels.join(" / "),
                enabled: ready,
            });
        }
        if !branch.children.is_empty() {
            cascade_matches(
                branch.children,
                config,
                query,
                lowered,
                path,
                labels,
                include_branches,
                enabled,
                results,
            );
        }
        labels.pop();
        path.pop();
    }
}

/// Check a live Cascader node. Example: omitting the resolver enables each option.
fn cascade_node_enabled(config: CascaderOptions<'_>, path: &[usize]) -> bool {
    config.node_enabled.is_none_or(|predicate| predicate(path))
}

/// Choose the next enabled sibling with wrapping. Example: moving past 2 can select 0.
fn cascade_next(
    config: CascaderOptions<'_>,
    parent: &[usize],
    count: usize,
    current: Option<usize>,
    reverse: bool,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let first = if reverse {
        current.map_or(count - 1, |index| (index + count - 1) % count)
    } else {
        current.map_or(0, |index| (index + 1) % count)
    };
    let mut path = parent.to_vec();
    path.push(0);
    (0..count).find_map(|step| {
        let index = if reverse {
            (first + count - step) % count
        } else {
            (first + step) % count
        };
        path[parent.len()] = index;
        cascade_node_enabled(config, &path).then_some(index)
    })
}

/// Rebuild visible columns and drop invalid indices after an options update. Example: `[9]` trims to the root.
fn cascade_columns<'a>(
    branches: &'a [Branch<'a>],
    draft: &mut Vec<usize>,
) -> Vec<&'a [Branch<'a>]> {
    let mut columns = vec![branches];
    let mut level = branches;
    let mut valid = 0;
    for &index in draft.iter() {
        let Some(branch) = level.get(index) else {
            break;
        };
        valid += 1;
        if branch.children.is_empty() {
            break;
        }
        level = branch.children;
        columns.push(level);
    }
    draft.truncate(valid);
    columns
}

/// Options for the single-value TreeSelect.
#[derive(Clone, Copy)]
pub struct TreeSelectOptions<'a> {
    /// Empty field text. None uses the accessible label.
    pub placeholder: Option<&'a str>,
    /// Enable an inline filter.
    pub show_search: bool,
    /// Show the clear action when a value exists.
    pub allow_clear: bool,
    /// Whether the selector accepts interaction.
    pub enabled: bool,
    /// Resolve whether a node can be selected. The switcher remains usable.
    pub node_enabled: Option<&'a dyn Fn(&[usize]) -> bool>,
    /// Initially open branches without an explicit expansion state.
    pub default_expand_all: bool,
    /// Draw the connector lines and squared branch switchers.
    pub show_line: bool,
    /// Replace the leaf connector with an icon while lines are enabled.
    pub leaf_icon: Option<OfficialIcon>,
    /// Choose a branch switcher for the current expansion state.
    pub switcher_icon: Option<&'a dyn Fn(&[usize], bool) -> Option<OfficialIcon>>,
    /// Paint a title icon selected by its node path.
    pub node_icon: Option<&'a dyn Fn(&[usize]) -> Option<OfficialIcon>>,
    /// Limit the values selected in plain multiple mode.
    pub max_count: Option<usize>,
    /// Shared field and popup presentation.
    pub presentation: SelectPresentation<'a>,
    /// Request children from the caller when an unloaded branch is expanded.
    pub loading: Option<BranchLoading<'a>>,
}

impl Default for TreeSelectOptions<'_> {
    /// Return the standard tree selector. Example: click the field and expand a branch.
    fn default() -> Self {
        Self {
            placeholder: None,
            show_search: false,
            allow_clear: false,
            enabled: true,
            node_enabled: None,
            default_expand_all: false,
            show_line: false,
            leaf_icon: None,
            switcher_icon: None,
            node_icon: None,
            max_count: None,
            presentation: SelectPresentation::default(),
            loading: None,
        }
    }
}

/// Select a leaf from a collapsible tree. Example: `tree_select(ui, id, "Department", branches, &mut path)`.
pub fn tree_select(
    ui: &mut Ui,
    id: Id,
    label: &str,
    branches: &[Branch<'_>],
    path: &mut Vec<usize>,
) -> Response {
    tree_select_with(ui, id, label, branches, path, TreeSelectOptions::default())
}

/// Select a leaf with optional search and clear actions. Example: searching Europe reveals matching paths.
pub fn tree_select_with(
    ui: &mut Ui,
    id: Id,
    label: &str,
    branches: &[Branch<'_>],
    path: &mut Vec<usize>,
    config: TreeSelectOptions<'_>,
) -> Response {
    show_tree_select(ui, id, label, branches, TreeValues::One(path), config)
}

/// Select independent nodes as removable tags. Example: a parent and its child may both be selected.
pub fn tree_select_multiple(
    ui: &mut Ui,
    id: Id,
    label: &str,
    branches: &[Branch<'_>],
    paths: &mut Vec<Vec<usize>>,
    config: TreeSelectOptions<'_>,
) -> Response {
    show_tree_select(ui, id, label, branches, TreeValues::Multiple(paths), config)
}

/// Keep popup navigation and rendering shared by single and independent multiple mode.
/// Example: clicking a leaf closes a single selector and adds a tag in multiple mode.
fn show_tree_select(
    ui: &mut Ui,
    id: Id,
    label: &str,
    branches: &[Branch<'_>],
    mut values: TreeValues<'_>,
    config: TreeSelectOptions<'_>,
) -> Response {
    let (size, variant) = config.presentation.field_style(ui);
    let popup_id = id.with("popup");
    let search_id = id.with("tree-search");
    let filter_id = id.with("filter");
    let enabled = config.enabled && ui.is_enabled();
    let was_open = enabled && Popup::is_id_open(ui.ctx(), popup_id);
    let mut search = if was_open {
        ui.data_mut(|data| data.remove_temp::<String>(search_id))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let editing = was_open && config.show_search && ui.memory(|m| m.has_focus(filter_id));
    let filter_keys = editing
        .then(|| option_keys(ui, filter_id, true))
        .unwrap_or_default();
    let display = match &values {
        TreeValues::One(path) => branch_labels(branches, path),
        TreeValues::Multiple(_) => String::new(),
    };
    let multiple = matches!(values, TreeValues::Multiple(_));
    let placeholder = config.placeholder.unwrap_or(label);
    let use_configured_field = multiple
        || config.show_search
        || size != Size::Middle
        || variant != InputVariant::Outlined
        || config.presentation.custom_field();
    let choices = match &values {
        TreeValues::One(_) if !display.is_empty() => vec![OptionItem {
            label: &display,
            enabled: true,
        }],
        TreeValues::One(_) => Vec::new(),
        TreeValues::Multiple(paths) => paths
            .iter()
            .map(|path| OptionItem {
                label: tree_branch(branches, path).map_or("", |branch| branch.label),
                enabled: config.node_enabled.is_none_or(|enabled| enabled(path)),
            })
            .collect(),
    };
    let selected = choices
        .iter()
        .enumerate()
        .filter_map(|(index, choice)| (!choice.label.is_empty()).then_some(index))
        .collect::<Vec<_>>();
    let empty_before_edit = search.is_empty();
    let (mut response, cleared, edit_changed, removed) = if use_configured_field {
        let field = select_field_presented(
            ui,
            id,
            label,
            &choices,
            &selected,
            SelectOptions {
                placeholder,
                allow_clear: config.allow_clear,
                show_search: config.show_search,
                enabled,
                ..Default::default()
            },
            multiple,
            was_open,
            (was_open && config.show_search).then_some(&mut search),
            config.presentation,
        );
        (
            field.response,
            field.cleared,
            field.edit.as_ref().is_some_and(Response::changed),
            field.removed.map(|position| selected[position]),
        )
    } else {
        let clear = (config.allow_clear && !display.is_empty()).then(|| format!("Clear {label}"));
        let (trigger, cleared) = picker_trigger(
            ui,
            if display.is_empty() {
                placeholder
            } else {
                &display
            },
            display.is_empty(),
            "down",
            enabled,
            clear.as_deref(),
        );
        (trigger, cleared, false, None)
    };
    if edit_changed && let Some(on_search) = config.presentation.on_search {
        on_search(&search);
    }
    let keys = (enabled && response.has_focus())
        .then(|| option_keys(ui, response.id, false))
        .unwrap_or_default();
    let removed = removed.or_else(|| {
        (multiple && empty_before_edit && (keys.backspace || filter_keys.backspace))
            .then(|| last_removable(&choices, &selected).map(|position| selected[position]))
            .flatten()
    });
    if let TreeValues::Multiple(paths) = &mut values
        && let Some(removed) = removed
    {
        paths.remove(removed);
        response.mark_changed();
    }
    let opening = enabled
        && !cleared
        && removed.is_none()
        && !was_open
        && (response.clicked() || keys.up || keys.down || keys.accept);
    if cleared {
        match &mut values {
            TreeValues::One(path) => path.clear(),
            TreeValues::Multiple(paths) => paths.clear(),
        }
        response.mark_changed();
    }
    if !enabled
        || cleared
        || keys.escape
        || filter_keys.escape
        || (was_open && response.clicked() && removed.is_none())
    {
        Popup::close_id(ui.ctx(), popup_id);
        if (filter_keys.escape || cleared) && !response.has_focus() {
            response.request_focus();
        }
    } else if opening {
        Popup::open_id(ui.ctx(), popup_id);
        ui.data_mut(|data| {
            for path in values.paths() {
                let mut node = id;
                for &index in path.iter().take(path.len().saturating_sub(1)) {
                    node = node.with(index);
                    data.insert_temp(node, true);
                }
            }
        });
        if config.show_search {
            ui.memory_mut(|memory| memory.request_focus(filter_id));
            ui.ctx().request_repaint();
        }
    }
    let open = Popup::is_id_open(ui.ctx(), popup_id);
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_expanded(open);
    });
    let popup_width = config
        .presentation
        .popup_width
        .unwrap_or(response.rect.width())
        .max(48.0);
    let frame = picker_popup_frame(ui)
        .inner_margin(egui::Margin::symmetric(4, 8))
        .stroke(
            config
                .presentation
                .styles
                .popup_border
                .unwrap_or(Stroke::NONE),
        );
    let popup = Popup::from_response(&response)
        .open_memory(None)
        .id(popup_id)
        .width(popup_width)
        .align(config.presentation.placement)
        .gap(4.0)
        .frame(frame)
        .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
        .show(|ui| {
            register(
                ui.ctx(),
                ui.layer_id(),
                Some(response.layer_id),
                PopupType::SelectLike,
            );
            let width = (popup_width - 8.0).max(40.0);
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 4.0;
            let query = search.trim().to_lowercase();
            let mut rows = Vec::new();
            if query.is_empty() {
                ui.data(|data| {
                    collect_tree_rows(
                        data,
                        id,
                        branches,
                        0,
                        None,
                        &mut rows,
                        None,
                        config.default_expand_all,
                    )
                });
            } else {
                collect_filtered_tree_rows(id, branches, 0, None, &mut rows, &query);
            }
            if rows.is_empty() {
                if config.presentation.not_found != SelectPresentation::default().not_found
                    || !crate::provider::provider_empty(ui, crate::EmptyComponent::TreeSelect)
                {
                    typography(ui, TextKind::Secondary, config.presentation.not_found);
                }
                return;
            }
            let active_id = id.with("tree-active");
            let current = (!opening && !edit_changed)
                .then(|| ui.data(|data| data.get_temp::<usize>(active_id)))
                .flatten()
                .filter(|position| *position < rows.len());
            let up = filter_keys.up || keys.up;
            let down = filter_keys.down || keys.down;
            let at_limit = multiple
                && config
                    .max_count
                    .is_some_and(|max| values.paths().count() >= max);
            let row_enabled =
                |path: &[usize]| config.node_enabled.is_none_or(|enabled| enabled(path));
            let can_select = |position: &usize| {
                let has_children = !rows[*position].branch.children.is_empty();
                if has_children && !multiple {
                    return false;
                }
                let path = tree_row_path(&rows, *position);
                let lazy = branch_load_state(config.loading, &path, has_children);
                row_enabled(&path)
                    && (!at_limit || values.paths().any(|selected| selected == path))
                    && (lazy == BranchLoadState::Ready
                        || (query.is_empty() && lazy == BranchLoadState::Unloaded))
            };
            let active = if up {
                let start = current.unwrap_or(rows.len());
                (0..start)
                    .rev()
                    .chain((start..rows.len()).rev())
                    .find(can_select)
            } else if down {
                let start = current.map_or(0, |index| index + 1);
                (start..rows.len()).chain(0..start).find(can_select)
            } else {
                current.filter(can_select)
            };
            if current != active || opening || edit_changed {
                ui.data_mut(|data| {
                    if let Some(position) = active {
                        data.insert_temp(active_id, position);
                    } else {
                        data.remove::<usize>(active_id);
                    }
                });
            }
            let height = ThemeMetrics::current(ui).height(Size::Small);
            let stride = height + 4.0;
            let list_height = (stride * rows.len() as f32 - 4.0)
                .clamp(height, config.presentation.list_height.max(height));
            ui.set_height(list_height);
            let list_id = id.with("tree-list");
            if edit_changed || ((up || down) && active.is_some()) {
                let overflow = (stride * rows.len() as f32 - 4.0 - list_height).max(0.0);
                let offset = active.map_or(0.0, |row| {
                    ((row as f32 + 0.5) * stride - list_height * 0.5).clamp(0.0, overflow)
                });
                ui.data_mut(|data| data.insert_temp(list_id.with("drag-offset"), offset));
            }
            let confirmed = (was_open && (keys.accept || filter_keys.accept))
                .then(|| active.or_else(|| (0..rows.len()).find(can_select)))
                .flatten();
            let existing = values
                .paths()
                .map(|path| tree_node_id(id, path))
                .collect::<HashSet<_>>();
            let row_enabled = |path: &[usize]| {
                row_enabled(path) && (!at_limit || existing.contains(&tree_node_id(id, path)))
            };
            let painted = picker_scroll_with(ui, list_id, list_height, |area, ui| {
                area.show_rows(ui, height, rows.len(), |ui, range| {
                    paint_tree_rows(
                        ui,
                        &rows,
                        range,
                        id,
                        &mut values,
                        TreeRowPaint {
                            width: Some(width),
                            active,
                            enabled: if at_limit {
                                Some(&row_enabled)
                            } else {
                                config.node_enabled
                            },
                            searching: !query.is_empty(),
                            loading: config.loading,
                            select_branches: multiple,
                            option_color: config.presentation.styles.option_color,
                            show_line: config.show_line,
                            leaf_icon: config.leaf_icon,
                            switcher_icon: config.switcher_icon,
                            node_icon: config.node_icon,
                            ..Default::default()
                        },
                        None,
                    )
                })
            });
            let mut commit = false;
            if let Some(position) = confirmed {
                let chosen = tree_row_path(&rows, position);
                if let Some(loading) = config.loading
                    && branch_load_state(Some(loading), &chosen, false) == BranchLoadState::Unloaded
                {
                    (loading.request)(&chosen);
                    let branch_id = rows[position].parent_id.with(rows[position].index);
                    ui.data_mut(|data| data.insert_temp(branch_id, true));
                    ui.ctx().request_repaint();
                } else {
                    commit = true;
                    if values.choose(chosen) {
                        response.mark_changed();
                    }
                }
            }
            if painted || commit {
                if painted {
                    response.mark_changed();
                }
                if !multiple {
                    ui.close();
                }
                if multiple && config.show_search {
                    if config.presentation.auto_clear_search {
                        search.clear();
                    }
                    if !ui.memory(|memory| memory.has_focus(filter_id)) {
                        ui.memory_mut(|memory| memory.request_focus(filter_id));
                    }
                } else if !response.has_focus() {
                    response.request_focus();
                }
            }
        });
    if let Some(popup) = popup
        && response.clicked_elsewhere()
        && popup.response.clicked_elsewhere()
    {
        Popup::close_id(ui.ctx(), popup_id);
    }
    ui.data_mut(|data| data.insert_temp(search_id, search));
    response
}

/// Caller-owned independent selection. Example: a multiple value can include a branch and a leaf.
enum TreeValues<'a> {
    /// Update one selected index path.
    One(&'a mut Vec<usize>),
    /// Toggle individual paths in selection order.
    Multiple(&'a mut Vec<Vec<usize>>),
}

impl TreeValues<'_> {
    /// Iterate selected paths. Example: an empty single value yields zero paths.
    fn paths(&self) -> impl Iterator<Item = &[usize]> {
        let paths = match self {
            Self::One(path) if !path.is_empty() => std::slice::from_ref(&**path),
            Self::One(_) => &[],
            Self::Multiple(paths) => paths.as_slice(),
        };
        paths.iter().map(Vec::as_slice)
    }

    /// Commit a single path or toggle a multi-value path. Example: choosing a selected tag removes it.
    fn choose(&mut self, chosen: Vec<usize>) -> bool {
        match self {
            Self::One(path) if **path == chosen => false,
            Self::One(path) => {
                **path = chosen;
                true
            }
            Self::Multiple(paths) => {
                if let Some(position) = paths.iter().position(|path| *path == chosen) {
                    paths.remove(position);
                } else {
                    paths.push(chosen);
                }
                true
            }
        }
    }
}

/// Derive the stable ID for a path. Example: `[0, 2]` yields `id.with(0).with(2)`.
fn tree_node_id(id: Id, path: &[usize]) -> Id {
    path.iter().fold(id, |id, &index| id.with(index))
}

/// Options for Tree selection and expansion.
#[derive(Clone, Copy, Default)]
pub struct TreeOptions<'a> {
    /// Optional self-drawn root container for applying padding and a border.
    pub frame: Option<Frame>,
    /// Whether to open branches whose expansion state has never been set.
    pub default_expand_all: bool,
    /// Select branch titles as well as leaves.
    pub select_branches: bool,
    /// Extend each title's clickable area to the available row width.
    pub block_node: bool,
    /// Draw connector guides at the current branch depth.
    pub show_line: bool,
    /// Replace the leaf connector with an icon while lines are enabled.
    pub leaf_icon: Option<OfficialIcon>,
    /// Choose a branch switcher for the current expansion state.
    pub switcher_icon: Option<&'a dyn Fn(&[usize], bool) -> Option<OfficialIcon>>,
    /// Resolve selectable nodes by their current path.
    pub node_enabled: Option<&'a dyn Fn(&[usize]) -> bool>,
    /// Set a title icon per node using an official icon.
    pub node_icon: Option<&'a dyn Fn(&[usize]) -> Option<OfficialIcon>>,
    /// Highlight matching fragments of visible titles while the caller controls expansion.
    pub search_query: Option<&'a str>,
    /// Accept a drop and update caller-owned tree data through the callback.
    pub on_drop: Option<&'a dyn Fn(TreeDrop<'_>)>,
    /// Restrict a drop before drawing its indicator. Example: forbid drops inside a locked branch.
    pub allow_drop: Option<&'a dyn Fn(TreeDrop<'_>) -> bool>,
    /// Caller-managed lazy loading for empty branches.
    pub loading: Option<BranchLoading<'a>>,
    /// Scroll a visible path into view when the request changes.
    pub scroll_to: Option<TreeScrollTo<'a>>,
}

/// Position a tree row in its scroll container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeScrollTo<'a> {
    /// Path from the root to an expanded tree row. Example: `&[0, 1, 1]`.
    pub path: &'a [usize],
    /// Optional row alignment. None keeps the existing offset when the row is visible.
    pub align: Option<egui::Align>,
}

/// The drop location relative to the hovered node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeDropPlacement {
    /// Insert before the destination at its current depth.
    Before,
    /// Insert into the destination's children.
    Inside,
    /// Insert after the destination at its current depth.
    After,
}

/// Validated drag operation for a Tree. Paths refer to the currently rendered branches.
#[derive(Clone, Copy, Debug)]
pub struct TreeDrop<'a> {
    /// Path of the dragged row.
    pub source: &'a [usize],
    /// Path of the target row.
    pub target: &'a [usize],
    /// Relationship of the new position to the target.
    pub placement: TreeDropPlacement,
}

/// Render selectable leaves in collapsible branches. Example: `tree(ui, id, &files, &mut path)`.
pub fn tree(ui: &mut Ui, id: Id, branches: &[Branch<'_>], path: &mut Vec<usize>) -> bool {
    tree_with(ui, id, branches, path, None, TreeOptions::default())
}

/// Render a Tree with optional caller-owned expansion. Example: `{[0]}` expands the first root.
pub fn tree_with(
    ui: &mut Ui,
    id: Id,
    branches: &[Branch<'_>],
    path: &mut Vec<usize>,
    expanded: Option<&mut std::collections::BTreeSet<Vec<usize>>>,
    config: TreeOptions<'_>,
) -> bool {
    if let Some(frame) = config.frame {
        frame
            .show(ui, |ui| {
                render_tree(ui, id, branches, path, expanded, config, None)
            })
            .inner
    } else {
        render_tree(ui, id, branches, path, expanded, config, None)
    }
}

/// Share tree layout, focus and virtualized rows. Example: DirectoryTree supplies multi-selection behavior.
fn render_tree(
    ui: &mut Ui,
    id: Id,
    branches: &[Branch<'_>],
    path: &mut Vec<usize>,
    mut expanded: Option<&mut BTreeSet<Vec<usize>>>,
    config: TreeOptions<'_>,
    mut directory: Option<&mut DirectorySelection<'_>>,
) -> bool {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let mut rows = Vec::new();
        ui.data(|data| {
            collect_tree_rows(
                data,
                id,
                branches,
                0,
                None,
                &mut rows,
                expanded.as_deref(),
                config.default_expand_all,
            );
        });
        let start = ui.next_widget_position().y;
        let stride = ThemeMetrics::current(ui).height(Size::Small) + 4.0;
        let clip = ui.clip_rect();
        let keyboard_id = id.with("keyboard");
        let bounds = Rect::from_min_size(
            ui.next_widget_position(),
            vec2(ui.available_width(), stride * rows.len() as f32),
        );
        let request_id = id.with("scroll target");
        let previous_request =
            ui.data(|data| data.get_temp::<(Vec<usize>, Option<egui::Align>)>(request_id));
        if let Some(request) = config.scroll_to {
            if previous_request
                .as_ref()
                .is_none_or(|previous| previous.0 != request.path || previous.1 != request.align)
            {
                let target = request.path.iter().fold(id, |id, index| id.with(*index));
                if let Some(position) = rows
                    .iter()
                    .position(|row| row.parent_id.with(row.index) == target)
                {
                    // The target may be clipped and have no widget yet. Scroll to its
                    // projected rectangle after the caller expands the ancestors.
                    let rect = Rect::from_min_size(
                        pos2(bounds.left(), start + position as f32 * stride),
                        vec2(1.0, stride - 4.0),
                    );
                    ui.scroll_to_rect_animation(
                        rect,
                        request.align,
                        egui::style::ScrollAnimation::none(),
                    );
                    ui.data_mut(|data| {
                        data.insert_temp(request_id, (request.path.to_vec(), request.align))
                    });
                }
            }
        } else if previous_request.is_some() {
            ui.data_mut(|data| data.remove::<(Vec<usize>, Option<egui::Align>)>(request_id));
        }
        let keyboard = tree_focus(ui, keyboard_id, bounds, !rows.is_empty());
        if directory
            .as_ref()
            .is_some_and(|directory| directory.options.multiple)
        {
            ui.ctx()
                .accesskit_node_builder(keyboard_id, |node| node.set_multiselectable());
        }
        let active_id = keyboard_id.with("active");
        let pointer_focus_id = keyboard_id.with("tree pointer focus");
        let mut pointer_focus = keyboard.has_focus()
            && ui.data(|data| data.get_temp::<bool>(pointer_focus_id).unwrap_or(false));
        let mut active = ui.data(|data| data.get_temp::<(Id, usize)>(active_id));
        let mut changed = false;
        if keyboard.has_focus() && !rows.is_empty() {
            let current = active.and_then(|(node, position)| {
                if rows
                    .get(position)
                    .is_some_and(|row| row.parent_id.with(row.index) == node)
                {
                    Some(position)
                } else {
                    rows.iter()
                        .position(|row| row.parent_id.with(row.index) == node)
                }
            });
            let position = current.unwrap_or_else(|| {
                let selected = directory
                    .as_ref()
                    .and_then(|directory| directory.selected.first())
                    .unwrap_or(path)
                    .iter()
                    .fold(id, |node, &index| node.with(index));
                rows.iter()
                    .position(|row| row.parent_id.with(row.index) == selected)
                    .unwrap_or(0)
            });
            let mut action = tree_key(ui);
            if action.is_some() {
                pointer_focus = false;
            }
            if let Some(directory) = directory.as_deref_mut()
                && matches!(action, Some(Key::Enter | Key::Space))
            {
                let key = tree_row_path(&rows, position);
                if config.node_enabled.is_none_or(|enabled| enabled(&key)) {
                    changed |= directory.select(ui, id, &rows, position, Modifiers::NONE);
                    if directory.options.expand_action == DirectoryExpandAction::Click
                        && !rows[position].branch.children.is_empty()
                    {
                        action = Some(Key::Enter);
                    } else {
                        action = None;
                    }
                } else {
                    action = None;
                }
            }
            let target = tree_keyboard_action(
                ui,
                action,
                &rows,
                position,
                path,
                expanded.as_deref_mut(),
                config,
                &mut changed,
            );
            let row = &rows[target];
            active = Some((row.parent_id.with(row.index), target));
            if current != Some(target) || keyboard.gained_focus() {
                let rect = Rect::from_min_size(
                    pos2(bounds.left(), start + target as f32 * stride),
                    vec2(1.0, stride - 4.0),
                );
                ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
            }
        }
        let first = (((clip.top() - start) / stride).floor() as usize).min(rows.len());
        let end = (((clip.bottom() - start) / stride).ceil() as usize + 1).clamp(first, rows.len());
        if first > 0 {
            ui.add_space(first as f32 * stride);
        }
        ui.skip_ahead_auto_ids(first);
        let search = config
            .search_query
            .filter(|query| !query.is_empty())
            .map(str::to_lowercase);
        changed |= ui
            .scope_builder(
                egui::UiBuilder::new().accessibility_parent(keyboard_id),
                |ui| {
                    paint_tree_rows(
                        ui,
                        &rows,
                        first..end,
                        id,
                        &mut TreeValues::One(path),
                        TreeRowPaint {
                            width: config.block_node.then(|| ui.available_width()),
                            active: active
                                .filter(|_| keyboard.has_focus())
                                .map(|(_, position)| position),
                            keyboard: Some((keyboard_id, &mut active, &mut pointer_focus)),
                            enabled: config.node_enabled,
                            search_query: search.as_deref(),
                            select_branches: config.select_branches,
                            show_line: config.show_line,
                            leaf_icon: config.leaf_icon,
                            switcher_icon: config.switcher_icon,
                            node_icon: config.node_icon,
                            on_drop: config.on_drop,
                            allow_drop: config.allow_drop,
                            loading: config.loading,
                            controlled_expansion: expanded.as_deref_mut(),
                            ..Default::default()
                        },
                        directory.as_deref_mut(),
                    )
                },
            )
            .inner;
        ui.data_mut(|data| {
            if let Some(active) = active {
                data.insert_temp(active_id, active);
            }
            data.insert_temp(pointer_focus_id, pointer_focus);
        });
        if end < rows.len() {
            ui.add_space((rows.len() - end) as f32 * stride);
        }
        changed
    })
    .inner
}

/// Give the tree one keyboard focus target. Example: Tab enters the tree before navigating nodes.
fn tree_focus(ui: &Ui, id: Id, bounds: Rect, has_rows: bool) -> Response {
    let keyboard = ui.interact(
        bounds.intersect(ui.clip_rect()),
        id,
        if has_rows {
            Sense::focusable_noninteractive()
        } else {
            Sense::hover()
        },
    );
    keyboard.widget_info(|| WidgetInfo::new(Role::Tree));
    if keyboard.has_focus() {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
    }
    keyboard
}

/// Read the focused tree's navigation keys. Example: pressing End returns Key::End.
fn tree_key(ui: &Ui) -> Option<Key> {
    ui.input_mut(|input| {
        [
            Key::ArrowDown,
            Key::ArrowUp,
            Key::Home,
            Key::End,
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::Enter,
            Key::Space,
        ]
        .into_iter()
        .find(|&key| input.consume_key(Modifiers::NONE, key))
    })
}

/// Report and paint the active descendant. Example: End outlines the last visible title.
fn paint_tree_focus(ui: &Ui, keyboard: Id, title: &Response, outline: bool) {
    ui.ctx().accesskit_node_builder(keyboard, |node| {
        node.set_active_descendant(title.id.accesskit_id());
    });
    let metrics = ThemeMetrics::current(ui);
    if outline && metrics.focus_outline {
        ui.painter().rect_stroke(
            title.rect.expand(1.0),
            metrics.radius(Size::Small) + 1,
            Stroke::new(3.0, Theme::current(ui).primary.background_active),
            StrokeKind::Outside,
        );
    }
}

/// Move or activate a tree row. Example: Right on a collapsed parent opens its children.
#[allow(clippy::too_many_arguments)]
fn tree_keyboard_action(
    ui: &Ui,
    action: Option<Key>,
    rows: &[TreeRow<'_>],
    position: usize,
    selected: &mut Vec<usize>,
    expanded: Option<&mut BTreeSet<Vec<usize>>>,
    config: TreeOptions<'_>,
    changed: &mut bool,
) -> usize {
    let Some(action) = action else {
        return position;
    };
    match action {
        Key::ArrowDown => return (position + 1) % rows.len(),
        Key::ArrowUp => return position.checked_sub(1).unwrap_or(rows.len() - 1),
        Key::Home => return 0,
        Key::End => return rows.len() - 1,
        _ => {}
    }
    let row = &rows[position];
    let path = tree_row_path(rows, position);
    let has_children = !row.branch.children.is_empty();
    let lazy = branch_load_state(config.loading, &path, has_children);
    let branch = has_children || lazy != BranchLoadState::Ready;
    let open = row.expanded || lazy == BranchLoadState::Loading;
    match action {
        Key::ArrowLeft if !branch || !open => return row.parent.unwrap_or(position),
        Key::ArrowRight if open => {
            return rows
                .get(position + 1)
                .filter(|next| next.parent == Some(position))
                .map_or(position, |_| position + 1);
        }
        Key::ArrowLeft | Key::ArrowRight | Key::Enter if branch => {
            set_tree_expansion(ui, row, &path, expanded, config.loading, lazy, !open);
        }
        Key::Enter | Key::Space if !branch || config.select_branches => {
            if config.node_enabled.is_none_or(|enabled| enabled(&path)) {
                if *selected != path {
                    *selected = path;
                    *changed = true;
                } else if action == Key::Space {
                    selected.clear();
                    *changed = true;
                }
            }
        }
        _ => {}
    }
    position
}

/// One expanded Tree row. Example: a collapsed branch owns one row without its children.
struct TreeRow<'a> {
    /// Branch displayed by the row.
    branch: &'a Branch<'a>,
    /// ID seeded with the parent's path.
    parent_id: Id,
    /// Indentation depth in the tree.
    depth: usize,
    /// Whether the branch currently exposes children.
    expanded: bool,
    /// Index of this branch in its siblings.
    index: usize,
    /// Whether the connector at this depth ends at this branch.
    last_sibling: bool,
    /// Row index of the parent, when present.
    parent: Option<usize>,
    /// Whether the row label matches the search.
    highlighted: bool,
}

/// Gather lightweight rows in expansion order. Example: an open parent contributes its immediate children.
fn collect_tree_rows<'a>(
    data: &egui::util::IdTypeMap,
    id: Id,
    branches: &'a [Branch<'a>],
    depth: usize,
    parent: Option<usize>,
    rows: &mut Vec<TreeRow<'a>>,
    controlled: Option<&std::collections::BTreeSet<Vec<usize>>>,
    default_expanded: bool,
) {
    rows.reserve(branches.len());
    for (index, branch) in branches.iter().enumerate() {
        let expanded = !branch.children.is_empty()
            && controlled.map_or_else(
                || {
                    data.get_temp::<bool>(id.with(index))
                        .unwrap_or(default_expanded)
                },
                |controlled| {
                    let mut path = parent
                        .map(|position| tree_row_path(rows, position))
                        .unwrap_or_default();
                    path.push(index);
                    controlled.contains(&path)
                },
            );
        let position = rows.len();
        rows.push(TreeRow {
            branch,
            parent_id: id,
            depth,
            expanded,
            index,
            last_sibling: index + 1 == branches.len(),
            parent,
            highlighted: false,
        });
        if expanded {
            collect_tree_rows(
                data,
                id.with(index),
                branch.children,
                depth + 1,
                Some(position),
                rows,
                controlled,
                default_expanded,
            );
        }
    }
}

/// Retain matching nodes and their ancestors. Example: a matching leaf opens its parent.
fn collect_filtered_tree_rows<'a>(
    id: Id,
    branches: &'a [Branch<'a>],
    depth: usize,
    parent: Option<usize>,
    rows: &mut Vec<TreeRow<'a>>,
    query: &str,
) {
    let ascii = query.is_ascii();
    for (index, branch) in branches.iter().enumerate() {
        let highlighted = label_matches(branch.label, query, ascii);
        let expanded = !branch.children.is_empty();
        if !highlighted && !expanded {
            continue;
        }
        let slot = rows.len();
        rows.push(TreeRow {
            branch,
            parent_id: id,
            depth,
            expanded,
            index,
            last_sibling: index + 1 == branches.len(),
            parent,
            highlighted,
        });
        collect_filtered_tree_rows(
            id.with(index),
            branch.children,
            depth + 1,
            Some(slot),
            rows,
            query,
        );
        if !highlighted && rows.len() == slot + 1 {
            rows.pop();
        }
    }
}

/// Rebuild a painted row's controlled path. Example: the first child of the second root yields [1, 0].
fn tree_row_path(rows: &[TreeRow<'_>], position: usize) -> Vec<usize> {
    let mut row = &rows[position];
    let mut result = vec![0; row.depth + 1];
    loop {
        result[row.depth] = row.index;
        let Some(parent) = row.parent else {
            return result;
        };
        row = &rows[parent];
    }
}

/// Runtime presentation for visible rows shared by Tree and TreeSelect.
#[derive(Default)]
struct TreeRowPaint<'a> {
    /// Width for rows hosted in a popup.
    width: Option<f32>,
    /// Keyboard-highlighted row.
    active: Option<usize>,
    /// Tree focus and active path updated by a pointer press.
    keyboard: Option<(Id, &'a mut Option<(Id, usize)>, &'a mut bool)>,
    /// Controls selectable titles by path.
    enabled: Option<&'a dyn Fn(&[usize]) -> bool>,
    /// Search-driven expansion, which keeps branch matches visible.
    searching: bool,
    /// Optional enabled node title color from the popup style.
    option_color: Option<Color32>,
    /// Nonempty folded search query for visible standalone rows.
    search_query: Option<&'a str>,
    /// Permit selecting a branch title independently of its switcher.
    select_branches: bool,
    /// Paint indentation guides.
    show_line: bool,
    /// Replace a leaf elbow with this optional icon.
    leaf_icon: Option<OfficialIcon>,
    /// Resolve the branch disclosure icon from its path and expansion state.
    switcher_icon: Option<&'a dyn Fn(&[usize], bool) -> Option<OfficialIcon>>,
    /// Resolve the icon painted beside the title.
    node_icon: Option<&'a dyn Fn(&[usize]) -> Option<OfficialIcon>>,
    /// Caller-owned expanded paths, when controlled.
    controlled_expansion: Option<&'a mut std::collections::BTreeSet<Vec<usize>>>,
    /// Receives an allowed finalized drop.
    on_drop: Option<&'a dyn Fn(TreeDrop<'_>)>,
    /// Restricts prospective targets.
    allow_drop: Option<&'a dyn Fn(TreeDrop<'_>) -> bool>,
    /// Lazy branch resolution at the viewport boundary.
    loading: Option<BranchLoading<'a>>,
}

/// Paint only the requested rows and resolve a clicked leaf to its controlled path.
/// Example: a click on a clipped-out node creates no new selection.
fn paint_tree_rows(
    ui: &mut Ui,
    rows: &[TreeRow<'_>],
    range: std::ops::Range<usize>,
    id: Id,
    values: &mut TreeValues<'_>,
    mut paint: TreeRowPaint<'_>,
    mut directory: Option<&mut DirectorySelection<'_>>,
) -> bool {
    let mut changed = false;
    let metrics = ThemeMetrics::current(ui);
    let height = metrics.height(Size::Small);
    let single_selection = match values {
        TreeValues::One(path) if !path.is_empty() => Some(tree_node_id(id, path)),
        _ => None,
    };
    let multiple_selection = match values {
        TreeValues::Multiple(paths) => Some(
            paths
                .iter()
                .map(|path| tree_node_id(id, path))
                .collect::<HashSet<_>>(),
        ),
        _ => None,
    };
    let draggable = paint.on_drop.is_some();
    for position in range {
        let TreeRow {
            branch,
            parent_id,
            index,
            depth,
            expanded,
            ..
        } = &rows[position];
        let node = parent_id.with(index);
        let indent = *depth as f32 * height;
        let drag_width = if draggable { height } else { 0.0 };
        let width = paint.width.map_or_else(
            || {
                ui.painter()
                    .layout_no_wrap(
                        branch.label.to_owned(),
                        metrics.font(Size::Middle),
                        Color32::WHITE,
                    )
                    .size()
                    .x
                    + 16.0
            },
            |total| (total - indent - height - drag_width).max(12.0),
        );
        let node_path = (directory.is_some()
            || paint.enabled.is_some()
            || paint.node_icon.is_some()
            || paint.switcher_icon.is_some()
            || paint.loading.is_some())
        .then(|| tree_row_path(rows, position));
        let selected = directory.as_ref().map_or_else(
            || {
                single_selection == Some(node)
                    || multiple_selection
                        .as_ref()
                        .is_some_and(|selected| selected.contains(&node))
            },
            |directory| {
                node_path
                    .as_ref()
                    .is_some_and(|path| directory.selected.contains(path))
            },
        );
        let enabled = paint
            .enabled
            .zip(node_path.as_deref())
            .is_none_or(|(predicate, path)| predicate(path));
        let icon = paint
            .node_icon
            .zip(node_path.as_deref())
            .and_then(|(icon, path)| icon(path));
        let lazy = branch_load_state(
            paint.loading,
            node_path.as_deref().unwrap_or_default(),
            !branch.children.is_empty(),
        );
        let parent = !branch.children.is_empty() || lazy != BranchLoadState::Ready;
        let expanded = if lazy == BranchLoadState::Loading {
            true
        } else {
            *expanded
        };
        let directory_style = directory.as_ref().map(|directory| directory.options);
        let background =
            (directory_style.is_some() || draggable).then(|| ui.painter().add(egui::Shape::Noop));
        let origin = ui.next_widget_position();
        let (title, switch, handle) = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if indent > 0.0 {
                    ui.add_space(indent);
                }
                let handle = draggable.then(|| {
                    let (_, rect) = ui.allocate_space(Vec2::splat(height));
                    if enabled && let Some(icon) = OfficialIcon::find("holder", IconStyle::Outlined)
                    {
                        icon.paint(
                            ui,
                            Rect::from_center_size(rect.center(), Vec2::splat(14.0)),
                            IconColors {
                                primary: Theme::current(ui).muted,
                                secondary: Color32::TRANSPARENT,
                            },
                        );
                    }
                    ui.interact(
                        rect,
                        node.with("drag handle"),
                        if enabled {
                            Sense::drag()
                        } else {
                            Sense::hover()
                        },
                    )
                });
                let (_, switcher_rect) = ui.allocate_space(Vec2::splat(height));
                if paint.show_line {
                    paint_tree_lines(
                        ui,
                        rows,
                        position,
                        switcher_rect,
                        parent || paint.leaf_icon.is_some(),
                    );
                    if !parent && let Some(icon) = paint.leaf_icon {
                        paint_tree_icon(ui, switcher_rect, icon, 14.0, enabled);
                    }
                }
                let switched = parent
                    && if lazy == BranchLoadState::Loading {
                        ui.interact(switcher_rect, node.with("switcher"), Sense::hover())
                            .widget_info(|| {
                                WidgetInfo::labeled(
                                    Role::Status,
                                    true,
                                    format!("Loading {}", branch.label),
                                )
                            });
                        loading_branch_icon(ui, switcher_rect);
                        false
                    } else {
                        if directory_style.is_some() {
                            directory_tree::directory_switcher(
                                ui,
                                node,
                                switcher_rect,
                                branch.label,
                                expanded,
                                selected,
                                enabled,
                            )
                        } else {
                            tree_switcher_with_icon(
                                ui,
                                node,
                                switcher_rect,
                                branch.label,
                                expanded,
                                paint.show_line,
                                paint
                                    .switcher_icon
                                    .zip(node_path.as_deref())
                                    .and_then(|(icon, path)| icon(path, expanded)),
                            )
                        }
                    };
                if let Some(directory) = directory_style {
                    let icon = directory
                        .show_icon
                        .then(|| directory_icon(parent, expanded))
                        .flatten();
                    let row = directory_title(
                        ui,
                        branch.label,
                        vec2(width, height),
                        selected,
                        enabled,
                        icon,
                    );
                    if parent {
                        ui.ctx()
                            .accesskit_node_builder(row.id, |node| node.set_expanded(expanded));
                    }
                    return (row, switched, handle);
                }
                if let Some(icon) = icon {
                    let (_, rect) = ui.allocate_space(Vec2::splat(height));
                    icon.paint(
                        ui,
                        Rect::from_center_size(rect.center(), Vec2::splat(14.0)),
                        IconColors {
                            primary: if enabled {
                                Theme::current(ui).text
                            } else {
                                Theme::current(ui).muted
                            },
                            secondary: Color32::TRANSPARENT,
                        },
                    );
                }
                let highlight = (rows[position].highlighted && enabled)
                    .then(|| Theme::current(ui).primary.normal);
                let theme = Theme::current(ui);
                let highlight_text = |painter: &egui::Painter, rect: Rect| {
                    let text =
                        egui::text::TextFormat::simple(metrics.font(Size::Middle), theme.text);
                    let mut matched = text.clone();
                    matched.color = theme.error.active;
                    let mut job = egui::text::LayoutJob::default();
                    append_cascade_search_label(
                        &mut job,
                        branch.label,
                        paint.search_query.unwrap_or_default(),
                        &text,
                        &matched,
                    );
                    let galley = painter.layout_job(job);
                    painter.galley(
                        pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
                        galley,
                        theme.text,
                    );
                };
                let custom = paint
                    .search_query
                    .filter(|_| enabled)
                    .map(|_| &highlight_text as PickerOptionContent<'_>);
                let row = paint_picker_option(
                    ui,
                    PickerOption {
                        label: branch.label,
                        text: None,
                        selected,
                        active: paint.keyboard.is_none() && paint.active == Some(position),
                        enabled,
                        size: vec2(
                            if icon.is_some() && paint.width.is_some() {
                                (width - height).max(12.0)
                            } else {
                                width
                            },
                            height,
                        ),
                        padding: 8.0,
                        role: if parent && !paint.select_branches {
                            Role::Button
                        } else {
                            Role::TreeItem
                        },
                        suffix: None,
                    },
                    false,
                    highlight.or(paint.option_color),
                    None,
                    draggable,
                    custom,
                );
                if parent {
                    ui.ctx()
                        .accesskit_node_builder(row.id, |node| node.set_expanded(expanded));
                }
                (row, switched, handle)
            })
            .inner;
        if let Some(background) = background.filter(|_| directory_style.is_some()) {
            let theme = Theme::current(ui);
            let fill = if selected {
                theme.primary.normal
            } else if enabled && title.hovered() {
                theme.disabled_fill
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().set(
                background,
                egui::Shape::rect_filled(
                    Rect::from_min_max(origin, title.rect.right_bottom()),
                    metrics.radius(Size::Middle),
                    fill,
                ),
            );
        }
        if enabled && let Some(drop) = paint.on_drop {
            let source = handle
                .as_ref()
                .filter(|handle| handle.drag_started() || handle.dragged())
                .unwrap_or(&title);
            if source.drag_started() {
                source.dnd_set_drag_payload(TreeDrag {
                    tree: id,
                    source: tree_row_path(rows, position),
                });
            }
            if source.dragged() {
                let theme = Theme::current(ui);
                let bounds = Rect::from_min_max(origin, title.rect.right_bottom());
                if let Some(background) = background {
                    ui.painter().set(
                        background,
                        egui::Shape::rect_filled(
                            title.rect,
                            metrics.radius(Size::Middle),
                            theme.primary.background,
                        ),
                    );
                }
                ui.painter().rect_stroke(
                    bounds,
                    metrics.radius(Size::Middle),
                    Stroke::new(1.0, theme.primary.normal),
                    StrokeKind::Inside,
                );
            }
            tree_drop(ui, &title, id, rows, position, drop, paint.allow_drop);
        }
        let activate = title.clicked();
        let modifiers = directory
            .as_ref()
            .map_or(Modifiers::NONE, |_| ui.input(|input| input.modifiers));
        let title_expands = directory_style.is_some_and(|directory| {
            !multiselect_modifier(modifiers)
                && !modifiers.shift
                && match directory.expand_action {
                    DirectoryExpandAction::Click => activate,
                    DirectoryExpandAction::DoubleClick => title.double_clicked(),
                    DirectoryExpandAction::Switcher => false,
                }
        });
        if let Some((keyboard, active, pointer_focus)) = paint.keyboard.as_mut() {
            if switch || activate {
                **active = Some((node, position));
                **pointer_focus = true;
                if !ui.memory(|memory| memory.has_focus(*keyboard)) {
                    ui.memory_mut(|memory| memory.request_focus(*keyboard));
                }
            }
            if paint.active == Some(position) {
                paint_tree_focus(ui, *keyboard, &title, !**pointer_focus);
            }
        }
        if parent
            && !paint.searching
            && (switch || title_expands || (activate && !paint.select_branches))
            && lazy != BranchLoadState::Loading
        {
            let key = node_path.unwrap_or_else(|| tree_row_path(rows, position));
            set_tree_expansion(
                ui,
                &rows[position],
                &key,
                paint.controlled_expansion.as_deref_mut(),
                paint.loading,
                lazy,
                !expanded,
            );
        }
        if let Some(directory) = directory.as_deref_mut() {
            if activate && enabled {
                changed |= directory.select(ui, id, rows, position, modifiers);
            }
        } else if activate && (!parent || paint.select_branches) {
            changed |= values.choose(tree_row_path(rows, position));
        }
    }
    changed
}

/// Draw the continuation of each open sibling group and the current leaf elbow.
/// Example: the last leaf ends its connector at the vertical center of its row.
fn paint_tree_lines(ui: &Ui, rows: &[TreeRow<'_>], position: usize, rect: Rect, parent: bool) {
    let row = &rows[position];
    let stroke = Stroke::new(1.0, Theme::current(ui).border);
    let center = rect.center();
    let bottom = rect.bottom() + ui.spacing().item_spacing.y;
    let mut ancestor = row.parent;
    while let Some(index) = ancestor {
        let ancestor_row = &rows[index];
        if !ancestor_row.last_sibling {
            let x = center.x - (row.depth - ancestor_row.depth) as f32 * rect.width();
            ui.painter().vline(x, rect.top()..=bottom, stroke);
        }
        ancestor = ancestor_row.parent;
    }
    if !parent {
        let end = if row.last_sibling { center.y } else { bottom };
        ui.painter().vline(center.x, rect.top()..=end, stroke);
        ui.painter()
            .hline(center.x..=center.x + rect.width() * 0.4, center.y, stroke);
    }
}

/// Change a branch's expansion. Example: opening an unloaded branch requests its children once.
fn set_tree_expansion(
    ui: &Ui,
    row: &TreeRow<'_>,
    path: &[usize],
    controlled: Option<&mut BTreeSet<Vec<usize>>>,
    loading: Option<BranchLoading<'_>>,
    lazy: BranchLoadState,
    expanded: bool,
) {
    if lazy == BranchLoadState::Loading {
        return;
    }
    if expanded
        && lazy == BranchLoadState::Unloaded
        && let Some(loading) = loading
    {
        (loading.request)(path);
    }
    if let Some(controlled) = controlled {
        if expanded {
            controlled.insert(path.to_vec());
        } else {
            controlled.remove(path);
        }
    } else {
        ui.data_mut(|data| data.insert_temp(row.parent_id.with(row.index), expanded));
    }
    ui.ctx().request_repaint();
}

/// Tree drag payload scoped to its component instance.
struct TreeDrag {
    /// Origin component.
    tree: Id,
    /// Source path during the active drag.
    source: Vec<usize>,
}

/// Paint or emit a validated Tree drop. Example: a release near the top of a row inserts before it.
fn tree_drop(
    ui: &Ui,
    title: &Response,
    tree: Id,
    rows: &[TreeRow<'_>],
    position: usize,
    on_drop: &dyn Fn(TreeDrop<'_>),
    allow_drop: Option<&dyn Fn(TreeDrop<'_>) -> bool>,
) {
    let Some(drag) = title
        .dnd_hover_payload::<TreeDrag>()
        .filter(|drag| drag.tree == tree)
    else {
        return;
    };
    let target = tree_row_path(rows, position);
    if target.starts_with(&drag.source) {
        return;
    }
    let Some(pointer) = ui.ctx().pointer_hover_pos() else {
        return;
    };
    let rect = title.rect;
    let margin = rect.height() * 0.25;
    let placement = if pointer.y < rect.top() + margin {
        TreeDropPlacement::Before
    } else if pointer.y > rect.bottom() - margin {
        TreeDropPlacement::After
    } else {
        TreeDropPlacement::Inside
    };
    let event = TreeDrop {
        source: &drag.source,
        target: &target,
        placement,
    };
    if allow_drop.is_some_and(|allow| !allow(event)) {
        return;
    }
    let color = Theme::current(ui).primary.normal;
    let stroke = Stroke::new(2.0, color);
    match placement {
        TreeDropPlacement::Inside => {
            ui.painter()
                .rect_stroke(rect, 4, stroke, StrokeKind::Inside);
        }
        TreeDropPlacement::Before | TreeDropPlacement::After => {
            let y = if placement == TreeDropPlacement::Before {
                rect.top()
            } else {
                rect.bottom()
            };
            ui.painter()
                .hline((rect.left() + 3.0)..=rect.right(), y, stroke);
            ui.painter()
                .circle_stroke(pos2(rect.left(), y), 3.0, stroke);
        }
    }
    if title.dnd_release_payload::<TreeDrag>().is_some() {
        on_drop(event);
    }
}

/// Paint a Tree's left-hand switcher. Example: selecting the Design arrow expands Design.
fn tree_switcher(
    ui: &Ui,
    id: Id,
    rect: Rect,
    label: &str,
    expanded: bool,
    show_line: bool,
) -> bool {
    tree_switcher_with_icon(ui, id, rect, label, expanded, show_line, None)
}

/// Paint a supplied disclosure icon, or the standard caret. Example: closed branches use a right chevron.
fn tree_switcher_with_icon(
    ui: &Ui,
    id: Id,
    rect: Rect,
    label: &str,
    expanded: bool,
    show_line: bool,
    icon: Option<OfficialIcon>,
) -> bool {
    let theme = Theme::current(ui);
    let response = ui.interact(rect, id.with("switcher"), Sense::click());
    response.widget_info(|| {
        WidgetInfo::labeled(
            Role::Button,
            ui.is_enabled(),
            format!("{} {label}", if expanded { "Collapse" } else { "Expand" }),
        )
    });
    if response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(rect.shrink(2.0), 4, theme.hover_fill);
    }
    let (name, style, size) = match (show_line, expanded) {
        (true, true) => ("minus-square", IconStyle::Outlined, 14.0),
        (true, false) => ("plus-square", IconStyle::Outlined, 14.0),
        (false, true) => ("caret-down", IconStyle::Filled, 10.0),
        (false, false) => ("caret-right", IconStyle::Filled, 10.0),
    };
    if let Some(icon) = icon {
        paint_tree_icon(ui, rect, icon, 14.0, ui.is_enabled());
    } else if let Some(icon) = OfficialIcon::find(name, style) {
        paint_tree_icon(ui, rect, icon, size, ui.is_enabled());
    }
    response.clicked()
}

/// Center an Ant Design icon in the switcher slot. Example: a 14-point glyph fits a 24-point slot.
fn paint_tree_icon(ui: &Ui, rect: Rect, icon: OfficialIcon, size: f32, enabled: bool) {
    let theme = Theme::current(ui);
    let bounds = Rect::from_center_size(rect.center(), Vec2::splat(size));
    icon.paint(
        ui,
        bounds,
        IconColors {
            primary: if enabled { theme.text } else { theme.muted },
            secondary: Color32::TRANSPARENT,
        },
    );
}

/// Resolve a selection path to visible labels. Example: `[0, 1] → "Work / Design"`.
fn branch_labels(mut branches: &[Branch<'_>], path: &[usize]) -> String {
    let mut labels = Vec::with_capacity(path.len());
    for index in path {
        let Some(branch) = branches.get(*index) else {
            break;
        };
        labels.push(branch.label);
        branches = branch.children;
    }
    labels.join(" / ")
}

/// Resolve a caller-owned path to its node. Example: a missing child yields None.
fn tree_branch<'a>(mut branches: &'a [Branch<'a>], path: &[usize]) -> Option<&'a Branch<'a>> {
    let (&last, ancestors) = path.split_last()?;
    for &index in ancestors {
        branches = branches.get(index)?.children;
    }
    branches.get(last)
}
