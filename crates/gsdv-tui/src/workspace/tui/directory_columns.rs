//! The Dir page: folders as columns that follow the selection, the Markdown file open beside them.
//!
//! The columns only show the outline already loaded; drawing scans nothing. With more columns than
//! fit the deepest ones show, so the files of the folder just opened are always there; the path in
//! the top row, the wheel sideways and the Left key lead back to the hidden ones.
use super::column_scroll::{ColumnScroll, draw_scroll_marks};
use super::*;
use crate::render::styled_overlay_text;

/// Columns the Markdown beside the folders keeps, e.g. of 120 columns the folders get 72.
const PREVIEW_MIN: u16 = 48;

/// Folder columns shown side by side at most.
const MOST_COLUMNS: u16 = 5;

/// Between two folders in the path.
const PATH_SEPARATOR: &str = " › ";

/// Where the columns stood at the last drawing, for the pointer and the keys.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Layout {
    /// Depth of the first column shown, e.g. 3 for root › a › b › c.
    first: usize,
    /// Columns shown.
    visible: usize,
    /// Columns there are, hidden ones included.
    total: usize,
    /// Cells of one column without its separator.
    width: u16,
    /// Screen row below the last one of a column.
    bottom: u16,
}

/// What the Dir page shows, kept between frames, e.g. root > docs > guide.md.
#[derive(Debug, Clone, Default)]
pub(super) struct DirectoryBrowser {
    /// The workspace this is about.
    pub workspace: Option<WorkspaceId>,
    /// Keys of the open folders from the root on; each one's contents are the next column.
    pub selected_dirs: Vec<PathBuf>,
    /// The Markdown file shown beside the columns.
    pub selected_file: Option<PathBuf>,
    /// Depth of the column with the keyboard.
    focus: usize,
    /// Key or path of the row the keys are on in it; None: the open one, else the first.
    cursor: Option<PathBuf>,
    /// First column the user went back to; None: the deepest ones show.
    first_visible: Option<usize>,
    /// Vertical position of each column, by depth.
    scrolls: Vec<ColumnScroll>,
    /// The folder just opened, until its contents were read.
    opening: Option<PathBuf>,
    /// The columns as last drawn.
    layout: Layout,
}

/// What a key on the Dir page asks for beyond moving about.
#[derive(Debug, Clone, PartialEq, Eq)]
enum KeyRequest {
    /// Open folder `key` of the column at `depth` and go into it.
    Open { depth: usize, key: PathBuf },
    /// Show this Markdown file.
    Show(PathBuf),
}

/// The outline as the Dir page needs it.
#[derive(Clone, Copy)]
pub(super) struct DirectoryView<'a> {
    /// The workspace shown; None when it is gone.
    pub workspace: Option<&'a WorkspaceViewData>,
    /// Whether the outline is being read again right now.
    pub refreshing: bool,
}

/// Key of a folder or path of a file, unique in its column. Example: docs/a.md -> "docs/a.md".
fn node_path(node: &OutlineNode) -> &PathBuf {
    match node {
        OutlineNode::Root { key, .. } | OutlineNode::Dir { key, .. } => key,
        OutlineNode::File { path, .. } => path,
    }
}

/// Name of a folder in the path; a root goes without the kind in brackets. Example: "com
/// (Workspace Root)" -> "com".
fn path_label(node: &OutlineNode) -> &str {
    match node {
        OutlineNode::Root { label, .. } => label.split(" (").next().unwrap_or(label),
        OutlineNode::Dir { label, .. } | OutlineNode::File { label, .. } => label,
    }
}

impl DirectoryBrowser {
    /// The open folders as nodes and the contents of every column: the roots, then those of each open
    /// folder; a folder that is gone ends them. Example: root > docs -> ([root, docs], [roots, root's,
    /// docs']).
    fn columns<'a>(
        &self,
        outline: &'a [OutlineNode],
    ) -> (Vec<&'a OutlineNode>, Vec<&'a [OutlineNode]>) {
        let (mut open, mut columns) = (Vec::new(), vec![outline]);
        let mut nodes = outline;
        for key in &self.selected_dirs {
            let found = nodes.iter().find_map(|node| match node {
                OutlineNode::Root {
                    key: own, children, ..
                }
                | OutlineNode::Dir {
                    key: own, children, ..
                } if own == key => Some((node, children)),
                _ => None,
            });
            let Some((node, children)) = found else {
                break;
            };
            open.push(node);
            columns.push(children);
            nodes = children;
        }
        (open, columns)
    }

    /// The open row of the column at `depth`: its open folder or the file shown. Example: docs open
    /// in the root's column -> its index.
    fn open_row(&self, depth: usize, nodes: &[OutlineNode]) -> Option<usize> {
        let dir = self.selected_dirs.get(depth);
        nodes.iter().position(|node| match node {
            OutlineNode::File { path, .. } => self.selected_file.as_ref() == Some(path),
            _ => dir == Some(node_path(node)),
        })
    }

    /// The row the keys are on in the focused column. Example: nothing chosen yet -> 0; an empty
    /// column -> None.
    fn cursor_row(&self, nodes: &[OutlineNode]) -> Option<usize> {
        self.cursor
            .as_ref()
            .and_then(|cursor| nodes.iter().position(|node| node_path(node) == cursor))
            .or_else(|| self.open_row(self.focus, nodes))
            .or_else(|| (!nodes.is_empty()).then_some(0))
    }

    /// Open folder `key` of the column at `depth`: deeper columns go, its contents show. Example:
    /// (1, "docs") with root > src > ui open -> root > docs.
    pub(super) fn open_dir(&mut self, depth: usize, key: PathBuf) {
        self.selected_dirs.truncate(depth);
        self.selected_dirs.push(key.clone());
        self.selected_file = None;
        self.scrolls.truncate(depth + 1);
        self.focus = depth;
        self.cursor = Some(key.clone());
        self.first_visible = None;
        self.opening = Some(key);
    }

    /// Show the file at `path`; when a column has it, the deeper ones go. Example: README.md of the
    /// root with root > docs open -> root alone; a file no column lists -> the columns stay.
    pub(super) fn open_file(&mut self, path: PathBuf, outline: &[OutlineNode]) {
        let (_, columns) = self.columns(outline);
        let at = columns
            .iter()
            .position(|nodes| nodes.iter().any(|node| node_path(node) == &path));
        if let Some(depth) = at {
            self.selected_dirs.truncate(depth);
            self.scrolls.truncate(depth + 1);
            self.focus = depth;
            self.cursor = Some(path.clone());
        }
        self.selected_file = Some(path);
    }

    /// Give the column at `depth` the keyboard and bring it on screen. Example: 1 with columns 3..6
    /// shown -> they start at 1.
    fn go_to(&mut self, depth: usize) {
        self.focus = depth;
        self.cursor = self.selected_dirs.get(depth).cloned();
        let Layout { first, visible, .. } = self.layout;
        if depth < first {
            self.first_visible = Some(depth);
        } else if depth >= first + visible {
            self.first_visible = Some((depth + 1).saturating_sub(visible));
        }
    }

    /// The column of the contents of folder `depth` of the path comes first, e.g. a click on `ps`.
    pub(super) fn show_from(&mut self, depth: usize) {
        self.go_to(depth);
        self.first_visible = Some(depth);
    }

    /// Up and Down move in the column, Left goes back to the folder it belongs to, Right and Enter
    /// open what the keys are on. Example: Right on the closed folder docs -> Open{docs}; on the open
    /// one -> into its column; Enter on a.md -> Show(a.md).
    fn key(&mut self, code: KeyCode, outline: &[OutlineNode]) -> Option<KeyRequest> {
        let (_, columns) = self.columns(outline);
        self.focus = self.focus.min(columns.len() - 1);
        let (depth, nodes) = (self.focus, columns[self.focus]);
        if code == KeyCode::Left {
            if let Some(parent) = depth.checked_sub(1) {
                self.go_to(parent);
            }
            return None;
        }
        let row = self.cursor_row(nodes)?;
        match code {
            KeyCode::Up => self.cursor = Some(node_path(&nodes[row.saturating_sub(1)]).clone()),
            KeyCode::Down => {
                let next = (row + 1).min(nodes.len() - 1);
                self.cursor = Some(node_path(&nodes[next]).clone());
            }
            KeyCode::Right | KeyCode::Enter => match &nodes[row] {
                OutlineNode::File { path, .. } => return Some(KeyRequest::Show(path.clone())),
                node if self.selected_dirs.get(depth) == Some(node_path(node)) => {
                    self.go_to(depth + 1);
                }
                node => {
                    return Some(KeyRequest::Open {
                        depth,
                        key: node_path(node).clone(),
                    });
                }
            },
            _ => {}
        }
        None
    }

    /// The wheel over the columns; false elsewhere. Example: down over the second one -> its rows
    /// move; sideways or with Shift -> the columns do.
    pub(super) fn wheel(&mut self, event: &MouseEvent) -> bool {
        let Layout {
            first,
            visible,
            total,
            width,
            bottom,
        } = self.layout;
        let offset = usize::from(event.column / (width + 1));
        if offset >= visible || event.row >= bottom {
            return false;
        }
        let shift = event.modifiers.contains(KeyModifiers::SHIFT);
        let (sideways, forward) = match event.kind {
            MouseEventKind::ScrollLeft => (true, false),
            MouseEventKind::ScrollRight => (true, true),
            MouseEventKind::ScrollUp => (shift, false),
            MouseEventKind::ScrollDown => (shift, true),
            _ => return false,
        };
        if sideways {
            let next = match forward {
                true => (first + 1).min(total - visible),
                false => first.saturating_sub(1),
            };
            self.first_visible = Some(next);
            // Until the next drawing, for several notches in one batch.
            self.layout.first = next;
        } else if let Some(scroll) = self.scrolls.get_mut(first + offset) {
            scroll.wheel(forward);
        }
        true
    }

    /// Place `total` columns on `size` and remember it. Example: 7 columns on 120 cells -> 4..7, 21
    /// cells each.
    fn place(&mut self, total: usize, size: (u16, u16)) -> Layout {
        let width = (size.0.saturating_sub(36) / 4).clamp(14, 24);
        let room = size.0.saturating_sub(PREVIEW_MIN) / (width + 1);
        let visible = usize::from(room.clamp(1, MOST_COLUMNS)).min(total);
        let last = total - visible;
        self.layout = Layout {
            first: self.first_visible.unwrap_or(last).min(last),
            visible,
            total,
            width,
            bottom: size.1.saturating_sub(1),
        };
        self.layout
    }
}

/// 同步 Dir 当前文件的 Markdown 工作台。
///
/// 适用场景：DocumentLoaded/DocumentSaved 到达后更新草稿基线。
pub(super) fn sync_directory_workbench(
    browser: &DirectoryBrowser,
    document: Option<&DocumentState>,
    workbenches: &mut MarkdownWorkbenches,
) -> bool {
    let Some(path) = browser.selected_file.as_ref() else {
        return false;
    };
    let target = MarkdownWorkbenchTarget::Document(path.clone());
    let Some(document) = document.filter(|document| document.path.as_ref() == Some(path)) else {
        return workbenches.remove_clean_target("directory", &target);
    };
    workbenches.sync(
        "directory".to_string(),
        target,
        &document.text,
        &document.saved_text,
        true,
        document.absolute_path.clone(),
        document.save_error.as_deref(),
    )
}

/// Draw the folder columns of the Dir page and the Markdown beside them. Example: a click on a
/// folder -> its contents in the next column.
pub(super) fn draw_directory_columns(
    language: AppLanguage,
    browser: &mut DirectoryBrowser,
    workbenches: &mut MarkdownWorkbenches,
    frame: &mut [RenderLine],
    size: (u16, u16),
    ws: WorkspaceId,
    view: DirectoryView<'_>,
    hit_regions: &mut Vec<HitRegion>,
    images: &local_image::LocalImageStore,
) {
    if browser.workspace != Some(ws) {
        *browser = DirectoryBrowser {
            workspace: Some(ws),
            ..DirectoryBrowser::default()
        };
    }
    let Some(workspace) = view.workspace else {
        let width = size.0.saturating_sub(2);
        set_base_text(frame, 0, 1, "Workspace unavailable", width);
        return;
    };
    let (open, columns) = browser.columns(&workspace.outline);
    let read = open.iter().any(|node| {
        browser.opening.as_ref() == Some(node_path(node))
            && matches!(
                node,
                OutlineNode::Root { expanded: true, .. } | OutlineNode::Dir { expanded: true, .. }
            )
    });
    if read && !view.refreshing {
        browser.opening = None;
    }
    let layout = browser.place(columns.len(), size);
    browser.focus = browser.focus.min(columns.len() - 1);
    browser
        .scrolls
        .resize_with(columns.len(), ColumnScroll::default);
    let step = layout.width + 1;
    for (offset, nodes) in columns[layout.first..]
        .iter()
        .take(layout.visible)
        .enumerate()
    {
        let x = offset as u16 * step;
        draw_column(
            language,
            frame,
            hit_regions,
            x,
            layout.first + offset,
            nodes,
            browser,
        );
    }
    let content_x = layout.visible as u16 * step;
    draw_path(frame, hit_regions, content_x - 1, &open, layout);
    draw_markdown_workbench(
        language,
        workbenches,
        "directory",
        frame,
        TuiRect {
            x: content_x,
            y: 0,
            width: size.0.saturating_sub(content_x),
            height: layout.bottom,
        },
        hit_regions,
        images,
    );
    // 切换期间旧工作台已主动移除；这里明确表达新文件仍在异步加载。
    if browser.selected_file.is_some() && !workbenches.items.contains_key("directory") {
        let palette = tui_markdown_palette();
        styled_overlay_text(
            frame,
            1,
            content_x.saturating_add(1),
            "Loading...",
            palette.muted,
            palette.background,
            false,
        );
    }
}

/// Draw where the columns are in the top row, `width` cells wide; a click on a folder shows its
/// contents first. The folders whose contents show are bright, `‹` and `›` at the ends say that there
/// are more columns. Without room the start goes, but never the first folder shown; a click on the "…"
/// goes one folder back. Example: 7 columns, the last 3 shown -> "‹ … › spec › ps › docs".
fn draw_path(
    frame: &mut [RenderLine],
    hit_regions: &mut Vec<HitRegion>,
    width: u16,
    open: &[&OutlineNode],
    layout: Layout,
) {
    const BACKGROUND: (u8, u8, u8) = (15, 23, 42);
    const MUTED: (u8, u8, u8) = (100, 116, 139);
    let blank = pad_display_text("", width);
    styled_overlay_text(frame, 0, 0, &blank, MUTED, BACKGROUND, false);
    let shown = layout.first..layout.first + layout.visible;
    let (left, right) = (shown.start > 0, shown.end < layout.total);
    let mut x: u16 = if left { 2 } else { 0 };
    let end = width - if right { 2 } else { 0 };
    for (there, at, sign) in [(left, 0, "‹"), (right, end + 1, "›")] {
        if there {
            styled_overlay_text(frame, 0, at, sign, (147, 197, 253), BACKGROUND, true);
        }
    }
    let labels: Vec<&str> = std::iter::once("Root")
        .chain(open.iter().map(|node| path_label(node)))
        .collect();
    let separator = display_width(PATH_SEPARATOR);
    let cells = |from: usize| {
        let names: usize = labels[from..]
            .iter()
            .map(|label| display_width(label))
            .sum();
        names + separator * (labels.len() - 1 - from) + if from > 0 { separator + 1 } else { 0 }
    };
    let room = usize::from(end.saturating_sub(x));
    let from = (0..labels.len())
        .find(|&from| cells(from) <= room)
        .unwrap_or(labels.len() - 1)
        .min(layout.first);
    // Write `text` in the room left and return where it stood.
    let mut write = |text: &str, color, bold| {
        let text = clip_text(text, end.saturating_sub(x));
        styled_overlay_text(frame, 0, x, &text, color, BACKGROUND, bold);
        let rect = TuiRect::new(x, 0, display_width(&text) as u16, 1);
        x += rect.width;
        rect
    };
    if from > 0 {
        hit_regions.push(HitRegion {
            rect: write("…", MUTED, false),
            left: Some(HitAction::ShowDirectoryFrom(from - 1)),
            right: None,
        });
        write(PATH_SEPARATOR, MUTED, false);
    }
    for (depth, label) in labels.iter().enumerate().skip(from) {
        let bright = shown.contains(&depth);
        let color = if bright { (147, 197, 253) } else { MUTED };
        let rect = write(label, color, bright);
        if rect.width == 0 {
            break;
        }
        hit_regions.push(HitRegion {
            rect,
            left: Some(HitAction::ShowDirectoryFrom(depth)),
            right: None,
        });
        if depth + 1 < labels.len() {
            write(PATH_SEPARATOR, MUTED, false);
        }
    }
}

/// Draw the column at `depth` with its left edge at `x`: folders with `>`, files, or one line that
/// there is nothing. Example: an empty folder -> "No Markdown here"; one just opened -> "Loading...".
fn draw_column(
    language: AppLanguage,
    frame: &mut [RenderLine],
    hit_regions: &mut Vec<HitRegion>,
    x: u16,
    depth: usize,
    nodes: &[OutlineNode],
    browser: &mut DirectoryBrowser,
) {
    let Layout { width, bottom, .. } = browser.layout;
    let separator_x = x + width;
    for y in 0..bottom {
        // The navigation can sit above a styled pane background, which covers base text.
        let (line, back) = ((71, 85, 105), (11, 16, 22));
        styled_overlay_text(frame, y, separator_x, "│", line, back, false);
    }
    let open = browser.open_row(depth, nodes);
    let focused = depth == browser.focus;
    let cursor = focused.then(|| browser.cursor_row(nodes)).flatten();
    let visible = usize::from(bottom.saturating_sub(1));
    let rows = browser.scrolls[depth].rows(nodes.len(), visible, cursor.or(open));
    let parent = depth
        .checked_sub(1)
        .and_then(|parent| Some((parent, browser.selected_dirs.get(parent)?.clone())));
    if nodes.is_empty() {
        let loading = parent
            .as_ref()
            .is_some_and(|(_, key)| browser.opening.as_ref() == Some(key));
        let text = i18n::text(
            language,
            if loading {
                "Loading..."
            } else {
                "No Markdown here"
            },
        );
        let (color, back) = ((100, 116, 139), (11, 16, 22));
        styled_overlay_text(frame, 1, x, &clip_text(text, width), color, back, false);
    }
    for (y, row) in (1..).zip(rows.clone()) {
        let node = &nodes[row];
        let (label, action, menu) = match node {
            OutlineNode::Root { key, label, .. } | OutlineNode::Dir { key, label, .. } => (
                format!("{label} >"),
                HitAction::SelectDirectory {
                    depth,
                    key: key.clone(),
                },
                Some(HitAction::DirectoryActions {
                    depth,
                    key: key.clone(),
                }),
            ),
            OutlineNode::File { path, label } => (
                label.clone(),
                HitAction::OpenDirectoryMarkdown(path.clone()),
                None,
            ),
        };
        let is_open = open == Some(row);
        let back = match (is_open, cursor == Some(row)) {
            (true, _) if focused => (37, 99, 235),
            (true, _) => (30, 58, 118),
            (false, true) => (51, 65, 85),
            (false, false) => (11, 16, 22),
        };
        let color = if is_open {
            (255, 255, 255)
        } else {
            (203, 213, 225)
        };
        let text = pad_display_text(&label, width);
        styled_overlay_text(frame, y, x, &text, color, back, is_open);
        hit_regions.push(HitRegion {
            rect: TuiRect::new(x, y, width, 1),
            left: Some(action),
            right: menu,
        });
    }
    draw_scroll_marks(frame, separator_x, 1, &rows, nodes.len());
    // Below the rows a right click is one on the folder whose contents these are.
    let below = 1 + rows.len() as u16;
    if let Some((depth, key)) = parent
        && below < bottom
    {
        hit_regions.push(HitRegion {
            rect: TuiRect::new(x, below, width, bottom - below),
            left: None,
            right: Some(HitAction::DirectoryActions { depth, key }),
        });
    }
}

impl TuiState {
    /// Keys of the Dir page while no editor or chart takes them: Esc leaves, the arrows and Enter
    /// move through the columns. Example: Right on docs -> its files, the keys on the first one.
    pub(super) fn directory_key(&mut self, key: KeyEvent, app: &mut WorkspaceApp) {
        if key.code == KeyCode::Esc {
            app.set_tui_page(Page::Agents);
            self.dirty = true;
            return;
        }
        let moves = matches!(
            key.code,
            KeyCode::Up | KeyCode::Down | KeyCode::Left | KeyCode::Right | KeyCode::Enter
        );
        let Some(workspace) = app.ctl.current_workspace() else {
            return;
        };
        if !moves || !key.modifiers.is_empty() {
            return;
        }
        match self.directory_browser.key(key.code, &workspace.outline) {
            Some(KeyRequest::Open { depth, key }) => {
                let action = HitAction::SelectDirectory {
                    depth,
                    key: key.clone(),
                };
                self.apply_hit_action(action, 0, 0, app);
                // An unsaved text asks first; then the folder is not open yet.
                if self.directory_browser.selected_dirs.get(depth) == Some(&key) {
                    self.directory_browser.focus = depth + 1;
                    self.directory_browser.cursor = None;
                }
            }
            Some(KeyRequest::Show(path)) => {
                self.apply_hit_action(HitAction::OpenDirectoryMarkdown(path), 0, 0, app);
            }
            None => {}
        }
        self.dirty = true;
    }
}

#[cfg(test)]
#[path = "directory_columns_test.rs"]
mod tests;
