use std::collections::BTreeSet;

use crate::{
    Button, ComponentDefaults, ComponentTokens, IconColors, IconStyle, OfficialIcon, PopupTrigger,
    Size, Theme, ThemeMetrics,
    selection::{picker_popup_frame, picker_scroll},
    stacking::{PopupType, is_descendant, register, scoped_parent},
    text_metrics::layout_label,
};
use egui::{
    Align, Align2, Color32, EventFilter, Id, Key, PointerButton, Rect, RectAlign, Response, Role,
    Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

mod anchor;
mod breadcrumb;
mod dropdown_state;
mod menu_presentation;
mod steps;
mod tabs_motion;
mod tabs_panel_state;
mod tabs_reorder;

pub use anchor::*;
pub use breadcrumb::*;
pub use dropdown_state::{DropdownPopupState, dropdown_with_popup_state};
pub use menu_presentation::*;
pub use steps::*;
pub use tabs_panel_state::{
    TabsPanelState, tabs_with_panel_state, tabs_with_panel_state_and_extras,
};

/// Link section names to scroll targets. Example: `anchor(ui, &["Introduction", "Examples"])`.
pub fn anchor(ui: &mut Ui, sections: &[&str]) -> Option<usize> {
    let id = ui.next_auto_id().with("anchor");
    let active = ui
        .data(|data| data.get_temp::<usize>(id))
        .filter(|index| *index < sections.len());
    let clicked = anchor_with_active(ui, sections, active);
    ui.data_mut(|data| {
        if let Some(active) = clicked.or(active) {
            data.insert_temp(id, active);
        } else {
            data.remove::<usize>(id);
        }
    });
    clicked
}

/// Render links with a controlled highlight. Example: `Some(1)` highlights the second heading.
pub fn anchor_with_active(ui: &mut Ui, sections: &[&str], active: Option<usize>) -> Option<usize> {
    ui.vertical(|ui| {
        let theme = Theme::current(ui);
        let line_height = ThemeMetrics::current(ui).font(Size::Middle).size * (22.0 / 14.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut target = None;
        for (index, section) in sections.iter().enumerate() {
            let response = nav_label(ui, section, Role::Link, active == Some(index), 18.0, true);
            ui.painter().vline(
                response.rect.left() + 1.0,
                response.rect.y_range(),
                Stroke::new(2.0, theme.hover_fill),
            );
            if active == Some(index) {
                let center = response.rect.center();
                ui.painter().vline(
                    response.rect.left() + 1.0,
                    (center.y - line_height * 0.5)..=(center.y + line_height * 0.5),
                    Stroke::new(2.0, theme.primary.normal),
                );
                ui.ctx()
                    .accesskit_node_builder(response.id, |node| node.set_selected(true));
            }
            if response.clicked() {
                target = Some(index);
            }
        }
        target
    })
    .inner
}

/// Find the latest heading that has reached the top of a scroll viewport.
/// Example: heading positions `[0.0, 150.0, 300.0]` at scroll position `145.0` choose index one.
pub fn active_anchor(
    heading_positions: &[f32],
    scroll_top: f32,
    target_offset: f32,
) -> Option<usize> {
    let threshold = scroll_top + target_offset + 5.0;
    heading_positions
        .iter()
        .enumerate()
        .filter(|(_, top)| **top <= threshold)
        .max_by(|(_, first), (_, second)| first.total_cmp(second))
        .map(|(index, _)| index)
}

/// Scroll a rendered heading into view. Example: `scroll_to_anchor(&heading)`.
pub fn scroll_to_anchor(target: &Response) {
    target.scroll_to_me(Some(Align::Min));
}

/// Draw links to ancestors and the current page. Example: `breadcrumb(ui, &["Home", "Projects"])`.
pub fn breadcrumb(ui: &mut Ui, trail: &[&str]) -> Option<usize> {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let mut selected = None;
        for (index, crumb) in trail.iter().enumerate() {
            if index != 0 {
                nav_label(ui, "/", Role::Label, false, 0.0, false);
            }
            if index + 1 == trail.len() {
                nav_label(ui, crumb, Role::Label, true, 0.0, false);
            } else if nav_label(ui, crumb, Role::Link, false, 4.0, true).clicked() {
                selected = Some(index);
            }
        }
        selected
    })
    .inner
}

/// Choose an action from an anchored list. Example: `dropdown(ui, "Actions", &["Edit", "Copy"])`.
pub fn dropdown(ui: &mut Ui, label: &str, items: &[&str]) -> Option<usize> {
    let button = Button::new(label);
    let button = if let Some(icon) = OfficialIcon::find("down", IconStyle::Outlined) {
        button.icon(icon, crate::IconPlacement::End)
    } else {
        button
    };
    let trigger = ui.add(button);
    let items: Vec<_> = items.iter().map(|label| DropdownItem::new(label)).collect();
    dropdown_on(
        ui,
        &trigger,
        &items,
        DropdownOptions {
            trigger: DropdownTrigger::Click,
            ..DropdownOptions::default()
        },
    )
}

/// Pointer interaction that opens the dropdown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DropdownTrigger {
    /// Open when the pointer enters the trigger.
    #[default]
    Hover,
    /// Toggle on primary click.
    Click,
    /// Open at the secondary click position.
    ContextMenu,
}

/// A dropdown action with independent availability and treatment.
#[derive(Clone, Copy, Debug)]
pub struct DropdownItem<'a> {
    /// Visible action text.
    pub label: &'a str,
    /// Optional icon preceding the text.
    pub icon: Option<OfficialIcon>,
    /// Whether this action can be invoked.
    pub enabled: bool,
    /// Whether to use the destructive action palette.
    pub danger: bool,
}

impl<'a> DropdownItem<'a> {
    /// Create a standard action. Example: `DropdownItem::new("Copy")`.
    pub const fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            enabled: true,
            danger: false,
        }
    }
}

/// Appearance and activation of a dropdown on a caller-owned target.
#[derive(Clone, Copy, Debug)]
pub struct DropdownOptions {
    /// Trigger gesture.
    pub trigger: DropdownTrigger,
    /// Use these triggers together when supplied. An empty slice permits only keyboard or host activation.
    pub triggers: Option<&'static [DropdownTrigger]>,
    /// Preferred alignment and placement.
    pub placement: RectAlign,
    /// Paint Ant's arrow at the edge selected by the popup placement.
    pub arrow: bool,
    /// Align the popup's arrow with the center of its trigger.
    pub arrow_point_at_center: bool,
    /// Release owned popup content and submenu state when the popup closes.
    pub destroy_on_hidden: bool,
    /// Choose fallback alignments when the preferred placement does not fit.
    pub auto_adjust_overflow: bool,
    /// Prevent the popup from opening.
    pub disabled: bool,
}

impl Default for DropdownOptions {
    /// Use the official default hover trigger and bottom-start placement.
    fn default() -> Self {
        Self {
            trigger: DropdownTrigger::Hover,
            triggers: None,
            placement: RectAlign::BOTTOM_START,
            arrow: false,
            arrow_point_at_center: false,
            destroy_on_hidden: false,
            auto_adjust_overflow: true,
            disabled: false,
        }
    }
}

/// Appearance and interaction for a split button and its dropdown.
#[derive(Clone, Copy, Debug)]
pub struct DropdownSplitOptions {
    /// Settings for opening and placing the drop-down menu.
    pub dropdown: DropdownOptions,
    /// Size shared by both buttons. An omitted size follows the provider.
    pub size: Option<Size>,
    /// Color shared by both buttons.
    pub color: crate::ButtonColor,
    /// Surface treatment shared by both buttons.
    pub variant: crate::ButtonVariant,
    /// Disable both the primary action and the dropdown trigger.
    pub disabled: bool,
    /// Show a spinner in the primary action while the menu remains usable.
    pub loading: bool,
    /// Replace the ellipsis in the dropdown trigger.
    pub icon: Option<OfficialIcon>,
}

impl Default for DropdownSplitOptions {
    /// Place the menu at the end of the split button. Example: the default icon is an ellipsis.
    fn default() -> Self {
        Self {
            dropdown: DropdownOptions {
                placement: RectAlign::BOTTOM_END,
                ..DropdownOptions::default()
            },
            size: None,
            color: crate::ButtonColor::Default,
            variant: crate::ButtonVariant::Outlined,
            disabled: false,
            loading: false,
            icon: None,
        }
    }
}

/// Draw a primary action beside an independent menu trigger.
/// Example: use the first response for Save and the selected menu index for Save As.
pub fn dropdown_split(
    ui: &mut Ui,
    label: &str,
    items: &[DropdownItem<'_>],
    options: DropdownSplitOptions,
) -> (Response, Option<usize>) {
    let mut primary = None;
    let mut menu = None;
    crate::space_compact(
        ui,
        2,
        crate::SpaceCompactOptions {
            size: options.size,
            ..Default::default()
        },
        |index, ui| {
            if index == 0 {
                primary = Some(
                    ui.add(
                        Button::new(label)
                            .color(options.color)
                            .variant(options.variant)
                            .enabled(!options.disabled)
                            .loading(options.loading),
                    ),
                );
            } else {
                let name = format!("{label} menu");
                let trigger = options
                    .icon
                    .or_else(|| OfficialIcon::find("ellipsis", IconStyle::Outlined))
                    .map_or_else(|| Button::new("…"), |icon| Button::icon_only(name, icon));
                menu = Some(
                    ui.add(
                        trigger
                            .color(options.color)
                            .variant(options.variant)
                            .enabled(!options.disabled && !options.dropdown.disabled),
                    ),
                );
            }
        },
    );
    let primary = primary.expect("the first compact slot draws the primary action");
    let menu = menu.expect("the second compact slot draws the menu trigger");
    let selected = dropdown_on(
        ui,
        &menu,
        items,
        DropdownOptions {
            disabled: options.disabled || options.dropdown.disabled,
            ..options.dropdown
        },
    );
    (primary, selected)
}

/// Attach a dropdown to a focusable hit target. Example: `ContextMenu` opens at a right click.
pub fn dropdown_on(
    ui: &mut Ui,
    trigger: &Response,
    items: &[DropdownItem<'_>],
    options: DropdownOptions,
) -> Option<usize> {
    show_dropdown(
        ui,
        trigger,
        items,
        options,
        None,
        DropdownSelection::None,
        None,
        None,
    )
    .item
}

/// Caller-owned menu selection.
#[derive(Clone, Copy, Debug, Default)]
pub enum DropdownSelection<'a> {
    /// Each click invokes an action.
    #[default]
    None,
    /// Highlight the selected index, with one selection at a time.
    Single(Option<usize>),
    /// Highlight selected indexes and keep the popup open on selection.
    Multiple(&'a BTreeSet<usize>),
}

/// Source of a requested popup visibility change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropdownOpenSource {
    /// Trigger activation, outside click or keyboard dismissal.
    Trigger,
    /// An action inside the menu.
    Menu,
}

/// One visibility change proposed by the component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropdownOpenChange {
    /// Requested visibility.
    pub open: bool,
    /// Event that caused the change.
    pub source: DropdownOpenSource,
}

/// Actions reported to the dropdown owner for one frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DropdownChanges {
    /// Index of the item activated this frame.
    pub item: Option<usize>,
    /// Requested visibility change.
    pub open_change: Option<DropdownOpenChange>,
    /// Proposed selected indexes after an item activation.
    pub selected: Option<BTreeSet<usize>>,
}

/// Attach a controlled dropdown. Example: update `open` only when the host accepts `open_change`.
pub fn dropdown_controlled(
    ui: &mut Ui,
    trigger: &Response,
    items: &[DropdownItem<'_>],
    options: DropdownOptions,
    open: bool,
    selection: DropdownSelection<'_>,
) -> DropdownChanges {
    show_dropdown(
        ui,
        trigger,
        items,
        options,
        Some(open),
        selection,
        None,
        None,
    )
}

/// Draw custom content around the dropdown menu. Call `menu(ui)` at the desired
/// position inside the popup. Example: render the menu, a divider, and a footer button.
/// Pass `Some(open)` for caller-owned visibility or `None` for automatic visibility.
pub fn dropdown_with_popup(
    ui: &mut Ui,
    trigger: &Response,
    items: &[DropdownItem<'_>],
    options: DropdownOptions,
    open: Option<bool>,
    selection: DropdownSelection<'_>,
    mut render: impl FnMut(&mut Ui, &mut dyn FnMut(&mut Ui)),
) -> DropdownChanges {
    show_dropdown(
        ui,
        trigger,
        items,
        options,
        open,
        selection,
        Some(&mut render),
        None,
    )
}

/// Read a Dropdown's local visibility. Example: opening another portal leaves this value intact.
fn dropdown_is_open(ui: &Ui, popup_id: Id) -> bool {
    let frame = ui.ctx().cumulative_frame_nr();
    ui.data(|data| data.get_temp::<u64>(popup_id.with("dropdown-open")))
        .is_some_and(|seen| frame.saturating_sub(seen) <= 1)
}

/// Clear a Dropdown's visibility flag. Example: an empty menu discards its automatic open state.
fn clear_dropdown_open(ui: &Ui, popup_id: Id) {
    ui.data_mut(|data| data.remove::<u64>(popup_id.with("dropdown-open")));
}

/// Draw custom content and place the original menu inside it.
type DropdownPopupRender<'a> = dyn FnMut(&mut Ui, &mut dyn FnMut(&mut Ui)) + 'a;

/// A hierarchical menu drawn inside the anchored dropdown surface.
struct DropdownTreePopup<'a> {
    /// Whether one of the existing descendant panels owns the pointer.
    hovered_descendant: bool,
    /// Draw the menu and report its interaction, including its separate popup layers.
    draw: &'a mut dyn FnMut(&mut Ui, Id) -> DropdownTreeInteraction,
}

/// Interaction sent by the hierarchical popup content to its dropdown host.
#[derive(Default)]
struct DropdownTreeInteraction {
    /// A descendant panel owns the pointer this frame.
    hovered_descendant: bool,
    /// The chosen leaf closes the complete popup chain.
    close_on_selection: bool,
}

/// Draw the popup and resolve trigger and menu events against the current visibility.
fn show_dropdown(
    ui: &mut Ui,
    trigger: &Response,
    items: &[DropdownItem<'_>],
    options: DropdownOptions,
    controlled: Option<bool>,
    selection: DropdownSelection<'_>,
    render: Option<&mut DropdownPopupRender<'_>>,
    mut tree: Option<DropdownTreePopup<'_>>,
) -> DropdownChanges {
    let popup_id = egui::Popup::default_response_id(trigger);
    if options.disabled
        || (items.is_empty() && render.is_none() && tree.is_none())
        || !trigger.enabled()
    {
        clear_dropdown_open(ui, popup_id);
        return DropdownChanges::default();
    }
    let open = controlled.unwrap_or_else(|| dropdown_is_open(ui, popup_id));
    let uses = |gesture| {
        options
            .triggers
            .map_or(options.trigger == gesture, |triggers| {
                triggers.contains(&gesture)
            })
    };
    let context = uses(DropdownTrigger::ContextMenu);
    let click = uses(DropdownTrigger::Click);
    let keyboard_open = trigger.has_focus()
        && ui.input(|input| {
            input.key_pressed(Key::ArrowDown)
                || input.key_pressed(Key::ArrowUp)
                || context
                    && (input.key_pressed(Key::Menu)
                        || input.modifiers.shift && input.key_pressed(Key::F10))
        });
    let keyboard_click = trigger.clicked() && !trigger.clicked_by(PointerButton::Primary);
    let first_focus = trigger.id.with("initial-menu-focus");
    if keyboard_open || (!open && keyboard_click) {
        ui.data_mut(|data| data.insert_temp(first_focus, true));
    }
    let secondary = context && trigger.secondary_clicked();
    let hover = uses(DropdownTrigger::Hover)
        .then(|| {
            dropdown_hover_with_descendants(
                ui,
                trigger,
                popup_id,
                open,
                tree.as_ref().is_some_and(|tree| tree.hovered_descendant),
            )
        })
        .flatten();
    let requested = if secondary {
        Some(!open)
    } else if keyboard_open || keyboard_click && !open {
        Some(true)
    } else if trigger.clicked() && (click || context && open && !keyboard_click) {
        Some(!open)
    } else {
        hover
    };
    let mut selected = None;
    let pointer_id = popup_id.with("context-position");
    if context && requested == Some(true) && !open {
        let mut anchor = trigger.rect.left_bottom();
        if secondary || trigger.clicked_by(PointerButton::Primary) {
            anchor = trigger.interact_pointer_pos().unwrap_or(anchor);
        } else if !keyboard_open && !keyboard_click {
            anchor = ui
                .input(|input| input.pointer.hover_pos())
                .unwrap_or(anchor);
        }
        if let Some(transform) = ui.ctx().layer_transform_to_global(trigger.layer_id) {
            anchor = transform * anchor;
        }
        ui.data_mut(|data| data.insert_temp(pointer_id, anchor));
    }
    let theme = Theme::current(ui);
    let arrow = options.arrow && !context;
    let mut shown = controlled.unwrap_or(requested.unwrap_or(open));
    let tree_popup = tree.is_some();
    let owns_nested_popups = tree_popup || render.is_some();
    let mut popup = egui::Popup::from_response(trigger)
        .close_behavior(if owns_nested_popups {
            egui::PopupCloseBehavior::IgnoreClicks
        } else {
            egui::PopupCloseBehavior::CloseOnClickOutside
        })
        .align(options.placement)
        .gap(if arrow {
            12.0
        } else if context {
            0.0
        } else {
            4.0
        })
        .frame(picker_popup_frame(ui).shadow(egui::epaint::Shadow {
            offset: [0, 7],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(32),
        }));
    // Each Dropdown owns its open flag. A child Dropdown in popupRender may be
    // visible at the same time, so neither may replace the other's open flag.
    let visibility_id = popup_id.with("dropdown-open");
    popup = popup.open_bool(&mut shown);
    if context && let Some(position) = ui.data(|data| data.get_temp::<egui::Pos2>(pointer_id)) {
        popup = popup.anchor(position);
    }
    if !options.auto_adjust_overflow {
        popup = popup.align_alternatives(&[]);
    }
    let arrow_alignment = if arrow {
        if options.arrow_point_at_center
            && let Some(anchor) = popup.get_anchor_rect()
        {
            let alignment = centered_dropdown_alignment(
                options.placement,
                anchor,
                ui.ctx().content_rect(),
                popup.get_expected_size().unwrap_or_default(),
                options.auto_adjust_overflow,
            );
            popup = popup
                .anchor(centered_dropdown_anchor(anchor, alignment))
                .align(alignment)
                .align_alternatives(&[]);
            Some(alignment)
        } else {
            Some(popup.get_best_align())
        }
    } else {
        None
    };
    let mut tree_interaction = DropdownTreeInteraction::default();
    let popup = popup.show(|ui| {
        register(
            ui.ctx(),
            ui.layer_id(),
            Some(trigger.layer_id),
            PopupType::Dropdown,
        );
        if let Some(tree) = &mut tree {
            tree_interaction = (tree.draw)(ui, first_focus);
            if tree_interaction.close_on_selection {
                ui.close();
            }
            return;
        }
        let metrics = ThemeMetrics::current(ui);
        let width = items
            .iter()
            .fold(
                if context {
                    0.0
                } else {
                    trigger.rect.width() - 8.0
                },
                |width, item| {
                    let label = layout_label(ui, item.label, metrics.font(Size::Middle));
                    width.max(label.width + if item.icon.is_some() { 46.0 } else { 24.0 })
                },
            )
            .min((ui.ctx().content_rect().width() - 8.0).max(24.0));
        let height = (ui.ctx().content_rect().height() - 100.0).max(metrics.height(Size::Middle));
        // The menu owns its row IDs and focus state, so only draw it once per popup.
        let mut render_menu = Some(|ui: &mut Ui| {
            picker_scroll(ui, trigger.id.with("menu-scroll"), height, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.ctx()
                    .accesskit_node_builder(ui.unique_id(), |node| node.set_role(Role::Menu));
                let responses = items
                    .iter()
                    .enumerate()
                    .filter_map(|(index, item)| {
                        let active = match selection {
                            DropdownSelection::None => None,
                            DropdownSelection::Single(current) => Some(current == Some(index)),
                            DropdownSelection::Multiple(current) => Some(current.contains(&index)),
                        };
                        let response =
                            dropdown_menu_action(ui, *item, width, Role::MenuItem, active);
                        if response.clicked() {
                            selected = Some(index);
                            if !matches!(selection, DropdownSelection::Multiple(_)) {
                                ui.close();
                            }
                        }
                        item.enabled.then_some(response)
                    })
                    .collect::<Vec<_>>();
                let focus_at_start = !ui.is_sizing_pass()
                    && ui
                        .data_mut(|data| data.remove_temp::<bool>(first_focus))
                        .unwrap_or(false);
                if focus_at_start && let Some(first) = responses.first() {
                    first.request_focus();
                    ui.memory_mut(|memory| memory.move_focus(Default::default()));
                } else {
                    move_navigation_focus(ui, &responses, true);
                }
            })
        });
        let mut menu = |ui: &mut Ui| {
            if !items.is_empty()
                && let Some(mut render) = render_menu.take()
            {
                render(ui);
            }
        };
        if let Some(render) = render {
            let ctx = ui.ctx().clone();
            scoped_parent(&ctx, ui.layer_id(), || render(ui, &mut menu));
        } else {
            menu(ui);
        }
    });
    // A nested popup lives in another egui layer. Treat every panel as part of
    // the dropdown when resolving an outside click against its root surface.
    if owns_nested_popups
        && open
        && !trigger.contains_pointer()
        && !tree_interaction.hovered_descendant
        && popup
            .as_ref()
            .is_some_and(|popup| !pointer_within_popup(ui, &popup.response))
        && ui.input(|input| input.pointer.any_click())
    {
        shown = false;
    }
    let expanded = controlled.unwrap_or(shown);
    if controlled.is_none() {
        if expanded {
            let frame = ui.ctx().cumulative_frame_nr();
            ui.data_mut(|data| data.insert_temp(visibility_id, frame));
        } else {
            clear_dropdown_open(ui, popup_id);
        }
    }
    let was_dismissed = open && !shown;
    let menu_close = tree_interaction.close_on_selection
        || selected.is_some() && !matches!(selection, DropdownSelection::Multiple(_));
    let open_change = if menu_close {
        Some(DropdownOpenChange {
            open: false,
            source: DropdownOpenSource::Menu,
        })
    } else {
        let changed = if was_dismissed {
            Some(false)
        } else {
            requested.filter(|requested| *requested != open)
        };
        changed.map(|open| DropdownOpenChange {
            open,
            source: DropdownOpenSource::Trigger,
        })
    };
    if let (Some(alignment), Some(popup)) = (arrow_alignment, &popup) {
        draw_dropdown_arrow(&popup.response, alignment, theme.surface);
    }
    ui.ctx().accesskit_node_builder(trigger.id, |node| {
        node.set_expanded(expanded);
        node.set_has_popup(egui::accesskit::HasPopup::Menu);
    });
    if popup.is_some()
        && was_dismissed
        && (menu_close
            || selected.is_some()
            || ui.input(|input| input.key_pressed(Key::Escape))
            || popup.as_ref().is_some_and(|popup| {
                popup.response.should_close() && !popup.response.clicked_elsewhere()
            }))
    {
        trigger.request_focus();
    }
    if trigger.has_focus() {
        lock_navigation_arrows(ui, &trigger, true);
    }
    DropdownChanges {
        item: selected,
        open_change,
        selected: selected.and_then(|index| match selection {
            DropdownSelection::None => None,
            DropdownSelection::Single(_) => Some(BTreeSet::from([index])),
            DropdownSelection::Multiple(current) => {
                let mut next = current.clone();
                if !next.remove(&index) {
                    next.insert(index);
                }
                Some(next)
            }
        }),
    }
}

/// Check the popup and its separately layered children. Example: a click in a submenu stays inside the root.
fn pointer_within_popup(ui: &Ui, popup: &Response) -> bool {
    popup.contains_pointer()
        || ui
            .input(|input| input.pointer.interact_pos())
            .and_then(|point| ui.ctx().layer_id_at(point))
            .is_some_and(|layer| is_descendant(ui.ctx(), layer, popup.layer_id))
}

/// Anchor edge-aligned dropdowns at the center minus the arrow inset. Example: bottom start uses center x minus 20.
fn centered_dropdown_anchor(mut anchor: Rect, alignment: RectAlign) -> Rect {
    let axis = usize::from(alignment.parent.y() == alignment.child.y());
    let factor = if axis == 0 {
        alignment.child.x().to_factor()
    } else {
        alignment.child.y().to_factor()
    };
    let inset = if axis == 0 { 20.0 } else { 16.0 };
    let center = anchor.center()[axis] + (2.0 * factor - 1.0) * inset;
    anchor.min[axis] = center;
    anchor.max[axis] = center;
    anchor
}

/// Find an alignment that fits after shifting each candidate's arrow. Example: flip a bottom-start popup to top-start.
fn centered_dropdown_alignment(
    initial: RectAlign,
    anchor: Rect,
    viewport: Rect,
    expected: egui::Vec2,
    adjust: bool,
) -> RectAlign {
    if !adjust {
        return initial;
    }
    std::iter::once(initial)
        .chain(initial.symmetries())
        .chain(RectAlign::MENU_ALIGNS)
        .find(|align| {
            viewport.contains_rect(align.align_rect(
                &centered_dropdown_anchor(anchor, *align),
                expected,
                12.0,
            ))
        })
        .unwrap_or(initial)
}

/// Draw the arrow for the resolved placement. Example: top-start points down, 20 points from the left.
fn draw_dropdown_arrow(popup: &Response, alignment: RectAlign, fill: Color32) {
    let rect = popup.rect;
    let horizontal = alignment.parent.y() != alignment.child.y();
    let (center, outward) = if horizontal {
        let inset = 20.0_f32.min(rect.width() * 0.5);
        let x = egui::lerp(
            (rect.left() + inset)..=(rect.right() - inset),
            alignment.child.x().to_factor(),
        );
        if alignment.child.y() == Align::Min {
            (pos2(x, rect.top()), vec2(0.0, -1.0))
        } else {
            (pos2(x, rect.bottom()), vec2(0.0, 1.0))
        }
    } else if alignment.parent.x() != alignment.child.x() {
        let inset = 16.0_f32.min(rect.height() * 0.5);
        let y = egui::lerp(
            (rect.top() + inset)..=(rect.bottom() - inset),
            alignment.child.y().to_factor(),
        );
        if alignment.child.x() == Align::Min {
            (pos2(rect.left(), y), vec2(-1.0, 0.0))
        } else {
            (pos2(rect.right(), y), vec2(1.0, 0.0))
        }
    } else {
        return;
    };
    let tangent = vec2(outward.y, -outward.x);
    // The official arrow is 16 points across with a small round at its point.
    let points = vec![
        center - 8.0 * tangent,
        center + 5.6 * outward - 1.4 * tangent,
        center + 6.4 * outward,
        center + 5.6 * outward + 1.4 * tangent,
        center + 8.0 * tangent,
    ];
    popup
        .ctx
        .layer_painter(popup.layer_id)
        .add(egui::Shape::convex_polygon(points, fill, Stroke::NONE));
}

/// Delay a hover close while the pointer traverses the small gap to the popup.
/// Example: a 4-point gap between the button and menu leaves enough time to enter the menu.
fn dropdown_hover(ui: &Ui, trigger: &Response, popup: Id, open: bool) -> Option<bool> {
    dropdown_hover_with_descendants(ui, trigger, popup, open, false)
}

/// Include cascading panels in the hover area. Example: hovering Export keeps the root open.
fn dropdown_hover_with_descendants(
    ui: &Ui,
    trigger: &Response,
    popup: Id,
    open: bool,
    hovered_descendant: bool,
) -> Option<bool> {
    let hovered = hovered_descendant
        || trigger.hovered()
        || ui
            .ctx()
            .read_response(popup)
            .is_some_and(|response| pointer_within_popup(ui, &response));
    let reached = popup.with("hover-time");
    let entered = popup.with("hover-entered");
    let now = ui.input(|input| input.time);
    if hovered {
        ui.data_mut(|data| data.insert_temp(reached, now));
        let fresh = ui.data_mut(|data| {
            let previous = data.get_temp::<bool>(entered).unwrap_or(false);
            data.insert_temp(entered, true);
            !previous
        });
        return (fresh && !open).then_some(true);
    }
    ui.data_mut(|data| data.insert_temp(entered, false));
    let Some(last) = ui.data(|data| data.get_temp::<f64>(reached)) else {
        return None;
    };
    let delay = 0.1 - (now - last);
    if open && delay > 0.0 {
        ui.ctx().request_repaint_after_secs(delay as f32);
    }
    if open && delay <= 0.0 {
        ui.data_mut(|data| data.remove::<f64>(reached));
        return Some(false);
    }
    None
}

/// Draw a menu row with optional caller-owned selected state.
fn dropdown_menu_action(
    ui: &mut Ui,
    item: DropdownItem<'_>,
    width: f32,
    role: Role,
    selected: Option<bool>,
) -> Response {
    let metrics = ThemeMetrics::current(ui);
    let enabled = item.enabled && ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, metrics.height(Size::Middle)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    paint_dropdown_row(ui, rect, response, item, role, selected, false, None)
}

/// Draw a flat action or a submenu title. Example: a submenu reserves space for its right arrow.
fn paint_dropdown_row(
    ui: &Ui,
    rect: Rect,
    response: Response,
    item: DropdownItem<'_>,
    role: Role,
    selected: Option<bool>,
    submenu: bool,
    extra: Option<MenuAdornment<'_>>,
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let enabled = item.enabled && ui.is_enabled();
    let painter = ui.painter().with_clip_rect(rect);
    if selected == Some(true) && !submenu {
        let fill = if enabled && response.hovered() {
            theme.primary.background_hover
        } else {
            theme.primary.background
        };
        painter.rect_filled(rect, metrics.radius(Size::Small), fill);
    } else if enabled && (response.hovered() || response.has_focus()) {
        painter.rect_filled(rect, metrics.radius(Size::Small), theme.disabled_fill);
    }
    let color = if !enabled {
        theme.muted
    } else if item.danger {
        theme.error.normal
    } else if selected == Some(true) {
        theme.primary.normal
    } else {
        theme.text
    };
    let mut position = pos2(rect.left() + 12.0, rect.center().y);
    if let Some(icon) = item.icon {
        icon.paint(
            ui,
            Rect::from_center_size(position + vec2(7.0, 0.0), vec2(14.0, 14.0)),
            IconColors {
                primary: color,
                secondary: Color32::TRANSPARENT,
            },
        );
        position.x += 22.0;
    }
    let arrow_space = if submenu { 24.0 } else { 12.0 };
    let extra_space = menu_extra_width(extra);
    let label_width = (rect.right() - position.x - arrow_space - extra_space).max(0.0);
    let label_clip = Rect::from_min_max(rect.min, pos2(position.x + label_width, rect.bottom()));
    let label = layout_label(ui, item.label, metrics.font(Size::Middle));
    let position = Align2::LEFT_CENTER
        .anchor_size(position, label.galley.size())
        .min;
    painter
        .with_clip_rect(label_clip)
        .galley(position, label.galley, color);
    let extra_bounds = Rect::from_min_max(
        pos2(
            (position.x + label_width).min(rect.right() - arrow_space),
            rect.top(),
        ),
        pos2(rect.right() - arrow_space, rect.bottom()),
    );
    paint_menu_extra(ui, extra_bounds, extra, theme.muted);
    if submenu && let Some(icon) = OfficialIcon::find("right", IconStyle::Outlined) {
        icon.paint(
            ui,
            Rect::from_center_size(pos2(rect.right() - 14.0, rect.center().y), vec2(12.0, 12.0)),
            IconColors {
                primary: if enabled {
                    theme.secondary_text()
                } else {
                    theme.muted
                },
                secondary: Color32::TRANSPARENT,
            },
        );
    }
    response.widget_info(|| WidgetInfo::labeled(role, enabled, item.label));
    if let Some(selected) = selected {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_selected(selected));
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Render a menu with active highlighting. Example: `menu(ui, &["Home", "Settings"], &mut current, true)`.
pub fn menu(ui: &mut Ui, labels: &[&str], selected: &mut usize, vertical: bool) -> bool {
    let Some(choice) = menu_choice(ui, labels, *selected, vertical) else {
        return false;
    };
    let changed = *selected != choice;
    *selected = choice;
    changed
}

/// One entry in an inline navigation menu.
#[derive(Clone, Copy)]
pub enum MenuEntry<'a> {
    /// An actionable leaf such as Projects.
    Item {
        /// Unique key stored as the selected value.
        key: &'a str,
        /// Visible name and accessible label.
        label: &'a str,
        /// Optional icon displayed before the label.
        icon: Option<OfficialIcon>,
        /// Whether the item ignores selection and keyboard navigation.
        disabled: bool,
        /// Display the destructive action colors.
        danger: bool,
    },
    /// A disclosure row that expands inline.
    SubMenu {
        /// Unique key stored in the set of open submenus.
        key: &'a str,
        /// Visible name and accessible label.
        label: &'a str,
        /// Optional icon displayed before the label.
        icon: Option<OfficialIcon>,
        /// Whether the submenu ignores expansion and keyboard navigation.
        disabled: bool,
        /// Items displayed when the submenu is open.
        children: &'a [MenuEntry<'a>],
    },
    /// A label grouping the following entries at the same indentation.
    Group {
        /// Visible heading for the group.
        label: &'a str,
        /// Entries under the heading.
        children: &'a [MenuEntry<'a>],
    },
    /// A horizontal separator.
    Divider,
    /// A dashed horizontal separator.
    DashedDivider,
}

impl<'a> MenuEntry<'a> {
    /// Create an enabled text-only item. Example: `MenuEntry::item("inbox", "Inbox")`.
    pub const fn item(key: &'a str, label: &'a str) -> Self {
        Self::Item {
            key,
            label,
            icon: None,
            disabled: false,
            danger: false,
        }
    }
}

/// Configuration for a Dropdown with grouped items and floating submenus.
#[derive(Clone, Copy, Default)]
pub struct DropdownMenuOptions<'a> {
    /// Trigger gestures and placement of the outer dropdown.
    pub popup: DropdownOptions,
    /// Display the dropdown according to caller-owned state when provided.
    pub open: Option<bool>,
    /// Control the active submenu path, listed from the root to its deepest title.
    pub open_path: Option<&'a [&'a str]>,
    /// Control which submenu keys remain open. Takes precedence over `open_path` when supplied.
    pub open_keys: Option<&'a BTreeSet<String>>,
    /// Selected leaf keys, used for highlighting and selection requests.
    pub selected_keys: Option<&'a BTreeSet<String>>,
    /// Produce selection changes in addition to leaf click events.
    pub selectable: bool,
    /// Toggle selected leaves and keep the popup open after activation.
    pub multiple: bool,
    /// Gesture for opening a submenu title inside the dropdown.
    pub submenu_trigger: DropdownTrigger,
    /// Shared per-key presentation, including the trailing extra on Dropdown actions.
    pub presentation: MenuPresentation<'a>,
}

/// Changes requested by a Dropdown with hierarchical menu entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DropdownMenuChanges<'a> {
    /// Activated leaf key and its containing submenu keys.
    pub click: Option<MenuClick<'a>>,
    /// Replacement selected keys when selection is enabled.
    pub selection: Option<MenuSelectionChange>,
    /// Outer dropdown visibility and the source of the change.
    pub open_change: Option<DropdownOpenChange>,
    /// Replacement active submenu path, listed from the root to its deepest title.
    pub open_path: Option<Vec<String>>,
    /// Proposed open keys when the caller controls multiple submenu branches.
    pub open_keys: Option<BTreeSet<String>>,
}

/// Attach a grouped Dropdown to a caller-owned trigger.
/// Example: a submenu named Export contains the PDF and CSV leaf actions.
pub fn dropdown_menu<'a>(
    ui: &mut Ui,
    trigger: &Response,
    entries: &[MenuEntry<'a>],
    options: DropdownMenuOptions<'_>,
) -> DropdownMenuChanges<'a> {
    if entries.is_empty() {
        clear_dropdown_open(ui, egui::Popup::default_response_id(trigger));
        return DropdownMenuChanges::default();
    }
    let id = egui::Popup::default_response_id(trigger);
    let state_id = id.with("menu-path");
    let mut path = ui
        .data_mut(|data| data.remove_temp::<Vec<OpenMenuLevel>>(state_id))
        .unwrap_or_default();
    if options.open_keys.is_some() {
        path.clear();
    } else if let Some(keys) = options.open_path {
        match_open_menu_path(ui, id, &mut path, keys);
    }
    let previous_path = menu_path_keys(&path, path.len());
    let panel_ids = id.with("visible-submenu-panels");
    let previous_panels = ui
        .data_mut(|data| data.remove_temp::<Vec<Id>>(panel_ids))
        .unwrap_or_default();
    let hovered_descendant = path
        .iter()
        .map(|level| level.anchor)
        .chain(previous_panels)
        .any(|anchor| {
            ui.ctx()
                .read_response(anchor.with("popup"))
                .is_some_and(|response| {
                    ui.ctx()
                        .rect_contains_pointer(response.layer_id, response.rect)
                })
        });
    let selected = options
        .selected_keys
        .map_or(MenuSelection::Single(None), MenuSelection::Set);
    let keep_open = options.selectable && options.multiple;
    let mut changes = DropdownMenuChanges::default();
    let mut drawn = false;
    let mut visible_panels = Vec::new();
    let mut draw = |ui: &mut Ui, first_focus: Id| {
        drawn = true;
        let mut cascade = MenuCascade {
            selected,
            trigger: options.submenu_trigger,
            path: &mut path,
            action: None,
            outside: options.open.is_none()
                && options.open_keys.is_none()
                && ui.input(|input| input.pointer.any_pressed()),
            placement: MenuPlacement::Dropdown,
            root_placement: MenuPlacement::Dropdown,
            restore_on_select: !keep_open,
            requested_path: options
                .open_path
                .filter(|_| options.open_keys.is_none())
                .is_some()
                .then_some(&mut changes.open_path),
            controlled_keys: options.open_keys.map(|keys| ControlledSubmenus {
                keys,
                proposed: &mut changes.open_keys,
                visible: Some(&mut visible_panels),
            }),
            presentation: options.presentation,
            branch_keys: Vec::new(),
        };
        let min_width = if options.popup.trigger == DropdownTrigger::ContextMenu
            || options
                .popup
                .triggers
                .is_some_and(|triggers| triggers.contains(&DropdownTrigger::ContextMenu))
        {
            0.0
        } else {
            trigger.rect.width() - 8.0
        };
        let viewport = ui.ctx().content_rect();
        let width = floating_dropdown_width(ui, entries, 0, options.presentation)
            .max(min_width)
            .min((viewport.width() - 8.0).max(24.0));
        let hovered_descendant = picker_scroll(
            ui,
            id.with("menu-scroll"),
            (viewport.height() - 100.0).max(32.0),
            |ui| cascade.dropdown_rows(ui, entries, id, width, first_focus),
        );
        let mut close_on_selection = false;
        if let Some(MenuAction::Select(key)) = cascade.action {
            let mut key_path = Vec::new();
            menu_key_path(entries, key, &mut key_path);
            changes.click = Some(MenuClick { key, key_path });
            if options.selectable {
                changes.selection = Some(menu_selection_change(
                    options.selected_keys,
                    options.multiple,
                    key,
                ));
            }
            close_on_selection = !keep_open;
            if !options.multiple && options.open_keys.is_some_and(|keys| !keys.is_empty()) {
                changes.open_keys = Some(BTreeSet::new());
            }
        }
        DropdownTreeInteraction {
            hovered_descendant,
            close_on_selection,
        }
    };
    let popup = show_dropdown(
        ui,
        trigger,
        &[],
        options.popup,
        options.open,
        DropdownSelection::None,
        None,
        Some(DropdownTreePopup {
            hovered_descendant,
            draw: &mut draw,
        }),
    );
    changes.open_change = popup.open_change;
    let expanded = !options.popup.disabled
        && trigger.enabled()
        && options.open.unwrap_or_else(|| dropdown_is_open(ui, id));
    if !expanded && options.popup.destroy_on_hidden {
        path.clear();
        visible_panels.clear();
        if !previous_path.is_empty() && options.open_path.is_none() && options.open_keys.is_none() {
            changes.open_path = Some(Vec::new());
        }
    } else if !drawn {
        visible_panels.clear();
    } else if options.open_path.is_none() && options.open_keys.is_none() {
        let next_path = menu_path_keys(&path, path.len());
        if next_path != previous_path {
            changes.open_path = Some(next_path);
        }
    }
    ui.data_mut(|data| {
        data.insert_temp(state_id, path);
        data.insert_temp(panel_ids, visible_panels);
    });
    changes
}

/// Compute a leaf's requested selection. Example: a selected multiple key toggles off.
fn menu_selection_change(
    selected: Option<&BTreeSet<String>>,
    multiple: bool,
    key: &str,
) -> MenuSelectionChange {
    let existed = selected.is_some_and(|keys| keys.contains(key));
    let mut next = if multiple {
        selected.cloned().unwrap_or_default()
    } else {
        BTreeSet::new()
    };
    if existed && multiple {
        next.remove(key);
    } else {
        next.insert(key.to_owned());
    }
    MenuSelectionChange {
        selected_keys: next,
        selected: !existed,
    }
}

/// Render a hierarchical inline menu with caller-owned selection and open keys.
/// Example: `inline_menu(ui, id, &items, &mut selected, &mut open, 256.0)`.
/// Returns true when activation changes the selection or opens/closes a branch.
pub fn inline_menu<'a>(
    ui: &mut Ui,
    id: Id,
    entries: &[MenuEntry<'a>],
    selected: &mut Option<String>,
    open: &mut BTreeSet<String>,
    width: f32,
) -> bool {
    match inline_menu_action(
        ui,
        id,
        entries,
        MenuSelection::Single(selected.as_deref()),
        open,
        InlineMenuOptions {
            width,
            ..InlineMenuOptions::default()
        },
        MenuPresentation::default(),
    ) {
        Some(MenuAction::Toggle(key)) => {
            if !open.remove(key) {
                open.insert(key.to_owned());
            }
            true
        }
        Some(MenuAction::Select(key)) if selected.as_deref() != Some(key) => {
            *selected = Some(key.to_owned());
            true
        }
        _ => false,
    }
}

/// Selection behavior and layout of an inline menu.
#[derive(Clone, Copy, Debug)]
pub struct InlineMenuOptions {
    /// Preferred width, clamped to the parent's available space.
    pub width: f32,
    /// Extra horizontal inset per level.
    pub indent: f32,
    /// Allow selected rows to change after activation.
    pub selectable: bool,
    /// Toggle individual keys instead of replacing the entire selection.
    pub multiple: bool,
    /// Render icon-only rows with submenus beside the collapsed menu.
    pub collapsed: bool,
    /// Pointer gesture for opening a collapsed submenu. Hover is the default.
    pub collapsed_trigger: DropdownTrigger,
}

impl Default for InlineMenuOptions {
    /// Match normal inline mode. Example: indent each level by 24 points.
    fn default() -> Self {
        Self {
            width: 256.0,
            indent: 24.0,
            selectable: true,
            multiple: false,
            collapsed: false,
            collapsed_trigger: DropdownTrigger::Hover,
        }
    }
}

/// Identity and hierarchy for a leaf activation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuClick<'a> {
    /// Activated leaf key.
    pub key: &'a str,
    /// Leaf key followed by enclosing submenu keys from nearest to farthest.
    pub key_path: Vec<&'a str>,
}

/// Selection requested by one leaf activation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuSelectionChange {
    /// Keys that would be selected if the request is accepted.
    pub selected_keys: BTreeSet<String>,
    /// True when the activated leaf would be selected, false when deselected.
    pub selected: bool,
}

/// Interaction from a frame of an inline menu with caller-owned state.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MenuChanges<'a> {
    /// The clicked leaf, including clicks when selection is disabled.
    pub click: Option<MenuClick<'a>>,
    /// The requested selection, if one was generated.
    pub selection: Option<MenuSelectionChange>,
    /// The clicked submenu title, when a branch was toggled.
    pub title_click: Option<&'a str>,
    /// The new open-key set after a branch opens or closes.
    pub open_keys: Option<BTreeSet<String>>,
}

/// Root layout of a menu with floating submenus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuOrientation {
    /// Stack labeled rows and open the first submenu beside its title.
    #[default]
    Vertical,
    /// Arrange the root in a menubar and open the first submenu below its title.
    Horizontal,
}

/// Appearance and interaction of a regular menu with floating submenus.
#[derive(Clone, Copy, Debug)]
pub struct MenuOptions<'a> {
    /// Root layout. Nested floating panels always stack rows.
    pub orientation: MenuOrientation,
    /// Preferred root width. Defaults to 256 points vertically or the available width horizontally.
    pub width: Option<f32>,
    /// Pointer gesture for floating panels.
    pub trigger: DropdownTrigger,
    /// Caller-owned open submenu keys. Supplying a set allows independent branches to stay open.
    /// Include [`MENU_OVERFLOW_KEY`] to open the horizontal overflow panel.
    pub open_keys: Option<&'a BTreeSet<String>>,
    /// Emit selection requests when activating a leaf.
    pub selectable: bool,
    /// Toggle individual selected keys.
    pub multiple: bool,
}

impl Default for MenuOptions<'_> {
    /// Use normal vertical mode with hover submenus.
    fn default() -> Self {
        Self {
            orientation: MenuOrientation::Vertical,
            width: None,
            trigger: DropdownTrigger::Hover,
            open_keys: None,
            selectable: true,
            multiple: false,
        }
    }
}

/// Show a menu with floating submenus. Example: a Projects menu opens Reports alongside it.
pub fn menu_with<'a>(
    ui: &mut Ui,
    id: Id,
    entries: &'a [MenuEntry<'a>],
    selected_keys: &BTreeSet<String>,
    options: MenuOptions<'_>,
) -> MenuChanges<'a> {
    menu_presented(
        ui,
        id,
        entries,
        selected_keys,
        options,
        MenuPresentation::default(),
    )
}

/// Draw a floating menu with component and branch presentation settings.
/// Example: change the close delay while preserving controlled open keys.
pub fn menu_presented<'a>(
    ui: &mut Ui,
    id: Id,
    entries: &'a [MenuEntry<'a>],
    selected_keys: &BTreeSet<String>,
    options: MenuOptions<'_>,
    presentation: MenuPresentation<'_>,
) -> MenuChanges<'a> {
    let selection = MenuSelection::Set(selected_keys);
    let mut changes = MenuChanges::default();
    let available = ui.available_width().max(0.0);
    let vertical = options.orientation == MenuOrientation::Vertical;
    let width = options
        .width
        .unwrap_or(if vertical { 256.0 } else { available })
        .clamp(0.0, available);
    let state_id = id.with("floating-menu");
    let mut path = ui
        .data_mut(|data| data.remove_temp::<Vec<OpenMenuLevel>>(state_id))
        .unwrap_or_default();
    if options.open_keys.is_some() {
        path.clear();
    }
    let previous_keys = menu_path_keys(&path, path.len());
    let mut rows = Vec::new();
    let branches = if vertical {
        draw_vertical_floating_menu(
            ui,
            id,
            entries,
            selection,
            options
                .open_keys
                .map_or(MenuOpen::Path(&path), MenuOpen::Set),
            width,
            &mut rows,
            presentation,
        )
    } else {
        draw_horizontal_floating_menu(
            ui,
            id,
            entries,
            selection,
            path.first().map(|level| level.anchor),
            options.open_keys,
            width,
            &mut rows,
            presentation,
        )
    };
    if ui.is_sizing_pass() {
        ui.data_mut(|data| data.insert_temp(state_id, path));
        return changes;
    }
    let responses = enabled_menu_rows(&rows);
    move_navigation_focus(ui, &responses, vertical);
    lock_menu_cascade_arrows(ui, &responses);
    let clear_after_selection = if options.open_keys.is_some() {
        !options.multiple
    } else {
        !(options.selectable && options.multiple)
    };
    let root_hovered = rows.iter().any(|(_, response)| response.contains_pointer());
    let mut cascade = MenuCascade {
        selected: selection,
        trigger: options.trigger,
        path: &mut path,
        action: None,
        outside: ui.input(|input| input.pointer.any_pressed())
            && (options.open_keys.is_none() || !root_hovered),
        placement: MenuPlacement::Popup,
        root_placement: if vertical {
            MenuPlacement::VerticalRoot
        } else {
            MenuPlacement::HorizontalRoot
        },
        restore_on_select: clear_after_selection,
        requested_path: None,
        presentation,
        branch_keys: Vec::new(),
        controlled_keys: options.open_keys.map(|keys| ControlledSubmenus {
            keys,
            proposed: &mut changes.open_keys,
            visible: None,
        }),
    };
    cascade.level(ui, &branches, 0);
    let action = cascade.action.or_else(|| {
        rows.iter()
            .find(|(_, response)| response.clicked())
            .map(|(action, _)| *action)
    });
    match action {
        Some(MenuAction::Select(key)) => {
            let mut key_path = Vec::new();
            menu_key_path(entries, key, &mut key_path);
            changes.click = Some(MenuClick { key, key_path });
            if options.selectable {
                changes.selection = Some(menu_selection_change(
                    Some(selected_keys),
                    options.multiple,
                    key,
                ));
            }
            if clear_after_selection {
                path.clear();
                if options.open_keys.is_some_and(|keys| !keys.is_empty()) {
                    changes.open_keys = Some(BTreeSet::new());
                }
            }
        }
        Some(MenuAction::Title(key)) if key != MENU_OVERFLOW_KEY => changes.title_click = Some(key),
        _ => {}
    }
    let next_keys = menu_path_keys(&path, path.len());
    if next_keys != previous_keys {
        changes.open_keys = Some(
            next_keys
                .into_iter()
                .filter(|key| key != MENU_OVERFLOW_KEY)
                .collect(),
        );
    }
    ui.data_mut(|data| data.insert_temp(state_id, path));
    changes
}

/// Draw labeled rows for the regular vertical mode.
fn draw_vertical_floating_menu<'a>(
    ui: &mut Ui,
    id: Id,
    entries: &[MenuEntry<'a>],
    selected: MenuSelection<'_>,
    open: MenuOpen<'_>,
    width: f32,
    rows: &mut Vec<(MenuAction<'a>, Response)>,
    presentation: MenuPresentation<'_>,
) -> Vec<MenuBranch<'a>> {
    let background = ui.painter().add(egui::Shape::Noop);
    let surface = ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.set_width(width);
        ui.add_space(4.0);
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(Role::Menu);
            node.set_orientation(egui::accesskit::Orientation::Vertical);
        });
        let mut menu = InlineMenu {
            id,
            width,
            selected,
            indent: 16.0,
            open,
            rows,
            placement: MenuPlacement::VerticalRoot,
            branches: Vec::new(),
            presentation,
        };
        menu.entries(ui, entries, 0);
        menu.branches
    });
    paint_menu_surface(ui, background, surface.response.rect, presentation);
    paint_menu_root_rule(ui, surface.response.rect, presentation.theme, false);
    surface.inner
}

/// Ant Design's horizontal overflow submenu key. Example: `"rc-menu-more"` opens More.
pub const MENU_OVERFLOW_KEY: &str = "rc-menu-more";

/// Draw the horizontal roots and place overflowed entries in a floating More panel.
fn draw_horizontal_floating_menu<'a>(
    ui: &mut Ui,
    id: Id,
    entries: &'a [MenuEntry<'a>],
    selected: MenuSelection<'_>,
    open: Option<Id>,
    open_keys: Option<&BTreeSet<String>>,
    width: f32,
    rows: &mut Vec<(MenuAction<'a>, Response)>,
    presentation: MenuPresentation<'_>,
) -> Vec<MenuBranch<'a>> {
    let metrics = ThemeMetrics::current(ui);
    let font = metrics.font(Size::Middle);
    let height = (metrics.height(Size::Large) * 1.15).round();
    let widths: Vec<_> = entries
        .iter()
        .map(|entry| match entry {
            MenuEntry::Item {
                key, label, icon, ..
            }
            | MenuEntry::SubMenu {
                key, label, icon, ..
            } => {
                layout_label(ui, label, font.clone()).width
                    + 32.0
                    + if icon.is_some() { 24.0 } else { 0.0 }
                    + menu_extra_width(presentation.item(key).extra)
            }
            MenuEntry::Group { label, .. } => layout_label(ui, label, font.clone()).width + 32.0,
            MenuEntry::Divider | MenuEntry::DashedDivider => 0.0,
        })
        .collect();
    let more_width = (font.size + 32.0).min(width);
    let visible = if widths.iter().sum::<f32>() <= width {
        entries.len()
    } else {
        let mut remaining = width - more_width;
        widths
            .iter()
            .take_while(|&&row| {
                remaining -= row;
                remaining >= 0.0
            })
            .count()
    };
    let background = ui.painter().add(egui::Shape::Noop);
    let bar = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.set_min_size(vec2(width, height + 1.0));
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(Role::MenuBar);
            node.set_orientation(egui::accesskit::Orientation::Horizontal);
        });
        let mut branches = Vec::new();
        for (&entry, width) in entries[..visible].iter().zip(widths) {
            let (key, label, icon, disabled, danger, children) = match entry {
                MenuEntry::Item {
                    key,
                    label,
                    icon,
                    disabled,
                    danger,
                } => (key, label, icon, disabled, danger, None),
                MenuEntry::SubMenu {
                    key,
                    label,
                    icon,
                    disabled,
                    children,
                } => (key, label, icon, disabled, false, Some(children)),
                MenuEntry::Group { label, children } => {
                    (label, label, None, false, false, Some(children))
                }
                MenuEntry::Divider | MenuEntry::DashedDivider => continue,
            };
            let row_id = id.with(key);
            let row = InlineMenuRow {
                key,
                label,
                icon,
                disabled,
                danger,
                indent: 16.0,
                selected: children.map_or_else(
                    || selected.contains(key),
                    |entries| menu_has_selected(entries, selected),
                ),
                expanded: children.map(|_| {
                    open == Some(row_id) || open_keys.is_some_and(|keys| keys.contains(key))
                }),
                placement: MenuPlacement::HorizontalRoot,
                group_depth: 0,
                theme: presentation.theme,
                expand_icon: None,
                expand_icon_render: None,
                extra: presentation.item(key).extra,
            };
            let response = draw_menubar_row(ui, row_id, width, height, &row, false);
            if let Some(children) = children {
                branches.push(MenuBranch {
                    key,
                    label,
                    title: response.clone(),
                    children,
                });
                rows.push((MenuAction::Title(key), response));
            } else {
                rows.push((MenuAction::Select(key), response));
            }
        }
        if visible < entries.len() && more_width > 0.0 {
            let children = &entries[visible..];
            let more_id = id.with(MENU_OVERFLOW_KEY);
            let label = "More menu items";
            let row = InlineMenuRow {
                key: MENU_OVERFLOW_KEY,
                label,
                icon: presentation
                    .overflow_icon
                    .or_else(|| OfficialIcon::find("ellipsis", IconStyle::Outlined)),
                disabled: false,
                danger: false,
                indent: 16.0,
                selected: menu_has_selected(children, selected),
                expanded: Some(
                    open == Some(more_id)
                        || open_keys.is_some_and(|keys| keys.contains(MENU_OVERFLOW_KEY)),
                ),
                placement: MenuPlacement::HorizontalRoot,
                group_depth: 0,
                theme: presentation.theme,
                expand_icon: None,
                expand_icon_render: presentation.overflow_icon_render,
                extra: None,
            };
            let response = draw_menubar_row(ui, more_id, more_width, height, &row, true);
            branches.push(MenuBranch {
                key: MENU_OVERFLOW_KEY,
                label,
                title: response.clone(),
                children,
            });
            rows.push((MenuAction::Title(MENU_OVERFLOW_KEY), response));
        }
        branches
    });
    paint_menu_surface(ui, background, bar.response.rect, presentation);
    paint_menu_root_rule(ui, bar.response.rect, presentation.theme, true);
    bar.inner
}

/// Paint one menubar target without a visible expand arrow, matching normal horizontal Menu.
fn draw_menubar_row(
    ui: &mut Ui,
    id: Id,
    width: f32,
    height: f32,
    row: &InlineMenuRow<'_>,
    icon_only: bool,
) -> Response {
    let theme = menu_theme(ui, row.theme);
    let metrics = ThemeMetrics::current(ui);
    let font = metrics.font(Size::Middle);
    let (_, rect) = ui.allocate_space(vec2(width, height));
    let enabled = ui.is_enabled() && !row.disabled;
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let current = row.selected || response.hovered();
    let open = row.expanded == Some(true);
    let color = if row.theme == Some(MenuTheme::Dark) {
        dark_menu_ink(enabled, current || open, row.danger, theme)
    } else if !enabled {
        theme.muted
    } else if row.danger {
        theme.error.normal
    } else if current {
        theme.primary.normal
    } else {
        theme.text
    };
    if row.theme == Some(MenuTheme::Dark) && enabled && row.selected {
        ui.painter().rect_filled(rect, 0, theme.primary.normal);
    }
    let inset = 16.0_f32.min(width * 0.5);
    let left = rect.left() + inset;
    if icon_only && let Some(paint) = row.expand_icon_render {
        paint(
            ui,
            row.icon_context(
                Rect::from_center_size(rect.center(), egui::Vec2::splat(font.size)),
                color,
                enabled,
            ),
        );
    } else if let Some(icon) = row.icon {
        let center = if icon_only {
            rect.center()
        } else {
            pos2(left + font.size * 0.5, rect.center().y)
        };
        icon.paint(
            ui,
            Rect::from_center_size(center, egui::Vec2::splat(font.size)),
            IconColors {
                primary: color,
                secondary: Color32::TRANSPARENT,
            },
        );
    }
    if !icon_only {
        let text_x = left + if row.icon.is_some() { 24.0 } else { 0.0 };
        let label = layout_label(ui, row.label, font);
        let position = Align2::LEFT_CENTER
            .anchor_size(pos2(text_x, rect.center().y), label.galley.size())
            .min;
        ui.painter()
            .with_clip_rect(Rect::from_min_max(
                rect.min,
                pos2(
                    (rect.right() - inset - menu_extra_width(row.extra)).max(rect.left()),
                    rect.bottom(),
                ),
            ))
            .galley(position, label.galley, color);
        paint_menu_extra(
            ui,
            rect.shrink2(vec2(inset, 0.0)),
            row.extra,
            row.extra_color(theme),
        );
    }
    if enabled && (current || open) && row.theme != Some(MenuTheme::Dark) {
        ui.painter().hline(
            rect.shrink2(vec2(inset, 0.0)).x_range(),
            rect.bottom() - 1.0,
            Stroke::new(2.0, theme.primary.normal),
        );
    }
    if enabled && metrics.focus_outline && response.has_focus() {
        paint_focus(ui, rect.shrink(2.0));
    }
    response.widget_info(|| WidgetInfo::labeled(Role::MenuItem, enabled, row.label));
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_selected(row.selected));
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Render a controlled menu and return its requested changes.
/// Example: accepting `changes.open_keys` expands the submenu on the next frame.
pub fn inline_menu_with<'a>(
    ui: &mut Ui,
    id: Id,
    entries: &[MenuEntry<'a>],
    selected_keys: &BTreeSet<String>,
    open_keys: &BTreeSet<String>,
    options: InlineMenuOptions,
) -> MenuChanges<'a> {
    inline_menu_presented(
        ui,
        id,
        entries,
        selected_keys,
        open_keys,
        options,
        MenuPresentation::default(),
    )
}

/// Render inline or collapsed navigation with custom menu presentation.
/// Example: hide the tooltips in collapsed navigation.
pub fn inline_menu_presented<'a>(
    ui: &mut Ui,
    id: Id,
    entries: &[MenuEntry<'a>],
    selected_keys: &BTreeSet<String>,
    open_keys: &BTreeSet<String>,
    options: InlineMenuOptions,
    presentation: MenuPresentation<'_>,
) -> MenuChanges<'a> {
    let mut changes = MenuChanges::default();
    let selection = MenuSelection::Set(selected_keys);
    match inline_menu_action(ui, id, entries, selection, open_keys, options, presentation) {
        Some(MenuAction::Select(key)) => {
            let mut key_path = Vec::new();
            menu_key_path(entries, key, &mut key_path);
            changes.click = Some(MenuClick { key, key_path });
            if options.selectable {
                changes.selection = Some(menu_selection_change(
                    Some(selected_keys),
                    options.multiple,
                    key,
                ));
            }
        }
        Some(MenuAction::Toggle(key)) => {
            let mut next = open_keys.clone();
            if !next.remove(key) {
                next.insert(key.to_owned());
            }
            changes.title_click = Some(key);
            changes.open_keys = Some(next);
        }
        Some(MenuAction::Title(key)) => changes.title_click = Some(key),
        None => {}
    }
    changes
}

/// Search one path after activation. Example: 'recent' under 'workspace' yields ['recent', 'workspace'].
fn menu_key_path<'a>(entries: &[MenuEntry<'a>], target: &str, path: &mut Vec<&'a str>) -> bool {
    entries.iter().any(|entry| match *entry {
        MenuEntry::Item { key, .. } if key == target => {
            path.push(key);
            true
        }
        MenuEntry::SubMenu { key, children, .. } if menu_key_path(children, target, path) => {
            path.push(key);
            true
        }
        MenuEntry::Group { children, .. } => menu_key_path(children, target, path),
        _ => false,
    })
}

/// Borrow the existing single- or multi-selection directly from its owner.
#[derive(Clone, Copy)]
enum MenuSelection<'a> {
    /// Selected key in the compact inline menu API.
    Single(Option<&'a str>),
    /// Selected keys supplied by the controlled API.
    Set(&'a BTreeSet<String>),
}

impl MenuSelection<'_> {
    /// Check the selection without cloning state. Example: the selected Reports key colors its row.
    fn contains(self, key: &str) -> bool {
        match self {
            Self::Single(selected) => selected == Some(key),
            Self::Set(selected) => selected.contains(key),
        }
    }
}

/// Paint an inline menu and report the activated row. Example: clicking a disclosure returns its toggle action.
fn inline_menu_action<'a>(
    ui: &mut Ui,
    id: Id,
    entries: &[MenuEntry<'a>],
    selected: MenuSelection<'_>,
    open: &BTreeSet<String>,
    options: InlineMenuOptions,
    presentation: MenuPresentation<'_>,
) -> Option<MenuAction<'a>> {
    if entries.is_empty() {
        return None;
    }
    if options.collapsed {
        return collapsed_menu_action(ui, id, entries, selected, options, presentation);
    }
    ui.data_mut(|data| data.remove::<Vec<OpenMenuLevel>>(id.with("collapsed-menu")));
    let width = options.width.clamp(0.0, ui.available_width().max(0.0));
    let mut rows = Vec::new();
    let background = ui.painter().add(egui::Shape::Noop);
    let surface = ui
        .vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.set_width(width);
            ui.add_space(4.0);
            ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                node.set_role(Role::Menu);
                node.set_orientation(egui::accesskit::Orientation::Vertical);
            });
            let mut render = InlineMenu {
                id,
                width,
                selected,
                indent: options.indent.max(0.0),
                open: MenuOpen::Set(open),
                rows: &mut rows,
                placement: MenuPlacement::Inline,
                branches: Vec::new(),
                presentation,
            };
            render.entries(ui, entries, 0);
            ui.add_space(4.0);
        })
        .response
        .rect;
    paint_menu_surface(ui, background, surface, presentation);
    paint_menu_root_rule(ui, surface, presentation.theme, false);
    let responses: Vec<_> = rows
        .iter()
        .filter(|(_, row)| row.enabled() && row.sense.senses_click())
        .map(|(_, row)| row.clone())
        .collect();
    move_navigation_focus(ui, &responses, true);
    rows.into_iter()
        .find(|(_, response)| response.clicked())
        .map(|(action, _)| action)
}

/// Render the collapsed rail while keeping the inline expansion keys under caller control.
fn collapsed_menu_action<'a>(
    ui: &mut Ui,
    id: Id,
    entries: &[MenuEntry<'a>],
    selected: MenuSelection<'_>,
    options: InlineMenuOptions,
    presentation: MenuPresentation<'_>,
) -> Option<MenuAction<'a>> {
    let width =
        (2.0 * ThemeMetrics::current(ui).height(Size::Large)).min(ui.available_width().max(0.0));
    let mut rows = Vec::new();
    let background = ui.painter().add(egui::Shape::Noop);
    let surface = ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.set_width(width);
        ui.add_space(4.0);
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(Role::Menu);
            node.set_orientation(egui::accesskit::Orientation::Vertical);
        });
        let mut menu = InlineMenu {
            id,
            width,
            selected,
            indent: 16.0,
            open: MenuOpen::Path(&[]),
            rows: &mut rows,
            placement: MenuPlacement::Rail,
            branches: Vec::new(),
            presentation,
        };
        menu.entries(ui, entries, 0);
        ui.add_space(4.0);
        menu.branches
    });
    paint_menu_surface(ui, background, surface.response.rect, presentation);
    paint_menu_root_rule(ui, surface.response.rect, presentation.theme, false);
    let responses = enabled_menu_rows(&rows);
    move_navigation_focus(ui, &responses, true);
    lock_menu_cascade_arrows(ui, &responses);
    let state_id = id.with("collapsed-menu");
    let mut path = ui
        .data(|data| data.get_temp::<Vec<OpenMenuLevel>>(state_id))
        .unwrap_or_default();
    let mut cascade = MenuCascade {
        selected,
        trigger: options.collapsed_trigger,
        path: &mut path,
        action: None,
        outside: ui.input(|input| input.pointer.any_pressed()),
        placement: MenuPlacement::Popup,
        root_placement: MenuPlacement::Rail,
        restore_on_select: true,
        requested_path: None,
        controlled_keys: None,
        presentation,
        branch_keys: Vec::new(),
    };
    cascade.level(ui, &surface.inner, 0);
    let action = cascade.action.or_else(|| {
        rows.into_iter()
            .find(|(_, response)| response.clicked())
            .map(|(action, _)| action)
    });
    if matches!(action, Some(MenuAction::Select(_))) {
        path.clear();
    }
    ui.data_mut(|data| data.insert_temp(state_id, path));
    action
}

/// A submenu title and the rows that belong in its floating panel.
struct MenuBranch<'a> {
    /// Key used by the controlled submenu path.
    key: &'a str,
    /// Visible title supplied to a custom popup.
    label: &'a str,
    /// Interactive row anchoring the panel.
    title: Response,
    /// Entries rendered in the panel.
    children: &'a [MenuEntry<'a>],
}

/// One displayed panel in the currently open submenu path.
#[derive(Clone)]
struct OpenMenuLevel {
    /// Entry key at this depth.
    key: String,
    /// Stable title ID used to resolve the branch on the next frame.
    anchor: Id,
    /// Most recent pointer presence for a hover-opened branch.
    last_hover: Option<f64>,
    /// Transfer keyboard focus once the panel has completed its sizing pass.
    focus_first: bool,
}

/// The caller's expanded submenu keys and the changes requested during rendering.
struct ControlledSubmenus<'a> {
    /// Authoritative set of expanded branches.
    keys: &'a BTreeSet<String>,
    /// Replacement keys proposed by pointer or keyboard input.
    proposed: &'a mut Option<BTreeSet<String>>,
    /// Anchor IDs for the child panels rendered this frame.
    visible: Option<&'a mut Vec<Id>>,
}

/// Draw the independent panels that form one collapsed menu.
struct MenuCascade<'items, 'frame, 'presentation> {
    /// Selected leaf keys for highlighting every enclosing title.
    selected: MenuSelection<'frame>,
    /// Pointer gesture that activates a submenu title.
    trigger: DropdownTrigger,
    /// Active panels ordered from the rail to the deepest visible child.
    path: &'frame mut Vec<OpenMenuLevel>,
    /// Activation reported by one of the rendered panels.
    action: Option<MenuAction<'items>>,
    /// Detect an outside click after checking all panels for pointer presence.
    outside: bool,
    /// Style used by each floating panel.
    placement: MenuPlacement,
    /// Placement of the original menu title, used by the first floating panel.
    root_placement: MenuPlacement,
    /// Return focus when selection closes the entire popup chain.
    restore_on_select: bool,
    /// Report proposed paths when the caller owns the submenu state.
    requested_path: Option<&'frame mut Option<Vec<String>>>,
    /// Render all open branches when the caller owns a set of submenu keys.
    controlled_keys: Option<ControlledSubmenus<'frame>>,
    /// Root or inherited branch presentation.
    presentation: MenuPresentation<'presentation>,
    /// Ancestor keys reported to the current popup renderer.
    branch_keys: Vec<&'items str>,
}

impl<'items> MenuCascade<'items, '_, '_> {
    /// Resolve one level's title interactions and draw its active panel.
    /// Example: hovering Reports replaces the Exports branch at the same depth.
    fn level(&mut self, ui: &mut Ui, branches: &[MenuBranch<'items>], depth: usize) -> bool {
        let open_key = if depth == 0 && self.root_placement == MenuPlacement::HorizontalRoot {
            Key::ArrowDown
        } else {
            Key::ArrowRight
        };
        if self.controlled_keys.is_some() {
            return self.controlled_level(ui, branches, depth, open_key);
        }
        let now = ui.input(|input| input.time);
        for branch in branches {
            let anchor = &branch.title;
            if !anchor.enabled() || !anchor.sense.senses_click() || branch.children.is_empty() {
                continue;
            }
            let open = self
                .path
                .get(depth)
                .is_some_and(|level| level.anchor == anchor.id);
            let keyboard = anchor.has_focus() && ui.input(|input| input.key_pressed(open_key))
                || anchor.clicked() && !anchor.clicked_by(PointerButton::Primary);
            let pointer = match self.trigger {
                DropdownTrigger::Hover => {
                    menu_hover_open(ui, anchor, self.presentation.open_delay) && !open
                }
                DropdownTrigger::Click => anchor.clicked_by(PointerButton::Primary),
                DropdownTrigger::ContextMenu => anchor.secondary_clicked(),
            };
            if keyboard || pointer {
                let mut next = None;
                if keyboard || !open {
                    next = Some(OpenMenuLevel {
                        key: branch.key.to_owned(),
                        anchor: anchor.id,
                        last_hover: (pointer && self.trigger == DropdownTrigger::Hover)
                            .then_some(now),
                        focus_first: keyboard,
                    });
                }
                if keyboard && !open && self.requested_path.is_some() {
                    ui.data_mut(|data| {
                        data.insert_temp(anchor.id.with("menu-focus-request"), true)
                    });
                }
                if keyboard
                    && open
                    && self.requested_path.is_some()
                    && let Some(level) = self.path.get_mut(depth)
                {
                    level.focus_first = true;
                }
                self.change_path(depth, next);
                if keyboard {
                    ui.memory_mut(|memory| memory.move_focus(Default::default()));
                }
                break;
            }
        }

        for branch in branches {
            let anchor = &branch.title;
            let expanded = self
                .path
                .get(depth)
                .is_some_and(|level| level.anchor == anchor.id);
            ui.ctx().accesskit_node_builder(anchor.id, |node| {
                node.set_expanded(expanded);
                node.set_has_popup(egui::accesskit::HasPopup::Menu);
            });
        }
        let Some(anchor_id) = self.path.get(depth).map(|level| level.anchor) else {
            return false;
        };
        let Some(branch) = branches.iter().find(|branch| {
            branch.title.id == anchor_id
                && branch.title.enabled()
                && branch.title.sense.senses_click()
                && !branch.children.is_empty()
        }) else {
            self.path.truncate(depth);
            return false;
        };
        let hovered = self.panel(ui, branch, depth);
        if let Some(level) = self.path.get_mut(depth) {
            // Floating panels are siblings in egui's layer tree. Fold descendant
            // hover back into the ancestor so crossing a gap cannot close the chain.
            if self.trigger == DropdownTrigger::Hover && hovered {
                level.last_hover = Some(now);
            }
            if let Some(last_hover) = level.last_hover
                && self.trigger == DropdownTrigger::Hover
                && !hovered
            {
                let remaining = self.presentation.close_delay.as_secs_f64() - (now - last_hover);
                if remaining <= 0.0 {
                    self.change_path(depth, None);
                } else {
                    ui.ctx().request_repaint_after_secs(remaining as f32);
                }
            }
        }
        if self.outside && !hovered {
            self.change_path(depth, None);
        }
        hovered
    }

    /// Render independent branches and request changes to only the affected submenu.
    /// Example: closing Reports preserves an already-open Exports panel.
    fn controlled_level(
        &mut self,
        ui: &mut Ui,
        branches: &[MenuBranch<'items>],
        depth: usize,
        open_key: Key,
    ) -> bool {
        let now = ui.input(|input| input.time);
        let keys = self.controlled_keys.as_ref().unwrap().keys;
        let mut any_hovered = false;
        for branch in branches {
            let title = &branch.title;
            let enabled =
                title.enabled() && title.sense.senses_click() && !branch.children.is_empty();
            let open = enabled && keys.contains(branch.key);
            ui.ctx().accesskit_node_builder(title.id, |node| {
                node.set_expanded(open);
                node.set_has_popup(egui::accesskit::HasPopup::Menu);
            });
            if !enabled {
                continue;
            }
            let keyboard = title.has_focus() && ui.input(|input| input.key_pressed(open_key))
                || title.clicked() && !title.clicked_by(PointerButton::Primary);
            let hover = self.trigger == DropdownTrigger::Hover
                && menu_hover_open(ui, title, self.presentation.open_delay);
            let pointer = match self.trigger {
                DropdownTrigger::Hover => hover && !open,
                DropdownTrigger::Click => title.clicked_by(PointerButton::Primary),
                DropdownTrigger::ContextMenu => title.secondary_clicked(),
            };
            let time_id = title.id.with("controlled-menu-hover");
            if keyboard {
                ui.data_mut(|data| data.insert_temp(title.id.with("menu-focus-request"), true));
                ui.memory_mut(|memory| memory.move_focus(Default::default()));
            }
            if pointer || keyboard && !open {
                if hover {
                    ui.data_mut(|data| data.insert_temp(time_id, now));
                }
                self.propose_submenu(branch, keyboard || !open);
            }
            if !open {
                if !hover {
                    ui.data_mut(|data| data.remove::<f64>(time_id));
                }
                continue;
            }
            if let Some(visible) = self
                .controlled_keys
                .as_mut()
                .and_then(|controlled| controlled.visible.as_mut())
            {
                visible.push(title.id);
            }
            let hovered = self.panel(ui, branch, depth);
            any_hovered |= hovered;
            if self.trigger == DropdownTrigger::Hover {
                let last_hover = ui.data_mut(|data| {
                    let last = data.get_temp::<f64>(time_id);
                    // An explicitly opened panel can stay open until the pointer visits it.
                    if hovered {
                        data.insert_temp(time_id, now);
                    }
                    last
                });
                if !hovered && let Some(last) = last_hover {
                    let remaining = self.presentation.close_delay.as_secs_f64() - (now - last);
                    if remaining > 0.0 {
                        ui.ctx().request_repaint_after_secs(remaining as f32);
                    } else {
                        ui.data_mut(|data| data.remove::<f64>(time_id));
                        self.propose_submenu(branch, false);
                    }
                }
            }
        }
        if depth == 0
            && self.outside
            && !any_hovered
            && let Some(controlled) = &mut self.controlled_keys
            && controlled.proposed.is_none()
            && !controlled.keys.is_empty()
        {
            *controlled.proposed = Some(BTreeSet::new());
        }
        any_hovered
    }

    /// Toggle a controlled branch without changing other roots. Closing also removes its descendants.
    fn propose_submenu(&mut self, branch: &MenuBranch<'items>, open: bool) {
        let Some(controlled) = &mut self.controlled_keys else {
            return;
        };
        let mut keys = controlled
            .proposed
            .take()
            .unwrap_or_else(|| controlled.keys.clone());
        if open {
            keys.insert(branch.key.to_owned());
        } else {
            keys.remove(branch.key);
            remove_menu_descendants(branch.children, &mut keys);
        }
        if keys != *controlled.keys {
            *controlled.proposed = Some(keys);
        }
    }

    /// Change the active path. Example: closing Reports retains its ancestor Projects.
    fn change_path(&mut self, depth: usize, next: Option<OpenMenuLevel>) {
        if let Some(requested) = self.requested_path.as_deref_mut() {
            if requested.is_some() {
                return;
            }
            let mut proposed = menu_path_keys(self.path, depth);
            if let Some(next) = next {
                proposed.push(next.key);
            }
            if !proposed
                .iter()
                .map(String::as_str)
                .eq(self.path.iter().map(|level| level.key.as_str()))
            {
                *requested = Some(proposed);
            }
        } else {
            self.path.truncate(depth);
            self.path.extend(next);
        }
    }

    /// Paint one popup and recurse into its active child. Example: Reports opens beside Projects.
    fn panel(&mut self, ui: &mut Ui, branch: &MenuBranch<'items>, depth: usize) -> bool {
        let anchor = &branch.title;
        let popup_id = egui::Popup::default_response_id(anchor);
        let viewport = ui.ctx().content_rect();
        let previous = self.presentation;
        let item = previous.item(branch.key);
        self.presentation = previous.branch(item);
        let popup_render = item.popup_render.or(self.presentation.popup_render);
        self.branch_keys.push(branch.key);
        let keys = popup_render.map(|_| self.branch_keys.clone());
        let (align, gap) = match (depth, self.root_placement, self.placement) {
            (0, MenuPlacement::HorizontalRoot, _) => (RectAlign::BOTTOM_START, 7.0),
            (0, MenuPlacement::VerticalRoot, _) => (RectAlign::RIGHT_START, 7.0),
            (_, _, MenuPlacement::Dropdown) => (RectAlign::RIGHT_START, 0.0),
            (0, _, _) => (RectAlign::RIGHT_START, 7.0),
            _ => (RectAlign::RIGHT_START, 8.0),
        };
        // Popup's global memory holds one ID per viewport. The menu path owns visibility
        // and dismissal so parent layers can stay open while a deeper row has focus.
        let mut popup = egui::Popup::from_response(anchor)
            .open(true)
            .align(align)
            .gap(gap)
            .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
            .frame(
                picker_popup_frame(ui)
                    .fill(
                        menu_surface_color(ui, self.presentation.theme)
                            .unwrap_or(Theme::current(ui).surface),
                    )
                    .inner_margin(egui::Margin::symmetric(
                        if self.placement == MenuPlacement::Dropdown {
                            4
                        } else {
                            0
                        },
                        4,
                    ))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 7],
                        blur: 24,
                        spread: 2,
                        color: Color32::from_black_alpha(28),
                    }),
            );
        let horizontal_root = depth == 0 && self.root_placement == MenuPlacement::HorizontalRoot;
        if horizontal_root
            || self.placement == MenuPlacement::Dropdown
            || item.popup_offset != egui::Vec2::ZERO
        {
            let mut anchor_rect = anchor.interact_rect;
            // A menubar title's horizontal padding belongs to its hit target.
            // Both left and right popup placements align to the inset title content.
            if horizontal_root {
                let inset = 16.0_f32.min(anchor_rect.width() * 0.5);
                anchor_rect = anchor_rect.shrink2(vec2(inset, 0.0));
            }
            if let Some(transform) = ui.ctx().layer_transform_to_global(anchor.layer_id) {
                anchor_rect = transform * anchor_rect;
            }
            anchor_rect = anchor_rect.translate(item.popup_offset);
            popup = popup.anchor(anchor_rect);
            if let Some(size) = popup.get_expected_size() {
                let alignment = popup.get_best_align();
                let left = alignment.align_rect(&anchor_rect, size, gap).left();
                // rc-trigger floors the CSS left offset. egui rounds the Area's
                // owner position so a fractional title can contribute a whole pixel.
                popup = popup
                    .align(alignment)
                    .align_alternatives(&[])
                    .anchor(anchor_rect.translate(vec2(left.floor() - left, 0.0)));
            }
        }
        let previous_action = self.action;
        let popup = popup.show(|ui| {
            let kind = if self.placement == MenuPlacement::Dropdown {
                PopupType::Dropdown
            } else {
                PopupType::Menu
            };
            register(ui.ctx(), ui.layer_id(), Some(anchor.layer_id), kind);
            let mut interaction = (false, false);
            let mut render_rows = Some(|ui: &mut Ui| {
                picker_scroll(
                    ui,
                    popup_id.with("items"),
                    (viewport.height() - 100.0).max(40.0),
                    |ui| {
                        self.panel_rows(
                            ui,
                            branch.children,
                            popup_id,
                            depth,
                            viewport.width(),
                            anchor.id,
                        )
                    },
                )
            });
            let mut menu = |ui: &mut Ui| {
                if let Some(mut render_rows) = render_rows.take() {
                    interaction = render_rows(ui);
                }
            };
            if let (Some(render), Some(keys)) = (popup_render, keys.as_deref()) {
                let ctx = ui.ctx().clone();
                scoped_parent(&ctx, ui.layer_id(), || {
                    render(
                        ui,
                        MenuPopupContext {
                            key: branch.key,
                            label: branch.label,
                            entries: branch.children,
                            keys,
                        },
                        &mut menu,
                    );
                });
                if render_rows.is_some()
                    && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape))
                {
                    interaction.1 = true;
                }
            } else {
                menu(ui);
            }
            interaction
        });
        self.branch_keys.pop();
        self.presentation = previous;
        let Some(popup) = popup else {
            return anchor.contains_pointer();
        };
        if popup.inner.1 {
            ui.memory_mut(|memory| memory.move_focus(Default::default()));
            if self.controlled_keys.is_some() {
                self.propose_submenu(branch, false);
            } else {
                self.change_path(depth, None);
            }
            anchor.request_focus();
        } else if self.restore_on_select
            && matches!(self.action, Some(MenuAction::Select(selected))
                if !matches!(previous_action, Some(MenuAction::Select(previous)) if previous == selected))
        {
            anchor.request_focus();
        }
        anchor.contains_pointer() || popup.response.contains_pointer() || popup.inner.0
    }

    /// Draw a panel's own rows and let the deepest open panel handle dismissal first.
    /// Example: Left in Quarterly focuses its title inside Reports.
    fn panel_rows(
        &mut self,
        ui: &mut Ui,
        entries: &[MenuEntry<'items>],
        id: Id,
        depth: usize,
        viewport_width: f32,
        anchor: Id,
    ) -> (bool, bool) {
        let dropdown = self.placement == MenuPlacement::Dropdown;
        ui.spacing_mut().item_spacing.y = if dropdown { 0.0 } else { 4.0 };
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(Role::Menu);
            node.set_orientation(egui::accesskit::Orientation::Vertical);
        });
        let mut rows = Vec::new();
        let open = self
            .controlled_keys
            .as_ref()
            .map_or(MenuOpen::Path(self.path), |state| MenuOpen::Set(state.keys));
        let mut menu = InlineMenu {
            id,
            width: if dropdown {
                floating_dropdown_width(ui, entries, 0, self.presentation)
                    .min((viewport_width - 8.0).max(24.0))
            } else {
                floating_menu_width(ui, entries, self.presentation).min(viewport_width)
            },
            selected: self.selected,
            indent: 16.0,
            open,
            rows: &mut rows,
            placement: self.placement,
            branches: Vec::new(),
            presentation: self.presentation,
        };
        menu.entries(ui, entries, 0);
        let branches = menu.branches;
        if ui.is_sizing_pass() {
            return (false, false);
        }
        let responses = enabled_menu_rows(&rows);
        let focus_first = if self.controlled_keys.is_some() {
            ui.data_mut(|data| data.remove_temp::<bool>(anchor.with("menu-focus-request")))
                .unwrap_or(false)
        } else {
            std::mem::take(&mut self.path[depth].focus_first)
        };
        if focus_first {
            if let Some(first) = responses.first() {
                first.request_focus();
                ui.memory_mut(|memory| memory.move_focus(Default::default()));
            }
        } else {
            move_navigation_focus(ui, &responses, true);
        }
        lock_menu_cascade_arrows(ui, &responses);
        if let Some((action, _)) = rows.iter().find(|(_, response)| response.clicked()) {
            self.action = Some(*action);
        }
        let child_hovered = self.level(ui, &branches, depth + 1);
        let focused = responses.iter().any(Response::has_focus);
        let back_key = if self.controlled_keys.is_none()
            && depth == 0
            && self.root_placement == MenuPlacement::HorizontalRoot
        {
            Key::ArrowUp
        } else {
            Key::ArrowLeft
        };
        let close = if self.controlled_keys.is_some() && focused
            || self.controlled_keys.is_none() && self.path.len() == depth + 1
        {
            ui.input_mut(|input| {
                input.consume_key(egui::Modifiers::NONE, Key::Escape)
                    || focused && input.consume_key(egui::Modifiers::NONE, back_key)
            })
        } else {
            false
        };
        (child_hovered, close)
    }

    /// Lay out the first level inside the anchored Dropdown and attach its floating descendants.
    fn dropdown_rows(
        &mut self,
        ui: &mut Ui,
        entries: &[MenuEntry<'items>],
        id: Id,
        width: f32,
        focus_id: Id,
    ) -> bool {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(Role::Menu);
            node.set_orientation(egui::accesskit::Orientation::Vertical);
        });
        let mut rows = Vec::new();
        let mut menu = InlineMenu {
            id,
            width,
            selected: self.selected,
            indent: 12.0,
            open: MenuOpen::Path(&[]),
            rows: &mut rows,
            placement: MenuPlacement::Dropdown,
            branches: Vec::new(),
            presentation: self.presentation,
        };
        menu.entries(ui, entries, 0);
        let branches = menu.branches;
        if ui.is_sizing_pass() {
            return false;
        }
        let responses = enabled_menu_rows(&rows);
        let focus_first = ui
            .data_mut(|data| data.remove_temp::<bool>(focus_id))
            .unwrap_or(false);
        if focus_first && let Some(first) = responses.first() {
            first.request_focus();
            ui.memory_mut(|memory| memory.move_focus(Default::default()));
        } else {
            move_navigation_focus(ui, &responses, true);
        }
        lock_menu_cascade_arrows(ui, &responses);
        if let Some((action, _)) = rows.iter().find(|(_, response)| response.clicked()) {
            self.action = Some(*action);
        }
        self.level(ui, &branches, 0)
    }
}

/// Remove every submenu within a closing branch. Example: closing Projects removes Reports and Quarter.
fn remove_menu_descendants(entries: &[MenuEntry<'_>], keys: &mut BTreeSet<String>) {
    for entry in entries {
        match entry {
            MenuEntry::SubMenu { key, children, .. } => {
                keys.remove(*key);
                remove_menu_descendants(children, keys);
            }
            MenuEntry::Group { children, .. } => remove_menu_descendants(children, keys),
            _ => {}
        }
    }
}

/// Recover the public keys for the first levels of an active path.
fn menu_path_keys(path: &[OpenMenuLevel], depth: usize) -> Vec<String> {
    path.iter()
        .take(depth)
        .map(|level| level.key.clone())
        .collect()
}

/// Synchronize caller-owned keys with their corresponding panel IDs. Example: Reports is below Projects.
fn match_open_menu_path(ui: &Ui, mut id: Id, path: &mut Vec<OpenMenuLevel>, keys: &[&str]) {
    path.truncate(keys.len());
    for (depth, key) in keys.iter().enumerate() {
        let anchor = id.with(*key);
        if path.get(depth).is_none_or(|level| level.anchor != anchor) {
            path.truncate(depth);
            let focus_first = ui
                .data_mut(|data| data.remove_temp::<bool>(anchor.with("menu-focus-request")))
                .unwrap_or(false);
            path.push(OpenMenuLevel {
                key: (*key).to_owned(),
                anchor,
                last_hover: None,
                focus_first,
            });
        }
        id = anchor.with("popup");
    }
}

/// Measure the widest Dropdown entry including its icons and group inset.
fn floating_dropdown_width(
    ui: &Ui,
    entries: &[MenuEntry<'_>],
    depth: usize,
    presentation: MenuPresentation<'_>,
) -> f32 {
    let font = ThemeMetrics::current(ui).font(Size::Middle);
    let measure = |label: &str| layout_label(ui, label, font.clone()).width;
    entries.iter().fold(24.0_f32, |width, entry| {
        let row = match entry {
            MenuEntry::Item {
                key, label, icon, ..
            } => {
                measure(label)
                    + 24.0
                    + if icon.is_some() { 22.0 } else { 0.0 }
                    + menu_extra_width(presentation.item(key).extra)
            }
            MenuEntry::SubMenu { label, icon, .. } => {
                measure(label) + 36.0 + if icon.is_some() { 22.0 } else { 0.0 }
            }
            MenuEntry::Group { label, children } => {
                return width
                    .max(floating_dropdown_width(
                        ui,
                        children,
                        depth + 1,
                        presentation,
                    ))
                    .max(measure(label) + 24.0 + 16.0 * depth as f32);
            }
            MenuEntry::Divider | MenuEntry::DashedDivider => 0.0,
        };
        width.max(row + 16.0 * depth as f32)
    })
}

/// Fit the longest floating row with a 160-point minimum. Example: an ordinary submenu is 160 points wide.
fn floating_menu_width(
    ui: &Ui,
    entries: &[MenuEntry<'_>],
    presentation: MenuPresentation<'_>,
) -> f32 {
    let font = ThemeMetrics::current(ui).font(Size::Middle);
    let measure = |label: &str| {
        ui.painter()
            .layout_no_wrap(label.to_owned(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .x
    };
    entries.iter().fold(160.0, |width, entry| {
        let row_width = match entry {
            MenuEntry::Item {
                key, label, icon, ..
            } => {
                measure(label)
                    + 40.0
                    + if icon.is_some() { 24.0 } else { 0.0 }
                    + menu_extra_width(presentation.item(key).extra)
            }
            MenuEntry::SubMenu { label, icon, .. } => {
                measure(label) + 54.0 + if icon.is_some() { 24.0 } else { 0.0 }
            }
            MenuEntry::Group { label, children } => {
                floating_menu_width(ui, children, presentation).max(measure(label) + 40.0)
            }
            MenuEntry::Divider | MenuEntry::DashedDivider => 0.0,
        };
        width.max(row_width)
    })
}

/// Detect a new pointer visit. Example: Escape leaves a hovered branch closed until the pointer reenters.
fn menu_hover_open(ui: &Ui, title: &Response, delay: std::time::Duration) -> bool {
    let id = title.id.with("menu-hover-open");
    let frame = ui.ctx().cumulative_frame_nr();
    let now = ui.input(|input| input.time);
    let previous = ui.data_mut(|data| data.remove_temp::<(u64, f64, bool)>(id));
    if !title.hovered() {
        return false;
    }
    let (_, start, fired) = previous
        .filter(|(last_frame, _, _)| frame.saturating_sub(*last_frame) <= 1)
        .unwrap_or((frame, now, false));
    let remaining = delay.as_secs_f64() - (now - start);
    let ready = remaining <= 0.0;
    if !ready && !fired {
        ui.ctx().request_repaint_after_secs(remaining as f32);
    }
    ui.data_mut(|data| data.insert_temp(id, (frame, start, fired || ready)));
    ready && !fired
}

/// Resolve a menu's optional surface color. Example: a dark branch uses navy.
fn menu_surface_color(ui: &Ui, theme: Option<MenuTheme>) -> Option<Color32> {
    theme.map(|theme| match theme {
        MenuTheme::Light if Theme::current(ui).is_dark() => Theme::LIGHT.surface,
        MenuTheme::Light => Theme::current(ui).surface,
        MenuTheme::Dark => Color32::from_rgb(0, 21, 41),
    })
}

/// Paint the chosen palette behind the assembled contents. Example: a navy root remains navy between rows.
fn paint_menu_surface(
    ui: &Ui,
    index: egui::layers::ShapeIdx,
    rect: Rect,
    presentation: MenuPresentation<'_>,
) {
    if let Some(fill) = menu_surface_color(ui, presentation.theme) {
        ui.painter()
            .set(index, egui::Shape::rect_filled(rect, 0, fill));
    }
}

/// Draw Ant's quiet light-mode menu edge. Example: an explicit dark vertical menu has no side rule.
fn paint_menu_root_rule(ui: &Ui, rect: Rect, preference: Option<MenuTheme>, horizontal: bool) {
    if preference == Some(MenuTheme::Dark) {
        return;
    }
    let stroke = Stroke::new(1.0, menu_theme(ui, preference).hover_fill);
    if horizontal {
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 1.5, stroke);
    } else {
        ui.painter()
            .vline(rect.right() - 0.5, rect.y_range(), stroke);
    }
}

/// Choose the palette for explicit light mode. Example: light menu children on a dark desktop.
fn menu_theme(ui: &Ui, preference: Option<MenuTheme>) -> Theme {
    let current = Theme::current(ui);
    if preference == Some(MenuTheme::Light) && current.is_dark() {
        Theme::LIGHT
    } else {
        current
    }
}

/// Resolve Ant's dark row foreground. Example: a selected item reads white on the primary fill.
fn dark_menu_ink(enabled: bool, active: bool, danger: bool, theme: Theme) -> Color32 {
    if !enabled {
        Color32::from_white_alpha(64)
    } else if danger {
        theme.error.normal
    } else if active {
        Color32::WHITE
    } else {
        Color32::from_white_alpha(166)
    }
}

/// Reserve trailing width and gap. Example: a 20-point shortcut uses 36 points.
fn menu_extra_width(extra: Option<MenuAdornment<'_>>) -> f32 {
    extra.map_or(0.0, |extra| extra.width.max(0.0) + 16.0)
}

/// Paint a row decoration within its allocated area. Example: a shortcut occupies the trailing edge.
fn paint_menu_extra(ui: &Ui, bounds: Rect, extra: Option<MenuAdornment<'_>>, color: Color32) {
    if let Some(extra) = extra {
        let width = extra.width.clamp(0.0, bounds.width().max(0.0));
        let rect = Rect::from_min_max(pos2(bounds.right() - width, bounds.top()), bounds.max);
        (extra.paint)(ui, rect, color);
    }
}

/// Draw a Menu divider. Example: dashed uses four points of ink with a four-point gap.
fn paint_menu_divider(ui: &Ui, rect: Rect, dashed: bool, color: Color32) {
    let stroke = Stroke::new(1.0, color);
    if dashed {
        ui.painter().extend(egui::Shape::dashed_line(
            &[rect.left_center(), rect.right_center()],
            stroke,
            4.0,
            4.0,
        ));
    } else {
        ui.painter().hline(rect.x_range(), rect.center().y, stroke);
    }
}

/// Get actionable rows in navigation order. Example: disabled Archive is skipped.
fn enabled_menu_rows(rows: &[(MenuAction<'_>, Response)]) -> Vec<Response> {
    rows.iter()
        .filter(|(_, row)| row.enabled() && row.sense.senses_click())
        .map(|(_, response)| response.clone())
        .collect()
}

/// Keep arrow focus within a menu panel. Example: Right opens a submenu without moving into another window.
fn lock_menu_cascade_arrows(ui: &Ui, rows: &[Response]) {
    if let Some(focused) = rows.iter().find(|response| response.has_focus()) {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                focused.id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    // A focused child handles Escape before the parent popup sees it.
                    escape: true,
                    ..Default::default()
                },
            );
        });
    }
}

/// Activation attached to a visible inline navigation row.
#[derive(Clone, Copy)]
enum MenuAction<'a> {
    /// Set the selected item key.
    Select(&'a str),
    /// Toggle the submenu key.
    Toggle(&'a str),
    /// Report activation of a popup submenu title.
    Title(&'a str),
}

/// Borrow open keys from a controlled set or a transient popup path.
#[derive(Clone, Copy)]
enum MenuOpen<'a> {
    /// Explicit keys for inline or floating branches.
    Set(&'a BTreeSet<String>),
    /// Keys opened by the internal popup state.
    Path(&'a [OpenMenuLevel]),
}

impl MenuOpen<'_> {
    /// Read disclosure state. Example: an open Projects path marks Projects expanded.
    fn contains(self, key: &str) -> bool {
        match self {
            Self::Set(keys) => keys.contains(key),
            Self::Path(levels) => levels.iter().any(|level| level.key == key),
        }
    }
}

/// Drawing state for recursive inline layout.
struct InlineMenu<'items, 'frame, 'presentation> {
    /// Stable namespace for row IDs.
    id: Id,
    /// Width assigned by the caller and parent layout.
    width: f32,
    /// Selected leaf keys.
    selected: MenuSelection<'frame>,
    /// Horizontal indent per entry level.
    indent: f32,
    /// Open submenu keys.
    open: MenuOpen<'frame>,
    /// Visible rows in keyboard order.
    rows: &'frame mut Vec<(MenuAction<'items>, Response)>,
    /// Determine whether branch rows expand inline or anchor floating panels.
    placement: MenuPlacement,
    /// Branches eligible to anchor a panel at this level.
    branches: Vec<MenuBranch<'items>>,
    /// Menu presentation inherited by this level.
    presentation: MenuPresentation<'presentation>,
}

/// Where to paint one level of the inline or collapsed menu.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuPlacement {
    /// Draw expanded children underneath the title.
    Inline,
    /// Center icons in the collapsed menu rail.
    Rail,
    /// Draw full titles in the vertical menu and open their panels to the side.
    VerticalRoot,
    /// Draw the menubar and open the first panel underneath a title.
    HorizontalRoot,
    /// Draw text rows in a floating panel.
    Popup,
    /// Draw the denser Dropdown variant of popup rows and groups.
    Dropdown,
}

impl<'items> InlineMenu<'items, '_, '_> {
    /// Lay out the current level. Example: expanded children start 24 points further right.
    fn entries(&mut self, ui: &mut Ui, entries: &[MenuEntry<'items>], depth: usize) {
        let theme = menu_theme(ui, self.presentation.theme);
        let metrics = ThemeMetrics::current(ui);
        let indent = self.indent * (depth + 1) as f32;
        for entry in entries {
            match *entry {
                MenuEntry::Item {
                    key,
                    label,
                    icon,
                    disabled,
                    danger,
                } => {
                    let item = self.presentation.item(key);
                    let row = InlineMenuRow {
                        key,
                        label,
                        icon,
                        disabled,
                        danger,
                        indent,
                        selected: self.selected.contains(key),
                        expanded: None,
                        placement: self.placement,
                        group_depth: depth,
                        theme: self.presentation.theme,
                        expand_icon: None,
                        expand_icon_render: None,
                        extra: item.extra,
                    };
                    let mut response = row.show(ui, self.id.with(key), self.width);
                    if self.placement == MenuPlacement::Rail
                        && !matches!(self.presentation.tooltip, Some(MenuTooltip::Hidden))
                    {
                        let (text, popup) = match self.presentation.tooltip {
                            Some(MenuTooltip::Text { text, popup }) => (text, popup),
                            _ => (
                                None,
                                crate::PopupOptions {
                                    placement: RectAlign::RIGHT,
                                    ..Default::default()
                                },
                            ),
                        };
                        if let Some(title) = text
                            .or(item.tooltip_title)
                            .or_else(|| (!item.hide_tooltip_title).then_some(label))
                            .filter(|text| !text.is_empty())
                        {
                            response =
                                crate::tooltip_with(response, title, Color32::from_gray(46), popup);
                        }
                    }
                    self.rows.push((MenuAction::Select(key), response));
                }
                MenuEntry::SubMenu {
                    key,
                    label,
                    icon,
                    disabled,
                    children,
                } => {
                    let expanded = self.open.contains(key);
                    let item = self.presentation.item(key);
                    let row = InlineMenuRow {
                        key,
                        label,
                        icon,
                        disabled,
                        danger: false,
                        indent,
                        selected: menu_has_selected(children, self.selected),
                        expanded: Some(expanded),
                        placement: self.placement,
                        group_depth: depth,
                        theme: self.presentation.theme,
                        expand_icon: self.presentation.expand_icon,
                        expand_icon_render: item
                            .expand_icon_render
                            .or(self.presentation.expand_icon_render),
                        extra: None,
                    };
                    let response = row.show(ui, self.id.with(key), self.width);
                    if self.placement != MenuPlacement::Inline {
                        self.branches.push(MenuBranch {
                            key,
                            label,
                            title: response.clone(),
                            children,
                        });
                        self.rows.push((MenuAction::Title(key), response));
                        continue;
                    }
                    self.rows.push((MenuAction::Toggle(key), response));
                    if expanded && !children.is_empty() {
                        let background = ui.painter().add(egui::Shape::Noop);
                        let previous = self.presentation;
                        self.presentation = previous.branch(item);
                        let child_theme = menu_theme(ui, self.presentation.theme);
                        let children = ui.vertical(|ui| self.entries(ui, children, depth + 1));
                        let fill = if self.presentation.theme == Some(MenuTheme::Dark) {
                            Color32::from_rgb(0, 12, 23)
                        } else if child_theme.is_dark() {
                            child_theme.disabled_fill
                        } else {
                            Color32::from_gray(250)
                        };
                        ui.painter().set(
                            background,
                            egui::Shape::rect_filled(children.response.rect, 0, fill),
                        );
                        self.presentation = previous;
                    }
                }
                MenuEntry::Group { label, children } => {
                    let dropdown = self.placement == MenuPlacement::Dropdown;
                    let height = if dropdown {
                        metrics.height(Size::Middle)
                    } else {
                        metrics.font(Size::Middle).size * (22.0 / 14.0) + 16.0
                    };
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(self.width, height), Sense::hover());
                    ui.painter().with_clip_rect(rect).text(
                        rect.left_center()
                            + vec2(
                                if dropdown {
                                    12.0 + depth as f32 * 8.0
                                } else if depth > 0 {
                                    32.0
                                } else {
                                    16.0
                                },
                                0.0,
                            ),
                        Align2::LEFT_CENTER,
                        label,
                        metrics.font(Size::Middle),
                        if self.presentation.theme == Some(MenuTheme::Dark) {
                            Color32::from_white_alpha(166)
                        } else if dropdown {
                            theme.tertiary_text()
                        } else {
                            theme.secondary_text()
                        },
                    );
                    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, label));
                    self.entries(ui, children, depth + usize::from(dropdown));
                }
                MenuEntry::Divider | MenuEntry::DashedDivider => {
                    if self.placement == MenuPlacement::Dropdown {
                        ui.add_space(4.0);
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(self.width, 1.0), Sense::hover());
                    paint_menu_divider(
                        ui,
                        rect,
                        self.presentation.dashed_dividers
                            || matches!(entry, MenuEntry::DashedDivider),
                        theme.hover_fill,
                    );
                    if self.placement == MenuPlacement::Dropdown {
                        ui.add_space(4.0);
                    }
                }
            }
        }
    }
}

/// Search descendants for a selected leaf. Example: a selected Projects leaf colors its Workspace heading.
fn menu_has_selected(entries: &[MenuEntry<'_>], selected: MenuSelection<'_>) -> bool {
    entries.iter().any(|entry| match entry {
        MenuEntry::Item { key, .. } => selected.contains(key),
        MenuEntry::SubMenu { children, .. } | MenuEntry::Group { children, .. } => {
            menu_has_selected(children, selected)
        }
        MenuEntry::Divider | MenuEntry::DashedDivider => false,
    })
}

/// Visual and action state for a single inline menu row.
struct InlineMenuRow<'a> {
    /// Stable key passed to disclosure renderers.
    key: &'a str,
    /// Visible title.
    label: &'a str,
    /// Optional icon displayed before the title.
    icon: Option<OfficialIcon>,
    /// Skip pointer and keyboard activation.
    disabled: bool,
    /// Use the destructive action palette.
    danger: bool,
    /// Tint a selected leaf or a branch containing it.
    selected: bool,
    /// Open state when this row is a submenu title.
    expanded: Option<bool>,
    /// Space from the menu edge to the title or icon.
    indent: f32,
    /// Determine how the label and submenu arrow are drawn.
    placement: MenuPlacement,
    /// Number of group insets applied to this Dropdown row.
    group_depth: usize,
    /// Explicit palette for the row.
    theme: Option<MenuTheme>,
    /// Optional replacement for the branch arrow.
    expand_icon: Option<OfficialIcon>,
    /// Optional state-dependent renderer for the disclosure or More icon.
    expand_icon_render: Option<MenuExpandPainter<'a>>,
    /// Trailing content painted within the existing hit target.
    extra: Option<MenuAdornment<'a>>,
}

impl InlineMenuRow<'_> {
    /// Resolve the independent tone of the row's decoration. Example: a shortcut uses muted ink.
    fn extra_color(&self, theme: Theme) -> Color32 {
        if self.theme == Some(MenuTheme::Dark) {
            Color32::from_white_alpha(166)
        } else {
            theme.tertiary_text()
        }
    }

    /// Describe the icon's current state. Example: a branch uses its open glyph.
    fn icon_context(&self, rect: Rect, color: Color32, enabled: bool) -> MenuExpandContext<'_> {
        MenuExpandContext {
            key: self.key,
            label: self.label,
            expanded: self.expanded.unwrap_or(false),
            enabled,
            rect,
            color,
        }
    }

    /// Paint and register the row. Example: expanding a branch reverses its chevron.
    fn show(&self, ui: &mut Ui, id: Id, width: f32) -> Response {
        let theme = menu_theme(ui, self.theme);
        let metrics = ThemeMetrics::current(ui);
        if self.placement == MenuPlacement::Dropdown {
            let (_, row) = ui.allocate_space(vec2(width, metrics.height(Size::Middle)));
            let inset = (self.group_depth as f32 * 8.0).min(row.width() * 0.5);
            let rect = row.shrink2(vec2(inset, 0.0));
            let enabled = ui.is_enabled() && !self.disabled;
            let response = ui.interact(
                rect,
                id,
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            return paint_dropdown_row(
                ui,
                rect,
                response,
                DropdownItem {
                    label: self.label,
                    icon: self.icon,
                    enabled,
                    danger: self.danger,
                },
                Role::MenuItem,
                Some(self.selected),
                self.expanded.is_some(),
                self.extra,
            );
        }
        let (_, row) = ui.allocate_space(vec2(width, metrics.height(Size::Large)));
        let rect = Rect::from_min_max(
            row.min + vec2(4.0_f32.min(row.width() * 0.5), 0.0),
            row.max - vec2(4.0_f32.min(row.width() * 0.5), 0.0),
        );
        let enabled = ui.is_enabled() && !self.disabled;
        let response = ui.interact(
            rect,
            id,
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let accent = if self.danger {
            theme.error
        } else {
            theme.primary
        };
        let dark = self.theme == Some(MenuTheme::Dark);
        let color = if dark {
            if self.selected && enabled && self.danger {
                Color32::WHITE
            } else {
                dark_menu_ink(
                    enabled,
                    self.selected || response.hovered(),
                    self.danger,
                    theme,
                )
            }
        } else if !enabled {
            theme.muted
        } else if self.selected || self.danger {
            accent.normal
        } else {
            theme.text
        };
        let compact = self.placement == MenuPlacement::Rail;
        let fill = if self.selected && enabled && (self.expanded.is_none() || compact) {
            if dark {
                accent.normal
            } else {
                accent.background
            }
        } else if enabled && response.is_pointer_button_down_on() {
            if dark {
                if self.danger {
                    theme.error.normal
                } else {
                    Color32::TRANSPARENT
                }
            } else {
                accent.background
            }
        } else if enabled && response.hovered() && !dark {
            theme.hover_fill
        } else {
            Color32::TRANSPARENT
        };
        let painter = ui.painter().with_clip_rect(rect);
        let radius = metrics.radius(Size::Middle);
        let row_radius = if self.placement == MenuPlacement::Popup {
            metrics.radius(Size::Small)
        } else {
            radius + 2
        };
        painter.rect_filled(rect, row_radius, fill);
        if compact {
            let font = metrics.font(Size::Large);
            if let Some(icon) = self.icon {
                icon.paint(
                    ui,
                    Rect::from_center_size(rect.center(), egui::Vec2::splat(font.size)),
                    IconColors {
                        primary: color,
                        secondary: Color32::TRANSPARENT,
                    },
                );
            } else if let Some(first) = self.label.chars().next() {
                painter.text(rect.center(), Align2::CENTER_CENTER, first, font, color);
            }
            if enabled && metrics.focus_outline && response.has_focus() {
                paint_focus(ui, rect.shrink(2.0));
            }
            response.widget_info(|| WidgetInfo::labeled(Role::MenuItem, enabled, self.label));
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_selected(self.selected));
            return if enabled {
                response.on_hover_cursor(egui::CursorIcon::PointingHand)
            } else {
                response
            };
        }
        let mut text_x = row.left() + self.indent + 4.0;
        if let Some(icon) = self.icon {
            let icon_rect =
                Rect::from_center_size(pos2(text_x + 7.0, rect.center().y), vec2(14.0, 14.0));
            icon.paint(
                ui,
                icon_rect,
                IconColors {
                    primary: color,
                    secondary: Color32::TRANSPARENT,
                },
            );
            text_x += 24.0;
        }
        let reserved = if self.expanded.is_some() {
            30.0
        } else {
            16.0 + menu_extra_width(self.extra)
        };
        let text_clip = Rect::from_min_max(
            rect.min,
            pos2((rect.right() - reserved).max(rect.left()), rect.bottom()),
        );
        let label = layout_label(ui, self.label, metrics.font(Size::Middle));
        let position = Align2::LEFT_CENTER
            .anchor_size(pos2(text_x, rect.center().y), label.galley.size())
            .min;
        painter
            .with_clip_rect(text_clip)
            .galley(position, label.galley, color);
        paint_menu_extra(
            ui,
            rect.shrink2(vec2(16.0, 0.0)),
            self.extra,
            self.extra_color(theme),
        );
        if let Some(expanded) = self.expanded {
            let icon_rect = Rect::from_center_size(
                pos2(rect.right() - 21.0, rect.center().y),
                egui::Vec2::splat(metrics.font(Size::Middle).size),
            );
            if let Some(paint) = self.expand_icon_render {
                paint(ui, self.icon_context(icon_rect, color, enabled));
            } else if let Some(icon) = self.expand_icon {
                icon.paint(
                    ui,
                    icon_rect,
                    IconColors {
                        primary: color,
                        secondary: Color32::TRANSPARENT,
                    },
                );
            } else if matches!(
                self.placement,
                MenuPlacement::Popup | MenuPlacement::VerticalRoot
            ) {
                let center = pos2(rect.right() - 21.0, rect.center().y);
                let unit = metrics.font(Size::Middle).size / 14.0;
                painter.add(egui::Shape::line(
                    vec![
                        center + vec2(-unit, -3.0 * unit),
                        center + vec2(2.0 * unit, 0.0),
                        center + vec2(-unit, 3.0 * unit),
                    ],
                    Stroke::new(1.5 * unit, color),
                ));
            } else if let Some(icon) =
                OfficialIcon::find(if expanded { "up" } else { "down" }, IconStyle::Outlined)
            {
                let icon_rect = Rect::from_center_size(
                    pos2(rect.right() - 24.0, rect.center().y),
                    vec2(10.0, 10.0),
                );
                icon.paint(
                    ui,
                    icon_rect,
                    IconColors {
                        primary: color,
                        secondary: Color32::TRANSPARENT,
                    },
                );
            }
        }
        if enabled && metrics.focus_outline && response.has_focus() {
            ui.painter().rect_stroke(
                rect.expand(1.0),
                radius + 3,
                Stroke::new(3.0, theme.primary.background_active),
                StrokeKind::Outside,
            );
        }
        response.widget_info(|| WidgetInfo::labeled(Role::MenuItem, enabled, self.label));
        ui.ctx().accesskit_node_builder(response.id, |node| {
            if let Some(expanded) = self.expanded {
                node.set_expanded(expanded);
            } else {
                node.set_selected(self.selected);
            }
        });
        if enabled {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            response
        }
    }
}

/// Draw a vertical navigation list or a horizontal menu with responsive overflow.
fn menu_choice(ui: &mut Ui, labels: &[&str], selected: usize, vertical: bool) -> Option<usize> {
    if labels.is_empty() {
        return None;
    }
    if !vertical {
        return horizontal_menu_choice(ui, labels, selected);
    }
    ui.vertical(|ui| {
        let theme = Theme::current(ui);
        let width = ui.available_width();
        ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
        ui.add_space(4.0);
        let responses: Vec<_> = labels
            .iter()
            .enumerate()
            .map(|(index, label)| vertical_menu_item(ui, label, selected == index, width))
            .collect();
        let rule_x = ui.min_rect().right() - 0.5;
        ui.painter().vline(
            rule_x,
            (ui.min_rect().top() - 4.0)..=(ui.min_rect().bottom() + 4.0),
            Stroke::new(1.0, theme.hover_fill),
        );
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(Role::Menu);
            node.set_orientation(egui::accesskit::Orientation::Vertical);
        });
        move_navigation_focus(ui, &responses, true);
        ui.add_space(4.0);
        responses.iter().position(Response::clicked)
    })
    .inner
}

/// Keep the first menu items visible and place the remaining items in a submenu.
fn horizontal_menu_choice(ui: &mut Ui, labels: &[&str], selected: usize) -> Option<usize> {
    ui.horizontal(|ui| {
        let theme = Theme::current(ui);
        let metrics = ThemeMetrics::current(ui);
        let font = metrics.font(Size::Middle);
        let padding = 16.0;
        let widths: Vec<_> = labels
            .iter()
            .map(|label| {
                ui.painter()
                    .layout_no_wrap((*label).to_owned(), font.clone(), theme.text)
                    .size()
                    .x
                    + 2.0 * padding
            })
            .collect();
        let available = ui.available_width().max(0.0);
        let more_width = (font.size + 2.0 * padding).min(available);
        let mut visible = labels.len();
        if widths.iter().sum::<f32>() > available {
            let mut remaining = available - more_width;
            visible = widths
                .iter()
                .take_while(|&&width| {
                    remaining -= width;
                    remaining >= 0.0
                })
                .count();
        }

        let border = ui.painter().add(egui::Shape::Noop);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(Role::MenuBar);
            node.set_orientation(egui::accesskit::Orientation::Horizontal);
        });
        let mut responses: Vec<_> = labels[..visible]
            .iter()
            .enumerate()
            .map(|(index, label)| {
                let active = selected == index;
                let response = nav_label(ui, label, Role::MenuItem, active, padding, true);
                ui.ctx()
                    .accesskit_node_builder(response.id, |node| node.set_selected(active));
                response
            })
            .collect();
        let mut chosen = responses.iter().position(Response::clicked);
        let more_id = ui.unique_id().with("menu-more");
        if visible < labels.len() && more_width > 0.0 {
            let (_, rect) = ui.allocate_space(vec2(
                more_width,
                (metrics.height(Size::Large) * 1.15).round(),
            ));
            // Keep the trigger's focus and popup when an item crosses the
            // boundary. Its position in the row can change while resizing.
            let trigger = ui.interact(rect, more_id, Sense::click());
            let active = (visible..labels.len()).contains(&selected);
            let color = if !trigger.enabled() {
                theme.muted
            } else if active || trigger.hovered() {
                theme.primary.normal
            } else {
                theme.text
            };
            if let Some(icon) = OfficialIcon::find("ellipsis", IconStyle::Outlined) {
                icon.paint(
                    ui,
                    Rect::from_center_size(rect.center(), vec2(font.size, font.size)),
                    IconColors {
                        primary: color,
                        secondary: Color32::TRANSPARENT,
                    },
                );
            }
            if trigger.has_focus() && metrics.focus_outline {
                paint_focus(ui, rect.shrink(2.0));
            }
            if active || trigger.hovered() {
                ui.painter().hline(
                    (rect.center().x - font.size / 2.0)..=(rect.center().x + font.size / 2.0),
                    rect.bottom() - 1.0,
                    Stroke::new(2.0, color),
                );
            }
            trigger.widget_info(|| {
                WidgetInfo::labeled(Role::MenuItem, trigger.enabled(), "More menu items")
            });
            ui.ctx()
                .accesskit_node_builder(trigger.id, |node| node.set_selected(active));
            let result = horizontal_menu_overflow(
                ui,
                &trigger,
                &labels[visible..],
                selected.checked_sub(visible),
            );
            chosen = chosen.or(result.map(|index| visible + index));
            responses.push(trigger.on_hover_cursor(egui::CursorIcon::PointingHand));
        } else {
            if let Some(previous) = ui.ctx().read_response(more_id) {
                egui::Popup::close_id(ui.ctx(), egui::Popup::default_response_id(&previous));
            }
        }
        if let Some(first) = responses.first() {
            let y = ui.min_rect().bottom() - 0.5;
            ui.painter().set(
                border,
                egui::Shape::line_segment(
                    [
                        pos2(first.rect.left(), y),
                        pos2(first.rect.left() + available, y),
                    ],
                    Stroke::new(1.0, theme.hover_fill),
                ),
            );
        }
        move_navigation_focus(ui, &responses, false);
        chosen
    })
    .inner
}

/// Display the omitted items in the standard vertical submenu. Example: Down focuses the first omitted label.
fn horizontal_menu_overflow(
    ui: &mut Ui,
    trigger: &Response,
    labels: &[&str],
    active: Option<usize>,
) -> Option<usize> {
    let popup_id = egui::Popup::default_response_id(trigger);
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let keyboard = trigger.has_focus()
        && ui.input(|input| input.key_pressed(Key::ArrowDown) || input.key_pressed(Key::ArrowUp));
    let activate = trigger.clicked() && !trigger.clicked_by(PointerButton::Primary);
    let focus_first = popup_id.with("focus-first");
    if keyboard || activate && !open {
        ui.data_mut(|data| data.insert_temp(focus_first, true));
    }
    let command = if keyboard || activate {
        Some(true)
    } else {
        dropdown_hover(ui, trigger, popup_id, open)
    };
    let mut selected = None;
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let font = metrics.font(Size::Middle);
    let origin = trigger.rect.left_bottom() + vec2(16.0, 0.0);
    let origin = ui
        .ctx()
        .layer_transform_to_global(trigger.layer_id)
        .map_or(origin, |transform| transform * origin);
    let popup = egui::Popup::from_response(trigger)
        .anchor(origin)
        .open_memory(command.map(egui::SetOpenCommand::Bool))
        .align(RectAlign::BOTTOM_START)
        .gap(8.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(picker_popup_frame(ui).inner_margin(egui::Margin::symmetric(0, 4)))
        .show(|ui| {
            register(
                ui.ctx(),
                ui.layer_id(),
                Some(trigger.layer_id),
                PopupType::Menu,
            );
            let width = labels
                .iter()
                .fold(160.0_f32, |width, label| {
                    width.max(
                        ui.painter()
                            .layout_no_wrap((*label).to_owned(), font.clone(), theme.text)
                            .size()
                            .x
                            + 40.0,
                    )
                })
                .min(ui.ctx().content_rect().width());
            let height =
                (ui.ctx().content_rect().height() - 100.0).max(metrics.height(Size::Large));
            picker_scroll(ui, popup_id.with("overflow-rows"), height, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.ctx()
                    .accesskit_node_builder(ui.unique_id(), |node| node.set_role(Role::Menu));
                let rows: Vec<_> = labels
                    .iter()
                    .enumerate()
                    .map(|(index, label)| {
                        let row = vertical_menu_item(ui, label, active == Some(index), width);
                        if row.clicked() {
                            selected = Some(index);
                            ui.close();
                        }
                        row
                    })
                    .collect();
                if !ui.is_sizing_pass()
                    && ui
                        .data_mut(|data| data.remove_temp::<bool>(focus_first))
                        .unwrap_or(false)
                    && let Some(first) = rows.first()
                {
                    first.request_focus();
                    ui.memory_mut(|memory| memory.move_focus(Default::default()));
                } else {
                    move_navigation_focus(ui, &rows, true);
                }
            });
        });
    let expanded = egui::Popup::is_id_open(ui.ctx(), popup_id);
    ui.ctx().accesskit_node_builder(trigger.id, |node| {
        node.set_expanded(expanded);
        node.set_has_popup(egui::accesskit::HasPopup::Menu);
    });
    if popup.is_some()
        && !expanded
        && (selected.is_some() || ui.input(|input| input.key_pressed(Key::Escape)))
    {
        trigger.request_focus();
    }
    selected
}

/// Paint the full-width indentation and selected fill of a vertical menu row.
/// Example: the active item has blue text on the primary background.
fn vertical_menu_item(ui: &mut Ui, label: &str, selected: bool, width: f32) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let (id, row) = ui.allocate_space(vec2(width.min(188.0), metrics.height(Size::Large)));
    let rect = row.shrink2(vec2(4.0, 0.0));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if !ui.is_enabled() {
        theme.muted
    } else if selected {
        theme.primary.normal
    } else {
        theme.text
    };
    if selected || response.hovered() {
        let fill = if selected {
            theme.primary.background
        } else {
            theme.hover_fill
        };
        ui.painter()
            .rect_filled(rect, metrics.radius(Size::Middle), fill);
    }
    ui.painter().with_clip_rect(rect).text(
        pos2(rect.left() + 16.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        metrics.font(Size::Middle),
        color,
    );
    if response.has_focus() && metrics.focus_outline {
        paint_focus(ui, rect.shrink(2.0));
    }
    response.widget_info(|| WidgetInfo::selected(Role::MenuItem, ui.is_enabled(), selected, label));
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_selected(selected));
    response
}

/// Route a group's arrow keys to its immediate neighbor. Example: moving right from the last tab focuses the first.
fn move_navigation_focus(ui: &Ui, responses: &[Response], vertical: bool) {
    if let Some(response) = responses.iter().find(|response| {
        response.enabled() && response.clicked_by(PointerButton::Primary) && !response.has_focus()
    }) {
        response.request_focus();
    }
    let Some(focused) = responses.iter().position(Response::has_focus) else {
        return;
    };
    lock_navigation_arrows(ui, &responses[focused], vertical);
    if let Some(next) = navigation_destination(ui, focused, responses.len(), vertical) {
        // The first directional input after a focus change may already have been
        // queued by egui. Clear it to avoid a second, spatial focus change at end of frame.
        ui.memory_mut(|memory| memory.move_focus(Default::default()));
        if next != focused {
            responses[next].request_focus();
            responses[next].scroll_to_me(None);
        }
    }
}

/// Resolve one arrow, Home or End key inside a nonempty group.
/// Example: Right at the last horizontal item returns index zero.
fn navigation_destination(ui: &Ui, focused: usize, count: usize, vertical: bool) -> Option<usize> {
    ui.input(|input| {
        if input.key_pressed(Key::Home) {
            Some(0)
        } else if input.key_pressed(Key::End) {
            Some(count - 1)
        } else if input.key_pressed(if vertical {
            Key::ArrowUp
        } else {
            Key::ArrowLeft
        }) {
            Some(focused.checked_sub(1).unwrap_or(count - 1))
        } else if input.key_pressed(if vertical {
            Key::ArrowDown
        } else {
            Key::ArrowRight
        }) {
            Some((focused + 1) % count)
        } else {
            None
        }
    })
}

/// Keep directional keys in the active group while ordinary Tab still leaves it.
/// Example: a vertical menu owns Up and Down.
fn lock_navigation_arrows(ui: &Ui, response: &Response, vertical: bool) {
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            response.id,
            EventFilter {
                horizontal_arrows: !vertical,
                vertical_arrows: vertical,
                ..EventFilter::default()
            },
        );
    });
}

/// Draw the Ant Design keyboard outline. Example: the focused menu row has a 2-point ring.
fn paint_focus(ui: &Ui, rect: Rect) {
    let theme = Theme::current(ui);
    let radius = ThemeMetrics::current(ui).radius(Size::Small);
    ui.painter().rect_stroke(
        rect.expand(1.0),
        radius,
        Stroke::new(3.0, theme.primary.background_active),
        StrokeKind::Outside,
    );
}

/// Move inside a one-based page range. The stored page changes only on selection.
/// Example: `pagination(ui, 20, &mut page)`; passing zero pages draws no controls.
pub fn pagination(ui: &mut Ui, count: usize, current: &mut usize) -> bool {
    if count == 0 {
        return false;
    }
    let page = (*current).clamp(1, count);
    let before = *current;
    let size = ComponentDefaults::current(ui).size.unwrap_or_default();
    pagination_row(ui, size, |ui| {
        ui.spacing_mut().item_spacing.x = pagination_gap(size);
        if let Some(next) = pagination_buttons(
            ui,
            count,
            page,
            true,
            PaginationOptions::default(),
            None,
            size,
        ) {
            *current = next;
        }
    });
    *current != before
}

/// Form of the page controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaginationMode {
    /// Show numerical page buttons and jump buttons.
    #[default]
    Normal,
    /// Show an editable current page and the total page count.
    Simple,
    /// Show the current and total page counts as read-only text.
    SimpleReadOnly,
}

/// Caller-owned position and page size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaginationState {
    /// Selected page, starting at one.
    pub current: usize,
    /// Items per page. Zero is displayed as one item per page.
    pub page_size: usize,
}

impl Default for PaginationState {
    /// Start on page one with ten items per page.
    fn default() -> Self {
        Self {
            current: 1,
            page_size: 10,
        }
    }
}

/// Kind of control offered to a pagination item renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaginationItemKind {
    /// Go to the previous page.
    Previous,
    /// Go to the next page.
    Next,
    /// Go directly to a numbered page.
    Page,
    /// Jump several pages backward.
    JumpPrevious,
    /// Jump several pages forward.
    JumpNext,
}

/// Target and state passed to a pagination item renderer.
#[derive(Clone, Copy, Debug)]
pub struct PaginationItem<'a> {
    /// Destination page, or zero when there is no preceding page.
    pub page: usize,
    /// Function of the control in the pager.
    pub kind: PaginationItemKind,
    /// Name used by the default control and exposed to assistive technology.
    pub label: &'a str,
    /// Whether this is the current numbered page.
    pub selected: bool,
    /// Whether the user can activate this item.
    pub enabled: bool,
}

/// The visual content of one pagination control.
#[derive(Clone, Copy, Default)]
pub enum PaginationItemRender<'a> {
    /// Use the built-in number, arrow or jumper.
    #[default]
    Default,
    /// Replace the displayed content with text sized to fit.
    Text(&'a str),
    /// Paint custom content inside the same accessible control.
    Paint {
        /// Minimum item width in points. The pager still applies its configured minimum size.
        width: f32,
        /// Draw inside the allocated rectangle with the current foreground color.
        painter: &'a dyn Fn(&egui::Painter, Rect, Color32),
    },
    /// Omit the item and its interaction target.
    Hidden,
}

/// Resolve the content for a page target. Example: return Text("Next") for the next arrow.
pub type PaginationItemRenderer<'a> = &'a dyn Fn(PaginationItem<'_>) -> PaginationItemRender<'a>;

/// Information reported when the user selects a different page size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaginationChangeInfo {
    /// Page that contains the first item of the old page at the new size.
    pub recommend_page: usize,
}

/// Observe the committed page and size. The recommendation is present for size changes.
pub type PaginationChanged<'a> = &'a dyn Fn(usize, usize, Option<PaginationChangeInfo>);

/// Select configuration for the page-size control.
#[derive(Clone, Copy)]
pub struct PaginationSizeChanger<'a> {
    /// Accessible name of the Select. An empty name uses the active locale.
    pub label: &'a str,
    /// Single-select behavior. A size is always selected, so clearing is disabled.
    pub select: crate::SelectOptions<'a>,
    /// Popup and field presentation. The field height follows the pagination size.
    pub presentation: crate::SelectPresentation<'a>,
    /// Receive a selected size after the two pagination callbacks.
    pub on_change: Option<&'a dyn Fn(usize)>,
}

impl Default for PaginationSizeChanger<'_> {
    /// Use a searchable Select. Example: typing `20` filters to 20 / page.
    fn default() -> Self {
        Self {
            label: "",
            select: crate::SelectOptions {
                show_search: true,
                ..Default::default()
            },
            presentation: crate::SelectPresentation::default(),
            on_change: None,
        }
    }
}

/// Visual overrides for numbered pagination items. Example: set a large radius for pill-shaped pages.
#[derive(Clone, Copy, Debug, Default)]
pub struct PaginationItemStyle {
    /// Corner radius for active and inactive page items.
    pub radius: Option<u8>,
    /// Background for enabled page items.
    pub fill: Option<Color32>,
}

/// Optional controls for pagination driven by an item count.
#[derive(Clone, Copy, Default)]
pub struct PaginationOptions<'a> {
    /// Numerical controls or a simplified current/total display.
    pub mode: PaginationMode,
    /// Align the pager to the start, center or end of the available width.
    pub align: Align,
    /// Control size. When omitted, inherit the configured component size.
    pub size: Option<Size>,
    /// Ant Design's responsive option. In 6.7.2 it sets an unstyled DOM class at viewport
    /// widths up to 575 pixels. The native controls keep their configured sizes at that breakpoint.
    pub responsive: bool,
    /// Override automatic visibility of the page-size selector. By default it appears above 50 items.
    pub show_size_changer: Option<bool>,
    /// Item count above which the selector appears automatically. None uses 50.
    pub total_boundary_show_size_changer: Option<usize>,
    /// Configure the page-size Select and show it unless explicitly hidden.
    pub size_changer: Option<PaginationSizeChanger<'a>>,
    /// Replace the size changer with a caller-drawn control. Receives the current page size,
    /// control size, and enabled state. Return the requested number of items per page.
    /// The renderer can also run during an invisible layout pass, so report changes by return value.
    pub size_changer_render: Option<&'a dyn Fn(&mut Ui, usize, Size, bool) -> Option<usize>>,
    /// Available page sizes. An empty slice uses 10, 20, 50 and 100.
    pub page_size_options: &'a [usize],
    /// Show an input for directly jumping to another page in normal mode.
    pub show_quick_jumper: bool,
    /// Render a confirmation button and keep drafts on blur. An empty label uses the active locale.
    pub quick_jump_button: Option<&'a str>,
    /// Replace the Quick Jumper confirmation with a caller-drawn control. Receives the
    /// control size and enabled state. Return true to submit the current draft.
    /// The renderer can also run during an invisible layout pass, so report changes by return value.
    pub quick_jump_render: Option<&'a dyn Fn(&mut Ui, Size, bool) -> bool>,
    /// Hide the entire pagination when there are zero or one pages.
    pub hide_on_single_page: bool,
    /// Show fewer page numbers. The jump buttons move three pages in this mode.
    pub show_less_items: bool,
    /// Show the total number of items and the current item range.
    pub show_total: bool,
    /// Format the total and its inclusive one-based range. This also enables the total display.
    pub format_total: Option<&'a dyn Fn(usize, [usize; 2]) -> String>,
    /// Suppress the page number and simple ratio shown on pointer hover.
    pub hide_title: bool,
    /// Disable all pagination interactions.
    pub disabled: bool,
    /// Customize the content inside numbered, previous, next and jump targets.
    pub item_render: Option<PaginationItemRenderer<'a>>,
    /// Style the surface of numbered pages independently of arrows and jump targets.
    pub item_style: PaginationItemStyle,
    /// Report a user-initiated page or page-size change after updating the caller's state.
    pub on_change: Option<PaginationChanged<'a>>,
    /// Report the former page and the newly selected size before calling `on_change`.
    pub on_show_size_change: Option<&'a dyn Fn(usize, usize)>,
}

impl std::fmt::Debug for PaginationOptions<'_> {
    /// Show configured options without invoking a caller's renderer.
    /// Example: a configured item renderer is shown as `Some("callback")`.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PaginationOptions")
            .field("mode", &self.mode)
            .field("align", &self.align)
            .field("size", &self.size)
            .field("responsive", &self.responsive)
            .field("show_size_changer", &self.show_size_changer)
            .field(
                "total_boundary_show_size_changer",
                &self.total_boundary_show_size_changer,
            )
            .field("size_changer", &self.size_changer.map(|_| "configured"))
            .field(
                "size_changer_render",
                &self.size_changer_render.map(|_| "callback"),
            )
            .field("page_size_options", &self.page_size_options)
            .field("show_quick_jumper", &self.show_quick_jumper)
            .field("quick_jump_button", &self.quick_jump_button)
            .field(
                "quick_jump_render",
                &self.quick_jump_render.map(|_| "callback"),
            )
            .field("hide_on_single_page", &self.hide_on_single_page)
            .field("show_less_items", &self.show_less_items)
            .field("show_total", &self.show_total)
            .field("format_total", &self.format_total.map(|_| "callback"))
            .field("hide_title", &self.hide_title)
            .field("disabled", &self.disabled)
            .field("item_render", &self.item_render.map(|_| "callback"))
            .field("item_style", &self.item_style)
            .field("on_change", &self.on_change.map(|_| "callback"))
            .field(
                "on_show_size_change",
                &self.on_show_size_change.map(|_| "callback"),
            )
            .finish()
    }
}

/// Render controlled pagination for a total number of items.
/// Example: at page 9 of 120 items, changing from 10 to 50 items per page selects page 3.
pub fn pagination_with(
    ui: &mut Ui,
    id: Id,
    total: usize,
    state: &mut PaginationState,
    options: PaginationOptions<'_>,
) -> bool {
    let before = *state;
    let page_size = state.page_size.max(1);
    let count = total.div_ceil(page_size);
    if options.hide_on_single_page && count <= 1 {
        return false;
    }
    let page = state.current.clamp(1, count.max(1));
    let enabled = !options.disabled && total > 0 && ui.is_enabled();
    let size = options
        .size
        .or(ComponentDefaults::current(ui).size)
        .unwrap_or_default();
    // Ant's media query hides the options across the whole viewport. A pager
    // in a narrow side panel still renders its options when the viewport is wide.
    let options_visible =
        options.mode == PaginationMode::Normal && ui.ctx().viewport_rect().width() > 576.0;
    let size_changer_visible = options.show_size_changer.unwrap_or(
        options.size_changer.is_some()
            || total > options.total_boundary_show_size_changer.unwrap_or(50),
    );
    let locale = crate::AntLocale::current(ui);
    let chinese = locale == crate::AntLocale::ZhCn;
    let total_text = (options.show_total || options.format_total.is_some()).then(|| {
        let start = if total == 0 {
            0
        } else {
            (page - 1) * page_size + 1
        };
        let end = page.saturating_mul(page_size).min(total);
        options.format_total.map_or_else(
            || {
                if chinese {
                    format!("第 {start}–{end} 条，共 {total} 条")
                } else {
                    format!("{start}–{end} of {total} items")
                }
            },
            |format| format(total, [start, end]),
        )
    });
    let render = |ui: &mut Ui, id, enabled| {
        let control_height = ThemeMetrics::current(ui).height(size);
        let spacing = ui.spacing_mut();
        spacing.item_spacing.x = pagination_gap(size);
        spacing.interact_size.y = control_height;
        if let Some(text) = &total_text
            && !text.is_empty()
        {
            crate::typography(ui, crate::TextKind::Body, text);
        }
        let mut next_page = pagination_buttons(ui, count, page, enabled, options, Some(id), size);
        let mut next_size = None;
        if options_visible {
            if size_changer_visible {
                let options_margin = if size == Size::Small { 2.0 } else { 16.0 };
                ui.add_space(options_margin - pagination_gap(size));
                let sizes = if options.page_size_options.is_empty() {
                    &[10, 20, 50, 100]
                } else {
                    options.page_size_options
                };
                next_size = if let Some(render) = options.size_changer_render {
                    ui.add_enabled_ui(enabled, |ui| render(ui, page_size, size, enabled))
                        .inner
                        .filter(|requested| enabled && *requested != 0 && *requested != page_size)
                } else {
                    pagination_size_changer(
                        ui,
                        id,
                        page_size,
                        sizes,
                        enabled,
                        size,
                        options.size_changer.unwrap_or_default(),
                    )
                };
            }
            let confirms_jump =
                options.quick_jump_button.is_some() || options.quick_jump_render.is_some();
            if (options.show_quick_jumper || confirms_jump) && count > 1 {
                let quick_jump_margin = if size_changer_visible {
                    8.0
                } else if size == Size::Small {
                    10.0
                } else {
                    24.0
                };
                ui.add_space(quick_jump_margin - pagination_gap(size));
                ui.horizontal(|ui| {
                    crate::typography(
                        ui,
                        crate::TextKind::Body,
                        if chinese { "跳至" } else { "Go to" },
                    );
                    let (jump, _) = pagination_editor(
                        ui,
                        id.with("quick-jump"),
                        page,
                        count,
                        false,
                        enabled,
                        size,
                        options.quick_jump_button,
                        options.quick_jump_render,
                    );
                    next_page = next_page.or(jump);
                });
            }
        }
        (next_page, next_size)
    };
    let (next_page, next_size) = ui
        .push_id(id, |ui| {
            ui.spacing_mut().interact_size.y = ThemeMetrics::current(ui).height(size);
            pagination_row(ui, size, |ui| {
                let bounds = ui.available_rect_before_wrap();
                if options.align != Align::Min && bounds.width().is_finite() {
                    // Measure one unwrapped row so an oversized pager can still wrap
                    // from the start. Distinct IDs keep measurement out of live input.
                    let measure_id = id.with("alignment-measure");
                    let mut measure = ui.new_child(
                        UiBuilder::new()
                            .id_salt(measure_id)
                            .max_rect(bounds)
                            .layout(pagination_layout(ui, false))
                            .sizing_pass()
                            .invisible(),
                    );
                    render(&mut measure, measure_id, enabled);
                    let spare = (bounds.width() - measure.min_rect().width()).max(0.0);
                    ui.add_space(spare * options.align.to_factor());
                }
                render(ui, id, enabled)
            })
        })
        .inner;
    // Composite widgets also call the pager in invisible sizing passes.
    // Their replacement renderers can propose values, but only a visible pass commits them.
    if ui.is_sizing_pass() {
        return false;
    }
    if let Some(size) = next_size {
        let new_count = total.div_ceil(size).max(1);
        let first_item = (page - 1) * page_size;
        let recommend_page = (first_item / size + 1).min(new_count);
        state.page_size = size;
        state.current = next_page.unwrap_or(page).min(new_count);
        // Preserve the original page in the size event even when the new size clamps it.
        if let Some(on_show_size_change) = options.on_show_size_change {
            on_show_size_change(page, size);
        }
        if let Some(on_change) = options.on_change {
            on_change(
                state.current,
                size,
                Some(PaginationChangeInfo { recommend_page }),
            );
        }
        if let Some(on_change) = options.size_changer.and_then(|changer| changer.on_change) {
            on_change(size);
        }
    } else if let Some(new_page) = next_page {
        state.current = new_page;
        if new_page != page
            && let Some(on_change) = options.on_change
        {
            on_change(new_page, page_size, None);
        }
    }
    *state != before
}

/// Flow the pager from the regional inline start. Example: RTL allocates Previous at the right.
fn pagination_layout(ui: &Ui, wrap: bool) -> egui::Layout {
    if crate::AntDirection::current(ui) == crate::AntDirection::Rtl {
        egui::Layout::right_to_left(Align::Center)
    } else {
        egui::Layout::left_to_right(Align::Center)
    }
    .with_main_wrap(wrap)
}

/// Size the pager to a control row and let it wrap at the viewport edge.
fn pagination_row<R>(ui: &mut Ui, size: Size, render: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        vec2(
            ui.available_size_before_wrap().x,
            ThemeMetrics::current(ui).height(size),
        ),
        pagination_layout(ui, true),
        render,
    )
    .inner
}

/// Match the Ant Design spacing scale. Example: small pagination uses a four-point gap.
fn pagination_gap(size: Size) -> f32 {
    match size {
        Size::Small => 4.0,
        Size::Middle => 8.0,
        Size::Large => 12.0,
    }
}

/// Paint the page range or simple display between the two arrows.
/// Example: in Simple mode, 3 / 12 replaces the numeric buttons.
fn pagination_buttons(
    ui: &mut Ui,
    count: usize,
    page: usize,
    enabled: bool,
    options: PaginationOptions<'_>,
    id: Option<Id>,
    size: Size,
) -> Option<usize> {
    let chinese = crate::AntLocale::current(ui) == crate::AntLocale::ZhCn;
    let rtl = crate::AntDirection::current(ui) == crate::AntDirection::Rtl;
    let (previous_icon, next_icon, jump_previous, jump_next) = if rtl {
        ("right", "left", "double-right", "double-left")
    } else {
        ("left", "right", "double-left", "double-right")
    };
    let control =
        |ui: &mut Ui, item: PaginationItem<'_>, glyph| page_control(ui, item, glyph, options, size);
    let mut next = None;
    if control(
        ui,
        PaginationItem {
            page: page - 1,
            kind: PaginationItemKind::Previous,
            label: if chinese {
                "上一页"
            } else {
                "Previous page"
            },
            selected: false,
            enabled: enabled && page > 1,
        },
        Some((previous_icon, None)),
    ) {
        next = Some(page - 1);
    }
    if options.mode == PaginationMode::Normal {
        let compact = ui.ctx().content_rect().width() <= 992.0;
        for item in page_items(count.max(1), page, compact, options.show_less_items) {
            match item {
                PageItem::Page(index) => {
                    if control(
                        ui,
                        PaginationItem {
                            page: index,
                            kind: PaginationItemKind::Page,
                            label: &index.to_string(),
                            selected: index == page && count > 0,
                            enabled,
                        },
                        None,
                    ) {
                        next = Some(index);
                    }
                }
                PageItem::Jump { target, forward } => {
                    let (label, icon) = if forward {
                        (
                            match (chinese, options.show_less_items) {
                                (true, true) => "向后 3 页",
                                (true, false) => "向后 5 页",
                                (false, true) => "Next 3 pages",
                                (false, false) => "Next 5 pages",
                            },
                            jump_next,
                        )
                    } else {
                        (
                            match (chinese, options.show_less_items) {
                                (true, true) => "向前 3 页",
                                (true, false) => "向前 5 页",
                                (false, true) => "Previous 3 pages",
                                (false, false) => "Previous 5 pages",
                            },
                            jump_previous,
                        )
                    };
                    if control(
                        ui,
                        PaginationItem {
                            page: target,
                            kind: if forward {
                                PaginationItemKind::JumpNext
                            } else {
                                PaginationItemKind::JumpPrevious
                            },
                            label,
                            selected: false,
                            enabled,
                        },
                        Some(("ellipsis", Some(icon))),
                    ) {
                        next = Some(target);
                    }
                }
            }
        }
    } else {
        let current = if options.mode == PaginationMode::Simple
            && let Some(id) = id
        {
            let (commit, editor) = pagination_editor(
                ui,
                id.with("simple-current"),
                page,
                count,
                true,
                enabled,
                size,
                None,
                None,
            );
            next = next.or(commit);
            editor
        } else {
            crate::typography(ui, crate::TextKind::Body, page.to_string())
        };
        let rest = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let slash = crate::typography(ui, crate::TextKind::Body, "/");
                let maximum = crate::typography(ui, crate::TextKind::Body, count.to_string());
                slash | maximum
            })
            .inner;
        if !options.hide_title && ui.is_visible() {
            pagination_title(rest | current, &format!("{page}/{count}"));
        }
    }
    let following = page.saturating_add(1).min(count);
    if control(
        ui,
        PaginationItem {
            page: following,
            kind: PaginationItemKind::Next,
            label: if chinese { "下一页" } else { "Next page" },
            selected: false,
            enabled: enabled && page < count,
        },
        Some((next_icon, None)),
    ) {
        next = Some(following);
    }
    next
}

/// Render the compact page-size picker. Example: 20 / page changes the size to 20.
fn pagination_size_changer(
    ui: &mut Ui,
    id: Id,
    current: usize,
    sizes: &[usize],
    enabled: bool,
    size: Size,
    config: PaginationSizeChanger<'_>,
) -> Option<usize> {
    let chinese = crate::AntLocale::current(ui) == crate::AntLocale::ZhCn;
    let size_suffix = if chinese { "条/页" } else { "/ page" };
    let mut page_sizes = Vec::new();
    for value in sizes.iter().copied().filter(|size| *size > 0) {
        if !page_sizes.contains(&value) {
            page_sizes.push(value);
        }
    }
    // Ant retains the supplied order when it includes the current size.
    // A missing current size is inserted into the sorted list.
    if !page_sizes.contains(&current) {
        page_sizes.push(current);
        page_sizes.sort_unstable();
    }
    let labels: Vec<_> = page_sizes
        .iter()
        .map(|size| format!("{size} {size_suffix}"))
        .collect();
    let choices: Vec<_> = labels
        .iter()
        .map(|label| crate::OptionItem {
            label,
            enabled: true,
        })
        .collect();
    let Some(before) = page_sizes.iter().position(|size| *size == current) else {
        return None;
    };
    let mut selected = Some(before);
    let mut presentation = config.presentation;
    presentation.size = Some(size);
    if presentation.field_width.is_none() {
        let metrics = ThemeMetrics::current(ui);
        let color = Theme::current(ui).text;
        presentation.field_width = Some(
            ui.painter()
                .layout_no_wrap(labels[before].clone(), metrics.font(size), color)
                .size()
                .x
                + 42.0,
        );
    }
    if ui.is_sizing_pass() {
        // A caller-controlled popup or renderer has no role in the width probe.
        presentation.open = Some(false);
        presentation.default_open = false;
        presentation.on_open_change = None;
    }
    crate::selection::select_inline(
        ui,
        id.with("page-size"),
        if config.label.is_empty() {
            if chinese { "页码" } else { "Page size" }
        } else {
            config.label
        },
        &choices,
        &mut selected,
        crate::SelectOptions {
            enabled: enabled && config.select.enabled,
            allow_clear: false,
            ..config.select
        },
        presentation,
    );
    selected
        .filter(|index| *index != before)
        .map(|index| page_sizes[index])
}

/// In-progress input for the page editor.
#[derive(Clone, Default)]
struct PageDraft {
    /// Last page reflected by the field.
    page: usize,
    /// User input that has not yet committed.
    text: String,
}

/// Edit a one-based page number. Example: entering 999 for twelve pages commits page 12.
fn pagination_editor(
    ui: &mut Ui,
    id: Id,
    page: usize,
    count: usize,
    simple: bool,
    enabled: bool,
    size: Size,
    confirmation: Option<&str>,
    render_confirmation: Option<&dyn Fn(&mut Ui, Size, bool) -> bool>,
) -> (Option<usize>, Response) {
    let chinese = crate::AntLocale::current(ui) == crate::AntLocale::ZhCn;
    let mut draft = ui
        .data(|data| data.get_temp::<PageDraft>(id))
        .unwrap_or_default();
    if draft.page != page {
        draft.page = page;
        draft.text = if simple {
            page.to_string()
        } else {
            String::new()
        };
    }
    let input = crate::Input::new(&mut draft.text)
        .editor_id(id.with("text"))
        .width(if size == Size::Small { 44.0 } else { 50.0 })
        .size(size)
        .keep_focus_on_enter(true)
        .event_filter(EventFilter {
            vertical_arrows: simple,
            ..EventFilter::default()
        })
        .enabled(enabled);
    let input = if simple { input.centered(0.0) } else { input };
    let editor = ui.add(input).accessible_name(match (chinese, simple) {
        (true, true) => "当前页",
        (true, false) => "页",
        (false, true) => "Current page",
        (false, false) => "Jump to page",
    });
    if editor.changed() {
        draft.text.retain(|character| character.is_ascii_digit());
    }
    if !simple {
        crate::typography(
            ui,
            crate::TextKind::Body,
            if chinese { "页" } else { "Page" },
        );
        if confirmation.is_some() || render_confirmation.is_some() {
            // Ant places the confirmation directly after the Page text node.
            ui.add_space(-pagination_gap(size));
        }
    }
    let confirmed = if let Some(render) = render_confirmation {
        ui.add_enabled_ui(enabled, |ui| render(ui, size, enabled))
            .inner
    } else {
        confirmation.is_some_and(|label| {
            let label = if label.is_empty() {
                if chinese { "确定" } else { "confirm" }
            } else {
                label
            };
            ui.add(Button::new(label).size(size).enabled(enabled))
                .clicked()
        })
    };
    let mut next = None;
    if enabled {
        let focused = editor.has_focus();
        let (enter, up, down, escape) = ui.input(|input| {
            (
                focused && input.key_pressed(Key::Enter),
                simple && focused && input.key_pressed(Key::ArrowUp),
                simple && focused && input.key_pressed(Key::ArrowDown),
                focused && input.key_pressed(Key::Escape),
            )
        });
        if escape {
            draft.text = if simple {
                page.to_string()
            } else {
                String::new()
            };
        } else if enter
            || (confirmation.is_none() && render_confirmation.is_none() && editor.lost_focus())
            || up
            || down
            || confirmed
        {
            if let Some(number) = draft.text.as_bytes().first().map(|_| {
                draft.text.bytes().fold(0_usize, |number, digit| {
                    number
                        .saturating_mul(10)
                        .saturating_add(usize::from(digit - b'0'))
                })
            }) {
                let number = if up {
                    number.saturating_sub(1)
                } else if down {
                    number.saturating_add(1)
                } else {
                    number
                };
                next = Some(number.clamp(1, count.max(1)));
            }
            draft.text = if simple {
                next.unwrap_or(page).to_string()
            } else {
                String::new()
            };
            draft.page = next.unwrap_or(page);
        }
    }
    ui.data_mut(|data| data.insert_temp(id, draft));
    (next, editor)
}

/// One number or jump in the visible page sequence.
enum PageItem {
    /// A direct page target.
    Page(usize),
    /// A five-page jump clipped to the first or last page.
    Jump {
        /// Page selected when the jumper is activated.
        target: usize,
        /// Whether the jumper advances toward the last page.
        forward: bool,
    },
}

/// Keep both ends visible while retaining the nearby page numbers.
/// Example: page 1 of 20 shows 1–5, the forward jumper, and 20 on a wide screen.
fn page_items(count: usize, page: usize, compact: bool, fewer: bool) -> Vec<PageItem> {
    let buffer = if fewer { 1 } else { 2 };
    if count <= 3 + 2 * buffer {
        return (1..=count).map(PageItem::Page).collect();
    }
    let mut start = page.saturating_sub(buffer).max(1);
    let mut end = page.saturating_add(buffer).min(count);
    if page <= buffer + 1 {
        end = 1 + buffer * 2;
    }
    if count - page <= buffer {
        start = count - buffer * 2;
    }
    let jump_back = page > 2 * buffer && page != 3;
    let jump_forward = count - page >= 2 * buffer && page != count - 2;
    if !fewer && jump_back && end != count {
        start += 1;
    }
    if !fewer && jump_forward && start != 1 {
        end -= 1;
    }
    let mut items = Vec::with_capacity(7);
    if start > 1 {
        items.push(PageItem::Page(1));
    }
    if jump_back {
        items.push(PageItem::Jump {
            target: page.saturating_sub(1 + buffer * 2).max(1),
            forward: false,
        });
    }
    // The browser keeps this wider sequence in the DOM but hides the two
    // pages adjacent to the jumpers below its desktop breakpoint.
    items.extend(
        (start..=end)
            .filter(|index| {
                *index == page
                    || !compact
                    || !(jump_back && *index == start || jump_forward && *index == end)
            })
            .map(PageItem::Page),
    );
    if jump_forward {
        items.push(PageItem::Jump {
            target: page.saturating_add(1 + buffer * 2).min(count),
            forward: true,
        });
    }
    if end != count {
        items.push(PageItem::Page(count));
    }
    items
}

/// Draw one pagination item or arrow. Example: current page 2 has a blue border and white fill.
fn page_control(
    ui: &mut Ui,
    item: PaginationItem<'_>,
    glyph: Option<(&str, Option<&str>)>,
    options: PaginationOptions<'_>,
    size: Size,
) -> bool {
    let content = options
        .item_render
        .map(|render| render(item))
        .unwrap_or_default();
    if matches!(content, PaginationItemRender::Hidden) {
        return false;
    }
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let active = item.selected;
    let enabled = item.enabled && ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let font = metrics.font(Size::Middle);
    let height = metrics.height(size);
    let text_padding = if item.kind == PaginationItemKind::Page {
        14.0
    } else {
        0.0
    };
    let text_width = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), theme.text)
            .size()
            .x
            + text_padding
    };
    let width = match content {
        PaginationItemRender::Default if glyph.is_none() => text_width(item.label),
        PaginationItemRender::Text(text) => text_width(text),
        PaginationItemRender::Paint { width, .. } if width.is_finite() => width,
        _ => height,
    };
    // Numbers leave the viewport as the window moves. Their IDs must follow the
    // logical targets so the focus can never land on another number by accident.
    let (_, rect) = ui.allocate_space(vec2(height.max(width), height));
    let response = ui.interact(rect, ui.unique_id().with(("pagination", item.label)), sense);
    let painter = ui.painter();
    let style = if item.kind == PaginationItemKind::Page {
        options.item_style
    } else {
        PaginationItemStyle::default()
    };
    let radius = style
        .radius
        .unwrap_or(metrics.radius(size).nw)
        .min((height * 0.5).round() as u8);
    let jump = matches!(content, PaginationItemRender::Default)
        && glyph.is_some_and(|(_, hover)| hover.is_some());
    let custom_link =
        matches!(content, PaginationItemRender::Text(_)) && item.kind != PaginationItemKind::Page;
    let color = if !enabled || (jump && !response.hovered()) {
        theme.muted
    } else if active {
        if response.hovered() {
            theme.primary.hover
        } else {
            theme.primary.normal
        }
    } else if jump {
        theme.primary.normal
    } else if custom_link {
        if response.hovered() {
            theme.primary.hover
        } else {
            theme.primary.normal
        }
    } else {
        theme.text
    };
    if active {
        painter.rect(
            rect,
            radius,
            style.fill.filter(|_| enabled).unwrap_or(theme.surface),
            Stroke::new(1.0, color),
            StrokeKind::Inside,
        );
    } else if enabled && let Some(fill) = style.fill {
        painter.rect_filled(rect, radius, fill);
    } else if enabled && response.hovered() && !jump && !custom_link {
        painter.rect_filled(
            rect,
            radius,
            if response.is_pointer_button_down_on() {
                theme.active_fill
            } else {
                theme.hover_fill
            },
        );
    }
    if enabled && metrics.focus_outline && response.has_focus() {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(2.0, theme.primary.border_hover),
            StrokeKind::Outside,
        );
    }
    if let PaginationItemRender::Paint { painter: paint, .. } = content {
        if ui.is_rect_visible(rect) {
            paint(&painter.with_clip_rect(rect), rect, color);
        }
    } else if let PaginationItemRender::Text(text) = content {
        painter.text(rect.center(), Align2::CENTER_CENTER, text, font, color);
    } else if let Some(icon) = glyph.and_then(|(name, hover)| {
        OfficialIcon::find(
            if response.hovered() {
                hover.unwrap_or(name)
            } else {
                name
            },
            IconStyle::Outlined,
        )
    }) {
        icon.paint(
            ui,
            Rect::from_center_size(
                rect.center(),
                egui::Vec2::splat(if jump && !response.hovered() {
                    20.0
                } else {
                    12.0
                }),
            ),
            IconColors {
                primary: color,
                secondary: Color32::TRANSPARENT,
            },
        );
    } else {
        let mut format = egui::text::TextFormat::simple(font, color);
        if active {
            format.coords.push("wght", 600.0);
        }
        let mut job = egui::text::LayoutJob::default();
        job.append(item.label, 0.0, format);
        let galley = painter.layout_job(job);
        let origin = Align2::CENTER_CENTER
            .anchor_size(rect.center(), galley.size())
            .min;
        painter.galley(origin, galley, color);
    }
    response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, active, item.label));
    let clicked = response.clicked();
    if !options.hide_title && ui.is_visible() && item.kind == PaginationItemKind::Page {
        pagination_title(response, item.label);
    }
    clicked
}

/// Show the hover title used for a numeric page or simple pager. Example: page two of three shows 2/3.
fn pagination_title(anchor: Response, title: &str) {
    crate::tooltip_with_behavior(
        anchor,
        title,
        Color32::from_gray(46),
        crate::PopupOptions {
            arrow: false,
            ..Default::default()
        },
        crate::PopupBehavior {
            mouse_enter_delay: std::time::Duration::from_millis(500),
            mouse_leave_delay: std::time::Duration::ZERO,
            ..Default::default()
        },
        None,
    );
}

/// Choose a stage in a numbered sequence. Example: `steps(ui, &["Account", "Review"], &mut stage)`.
pub fn steps(ui: &mut Ui, labels: &[&str], current: &mut usize) -> bool {
    if labels.is_empty() {
        return false;
    }
    let before = *current;
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let diameter = metrics.height(Size::Middle);
    let font = metrics.font(Size::Large);
    let titles: Vec<_> = labels
        .iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), theme.text)
        })
        .collect();
    let gap = 16.0;
    let title_gap = 8.0;
    let intervals = titles.len() - 1;
    let natural = titles
        .iter()
        .map(|title| title.size().x + diameter + title_gap)
        .sum::<f32>();
    let room = ui.available_width().max(0.0);
    let room = if room.is_finite() {
        room
    } else {
        natural + 2.0 * gap * intervals as f32
    };
    let vertical =
        ui.ctx().content_rect().width() < 576.0 || room < natural + 2.0 * gap * intervals as f32;
    let title_gap = if vertical { 16.0 } else { title_gap };
    let rail_width = if vertical || intervals == 0 {
        0.0
    } else {
        (room - natural) / intervals as f32 - 2.0 * gap
    };
    let size = if vertical {
        vec2(
            room,
            diameter * titles.len() as f32 + gap * intervals as f32,
        )
    } else {
        vec2(if intervals == 0 { natural } else { room }, diameter)
    };
    let (id, rect) = ui.allocate_space(size);
    let mut at = rect.min;
    for (index, (label, title)) in labels.iter().zip(titles).enumerate() {
        let width = diameter + title_gap + title.size().x;
        let item = Rect::from_min_size(at, vec2(width.min(room), diameter));
        let response = ui.interact(item, id.with(index), Sense::click());
        let active = index == *current;
        let completed = index < *current;
        let hovering = !active && response.hovered();
        let painter = ui.painter().with_clip_rect(rect);
        let center = pos2(at.x + diameter * 0.5, item.center().y);
        let (fill, glyph) = if active {
            (theme.primary.normal, theme.on_accent)
        } else if hovering {
            (theme.primary.background_hover, theme.primary.normal)
        } else if completed {
            (theme.primary.background, theme.primary.normal)
        } else {
            (theme.hover_fill, theme.secondary_text())
        };
        painter.circle_filled(center, diameter * 0.5, fill);
        if let Some(check) = completed
            .then(|| OfficialIcon::find("check", IconStyle::Outlined))
            .flatten()
        {
            check.paint(
                ui,
                Rect::from_center_size(center, vec2(14.0, 14.0)),
                IconColors {
                    primary: glyph,
                    secondary: Color32::TRANSPARENT,
                },
            );
        } else {
            painter.text(
                center,
                Align2::CENTER_CENTER,
                index + 1,
                metrics.font(Size::Middle),
                glyph,
            );
        }
        let title_color = if hovering {
            theme.primary.hover
        } else if active || completed {
            theme.text
        } else if theme.is_dark() {
            Color32::from_gray(128)
        } else {
            Color32::from_gray(140)
        };
        painter.galley_with_override_text_color(
            pos2(at.x + diameter + title_gap, center.y - title.size().y * 0.5),
            title,
            title_color,
        );
        if index < intervals {
            let color = if completed {
                theme.primary.normal
            } else {
                theme.muted
            };
            let stroke = Stroke::new(1.0, color);
            if vertical {
                painter.vline(
                    center.x,
                    (item.bottom() + 6.0)..=(item.bottom() + gap - 6.0),
                    stroke,
                );
            } else {
                let start = item.right() + gap;
                painter.hline(start..=start + rail_width, center.y, stroke);
            }
        }
        if metrics.focus_outline && response.has_focus() {
            paint_focus(ui, item);
        }
        response.widget_info(|| {
            WidgetInfo::selected(
                Role::Button,
                ui.is_enabled(),
                active,
                format!("{}. {label}", index + 1),
            )
        });
        if response.clicked() {
            *current = index;
        }
        if vertical {
            at.y += diameter + gap;
        } else {
            at.x += width + 2.0 * gap + rail_width;
        }
    }
    *current != before
}

/// Switch between named panels. Example: `tabs(ui, &["Summary", "Activity"], &mut current, draw_panel)`.
/// An empty list calls the renderer with index 0. Use `tabs_optional` for dynamic lists that can be empty.
pub fn tabs<R>(
    ui: &mut Ui,
    labels: &[&str],
    current: &mut usize,
    panel: impl FnOnce(&mut Ui, usize) -> R,
) -> R {
    if labels.is_empty() {
        return panel(ui, 0);
    }
    let active = (*current).min(labels.len() - 1);
    let items: Vec<_> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| (ui.scope_id().with(index), TabItem::new("", label)))
        .collect();
    let action = ui.scope(|ui| {
        tab_strip_with_margin(
            ui,
            &items,
            Some(active),
            TabsOptions::default(),
            TabBarExtras::default(),
        )
    });
    let visible = if let Some(TabAction::Select(selected)) = action.inner {
        *current = selected;
        selected
    } else {
        active
    };
    draw_tab_panel(ui, items[visible].0, labels[visible], |ui| {
        panel(ui, visible)
    })
}

/// A tab heading with its stable identity and optional affordances.
#[derive(Clone, Copy)]
pub struct TabItem<'a> {
    /// Stable key for selecting and editing the tab.
    pub key: &'a str,
    /// Visible heading and accessible tab name.
    pub label: &'a str,
    /// Optional icon before the heading.
    pub icon: Option<OfficialIcon>,
    /// Prevent user selection or closing.
    pub disabled: bool,
    /// Show the close button in an editable card strip.
    pub closable: bool,
    /// Optional override for the default close icon.
    pub close_icon: Option<OfficialIcon>,
    /// Initialize owned panel state before the tab is selected and keep it while hidden.
    pub force_render: bool,
    /// Release owned panel state when hidden. The strip's option takes precedence.
    pub destroy_on_hidden: Option<bool>,
}

impl<'a> TabItem<'a> {
    /// Make an enabled tab. Example: `TabItem::new("logs", "Logs")` can be closed in editable tabs.
    pub const fn new(key: &'a str, label: &'a str) -> Self {
        Self {
            key,
            label,
            icon: None,
            disabled: false,
            closable: true,
            close_icon: None,
            force_render: false,
            destroy_on_hidden: None,
        }
    }
}

/// Visual treatment and editing controls for a tab strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabKind {
    /// Text headings and a selection underline.
    #[default]
    Line,
    /// Bordered headings without editing controls.
    Card,
    /// Bordered headings with add and close buttons.
    EditableCard,
}

/// Position of the tab strip relative to its content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabPlacement {
    /// Show the strip above the panel.
    #[default]
    Top,
    /// Show the strip below the panel.
    Bottom,
    /// Show the strip at the leading edge of the panel.
    Start,
    /// Show the strip at the trailing edge of the panel.
    End,
}

impl TabPlacement {
    /// Identify a column of tabs. Example: Start uses Up and Down.
    fn vertical(self) -> bool {
        matches!(self, Self::Start | Self::End)
    }

    /// Return the tab strip's flow axis. Example: Top lays headings along X.
    fn axis(self) -> usize {
        usize::from(self.vertical())
    }

    /// Place the ink or border at the edge adjoining the content.
    fn paint_divider(self, ui: &Ui, rect: Rect, inset: f32, stroke: Stroke) {
        let painter = ui.painter();
        match self {
            Self::Top => painter.hline(rect.x_range(), rect.bottom() - inset, stroke),
            Self::Bottom => painter.hline(rect.x_range(), rect.top() + inset, stroke),
            Self::Start => painter.vline(rect.right() - inset, rect.y_range(), stroke),
            Self::End => painter.vline(rect.left() + inset, rect.y_range(), stroke),
        };
    }
}

/// Appearance and controls for a keyed tab strip.
#[derive(Clone, Copy)]
pub struct TabsOptions<'a> {
    /// Select the strip appearance and editing controls.
    pub kind: TabKind,
    /// Position of the strip relative to the active panel.
    pub placement: TabPlacement,
    /// Heading and add-button size. When omitted, inherit the provider size.
    pub size: Option<Size>,
    /// Center tabs in the space left by the parent layout.
    pub centered: bool,
    /// Hide the built-in add button for an external add control.
    pub hide_add: bool,
    /// Optional override for the default add icon.
    pub add_icon: Option<OfficialIcon>,
    /// Override the spacing between adjacent tabs.
    pub gutter: Option<f32>,
    /// Length, alignment and motion of the line-style indicator.
    pub indicator: TabsIndicator,
    /// Thickness of the line indicator, measured inward from the panel edge.
    pub indicator_thickness: Option<f32>,
    /// Optional weight for headings in the default bar. Example: 700 requests bold text.
    pub heading_weight: Option<f32>,
    /// Cross-fade panels when the selected tab changes.
    pub animate_panel: bool,
    /// Override the per-item policy for releasing state in `tabs_with_panel_state`.
    pub destroy_on_hidden: Option<bool>,
    /// Presentation and interaction of the overflow menu.
    pub more: TabsMore<'a>,
    /// Wrap or replace the complete bar. The panel uses the same controlled selection.
    pub render_tab_bar: Option<&'a TabBarRenderer<'a>>,
    /// Wrap or replace each visible heading drawn by the default bar.
    pub render_tab_node: Option<&'a TabNodeRenderer<'a>>,
    /// Enable pointer reordering and report the dragged and destination keys on drop.
    pub on_tab_reorder: Option<&'a dyn Fn(TabReorder<'_>)>,
    /// Report the direction whenever the visible strip moves.
    pub on_tab_scroll: Option<&'a dyn Fn(TabScrollDirection)>,
}

/// Wrap the full bar, including overflow and add controls. Example: call `bar.default_bar(ui)` in a frame.
pub type TabBarRenderer<'a> = dyn Fn(&mut Ui, &mut TabBar<'_, '_>) + 'a;

/// Wrap a visible heading. Example: call `default_node(ui)` before painting an underline.
pub type TabNodeRenderer<'a> = dyn Fn(&mut Ui, TabNode<'_>, &mut dyn FnMut(&mut Ui)) + 'a;

/// Supply the default bar or emit a controlled action from a replacement.
pub struct TabBar<'a, 'items> {
    /// Entries identified by the caller's scope and stable keys.
    items: &'a [(Id, TabItem<'items>)],
    /// Position of the selected item in the current list.
    active: Option<usize>,
    /// Placement of the bar relative to the panel.
    pub placement: TabPlacement,
    /// Draw the default bar at most once.
    render: Option<&'a mut dyn FnMut(&mut Ui) -> Option<TabAction>>,
    /// The action chosen by the default bar or replacement.
    action: Option<TabAction>,
}

impl<'items> TabBar<'_, 'items> {
    /// Iterate through all items, including offscreen tabs. Example: create a menu from their labels.
    pub fn items(&self) -> impl Iterator<Item = TabItem<'items>> + '_ {
        self.items.iter().map(|(_, item)| *item)
    }

    /// Read the selected key. Example: draw a selected style when `active_key() == Some("logs")`.
    pub fn active_key(&self) -> Option<&'items str> {
        self.active.map(|index| self.items[index].1.key)
    }

    /// Draw the default bar once. Example: pass a custom child layout.
    pub fn default_bar(&mut self, ui: &mut Ui) {
        if let Some(render) = self.render.take() {
            self.action = render(ui).or(self.action.take());
        }
    }

    /// Request selection of an enabled tab. Example: `bar.select("logs")`.
    pub fn select(&mut self, key: &str) {
        if let Some(index) = self
            .items
            .iter()
            .position(|(_, item)| item.key == key && !item.disabled)
        {
            self.action = Some(TabAction::Select(index));
        }
    }

    /// Request a new tab. Example: call `bar.add()` from a custom add button.
    pub fn add(&mut self) {
        self.action = Some(TabAction::Add);
    }

    /// Request removal of an enabled, closable tab. Example: `bar.remove("logs")`.
    pub fn remove(&mut self, key: &str) {
        if let Some(index) = self
            .items
            .iter()
            .position(|(_, item)| item.key == key && item.closable && !item.disabled)
        {
            self.action = Some(TabAction::Remove(index));
        }
    }
}

/// Information and hit response for a visible heading.
pub struct TabNode<'a> {
    /// Key, label, and presentation options of this item.
    pub item: TabItem<'a>,
    /// Area in which the heading is painted, including its drag transform.
    pub rect: Rect,
    /// Pointer, focus and accessibility response of the built-in tab.
    pub response: &'a Response,
    /// Whether the corresponding panel is selected.
    pub active: bool,
    /// Whether the pointer is currently dragging this heading.
    pub dragging: bool,
}

/// Drop request for an enabled heading. The caller owns the item order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabReorder<'a> {
    /// Key of the heading being moved.
    pub key: &'a str,
    /// Key occupying the destination index before this move.
    pub over: &'a str,
}

/// Direction in which a tab scroll reveals additional content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabScrollDirection {
    /// Earlier horizontal headings move into view.
    Left,
    /// Later horizontal headings move into view.
    Right,
    /// Earlier vertical headings move into view.
    Top,
    /// Later vertical headings move into view.
    Bottom,
}

/// Options for the dropdown that shows clipped tab labels.
#[derive(Clone, Copy)]
pub struct TabsMore<'a> {
    /// Icon for the overflow button. Omit to use the Ant Design ellipsis.
    pub icon: Option<OfficialIcon>,
    /// Inputs that toggle or show the dropdown.
    pub triggers: &'a [PopupTrigger],
    /// Optional caller-owned visibility.
    pub open: Option<bool>,
    /// Report requests to change visibility, including outside dismissal and selection.
    pub on_open_change: Option<&'a dyn Fn(bool)>,
    /// Preferred alignment relative to the button.
    pub placement: RectAlign,
    /// Anchor a context menu at the secondary click position.
    pub align_point: bool,
    /// Delay before opening on pointer entry.
    pub mouse_enter_delay: std::time::Duration,
    /// Delay before closing after the pointer leaves the trigger and the popup.
    pub mouse_leave_delay: std::time::Duration,
    /// Draw custom popup content, optionally including the default list.
    pub popup_render: Option<&'a dyn Fn(&mut Ui, &mut TabsMorePopup<'_>)>,
}

impl Default for TabsMore<'_> {
    /// Use the standard ellipsis with hover delays. Example: pointer entry opens after 100 ms.
    fn default() -> Self {
        Self {
            icon: None,
            triggers: &[PopupTrigger::Hover],
            open: None,
            on_open_change: None,
            placement: RectAlign::BOTTOM_START,
            align_point: false,
            mouse_enter_delay: std::time::Duration::from_millis(100),
            mouse_leave_delay: std::time::Duration::from_millis(100),
            popup_render: None,
        }
    }
}

/// Content and actions available to a custom Tabs overflow popup.
pub struct TabsMorePopup<'a> {
    /// Options clipped by the tab strip, together with their original positions.
    hidden: &'a [(usize, Id, TabItem<'a>)],
    /// Whether the built-in list can remove tabs.
    editable: bool,
    /// Stable identity used by the default list.
    id: Id,
    /// Whether the first visible frame should move focus to a popup control.
    pub focus_requested: bool,
    /// Action chosen by the renderer during this frame.
    action: Option<TabAction>,
    /// Whether the renderer requested dismissal.
    closed: bool,
}

impl<'a> TabsMorePopup<'a> {
    /// Inspect the clipped headings. Example: filter their labels to build a searchable menu.
    pub fn items(&self) -> impl Iterator<Item = TabItem<'a>> + '_ {
        self.hidden.iter().map(|(_, _, item)| *item)
    }

    /// Activate a clipped, enabled tab and close the popup. Example: `popup.select("reports")`.
    pub fn select(&mut self, key: &str) {
        if let Some((index, _, _)) = self
            .hidden
            .iter()
            .find(|(_, _, item)| item.key == key && !item.disabled)
        {
            self.action = Some(TabAction::Select(*index));
            self.close();
        }
    }

    /// Dismiss the popup without selecting a tab. Example: use from a Cancel button.
    pub fn close(&mut self) {
        self.closed = true;
    }

    /// Draw the built-in keyboard-operable list. Example: add a header above the default list.
    pub fn default_menu(&mut self, ui: &mut Ui) {
        let theme = Theme::current(ui);
        let font = ThemeMetrics::current(ui).font(Size::Middle);
        let width = self
            .hidden
            .iter()
            .fold(120.0_f32, |width, (_, _, item)| {
                let close_width = if self.editable && item.closable && !item.disabled {
                    28.0
                } else {
                    0.0
                };
                width.max(
                    ui.painter()
                        .layout_no_wrap(item.label.to_owned(), font.clone(), theme.text)
                        .size()
                        .x
                        + 24.0
                        + close_width,
                )
            })
            .min((ui.ctx().content_rect().width() - 8.0).max(24.0));
        picker_scroll(ui, self.id.with("overflow-scroll"), 192.0, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                node.set_role(Role::ListBox);
                node.set_label("Hidden tabs");
            });
            let responses: Vec<_> = self
                .hidden
                .iter()
                .filter_map(|(index, item_id, item)| {
                    let (response, remove) = tab_overflow_row(
                        ui,
                        self.id.with(("overflow-row", *item_id)),
                        *item,
                        width,
                        self.editable,
                    );
                    if response.clicked() {
                        self.action = Some(TabAction::Select(*index));
                        self.closed = true;
                    } else if remove {
                        self.action = Some(TabAction::Remove(*index));
                    }
                    (!item.disabled).then_some(response)
                })
                .collect();
            if self.focus_requested {
                if let Some(first) = responses.first() {
                    first.request_focus();
                    ui.memory_mut(|memory| memory.move_focus(Default::default()));
                }
            } else {
                move_navigation_focus(ui, &responses, true);
            }
        });
    }
}

/// Length of the selected Tabs indicator along the strip.
#[derive(Clone, Copy, Debug, Default)]
pub enum TabsIndicatorSize {
    /// Match the active tab's width or height.
    #[default]
    Tab,
    /// Use a fixed length in points.
    Points(f32),
    /// Resolve the length from the active tab's width or height.
    Transform(fn(f32) -> f32),
}

/// Indicator styling for line tabs.
#[derive(Clone, Copy, Debug)]
pub struct TabsIndicator {
    /// Length along the strip.
    pub size: TabsIndicatorSize,
    /// Anchor the indicator at the start, center or end of the active tab.
    pub align: Align,
    /// Slide and resize the indicator when the selected tab changes.
    pub animated: bool,
}

impl Default for TabsIndicator {
    /// Use the active tab length and enable motion. Example: a 60-point tab gets a 60-point indicator.
    fn default() -> Self {
        Self {
            size: TabsIndicatorSize::Tab,
            align: Align::Center,
            animated: true,
        }
    }
}

impl Default for TabsOptions<'_> {
    /// Use the standard medium line strip. Example: set `kind` to `EditableCard` to enable editing.
    fn default() -> Self {
        Self {
            kind: TabKind::Line,
            placement: TabPlacement::Top,
            size: None,
            centered: false,
            hide_add: false,
            add_icon: None,
            gutter: None,
            indicator: TabsIndicator::default(),
            indicator_thickness: None,
            heading_weight: None,
            animate_panel: false,
            destroy_on_hidden: None,
            more: TabsMore::default(),
            render_tab_bar: None,
            render_tab_node: None,
            on_tab_reorder: None,
            on_tab_scroll: None,
        }
    }
}

/// Interaction reported by a controlled tab strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabEvent<'a> {
    /// A tab was activated, with its stable key.
    Select(&'a str),
    /// The built-in add button was activated.
    Add,
    /// A tab's close button was activated, with its stable key.
    Remove(&'a str),
}

/// Custom content occupying a fixed area at an edge of the label viewport.
pub struct TabBarSlot<'a> {
    /// Area in egui points reserved for the content, including any desired spacing.
    pub size: egui::Vec2,
    /// Draw the content inside the supplied area. Example: `&mut |ui| { ui.add(Button::new("Add")); }`.
    pub content: &'a mut dyn FnMut(&mut Ui),
}

/// Optional content flanking the tab labels.
#[derive(Default)]
pub struct TabBarExtras<'a> {
    /// Left slot on horizontal strips and top slot on vertical strips.
    pub leading: Option<TabBarSlot<'a>>,
    /// Right slot on horizontal strips and bottom slot on vertical strips.
    pub trailing: Option<TabBarSlot<'a>>,
}

/// Show tabs with a caller-owned active key and list.
/// Example: `TabEvent::Remove("logs")` lets the caller remove the item and choose a new active key.
pub fn tabs_with<'a, R>(
    ui: &mut Ui,
    items: &[TabItem<'a>],
    active_key: Option<&str>,
    options: TabsOptions<'_>,
    panel: impl FnOnce(&mut Ui, &'a str) -> R,
) -> (Option<R>, Option<TabEvent<'a>>) {
    tabs_with_extras(
        ui,
        items,
        active_key,
        options,
        TabBarExtras::default(),
        panel,
    )
}

/// Show a controlled tab strip with optional content beside its labels.
/// Example: provide `TabBarExtras::trailing` to place an action after the overflow button.
pub fn tabs_with_extras<'a, R>(
    ui: &mut Ui,
    items: &[TabItem<'a>],
    active_key: Option<&str>,
    options: TabsOptions<'_>,
    extras: TabBarExtras<'_>,
    panel: impl FnOnce(&mut Ui, &'a str) -> R,
) -> (Option<R>, Option<TabEvent<'a>>) {
    let identified: Vec<_> = items
        .iter()
        .map(|item| (ui.scope_id().with(item.key), *item))
        .collect();
    let active = active_key.and_then(|key| items.iter().position(|item| item.key == key));
    let motion_id = ui
        .next_auto_id()
        .with(("tab-panel-motion", options.placement.axis()));
    let animate_panel = options.animate_panel && ThemeMetrics::current(ui).motion;
    let draw_panel = |ui: &mut Ui| {
        if active.is_none() || !animate_panel {
            tabs_motion::release_panel(ui.ctx(), motion_id);
        }
        active.map(|active| {
            let (id, item) = identified[active];
            draw_tab_panel_at(ui, id, item.label, options.placement, |ui| {
                if animate_panel && ui.is_visible() && !ui.is_sizing_pass() {
                    tabs_motion::draw_panel(ui, motion_id, id, |ui| panel(ui, item.key))
                } else {
                    panel(ui, item.key)
                }
            })
        })
    };
    let draw_strip = |ui: &mut Ui| {
        ui.scope(|ui| tab_strip_with_margin(ui, &identified, active, options, extras))
    };
    let (panel, action) = match options.placement {
        TabPlacement::Top => {
            let strip = draw_strip(ui);
            (draw_panel(ui), strip.inner)
        }
        TabPlacement::Bottom => {
            let panel = draw_panel(ui);
            if panel.is_some() {
                ui.add_space(tab_panel_gap(ui, TabPlacement::Bottom));
            }
            (panel, draw_strip(ui).inner)
        }
        TabPlacement::Start | TabPlacement::End => {
            let start = options.placement == TabPlacement::Start;
            let layout = if start {
                egui::Layout::left_to_right(Align::Min)
            } else {
                egui::Layout::right_to_left(Align::Min)
            };
            let row = ui.with_layout(layout, |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let strip = draw_strip(ui);
                let panel = ui.vertical(draw_panel).inner;
                (panel, strip)
            });
            let (panel, strip) = row.inner;
            let rect = strip.response.rect;
            if row.response.rect.bottom() > rect.bottom() {
                let extension = Rect::from_min_max(
                    rect.left_bottom(),
                    pos2(rect.right(), row.response.rect.bottom()),
                );
                options.placement.paint_divider(
                    ui,
                    extension,
                    0.5,
                    Stroke::new(1.0, Theme::current(ui).border),
                );
            }
            (panel, strip.inner)
        }
    };
    let event = action.map(|action| match action {
        TabAction::Select(index) => TabEvent::Select(items[index].key),
        TabAction::Add => TabEvent::Add,
        TabAction::Remove(index) => TabEvent::Remove(items[index].key),
    });
    (panel, event)
}

/// Draw the panel in a scope keyed to its tab. Example: switching labels keeps each panel's own IDs.
fn draw_tab_panel<R>(ui: &mut Ui, id: Id, label: &str, panel: impl FnOnce(&mut Ui) -> R) -> R {
    draw_tab_panel_at(ui, id, label, TabPlacement::Top, panel)
}

/// Apply the spacing on the content side of the tab strip, then draw its panel.
fn draw_tab_panel_at<R>(
    ui: &mut Ui,
    id: Id,
    label: &str,
    placement: TabPlacement,
    panel: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.scope(|ui| {
        if placement == TabPlacement::Top {
            ui.add_space(tab_panel_gap(ui, placement));
        }
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(Role::TabPanel);
            node.set_label(label);
        });
        if placement.vertical() {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if placement == TabPlacement::Start {
                    ui.add_space(24.0);
                }
                let mut body = ui.new_child(
                    UiBuilder::new()
                        .id_salt(id)
                        .max_rect(ui.available_rect_before_wrap())
                        .layout(egui::Layout::top_down(Align::Min)),
                );
                if placement == TabPlacement::End {
                    body.set_max_width((body.available_width() - 24.0).max(0.0));
                }
                let result = panel(&mut body);
                ui.advance_cursor_after_rect(body.min_rect());
                if placement == TabPlacement::End {
                    ui.add_space(24.0);
                }
                result
            })
            .inner
        } else {
            ui.push_id(id, panel).inner
        }
    })
    .inner
}

/// Resolve the additional distance between a horizontal strip and its panel.
/// Example: a 20-point margin with 8-point item spacing adds 12 points.
fn tab_panel_gap(ui: &Ui, placement: TabPlacement) -> f32 {
    let tokens = ComponentTokens::current(ui).tabs.unwrap_or_default();
    let margin = match (tokens.horizontal_bar_margin, placement) {
        (Some(margin), TabPlacement::Top) => margin.bottom,
        (Some(_), TabPlacement::Bottom) => 16.0,
        _ => tokens.horizontal_margin.unwrap_or(16.0),
    };
    margin - ui.spacing().item_spacing.y
}

/// Apply the bar's physical margins around a horizontal strip.
/// Example: a 9-point left margin moves the first tab 9 points inward.
fn tab_strip_with_margin(
    ui: &mut Ui,
    items: &[(Id, TabItem<'_>)],
    active: Option<usize>,
    options: TabsOptions<'_>,
    extras: TabBarExtras<'_>,
) -> Option<TabAction> {
    if let Some(render_bar) = options.render_tab_bar {
        let mut extras = Some(extras);
        let mut default = |ui: &mut Ui| {
            draw_default_tab_strip(
                ui,
                items,
                active,
                options,
                extras.take().unwrap_or_default(),
            )
        };
        let mut bar = TabBar {
            items,
            active,
            placement: options.placement,
            render: Some(&mut default),
            action: None,
        };
        render_bar(ui, &mut bar);
        return bar.action;
    }
    draw_default_tab_strip(ui, items, active, options, extras)
}

/// Draw the standard bar with its physical margins. Example: a 9-point left margin shifts its first tab.
fn draw_default_tab_strip(
    ui: &mut Ui,
    items: &[(Id, TabItem<'_>)],
    active: Option<usize>,
    options: TabsOptions<'_>,
    extras: TabBarExtras<'_>,
) -> Option<TabAction> {
    let margin = ComponentTokens::current(ui)
        .tabs
        .and_then(|tokens| tokens.horizontal_bar_margin);
    let Some(margin) = margin.filter(|_| !options.placement.vertical()) else {
        return tab_strip(ui, items, active, options, extras);
    };
    let mut bounds = ui.available_rect_before_wrap();
    bounds.min.x += margin.left;
    bounds.max.x = (bounds.max.x - margin.right).max(bounds.min.x + 1.0);
    if options.placement == TabPlacement::Top {
        bounds.min.y += margin.top;
        bounds.max.y = bounds.max.y.max(bounds.min.y);
    }
    let mut strip = ui.new_child(UiBuilder::new().max_rect(bounds));
    let event = tab_strip(&mut strip, items, active, options, extras);
    let mut used = strip.min_rect();
    used.max.x += margin.right;
    ui.advance_cursor_after_rect(used);
    event
}

/// Dispatch a tab strip interaction using the current layout's item indexes.
enum TabAction {
    /// Activate the item at this index.
    Select(usize),
    /// Add a tab to the caller's collection.
    Add,
    /// Remove the item at this index.
    Remove(usize),
}

/// Draw only the keyed tab bar. Example: Card places the bar in its header and renders its body below.
pub(crate) fn keyed_tabs_bar<'a>(
    ui: &mut Ui,
    items: &[TabItem<'a>],
    active_key: Option<&str>,
    options: TabsOptions<'_>,
    extras: TabBarExtras<'_>,
) -> Option<TabEvent<'a>> {
    let identified: Vec<_> = items
        .iter()
        .map(|item| (ui.scope_id().with(item.key), *item))
        .collect();
    let active = active_key.and_then(|key| items.iter().position(|item| item.key == key));
    tab_strip_with_margin(ui, &identified, active, options, extras).map(|action| match action {
        TabAction::Select(index) => TabEvent::Select(items[index].key),
        TabAction::Add => TabEvent::Add,
        TabAction::Remove(index) => TabEvent::Remove(items[index].key),
    })
}

/// Cached horizontal position and the inputs that can bring another tab into view.
#[derive(Clone, Copy, Default)]
struct TabStripState {
    /// Offset from the first label.
    offset: f32,
    /// Last externally selected tab.
    active: Option<Id>,
    /// Last tab receiving keyboard focus.
    focused: Option<Id>,
    /// Last width assigned to the scrollable part of the bar.
    viewport_width: f32,
    /// Last total width of the labels, including gutters.
    content_width: f32,
}

/// A line indicator transitioning between ranges in the unscrolled strip.
#[derive(Clone, Copy)]
struct TabIndicatorMotion {
    /// Range visible when the transition began.
    from: egui::Rangef,
    /// Range of the newly selected tab.
    to: egui::Rangef,
    /// Input time when the transition began.
    started: f64,
}

impl TabIndicatorMotion {
    /// Sample a 300 ms Ant transition. Example: after 300 ms, the range matches the target.
    fn at(self, time: f64) -> egui::Rangef {
        let elapsed = ((time - self.started) / 0.3) as f32;
        let fraction = crate::overlays::css_bezier(elapsed.clamp(0.0, 1.0), 0.25, 0.1, 0.25, 1.0);
        egui::Rangef::new(
            egui::lerp(self.from.min..=self.to.min, fraction),
            egui::lerp(self.from.max..=self.to.max, fraction),
        )
    }
}

/// Text measured once with horizontal space for any visible card controls.
struct TabHeading {
    /// Start position on the full strip.
    left: f32,
    /// Total heading width, including optional padding and controls.
    width: f32,
    /// Text used for painting and accessibility.
    galley: std::sync::Arc<egui::Galley>,
}

/// Paint one row, its editing controls and its overflow list. Example: selecting a hidden tab reveals its heading.
fn tab_strip(
    ui: &mut Ui,
    items: &[(Id, TabItem<'_>)],
    active: Option<usize>,
    options: TabsOptions<'_>,
    extras: TabBarExtras<'_>,
) -> Option<TabAction> {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let size = options
        .size
        .or(ComponentDefaults::current(ui).size)
        .unwrap_or_default();
    let mut font = if size == Size::Large {
        metrics.font(Size::Large)
    } else {
        metrics.font(Size::Middle)
    };
    let tokens = ComponentTokens::current(ui).tabs.unwrap_or_default();
    let font_size = match size {
        Size::Small => tokens.title_font_size_small,
        Size::Middle => tokens.title_font_size,
        Size::Large => tokens.title_font_size_large,
    };
    if let Some(font_size) = font_size.filter(|value| value.is_finite() && *value > 0.0) {
        font.size = font_size;
    }
    let card = options.kind != TabKind::Line;
    let editable = options.kind == TabKind::EditableCard;
    let placement = options.placement;
    let vertical = placement.vertical();
    let axis = placement.axis();
    let line_factor = if size == Size::Large {
        24.0 / 16.0
    } else {
        22.0 / 14.0
    };
    let base_font_size = metrics
        .font(if size == Size::Large {
            Size::Large
        } else {
            Size::Middle
        })
        .size;
    let base_line_height = (base_font_size * line_factor).round();
    let line_height = if font.size == base_font_size {
        base_line_height
    } else {
        font.size * line_factor
    };
    let card_height = match size {
        Size::Small => tokens
            .card_height_small
            .unwrap_or_else(|| metrics.height(Size::Middle)),
        Size::Middle => tokens
            .card_height
            .unwrap_or_else(|| metrics.height(Size::Large)),
        Size::Large => tokens
            .card_height_large
            .unwrap_or_else(|| metrics.height(Size::Large) + 8.0),
    }
    .max(1.0);
    let (height, padding) = if card {
        let override_padding = match size {
            Size::Small => tokens.card_padding_small,
            Size::Middle => tokens.card_padding,
            Size::Large => tokens.card_padding_large,
        };
        let padding = override_padding
            .unwrap_or_else(|| {
                vec2(
                    if size == Size::Small { 8.0 } else { 16.0 },
                    ((card_height - base_line_height) * 0.5 - 1.0).max(0.0),
                )
            })
            .max(egui::Vec2::ZERO);
        (line_height + 2.0 * (padding.y + 1.0), padding.x + 1.0)
    } else if vertical {
        let padding = tokens
            .vertical_item_padding
            .unwrap_or(vec2(24.0, 8.0))
            .max(egui::Vec2::ZERO);
        (line_height + 2.0 * padding.y, padding.x)
    } else {
        let padding = match size {
            Size::Small => tokens
                .horizontal_item_padding_small
                .unwrap_or(vec2(0.0, 8.0)),
            Size::Middle => tokens.horizontal_item_padding.unwrap_or(vec2(0.0, 12.0)),
            Size::Large => tokens
                .horizontal_item_padding_large
                .unwrap_or(vec2(0.0, 16.0)),
        }
        .max(egui::Vec2::ZERO);
        (line_height + 2.0 * padding.y, padding.x)
    };
    let gutter = options
        .gutter
        .unwrap_or(if card {
            tokens.card_gutter.unwrap_or(2.0)
        } else if vertical {
            tokens
                .vertical_tab_margin
                .map(|margin| margin.top)
                .or(tokens.vertical_item_margin)
                .unwrap_or(16.0)
        } else {
            tokens.horizontal_item_gutter.unwrap_or(32.0)
        })
        .max(0.0);
    let add = editable && !options.hide_add;
    let add_extent = card_height;
    let item_margin = tokens
        .vertical_tab_margin
        .filter(|_| vertical)
        .unwrap_or_default();
    let mut content_length = 0.0;
    let headings: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(index, (_, item))| {
            let galley = if let Some(weight) =
                options.heading_weight.filter(|weight| weight.is_finite())
            {
                // Shape the weighted text before measuring the tab or overflow cutoff.
                let mut format = egui::text::TextFormat::simple(font.clone(), theme.text);
                format.coords.push("wght", weight.clamp(1.0, 1000.0));
                let mut job = egui::text::LayoutJob::simple_format(item.label.to_owned(), format);
                job.break_on_newline = false;
                ui.fonts_mut(|fonts| fonts.layout_job(job))
            } else {
                ui.painter()
                    .layout_no_wrap(item.label.to_owned(), font.clone(), theme.text)
            };
            let icon_space = if item.icon.is_some() {
                font.size + 12.0
            } else {
                0.0
            };
            let close_space = if editable && item.closable && !item.disabled {
                28.0
            } else {
                0.0
            };
            let width = galley.size().x.max(1.0) + 2.0 * padding + icon_space + close_space;
            if index != 0 {
                content_length += gutter;
            }
            let left = content_length;
            content_length += if vertical { height } else { width };
            if index != 0 {
                content_length += item_margin.bottom;
            }
            TabHeading {
                left,
                width,
                galley,
            }
        })
        .collect();
    if add {
        content_length += add_extent + if items.is_empty() { 0.0 } else { gutter };
    }
    let leading_size = extras
        .leading
        .as_ref()
        .map_or(egui::Vec2::ZERO, |slot| slot.size);
    let trailing_size = extras
        .trailing
        .as_ref()
        .map_or(egui::Vec2::ZERO, |slot| slot.size);
    let slot_length = leading_size[axis].max(0.0) + trailing_size[axis].max(0.0);
    let available = ui.available_size()[axis];
    let full_length = if vertical {
        (content_length + slot_length)
            .max(height)
            .min(available.max(1.0))
    } else if available.is_finite() {
        available.max(1.0)
    } else {
        (content_length + slot_length).max(1.0)
    };
    let tab_cross = if vertical {
        let width = headings
            .iter()
            .enumerate()
            .map(|(index, heading)| {
                heading.width
                    + if index == 0 {
                        0.0
                    } else {
                        item_margin.left + item_margin.right
                    }
            })
            .fold(40.0, f32::max);
        width.min((ui.available_width() - 25.0).max(1.0))
    } else {
        if add { height.max(add_extent) } else { height }
    };
    let cross_limit = if vertical {
        (ui.available_width() - 25.0).max(1.0)
    } else {
        f32::INFINITY
    };
    let cross = tab_cross
        .max(leading_size[1 - axis])
        .max(trailing_size[1 - axis])
        .min(cross_limit);
    let size = if vertical {
        vec2(cross, full_length)
    } else {
        vec2(full_length, cross)
    };
    let (id, bar_rect) = ui.allocate_space(size);
    let scale = if slot_length > 0.0 {
        ((full_length - 1.0) / slot_length).min(1.0)
    } else {
        1.0
    };
    let leading_length = leading_size[axis].max(0.0) * scale;
    let trailing_length = trailing_size[axis].max(0.0) * scale;
    let mut rect = bar_rect;
    rect.min[axis] += leading_length;
    rect.max[axis] -= trailing_length;
    let length = rect.size()[axis];
    // Fractional tab metrics can lose subpixel precision when layout adds the
    // strip origin. Avoid reserving the overflow button for that rounding gap.
    let overflow = content_length > length + 0.01;
    let more_length = if overflow {
        (if vertical { height } else { 45.0 }).min(length * 0.5)
    } else {
        0.0
    };
    let add_length = if add && overflow {
        add_extent.min(length * 0.25)
    } else {
        0.0
    };
    let mut viewport = rect;
    viewport.max[axis] -= more_length + add_length;
    let viewport_length = viewport.size()[axis];
    let max_offset = (content_length - add_length - viewport_length).max(0.0);
    let alignment = if options.centered && !overflow {
        (length - content_length) * 0.5
    } else {
        0.0
    };
    let memory_id = id.with("tab-placement");
    let item_id = |index: usize| id.with(("tab", items[index].0));
    let focus_id = ui.memory(|memory| memory.focused());
    let enabled: Vec<_> = items
        .iter()
        .enumerate()
        .filter_map(|(index, (_, item))| (!item.disabled).then_some(index))
        .collect();
    let focused = enabled
        .iter()
        .copied()
        .find(|&index| focus_id == Some(item_id(index)));
    let active_id = active.map(|index| items[index].0);
    let focused_id = focused.map(|index| items[index].0);
    let mut state = ui
        .data(|data| data.get_temp::<TabStripState>(memory_id))
        .unwrap_or_default();
    let mut reveal = if state.active != active_id {
        active
    } else if state.focused != focused_id
        || state.viewport_width != viewport_length
        || state.content_width != content_length
    {
        focused.or(active)
    } else {
        None
    };
    let mut focus_target = focused;
    if let Some(focused) = focused
        && let Some(position) = enabled.iter().position(|index| *index == focused)
        && let Some(next) = navigation_destination(ui, position, enabled.len(), vertical)
    {
        let next = enabled[next];
        // Clear egui's spatial fallback while a previously clipped tab is registered.
        ui.memory_mut(|memory| {
            memory.move_focus(Default::default());
            if next != focused {
                memory.request_focus(item_id(next));
            }
        });
        reveal = Some(next);
        focus_target = Some(next);
    }
    let mut offset = state.offset.clamp(0.0, max_offset);
    if let Some(target) = reveal {
        let heading = &headings[target];
        offset = if heading.left < offset {
            heading.left
        } else {
            offset
                .max(heading.left + if vertical { height } else { heading.width } - viewport_length)
        }
        .clamp(0.0, max_offset);
    } else if overflow && ui.rect_contains_pointer(viewport) {
        ui.input_mut(|input| {
            let wheel = input.smooth_scroll_delta();
            let delta = if wheel.x.abs() > wheel.y.abs() {
                wheel.x
            } else {
                wheel.y
            };
            let next = (offset - delta).clamp(0.0, max_offset);
            if next != offset {
                input.smooth_scroll_delta = egui::Vec2::ZERO;
                offset = next;
            }
        });
    }
    if offset != state.offset
        && let Some(callback) = options.on_tab_scroll
    {
        let direction = match (vertical, offset > state.offset) {
            (false, false) => TabScrollDirection::Left,
            (false, true) => TabScrollDirection::Right,
            (true, false) => TabScrollDirection::Top,
            (true, true) => TabScrollDirection::Bottom,
        };
        if ui.is_visible() && !ui.is_sizing_pass() {
            callback(direction);
        }
    }
    state.offset = offset;
    state.viewport_width = viewport_length;
    state.content_width = content_length;
    state.active = active_id;
    state.focused = focus_target.map(|index| items[index].0);
    ui.data_mut(|data| data.insert_temp(memory_id, state));

    placement.paint_divider(
        ui,
        bar_rect,
        0.5,
        Stroke::new(
            1.0,
            if vertical {
                theme.border
            } else {
                theme.hover_fill
            },
        ),
    );
    ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
        node.set_role(Role::TabList);
        node.set_orientation(if vertical {
            egui::accesskit::Orientation::Vertical
        } else {
            egui::accesskit::Orientation::Horizontal
        });
    });
    if let Some(leading) = extras.leading {
        paint_tab_slot(
            ui,
            id.with("leading-extra"),
            tab_operation_rect(bar_rect, axis, bar_rect.min[axis], leading_length),
            leading,
        );
    }
    let mut clipped = ui.new_child(UiBuilder::new().id_salt("visible-tabs").max_rect(viewport));
    clipped.set_clip_rect(ui.clip_rect().intersect(viewport));
    let mut hidden = Vec::new();
    let mut action = None;
    let active_focus = active.filter(|index| !items[*index].1.disabled);
    let roving_focus = focus_target
        .or(active_focus)
        .or_else(|| enabled.first().copied());
    let reorder = options
        .on_tab_reorder
        .filter(|_| ui.is_enabled() && ui.is_visible() && !ui.is_sizing_pass());
    let axis_origin = rect.min[axis] + alignment - offset;
    let drag = reorder.and_then(|reorder| {
        tabs_reorder::update(
            ui,
            memory_id.with("reorder"),
            viewport,
            axis,
            axis_origin,
            height,
            &headings,
            items,
            item_id,
            reorder,
        )
    });
    let dragged = drag.as_ref().map(|drag| drag.index);
    // Draw the dragged heading over the targets. Its hit area stays at its original position.
    let paint_order = (0..items.len())
        .filter(|index| Some(*index) != dragged)
        .chain(dragged);
    for index in paint_order {
        let (_, item) = &items[index];
        let heading = &headings[index];
        let mut origin = rect.min;
        origin[axis] += alignment + heading.left - offset;
        let mut tab_width = if vertical { cross } else { heading.width };
        if vertical && index != 0 {
            origin.x += item_margin.left;
            tab_width = (tab_width - item_margin.left - item_margin.right).max(0.0);
        }
        if !vertical {
            origin.y = rect.bottom() - height;
            if placement == TabPlacement::Bottom {
                origin.y = rect.top();
            }
        }
        let tab_rect = Rect::from_min_size(origin, vec2(tab_width, height));
        let fully_visible = tab_rect.min[axis] >= viewport.min[axis] - 0.01
            && tab_rect.max[axis] <= viewport.max[axis] + 0.01;
        if overflow && !fully_visible {
            hidden.push((index, items[index].0, *item));
        }
        let close = editable && item.closable && !item.disabled;
        let mut hit = tab_rect.intersect(viewport);
        if close {
            hit.max.x = hit
                .right()
                .min(tab_rect.right() - padding + 4.0 - 18.0)
                .max(hit.left());
        }
        if !hit.is_positive() {
            continue;
        }
        let mut sense = if item.disabled {
            Sense::hover()
        } else if roving_focus == Some(index) {
            Sense::click()
        } else {
            Sense::CLICK
        };
        if reorder.is_some() && !item.disabled {
            sense |= Sense::DRAG;
        }
        let response = clipped.interact(hit, item_id(index), sense);
        response.widget_info(|| {
            WidgetInfo::labeled(Role::Tab, response.enabled() && !item.disabled, item.label)
        });
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_selected(active == Some(index));
        });
        let mut translation = egui::Vec2::ZERO;
        translation[axis] = drag.as_ref().map_or(0.0, |drag| {
            drag.translation(
                index,
                tabs_reorder::extent(&headings[drag.index], vertical, height),
                gutter + item_margin.bottom,
            )
        });
        let visual_rect = tab_rect.translate(translation);
        let mut painted = false;
        let mut default_node = |ui: &mut Ui| {
            if painted {
                return;
            }
            painted = true;
            paint_tab(
                ui,
                visual_rect,
                heading,
                *item,
                &response,
                active == Some(index),
                if vertical {
                    (tab_width - heading.width).max(0.0) * 0.5 + padding
                } else {
                    padding
                },
                card,
                font.size,
                placement,
            );
        };
        if let Some(render) = options.render_tab_node {
            render(
                &mut clipped,
                TabNode {
                    item: *item,
                    rect: visual_rect,
                    response: &response,
                    active: active == Some(index),
                    dragging: dragged == Some(index),
                },
                &mut default_node,
            );
        } else {
            default_node(&mut clipped);
        }
        if reorder.is_some() && !item.disabled && (response.hovered() || dragged == Some(index)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
        }
        if response.clicked() {
            if !response.has_focus() {
                response.request_focus();
            }
            action = Some(TabAction::Select(index));
        }
        if response.has_focus() {
            lock_navigation_arrows(ui, &response, vertical);
        }
        if close {
            let close_rect = Rect::from_center_size(
                pos2(tab_rect.right() - padding + 4.0 - 9.0, tab_rect.center().y),
                vec2(18.0, 22.0),
            );
            let icon = item
                .close_icon
                .or_else(|| OfficialIcon::find("close", IconStyle::Outlined));
            if tab_operation(
                &clipped,
                id.with(("close", items[index].0)),
                close_rect.translate(translation),
                icon,
                format!("Close {}", item.label),
                false,
                placement,
            ) {
                action = Some(TabAction::Remove(index));
            }
        }
    }
    let indicator_id = id.with((
        "tabs-indicator",
        axis,
        placement == TabPlacement::Bottom || placement == TabPlacement::End,
    ));
    if let Some(index) = active_focus.filter(|_| !card && ui.is_enabled()) {
        let heading = &headings[index];
        let tab_length = if vertical { height } else { heading.width };
        let size = match options.indicator.size {
            TabsIndicatorSize::Tab => tab_length,
            TabsIndicatorSize::Points(points) => points,
            TabsIndicatorSize::Transform(resolve) => resolve(tab_length),
        };
        let size = if size.is_finite() {
            size.max(0.0)
        } else {
            tab_length
        };
        let start = heading.left + (tab_length - size) * options.indicator.align.to_factor();
        let range = egui::Rangef::new(start, start + size);
        let range = tab_indicator_range(
            &clipped,
            indicator_id,
            range,
            options.indicator.animated && metrics.motion,
        );
        let mut marker = rect;
        // The indicator follows the layout position until the caller commits the drop.
        let origin = axis_origin;
        marker.min[axis] = origin + range.min;
        marker.max[axis] = origin + range.max;
        if !vertical {
            marker.min.y = if placement == TabPlacement::Bottom {
                rect.top()
            } else {
                rect.bottom() - height
            };
            marker.max.y = marker.min.y + height;
        }
        if range.span() > 0.0 {
            let ink = ComponentTokens::current(ui)
                .tabs
                .and_then(|tokens| tokens.ink_bar_color)
                .unwrap_or(theme.primary.normal);
            let thickness = options
                .indicator_thickness
                .filter(|thickness| thickness.is_finite())
                .unwrap_or(2.0)
                .clamp(0.0, marker.size()[1 - axis]);
            if thickness > 0.0 {
                placement.paint_divider(
                    &clipped,
                    marker,
                    thickness * 0.5,
                    Stroke::new(thickness, ink),
                );
            }
        }
    } else {
        ui.data_mut(|data| data.remove::<TabIndicatorMotion>(indicator_id));
    }
    if offset > 0.0 {
        paint_tab_edge(&clipped, viewport, true, axis);
    }
    if offset < max_offset {
        paint_tab_edge(&clipped, viewport, false, axis);
    }
    let more_id = id.with("more-tabs");
    if !hidden.is_empty() {
        if dragged.is_some() {
            hidden.sort_unstable_by_key(|(index, _, _)| *index);
        }
        let button = tab_operation_rect(rect, axis, viewport.max[axis], more_length);
        if let Some(overflow_action) =
            tab_overflow(ui, more_id, button, &hidden, editable, options.more)
        {
            if let TabAction::Select(index) = overflow_action {
                ui.memory_mut(|memory| memory.request_focus(item_id(index)));
            }
            action = Some(overflow_action);
        }
    } else {
        ui.data_mut(|data| data.remove::<TabsMoreState>(more_id));
        tabs_motion::release(ui.ctx(), more_id);
    }
    if add {
        let add_rect = if overflow {
            tab_operation_rect(rect, axis, viewport.max[axis] + more_length, add_length)
        } else {
            tab_operation_rect(
                rect,
                axis,
                rect.min[axis] + alignment + content_length - add_extent,
                add_extent,
            )
        };
        let mut add_rect = add_rect;
        if vertical {
            add_rect.min.x += 1.0;
            add_rect.max.x = (add_rect.max.x - 1.0).max(add_rect.min.x);
        }
        let icon = options
            .add_icon
            .or_else(|| OfficialIcon::find("plus", IconStyle::Outlined));
        if tab_operation(
            ui,
            id.with("add-tab"),
            add_rect,
            icon,
            "Add tab",
            true,
            placement,
        ) {
            action = Some(TabAction::Add);
        }
    }
    if let Some(trailing) = extras.trailing {
        paint_tab_slot(
            ui,
            id.with("trailing-extra"),
            tab_operation_rect(bar_rect, axis, rect.max[axis], trailing_length),
            trailing,
        );
    }
    action
}

/// Render a custom slot once using egui layout and clipping.
fn paint_tab_slot(ui: &mut Ui, id: Id, rect: Rect, slot: TabBarSlot<'_>) {
    if !rect.is_positive() {
        return;
    }
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(ui.clip_rect().intersect(rect));
    (slot.content)(&mut child);
}

/// Find the strip area occupied by an add or overflow control.
fn tab_operation_rect(rect: Rect, axis: usize, start: f32, extent: f32) -> Rect {
    let mut area = rect;
    area.min[axis] = start;
    area.max[axis] = start + extent;
    area
}

/// Shade the inside edge where labels leave the viewport. Example: a right shadow signals more tabs.
fn paint_tab_edge(ui: &Ui, viewport: Rect, start: bool, axis: usize) {
    let width = 10.0_f32.min(viewport.size()[axis]);
    let (outer, inner) = if start {
        (viewport.min[axis], viewport.min[axis] + width)
    } else {
        (viewport.max[axis], viewport.max[axis] - width)
    };
    let color = if Theme::current(ui).is_dark() {
        Color32::from_black_alpha(80)
    } else {
        Color32::from_black_alpha(20)
    };
    let mut shadow = egui::Mesh::default();
    let mut a = viewport.min;
    let mut b = viewport.min;
    let mut c = viewport.max;
    let mut d = viewport.max;
    a[axis] = outer;
    b[axis] = inner;
    c[axis] = inner;
    d[axis] = outer;
    shadow.colored_vertex(a, color);
    shadow.colored_vertex(b, Color32::TRANSPARENT);
    shadow.colored_vertex(c, Color32::TRANSPARENT);
    shadow.colored_vertex(d, color);
    shadow.add_triangle(0, 1, 2);
    shadow.add_triangle(2, 3, 0);
    ui.painter().add(egui::Shape::mesh(shadow));
}

/// Resolve the current indicator range. Example: an interrupted transition starts from its visible position.
fn tab_indicator_range(ui: &Ui, id: Id, target: egui::Rangef, animate: bool) -> egui::Rangef {
    if !animate {
        ui.data_mut(|data| data.remove::<TabIndicatorMotion>(id));
        return target;
    }
    let now = ui.input(|input| input.time);
    let motion = ui.data_mut(|data| {
        let motion = data.get_temp_mut_or(
            id,
            TabIndicatorMotion {
                from: target,
                to: target,
                started: now,
            },
        );
        if motion.to != target {
            *motion = TabIndicatorMotion {
                from: motion.at(now),
                to: target,
                started: now,
            };
        }
        *motion
    });
    if now < motion.started + 0.3 && motion.from != motion.to {
        ui.ctx().request_repaint();
        motion.at(now)
    } else {
        target
    }
}

/// Paint a tab and its focus ring. Example: an active tab label uses the primary blue.
fn paint_tab(
    ui: &Ui,
    rect: Rect,
    heading: &TabHeading,
    item: TabItem<'_>,
    response: &Response,
    active: bool,
    padding: f32,
    card: bool,
    icon_size: f32,
    placement: TabPlacement,
) {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let tokens = ComponentTokens::current(ui).tabs.unwrap_or_default();
    let size = heading.galley.size();
    let enabled = response.enabled() && !item.disabled;
    let color = if !enabled {
        theme.muted
    } else if response.is_pointer_button_down_on() {
        tokens.item_active_color.unwrap_or(theme.primary.active)
    } else if active {
        tokens.item_selected_color.unwrap_or(theme.primary.normal)
    } else if response.hovered() {
        tokens.item_hover_color.unwrap_or(theme.primary.hover)
    } else {
        tokens.item_color.unwrap_or(theme.text)
    };
    if card {
        paint_tab_card(ui, rect, Some(active), placement);
    }
    let mut text_at = pos2(rect.left() + padding, rect.center().y - size.y * 0.5);
    if let Some(icon) = item.icon {
        icon.paint(
            ui,
            Rect::from_center_size(
                pos2(text_at.x + icon_size * 0.5, rect.center().y),
                vec2(icon_size, icon_size),
            ),
            IconColors {
                primary: color,
                secondary: Color32::TRANSPARENT,
            },
        );
        text_at.x += icon_size + 12.0;
    }
    ui.painter()
        .galley_with_override_text_color(text_at, heading.galley.clone(), color);
    if response.has_focus() && metrics.focus_outline {
        ui.painter().rect_stroke(
            if card {
                rect.shrink(3.0)
            } else {
                Rect::from_min_size(text_at, size).expand2(vec2(1.0, 2.0))
            },
            0,
            Stroke::new(3.0, theme.primary.background_active),
            StrokeKind::Outside,
        );
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(if enabled {
            egui::CursorIcon::PointingHand
        } else {
            egui::CursorIcon::NotAllowed
        });
    }
}

/// Paint a rounded card and connect the selected card to its panel. Example: None gives the add button only a border.
fn paint_tab_card(ui: &Ui, rect: Rect, active: Option<bool>, placement: TabPlacement) {
    let theme = Theme::current(ui);
    let top = ThemeMetrics::current(ui).radius(Size::Large).nw;
    let corners = egui::CornerRadius {
        nw: if matches!(placement, TabPlacement::Top | TabPlacement::Start) {
            top
        } else {
            0
        },
        ne: if matches!(placement, TabPlacement::Top | TabPlacement::End) {
            top
        } else {
            0
        },
        sw: if matches!(placement, TabPlacement::Bottom | TabPlacement::Start) {
            top
        } else {
            0
        },
        se: if matches!(placement, TabPlacement::Bottom | TabPlacement::End) {
            top
        } else {
            0
        },
    };
    let fill = match active {
        Some(true) => theme.surface,
        Some(false) => ComponentTokens::current(ui)
            .tabs
            .and_then(|tokens| tokens.card_bg)
            .unwrap_or_else(|| {
                if theme.is_dark() {
                    Color32::from_gray(29)
                } else {
                    Color32::from_gray(250)
                }
            }),
        None => Color32::TRANSPARENT,
    };
    ui.painter().rect(
        rect,
        corners,
        fill,
        Stroke::new(1.0, theme.hover_fill),
        StrokeKind::Inside,
    );
    if active == Some(true) {
        let mut inner = rect;
        inner.min[placement.axis()] += 1.0;
        inner.max[placement.axis()] -= 1.0;
        placement.paint_divider(ui, inner, 0.5, Stroke::new(1.0, fill));
    }
}

/// Draw an editing button with independent focus and hit testing. Example: Close Logs emits removal without activating Logs.
fn tab_operation(
    ui: &Ui,
    id: Id,
    rect: Rect,
    icon: Option<OfficialIcon>,
    label: impl Into<String>,
    add: bool,
    placement: TabPlacement,
) -> bool {
    let hit = rect.intersect(ui.clip_rect());
    if !hit.is_positive() {
        return false;
    }
    let theme = Theme::current(ui);
    let response = ui
        .interact(hit, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let label = label.into();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), &label));
    if add {
        paint_tab_card(ui, rect, None, placement);
    }
    if let Some(icon) = icon {
        let (size, color) = if add {
            (
                14.0,
                if response.hovered() {
                    theme.primary.hover
                } else {
                    theme.text
                },
            )
        } else {
            (
                12.0,
                if response.hovered() {
                    theme.text
                } else {
                    theme.secondary_text()
                },
            )
        };
        icon.paint(
            ui,
            Rect::from_center_size(rect.center(), vec2(size, size)),
            IconColors {
                primary: color,
                secondary: Color32::TRANSPARENT,
            },
        );
    }
    if response.has_focus() && ThemeMetrics::current(ui).focus_outline {
        paint_focus(ui, rect.shrink(3.0));
    }
    response.clicked()
}

/// Per-button state for the more menu.
#[derive(Clone, Default)]
struct TabsMoreState {
    /// Most recently displayed visibility.
    open: bool,
    /// Whether the pointer has completed the hover delay.
    hovered: bool,
    /// Time at which the current hover entry or exit takes effect.
    hover_deadline: Option<f64>,
    /// Whether the focus trigger was active during the last frame.
    focused: bool,
    /// Keep the list open while the keyboard moves focus out of the button.
    keyboard_open: bool,
    /// Focus the first enabled option when the list has completed sizing.
    focus_first: bool,
    /// Last positioned rectangle, used to keep hover active inside the menu.
    panel: Option<Rect>,
    /// Secondary click position for point-aligned menus.
    context_point: Option<egui::Pos2>,
    /// Progress of the opening or closing motion.
    motion: tabs_motion::TabsPopupMotion,
}

impl TabsMoreState {
    /// Commit a delayed hover transition. Example: re-entering during the exit delay keeps the menu open.
    fn update_hover(
        &mut self,
        ui: &Ui,
        options: TabsMore<'_>,
        now: f64,
        inside: bool,
    ) -> Option<bool> {
        if inside == self.hovered {
            self.hover_deadline = None;
            return None;
        }
        let delay = if inside {
            options.mouse_enter_delay
        } else {
            options.mouse_leave_delay
        };
        let deadline = *self.hover_deadline.get_or_insert(now + delay.as_secs_f64());
        if now < deadline {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(deadline - now));
            return None;
        }
        self.hovered = inside;
        self.hover_deadline = None;
        Some(inside)
    }
}

/// Show the hidden labels in a keyboard-operable list. Example: choosing Reports reveals its tab.
fn tab_overflow(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    hidden: &[(usize, Id, TabItem<'_>)],
    editable: bool,
    options: TabsMore<'_>,
) -> Option<TabAction> {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let button = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    button.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), "More tabs"));
    if let Some(icon) = options
        .icon
        .or_else(|| OfficialIcon::find("ellipsis", IconStyle::Outlined))
    {
        icon.paint(
            ui,
            Rect::from_center_size(rect.center(), vec2(14.0, 14.0)),
            IconColors {
                primary: if ui.is_enabled() {
                    theme.text
                } else {
                    theme.muted
                },
                secondary: Color32::TRANSPARENT,
            },
        );
    }
    if metrics.focus_outline && button.has_focus() {
        paint_focus(ui, rect.shrink(5.0));
    }
    let mut state = ui
        .data(|data| data.get_temp::<TabsMoreState>(id))
        .unwrap_or_default();
    let (now, pointer, down, escape) = ui.input(|input| {
        (
            input.time,
            input.pointer.hover_pos(),
            input.key_pressed(Key::ArrowDown),
            input.key_pressed(Key::Escape),
        )
    });
    let is_trigger = |trigger| button.enabled() && options.triggers.contains(&trigger);
    let over_panel =
        pointer.is_some_and(|pos| state.panel.is_some_and(|panel| panel.contains(pos)));
    let hover = is_trigger(PopupTrigger::Hover) && (button.contains_pointer() || over_panel);
    let focus = is_trigger(PopupTrigger::Focus) && button.has_focus();
    let open = button.enabled() && options.open.unwrap_or(state.open);
    let hover_change = state.update_hover(ui, options, now, hover);
    let focus_change = (focus != state.focused).then_some(focus);
    state.focused = focus;
    let mut requested = None;
    if !state.keyboard_open {
        requested = hover_change.or(focus_change);
    }
    let keyboard_click = button.clicked() && !button.clicked_by(PointerButton::Primary);
    if button.enabled() && ((button.has_focus() && down) || (!open && keyboard_click)) {
        state.keyboard_open = true;
        state.focus_first = true;
        requested = Some(true);
    } else if is_trigger(PopupTrigger::Click) && button.clicked() {
        requested = Some(!open);
        state.context_point = None;
    } else if is_trigger(PopupTrigger::ContextMenu) && button.secondary_clicked() {
        state.context_point = pointer.filter(|_| options.align_point);
        requested = Some(true);
    }
    let mut visible = button.enabled() && options.open.unwrap_or(requested.unwrap_or(open));
    let was_visible = visible;
    let opacity = state.motion.update(now, visible, metrics.motion);
    let mut action = None;
    // Only click-based triggers and keyboard opening use outside clicks to dismiss.
    // Keep a repeat context click available for moving an already-open menu.
    let close_on_outside = (state.keyboard_open
        || is_trigger(PopupTrigger::Click)
        || is_trigger(PopupTrigger::ContextMenu))
        && !button.secondary_clicked();
    let mut popup = egui::Popup::from_response(&button)
        .open_bool(&mut visible)
        .close_behavior(if close_on_outside && options.popup_render.is_none() {
            egui::PopupCloseBehavior::CloseOnClickOutside
        } else {
            egui::PopupCloseBehavior::IgnoreClicks
        })
        .align(options.placement)
        .gap(4.0)
        .frame(egui::Frame::NONE);
    if options.popup_render.is_some() {
        popup = popup.accessible_name("Hidden tabs");
    }
    if let Some(point) = state.context_point {
        popup = popup.at_position(point);
    }
    let popup_edge = popup.get_best_align().child.y();
    let mut closed_by_renderer = false;
    let margin = if options.popup_render.is_some() { 0 } else { 4 };
    let frame = picker_popup_frame(ui).inner_margin(egui::Margin::symmetric(0, margin));
    let popup = popup.show(|ui| {
        register(
            ui.ctx(),
            ui.layer_id(),
            Some(button.layer_id),
            PopupType::Tabs,
        );
        let first_shape = crate::overlays::shape_count(ui.ctx(), ui.layer_id());
        // The first pass measures the popup while invisible. Focus only after its controls exist.
        let focus_requested = !ui.is_sizing_pass() && std::mem::take(&mut state.focus_first);
        let mut content = TabsMorePopup {
            hidden,
            editable,
            id,
            focus_requested,
            action: None,
            closed: false,
        };
        crate::surface::popup_surface(ui, frame, |ui| {
            if let Some(render) = options.popup_render {
                let ctx = ui.ctx().clone();
                scoped_parent(&ctx, ui.layer_id(), || render(ui, &mut content));
            } else {
                content.default_menu(ui);
            }
        });
        if !ui.is_sizing_pass() {
            // Keep the last frame for the closing animation. The retained drawing has no hit targets.
            tabs_motion::present(ui, id, first_shape, popup_edge, opacity, metrics.motion);
            action = content.action;
            closed_by_renderer = content.closed;
            if content.closed {
                ui.close();
            }
        }
    });
    if was_visible
        && open
        && close_on_outside
        && options.popup_render.is_some()
        && !button.contains_pointer()
        && popup
            .as_ref()
            .is_some_and(|popup| !pointer_within_popup(ui, &popup.response))
        && ui.input(|input| input.pointer.any_click())
    {
        visible = false;
    }
    if was_visible && !visible {
        requested = Some(false);
        ui.ctx().request_repaint();
    }
    let expanded = options
        .open
        .map_or(visible, |open| button.enabled() && open);
    state.open = expanded;
    state.panel = popup
        .as_ref()
        .filter(|_| expanded)
        .map(|popup| popup.response.rect);
    if !expanded && popup.is_none() {
        tabs_motion::draw_exit(ui.ctx(), id, button.layer_id, opacity, metrics.motion);
    }
    if opacity != f32::from(expanded) {
        ui.ctx().request_repaint();
    }
    if !expanded && requested != Some(true) {
        state.keyboard_open = false;
        state.focus_first = false;
        state.context_point = None;
    }
    if was_visible && !visible && (escape || (closed_by_renderer && action.is_none())) {
        button.request_focus();
        // Restoring the trigger's focus is part of dismissal, not another focus entry.
        state.focused = is_trigger(PopupTrigger::Focus);
    }
    ui.data_mut(|data| data.insert_temp(id, state));
    if let Some(next) = requested.filter(|next| *next != open)
        && let Some(on_open_change) = options.on_open_change
    {
        on_open_change(next);
    }
    ui.ctx().accesskit_node_builder(button.id, |node| {
        node.set_expanded(expanded);
        node.set_has_popup(if options.popup_render.is_some() {
            egui::accesskit::HasPopup::Dialog
        } else {
            egui::accesskit::HasPopup::Listbox
        });
    });
    if button.has_focus() {
        lock_navigation_arrows(ui, &button, true);
    }
    action
}

/// Paint an overflow option with its separate close target when editable.
/// Example: clicking the close icon removes the option without activating it.
fn tab_overflow_row(
    ui: &mut Ui,
    id: Id,
    item: TabItem<'_>,
    width: f32,
    editable: bool,
) -> (Response, bool) {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let font = metrics.font(Size::Middle);
    let enabled = ui.is_enabled() && !item.disabled;
    let (_, row) = ui.allocate_space(vec2(width, font.size * (22.0 / 14.0) + 8.0));
    let mut label = row;
    let close_rect = (enabled && editable && item.closable && width >= 52.0).then(|| {
        let rect =
            Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), vec2(20.0, 22.0));
        label.max.x = rect.left();
        rect
    });
    let response = ui.interact(
        label,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| WidgetInfo::labeled(Role::ListBoxOption, enabled, item.label));
    if enabled && (ui.rect_contains_pointer(row) || response.has_focus()) {
        ui.painter().rect_filled(row, 0, theme.disabled_fill);
    }
    ui.painter()
        .with_clip_rect(label.shrink2(vec2(12.0, 0.0)))
        .text(
            label.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            item.label,
            font,
            if enabled { theme.text } else { theme.muted },
        );
    let response = response.on_hover_cursor(if enabled {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::NotAllowed
    });
    let removed = close_rect.is_some_and(|rect| {
        let close = ui
            .interact(rect, id.with("close"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        close.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, format!("Close {}", item.label))
        });
        if let Some(icon) = item
            .close_icon
            .or_else(|| OfficialIcon::find("close", IconStyle::Outlined))
        {
            icon.paint(
                ui,
                Rect::from_center_size(rect.center(), vec2(12.0, 12.0)),
                IconColors {
                    primary: if close.hovered() {
                        theme.primary.hover
                    } else {
                        theme.secondary_text()
                    },
                    secondary: Color32::TRANSPARENT,
                },
            );
        }
        if close.has_focus() && metrics.focus_outline {
            paint_focus(ui, rect);
        }
        close.clicked()
    });
    (response, removed)
}

/// Paint an Ant navigation label and optional active underline. Example: the active tab is blue.
fn nav_label(
    ui: &mut Ui,
    label: &str,
    role: Role,
    active: bool,
    padding: f32,
    clickable: bool,
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let enabled = clickable && ui.is_enabled();
    let font = metrics.font(Size::Middle);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, theme.text);
    let galley_size = galley.size();
    let line_height = metrics.font(Size::Middle).size * (22.0 / 14.0);
    let height = match role {
        Role::MenuItem => (metrics.height(Size::Large) * 1.15).round(),
        Role::Label => line_height,
        Role::Link if padding <= 4.0 => line_height,
        Role::Link => line_height + 8.0,
        _ => metrics.height(Size::Middle),
    };
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(vec2(galley_size.x + 2.0 * padding, height), sense);
    let painter = ui.painter();
    let breadcrumb_link = role == Role::Link && padding <= 4.0;
    if enabled && breadcrumb_link && response.hovered() {
        painter.rect_filled(rect, metrics.radius(Size::Small), theme.hover_fill);
    }
    let foreground = if !ui.is_enabled() {
        theme.muted
    } else if breadcrumb_link || (role == Role::Label && !active) {
        if response.hovered() && breadcrumb_link {
            theme.text
        } else {
            theme.secondary_text()
        }
    } else if clickable && response.is_pointer_button_down_on() {
        theme.primary.active
    } else if clickable && active {
        theme.primary.normal
    } else if clickable && response.hovered() {
        theme.primary.normal
    } else {
        theme.text
    };
    painter.galley_with_override_text_color(rect.center() - galley_size * 0.5, galley, foreground);
    let underline = ui.is_enabled() && role == Role::MenuItem && (active || response.hovered());
    if underline {
        let x = rect.shrink2(vec2(padding, 0.0)).x_range();
        painter.hline(
            x,
            rect.bottom() - 1.0,
            Stroke::new(2.0, theme.primary.normal),
        );
    }
    if enabled && metrics.focus_outline && response.has_focus() {
        paint_focus(ui, rect.shrink(2.0));
    }
    response.widget_info(|| WidgetInfo::selected(role, ui.is_enabled(), active, label));
    if role == Role::Link {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.clear_toggled());
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Render a selected tab when available. Example: `tabs_optional(ui, &[], &mut active, draw) → None`.
pub fn tabs_optional<R>(
    ui: &mut Ui,
    labels: &[&str],
    current: &mut usize,
    panel: impl FnOnce(&mut Ui, usize) -> R,
) -> Option<R> {
    if labels.is_empty() {
        return None;
    }
    Some(tabs(ui, labels, current, panel))
}

/// Move through a sequence of panels. Example: `carousel(ui, 3, &mut page, draw_slide)`.
pub fn carousel(
    ui: &mut Ui,
    count: usize,
    page: &mut usize,
    mut slide: impl FnMut(&mut Ui, usize),
) {
    if count == 0 {
        return;
    }
    *page %= count;
    let slide_response = ui.scope(|ui| {
        ui.set_min_width(ui.available_width().min(380.0));
        slide(ui, *page);
    });
    let rect = slide_response.response.rect;
    let id = slide_response.response.id;
    if count < 2 || rect.height() < 26.0 {
        return;
    }
    if let Some(target) = carousel_controls(
        ui,
        id,
        rect,
        CarouselWindow::new(count, 1, 1, true),
        *page,
        CarouselOptions {
            arrows: true,
            ..CarouselOptions::default()
        },
        None,
    ) {
        *page = target;
    }
}

/// Where to place the slide indicators.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CarouselDotPlacement {
    /// Center the indicators at the top.
    Top,
    /// Center the indicators at the bottom.
    #[default]
    Bottom,
    /// Center vertical indicators at the leading edge.
    Start,
    /// Center vertical indicators at the trailing edge.
    End,
}

impl CarouselDotPlacement {
    /// Select the natural direction. Example: Start scrolls vertically.
    fn vertical(self) -> bool {
        matches!(self, Self::Start | Self::End)
    }
}

/// Visual transition between slides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CarouselEffect {
    /// Slide content along the configured axis.
    #[default]
    Scroll,
    /// Crossfade adjacent slides in place.
    Fade,
}

/// Timing curve for carousel transitions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CarouselEasing {
    /// Change at a constant rate.
    Linear,
    /// Use the standard CSS ease curve.
    #[default]
    Ease,
    /// Accelerate toward the end.
    EaseIn,
    /// Slow down toward the end.
    EaseOut,
    /// Accelerate and then slow down.
    EaseInOut,
}

impl CarouselEasing {
    /// Evaluate the CSS cubic Bézier at the current time. Example: EaseOut advances more than halfway at 50%.
    fn sample(self, time: f32) -> f32 {
        let (x1, y1, x2, y2) = match self {
            Self::Linear => return time,
            Self::Ease => (0.25, 0.1, 0.25, 1.0),
            Self::EaseIn => (0.42, 0.0, 1.0, 1.0),
            Self::EaseOut => (0.0, 0.0, 0.58, 1.0),
            Self::EaseInOut => (0.42, 0.0, 0.58, 1.0),
        };
        if time == 0.0 || time == 1.0 {
            return time;
        }
        let curve = |u: f32, first: f32, second: f32| {
            let rest = 1.0 - u;
            3.0 * rest * rest * u * first + 3.0 * rest * u * u * second + u * u * u
        };
        // The x coordinate represents time. Invert it before sampling y so the
        // native transition follows the same curve as the CSS implementation.
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..14 {
            let mid = (low + high) * 0.5;
            if curve(mid, x1, x2) < time {
                low = mid;
            } else {
                high = mid;
            }
        }
        curve((low + high) * 0.5, y1, y2)
    }
}

/// Programmatic navigation for one carousel frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarouselCommand {
    /// Select the next slide, respecting `infinite`.
    Next,
    /// Select the previous slide, respecting `infinite`.
    Previous,
    /// Jump to a zero-based index with optional animation.
    GoTo {
        /// Requested slide index.
        index: usize,
        /// When false, immediately display the destination.
        animate: bool,
    },
}

/// Transition events reported by a carousel frame.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CarouselChanges {
    /// Newly accepted `(previous, next)` transition, if any.
    pub before_change: Option<(usize, usize)>,
    /// Slides whose transition finished this frame, in completion order.
    /// An interrupted transition completes before its replacement.
    pub after_change: Vec<usize>,
}

/// Timing and progress indicator for automatic play.
#[derive(Clone, Copy, Debug)]
pub struct CarouselAutoplay {
    /// Time between automatic transitions.
    pub interval: std::time::Duration,
    /// Animate the active dot as autoplay progresses.
    pub dot_duration: bool,
}

impl Default for CarouselAutoplay {
    /// Use the official three-second interval. Example: enable it with `Some(CarouselAutoplay::default())`.
    fn default() -> Self {
        Self {
            interval: std::time::Duration::from_secs(3),
            dot_duration: false,
        }
    }
}

/// Layout and interaction settings for a fixed carousel region.
#[derive(Clone, Copy, Debug)]
pub struct CarouselOptions {
    /// Preferred width clamped to the available space.
    pub width: f32,
    /// Height in points. Also used before an adaptive slide has laid out.
    pub height: f32,
    /// Resize the viewport to the active slide's allocated content height.
    pub adaptive_height: bool,
    /// Show the previous and next controls.
    pub arrows: bool,
    /// Override the previous control's artwork and accessible label.
    pub prev_arrow: Option<CarouselArrow>,
    /// Override the next control's artwork and accessible label.
    pub next_arrow: Option<CarouselArrow>,
    /// Number of slides kept fully visible in the viewport.
    pub slides_to_show: usize,
    /// Number of slides covered by an arrow, keyboard, drag or automatic transition.
    pub slides_to_scroll: usize,
    /// Override visible slides and step at narrower viewport widths.
    pub responsive: &'static [CarouselBreakpoint],
    /// Show clickable slide indicators.
    pub dots: bool,
    /// Placement of the indicators.
    pub dot_placement: CarouselDotPlacement,
    /// Override the automatic direction chosen by dot placement.
    pub vertical: Option<bool>,
    /// Animate by scrolling or fading.
    pub effect: CarouselEffect,
    /// Allow pointer dragging to change slides.
    pub draggable: bool,
    /// Wrap when advancing beyond either end.
    pub infinite: bool,
    /// Duration of a user- or timer-initiated transition.
    pub speed: std::time::Duration,
    /// Timing curve for scroll and fade transitions.
    pub easing: CarouselEasing,
    /// Ignore additional navigation commands and interactions while an animation plays.
    pub wait_for_animate: bool,
    /// Optional automatic playback, paused on hover or keyboard focus.
    pub autoplay: Option<CarouselAutoplay>,
}

impl Default for CarouselOptions {
    /// Use the basic Ant Design behavior. Example: show dots at the bottom and allow wrapping.
    fn default() -> Self {
        Self {
            width: f32::INFINITY,
            height: 160.0,
            adaptive_height: false,
            arrows: false,
            prev_arrow: None,
            next_arrow: None,
            slides_to_show: 1,
            slides_to_scroll: 1,
            responsive: &[],
            dots: true,
            dot_placement: CarouselDotPlacement::Bottom,
            vertical: None,
            effect: CarouselEffect::Scroll,
            draggable: false,
            infinite: true,
            speed: std::time::Duration::from_millis(500),
            easing: CarouselEasing::Ease,
            wait_for_animate: false,
            autoplay: None,
        }
    }
}

/// Carousel layout at or below a viewport width.
#[derive(Clone, Copy, Debug)]
pub struct CarouselBreakpoint {
    /// Maximum egui viewport width in points.
    pub max_width: f32,
    /// Number of visible slides at this width.
    pub slides_to_show: usize,
    /// Advancement step at this width.
    pub slides_to_scroll: usize,
}

/// User-drawn arrow artwork on the Carousel's interactive target.
#[derive(Clone, Copy, Debug)]
pub struct CarouselArrow {
    /// Accessible action label.
    pub label: &'static str,
    /// Optional square target size. An omitted size uses the Carousel theme.
    pub size: Option<f32>,
    /// Draw within the action response rect. Example: center a custom glyph at `response.rect.center()`.
    pub paint: fn(&Ui, &Response, CarouselArrowState),
}

/// Current track position provided to custom arrow artwork.
#[derive(Clone, Copy, Debug)]
pub struct CarouselArrowState {
    /// First visible slide, zero-based.
    pub current_slide: usize,
    /// Total slide count.
    pub slide_count: usize,
    /// Direction along the viewport axis.
    pub direction: egui::Vec2,
}

/// Slide and dot positions for the effective responsive layout.
#[derive(Clone, Copy, PartialEq, Eq)]
struct CarouselWindow {
    /// Total number of slides.
    count: usize,
    /// Visible slide count.
    show: usize,
    /// Advancement step.
    scroll: usize,
    /// Whether movement can cross either end of the track.
    infinite: bool,
}

impl CarouselWindow {
    /// Normalize layout against its slide count. Example: five visible slots with three slides uses three slots.
    fn new(count: usize, show: usize, scroll: usize, infinite: bool) -> Self {
        let max = count.max(1).min(isize::MAX as usize / 2);
        let show = show.clamp(1, max);
        Self {
            count: count.min(max),
            show,
            scroll: scroll.clamp(1, max),
            infinite: infinite && count > show,
        }
    }

    /// Resolve the smallest matching viewport breakpoint. Example: a 400-point viewport matches 430 before 800.
    fn responsive(count: usize, options: CarouselOptions, width: f32) -> Self {
        if options.effect == CarouselEffect::Fade {
            return Self::new(count, 1, 1, options.infinite);
        }
        let (show, scroll) = options
            .responsive
            .iter()
            .filter(|item| item.max_width.is_finite() && width <= item.max_width)
            .min_by(|first, second| first.max_width.total_cmp(&second.max_width))
            .map_or((options.slides_to_show, options.slides_to_scroll), |item| {
                (item.slides_to_show, item.slides_to_scroll)
            });
        Self::new(count, show, scroll, options.infinite)
    }

    /// Last valid leading index. Example: three slides visible out of six finish at index three.
    fn last(self) -> usize {
        self.count
            .saturating_sub(if self.infinite { 1 } else { self.show })
    }

    /// Count the indicator steps. Example: six slides, three visible and a step of two shows three dots.
    fn dots(self) -> usize {
        if self.count <= self.show {
            0
        } else if self.infinite {
            self.count.div_ceil(self.scroll)
        } else {
            self.last().div_ceil(self.scroll) + 1
        }
    }

    /// Decide whether the current leading slide activates a dot. Example: a partial last stop can sit between dots.
    fn dot_selected(self, page: usize, index: usize) -> bool {
        if self.infinite {
            page / self.scroll == index
        } else {
            page == (index * self.scroll).min(self.count - 1)
        }
    }

    /// Resolve an explicit target index. Example: both the third dot and a jump beyond a finite end show its last page.
    fn go_to(self, requested: usize) -> (usize, usize) {
        if self.infinite {
            let page = requested % self.count;
            (page, page)
        } else {
            (requested.min(self.last()), requested.min(self.count - 1))
        }
    }

    /// Advance from the current track and remember the unclamped finite step.
    /// Example: 0 → 2 → 3 with step two reverses to 2.
    fn step(self, page: usize, previous_target: usize, forward: bool) -> (usize, usize) {
        if !self.infinite {
            if forward && page >= self.last() || !forward && page == 0 {
                return (page, previous_target);
            }
            let target = if forward {
                previous_target.saturating_add(self.scroll)
            } else {
                previous_target.saturating_sub(self.scroll)
            };
            return self.go_to(target);
        }
        let remainder = self.count % self.scroll;
        let offset = if remainder == 0 {
            (self.count - page) % self.scroll
        } else {
            0
        };
        let distance = if offset == 0 {
            self.scroll as isize
        } else if forward {
            offset as isize
        } else {
            self.show as isize - offset as isize
        };
        let raw = page as isize + if forward { distance } else { -distance };
        let target = if remainder > 0 && raw < 0 {
            self.count - remainder
        } else if remainder > 0 && raw >= self.count as isize {
            0
        } else {
            raw.rem_euclid(self.count as isize) as usize
        };
        (target, target)
    }
}

/// Transient interaction state for a fixed carousel.
#[derive(Clone, Copy, Default)]
struct CarouselState {
    /// Responsive layout resolved during the previous frame.
    window: Option<CarouselWindow>,
    /// Logical destination retained when the finite viewport clamps the visible lead.
    requested: usize,
    /// Last measured active slide height.
    measured_height: Option<f32>,
    /// Most recently displayed target.
    target: Option<usize>,
    /// Index drawn while the target transition runs.
    previous: Option<usize>,
    /// Transition direction along the configured axis.
    direction: f32,
    /// Signed travel along the track in slide-width units.
    distance: f32,
    /// Input clock at the transition start.
    started_at: f64,
    /// Duration captured when the transition started, in seconds.
    duration: f64,
    /// Input time of the most recent call.
    last_time: Option<f64>,
    /// Elapsed playback time, excluding paused frames.
    elapsed: f64,
    /// Collected drag distance along the active axis.
    drag: f32,
    /// Whether the previous call was paused.
    paused: bool,
}

/// Draw and control a fixed-size carousel. Example: set `dot_placement` to End for vertical scrolling.
/// The drawing callback can run for both the outgoing and incoming slides during a transition.
pub fn carousel_with(
    ui: &mut Ui,
    id: Id,
    count: usize,
    page: &mut usize,
    options: CarouselOptions,
    slide: impl FnMut(&mut Ui, usize),
) -> Response {
    carousel_with_command(ui, id, count, page, options, None, slide).0
}

/// Drive a carousel and read the transition events for this frame.
/// Example: `Some(CarouselCommand::GoTo { index: 2, animate: false })` displays the third slide.
pub fn carousel_with_command(
    ui: &mut Ui,
    id: Id,
    count: usize,
    page: &mut usize,
    options: CarouselOptions,
    command: Option<CarouselCommand>,
    mut slide: impl FnMut(&mut Ui, usize),
) -> (Response, CarouselChanges) {
    let width = options
        .width
        .min(ui.available_width())
        .min(ui.ctx().content_rect().width())
        .max(1.0);
    let mut height = if options.height.is_finite() {
        options.height.max(1.0)
    } else {
        160.0
    };
    let state_id = id.with("carousel-state");
    let mut state = ui
        .data(|data| data.get_temp::<CarouselState>(state_id))
        .unwrap_or_default();
    let window = CarouselWindow::responsive(count, options, ui.ctx().content_rect().width());
    let vertical = options
        .vertical
        .unwrap_or_else(|| options.dot_placement.vertical());
    if options.adaptive_height && count != 0 {
        if let Some(measured) = state.measured_height {
            height = measured * if vertical { window.show as f32 } else { 1.0 };
        }
    } else {
        state.measured_height = None;
    }
    let (_, rect) = ui.allocate_space(vec2(width, height));
    let mut area = ui.interact(
        rect,
        id,
        if options.draggable {
            Sense::click_and_drag()
        } else {
            Sense::click()
        },
    );
    area.widget_info(|| WidgetInfo::labeled(Role::Group, ui.is_enabled(), "Carousel"));
    let mut changes = CarouselChanges::default();
    if count == 0 {
        ui.data_mut(|data| data.remove::<CarouselState>(state_id));
        return (area, changes);
    }
    let axis = usize::from(vertical);
    let extent = rect.size()[axis];
    let slide_extent = carousel_slide_extent(rect, axis, window.show);
    let start_page = *page;
    *page = (*page).min(window.last());
    let time = ui.input(|input| input.time);
    let speed = if ThemeMetrics::current(ui).motion {
        options.speed.as_secs_f64()
    } else {
        0.0
    };
    // A command may be sent during the first render. Establish the initial
    // slide first so that this command also reports a transition.
    if state.window != Some(window) {
        state.finish(&mut changes);
        state.window = Some(window);
        state.target = Some(*page);
        state.requested = *page;
    } else if state.target != Some(*page) {
        state.requested = *page;
    }
    state.complete(time, &mut changes);
    let command_allowed = !options.wait_for_animate || state.previous.is_none();
    let enabled = ui.is_enabled();
    let focused = area.has_focus() || carousel_controls_have_focus(ui, id, window.dots(), options);
    let dragging = enabled && command_allowed && options.draggable && area.dragged();
    let paused = !enabled || ui.rect_contains_pointer(rect) || focused || dragging;
    let mut navigation = None;
    if enabled && focused && window.last() > 0 && command_allowed {
        navigation = carousel_key_command(ui, window.last(), vertical);
        if navigation.is_some() {
            ui.memory_mut(|memory| memory.move_focus(Default::default()));
        }
        lock_navigation_arrows(ui, &area, vertical);
    }
    if dragging && let Some(delta) = area.total_drag_delta() {
        state.drag = delta[axis].clamp(-slide_extent, slide_extent);
    }
    if enabled && command_allowed && area.drag_stopped() {
        if state.drag.abs() >= (slide_extent / 5.0).clamp(16.0, 48.0) {
            navigation = Some(if state.drag.is_sign_negative() {
                CarouselCommand::Next
            } else {
                CarouselCommand::Previous
            });
        }
        state.drag = 0.0;
    } else if !dragging {
        state.drag = 0.0;
    }
    if enabled && window.last() > 0 && command_allowed {
        navigation = carousel_control_click(ui, id, window, options).or(navigation);
    }
    let mut animate = true;
    let mut movement = None;
    if command_allowed && let Some(command) = command.or(navigation) {
        let (target, requested) = match command {
            CarouselCommand::Next | CarouselCommand::Previous => {
                let forward = command == CarouselCommand::Next;
                movement = Some(forward);
                window.step(*page, state.requested, forward)
            }
            CarouselCommand::GoTo {
                index,
                animate: motion,
            } => {
                animate = motion;
                window.go_to(index)
            }
        };
        *page = target;
        state.requested = requested;
    }
    if let Some(autoplay) = options.autoplay.filter(|_| window.last() > 0) {
        let interval = autoplay.interval.as_secs_f64().max(0.001);
        if !paused
            && !state.paused
            && let Some(last) = state.last_time
        {
            state.elapsed += (time - last).max(0.0);
        }
        if state.elapsed >= interval
            && state.target == Some(*page)
            && !paused
            && command_allowed
            && command.is_none()
        {
            (*page, state.requested) = window.step(*page, state.requested, true);
            movement = Some(true);
            state.elapsed = 0.0;
        }
        if !paused && (window.infinite || *page != window.last()) {
            ui.ctx()
                .request_repaint_after_secs(if autoplay.dot_duration {
                    1.0 / 60.0
                } else {
                    (interval - state.elapsed).max(0.001) as f32
                });
        }
    } else {
        state.elapsed = 0.0;
    }
    state.last_time = Some(time);
    state.paused = paused;
    let duration = if animate { speed } else { 0.0 };
    state.transition(*page, window, movement, time, duration, &mut changes);
    state.complete(time, &mut changes);
    let linear_blend = if state.duration > 0.0 {
        ((time - state.started_at) / state.duration).clamp(0.0, 1.0) as f32
    } else {
        1.0
    };
    let blend = options.easing.sample(linear_blend);
    let drag = if dragging && options.effect == CarouselEffect::Scroll {
        let neighbor = window
            .step(*page, state.requested, state.drag.is_sign_negative())
            .0;
        if neighbor == *page {
            state.drag * 0.25
        } else {
            state.drag
        }
    } else {
        0.0
    };
    let mut incoming = drag;
    let mut opacity = 1.0;
    let measured = if window.show > 1 {
        let transitioning = state.previous.is_some() && linear_blend < 1.0 && !dragging;
        let offset = if transitioning {
            -state.distance * (1.0 - blend)
        } else {
            -drag / slide_extent
        };
        if transitioning {
            ui.ctx().request_repaint();
        }
        draw_carousel_window(
            ui,
            id,
            rect,
            axis,
            window,
            *page,
            offset,
            !transitioning && !dragging,
            options.adaptive_height,
            &mut slide,
        )
    } else {
        if let Some(previous) = state
            .previous
            .filter(|index| *index < count && linear_blend < 1.0 && !dragging)
        {
            let outgoing = -state.direction * extent * blend;
            match options.effect {
                CarouselEffect::Scroll => {
                    draw_carousel_slide(
                        ui,
                        id,
                        rect,
                        previous,
                        axis,
                        slide_extent,
                        outgoing,
                        1.0,
                        false,
                        false,
                        &mut slide,
                    );
                    incoming = state.direction * extent * (1.0 - blend);
                }
                CarouselEffect::Fade => {
                    // Slick animates both layers, so the parent surface remains visible between them.
                    draw_carousel_slide(
                        ui,
                        id,
                        rect,
                        previous,
                        axis,
                        slide_extent,
                        0.0,
                        1.0 - blend,
                        false,
                        false,
                        &mut slide,
                    );
                    opacity = blend;
                }
            }
            ui.ctx().request_repaint();
        } else if drag != 0.0 {
            let forward = drag.is_sign_negative();
            let neighbor = window.step(*page, state.requested, forward).0;
            if neighbor != *page {
                let side = if forward { 1.0 } else { -1.0 };
                draw_carousel_slide(
                    ui,
                    id,
                    rect,
                    neighbor,
                    axis,
                    slide_extent,
                    drag + side * extent,
                    1.0,
                    false,
                    false,
                    &mut slide,
                );
            }
        }
        draw_carousel_slide(
            ui,
            id,
            rect,
            *page,
            axis,
            slide_extent,
            incoming,
            opacity,
            !dragging,
            options.adaptive_height,
            &mut slide,
        )
    };
    if options.adaptive_height {
        let measured = if measured.is_finite() && measured > 0.0 {
            measured.max(1.0)
        } else {
            state.measured_height.unwrap_or(slide_extent)
        };
        let adaptive_height = measured * if vertical { window.show as f32 } else { 1.0 };
        if (adaptive_height - height).abs() > 0.01 {
            ui.ctx().request_repaint();
        }
        state.measured_height = Some(measured);
    }
    if window.last() > 0 {
        let progress = options
            .autoplay
            .filter(|autoplay| autoplay.dot_duration)
            .map(|autoplay| {
                let elapsed = state.elapsed / autoplay.interval.as_secs_f64().max(0.001);
                CarouselEasing::EaseOut.sample(elapsed.clamp(0.0, 1.0) as f32)
            });
        carousel_controls(ui, id, rect, window, *page, options, progress);
    }
    ui.data_mut(|data| data.insert_temp(state_id, state));
    if *page != start_page || changes.before_change.is_some() {
        area.mark_changed();
    }
    (area, changes)
}

impl CarouselState {
    /// Publish a settled destination once. Example: after a transition ends, later frames stay quiet.
    fn complete(&mut self, time: f64, changes: &mut CarouselChanges) {
        if self.previous.is_some() && time >= self.started_at + self.duration {
            self.finish(changes);
        }
    }

    /// Publish the previous destination before replacing it. Example: interrupting 0 → 1 emits 1.
    fn finish(&mut self, changes: &mut CarouselChanges) {
        if self.previous.take().is_some()
            && let Some(target) = self.target
        {
            changes.after_change.push(target);
        }
    }

    /// Begin a transition only when the controlled page changes. Example: 2 → 0 wraps forward.
    fn transition(
        &mut self,
        target: usize,
        window: CarouselWindow,
        movement: Option<bool>,
        time: f64,
        duration: f64,
        changes: &mut CarouselChanges,
    ) {
        if self.target == Some(target) {
            return;
        }
        self.finish(changes);
        self.previous = self.target.filter(|index| *index < window.count);
        if let Some(previous) = self.previous {
            changes.before_change = Some((previous, target));
        }
        let from = self.previous.unwrap_or(target);
        let mut distance = target as isize - from as isize;
        if window.infinite && window.count > 2 {
            let forward = movement.unwrap_or_else(|| {
                if from == window.count - 1 && target == 0 {
                    true
                } else if from == 0 && target == window.count - 1 {
                    false
                } else {
                    target > from
                }
            });
            if forward && distance < 0 {
                distance += window.count as isize;
            } else if !forward && distance > 0 {
                distance -= window.count as isize;
            }
        }
        self.distance = distance as f32;
        self.direction = if distance < 0 { -1.0 } else { 1.0 };
        self.target = Some(target);
        self.started_at = time;
        self.duration = duration;
        self.elapsed = 0.0;
    }
}

/// Draw the portion of the scrolling track that overlaps the viewport.
/// Example: advancing one of three visible slides reuses the two unchanged slide IDs.
#[allow(clippy::too_many_arguments)]
fn draw_carousel_window(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    axis: usize,
    window: CarouselWindow,
    page: usize,
    offset: f32,
    interactive: bool,
    measure_height: bool,
    slide: &mut impl FnMut(&mut Ui, usize),
) -> f32 {
    let extent = carousel_slide_extent(rect, axis, window.show);
    let first = offset.floor() as isize;
    let end = (offset + window.show as f32).ceil() as isize;
    let mut height = 0.0_f32;
    for slot in first..end {
        let index = page as isize + slot;
        if !window.infinite && !(0..window.count as isize).contains(&index) {
            continue;
        }
        let index = index.rem_euclid(window.count as isize) as usize;
        let measured = draw_carousel_slide(
            ui,
            id,
            rect,
            index,
            axis,
            extent,
            (slot as f32 - offset) * extent,
            1.0,
            interactive,
            measure_height,
            slide,
        );
        if index == page {
            height = measured;
        }
    }
    height
}

/// Resolve slide width like the horizontal Slick track. Example: 584 points split three ways gives 195 per slide.
fn carousel_slide_extent(rect: Rect, axis: usize, show: usize) -> f32 {
    let extent = rect.size()[axis] / show as f32;
    if axis == 0 && show > 1 {
        extent.ceil()
    } else {
        extent
    }
}

/// Paint a clipped slide at an axis offset. Example: an outgoing slide cannot receive another click.
#[allow(clippy::too_many_arguments)]
fn draw_carousel_slide(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    index: usize,
    axis: usize,
    extent: f32,
    offset: f32,
    opacity: f32,
    interactive: bool,
    measure_height: bool,
    slide: &mut impl FnMut(&mut Ui, usize),
) -> f32 {
    let mut delta = egui::Vec2::ZERO;
    delta[axis] = offset;
    let mut translated = rect.translate(delta);
    translated.max[axis] = translated.min[axis] + extent;
    let builder = UiBuilder::new()
        .scope_id(id.with(("slide-body", index)))
        .max_rect(translated)
        .layout(egui::Layout::top_down(Align::Min));
    let mut child = ui.new_child(if interactive {
        builder
    } else {
        builder.disabled()
    });
    child.set_clip_rect(ui.clip_rect().intersect(rect).intersect(translated));
    if measure_height {
        child.set_min_width(translated.width());
    } else {
        child.set_min_size(translated.size());
    }
    // The outgoing slide keeps its original colors during the transition.
    // Disable its input without applying egui's disabled opacity.
    child.set_opacity(ui.opacity() * opacity);
    slide(&mut child, index);
    child.min_size().y
}

/// Locate focus on overlay controls. Example: focusing a numbered dot pauses autoplay.
fn carousel_controls_have_focus(ui: &Ui, id: Id, count: usize, options: CarouselOptions) -> bool {
    ui.memory(|memory| {
        memory.focused().is_some_and(|focused| {
            (options.arrows && (focused == id.with("previous") || focused == id.with("next")))
                || (options.dots && (0..count).any(|index| focused == id.with(("dot", index))))
        })
    })
}

/// Read controls before painting either slide. Example: clicking Slide 3 immediately starts the animation.
fn carousel_control_click(
    ui: &Ui,
    id: Id,
    window: CarouselWindow,
    options: CarouselOptions,
) -> Option<CarouselCommand> {
    // egui resolves interaction against the previous pass. Reading the
    // response early keeps newly selected dots and slides in the same frame.
    let clicked = |id| {
        ui.ctx()
            .read_response(id)
            .is_some_and(|response| response.clicked())
    };
    if options.arrows {
        if clicked(id.with("previous")) {
            return Some(CarouselCommand::Previous);
        }
        if clicked(id.with("next")) {
            return Some(CarouselCommand::Next);
        }
    }
    if options.dots {
        return (0..window.dots())
            .find(|index| clicked(id.with(("dot", index))))
            .map(|index| CarouselCommand::GoTo {
                index: index * window.scroll,
                animate: true,
            });
    }
    None
}

/// Convert a focused directional key to navigation. Example: Right advances a horizontal carousel.
fn carousel_key_command(ui: &Ui, last: usize, vertical: bool) -> Option<CarouselCommand> {
    ui.input(|input| {
        if input.key_pressed(Key::Home) {
            Some(CarouselCommand::GoTo {
                index: 0,
                animate: true,
            })
        } else if input.key_pressed(Key::End) {
            Some(CarouselCommand::GoTo {
                index: last,
                animate: true,
            })
        } else if input.key_pressed(if vertical {
            Key::ArrowUp
        } else {
            Key::ArrowLeft
        }) {
            Some(CarouselCommand::Previous)
        } else if input.key_pressed(if vertical {
            Key::ArrowDown
        } else {
            Key::ArrowRight
        }) {
            Some(CarouselCommand::Next)
        } else {
            None
        }
    })
}

/// Draw both arrow and indicator controls. Example: a finite last page hides the next arrow.
fn carousel_controls(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    window: CarouselWindow,
    page: usize,
    options: CarouselOptions,
    progress: Option<f32>,
) -> Option<usize> {
    let theme = Theme::current(ui);
    let tokens = crate::ComponentTokens::current(ui)
        .carousel
        .unwrap_or_default();
    let resolve = |value: Option<f32>, default| {
        value
            .filter(|value| value.is_finite() && *value >= 0.0)
            .unwrap_or(default)
    };
    let arrow_size = resolve(tokens.arrow_size, 16.0).max(1.0);
    let arrow_offset = resolve(tokens.arrow_offset, 8.0);
    let mut choice = None;
    let center = rect.center();
    let vertical = options
        .vertical
        .unwrap_or_else(|| options.dot_placement.vertical());
    if options.arrows {
        for forward in [false, true] {
            let target = window.step(page, page, forward).0;
            if target == page {
                continue;
            }
            let direction = match (vertical, forward) {
                (true, false) => vec2(0.0, -1.0),
                (true, true) => vec2(0.0, 1.0),
                (false, false) => vec2(-1.0, 0.0),
                (false, true) => vec2(1.0, 0.0),
            };
            let custom = if forward {
                options.next_arrow
            } else {
                options.prev_arrow
            };
            let size = resolve(custom.and_then(|arrow| arrow.size), arrow_size).max(1.0);
            let position = center
                + direction
                    * (if vertical {
                        rect.height()
                    } else {
                        rect.width()
                    } * 0.5
                        - size * 0.5
                        - arrow_offset)
                        .max(0.0);
            let (key, label) = if forward {
                ("next", "Next slide")
            } else {
                ("previous", "Previous slide")
            };
            let label = custom.map_or(label, |arrow| arrow.label);
            let hit = Rect::from_center_size(position, egui::Vec2::splat(size));
            let response = ui
                .interact(hit, id.with(key), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
            if let Some(custom) = custom {
                (custom.paint)(
                    ui,
                    &response,
                    CarouselArrowState {
                        current_slide: page,
                        slide_count: window.count,
                        direction,
                    },
                );
            } else {
                let across = vec2(-direction.y, direction.x);
                // Rotate the two borders of the official square around the button center.
                let spread = (arrow_size * 0.5 - std::f32::consts::FRAC_1_SQRT_2).max(0.0);
                let tip = position + direction * (spread - std::f32::consts::FRAC_1_SQRT_2);
                let tail = position - direction * std::f32::consts::FRAC_1_SQRT_2;
                let opacity = if response.hovered() || response.has_focus() {
                    1.0
                } else {
                    0.4
                };
                ui.painter().add(egui::Shape::line(
                    vec![tail + across * spread, tip, tail - across * spread],
                    Stroke::new(2.0, Color32::WHITE.gamma_multiply(opacity)),
                ));
            }
            if response.clicked() {
                choice = Some(target);
            }
        }
    }
    let count = window.dots();
    if !options.dots || count == 0 {
        return choice;
    }
    let side = options.dot_placement.vertical();
    let dot_width = resolve(tokens.dot_width, 16.0).max(1.0);
    let dot_active_width = resolve(tokens.dot_active_width, 24.0).max(1.0);
    let dot_height = resolve(tokens.dot_height, 3.0).max(1.0);
    let dot_gap = resolve(tokens.dot_gap, 4.0);
    let pitch = dot_width + 2.0 * dot_gap;
    let dot_offset = resolve(tokens.dot_offset, 12.0) + dot_height * 0.5;
    let page_dot = (page / window.scroll).min(count - 1);
    let length = if side { rect.height() } else { rect.width() };
    let window_size = ((length / pitch).floor() as usize).clamp(1, count);
    let first = page_dot
        .saturating_sub(window_size / 2)
        .min(count - window_size);
    let has_selected = (first..first + window_size).any(|index| window.dot_selected(page, index));
    let natural_width = pitch * window_size as f32
        + if has_selected {
            dot_active_width - dot_width
        } else {
            0.0
        };
    let scale = (length / natural_width).min(1.0);
    let width = natural_width * scale;
    let secondary = match options.dot_placement {
        CarouselDotPlacement::Top => rect.top() + dot_offset,
        CarouselDotPlacement::Bottom => rect.bottom() - dot_offset,
        CarouselDotPlacement::Start => rect.left() + dot_offset,
        CarouselDotPlacement::End => rect.right() - dot_offset,
    };
    let mut offset = (if side { center.y } else { center.x }) - width * 0.5 + dot_gap * scale;
    for index in first..first + window_size {
        let selected = window.dot_selected(page, index);
        let dot_length = if selected {
            dot_active_width
        } else {
            dot_width
        } * scale;
        let primary = offset + dot_length * 0.5;
        let center = if side {
            pos2(secondary, primary)
        } else {
            pos2(primary, secondary)
        };
        let marker = Rect::from_center_size(
            center,
            if side {
                vec2(dot_height, dot_length)
            } else {
                vec2(dot_length, dot_height)
            },
        );
        let hit = marker.expand2(if side {
            vec2(4.5, dot_gap * scale)
        } else {
            vec2(dot_gap * scale, 4.5)
        });
        let response = ui
            .interact(hit, id.with(("dot", index)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        lock_navigation_arrows(ui, &response, vertical);
        response.widget_info(|| {
            WidgetInfo::selected(
                Role::Button,
                ui.is_enabled(),
                selected,
                format!("Slide {}", index + 1),
            )
        });
        ui.painter().rect_filled(
            marker,
            2,
            theme
                .surface
                .gamma_multiply(if selected && progress.is_none() {
                    1.0
                } else if response.hovered() {
                    0.75
                } else {
                    0.2
                }),
        );
        if selected && let Some(progress) = progress.filter(|progress| *progress > 0.0) {
            let mut filled = marker;
            if side {
                filled.max.y = marker.top() + marker.height() * progress;
            } else {
                filled.max.x = marker.left() + marker.width() * progress;
            }
            ui.painter().rect_filled(filled, 2, theme.surface);
        }
        if response.has_focus() && ThemeMetrics::current(ui).focus_outline {
            ui.painter().rect_stroke(
                marker.expand(2.0),
                3,
                Stroke::new(1.0, theme.surface),
                StrokeKind::Outside,
            );
        }
        if response.clicked() {
            choice = Some(window.go_to(index * window.scroll).0);
        }
        offset += dot_length + 2.0 * dot_gap * scale;
    }
    choice
}
