use std::collections::{BTreeMap, BTreeSet};

use egui::{Id, Key, Popup, Rect, Response, Role, Ui, pos2, util::IdTypeMap, vec2};

use super::{
    Branch, OptionItem, PickerOption, SelectOptions, SelectPresentation, option_keys,
    paint_tree_focus, picker_option_with_color, picker_popup_frame, picker_scroll_with,
    select_field_presented, tree_focus, tree_key, tree_switcher,
};
use crate::{InputVariant, Size, TextKind, Theme, ThemeMetrics, checkbox_mixed, typography};

/// Render a standalone checkable Tree. Example: checking Root adds the paths to its enabled leaves.
pub fn tree_checkable(
    ui: &mut Ui,
    id: Id,
    branches: &[Branch<'_>],
    checked: &mut BTreeSet<Vec<usize>>,
    config: TreeCheckConfig<'_>,
) -> bool {
    tree_checkable_presented(
        ui,
        id,
        branches,
        checked,
        config,
        TreeCheckPresentation::default(),
    )
}

/// Standalone checkable tree presentation settings.
#[derive(Clone, Copy, Default)]
pub struct TreeCheckPresentation<'a> {
    /// Initially open every branch that has no stored expansion state.
    pub expand_all: bool,
    /// Toggle the checkbox when activating the node title.
    pub check_on_title: bool,
    /// Explicit initial expanded paths, independent of checked descendants.
    pub default_expanded: Option<&'a [&'a [usize]]>,
    /// Initial title selection. When supplied, title activation can change the selection.
    pub default_selected: Option<&'a [&'a [usize]]>,
}

/// Render a checkable Tree with optional title activation. Example: Tree Transfer toggles through either hit target.
pub fn tree_checkable_presented(
    ui: &mut Ui,
    id: Id,
    branches: &[Branch<'_>],
    checked: &mut BTreeSet<Vec<usize>>,
    config: TreeCheckConfig<'_>,
    presentation: TreeCheckPresentation<'_>,
) -> bool {
    let TreeCheckPresentation {
        expand_all,
        check_on_title,
        default_expanded,
        default_selected,
    } = presentation;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let linked = (!config.check_strictly && !checked.is_empty())
            .then(|| LinkedChecks::new(branches, checked, config));
        let nodes = ui.data(|data| {
            let mut nodes = Vec::new();
            project_nodes(
                branches,
                &mut Vec::new(),
                None,
                &mut nodes,
                &RowProjection {
                    id,
                    data,
                    query: "",
                    checked,
                    expand_all,
                    default_expanded,
                },
            );
            nodes
        });
        let row_height = ThemeMetrics::current(ui).height(Size::Small);
        let stride = row_height + 4.0;
        let origin = ui.next_widget_position();
        let start = origin.y;
        let clip = ui.clip_rect();
        let keyboard_id = id.with("keyboard");
        let bounds = Rect::from_min_size(
            origin,
            vec2(ui.available_width(), stride * nodes.len() as f32),
        );
        let keyboard = tree_focus(ui, keyboard_id, bounds, !nodes.is_empty());
        let active_id = keyboard_id.with("active");
        let mut active = ui.data(|data| data.get_temp::<(Vec<usize>, usize)>(active_id));
        let selected_id = id.with("title selection");
        let mut selected = default_selected.map(|paths| {
            ui.data(|data| data.get_temp::<Vec<Vec<usize>>>(selected_id))
                .unwrap_or_else(|| paths.iter().map(|path| path.to_vec()).collect())
        });
        let mut changed = false;
        if keyboard.has_focus() && !nodes.is_empty() {
            let current = active.as_ref().and_then(|(path, position)| {
                if *position < nodes.len() && node_path(&nodes, *position) == *path {
                    Some(*position)
                } else {
                    nodes.iter().enumerate().find_map(|(index, node)| {
                        (node.level == path.len()
                            && node.sibling == path[path.len() - 1]
                            && node_path(&nodes, index) == *path)
                            .then_some(index)
                    })
                }
            });
            let position = current.unwrap_or(0);
            let action = tree_key(ui);
            let navigation = if check_on_title && action == Some(Key::Enter) {
                None
            } else {
                action
            };
            let next = checkable_tree_keyboard(ui, navigation, &nodes, position, id);
            let path = node_path(&nodes, next);
            if next == position && matches!(action, Some(Key::Enter | Key::Space)) {
                let node = &nodes[position];
                if action == Some(Key::Space) || node.branch.children.is_empty() || check_on_title {
                    let check = row_check(&path, linked.as_ref(), checked, config);
                    if check.state == TreeNodeCheckState::Enabled
                        && (action == Some(Key::Space) || !check.full || check_on_title)
                    {
                        changed |= change_check(branches, &path, checked, !check.full, config);
                    }
                }
            }
            active = Some((path, next));
            if current != Some(next) || keyboard.gained_focus() {
                let target = Rect::from_min_size(
                    pos2(origin.x, start + next as f32 * stride),
                    vec2(1.0, row_height),
                );
                ui.scroll_to_rect_animation(target, None, egui::style::ScrollAnimation::none());
            }
        }
        let first = (((clip.top() - start) / stride).floor() as usize).min(nodes.len());
        let last =
            (((clip.bottom() - start) / stride).ceil() as usize + 1).clamp(first, nodes.len());
        if first > 0 {
            ui.add_space(first as f32 * stride);
        }
        ui.skip_ahead_auto_ids(first);
        ui.scope_builder(
            egui::UiBuilder::new().accessibility_parent(keyboard_id),
            |ui| {
                for index in first..last {
                    let node = &nodes[index];
                    let path = node_path(&nodes, index);
                    let check = row_check(&path, linked.as_ref(), checked, config);
                    let title_selected =
                        selected.as_ref().is_some_and(|paths| paths.contains(&path));
                    let (checkbox, title, switched) = draw_row(
                        ui,
                        id.with(&path),
                        node,
                        check,
                        ui.available_width(),
                        false,
                        title_selected,
                    );
                    if title.clicked()
                        && let Some(selected) = &mut selected
                    {
                        selected.clear();
                        if !title_selected {
                            selected.push(path.clone());
                        }
                        ui.ctx().request_repaint();
                    }
                    if keyboard.has_focus()
                        && active.as_ref().is_some_and(|(_, active)| *active == index)
                    {
                        paint_tree_focus(ui, keyboard_id, &title, true);
                    }
                    if checkbox.changed() || (check_on_title && title.clicked()) {
                        changed |= change_check(branches, &path, checked, !check.full, config);
                    }
                    if checkbox.clicked() || title.clicked() || switched {
                        active = Some((path, index));
                        if !ui.memory(|memory| memory.has_focus(keyboard_id)) {
                            keyboard.request_focus();
                        }
                    }
                }
            },
        );
        if let Some(active) = active {
            ui.data_mut(|data| data.insert_temp(active_id, active));
        }
        if let Some(selected) = selected {
            ui.data_mut(|data| data.insert_temp(selected_id, selected));
        }
        if last < nodes.len() {
            ui.add_space((nodes.len() - last) as f32 * stride);
        }
        if changed {
            ui.ctx().request_repaint();
        }
        changed
    })
    .inner
}

/// Navigate visible checkable rows. Example: Right opens a branch, then reaches its first child.
fn checkable_tree_keyboard(
    ui: &Ui,
    action: Option<Key>,
    nodes: &[Node<'_>],
    index: usize,
    id: Id,
) -> usize {
    let node = &nodes[index];
    match action {
        Some(Key::ArrowDown) => (index + 1) % nodes.len(),
        Some(Key::ArrowUp) => index.checked_sub(1).unwrap_or(nodes.len() - 1),
        Some(Key::Home) => 0,
        Some(Key::End) => nodes.len() - 1,
        Some(Key::ArrowLeft) if !node.expanded => node.parent.unwrap_or(index),
        Some(Key::ArrowRight) if node.expanded => index + 1,
        Some(Key::ArrowLeft | Key::ArrowRight | Key::Enter) if !node.branch.children.is_empty() => {
            ui.data_mut(|data| data.insert_temp(id.with(node_path(nodes, index)), !node.expanded));
            ui.ctx().request_repaint();
            index
        }
        _ => index,
    }
}

/// Which fully checked nodes appear as tags in a checkable TreeSelect.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum TreeCheckedStrategy {
    /// Show only checked leaves, the Ant Design default.
    #[default]
    ShowChild,
    /// Collapse a fully checked subtree into its highest checked parent.
    ShowParent,
    /// Show fully checked parents and their checked leaves.
    ShowAll,
}

/// Configuration for a TreeSelect with linked checkboxes.
#[derive(Clone, Copy)]
pub struct TreeSelectCheckOptions<'a> {
    /// Empty field label.
    pub placeholder: &'a str,
    /// Which checked paths become field tags.
    pub strategy: TreeCheckedStrategy,
    /// Limit displayed checks in ShowChild or strict mode.
    pub max_count: Option<usize>,
    /// Optional preferred trigger width in points.
    pub field_width: Option<f32>,
    /// Optional trailing field text or icon.
    pub suffix: Option<super::SelectAffix<'a>>,
    /// Allow filtering by enabled node labels.
    pub show_search: bool,
    /// Show the clear action when it can clear checks.
    pub allow_clear: bool,
    /// Disable pointer and keyboard interaction when false.
    pub enabled: bool,
    /// Field size. None inherits the provider's size.
    pub size: Option<Size>,
    /// Field surface treatment. None inherits the provider's variant.
    pub variant: Option<InputVariant>,
    /// Emit changes to the inline search text.
    pub on_search: Option<&'a dyn Fn(&str)>,
    /// Clear the search after toggling a checked value.
    pub auto_clear_search: bool,
    /// Maximum popup viewport height in points.
    pub list_height: f32,
    /// Optional popup width in points.
    pub popup_width: Option<f32>,
    /// Text shown if searching finds no rows.
    pub not_found: &'a str,
}

impl Default for TreeSelectCheckOptions<'_> {
    /// Enable linked checks and search. Example: two checked leaves display two tags.
    fn default() -> Self {
        Self {
            placeholder: "Please select",
            strategy: TreeCheckedStrategy::ShowChild,
            max_count: None,
            field_width: None,
            suffix: None,
            show_search: true,
            allow_clear: false,
            enabled: true,
            size: None,
            variant: None,
            on_search: None,
            auto_clear_search: true,
            list_height: 256.0,
            popup_width: None,
            not_found: "No matching options",
        }
    }
}

/// Interaction flags for one TreeSelect node.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum TreeNodeCheckState {
    /// Permit checking and opening the node.
    #[default]
    Enabled,
    /// Keep the title and switcher visible, and disable checking.
    CheckboxDisabled,
    /// Disable the checkbox and title. The switcher can still reveal descendants.
    Disabled,
}

/// Optional node flags and independent checking for `tree_select_checkable_with`.
#[derive(Clone, Copy, Default)]
pub struct TreeCheckConfig<'a> {
    /// Keep parent and child checks independent.
    pub check_strictly: bool,
    /// Resolve each node's flags from its path. Example: `[0, 1]` can disable one child.
    pub node_state: Option<&'a dyn Fn(&[usize]) -> TreeNodeCheckState>,
}

/// Node references in paint order.
struct Node<'a> {
    /// Original branch, including children omitted from the current view.
    branch: &'a Branch<'a>,
    /// Position among the caller's siblings.
    sibling: usize,
    /// One-based depth.
    level: usize,
    /// Index of the immediate parent, if one exists.
    parent: Option<usize>,
    /// First node after the subtree.
    end: usize,
    /// Whether the label itself matches the query.
    highlight: bool,
    /// Whether the branch switcher is open.
    expanded: bool,
}

/// Checked value displayed in the field.
pub(super) struct Tag<'a> {
    /// Current label.
    pub(super) label: &'a str,
    /// Canonical path or displayed parent path.
    pub(super) path: Vec<usize>,
    /// Current interaction flags.
    pub(super) state: TreeNodeCheckState,
}

/// Draw a linked TreeSelect; `checked` owns canonical leaf paths.
/// Example: checking parent `[0]` adds the leaves `[0, 0]` and `[0, 1]`.
pub fn tree_select_checkable(
    ui: &mut Ui,
    id: Id,
    label: &str,
    branches: &[Branch<'_>],
    checked: &mut BTreeSet<Vec<usize>>,
    options: TreeSelectCheckOptions<'_>,
) -> Response {
    tree_select_checkable_with(
        ui,
        id,
        label,
        branches,
        checked,
        options,
        TreeCheckConfig::default(),
    )
}

/// Draw a TreeSelect with node-level checking options.
/// In strict mode the set owns all directly checked paths. In linked mode it owns paths
/// with no enabled child to propagate to. Example: a disabled child keeps its own value.
pub fn tree_select_checkable_with(
    ui: &mut Ui,
    id: Id,
    label: &str,
    branches: &[Branch<'_>],
    checked: &mut BTreeSet<Vec<usize>>,
    options: TreeSelectCheckOptions<'_>,
    config: TreeCheckConfig<'_>,
) -> Response {
    let popup_id = id.with("popup");
    let filter_id = id.with("filter");
    let search_id = id.with("search");
    let enabled = options.enabled && ui.is_enabled();
    let open = enabled && Popup::is_id_open(ui.ctx(), popup_id);
    let mut search = if open {
        ui.data_mut(|data| data.remove_temp::<String>(search_id))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let direct_tags = checked.is_empty()
        || config.check_strictly
        || (config.node_state.is_none() && options.strategy == TreeCheckedStrategy::ShowChild);
    let mut linked = (!direct_tags).then(|| LinkedChecks::new(branches, checked, config));
    let mut tags = if let Some(linked) = &linked {
        linked.tags(branches, options.strategy)
    } else {
        selected_tags(branches, checked, config)
    };
    if config.check_strictly {
        remember_tag_order(ui, id.with("tag-order"), &mut tags);
    }
    let choices: Vec<_> = tags
        .iter()
        .map(|tag| OptionItem {
            label: tag.label,
            enabled: tag.state != TreeNodeCheckState::Disabled,
        })
        .collect();
    let selection: Vec<_> = (0..tags.len()).collect();
    let filter_focus = open && ui.memory(|memory| memory.has_focus(filter_id));
    let filter_keys = filter_focus
        .then(|| option_keys(ui, filter_id, true))
        .unwrap_or_default();
    let empty_before_edit = search.is_empty();
    let select_options = SelectOptions {
        placeholder: options.placeholder,
        show_search: options.show_search,
        allow_clear: options.allow_clear,
        enabled,
        ..Default::default()
    };
    let mut field = select_field_presented(
        ui,
        id,
        label,
        &choices,
        &selection,
        select_options,
        true,
        open,
        (open && options.show_search).then_some(&mut search),
        SelectPresentation {
            size: options.size,
            variant: options.variant,
            field_width: options.field_width,
            suffix: options.suffix,
            ..Default::default()
        },
    );
    let trigger_keys = field
        .response
        .has_focus()
        .then(|| option_keys(ui, field.response.id, false))
        .unwrap_or_default();
    let edit_changed = field.edit.as_ref().is_some_and(Response::changed);
    if edit_changed && let Some(on_search) = options.on_search {
        on_search(&search);
    }
    let query = search.trim().to_lowercase();
    let up = filter_keys.up || (open && trigger_keys.up);
    let down = filter_keys.down || (open && trigger_keys.down);
    let arrow = up || down;
    let confirm = filter_keys.accept || (open && trigger_keys.accept);
    let mut changed = false;
    let mut remove = field.removed;
    if remove.is_none() && (trigger_keys.backspace || (filter_keys.backspace && empty_before_edit))
    {
        remove = choices.iter().rposition(|option| option.enabled);
    }
    if let Some(tag) = remove.and_then(|tag| tags.get(tag)) {
        if direct_tags || tag.state == TreeNodeCheckState::CheckboxDisabled {
            changed |= checked.remove(&tag.path);
        } else {
            changed |= change_check(branches, &tag.path, checked, false, config);
        }
    }
    if field.cleared {
        changed |= !checked.is_empty();
        checked.clear();
    }
    if changed {
        linked = None;
    }
    if !enabled
        || field.cleared
        || trigger_keys.escape
        || filter_keys.escape
        || (open && field.response.clicked() && !confirm)
    {
        Popup::close_id(ui.ctx(), popup_id);
        if (field.cleared || filter_keys.escape) && !field.response.has_focus() {
            field.response.request_focus();
        }
    } else if !open
        && (field.response.clicked() || trigger_keys.down || trigger_keys.up || trigger_keys.accept)
    {
        Popup::open_id(ui.ctx(), popup_id);
        if options.show_search {
            ui.memory_mut(|memory| memory.request_focus(filter_id));
            ui.ctx().request_repaint();
        }
    }

    let opened_this_pass = !open && Popup::is_id_open(ui.ctx(), popup_id);
    let open = Popup::is_id_open(ui.ctx(), popup_id);
    ui.ctx()
        .accesskit_node_builder(field.response.id, |node| node.set_expanded(open));
    let popup_width = options
        .popup_width
        .unwrap_or(field.response.rect.width())
        .max(48.0);
    let frame = picker_popup_frame(ui).inner_margin(egui::Margin::symmetric(4, 8));
    let popup = Popup::from_response(&field.response)
        .open_memory(None)
        .id(popup_id)
        .width(popup_width)
        .gap(4.0)
        .frame(frame)
        .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
        .show(|ui| {
            crate::stacking::register(
                ui.ctx(),
                ui.layer_id(),
                Some(field.response.layer_id),
                crate::stacking::PopupType::SelectLike,
            );
            let width = (popup_width - 8.0).max(40.0);
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 4.0;
            if !config.check_strictly && !checked.is_empty() && linked.is_none() {
                linked = Some(LinkedChecks::new(branches, checked, config));
            }
            let nodes = ui.data(|data| {
                let mut nodes = Vec::new();
                project_nodes(
                    branches,
                    &mut Vec::new(),
                    None,
                    &mut nodes,
                    &RowProjection {
                        id,
                        data,
                        query: &query,
                        checked,
                        expand_all: false,
                        default_expanded: None,
                    },
                );
                nodes
            });
            let max_count = options.max_count.filter(|max| {
                *max > 0
                    && (config.check_strictly || options.strategy == TreeCheckedStrategy::ShowChild)
            });
            let remaining = max_count
                .map(|max| max.saturating_sub(if changed { checked.len() } else { tags.len() }));
            let check_at = |position: usize, path: &[usize]| {
                let mut check = row_check(path, linked.as_ref(), checked, config);
                if let Some(remaining) = remaining
                    && check.state == TreeNodeCheckState::Enabled
                    && !check.full
                    && !fits_check_limit(
                        nodes[position].branch,
                        &mut path.to_vec(),
                        checked,
                        config,
                        remaining,
                    )
                {
                    check.state = TreeNodeCheckState::CheckboxDisabled;
                }
                check
            };
            let active_id = id.with("active-check");
            let previous = if opened_this_pass || edit_changed {
                None
            } else {
                ui.data(|data| data.get_temp::<(usize, Vec<usize>)>(active_id))
            };
            let enabled = |position: &usize| {
                if remaining.is_none() && config.node_state.is_none() {
                    return true;
                }
                let path = node_path(&nodes, *position);
                check_at(*position, &path).state == TreeNodeCheckState::Enabled
            };
            let current = previous
                .as_ref()
                .and_then(|(position, path)| {
                    // Resolve the path only when a caller update or expansion shifts the row.
                    if nodes
                        .get(*position)
                        .is_some_and(|_| path_matches(&nodes, *position, path))
                    {
                        Some(*position)
                    } else {
                        find_node(&nodes, path)
                    }
                })
                .filter(enabled);
            let default_row = || {
                let first_match = if query.is_empty() {
                    None
                } else {
                    (0..nodes.len())
                        .find(|position| nodes[*position].highlight && enabled(position))
                };
                first_match.or_else(|| (0..nodes.len()).find(enabled))
            };
            let active_row = if up {
                let start = current.unwrap_or(nodes.len());
                (0..start)
                    .rev()
                    .chain((start..nodes.len()).rev())
                    .find(enabled)
            } else if down {
                if let Some(start) = current {
                    (start + 1..nodes.len()).chain(0..=start).find(enabled)
                } else {
                    default_row()
                }
            } else {
                current
            };
            if previous.as_ref().map(|(position, _)| *position) != active_row
                || opened_this_pass
                || edit_changed
            {
                ui.data_mut(|data| {
                    if let Some(position) = active_row {
                        data.insert_temp(active_id, (position, node_path(&nodes, position)));
                    } else {
                        data.remove::<(usize, Vec<usize>)>(active_id);
                    }
                });
            }
            if nodes.is_empty() {
                if options.not_found != "No matching options"
                    || !crate::provider::provider_empty(ui, crate::EmptyComponent::TreeSelect)
                {
                    typography(ui, TextKind::Secondary, options.not_found);
                }
                return;
            }
            let mut toggled = confirm.then(|| active_row.or_else(default_row)).flatten();
            let row_height = ThemeMetrics::current(ui).height(Size::Small);
            let list_height = ((row_height + 4.0) * nodes.len() as f32 - 4.0)
                .clamp(row_height, options.list_height.max(row_height));
            // Popups initially size against their previous rect. Explicit row
            // bounds let a branch reveal all new rows without clipping.
            ui.set_height(list_height);
            if arrow && let Some(position) = active_row {
                let stride = row_height + 4.0;
                let overflow = (stride * nodes.len() as f32 - 4.0 - list_height).max(0.0);
                let offset =
                    ((position as f32 + 0.5) * stride - list_height * 0.5).clamp(0.0, overflow);
                ui.data_mut(|data| data.insert_temp(id.with("list").with("drag-offset"), offset));
            }
            let mut switched = false;
            picker_scroll_with(ui, id.with("list"), list_height, |area, ui| {
                area.show_rows(ui, row_height, nodes.len(), |ui, range| {
                    for position in range {
                        let node = &nodes[position];
                        let path = node_path(&nodes, position);
                        let node_id = id.with(&path);
                        let check = check_at(position, &path);
                        let (box_response, title, switched_row) = draw_row(
                            ui,
                            node_id,
                            node,
                            check,
                            width,
                            (filter_focus || !options.show_search) && active_row == Some(position),
                            false,
                        );
                        if box_response.changed() || title.clicked() {
                            toggled = Some(position);
                        }
                        switched |= switched_row;
                    }
                })
            });
            if let Some(index) = toggled {
                let path = node_path(&nodes, index);
                let check = row_check(&path, linked.as_ref(), checked, config);
                changed |= change_check(branches, &path, checked, !check.full, config);
                if options.auto_clear_search {
                    search.clear();
                }
            }
            if switched || toggled.is_some() {
                if options.show_search && !ui.memory(|memory| memory.has_focus(filter_id)) {
                    ui.memory_mut(|memory| memory.request_focus(filter_id));
                } else if !options.show_search && !field.response.has_focus() {
                    field.response.request_focus();
                }
            }
        });
    if let Some(popup) = popup
        && field.response.clicked_elsewhere()
        && popup.response.clicked_elsewhere()
    {
        Popup::close_id(ui.ctx(), popup_id);
    }
    ui.data_mut(|data| data.insert_temp(search_id, search));
    if changed {
        field.response.mark_changed();
        ui.ctx().request_repaint();
    }
    field.response
}

/// Resolve checked paths by indexing the original branches. Example: [1, 0] finds the first child of the second root.
fn resolve_branch<'a>(branches: &'a [Branch<'a>], path: &[usize]) -> Option<&'a Branch<'a>> {
    let (&last, parents) = path.split_last()?;
    parents
        .iter()
        .try_fold(branches, |children, &index| {
            children.get(index).map(|branch| branch.children)
        })?
        .get(last)
}

/// Resolve closed-field tags directly. Example: an empty selection visits no branches.
fn selected_tags<'a>(
    branches: &'a [Branch<'a>],
    checked: &BTreeSet<Vec<usize>>,
    config: TreeCheckConfig<'_>,
) -> Vec<Tag<'a>> {
    checked
        .iter()
        .filter_map(|path| {
            let branch = resolve_branch(branches, path)?;
            if !config.check_strictly && !branch.children.is_empty() {
                return None;
            }
            Some(Tag {
                label: branch.label,
                path: path.clone(),
                state: config
                    .node_state
                    .map_or(TreeNodeCheckState::Enabled, |flags| flags(path)),
            })
        })
        .collect()
}

/// Reconstruct a path when a row is drawn or selected. Example: a first child of the second root yields [1, 0].
fn node_path(nodes: &[Node<'_>], index: usize) -> Vec<usize> {
    let mut node = &nodes[index];
    let mut path = vec![0; node.level];
    loop {
        path[node.level - 1] = node.sibling;
        let Some(parent) = node.parent else {
            return path;
        };
        node = &nodes[parent];
    }
}

/// Compare a row with a stored path without allocating. Example: [0, 2] identifies the third child.
fn path_matches(nodes: &[Node<'_>], index: usize, path: &[usize]) -> bool {
    if nodes[index].level != path.len() {
        return false;
    }
    let mut node = Some(index);
    for &part in path.iter().rev() {
        let Some(current) = node.map(|index| &nodes[index]) else {
            return false;
        };
        if current.sibling != part {
            return false;
        }
        node = current.parent;
    }
    true
}

/// Find a retained path in preorder, skipping unrelated subtrees. Example: filtered rows may omit [1, 0].
fn find_node(nodes: &[Node<'_>], path: &[usize]) -> Option<usize> {
    let (&last, parents) = path.split_last()?;
    let mut start = 0;
    let mut end = nodes.len();
    for &part in parents {
        while start < end && nodes[start].sibling < part {
            start = nodes[start].end;
        }
        if start == end || nodes[start].sibling != part {
            return None;
        }
        end = nodes[start].end;
        start += 1;
    }
    while start < end && nodes[start].sibling < last {
        start = nodes[start].end;
    }
    (start < end && nodes[start].sibling == last).then_some(start)
}

/// Keep the existing order and append external selections in tree order. Example: a child stays before a parent added later.
fn remember_tag_order(ui: &Ui, id: Id, tags: &mut [Tag<'_>]) {
    let previous = ui
        .data_mut(|data| data.remove_temp::<Vec<Vec<usize>>>(id))
        .unwrap_or_default();
    let positions: BTreeMap<_, _> = previous
        .iter()
        .enumerate()
        .map(|(index, path)| (path.as_slice(), index))
        .collect();
    tags.sort_by_key(|tag| {
        positions
            .get(tag.path.as_slice())
            .copied()
            .unwrap_or(usize::MAX)
    });
    let order = tags.iter().map(|tag| tag.path.clone()).collect::<Vec<_>>();
    ui.data_mut(|data| data.insert_temp(id, order));
}

/// Match lowercase search text. Example: "Node A" contains "node a".
fn label_matches(label: &str, query: &str) -> bool {
    if query.is_ascii() && label.is_ascii() {
        label
            .as_bytes()
            .windows(query.len())
            .any(|part| part.eq_ignore_ascii_case(query.as_bytes()))
    } else {
        label.to_lowercase().contains(query)
    }
}

/// Frame state needed to choose expanded branches and matching rows.
struct RowProjection<'a> {
    /// Component instance for expansion state.
    id: Id,
    /// Current egui expansion data.
    data: &'a IdTypeMap,
    /// Lowercase filter text. An empty string shows expanded rows.
    query: &'a str,
    /// Current controlled paths.
    checked: &'a BTreeSet<Vec<usize>>,
    /// Expand nodes without an explicit user choice when requested by the caller.
    expand_all: bool,
    /// Optional list of initially opened paths.
    default_expanded: Option<&'a [&'a [usize]]>,
}

impl RowProjection<'_> {
    /// Resolve a branch's expanded state. Example: a selected child reveals its parent by default.
    fn expanded(&self, path: &[usize]) -> bool {
        !self.query.is_empty()
            || self
                .data
                .get_temp::<bool>(self.id.with(path))
                .unwrap_or_else(|| {
                    use std::ops::Bound::{Included, Unbounded};
                    if let Some(expanded) = self.default_expanded {
                        return expanded.contains(&path);
                    }
                    self.expand_all
                        || !self.checked.is_empty()
                            && self
                                .checked
                                .range::<[usize], _>((Included(path), Unbounded))
                                .next()
                                .is_some_and(|selected| selected.starts_with(path))
                })
    }
}

/// Current check flags for a displayed row.
#[derive(Clone, Copy, Default)]
pub(super) struct Check {
    /// Whether the node accepts user checking.
    state: TreeNodeCheckState,
    /// Whether the entire enabled subtree is checked.
    pub(super) full: bool,
    /// Whether part of the enabled subtree is checked.
    pub(super) partial: bool,
    /// Whether enabled children own this check.
    conducts: bool,
}

/// Check aggregation limited to controlled paths and their ancestors.
pub(super) struct LinkedChecks {
    /// The current checked and half-checked paths in tree order.
    paths: BTreeMap<Vec<usize>, Check>,
}

impl LinkedChecks {
    /// Derive only states that can affect checks. Example: one selected leaf visits its ancestors.
    pub(super) fn new(
        branches: &[Branch<'_>],
        checked: &BTreeSet<Vec<usize>>,
        config: TreeCheckConfig<'_>,
    ) -> Self {
        let mut candidates = BTreeSet::new();
        for path in checked {
            if resolve_branch(branches, path).is_some() {
                for depth in 1..=path.len() {
                    if !candidates.contains(&path[..depth]) {
                        candidates.insert(path[..depth].to_vec());
                    }
                }
            }
        }
        let mut paths: BTreeMap<Vec<usize>, Check> = BTreeMap::new();
        let mut children: BTreeMap<Vec<usize>, ChildChecks> = BTreeMap::new();
        for path in candidates.into_iter().rev() {
            let Some(branch) = resolve_branch(branches, &path) else {
                continue;
            };
            let state = node_state(config, &path);
            let direct = checked.contains(&path);
            let child = children.remove(path.as_slice()).unwrap_or_default();
            // A mixed enabled child already rules out a fully checked parent.
            // Otherwise, only inspect siblings if the node could have a full check.
            let unknown_enabled = state == TreeNodeCheckState::Enabled
                && !child.partial
                && (direct || child.full != 0)
                && has_unchecked_child(branch, &path, child.full, &paths, config);
            let conducts = state == TreeNodeCheckState::Enabled
                && (child.full != 0 || child.partial || unknown_enabled);
            let full = if conducts {
                !child.partial && !unknown_enabled
            } else {
                direct
            };
            let partial = conducts && !full && (child.full != 0 || child.partial);
            if !full && !partial {
                continue;
            }
            if state == TreeNodeCheckState::Enabled
                && let Some((_, parent)) = path.split_last()
                && !parent.is_empty()
            {
                if let Some(checks) = children.get_mut(parent) {
                    checks.full += usize::from(full);
                    checks.partial |= partial;
                } else {
                    children.insert(
                        parent.to_vec(),
                        ChildChecks {
                            full: usize::from(full),
                            partial,
                        },
                    );
                }
            }
            paths.insert(
                path,
                Check {
                    state,
                    full,
                    partial,
                    conducts,
                },
            );
        }
        Self { paths }
    }

    /// Pick complete checks to display. Example: ShowParent shows a fully checked parent once.
    pub(super) fn tags<'a>(
        &self,
        branches: &'a [Branch<'a>],
        strategy: TreeCheckedStrategy,
    ) -> Vec<Tag<'a>> {
        self.paths
            .iter()
            .filter_map(|(path, node)| {
                let shown = node.full
                    && match strategy {
                        TreeCheckedStrategy::ShowAll => true,
                        TreeCheckedStrategy::ShowChild => !node.conducts,
                        TreeCheckedStrategy::ShowParent => {
                            node.state != TreeNodeCheckState::Enabled
                                || path.split_last().is_none_or(|(_, parent)| {
                                    self.paths.get(parent).is_none_or(|parent| {
                                        !parent.full || parent.state != TreeNodeCheckState::Enabled
                                    })
                                })
                        }
                    };
                let branch = shown.then(|| resolve_branch(branches, path)).flatten()?;
                Some(Tag {
                    label: branch.label,
                    path: path.clone(),
                    state: node.state,
                })
            })
            .collect()
    }
}

/// Enabled check contributions from one node's immediate children.
#[derive(Default)]
struct ChildChecks {
    /// Fully checked enabled children.
    full: usize,
    /// Whether an enabled child is half checked.
    partial: bool,
}

/// Stop at the first unchecked enabled child. Example: disabled siblings do not affect a full parent.
fn has_unchecked_child(
    branch: &Branch<'_>,
    path: &[usize],
    full_children: usize,
    checks: &BTreeMap<Vec<usize>, Check>,
    config: TreeCheckConfig<'_>,
) -> bool {
    if branch.children.len() == full_children {
        return false;
    }
    let Some(flags) = config.node_state else {
        return true;
    };
    let mut child = path.to_vec();
    child.push(0);
    let last = child.len() - 1;
    (0..branch.children.len()).any(|sibling| {
        child[last] = sibling;
        !checks.get(child.as_slice()).is_some_and(|check| check.full)
            && flags(&child) == TreeNodeCheckState::Enabled
    })
}

/// Read caller interaction flags when a row needs them. Example: None enables every row.
fn node_state(config: TreeCheckConfig<'_>, path: &[usize]) -> TreeNodeCheckState {
    config
        .node_state
        .map_or(TreeNodeCheckState::Enabled, |flags| flags(path))
}

/// Resolve a visible row's check state. Example: strict mode shows precisely the supplied paths.
pub(super) fn row_check(
    path: &[usize],
    linked: Option<&LinkedChecks>,
    checked: &BTreeSet<Vec<usize>>,
    config: TreeCheckConfig<'_>,
) -> Check {
    if let Some(check) = linked.and_then(|linked| linked.paths.get(path)) {
        return *check;
    }
    Check {
        state: node_state(config, path),
        full: config.check_strictly && checked.contains(path),
        ..Default::default()
    }
}

/// Collect expanded and matching rows. Example: a leaf search retains the leaf and its ancestors.
fn project_nodes<'a>(
    branches: &'a [Branch<'a>],
    path: &mut Vec<usize>,
    parent: Option<usize>,
    nodes: &mut Vec<Node<'a>>,
    view: &RowProjection<'_>,
) {
    let searching = !view.query.is_empty();
    if !searching {
        nodes.reserve(branches.len());
    }
    for (sibling, branch) in branches.iter().enumerate() {
        let leaf = branch.children.is_empty();
        let highlight = searching && label_matches(branch.label, view.query);
        if leaf && searching && !highlight {
            continue;
        }
        path.push(sibling);
        let slot = nodes.len();
        let expanded = !leaf && view.expanded(path);
        nodes.push(Node {
            branch,
            sibling,
            level: path.len(),
            parent,
            end: slot + 1,
            highlight,
            expanded,
        });
        if expanded {
            project_nodes(branch.children, path, Some(slot), nodes, view);
        }
        if searching && !highlight && nodes.len() == slot + 1 {
            nodes.pop();
        } else {
            nodes[slot].end = nodes.len();
        }
        path.pop();
    }
}

/// Check whether the additional enabled leaves fit the remaining tag count.
/// Example: a parent with two unchecked leaves needs two available slots.
fn fits_check_limit(
    branch: &Branch<'_>,
    path: &mut Vec<usize>,
    checked: &BTreeSet<Vec<usize>>,
    config: TreeCheckConfig<'_>,
    mut remaining: usize,
) -> bool {
    /// Reserve each eligible new tag. Example: an existing leaf consumes no additional slot.
    fn reserve(
        branch: &Branch<'_>,
        path: &mut Vec<usize>,
        checked: &BTreeSet<Vec<usize>>,
        config: TreeCheckConfig<'_>,
        remaining: &mut usize,
    ) -> bool {
        let mut conducts = false;
        if !config.check_strictly {
            for (index, child) in branch.children.iter().enumerate() {
                path.push(index);
                let enabled = node_state(config, path) == TreeNodeCheckState::Enabled;
                let fits = !enabled || reserve(child, path, checked, config, remaining);
                path.pop();
                if !fits {
                    return false;
                }
                conducts |= enabled;
            }
        }
        if conducts || checked.contains(path.as_slice()) {
            return true;
        }
        let Some(next) = remaining.checked_sub(1) else {
            return false;
        };
        *remaining = next;
        true
    }

    reserve(branch, path, checked, config, &mut remaining)
}

/// Toggle a node through the caller's current branches. Example: linked checks stop at disabled children.
pub(super) fn change_check(
    branches: &[Branch<'_>],
    path: &[usize],
    checked: &mut BTreeSet<Vec<usize>>,
    select: bool,
    config: TreeCheckConfig<'_>,
) -> bool {
    let Some(branch) = resolve_branch(branches, path) else {
        return false;
    };
    let enabled = |path: &[usize]| {
        config
            .node_state
            .is_none_or(|flags| flags(path) == TreeNodeCheckState::Enabled)
    };
    if !enabled(path) {
        return false;
    }
    if config.check_strictly {
        if select {
            checked.insert(path.to_vec())
        } else {
            checked.remove(path)
        }
    } else {
        change_subtree(branch, &mut path.to_vec(), checked, select, &enabled)
    }
}

/// Store only paths without enabled children. Example: a parent with all children disabled keeps its own check.
fn change_subtree(
    branch: &Branch<'_>,
    path: &mut Vec<usize>,
    checked: &mut BTreeSet<Vec<usize>>,
    select: bool,
    enabled: &impl Fn(&[usize]) -> bool,
) -> bool {
    let mut changed = false;
    let mut conducts = false;
    for (index, child) in branch.children.iter().enumerate() {
        path.push(index);
        if enabled(path) {
            conducts = true;
            changed |= change_subtree(child, path, checked, select, enabled);
        }
        path.pop();
    }
    changed
        | if select && !conducts {
            checked.insert(path.clone())
        } else {
            checked.remove(path.as_slice())
        }
}

/// Draw a linked checkbox row. Example: the left caret opens the branch without changing checks.
fn draw_row(
    ui: &mut Ui,
    node_id: Id,
    node: &Node<'_>,
    check: Check,
    width: f32,
    active: bool,
    selected: bool,
) -> (Response, Response, bool) {
    let leaf = node.branch.children.is_empty();
    let label = node.branch.label;
    let expanded = node.expanded;
    let mut full = check.full;
    let check_enabled = check.state == TreeNodeCheckState::Enabled;
    let metrics = ThemeMetrics::current(ui);
    let height = metrics.height(Size::Small);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let indent = (node.level.saturating_sub(1) as f32 * height).min((width - 68.0).max(0.0));
        if indent > 0.0 {
            ui.add_space(indent);
        }
        let (_, bounds) = ui.allocate_space(vec2(height, height));
        let switched = !leaf && tree_switcher(ui, node_id, bounds, label, expanded, false);
        if switched {
            ui.data_mut(|data| data.insert_temp(node_id, !expanded));
            ui.ctx().request_repaint();
        }
        ui.add_space(4.0);
        let checkbox = ui
            .push_id(node_id, |ui| {
                ui.add_enabled_ui(check_enabled, |ui| {
                    checkbox_mixed(ui, "", &mut full, check.partial)
                        .accessible_name(format!("Check {label}"))
                })
                .inner
            })
            .inner;
        ui.add_space(4.0);
        let mut title_width = (width - indent - height - checkbox.rect.width() - 8.0).max(10.0);
        if selected {
            let caption = crate::text_metrics::layout_label(ui, label, metrics.font(Size::Middle));
            title_width = title_width.min(caption.width + 16.0);
        }
        let theme = Theme::current(ui);
        let foreground = (node.highlight && check.state != TreeNodeCheckState::Disabled)
            .then_some(theme.primary.normal);
        let disabled_title = (check.state == TreeNodeCheckState::CheckboxDisabled)
            .then_some(foreground.unwrap_or(theme.text));
        let title = picker_option_with_color(
            ui,
            PickerOption {
                label,
                text: None,
                selected,
                active,
                enabled: check_enabled,
                size: vec2(title_width, height),
                padding: 8.0,
                role: Role::TreeItem,
                suffix: None,
            },
            true,
            foreground,
            disabled_title,
        );
        ui.ctx().accesskit_node_builder(title.id, |item| {
            item.set_level(node.level as _);
            if !leaf {
                item.set_expanded(expanded);
            }
        });
        (checkbox, title, switched)
    })
    .inner
}
