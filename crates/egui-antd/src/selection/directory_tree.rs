use egui::{Color32, Id, Modifiers, Rect, Response, Role, Sense, Ui, Vec2, WidgetInfo, pos2};
use std::collections::{BTreeSet, HashSet};

use super::{Branch, TreeOptions, TreeRow, render_tree, tree_row_path};
use crate::{IconColors, IconStyle, OfficialIcon, Size, Theme, ThemeMetrics};

/// Which pointer action expands a directory. The switcher is available in all modes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DirectoryExpandAction {
    /// Expand on a single title click without selection modifiers.
    #[default]
    Click,
    /// Expand on a double title click without selection modifiers.
    DoubleClick,
    /// Expand from the switcher or the keyboard.
    Switcher,
}

/// Appearance and selection options for DirectoryTree.
#[derive(Clone, Copy)]
pub struct DirectoryTreeOptions<'a> {
    /// Whether Ctrl, Command and Shift modify the selection.
    pub multiple: bool,
    /// Title gesture that expands or collapses a directory.
    pub expand_action: DirectoryExpandAction,
    /// Start with every directory expanded when expansion is managed by the tree.
    pub default_expand_all: bool,
    /// Show the official file, closed folder and open folder glyphs.
    pub show_icon: bool,
    /// Whether the node at the given path can be selected.
    pub node_enabled: Option<&'a dyn Fn(&[usize]) -> bool>,
}

impl Default for DirectoryTreeOptions<'_> {
    /// Start with single selection and click expansion. Example: clicking Documents selects and opens it.
    fn default() -> Self {
        Self {
            multiple: false,
            expand_action: DirectoryExpandAction::Click,
            default_expand_all: false,
            show_icon: true,
            node_enabled: None,
        }
    }
}

/// Render a directory tree with single selection and automatic title expansion.
/// Example: `directory_tree(ui, id, &folders, &mut selected)`.
pub fn directory_tree(
    ui: &mut Ui,
    id: Id,
    branches: &[Branch<'_>],
    selected: &mut Vec<Vec<usize>>,
) -> bool {
    directory_tree_with(
        ui,
        id,
        branches,
        selected,
        None,
        DirectoryTreeOptions::default(),
    )
}

/// Render a virtualized directory tree and report whether the selection changed.
/// Example: `Some(&mut expanded)` lets the host maintain a set of expanded paths.
pub fn directory_tree_with(
    ui: &mut Ui,
    id: Id,
    branches: &[Branch<'_>],
    selected: &mut Vec<Vec<usize>>,
    expanded: Option<&mut BTreeSet<Vec<usize>>>,
    options: DirectoryTreeOptions<'_>,
) -> bool {
    let mut directory = DirectorySelection { selected, options };
    render_tree(
        ui,
        id,
        branches,
        &mut Vec::new(),
        expanded,
        TreeOptions {
            default_expand_all: options.default_expand_all,
            select_branches: true,
            block_node: true,
            node_enabled: options.node_enabled,
            ..Default::default()
        },
        Some(&mut directory),
    )
}

/// Directory behavior supplied to the shared tree renderer.
pub(super) struct DirectorySelection<'a> {
    /// Selection order, owned by the caller.
    pub selected: &'a mut Vec<Vec<usize>>,
    /// Gesture and presentation settings for the current frame.
    pub options: DirectoryTreeOptions<'a>,
}

/// Preserve the last explicit selection across successive Shift gestures.
#[derive(Clone)]
struct RangeAnchor {
    /// Last node explicitly selected or toggled.
    node: Id,
    /// Selected paths before the first Shift action.
    base: Vec<Vec<usize>>,
}

impl DirectorySelection<'_> {
    /// Replace, toggle or extend selection. Example: Shift on Readme extends from the last direct click.
    pub fn select(
        &mut self,
        ui: &Ui,
        id: Id,
        rows: &[TreeRow<'_>],
        position: usize,
        modifiers: Modifiers,
    ) -> bool {
        let row = &rows[position];
        let node = row.parent_id.with(row.index);
        let path = tree_row_path(rows, position);
        let range_id = id.with("directory selection anchor");
        let selected = if self.options.multiple && multiselect_modifier(modifiers) {
            let mut next = self.selected.clone();
            if let Some(index) = next.iter().position(|value| *value == path) {
                next.remove(index);
            } else {
                next.push(path);
            }
            next
        } else if self.options.multiple && modifiers.shift {
            let Some(anchor) = ui.data(|data| data.get_temp::<RangeAnchor>(range_id)) else {
                return self.replace(Vec::new());
            };
            let previous = rows
                .iter()
                .position(|row| row.parent_id.with(row.index) == anchor.node);
            let range = previous.map_or(position..=rows.len() - 1, |previous| {
                position.min(previous)..=position.max(previous)
            });
            let mut next = anchor.base;
            let mut seen: HashSet<_> = next.iter().cloned().collect();
            for index in range {
                let path = tree_row_path(rows, index);
                if (index == position
                    || previous == Some(index)
                    || self
                        .options
                        .node_enabled
                        .is_none_or(|enabled| enabled(&path)))
                    && seen.insert(path.clone())
                {
                    next.push(path);
                }
            }
            return self.replace(next);
        } else {
            vec![path]
        };
        ui.data_mut(|data| {
            data.insert_temp(
                range_id,
                RangeAnchor {
                    node,
                    base: selected.clone(),
                },
            )
        });
        self.replace(selected)
    }

    /// Set the public model only when it changes. Example: reselecting the same file returns false.
    fn replace(&mut self, selected: Vec<Vec<usize>>) -> bool {
        if *self.selected == selected {
            return false;
        }
        *self.selected = selected;
        true
    }
}

/// Recognize the two platform modifiers used by the Ant directory tree. Example: Cmd-click toggles a file.
pub(super) fn multiselect_modifier(modifiers: Modifiers) -> bool {
    modifiers.ctrl || modifiers.mac_cmd || modifiers.command
}

/// Draw a directory title and make the glyph and trailing space part of its click target.
/// Example: clicking the folder glyph selects the path and expands it in Click mode.
pub(super) fn directory_title(
    ui: &mut Ui,
    label: &str,
    size: Vec2,
    selected: bool,
    enabled: bool,
    icon: Option<OfficialIcon>,
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let (rect, response) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let text = if !enabled {
        theme.muted
    } else if selected {
        theme.on_accent
    } else {
        theme.text
    };
    let painter = ui.painter().with_clip_rect(rect);
    let mut x = rect.left() + 8.0;
    if let Some(icon) = icon {
        icon.paint(
            ui,
            Rect::from_center_size(
                pos2(x + size.y * 0.5, rect.center().y),
                Vec2::splat(metrics.font(Size::Middle).size),
            ),
            IconColors {
                primary: text,
                secondary: Color32::TRANSPARENT,
            },
        );
        x += size.y + 4.0;
    }
    let galley = painter.layout_no_wrap(label.to_owned(), metrics.font(Size::Middle), text);
    painter.galley(
        pos2(x, rect.center().y - galley.size().y * 0.5),
        galley,
        text,
    );
    response.widget_info(|| WidgetInfo::labeled(Role::TreeItem, enabled, label));
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_selected(selected));
    let cursor = if enabled {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::NotAllowed
    };
    response.on_hover_cursor(cursor)
}

/// Resolve the official file or folder glyph. Example: an expanded parent uses folder-open.
pub(super) fn directory_icon(parent: bool, expanded: bool) -> Option<OfficialIcon> {
    let name = if !parent {
        "file"
    } else if expanded {
        "folder-open"
    } else {
        "folder"
    };
    OfficialIcon::find(name, IconStyle::Outlined)
}

/// Draw the directory switcher with the row's foreground. Example: the selected folder uses a white caret.
pub(super) fn directory_switcher(
    ui: &Ui,
    id: Id,
    rect: Rect,
    label: &str,
    expanded: bool,
    selected: bool,
    enabled: bool,
) -> bool {
    let theme = Theme::current(ui);
    let response = ui.interact(
        rect,
        id.with("switcher"),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| {
        WidgetInfo::labeled(
            Role::Button,
            enabled,
            format!("{} {label}", if expanded { "Collapse" } else { "Expand" }),
        )
    });
    if response.hovered() && enabled {
        ui.painter().rect_filled(
            rect.shrink(3.0),
            4,
            if selected {
                theme.primary.hover
            } else {
                theme.disabled_fill
            },
        );
    }
    if let Some(icon) = OfficialIcon::find("caret-down", IconStyle::Filled) {
        icon.paint_rotated(
            ui,
            Rect::from_center_size(rect.center(), Vec2::splat(10.0)),
            IconColors {
                primary: if !enabled {
                    theme.muted
                } else if selected {
                    theme.on_accent
                } else {
                    theme.text
                },
                secondary: Color32::TRANSPARENT,
            },
            if expanded {
                0.0
            } else {
                -std::f32::consts::FRAC_PI_2
            },
        );
    }
    response.clicked()
}
