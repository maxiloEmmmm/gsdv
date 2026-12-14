use std::collections::BTreeSet;

use super::{
    TableExpansion, TableExpansionBehavior, TablePresentation, TableRowMove, TableSelection,
    TableTree, TableViewport, TableViewportFeatures, TableViewportOutput,
};

/// Everything one `Table::show_with` call can opt into besides rows and state.
pub struct TableOptions<'a, Row, Key> {
    /// Row selection mode and locked records. Default: checkboxes, every row enabled.
    pub selection: TableSelection<Row>,
    /// Body layout and its layout-specific features. Default: plain paginated grid.
    pub body: TableBody<'a, Row, Key>,
}

impl<Row, Key> Default for TableOptions<'_, Row, Key> {
    /// Draw the plain paginated grid. Example: same output as `Table::show`.
    fn default() -> Self {
        Self {
            selection: TableSelection::default(),
            body: TableBody::default(),
        }
    }
}

/// Body layout of a table. Each variant only carries the features its renderer supports.
pub enum TableBody<'a, Row, Key> {
    /// Paginated grid sized to its rows: borders, captions, totals, grouped headings, drag rows.
    Paged(TablePresentation<'a, Row, Key>),
    /// Paginated grid with caller-controlled detail rows.
    Expandable {
        /// Keys whose details are open, including keys on other pages.
        expanded: &'a mut BTreeSet<Key>,
        /// Detail renderer and disclosure column options.
        expansion: TableExpansion<'a, Row>,
        /// Pointer, keyboard and icon behavior of the disclosure.
        behavior: TableExpansionBehavior,
    },
    /// Paginated grid of nested records with independent or linked selection.
    Tree(TableTree<'a, Row, Key>),
    /// Bounded scrolling body with a sticky header that only draws visible rows.
    Virtual {
        /// Viewport height, row height, pins and spans.
        viewport: &'a TableViewport<'a, Row>,
        /// Grouped headings, details, totals, pagination and navigation.
        features: TableViewportFeatures<'a, Row, Key>,
        /// Virtualize expanded branches instead of flat records. Tree disclosure replaces detail rows.
        tree: Option<TableTree<'a, Row, Key>>,
    },
}

impl<Row, Key> Default for TableBody<'_, Row, Key> {
    /// Use the plain paginated grid. Example: `TableBody::Paged(TablePresentation::default())`.
    fn default() -> Self {
        Self::Paged(TablePresentation::default())
    }
}

/// What a table draw reports back to the caller.
pub struct TableOutput<Key> {
    /// Row drop from a paged grid with `drag_rows`. The caller applies it to its data.
    pub row_move: Option<TableRowMove<Key>>,
    /// Whether an expandable paged grid opened or closed a detail row this frame.
    pub expansion_changed: bool,
    /// Visible range and scroll offsets of a virtual body. Empty for paginated bodies.
    pub viewport: TableViewportOutput,
}

impl<Key> Default for TableOutput<Key> {
    /// Report nothing. Example: a plain grid without drag rows.
    fn default() -> Self {
        Self {
            row_move: None,
            expansion_changed: false,
            viewport: TableViewportOutput::default(),
        }
    }
}
