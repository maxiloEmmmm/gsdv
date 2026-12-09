//! Terminal workspace directory picker and its column navigation.

use super::*;

#[path = "directory_picker/entries.rs"]
mod entries;
pub(in crate::workspace::app) use entries::{EntryKind, Event, Owner};
use entries::{create_form, list};
pub(super) use entries::{entry_name, spawn_create};

/// One folder in a picker column, e.g. a Home root or a child named src.
#[derive(Debug, Clone)]
struct Entry {
    /// What the picker draws.
    label: String,
    /// Absolute path used for listing and confirmation.
    path: PathBuf,
}

impl Entry {
    /// Build a folder row from its path, e.g. /work/src → src.
    fn folder(path: PathBuf) -> Self {
        let label = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        Self { label, path }
    }
}

/// One level of a selected path. An absent listing is still loading.
#[derive(Debug, Clone, Default)]
struct Column {
    /// Directory entries and their labels.
    entries: Option<Vec<Entry>>,
    /// Selected row if this level has been opened.
    selected: Option<usize>,
    /// First visible row.
    scroll: usize,
    /// Read failure for this column.
    error: Option<String>,
}

impl Column {
    /// Keep a selected row in view, e.g. row 25 in ten rows scrolls to at least 16.
    fn show_row(&mut self, row: usize, visible: usize) {
        self.scroll = self
            .scroll
            .min(row)
            .max((row + 1).saturating_sub(visible.max(1)));
    }
}

/// Picker modal state, e.g. Home → repos → gsdv.
#[derive(Debug, Clone)]
pub(super) struct Picker {
    /// Columns from roots to the current folder's contents.
    columns: Vec<Column>,
    /// Column receiving Up/Down navigation.
    focus: usize,
    /// First visible column after scrolling; selecting a folder resumes following the path.
    first_visible: Option<usize>,
    /// Changes every time a directory listing is issued.
    request: u64,
    /// Folder to select after reloading a newly modified parent.
    reveal: Option<PathBuf>,
    /// Failure from creating a child folder.
    error: Option<String>,
}

/// Footer buttons and visible column bounds used for both drawing and pointer hit tests.
struct Layout {
    /// Picker surface.
    area: TuiRect,
    /// First drawn column.
    first: usize,
    /// Count of visible columns in the current window.
    visible: usize,
    /// Width of each navigation column, including its separator.
    column_width: u16,
    /// Start of the button row.
    buttons: u16,
    /// Horizontal position of the New folder button.
    new_folder: u16,
    /// Horizontal position of the Open button.
    open: u16,
}

impl Picker {
    /// Make useful entry points, e.g. Home, the current workspace and its filesystem root.
    fn new(app: &WorkspaceApp) -> Self {
        let tr = |text| i18n::text(app.common.app_language, text);
        let workspace = app
            .current_workspace()
            .map(|workspace| workspace.path.clone());
        let home = gsdv_core::home::home_dir();
        let anchor = workspace.as_deref().or(home.as_deref());
        let root = anchor
            .and_then(|path| path.ancestors().last())
            .map(Path::to_path_buf);
        let entries = [
            (tr("Home Root"), home),
            (tr("Workspace Root"), workspace),
            (tr("File system"), root),
        ]
        .into_iter()
        .filter_map(|(label, path)| {
            Some(Entry {
                label: label.into(),
                path: path?,
            })
        })
        .collect();
        Self {
            columns: vec![Column {
                entries: Some(entries),
                ..Column::default()
            }],
            focus: 0,
            first_visible: None,
            request: 0,
            reveal: None,
            error: None,
        }
    }

    /// Get a folder by column and row, e.g. column zero's Home path.
    fn entry(&self, column: usize, row: usize) -> Option<&Entry> {
        self.columns.get(column)?.entries.as_ref()?.get(row)
    }

    /// Resolve the highlighted row of a column, e.g. Root → Home.
    fn selected_in(&self, column: usize) -> Option<&Path> {
        Some(
            &self
                .entry(column, self.columns.get(column)?.selected?)?
                .path,
        )
    }

    /// Resolve the directory whose children fill a column, e.g. the column showing src lists the repo.
    fn column_directory(&self, column: usize) -> Option<&Path> {
        self.selected_in(column.checked_sub(1)?)
    }

    /// Open the focused row, or the directory itself if its contents column is empty.
    fn selected(&self) -> Option<&Path> {
        self.selected_in(self.focus)
            .or_else(|| self.column_directory(self.focus))
    }

    /// Calculate centered navigation bounds, keeping the newest columns visible after a resize.
    fn layout(&self, size: (u16, u16), language: AppLanguage) -> Layout {
        let width = size.0.saturating_sub(4).min(112);
        let height = size.1.saturating_sub(4).min(26);
        let x = size.0.saturating_sub(width) / 2;
        let y = size.1.saturating_sub(height) / 2;
        let columns =
            usize::from((width.saturating_sub(2) / 18).clamp(1, 5)).min(self.columns.len());
        let open_width = display_width(i18n::text(language, "Open workspace")) as u16;
        let folder_width = display_width(i18n::text(language, "New folder")) as u16;
        let last_first = self.columns.len() - columns;
        Layout {
            area: TuiRect::new(x, y, width, height),
            first: self.first_visible.unwrap_or(self.focus).min(last_first),
            visible: columns,
            column_width: width.saturating_sub(2) / columns as u16,
            buttons: y + height - 2,
            new_folder: x + width - open_width - folder_width - 5,
            open: x + width - open_width - 2,
        }
    }

    /// Select one entry and replace its right-hand descendants. Example: repos shows its folders.
    fn select(&mut self, column: usize, row: usize) -> Option<(u64, PathBuf)> {
        let path = self.entry(column, row)?.path.clone();
        self.columns.truncate(column + 1);
        self.columns[column].selected = Some(row);
        self.columns.push(Column::default());
        self.focus = column;
        self.first_visible = None;
        self.error = None;
        self.reveal = None;
        self.request += 1;
        Some((self.request, path))
    }

    /// Install only the most recent listing. Example: a late response for another folder is ignored.
    fn listed(
        &mut self,
        request: u64,
        result: Result<Vec<PathBuf>, String>,
    ) -> Option<(u64, PathBuf)> {
        if request != self.request {
            return None;
        }
        let column = self.columns.last_mut()?;
        match result {
            Ok(paths) => {
                let reveal = self
                    .reveal
                    .take()
                    .and_then(|wanted| paths.iter().position(|path| *path == wanted));
                column.entries = Some(paths.into_iter().map(Entry::folder).collect());
                if let Some(row) = reveal {
                    let index = self.columns.len() - 1;
                    self.columns[index].scroll = row;
                    return self.select(index, row);
                }
            }
            Err(error) => column.error = Some(error),
        }
        None
    }

    /// Show a newly created sibling in its original column, e.g. src and docs under the repo.
    fn folder_created(
        &mut self,
        column: usize,
        path: PathBuf,
        visible_rows: usize,
    ) -> Option<(u64, PathBuf)> {
        let parent = path.parent()?;
        if self.column_directory(column) != Some(parent) {
            return None;
        }
        let focused = self.focus.max(1) == column;
        let col = self.columns.get_mut(column)?;
        let Some(entries) = &mut col.entries else {
            // The pending listing may have started before the directory existed.
            let parent = parent.to_owned();
            self.request += 1;
            self.reveal = focused.then_some(path);
            return Some((self.request, parent));
        };
        let row = match entries.binary_search_by(|entry| entry.path.cmp(&path)) {
            Ok(row) => row,
            Err(row) => {
                entries.insert(row, Entry::folder(path));
                if let Some(index) = &mut col.selected
                    && *index >= row
                {
                    *index += 1;
                }
                row
            }
        };
        if focused {
            col.show_row(row, visible_rows);
            self.select(column, row)
        } else {
            None
        }
    }

    /// Display the folder columns and the selected path, e.g. an empty folder remains selectable.
    pub(super) fn draw(&self, frame: &mut [RenderLine], size: (u16, u16), language: AppLanguage) {
        let tr = |name| i18n::text(language, name);
        let layout = self.layout(size, language);
        let a = layout.area;
        draw_box(frame, a.x, a.y, a.width, a.height, tr("New Workspace"));
        let top = a.y + 1;
        let rows = usize::from(a.height - 5);
        for (index, column) in self
            .columns
            .iter()
            .enumerate()
            .skip(layout.first)
            .take(layout.visible)
        {
            let x = a.x + 1 + (index - layout.first) as u16 * layout.column_width;
            let title = if index == 0 { tr("Root") } else { tr("Folder") };
            crate::render::draw_column_chrome(
                &mut frame[usize::from(top)..],
                x,
                layout.column_width - 1,
                a.height - 4,
                title,
            );
            if index == self.focus {
                let heading = pad_display_text(&format!("▸ {title}"), layout.column_width - 1);
                styled_overlay_text(
                    frame,
                    top,
                    x,
                    &heading,
                    (255, 255, 255),
                    (37, 99, 235),
                    true,
                );
            }
            if let Some(entries) = &column.entries {
                let width = layout.column_width - 1;
                for (row, entry) in entries.iter().enumerate().skip(column.scroll).take(rows) {
                    let selected = column.selected == Some(row);
                    let label = format!("{} ›", clip_text(&entry.label, width.saturating_sub(2)));
                    styled_overlay_text(
                        frame,
                        top + 1 + (row - column.scroll) as u16,
                        x,
                        &pad_display_text(&label, width),
                        (230, 237, 243),
                        if selected && index == self.focus {
                            (37, 99, 235)
                        } else if selected {
                            (36, 55, 75)
                        } else {
                            (17, 25, 35)
                        },
                        selected,
                    );
                }
            } else {
                let caption = column.error.as_deref().unwrap_or_else(|| tr("Loading..."));
                overlay_text(
                    frame,
                    top + 1,
                    x,
                    &clip_text(caption, layout.column_width - 1),
                );
            }
        }
        let path = self.selected().map(Path::to_string_lossy);
        let caption = self.error.as_deref().or(path.as_deref()).unwrap_or("");
        overlay_text(
            frame,
            layout.buttons - 1,
            a.x + 2,
            &clip_text(caption, a.width - 4),
        );
        if self.selected().is_some() {
            for (x, label) in [
                (layout.new_folder, tr("New folder")),
                (layout.open, tr("Open workspace")),
            ] {
                styled_overlay_text(
                    frame,
                    layout.buttons,
                    x,
                    label,
                    (230, 237, 243),
                    (31, 75, 120),
                    true,
                );
            }
        }
    }
}

impl TuiState {
    /// Open the picker with its first root selected, e.g. Home shows its folders immediately.
    pub(super) fn open_workspace_picker(&mut self, app: &mut WorkspaceApp) {
        let mut picker = Picker::new(app);
        let listing = picker.select(0, 0);
        app.open_tui_layer(TuiLayer::DirectoryPicker(picker));
        if let Some((id, _)) = app.tui_input_layer()
            && let Some((request, path)) = listing
        {
            list(app, id, request, path);
        }
        self.dirty = true;
    }

    /// Add directory-specific items to the right-click modal. Example: docs → New markdown.
    pub(super) fn open_directory_actions(
        &mut self,
        depth: usize,
        key: PathBuf,
        app: &mut WorkspaceApp,
    ) {
        let Some(workspace) = app.current_workspace() else {
            return;
        };
        let parent = gsdv_core::workspace::controller::filesystem::home_outline_key_watch_dir(&key)
            .unwrap_or_else(|| workspace.path.join(&key));
        let owner = Owner::Browser {
            workspace: workspace.path.clone(),
            key,
            depth,
        };
        let items = [
            ("New markdown", EntryKind::Markdown),
            ("New folder", EntryKind::Folder),
        ]
        .into_iter()
        .map(|(label, kind)| MenuItem {
            label: i18n::text(app.common.app_language, label).into(),
            action: Some(MenuAction::Form(create_form(
                parent.clone(),
                owner.clone(),
                kind,
                app,
            ))),
        })
        .collect();
        self.open_quick_actions(app, items);
    }

    /// Consume picker input while it is topmost. Example: click a folder to load its next column.
    pub(super) fn directory_picker_input(&mut self, event: TerminalEvent, app: &mut WorkspaceApp) {
        if let TerminalEvent::Mouse(mouse) = &event
            && mouse.kind == MouseEventKind::Down(MouseButton::Right)
        {
            self.handle_mouse(*mouse, app);
            return;
        }
        let language = app.common.app_language;
        let Some((id, _)) = app.tui_input_layer() else {
            return;
        };
        let Some(TuiLayer::DirectoryPicker(picker)) = app.tui_layer_mut(id) else {
            return;
        };
        if matches!(&event, TerminalEvent::Key(key)
            if key.code == KeyCode::Esc && key.kind == KeyEventKind::Press)
        {
            app.close_tui_layer();
            self.dirty = true;
            return;
        }
        if self.size.0 < TUI_MIN_WIDTH || self.size.1 < TUI_MIN_HEIGHT {
            return;
        }
        let layout = picker.layout(self.size, language);
        let area = layout.area;
        let mut open = false;
        let mut new_folder = false;
        let choice = match event {
            TerminalEvent::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                KeyCode::Char('n') if key.modifiers == KeyModifiers::CONTROL => {
                    new_folder = true;
                    None
                }
                KeyCode::Enter => {
                    open = true;
                    None
                }
                KeyCode::Left => picker
                    .focus
                    .checked_sub(1)
                    .and_then(|parent| picker.columns[parent].selected.map(|row| (parent, row))),
                KeyCode::Right => {
                    let next = (picker.focus + 1).min(picker.columns.len() - 1);
                    picker.focus = next;
                    picker.first_visible = None;
                    if picker.columns[next]
                        .entries
                        .as_ref()
                        .is_some_and(|entries| !entries.is_empty())
                    {
                        picker.columns[next].selected.is_none().then_some((next, 0))
                    } else {
                        None
                    }
                }
                KeyCode::Up | KeyCode::Down => {
                    let col = &mut picker.columns[picker.focus];
                    col.entries
                        .as_ref()
                        .map(Vec::len)
                        .filter(|&count| count > 0)
                        .map(|count| {
                            let row = col.selected.map_or(0, |row| {
                                if key.code == KeyCode::Up {
                                    row.saturating_sub(1)
                                } else {
                                    (row + 1).min(count - 1)
                                }
                            });
                            let shown = usize::from(area.height - 5);
                            col.show_row(row, shown);
                            (picker.focus, row)
                        })
                }
                _ => None,
            },
            TerminalEvent::Mouse(mouse) if area.contains(mouse.column, mouse.row) => {
                let shift = mouse.modifiers.contains(KeyModifiers::SHIFT);
                let horizontal = match mouse.kind {
                    MouseEventKind::ScrollLeft => Some(false),
                    MouseEventKind::ScrollRight => Some(true),
                    MouseEventKind::ScrollUp if shift => Some(false),
                    MouseEventKind::ScrollDown if shift => Some(true),
                    _ => None,
                };
                if let Some(right) = horizontal {
                    let last = picker.columns.len() - layout.visible;
                    picker.first_visible = Some(if right {
                        (layout.first + 1).min(last)
                    } else {
                        layout.first.saturating_sub(1)
                    });
                    self.dirty = true;
                    return;
                }
                let left = mouse.kind == MouseEventKind::Down(MouseButton::Left);
                if left && mouse.row == layout.buttons {
                    open = (layout.open..area.right() - 1).contains(&mouse.column);
                    new_folder = (layout.new_folder..layout.open - 1).contains(&mouse.column);
                }
                if (area.y + 1..layout.buttons - 1).contains(&mouse.row) && mouse.column > area.x {
                    let offset = usize::from((mouse.column - area.x - 1) / layout.column_width);
                    let column = layout.first + offset;
                    if offset < layout.visible
                        && let Some(col) = picker.columns.get_mut(column)
                    {
                        match mouse.kind {
                            MouseEventKind::ScrollUp => {
                                col.scroll = col.scroll.saturating_sub(3);
                                None
                            }
                            MouseEventKind::ScrollDown => {
                                if let Some(entries) = &col.entries {
                                    col.scroll = (col.scroll + 3).min(
                                        entries.len().saturating_sub(usize::from(area.height - 5)),
                                    );
                                }
                                None
                            }
                            MouseEventKind::Down(MouseButton::Left) => {
                                picker.focus = column;
                                mouse
                                    .row
                                    .checked_sub(area.y + 2)
                                    .map(|row| (column, col.scroll + usize::from(row)))
                            }
                            _ => None,
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some((column, row)) = choice
            && let Some((request, path)) = picker.select(column, row)
        {
            list(app, id, request, path);
        } else if open && let Some(path) = picker.selected().map(Path::to_path_buf) {
            app.close_tui_layer();
            self.apply_hit_action(HitAction::UseWorkspaceDirectory(path), 0, 0, app);
        } else if new_folder
            && let Some(path) = picker
                .column_directory(picker.focus.max(1))
                .map(Path::to_path_buf)
        {
            let column = picker.focus.max(1);
            app.open_tui_layer(TuiLayer::Form(create_form(
                path,
                Owner::Picker { id, column },
                EntryKind::Folder,
                app,
            )));
        }
        self.dirty = true;
    }

    /// Consume a background listing or creation result, e.g. create a folder and select it in the next column.
    pub(super) fn directory_event(&mut self, event: Event, app: &mut WorkspaceApp) {
        let language = app.common.app_language;
        match event {
            Event::Listed {
                id,
                request,
                result,
            } => {
                if let Some(TuiLayer::DirectoryPicker(picker)) = app.tui_layer_mut(id)
                    && let Some((request, path)) = picker.listed(request, result)
                {
                    list(app, id, request, path);
                }
            }
            Event::Created {
                owner: Owner::Picker { id, column },
                result,
                ..
            } => {
                let Some(TuiLayer::DirectoryPicker(picker)) = app.tui_layer_mut(id) else {
                    return;
                };
                match result {
                    Ok(path) => {
                        let layout = picker.layout(self.size, language);
                        let rows = usize::from(layout.area.height.saturating_sub(5));
                        if let Some((request, path)) = picker.folder_created(column, path, rows) {
                            list(app, id, request, path);
                        }
                    }
                    Err(error) => picker.error = Some(error),
                }
            }
            Event::Created {
                owner:
                    Owner::Browser {
                        workspace,
                        key,
                        depth,
                    },
                kind,
                result,
            } => {
                let Some(index) = app
                    .common
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| &slot.data)
                    .position(|ws| ws.path == workspace)
                else {
                    return;
                };
                match result {
                    Ok(absolute) => {
                        app.queue_app_event(AppEvent::TuiAction(
                            TuiAppAction::ExpandOutlineDirectory {
                                index,
                                key: key.clone(),
                            },
                        ));
                        if app.active_workspace() == index
                            && app.tui_page() == TuiMainView::Directory
                        {
                            let browser = &mut self.directory_browser;
                            browser.selected_dirs.truncate(depth);
                            browser.selected_dirs.push(key);
                            if kind == EntryKind::Markdown {
                                let path = absolute
                                    .strip_prefix(&workspace)
                                    .unwrap_or(&absolute)
                                    .to_path_buf();
                                self.apply_hit_action(
                                    HitAction::OpenDirectoryMarkdown(path),
                                    0,
                                    0,
                                    app,
                                );
                            }
                        }
                    }
                    Err(error) if app.active_workspace() == index => {
                        app.open_tui_layer(TuiLayer::Confirm(termframe::widgets::Confirm::new(
                            error,
                            TuiAppAction::Acknowledge,
                        )));
                    }
                    Err(_) => {}
                }
            }
        }
        self.dirty = true;
    }
}
