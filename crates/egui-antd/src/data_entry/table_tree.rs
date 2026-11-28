use std::{collections::BTreeSet, hash::Hash};

use egui::{Color32, Grid, Rect, Shape, Ui, pos2, vec2};

use crate::{Theme, checkbox_mixed};

use super::{
    Table, TableColumn, TableExpansionBehavior, TableSelection, TableSelectionMode, TableState,
    expand::{expansion_button, expansion_ui},
    row_id,
};

/// Borrowed tree records rendered with disclosure controls within a table column.
pub struct TableTree<'a, Row, Key> {
    /// Return a record's immediate children. Descendant keys must be globally unique.
    pub children: fn(&Row) -> &[Row],
    /// Host-owned keys of expanded records.
    pub expanded: &'a mut BTreeSet<Key>,
    /// Zero-based data column receiving indentation and disclosure.
    pub column: usize,
    /// Indentation per level. Use 15 points for the Ant Design default.
    pub indent: f32,
}

/// A borrowed tree record in virtual display order.
pub(super) struct VirtualTreeRow<'a, Row> {
    /// The source row.
    pub(super) row: &'a Row,
    /// Number of nested parents.
    pub(super) depth: usize,
    /// Position of the parent in the flattened page.
    pub(super) parent: Option<usize>,
    /// Whether the row has children after filtering.
    pub(super) expandable: bool,
    /// Whether those children are currently shown.
    pub(super) open: bool,
}

/// Selection status returned to a node's parent after linked normalization.
pub(super) struct TreeCheck {
    /// Disabled nodes break propagation to their parent.
    enabled: bool,
    /// This node is selected after applying its descendants.
    checked: bool,
    /// This node has both selected and unselected enabled children.
    mixed: bool,
}

/// Consecutive records from one live sibling slice.
pub(super) struct VirtualTreeRun<'a, Row> {
    /// First flattened position of this slice.
    start: usize,
    /// Siblings sharing one depth and parent.
    rows: &'a [Row],
    /// Parent position in the virtual page.
    parent: Option<usize>,
    /// Tree depth for all records in the run.
    depth: usize,
}

/// Geometry for an unfiltered tree whose siblings may stay in source order.
pub(super) struct VirtualTreeRuns<'a, Row> {
    /// Disjoint slices in visible order.
    runs: Vec<VirtualTreeRun<'a, Row>>,
    /// Number of flattened records.
    pub(super) len: usize,
}

impl<'a, Row> VirtualTreeRuns<'a, Row> {
    /// Start an empty projection. Example: no roots produce no rows.
    pub(super) fn new() -> Self {
        Self {
            runs: Vec::new(),
            len: 0,
        }
    }

    /// Append a sibling slice at the current position. Example: three siblings increase length by three.
    fn append(&mut self, rows: &'a [Row], parent: Option<usize>, depth: usize) {
        if !rows.is_empty() {
            self.runs.push(VirtualTreeRun {
                start: self.len,
                rows,
                parent,
                depth,
            });
            self.len += rows.len();
        }
    }

    /// Resolve one mounted row by binary searching sibling runs.
    pub(super) fn get(&self, index: usize) -> (&'a Row, Option<usize>, usize) {
        let run = &self.runs[self.runs.partition_point(|run| run.start <= index) - 1];
        (&run.rows[index - run.start], run.parent, run.depth)
    }
}

impl<Row, Key> TableTree<'_, Row, Key> {
    /// Return a usable indentation. Example: an invalid value falls back to 15 points.
    pub(super) fn indentation(&self) -> f32 {
        if self.indent.is_finite() {
            self.indent.max(0.0)
        } else {
            15.0
        }
    }
}

impl<Row, Key: Copy + Ord + Hash> Table<'_, Row, Key> {
    /// Index live sibling slices, descending only when an expanded key is found.
    /// Example: one open root followed by 100,000 children needs two runs.
    pub(super) fn collect_tree_runs<'a>(
        &self,
        rows: &'a [Row],
        tree: &TableTree<'_, Row, Key>,
        remaining: &mut usize,
        parent: Option<usize>,
        depth: usize,
        runs: &mut VirtualTreeRuns<'a, Row>,
    ) {
        let mut start = 0;
        for (index, row) in rows.iter().enumerate() {
            // Once all expanded keys have been resolved, no sibling on this or
            // any later slice can insert more rows. Borrow that suffix intact.
            if *remaining == 0 {
                break;
            }
            if tree.expanded.contains(&(self.row_key)(row)) {
                *remaining -= 1;
                runs.append(&rows[start..=index], parent, depth);
                start = index + 1;
                let parent = Some(runs.len - 1);
                self.collect_tree_runs(
                    (tree.children)(row),
                    tree,
                    remaining,
                    parent,
                    depth + 1,
                    runs,
                );
            }
        }
        runs.append(&rows[start..], parent, depth);
    }

    /// Draw hierarchical data with independent selection and root pagination.
    ///
    /// Example: when the expanded set contains 1, the visible children follow
    /// root 1. Active sorters and filters apply to each sibling group.
    pub fn show_tree(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        tree: TableTree<'_, Row, Key>,
    ) {
        self.show_tree_selection(ui, state, selection, tree, false);
    }

    /// Link enabled parents and descendants. Example: one checked child marks its parent mixed.
    ///
    /// A disabled node separates its descendants from its parent. Radio selection remains exclusive.
    pub fn show_tree_linked_selection(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        tree: TableTree<'_, Row, Key>,
    ) {
        self.show_tree_selection(ui, state, selection, tree, true);
    }

    /// Draw tree rows with a selection model shared by the renderer and the page checkbox.
    fn show_tree_selection(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        mut tree: TableTree<'_, Row, Key>,
        linked: bool,
    ) {
        let linked = linked && self.selectable && selection.mode == TableSelectionMode::Checkbox;
        let mut mixed = BTreeSet::new();
        if linked {
            for row in self.rows {
                self.normalize_tree_checks(
                    row,
                    &mut state.selected,
                    &mut mixed,
                    &tree,
                    selection,
                    false,
                );
            }
        }
        let id = self.id.with("tree table");
        self.show_paginated(ui, state, selection, id, None, None, |ui, state, page| {
            let theme = Theme::current(ui);
            let header = if theme.is_dark() {
                theme.disabled_fill
            } else {
                Color32::from_gray(250)
            };
            Grid::new(id)
                .num_columns((self.columns.len() + usize::from(self.selectable)).max(1))
                .spacing([0.0, 1.0])
                .with_row_color(move |row, _| (row == 0).then_some(header))
                .show(ui, |ui| {
                    let width_id = id.with("width");
                    let estimated = ui
                        .data(|data| data.get_temp::<f32>(width_id))
                        .unwrap_or(ui.available_width());
                    self.header_cells(ui, state, false, |ui, state| {
                        if selection.mode == TableSelectionMode::Radio {
                            self.select_page(ui, state, page.iter().copied(), selection);
                        } else {
                            let mut records = Vec::new();
                            for &index in page {
                                self.tree_page_records(
                                    &self.rows[index],
                                    state,
                                    tree.children,
                                    &mut records,
                                );
                            }
                            self.select_page_records(ui, state, records.into_iter(), selection);
                        }
                    });
                    let mut ancestors = Vec::new();
                    for &index in page {
                        self.tree_row(
                            ui,
                            state,
                            selection,
                            &self.rows[index],
                            &mut tree,
                            &mut ancestors,
                            linked.then_some(&mixed),
                            estimated,
                        );
                    }
                    let actual = ui.min_rect().width();
                    if (estimated - actual).abs() > 0.5 {
                        ui.data_mut(|data| data.insert_temp(width_id, actual));
                        ui.request_repaint();
                    }
                });
        });
    }

    /// Derive ancestor check states from children and propagate checked inputs down.
    /// Example: one checked leaf checks a single-child parent.
    pub(super) fn normalize_tree_checks(
        &self,
        row: &Row,
        checked: &mut BTreeSet<Key>,
        mixed: &mut BTreeSet<Key>,
        tree: &TableTree<'_, Row, Key>,
        selection: &TableSelection<Row>,
        inherited: bool,
    ) -> TreeCheck {
        let key = (self.row_key)(row);
        let enabled = selection.row_enabled(row);
        let descendants_checked = enabled && (inherited || checked.contains(&key));
        let mut all = true;
        let mut some = false;
        let mut has_enabled_child = false;
        for child in (tree.children)(row) {
            let child = self.normalize_tree_checks(
                child,
                checked,
                mixed,
                tree,
                selection,
                descendants_checked,
            );
            if child.enabled {
                all &= child.checked;
                some |= child.checked || child.mixed;
                has_enabled_child = true;
            }
        }
        let next = descendants_checked || (has_enabled_child && all);
        let partial = enabled && !next && some;
        if enabled {
            if next {
                checked.insert(key);
            } else if partial {
                mixed.insert(key);
            }
        }
        TreeCheck {
            enabled,
            checked: next,
            mixed: partial,
        }
    }

    /// Apply a linked row click to its connected subtree. Example: a disabled child retains its value.
    fn apply_tree_check(
        &self,
        row: &Row,
        tree: &TableTree<'_, Row, Key>,
        selection: &TableSelection<Row>,
        selected: &mut BTreeSet<Key>,
        checked: bool,
    ) {
        if selection.row_enabled(row) {
            let key = (self.row_key)(row);
            if checked {
                selected.insert(key);
            } else {
                selected.remove(&key);
            }
            for child in (tree.children)(row) {
                self.apply_tree_check(child, tree, selection, selected, checked);
            }
        }
    }

    /// Draw the checked or mixed indicator for a connected tree row.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn tree_check_control(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        row: &Row,
        tree: &TableTree<'_, Row, Key>,
        selection: &TableSelection<Row>,
        ancestors: impl Iterator<Item = (Key, bool)>,
        mixed: &BTreeSet<Key>,
    ) {
        if !selection.row_enabled(row) || !ui.is_enabled() {
            self.select_row(ui, state, row, selection);
            return;
        }
        let key = (self.row_key)(row);
        let mut checked = state.selected.contains(&key);
        let name = format!("Select {}", (self.row_label)(row));
        if checkbox_mixed(ui, "", &mut checked, mixed.contains(&key))
            .accessible_name(name)
            .changed()
        {
            self.apply_tree_check(row, tree, selection, &mut state.selected, checked);
            if !checked {
                // A checked ancestor would reselect the unchecked child on the
                // next normalization pass. Clear its connected parents first.
                for (key, _) in ancestors.take_while(|(_, enabled)| *enabled) {
                    state.selected.remove(&key);
                }
            }
            ui.ctx().request_repaint();
        }
    }

    /// Select records on the current page, including filtered descendants hidden by a collapsed parent.
    pub(super) fn tree_page_records<'a>(
        &self,
        row: &'a Row,
        state: &TableState<Key>,
        children: fn(&Row) -> &[Row],
        out: &mut Vec<&'a Row>,
    ) {
        out.push(row);
        let children_rows = children(row);
        if !children_rows.is_empty() {
            if state.filters.is_empty() {
                for child in children_rows {
                    self.tree_page_records(child, state, children, out);
                }
            } else {
                for index in self.order_rows(children_rows, state) {
                    self.tree_page_records(&children_rows[index], state, children, out);
                }
            }
        }
    }

    /// Visit each eligible live record until the caller has enough information.
    /// Example: mixed page selection is known after the first checked and unchecked rows.
    pub(super) fn visit_tree_page(
        &self,
        roots: impl Iterator<Item = usize>,
        state: &TableState<Key>,
        children: fn(&Row) -> &[Row],
        sorted: bool,
        mut visit: impl FnMut(&Row) -> bool,
    ) {
        for root in roots {
            if !self.visit_tree_branch(&self.rows[root], state, children, sorted, &mut visit) {
                break;
            }
        }
    }

    /// Visit a root and its allowed descendants. A false visit result stops the traversal.
    fn visit_tree_branch(
        &self,
        row: &Row,
        state: &TableState<Key>,
        children: fn(&Row) -> &[Row],
        sorted: bool,
        visit: &mut impl FnMut(&Row) -> bool,
    ) -> bool {
        if !visit(row) {
            return false;
        }
        let rows = children(row);
        if rows.is_empty() {
            return true;
        }
        if state.filters.is_empty()
            && !(sorted && (state.sort.is_some() || !state.multiple_sorts.is_empty()))
        {
            rows.iter()
                .all(|row| self.visit_tree_branch(row, state, children, sorted, visit))
        } else {
            self.order_rows(rows, state)
                .into_iter()
                .all(|index| self.visit_tree_branch(&rows[index], state, children, sorted, visit))
        }
    }

    /// Append a borrowed row and any open descendants in their sibling display order.
    pub(super) fn flatten_tree_row<'a>(
        &self,
        row: &'a Row,
        state: &TableState<Key>,
        tree: &TableTree<'_, Row, Key>,
        parent: Option<usize>,
        out: &mut Vec<VirtualTreeRow<'a, Row>>,
    ) {
        let children = (tree.children)(row);
        let key = (self.row_key)(row);
        let open = !children.is_empty() && tree.expanded.contains(&key);
        let order = (!children.is_empty()
            && (!state.filters.is_empty()
                || open && (state.sort.is_some() || !state.multiple_sorts.is_empty())))
        .then(|| self.order_rows(children, state));
        let expandable = order
            .as_ref()
            .map_or(!children.is_empty(), |order| !order.is_empty());
        let index = out.len();
        let depth = parent.map_or(0, |parent| out[parent].depth + 1);
        out.push(VirtualTreeRow {
            row,
            depth,
            parent,
            expandable,
            open,
        });
        if open {
            for child in 0..order.as_ref().map_or(children.len(), Vec::len) {
                let child = order.as_ref().map_or(child, |order| order[child]);
                self.flatten_tree_row(&children[child], state, tree, Some(index), out);
            }
        }
    }

    /// Draw one mounted record then its expanded, filtered siblings. Example: depth one receives one indent.
    #[allow(clippy::too_many_arguments)]
    fn tree_row(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        row: &Row,
        tree: &mut TableTree<'_, Row, Key>,
        ancestors: &mut Vec<(Key, bool)>,
        mixed: Option<&BTreeSet<Key>>,
        width: f32,
    ) {
        let start = ui.cursor().min;
        let background = ui.painter().add(Shape::Noop);
        let key = (self.row_key)(row);
        let children = (tree.children)(row);
        let mut open = !children.is_empty() && tree.expanded.contains(&key);
        let order = (!children.is_empty() && !state.filters.is_empty())
            .then(|| self.order_rows(children, state));
        let has_children = order
            .as_ref()
            .map_or(!children.is_empty(), |order| !order.is_empty());
        let column = tree.column.min(self.columns.len().saturating_sub(1));
        let indent = tree.indentation();
        let mut toggle = false;
        self.grid_row(
            ui,
            row,
            |ui| {
                if let Some(mixed) = mixed {
                    self.tree_check_control(
                        ui,
                        state,
                        row,
                        tree,
                        selection,
                        ancestors.iter().rev().copied(),
                        mixed,
                    );
                } else {
                    self.select_row(ui, state, row, selection);
                }
            },
            |ui, index, column_definition| {
                if index == column {
                    toggle = self.tree_cell(
                        ui,
                        row,
                        column_definition,
                        key,
                        open,
                        has_children,
                        ancestors.len() as f32 * indent,
                    );
                } else {
                    (column_definition.cell)(ui, row);
                }
            },
        );
        let rect = Rect::from_min_max(start, pos2(start.x + width, ui.cursor().min.y - 1.0));
        let theme = Theme::current(ui);
        let hover = ui.rect_contains_pointer(rect);
        let fill = match (state.selected.contains(&key), hover) {
            (true, true) => theme.primary.background_hover,
            (true, false) => theme.primary.background,
            (false, true) if theme.is_dark() => theme.disabled_fill,
            (false, true) => Color32::from_gray(250),
            (false, false) => theme.surface,
        };
        ui.painter()
            .set(background, Shape::rect_filled(rect, 0, fill));
        if toggle {
            open = !open;
            if open {
                tree.expanded.insert(key);
            } else {
                tree.expanded.remove(&key);
            }
        }
        if open && has_children {
            ancestors.push((key, selection.row_enabled(row)));
            let sorted = order.or_else(|| {
                (state.sort.is_some() || !state.multiple_sorts.is_empty())
                    .then(|| self.order_rows(children, state))
            });
            if let Some(sorted) = sorted {
                for index in sorted {
                    self.tree_row(
                        ui,
                        state,
                        selection,
                        &children[index],
                        tree,
                        ancestors,
                        mixed,
                        width,
                    );
                }
            } else {
                for child in children {
                    self.tree_row(ui, state, selection, child, tree, ancestors, mixed, width);
                }
            }
            ancestors.pop();
        }
    }

    /// Place the shared disclosure ahead of the indented cell content. Example: leaf text aligns with sibling text.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn tree_cell(
        &self,
        ui: &mut Ui,
        row: &Row,
        column: &TableColumn<'_, Row>,
        key: Key,
        open: bool,
        has_children: bool,
        indent: f32,
    ) -> bool {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if indent > 0.0 {
                ui.add_space(indent);
            }
            let (_, rect) = ui.allocate_space(vec2(17.0, 22.0));
            let toggled = if has_children {
                let name = (self.row_label)(row);
                let label = if open {
                    format!("Collapse {name}")
                } else {
                    format!("Expand {name}")
                };
                expansion_button(
                    &mut expansion_ui(ui, rect.center()),
                    self.id.with(("tree row", row_id(key))),
                    &label,
                    open,
                    TableExpansionBehavior::default(),
                )
            } else {
                false
            };
            ui.add_space(8.0);
            (column.cell)(ui, row);
            toggled
        })
        .inner
    }
}
