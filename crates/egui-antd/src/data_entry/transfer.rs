use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;

use egui::{
    Align, Color32, Id, Layout, Popup, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, WidgetInfo, pos2, scroll_area::ScrollBarVisibility, vec2,
};

use crate::{
    Button, ButtonColor, ButtonVariant, IconColors, IconStyle, Input, OfficialIcon, Size, Theme,
    ThemeMetrics, checkbox_mixed, selection::picker_popup_frame,
};

use super::{data_text, icon_button, row_id};

/// A record displayed in either column of a transfer.
pub struct TransferItem<'a, Key> {
    /// Unique stable key.
    pub key: Key,
    /// Standard text used for display, default search and accessibility.
    pub label: &'a str,
    /// Detail available to custom search predicates.
    pub description: &'a str,
    /// Whether the record is locked in its current column.
    pub disabled: bool,
}

/// The source or destination pane in a transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferSide {
    /// Items available to move to the destination.
    Source,
    /// Items already assigned to the destination.
    Target,
}

impl TransferSide {
    /// Resolve an index in a source-first pair. Example: Target maps to 1.
    pub fn index(self) -> usize {
        usize::from(self == Self::Target)
    }
}

/// Membership changed after moving one or more records.
pub struct TransferChange<Key> {
    /// Pane receiving the moved records.
    pub destination: TransferSide,
    /// Keys moved by the operation.
    pub keys: BTreeSet<Key>,
}

/// State changes produced by one Transfer pass. Read current values from TransferState.
pub struct TransferEvents<Key> {
    /// A move between panes, when one occurred.
    pub movement: Option<TransferChange<Key>>,
    /// Which selections changed, in source then target order.
    pub selection_changed: [bool; 2],
    /// Which search fields changed, in source then target order.
    pub search_changed: [bool; 2],
    /// Which page indexes changed, including clamping after filtering.
    pub page_changed: [bool; 2],
    /// Updated pagination sizes, in source then target order.
    pub page_size_changed: [bool; 2],
    /// Offset changes observed in the built-in source and target lists.
    pub scroll: [Option<TransferScroll>; 2],
}

/// A change to the scroll position of one Transfer pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransferScroll {
    /// Pane that scrolled.
    pub side: TransferSide,
    /// Current vertical offset in points.
    pub offset: f32,
    /// Furthest vertical offset in points.
    pub max_offset: f32,
}

/// Membership, selections, and independent search terms for a transfer.
#[derive(Clone, Debug)]
pub struct TransferState<Key> {
    /// Keys assigned to the target column. Use `set_target_keys` to supply their order.
    pub target_keys: BTreeSet<Key>,
    /// Caller or movement order for target keys.
    target_order: Vec<Key>,
    /// Source-side checkbox selection.
    source_checked: TransferSelection<Key>,
    /// Target-side checkbox selection.
    target_checked: TransferSelection<Key>,
    /// Source search text.
    source_query: String,
    /// Target search text.
    target_query: String,
    /// Zero-based source and target page indexes.
    pages: [usize; 2],
    /// Page-size choices made independently in each pane.
    page_sizes: [Option<usize>; 2],
}

impl<Key> Default for TransferState<Key> {
    /// Initialize a transfer in the source column. Example: `target_keys.is_empty()`.
    fn default() -> Self {
        Self {
            target_keys: BTreeSet::new(),
            target_order: Vec::new(),
            source_checked: TransferSelection::default(),
            target_checked: TransferSelection::default(),
            source_query: String::new(),
            target_query: String::new(),
            pages: [0; 2],
            page_sizes: [None; 2],
        }
    }
}

impl<Key> TransferState<Key> {
    /// Current selection for a pane. Example: bulk-checking visible source rows fills the source set.
    pub fn selected_keys(&self, side: TransferSide) -> &BTreeSet<Key> {
        match side {
            TransferSide::Source => &self.source_checked.keys,
            TransferSide::Target => &self.target_checked.keys,
        }
    }

    /// Current search text in one pane. Example: `query(TransferSide::Target)` ignores searches in the source.
    pub fn query(&self, side: TransferSide) -> &str {
        match side {
            TransferSide::Source => &self.source_query,
            TransferSide::Target => &self.target_query,
        }
    }

    /// Current page of a pane. Example: the first source page is zero.
    pub fn page(&self, side: TransferSide) -> usize {
        self.pages[side.index()]
    }

    /// Read an independently chosen page size. None uses the configured initial size.
    pub fn page_size(&self, side: TransferSide) -> Option<usize> {
        self.page_sizes[side.index()]
    }

    /// Set one pane's page before rendering. Example: page 0 shows the first page.
    pub fn set_page(&mut self, side: TransferSide, page: usize) {
        self.pages[side.index()] = page;
    }

    /// Replace a pane's search and reset its page. Example: search the target for "Draft".
    pub fn set_query(&mut self, side: TransferSide, query: impl Into<String>) {
        let current = match side {
            TransferSide::Source => &mut self.source_query,
            TransferSide::Target => &mut self.target_query,
        };
        let query = query.into();
        if *current != query {
            *current = query;
            self.set_page(side, 0);
        }
    }

    /// Replace one pane's selection. The next render drops missing, disabled or misplaced keys.
    /// Example: `set_selected_keys(TransferSide::Source, [1, 2])`.
    pub fn set_selected_keys(&mut self, side: TransferSide, keys: impl IntoIterator<Item = Key>)
    where
        Key: Ord,
    {
        let selected = match side {
            TransferSide::Source => &mut self.source_checked,
            TransferSide::Target => &mut self.target_checked,
        };
        let mut unique = BTreeMap::new();
        for (position, key) in keys.into_iter().enumerate() {
            unique.entry(key).or_insert(position);
        }
        let (keys, program_order): (BTreeSet<_>, Vec<_>) = unique.into_iter().unzip();
        *selected = TransferSelection {
            keys,
            program_order,
            ..TransferSelection::default()
        };
    }

    /// Set target membership and its visible order. Example: `set_target_keys([3, 1])` shows 3 then 1.
    pub fn set_target_keys(&mut self, keys: impl IntoIterator<Item = Key>)
    where
        Key: Copy + Ord,
    {
        self.target_keys.clear();
        self.target_order.clear();
        for key in keys {
            if self.target_keys.insert(key) {
                self.target_order.push(key);
            }
        }
    }

    /// Read target keys in display order after an ordered set or a move into Target.
    /// Example: after moving 2 into an ordered target with 3, yields `[2, 3]`.
    pub fn target_keys_in_order(&self) -> &[Key] {
        &self.target_order
    }
}

/// Key membership plus the order in which keys were checked.
#[derive(Clone, Debug)]
struct TransferSelection<Key> {
    /// Current keys, used by the selection queries.
    keys: BTreeSet<Key>,
    /// Check sequence for each key.
    order: BTreeMap<Key, usize>,
    /// Sequence assigned to the next checked key.
    next: usize,
    /// Sequence in key-sorted order until a render has copyable keys available.
    program_order: Vec<usize>,
}

impl<Key> Default for TransferSelection<Key> {
    /// Start with an empty selection. Example: the next check takes sequence 0.
    fn default() -> Self {
        Self {
            keys: BTreeSet::new(),
            order: BTreeMap::new(),
            next: 0,
            program_order: Vec::new(),
        }
    }
}

impl<Key: Copy + Ord> TransferSelection<Key> {
    /// Attach caller-provided sequence numbers to copyable keys before handling input.
    /// Example: setting [3, 1] preserves the same order when both are moved.
    fn prepare_order(&mut self) {
        for (&key, sequence) in self.keys.iter().zip(self.program_order.drain(..)) {
            self.order.insert(key, sequence);
            self.next = self.next.max(sequence + 1);
        }
    }

    /// Check a record. Example: rechecking a selected key preserves its position.
    fn insert(&mut self, key: Key) -> bool {
        let inserted = self.keys.insert(key);
        if inserted {
            self.order.insert(key, self.next);
            self.next += 1;
        }
        inserted
    }

    /// Uncheck a record. Example: checking it again moves it to the end of the sequence.
    fn remove(&mut self, key: &Key) -> bool {
        self.order.remove(key);
        self.keys.remove(key)
    }

    /// Check a batch in input order. Example: selecting a page appends its unchecked rows.
    fn extend(&mut self, keys: impl IntoIterator<Item = Key>) {
        for key in keys {
            self.insert(key);
        }
    }

    /// Drop invalid selected keys without changing the order of survivors.
    /// Example: disabling a row removes its key from both representations.
    fn retain_valid(&mut self, valid: Vec<Key>) {
        if valid.len() != self.keys.len() {
            self.keys = valid.into_iter().collect();
            self.order.retain(|key, _| self.keys.contains(key));
        }
    }

    /// Consume the selection in check order. Example: checking 3 then 1 yields `[3, 1]`.
    fn take_ordered(&mut self) -> (BTreeSet<Key>, Vec<Key>) {
        let previous = std::mem::take(self);
        let mut ordered: Vec<_> = previous.order.into_iter().collect();
        ordered.sort_unstable_by_key(|&(_, sequence)| sequence);
        (
            previous.keys,
            ordered.into_iter().map(|(key, _)| key).collect(),
        )
    }
}

/// Searchable, two-column selection and transfer control.
pub struct Transfer<'a, Key> {
    /// ID used for checkbox and search focus state.
    pub id: Id,
    /// Records in display order.
    pub items: &'a [TransferItem<'a, Key>],
    /// Source column title.
    pub source_title: &'a str,
    /// Target column title.
    pub target_title: &'a str,
    /// Whether each panel has a search input.
    pub searchable: bool,
    /// Whether to show the checkbox for bulk selection in each pane.
    pub show_select_all: bool,
    /// Custom search predicate. Without one, search compares the displayed label without case sensitivity.
    pub filter_option: Option<fn(&str, &TransferItem<'_, Key>) -> bool>,
    /// Return target items individually instead of selecting them in bulk.
    pub one_way: bool,
    /// Rows per pane page. Each pane keeps an independent page index.
    pub page_size: Option<usize>,
}

/// Selection totals over the records matching one pane's search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferSelectionCounts {
    /// Selected, enabled records matching the current search.
    pub selected: usize,
    /// All records matching the current search, including disabled records and other pages.
    pub total: usize,
    /// Enabled records matching the current search, including other pages.
    pub selectable: usize,
}

/// Content alongside a Transfer pane's bulk selection controls.
#[derive(Clone, Copy)]
pub enum TransferSelectAllLabel<'a> {
    /// Display a fixed label. Example: `Text("Select all")`.
    Text(&'a str),
    /// Draw content with live counts. Example: display the selected count next to the total.
    Draw(&'a dyn Fn(&mut Ui, TransferSelectionCounts)),
}

/// Pagination controls for both panes. Each independently tracks its page and size.
#[derive(Clone, Copy, Debug)]
pub struct TransferPagination<'a> {
    /// Initial rows per pane.
    pub page_size: usize,
    /// Show the compact page-number field in place of numbered buttons.
    pub simple: bool,
    /// Show the page-size selector.
    pub show_size_changer: bool,
    /// Reduce the number of numerical buttons in full pagination.
    pub show_less_items: bool,
    /// Available sizes for the selector. Empty uses the Pagination defaults.
    pub page_size_options: &'a [usize],
}

impl Default for TransferPagination<'_> {
    /// Use Ant Design's ten-row simple pagination with no size selector.
    fn default() -> Self {
        Self {
            page_size: 10,
            simple: true,
            show_size_changer: false,
            show_less_items: false,
            page_size_options: &[],
        }
    }
}

/// Draw the movement button and report an activation. The renderer receives the destination and enabled state.
pub type TransferActionRenderer<'a> = dyn Fn(&mut Ui, TransferSide, bool) -> bool + 'a;

/// Style overrides for the Transfer sections and their headers.
#[derive(Clone, Copy, Default)]
pub struct TransferAppearance {
    /// Fill behind the header and list. Example: a tinted section on warning.
    pub section_fill: Option<Color32>,
    /// Section outline, overriding the validation accent.
    pub section_border: Option<Color32>,
    /// Ink for the section title and counts.
    pub header_color: Option<Color32>,
    /// Optional variable font weight for the section title and counts.
    pub header_weight: Option<f32>,
    /// Fill of the standard movement buttons.
    pub action_fill: Option<Color32>,
}

/// Visual and filtering options applied to one Transfer.
#[derive(Clone, Copy)]
pub struct TransferPresentation<'a, Key> {
    /// Disable both panes and all movement actions.
    pub disabled: bool,
    /// Validation accent applied to both pane borders.
    pub status: crate::InputStatus,
    /// Optional section and header styles. The action renderer controls the action column.
    pub appearance: TransferAppearance,
    /// Text used for singular and plural item counts.
    pub units: [&'a str; 2],
    /// Search hints for source and target.
    pub search_placeholders: [&'a str; 2],
    /// Empty-state labels for source and target.
    pub empty_text: [&'a str; 2],
    /// Optional text on the action that moves items to each pane.
    pub actions: [Option<&'a str>; 2],
    /// Custom movement buttons. Width is the total space reserved for the action column.
    pub action_renderer: Option<(f32, &'a TransferActionRenderer<'a>)>,
    /// Enhanced pagination. A custom body owns its pagination.
    pub pagination: Option<TransferPagination<'a>>,
    /// An icon for the header selection menu.
    pub selection_icon: Option<OfficialIcon>,
    /// Optional custom selection labels for the source and target panes, in that order.
    pub select_all_labels: [Option<TransferSelectAllLabel<'a>>; 2],
    /// An optional search predicate that receives the pane being filtered.
    pub filter: Option<&'a dyn Fn(&str, &TransferItem<'_, Key>, TransferSide) -> bool>,
}

impl<Key> Default for TransferPresentation<'_, Key> {
    /// Start with the standard English labels. Example: the search hint is "Search here".
    fn default() -> Self {
        Self {
            disabled: false,
            status: crate::InputStatus::Normal,
            appearance: TransferAppearance::default(),
            units: ["item", "items"],
            search_placeholders: ["Search here"; 2],
            empty_text: ["No data"; 2],
            actions: [None; 2],
            action_renderer: None,
            pagination: None,
            selection_icon: None,
            select_all_labels: [None; 2],
            filter: None,
        }
    }
}

/// Draw the content of a visible item. The record label supplies search and accessible text.
pub type TransferRowRenderer<'a, Key> =
    dyn FnMut(&mut Ui, &TransferItem<'_, Key>, TransferSide) + 'a;

/// A custom footer rendered after the list and its pagination.
pub struct TransferFooter<'a> {
    /// Height reserved for the footer, including its padding and separator.
    pub height: f32,
    /// Draw the footer contents for the given pane.
    pub draw: &'a mut dyn FnMut(&mut Ui, TransferSide),
}

/// Custom content and pane dimensions for a Transfer.
pub struct TransferRendering<'a, Key> {
    /// Preferred width and height of each pane in points. Width follows the available space.
    pub section_size: Option<egui::Vec2>,
    /// Draw a clipped label within each visible row, beside the selection or removal action.
    pub row: Option<&'a mut TransferRowRenderer<'a, Key>>,
    /// Draw an interactive footer in each pane.
    pub footer: Option<TransferFooter<'a>>,
}

/// A custom renderer for a pane's entire filtered list.
pub type TransferListRenderer<'a, Key> =
    dyn FnMut(&mut Ui, &mut TransferListBody<'_, '_, Key>) + 'a;

/// Filtered data and selection operations for a custom Transfer list.
pub struct TransferListBody<'frame, 'item, Key> {
    /// Pane this renderer is drawing.
    pub side: TransferSide,
    /// When true, user actions in this pane are disabled.
    pub disabled: bool,
    /// When true, the pane supports removal to Source in place of selection.
    pub one_way_target: bool,
    /// Matching records in display order, excluding pagination.
    pub items: &'frame [&'item TransferItem<'item, Key>],
    /// Counts over the filtered slice at the start of this draw.
    pub counts: TransferSelectionCounts,
    /// State used by the built-in movement controls.
    selected: &'frame mut TransferSelection<Key>,
    /// Requested removals from the target.
    remove: &'frame mut BTreeSet<Key>,
    /// Whether a selection was edited in this pass.
    changed: &'frame mut bool,
}

impl<Key: Copy + Ord> TransferListBody<'_, '_, Key> {
    /// Read the current selection without cloning. Example: check membership for a visible row.
    pub fn selected_keys(&self) -> &BTreeSet<Key> {
        &self.selected.keys
    }

    /// Check or uncheck a filtered record. Example: `select(0, true)` checks the first matching row.
    pub fn select(&mut self, index: usize, checked: bool) {
        if let Some(item) = self.items.get(index)
            && !self.disabled
            && !self.one_way_target
            && !item.disabled
        {
            let changed = if checked {
                self.selected.insert(item.key)
            } else {
                self.selected.remove(&item.key)
            };
            *self.changed |= changed;
        }
    }

    /// Set selection for the specified matching indexes. Example: `select_all(0..3, true)`.
    pub fn select_all(&mut self, indexes: impl IntoIterator<Item = usize>, checked: bool) {
        for index in indexes {
            self.select(index, checked);
        }
    }

    /// Request an enabled filtered record return to Source. Example: `remove(1)` removes the second row.
    pub fn remove(&mut self, index: usize) {
        if let Some(item) = self.items.get(index)
            && !self.disabled
            && self.one_way_target
            && !item.disabled
        {
            self.remove.insert(item.key);
        }
    }
}

/// Input changes for a single pane during a pass.
#[derive(Default)]
struct PaneEvents {
    /// Whether its selected keys changed.
    selection: bool,
    /// Whether the search field edited its text.
    search: bool,
    /// Scroll position changed while drawing the built-in list.
    scroll: Option<TransferScroll>,
}

impl<Key> Default for TransferRendering<'_, Key> {
    /// Use labels and the default pane size. Example: no custom footer reserves zero extra height.
    fn default() -> Self {
        Self {
            section_size: None,
            row: None,
            footer: None,
        }
    }
}

/// Matching rows and header counts for one list.
struct TransferList<'a, Key> {
    /// Rows in caller-supplied order.
    matches: Vec<&'a TransferItem<'a, Key>>,
    /// Number of selectable matches.
    enabled: usize,
    /// Number of selected matches.
    checked: usize,
}

impl<Key> Default for TransferList<'_, Key> {
    /// Initialize an empty pane. Example: the count label starts at zero.
    fn default() -> Self {
        Self {
            matches: Vec::new(),
            enabled: 0,
            checked: 0,
        }
    }
}

/// Filter used by one Transfer pane.
enum TransferSearch<'a, Key> {
    /// Empty queries match everything.
    All,
    /// Compare ASCII labels without allocating a lowercase string per item.
    Ascii(&'a str),
    /// Preserve Unicode lowercasing, including multi-character expansions.
    Unicode(String),
    /// Apply the supplied predicate to the original query.
    Custom(&'a str, fn(&str, &TransferItem<'_, Key>) -> bool),
}

impl<'a, Key> TransferSearch<'a, Key> {
    /// Resolve the predicate once. Example: "  PRO  " matches labels containing "pro".
    fn new(
        searchable: bool,
        query: &'a str,
        filter: Option<fn(&str, &TransferItem<'_, Key>) -> bool>,
    ) -> Self {
        let trimmed = query.trim();
        if !searchable || trimmed.is_empty() {
            Self::All
        } else if let Some(filter) = filter {
            Self::Custom(query, filter)
        } else if trimmed.is_ascii() {
            Self::Ascii(trimmed)
        } else {
            Self::Unicode(trimmed.to_lowercase())
        }
    }

    /// Check a row using the original Transfer matching semantics. Example: "IDE" matches "Guide".
    fn matches(&self, item: &TransferItem<'_, Key>) -> bool {
        match self {
            Self::All => true,
            Self::Ascii(needle) => {
                let label = if item.label.is_ascii() {
                    Cow::Borrowed(item.label)
                } else {
                    Cow::Owned(item.label.to_lowercase())
                };
                label
                    .as_bytes()
                    .windows(needle.len())
                    .any(|candidate| candidate.eq_ignore_ascii_case(needle.as_bytes()))
            }
            Self::Unicode(needle) => item.label.to_lowercase().contains(needle),
            Self::Custom(query, filter) => filter(query, item),
        }
    }
}

impl<Key: Copy + Ord + Hash> Transfer<'_, Key> {
    /// Draw the lists and report moves. Example: checking a row alone returns false.
    pub fn show(&self, ui: &mut Ui, state: &mut TransferState<Key>) -> bool {
        self.show_change(ui, state).is_some()
    }

    /// Draw and report the direction and keys of a move. Example: removing an assigned item emits Source.
    pub fn show_change(
        &self,
        ui: &mut Ui,
        state: &mut TransferState<Key>,
    ) -> Option<TransferChange<Key>> {
        self.show_presented(ui, state, TransferPresentation::default())
    }

    /// Draw and report a move with explicit presentation options. Example: set a warning border.
    pub fn show_presented(
        &self,
        ui: &mut Ui,
        state: &mut TransferState<Key>,
        presentation: TransferPresentation<'_, Key>,
    ) -> Option<TransferChange<Key>> {
        self.show_rendered(ui, state, presentation, TransferRendering::default())
    }

    /// Draw custom item labels and pane footers. Example: display a record's icon beside its name.
    pub fn show_rendered(
        &self,
        ui: &mut Ui,
        state: &mut TransferState<Key>,
        presentation: TransferPresentation<'_, Key>,
        rendering: TransferRendering<'_, Key>,
    ) -> Option<TransferChange<Key>> {
        self.show_with_events(ui, state, presentation, rendering, None)
            .movement
    }

    /// Draw custom lists and report state changes. Example: a page click marks the affected pane.
    pub fn show_with_events(
        &self,
        ui: &mut Ui,
        state: &mut TransferState<Key>,
        presentation: TransferPresentation<'_, Key>,
        rendering: TransferRendering<'_, Key>,
        custom_list: Option<&mut TransferListRenderer<'_, Key>>,
    ) -> TransferEvents<Key> {
        self.show_with_list_renderers(
            ui,
            state,
            presentation,
            rendering,
            custom_list,
            [None, None],
        )
    }

    /// Replace individual pane bodies. Example: a source tree and the standard target list.
    pub fn show_with_panes(
        &self,
        ui: &mut Ui,
        state: &mut TransferState<Key>,
        presentation: TransferPresentation<'_, Key>,
        rendering: TransferRendering<'_, Key>,
        panes: [Option<&mut TransferListRenderer<'_, Key>>; 2],
    ) -> TransferEvents<Key> {
        self.show_with_list_renderers(ui, state, presentation, rendering, None, panes)
    }

    /// Apply the group's disabled state and route optional renderers to the panes.
    fn show_with_list_renderers(
        &self,
        ui: &mut Ui,
        state: &mut TransferState<Key>,
        presentation: TransferPresentation<'_, Key>,
        mut rendering: TransferRendering<'_, Key>,
        mut custom_list: Option<&mut TransferListRenderer<'_, Key>>,
        mut panes: [Option<&mut TransferListRenderer<'_, Key>>; 2],
    ) -> TransferEvents<Key> {
        if presentation.disabled {
            ui.add_enabled_ui(false, |ui| {
                self.render(
                    ui,
                    state,
                    &presentation,
                    &mut rendering,
                    &mut custom_list,
                    &mut panes,
                )
            })
            .inner
        } else {
            self.render(
                ui,
                state,
                &presentation,
                &mut rendering,
                &mut custom_list,
                &mut panes,
            )
        }
    }

    /// Draw the current lists. Example: an action button becomes enabled when a row is checked.
    fn render(
        &self,
        ui: &mut Ui,
        state: &mut TransferState<Key>,
        presentation: &TransferPresentation<'_, Key>,
        rendering: &mut TransferRendering<'_, Key>,
        custom_list: &mut Option<&mut TransferListRenderer<'_, Key>>,
        panes: &mut [Option<&mut TransferListRenderer<'_, Key>>; 2],
    ) -> TransferEvents<Key> {
        let previous_pages = state.pages;
        let previous_page_sizes = state.page_sizes;
        let previous_counts = [
            state.source_checked.keys.len(),
            state.target_checked.keys.len(),
        ];
        let [source, target] = self.prepare_lists(state, presentation);
        let mut events = [
            PaneEvents {
                selection: previous_counts[0] != state.source_checked.keys.len(),
                ..Default::default()
            },
            PaneEvents {
                selection: previous_counts[1] != state.target_checked.keys.len(),
                ..Default::default()
            },
        ];
        let pagination = presentation.pagination;
        let page_size = if custom_list.is_some() {
            None
        } else {
            pagination
                .map(|options| options.page_size.max(1))
                .or(self.page_size)
        };

        let mut move_to_target = false;
        let mut move_to_source = false;
        let mut remove = BTreeSet::new();
        let list_width = rendering.section_size.map_or_else(
            || {
                if page_size.is_some() { 250.0 } else { 180.0 }
            },
            |size| size.x.max(92.0),
        );
        let button_size = ThemeMetrics::current(ui).height(Size::Small);
        let action_width = presentation
            .actions
            .iter()
            .flatten()
            .map(|label| {
                ui.painter()
                    .layout_no_wrap(
                        (*label).to_owned(),
                        ThemeMetrics::current(ui).font(Size::Small),
                        egui::Color32::PLACEHOLDER,
                    )
                    .size()
                    .x
                    + 40.0
            })
            .fold(button_size, f32::max);
        let action_width = presentation
            .action_renderer
            .map_or(action_width, |(width, _)| {
                if width.is_finite() {
                    width.max(button_size)
                } else {
                    action_width
                }
            });
        let width = ((ui.available_width() - action_width - 16.0) / 2.0).clamp(92.0, list_width);
        let footer_height = rendering.footer.as_ref().map_or(0.0, |footer| {
            if footer.height.is_finite() {
                footer.height.max(0.0)
            } else {
                0.0
            }
        });
        let height = self.panel_height(ui, rendering.section_size, footer_height, page_size);
        ui.push_id(self.id, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                self.panel(
                    ui,
                    self.source_title,
                    vec2(width, height),
                    false,
                    &source,
                    &mut state.source_checked,
                    &mut state.source_query,
                    &mut state.pages[0],
                    presentation,
                    rendering,
                    footer_height,
                    page_size,
                    &mut state.page_sizes[0],
                    &mut if custom_list.is_some() {
                        custom_list
                            .as_deref_mut()
                            .map(|draw| draw as &mut TransferListRenderer<'_, Key>)
                    } else {
                        panes[0]
                            .as_deref_mut()
                            .map(|draw| draw as &mut TransferListRenderer<'_, Key>)
                    },
                    &mut events[0],
                );
                ui.allocate_ui_with_layout(
                    vec2(action_width, height),
                    Layout::top_down(Align::Center),
                    |ui| {
                        ui.set_width(action_width);
                        let actions_height = if self.one_way {
                            button_size
                        } else {
                            button_size * 2.0 + 4.0
                        };
                        ui.add_space((height - actions_height) * 0.5);
                        move_to_target = move_button(
                            ui,
                            TransferSide::Target,
                            "Add to target",
                            "right",
                            !state.source_checked.keys.is_empty(),
                            presentation.actions[1],
                            presentation.action_renderer.map(|(_, draw)| draw),
                            presentation.appearance.action_fill,
                        );
                        move_to_source = !self.one_way
                            && move_button(
                                ui,
                                TransferSide::Source,
                                "Return to source",
                                "left",
                                !state.target_checked.keys.is_empty(),
                                presentation.actions[0],
                                presentation.action_renderer.map(|(_, draw)| draw),
                                presentation.appearance.action_fill,
                            );
                    },
                );
                remove = self.panel(
                    ui,
                    self.target_title,
                    vec2(width, height),
                    true,
                    &target,
                    &mut state.target_checked,
                    &mut state.target_query,
                    &mut state.pages[1],
                    presentation,
                    rendering,
                    footer_height,
                    page_size,
                    &mut state.page_sizes[1],
                    &mut if custom_list.is_some() {
                        custom_list
                            .as_deref_mut()
                            .map(|draw| draw as &mut TransferListRenderer<'_, Key>)
                    } else {
                        panes[1]
                            .as_deref_mut()
                            .map(|draw| draw as &mut TransferListRenderer<'_, Key>)
                    },
                    &mut events[1],
                );
            });
        });
        let change = if move_to_target {
            let (keys, mut ordered) = state.source_checked.take_ordered();
            events[0].selection |= !keys.is_empty();
            if state.target_order.is_empty() && !state.target_keys.is_empty() {
                // Initialize the order for callers which populated the legacy membership set directly.
                state.target_order.extend(
                    self.items.iter().filter_map(|item| {
                        state.target_keys.contains(&item.key).then_some(item.key)
                    }),
                );
                if state.target_order.len() != state.target_keys.len() {
                    let present: HashSet<_> = state.target_order.iter().copied().collect();
                    state.target_order.extend(
                        state
                            .target_keys
                            .iter()
                            .copied()
                            .filter(|key| !present.contains(key)),
                    );
                }
            }
            ordered.append(&mut state.target_order);
            state.target_order = ordered;
            state.target_keys.extend(keys.iter().copied());
            Some(TransferChange {
                destination: TransferSide::Target,
                keys,
            })
        } else if !remove.is_empty() {
            state.target_keys.retain(|key| !remove.contains(key));
            state.target_order.retain(|key| !remove.contains(key));
            Some(TransferChange {
                destination: TransferSide::Source,
                keys: remove,
            })
        } else if move_to_source && !state.target_checked.keys.is_empty() {
            let keys = std::mem::take(&mut state.target_checked).keys;
            events[1].selection |= !keys.is_empty();
            state.target_keys.retain(|key| !keys.contains(key));
            state.target_order.retain(|key| !keys.contains(key));
            Some(TransferChange {
                destination: TransferSide::Source,
                keys,
            })
        } else {
            None
        };
        if change.is_some() {
            ui.ctx().request_repaint();
        }
        TransferEvents {
            movement: change,
            selection_changed: events.each_ref().map(|pane| pane.selection),
            search_changed: events.each_ref().map(|pane| pane.search),
            page_changed: std::array::from_fn(|index| previous_pages[index] != state.pages[index]),
            page_size_changed: std::array::from_fn(|index| {
                previous_page_sizes[index] != state.page_sizes[index]
            }),
            scroll: events.map(|pane| pane.scroll),
        }
    }

    /// Partition the data once. Example: a disabled target row stays visible but loses selection.
    fn prepare_lists<'a>(
        &'a self,
        state: &mut TransferState<Key>,
        presentation: &TransferPresentation<'_, Key>,
    ) -> [TransferList<'a, Key>; 2] {
        if self.one_way {
            state.target_checked = TransferSelection::default();
        }
        state.source_checked.prepare_order();
        state.target_checked.prepare_order();
        let selected = [&state.source_checked.keys, &state.target_checked.keys]
            .map(|keys| keys.iter().copied().collect::<HashSet<_>>());
        let mut valid = [Vec::new(), Vec::new()];
        let queries = [state.source_query.as_str(), state.target_query.as_str()];
        let predicates =
            queries.map(|query| TransferSearch::new(self.searchable, query, self.filter_option));
        let mut lists = [TransferList::default(), TransferList::default()];
        let mut positions = (!state.target_order.is_empty()).then(|| {
            let mut positions: HashMap<_, _> =
                state.target_keys.iter().map(|&key| (key, None)).collect();
            // Direct edits to the legacy membership set still govern which rows are in the target.
            state.target_order.retain(|key| positions.contains_key(key));
            for (index, key) in state.target_order.iter().enumerate() {
                positions.insert(*key, Some(index));
            }
            positions
        });
        let mut ordered_targets = vec![None; state.target_order.len()];
        // Without ordered membership, keep the lighter legacy lookup.
        let target_lookup = (positions.is_none() && state.target_keys.len() >= 64)
            .then(|| state.target_keys.iter().copied().collect::<HashSet<_>>());
        for item in self.items {
            let mut position = None;
            let target = if let Some(positions) = &mut positions {
                if let Some(entry) = positions.get_mut(&item.key) {
                    position = Some(*entry.get_or_insert_with(|| {
                        let index = state.target_order.len();
                        state.target_order.push(item.key);
                        ordered_targets.push(None);
                        index
                    }));
                    true
                } else {
                    false
                }
            } else {
                target_lookup.as_ref().map_or_else(
                    || state.target_keys.contains(&item.key),
                    |lookup| lookup.contains(&item.key),
                )
            };
            let side = usize::from(target);
            let checked = !item.disabled && selected[side].contains(&item.key);
            if checked {
                valid[side].push(item.key);
            }
            let matches = if let Some(filter) = presentation.filter
                && self.searchable
                && !queries[side].trim().is_empty()
            {
                filter(
                    queries[side],
                    item,
                    if target {
                        TransferSide::Target
                    } else {
                        TransferSide::Source
                    },
                )
            } else {
                predicates[side].matches(item)
            };
            if matches {
                let list = &mut lists[side];
                if let Some(position) = position {
                    ordered_targets[position] = Some(item);
                } else {
                    list.matches.push(item);
                }
                list.enabled += usize::from(!item.disabled);
                list.checked += usize::from(checked);
            }
        }
        if let Some(positions) = &positions {
            lists[1]
                .matches
                .extend(ordered_targets.into_iter().flatten());
            if state.target_order.len() != state.target_keys.len() {
                state.target_order.extend(
                    state
                        .target_keys
                        .iter()
                        .filter(|key| positions.get(key).is_some_and(Option::is_none))
                        .copied(),
                );
            }
        }
        let [source, target] = valid;
        state.source_checked.retain_valid(source);
        state.target_checked.retain_valid(target);
        lists
    }

    /// Get the height reserved for both panes. Example: an unpaginated list is 200 points tall.
    fn panel_height(
        &self,
        ui: &Ui,
        section_size: Option<egui::Vec2>,
        footer_height: f32,
        page_size: Option<usize>,
    ) -> f32 {
        let metrics = ThemeMetrics::current(ui);
        let search = if self.searchable {
            24.0 + metrics.height(Size::Middle)
        } else {
            0.0
        };
        let pagination = page_size.map_or(0.0, |_| metrics.height(Size::Small) + 17.0);
        let chrome = 2.0 + metrics.height(Size::Large) + search + pagination + footer_height;
        let minimum = chrome + metrics.height(Size::Middle);
        let default_height = page_size.map_or(200.0 + footer_height, |page_size| {
            chrome + page_size.clamp(1, 6) as f32 * metrics.height(Size::Middle)
        });
        section_size
            .filter(|size| size.y.is_finite())
            .map_or(default_height, |size| size.y.max(minimum))
    }

    /// Draw a transfer pane. Example: searching for "Git" filters both visible rows and bulk actions.
    #[allow(clippy::too_many_arguments)]
    fn panel(
        &self,
        ui: &mut Ui,
        title: &str,
        size: egui::Vec2,
        target: bool,
        list: &TransferList<'_, Key>,
        selected: &mut TransferSelection<Key>,
        query: &mut String,
        page: &mut usize,
        presentation: &TransferPresentation<'_, Key>,
        rendering: &mut TransferRendering<'_, Key>,
        footer_height: f32,
        page_size: Option<usize>,
        chosen_page_size: &mut Option<usize>,
        custom_list: &mut Option<&mut TransferListRenderer<'_, Key>>,
        events: &mut PaneEvents,
    ) -> BTreeSet<Key> {
        let theme = Theme::current(ui);
        let metrics = ThemeMetrics::current(ui);
        let side = usize::from(target);
        let direction = if target {
            TransferSide::Target
        } else {
            TransferSide::Source
        };
        let appearance = presentation.appearance;
        let border = appearance
            .section_border
            .unwrap_or(match presentation.status {
                crate::InputStatus::Normal => theme.border,
                crate::InputStatus::Error => theme.error.normal,
                crate::InputStatus::Warning => theme.warning.normal,
            });
        let (id, rect) = ui.allocate_space(size);
        ui.painter().rect(
            rect,
            metrics.radius(Size::Large),
            if ui.is_enabled() {
                appearance.section_fill.unwrap_or(theme.surface)
            } else {
                theme.disabled_fill
            },
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let inside = rect.shrink(1.0);
        let header_bottom = inside.top() + metrics.height(Size::Large);
        let mut remove = BTreeSet::new();
        let matches = &list.matches;
        let count = matches.len();
        let pagination = presentation.pagination.filter(|_| custom_list.is_none());
        let page_size = page_size.filter(|_| custom_list.is_none());
        let page_length = page_size.map_or(count.max(1), |size| {
            pagination.and(*chosen_page_size).unwrap_or(size).max(1)
        });
        let pages = count.div_ceil(page_length).max(1);
        *page = (*page).min(pages - 1);
        let start = *page * page_length;
        let visible = &matches[start..start.saturating_add(page_length).min(count)];

        let header_rect = Rect::from_min_max(
            inside.min + vec2(12.0, 0.0),
            pos2(inside.right() - 12.0, header_bottom - 1.0),
        );
        let mut header = ui.new_child(
            UiBuilder::new()
                .id_salt(id.with("header"))
                .max_rect(header_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        header.set_clip_rect(header.clip_rect().intersect(header_rect));
        header.spacing_mut().item_spacing.x = 4.0;
        let mut selected_count = list.checked;
        if self.show_select_all && page_size.is_none() && !(target && self.one_way) {
            let keys = || {
                visible
                    .iter()
                    .filter(|item| !item.disabled)
                    .map(|item| item.key)
            };
            let checked = list.checked;
            let enabled = list.enabled;
            let mut all = enabled > 0 && checked == enabled;
            let mixed = checked > 0 && checked < enabled;
            if header
                .add_enabled_ui(enabled > 0, |ui| {
                    checkbox_mixed(ui, "", &mut all, mixed)
                        .accessible_name(format!("Select all {title}"))
                })
                .inner
                .changed()
            {
                events.selection = true;
                if all {
                    selected.extend(keys());
                    selected_count = enabled;
                } else {
                    for key in keys() {
                        selected.remove(&key);
                    }
                    selected_count = 0;
                }
            }
        }
        if self.show_select_all {
            events.selection |= self.bulk_menu(
                &mut header,
                title,
                target,
                matches,
                visible,
                selected,
                &mut remove,
                &mut selected_count,
                list.enabled,
                presentation.selection_icon,
                page_size.is_some(),
            );
        }
        match presentation.select_all_labels[side] {
            Some(TransferSelectAllLabel::Text(label)) => {
                transfer_header_text(&mut header, label, appearance);
            }
            Some(TransferSelectAllLabel::Draw(draw)) => {
                header.scope(|ui| {
                    draw(
                        ui,
                        TransferSelectionCounts {
                            selected: selected_count,
                            total: count,
                            selectable: list.enabled,
                        },
                    );
                });
            }
            None => {
                let unit = presentation.units[usize::from(count > 1)];
                let label = if selected_count == 0 {
                    format!("{count} {unit}")
                } else {
                    format!("{selected_count}/{count} {unit}")
                };
                transfer_header_text(&mut header, &label, appearance);
            }
        }
        header.with_layout(Layout::right_to_left(Align::Center), |ui| {
            transfer_header_text(ui, title, appearance)
        });
        ui.painter().hline(
            inside.x_range(),
            header_bottom - 0.5,
            Stroke::new(1.0, theme.hover_fill),
        );

        let mut body_top = header_bottom;
        if self.searchable {
            let field_height = metrics.height(Size::Middle);
            let search_rect = Rect::from_min_size(
                pos2(inside.left() + 12.0, body_top + 12.0),
                vec2(inside.width() - 24.0, field_height),
            );
            let mut search = ui.new_child(
                UiBuilder::new()
                    .id_salt(id.with("search"))
                    .max_rect(search_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            let mut field = Input::new(query)
                .placeholder(presentation.search_placeholders[side])
                .allow_clear(format!("Clear {title} search"))
                .width(search_rect.width());
            if let Some(icon) = OfficialIcon::find("search", IconStyle::Outlined) {
                field = field.prefix_icon(icon);
            }
            if search
                .add(field)
                .accessible_name(format!("Search {title}"))
                .changed()
            {
                *page = 0;
                events.search = true;
                ui.ctx().request_repaint();
            }
            body_top += field_height + 24.0;
        }
        let show_pager = pagination.is_some() || pages > 1;
        let pager_size = metrics.height(Size::Small);
        // Numbered controls wrap when the size selector does not fit. Keep its
        // second line inside the pane instead of clipping it behind the border.
        let wrapped_pager = pagination.is_some_and(|options| {
            !options.simple
                && options.show_size_changer
                && ui.ctx().viewport_rect().width() > 576.0
                && (inside.width() - 16.0)
                    < 108.0
                        + (pager_size + 4.0)
                            * pages.min(if options.show_less_items { 7 } else { 9 }) as f32
                        + 2.0 * (pager_size + 4.0)
        });
        let pagination_height = if show_pager {
            pager_size + 17.0 + if wrapped_pager { pager_size + 4.0 } else { 0.0 }
        } else {
            0.0
        };
        let pagination_bottom = inside.bottom() - footer_height;
        let body_bottom = pagination_bottom - pagination_height;
        let body_rect = Rect::from_min_max(
            pos2(inside.left(), body_top),
            pos2(inside.right(), body_bottom),
        );
        let mut body = ui.new_child(
            UiBuilder::new()
                .id_salt(id.with("list"))
                .max_rect(body_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        body.set_clip_rect(body.clip_rect().intersect(body_rect));
        let scroll_id = id.with("list-scroll-offset");
        let mut scroll_position = (0.0, 0.0);
        if let Some(draw) = custom_list.as_deref_mut() {
            ui.data_mut(|data| data.remove::<f32>(scroll_id));
            let mut list = TransferListBody {
                side: direction,
                disabled: !body.is_enabled(),
                one_way_target: target && self.one_way,
                items: matches,
                counts: TransferSelectionCounts {
                    selected: selected_count,
                    total: count,
                    selectable: list.enabled,
                },
                selected,
                remove: &mut remove,
                changed: &mut events.selection,
            };
            draw(&mut body, &mut list);
        } else if visible.is_empty() {
            // The Ant empty state sits in the center of the space below the search field.
            let empty_height = 40.0 + 8.0 + 22.0;
            body.add_space(((body_rect.height() - empty_height) * 0.5).max(0.0));
            if presentation.empty_text[side] != "No data"
                || !crate::provider::provider_empty(&mut body, crate::EmptyComponent::Transfer)
            {
                crate::empty(&mut body, presentation.empty_text[side]);
            }
        } else {
            body.spacing_mut().item_spacing.y = 0.0;
            body.spacing_mut().scroll.fade.strength = 0.0;
            // Keep the same scroll state while filtering an unpaginated pane.
            // The current size only separates explicit page-size selections.
            let output = ScrollArea::vertical()
                .id_salt((*page, pagination.and(*chosen_page_size)))
                .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                .max_height(body_rect.height())
                .min_scrolled_height(body_rect.height())
                .show_rows(
                    &mut body,
                    metrics.height(Size::Middle),
                    visible.len(),
                    |ui, rows| {
                        for item in &visible[rows] {
                            let checked = selected.keys.contains(&item.key);
                            if self.row(
                                ui,
                                id,
                                body_rect.width(),
                                item,
                                checked,
                                target && self.one_way,
                                direction,
                                rendering.row.as_deref_mut(),
                            ) {
                                if target && self.one_way {
                                    remove.insert(item.key);
                                } else if checked {
                                    selected.remove(&item.key);
                                    events.selection = true;
                                } else {
                                    selected.insert(item.key);
                                    events.selection = true;
                                }
                                ui.ctx().request_repaint();
                            }
                        }
                    },
                );
            scroll_position = (
                output.state.clamped_offset().y,
                (output.content_size.y - output.inner_rect.height()).max(0.0),
            );
        }
        if custom_list.is_none() {
            let (offset, max_offset) = scroll_position;
            let previous = ui.data_mut(|data| {
                let value = data.get_temp::<f32>(scroll_id).unwrap_or_default();
                data.insert_temp(scroll_id, offset);
                value
            });
            if previous != offset {
                events.scroll = Some(TransferScroll {
                    side: direction,
                    offset,
                    max_offset,
                });
            }
        }
        if show_pager {
            ui.painter().hline(
                inside.x_range(),
                body_bottom + 0.5,
                Stroke::new(1.0, theme.hover_fill),
            );
            let pagination_rect = Rect::from_min_max(
                pos2(inside.left() + 8.0, body_bottom + 1.0),
                pos2(inside.right() - 8.0, pagination_bottom),
            );
            let mut pagination = ui.new_child(
                UiBuilder::new()
                    .id_salt(id.with("footer"))
                    .max_rect(pagination_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            pagination.set_clip_rect(pagination.clip_rect().intersect(pagination_rect));
            if let Some(options) = presentation.pagination {
                let mut state = crate::PaginationState {
                    current: *page + 1,
                    page_size: page_length,
                };
                let size_label = format!("{title} page size");
                let settings = crate::PaginationOptions {
                    mode: if options.simple {
                        crate::PaginationMode::Simple
                    } else {
                        crate::PaginationMode::Normal
                    },
                    align: Align::Max,
                    size: Some(Size::Small),
                    show_size_changer: Some(options.show_size_changer),
                    show_less_items: options.show_less_items,
                    page_size_options: options.page_size_options,
                    size_changer: Some(crate::PaginationSizeChanger {
                        label: &size_label,
                        ..Default::default()
                    }),
                    ..Default::default()
                };
                if crate::pagination_with(
                    &mut pagination,
                    id.with("pagination"),
                    count,
                    &mut state,
                    settings,
                ) {
                    *page = state.current.saturating_sub(1);
                    if state.page_size != page_length {
                        *chosen_page_size = Some(state.page_size);
                    }
                    ui.ctx().request_repaint();
                }
            } else {
                self.page_controls(&mut pagination, title, page, pages);
            }
        }
        if let Some(footer) = &mut rendering.footer
            && footer_height > 0.0
        {
            ui.painter().hline(
                inside.x_range(),
                pagination_bottom + 0.5,
                Stroke::new(1.0, theme.hover_fill),
            );
            let footer_rect =
                Rect::from_min_max(pos2(inside.left(), pagination_bottom + 1.0), inside.max);
            let mut footer_ui = ui.new_child(
                UiBuilder::new()
                    .id_salt(id.with("custom footer"))
                    .max_rect(footer_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            footer_ui.set_clip_rect(footer_ui.clip_rect().intersect(footer_rect));
            (footer.draw)(&mut footer_ui, direction);
        }
        if events.selection {
            ui.ctx().request_repaint();
        }
        remove
    }

    /// Render and activate a full-width row. Example: clicking to the right of "Linear" selects it.
    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        ui: &mut Ui,
        panel: Id,
        width: f32,
        item: &TransferItem<'_, Key>,
        checked: bool,
        remove: bool,
        side: TransferSide,
        renderer: Option<&mut TransferRowRenderer<'_, Key>>,
    ) -> bool {
        let metrics = ThemeMetrics::current(ui);
        let theme = Theme::current(ui);
        let enabled = ui.is_enabled() && !item.disabled;
        let (_, rect) = ui.allocate_space(vec2(width, metrics.height(Size::Middle)));
        let id = panel.with(row_id(item.key));
        let mut text_rect = rect.shrink2(vec2(12.0, 0.0));
        let activated = if remove {
            let size = metrics.height(Size::Small);
            let action = Rect::from_center_size(
                pos2(text_rect.right() - size * 0.5, rect.center().y),
                vec2(size, size),
            );
            text_rect.max.x = action.left() - 4.0;
            let mut control = ui.new_child(
                UiBuilder::new()
                    .id_salt(id)
                    .max_rect(action)
                    .layout(Layout::top_down(Align::Min)),
            );
            control
                .add(
                    icon_button(&format!("Remove {}", item.label), "delete")
                        .size(Size::Small)
                        .variant(ButtonVariant::Text)
                        .enabled(enabled),
                )
                .clicked()
        } else {
            let response = ui.interact(
                rect,
                id,
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let response = response.on_hover_cursor(if enabled {
                egui::CursorIcon::PointingHand
            } else {
                egui::CursorIcon::NotAllowed
            });
            if response.clicked_by(egui::PointerButton::Primary) && !response.has_focus() {
                response.request_focus();
            }
            response
                .widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, checked, item.label));
            let fill = match (checked, enabled && response.hovered()) {
                (true, true) => theme.primary.background_hover,
                (true, false) => theme.primary.background,
                (false, true) => theme.disabled_fill,
                (false, false) => Color32::TRANSPARENT,
            };
            ui.painter().rect_filled(rect, 0, fill);
            let check = Rect::from_center_size(
                pos2(text_rect.left() + 8.0, rect.center().y),
                vec2(16.0, 16.0),
            );
            let active = checked || (enabled && ui.rect_contains_pointer(check));
            let border = if active {
                theme.primary.normal
            } else {
                theme.border
            };
            let box_fill = if !enabled {
                theme.disabled_fill
            } else if checked {
                border
            } else {
                theme.surface
            };
            ui.painter().rect(
                check,
                4,
                box_fill,
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
            if checked {
                let c = check.center();
                ui.painter().add(egui::Shape::line(
                    vec![
                        c + vec2(-4.0, 0.0),
                        c + vec2(-1.0, 3.0),
                        c + vec2(4.0, -3.0),
                    ],
                    Stroke::new(1.6, theme.on_accent),
                ));
            }
            // A pointer click retains the row focus for Space without showing the keyboard ring.
            let focus_id = id.with("keyboard_focus");
            let pressed = response.is_pointer_button_down_on();
            let keyboard_focus = if response.has_focus() && (response.gained_focus() || pressed) {
                let keyboard = !pressed && !response.clicked_by(egui::PointerButton::Primary);
                ui.data_mut(|data| data.insert_temp(focus_id, keyboard));
                keyboard
            } else {
                response.has_focus() && ui.data(|data| data.get_temp(focus_id).unwrap_or(false))
            };
            if keyboard_focus && metrics.focus_outline {
                ui.painter().rect_stroke(
                    check.expand(2.0),
                    5,
                    Stroke::new(2.0, theme.primary.border_hover),
                    StrokeKind::Outside,
                );
            }
            text_rect.min.x = check.right() + 8.0;
            response.clicked()
        };
        if let Some(render) = renderer {
            let mut label = ui.new_child(
                UiBuilder::new()
                    .id_salt(id.with("custom label"))
                    .max_rect(text_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            label.set_clip_rect(label.clip_rect().intersect(text_rect));
            if !enabled {
                label.disable();
            }
            render(&mut label, item, side);
            return activated;
        }
        let color = if enabled { theme.text } else { theme.muted };
        let mut label = egui::text::LayoutJob::simple_singleline(
            item.label.to_owned(),
            metrics.font(Size::Middle),
            color,
        );
        label.wrap.max_width = text_rect.width().max(0.0);
        label.wrap.max_rows = 1;
        label.wrap.break_anywhere = true;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(label));
        ui.painter()
            .with_clip_rect(ui.clip_rect().intersect(text_rect))
            .galley(
                pos2(
                    text_rect.left(),
                    text_rect.center().y - galley.size().y * 0.5,
                ),
                galley,
                color,
            );
        activated
    }

    /// Draw selection and one-way removal actions. Example: invert changes the current page only.
    #[allow(clippy::too_many_arguments)]
    fn bulk_menu(
        &self,
        ui: &mut Ui,
        title: &str,
        target: bool,
        filtered: &[&TransferItem<'_, Key>],
        visible: &[&TransferItem<'_, Key>],
        selected: &mut TransferSelection<Key>,
        remove: &mut BTreeSet<Key>,
        selected_count: &mut usize,
        enabled_count: usize,
        selection_icon: Option<OfficialIcon>,
        paginated: bool,
    ) -> bool {
        let name = format!("{title} selection options");
        let (id, rect) = ui.allocate_space(vec2(12.0, 16.0));
        let enabled = ui.is_enabled();
        let trigger = ui.interact(
            rect,
            id,
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        trigger.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &name));
        if let Some(icon) =
            selection_icon.or_else(|| OfficialIcon::find("down", IconStyle::Outlined))
        {
            let theme = Theme::current(ui);
            icon.paint(
                ui,
                rect.shrink2(vec2(0.0, 2.0)),
                IconColors {
                    primary: if enabled { theme.text } else { theme.muted },
                    secondary: theme.surface,
                },
            );
            if trigger.has_focus() && ThemeMetrics::current(ui).focus_outline {
                ui.painter().rect_stroke(
                    rect,
                    2,
                    Stroke::new(2.0, theme.primary.border_hover),
                    StrokeKind::Outside,
                );
            }
        }
        if !enabled {
            return false;
        }
        let mut changed = false;
        let trigger = trigger.on_hover_cursor(egui::CursorIcon::PointingHand);
        Popup::from_toggle_button_response(&trigger)
            .frame(picker_popup_frame(ui))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                crate::stacking::register(
                    ui.ctx(),
                    ui.layer_id(),
                    Some(trigger.layer_id),
                    crate::stacking::PopupType::SelectLike,
                );
                let all_keys = || {
                    filtered
                        .iter()
                        .filter(|item| !item.disabled)
                        .map(|item| item.key)
                };
                let page_keys = || {
                    visible
                        .iter()
                        .filter(|item| !item.disabled)
                        .map(|item| item.key)
                };
                if target && self.one_way {
                    if paginated
                        && menu_action(ui, "Remove current page", page_keys().next().is_some())
                    {
                        remove.extend(page_keys());
                    }
                    if menu_action(ui, "Remove all", enabled_count > 0) {
                        remove.extend(all_keys());
                    }
                } else {
                    let enabled = enabled_count > 0;
                    let all = enabled && *selected_count == enabled_count;
                    let label = if all { "Deselect all" } else { "Select all" };
                    if menu_action(ui, label, enabled) {
                        changed = true;
                        if all {
                            for key in all_keys() {
                                selected.remove(&key);
                            }
                            *selected_count = 0;
                        } else {
                            selected.extend(all_keys());
                            *selected_count = enabled_count;
                        }
                    }
                    if paginated
                        && menu_action(ui, "Select current page", page_keys().next().is_some())
                    {
                        for key in page_keys() {
                            let inserted = selected.insert(key);
                            changed |= inserted;
                            *selected_count += usize::from(inserted);
                        }
                    }
                    if menu_action(ui, "Invert current page", page_keys().next().is_some()) {
                        changed = true;
                        for key in page_keys() {
                            if !selected.remove(&key) {
                                selected.insert(key);
                                *selected_count += 1;
                            } else {
                                *selected_count = selected_count.saturating_sub(1);
                            }
                        }
                    }
                }
            });
        changed
    }

    /// Draw independent bounded pagination. Example: Next Available page advances the source only.
    fn page_controls(&self, ui: &mut Ui, title: &str, page: &mut usize, pages: usize) {
        ui.horizontal(|ui| {
            if ui
                .add(
                    icon_button(&format!("Previous {title} page"), "left")
                        .size(Size::Small)
                        .enabled(*page > 0),
                )
                .clicked()
            {
                *page -= 1;
                ui.ctx().request_repaint();
            }
            data_text(ui, format!("{title} page {} of {pages}", *page + 1), false);
            if ui
                .add(
                    icon_button(&format!("Next {title} page"), "right")
                        .size(Size::Small)
                        .enabled(*page + 1 < pages),
                )
                .clicked()
            {
                *page += 1;
                ui.ctx().request_repaint();
            }
        });
    }
}

/// Apply the heading style to labels and counts. Example: a warning header can use teal ink.
fn transfer_header_text(ui: &mut Ui, text: &str, appearance: TransferAppearance) {
    let mut format = crate::display::typography_format(ui, crate::TextKind::Body);
    if let Some(color) = appearance.header_color {
        format.color = color;
    }
    if let Some(weight) = appearance.header_weight.filter(|weight| weight.is_finite()) {
        format.coords.push("wght", weight.clamp(1.0, 1000.0));
    }
    crate::display::paint_text_format(ui, text, format);
}

/// Render a centered transfer action. Example: no source selection gives the right arrow a disabled border.
fn move_button(
    ui: &mut Ui,
    destination: TransferSide,
    label: &str,
    icon: &str,
    has_selection: bool,
    caption: Option<&str>,
    renderer: Option<&TransferActionRenderer<'_>>,
    fill: Option<Color32>,
) -> bool {
    let enabled = has_selection && ui.is_enabled();
    if let Some(draw) = renderer {
        return ui
            .add_enabled_ui(enabled, |ui| draw(ui, destination, enabled))
            .inner
            && enabled;
    }
    let button = if let Some(caption) = caption {
        if let Some(icon) = OfficialIcon::find(icon, IconStyle::Outlined) {
            Button::new(caption).icon(icon, crate::IconPlacement::Start)
        } else {
            Button::new(caption)
        }
    } else {
        icon_button(label, icon)
    };
    let palette = fill.map(|fill| {
        let mut theme = Theme::current(ui);
        theme.disabled_fill = fill;
        theme.primary.normal = fill;
        theme.primary.hover = fill;
        theme.primary.active = fill;
        theme.on_accent = theme.text;
        theme
    });
    let button = if let Some(palette) = &palette {
        button.theme(palette)
    } else {
        button
    };
    ui.add(
        button
            .color(ButtonColor::Primary)
            .variant(if enabled {
                ButtonVariant::Solid
            } else {
                ButtonVariant::Outlined
            })
            .size(Size::Small)
            .enabled(enabled),
    )
    .accessible_name(caption.unwrap_or(label))
    .clicked()
}

/// Run a bulk operation from the menu. Example: a disabled page action stays open.
fn menu_action(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    let clicked = ui
        .add(
            Button::new(label)
                .enabled(enabled)
                .variant(ButtonVariant::Text)
                .size(Size::Small),
        )
        .clicked();
    if clicked {
        ui.close();
        ui.ctx().request_repaint();
    }
    clicked
}
