//! Terminal-native quick actions and their stacked child panels.
use super::*;

#[path = "quick_actions/icons.rs"]
pub(super) mod icons;

/// An existing workspace or context-menu action, e.g. Open Directory or Restart agent.
#[derive(Clone, Debug)]
enum Action {
    /// Route through the standard workspace hit action.
    Hit(HitAction),
    /// Reuse an Agent or pane menu action, including its submenus and forms.
    Menu(MenuAction),
}

/// A labeled, clickable character tile, e.g. the split-window glyph toggles the rail.
#[derive(Clone, Debug)]
struct Tile {
    /// Short translatable caption.
    label: String,
    /// Two rows of terminal art, at most three columns wide.
    icon: icons::Icon,
    /// Existing workspace operation; Back simply uncovers the underlying modal.
    action: Option<Action>,
}

/// Current context and common shortcuts, retaining focus while the terminal resizes.
#[derive(Clone, Debug)]
pub(super) struct QuickActions {
    /// Panel title, e.g. Quick actions or Restart agent.
    title: String,
    /// Context actions first, followed by shared shortcuts.
    tiles: Vec<Tile>,
    /// Index of the first footer shortcut.
    footer: usize,
    /// Keyboard selection.
    selected: usize,
}

/// Cell geometry shared by keyboard navigation, drawing and mouse input.
struct Grid {
    /// Centered frame.
    area: TuiRect,
    /// Number of logical columns used by keyboard navigation.
    columns: usize,
    /// Visible tile indexes and their rectangles.
    cells: Vec<(usize, TuiRect)>,
    /// Horizontal separator above the footer, when visible.
    divider: Option<u16>,
}

impl QuickActions {
    /// Build actions for the current route, e.g. a single-workspace NMK graph omits the hidden rail.
    fn new(app: &WorkspaceApp, state: &TuiState, items: Vec<MenuItem>) -> Self {
        let tr = |key| i18n::text(app.ctl.app_language, key);
        let mut palette = Self::from_menu(tr("Quick actions").into(), items);
        let covered = app.ctl.top_input_layer().is_some();
        let agents = app.tui_page() == Page::Agents;
        if covered {
            palette.add(tr("Back"), icons::BACK, None);
        } else {
            // Back leaves an auxiliary page, and the NMK view for the Agent list.
            let leave = match app.ctl.current_workspace() {
                Some(ws) if agents && ws.nmk_settings.mode.is_nmk() => Some(HitAction::SetNmkMode(
                    ws.path.clone(),
                    ws.nmk_settings.mode.toggled(),
                )),
                _ => (!agents).then_some(HitAction::ExitAuxiliaryView),
            };
            if let Some(leave) = leave {
                palette.add(tr("Back"), icons::BACK, Some(leave));
            }
            if agents {
                palette.add(tr("Focus"), icons::FOCUS, Some(HitAction::ToggleSpotlight));
            }
            if state.nmk.terminal_selected(app) {
                palette.add(tr("Close"), icons::CLOSE, Some(HitAction::CloseNmkTerminal));
            }
            if let Some(ws) = app.ctl.current_workspace() {
                if !ws.nmk_settings.mode.is_nmk() {
                    palette.add(
                        "N:M:K",
                        icons::NMK,
                        Some(HitAction::SetNmkMode(
                            ws.path.clone(),
                            ws.nmk_settings.mode.toggled(),
                        )),
                    );
                }
                palette.add(tr("Refresh"), icons::REFRESH, Some(HitAction::RefreshFiles));
            }
        }
        palette.footer = palette.tiles.len();
        if !covered && agents && TuiState::workspace_sidebar_available(app) {
            let label = if state.sidebar_collapsed {
                tr("Expand sidebar")
            } else {
                tr("Collapse sidebar")
            };
            palette.add(label, icons::SIDEBAR, Some(HitAction::ToggleSidebar));
        }
        if !covered {
            for (page, label, icon, action) in [
                (
                    Page::Directory,
                    "Dir",
                    icons::DIRECTORY,
                    HitAction::OpenDirectory,
                ),
                (
                    Page::Workflow,
                    "Workflow",
                    icons::WORKFLOW,
                    HitAction::OpenWorkflow,
                ),
                (
                    Page::Terminal,
                    "Terminal",
                    icons::TERMINAL,
                    HitAction::OpenWorkspaceTerminal,
                ),
                (
                    Page::Helix,
                    "Helix",
                    icons::HELIX,
                    HitAction::OpenWorkspaceHelix,
                ),
            ] {
                if app.tui_page() != page {
                    palette.add(tr(label), icon, Some(action));
                }
            }
        }
        palette.add(
            tr("New workspace"),
            icons::ADD_WORKSPACE,
            Some(HitAction::NewWorkspace),
        );
        palette.add(
            tr("Settings"),
            icons::SETTINGS,
            Some(HitAction::OpenSettings),
        );
        // Opens the editable list: `× reply` removes one, the last tile adds one.
        palette.tiles.push(Tile {
            label: tr("Quick replies").into(),
            icon: icons::QUICK_REPLY,
            action: Some(Action::Menu(MenuAction::Submenu {
                icon: icons::QUICK_REPLY,
                items: quick_replies::settings_items(app),
            })),
        });
        palette.add(tr("Pomodoro"), icons::TIMER, Some(HitAction::PomodoroMenu));
        palette
    }

    /// Turn existing menu entries into tiles, e.g. Layout opens another palette.
    fn from_menu(title: String, items: Vec<MenuItem>) -> Self {
        let tiles: Vec<_> = items
            .into_iter()
            .filter_map(|item| {
                let action = item.action?;
                let icon = icons::for_menu(&action);
                Some(Tile {
                    label: item.label,
                    icon,
                    action: Some(Action::Menu(action)),
                })
            })
            .collect();
        Self {
            title,
            footer: tiles.len(),
            tiles,
            selected: 0,
        }
    }

    /// Add a workspace action, e.g. Terminal is available from the directory browser.
    fn add(&mut self, label: &str, icon: icons::Icon, action: Option<HitAction>) {
        self.tiles.push(Tile {
            label: label.into(),
            icon,
            action: action.map(Action::Hit),
        });
    }

    /// Find a tile's logical row and column, e.g. the first footer tile begins a new row.
    fn tile_position(&self, index: usize, columns: usize) -> (usize, usize) {
        if index < self.footer {
            (index / columns, index % columns)
        } else {
            let offset = index - self.footer;
            (
                self.footer.div_ceil(columns) + offset / columns,
                offset % columns,
            )
        }
    }

    /// Fit the grid and keep the selection visible, e.g. on a 12-line terminal.
    fn layout(&self, (w, h): (u16, u16)) -> Grid {
        let available_width = w.saturating_sub(4);
        let columns = usize::from((available_width / 22).clamp(1, 5))
            .min(self.footer.max(self.tiles.len() - self.footer).max(1));
        let tile_width = (available_width / columns as u16).min(24);
        let body_rows = self.footer.div_ceil(columns);
        let rows = (body_rows + (self.tiles.len() - self.footer).div_ceil(columns)).max(1);
        let separated = self.footer > 0 && self.footer < self.tiles.len();
        let available_rows = usize::from(h.saturating_sub(2 + u16::from(separated))).max(1);
        let shown_rows = rows.min(available_rows);
        let tile_height = (available_rows / shown_rows).min(4) as u16;
        let (selected_row, _) = self.tile_position(self.selected, columns);
        let first_row = selected_row.saturating_sub(shown_rows - 1);
        let last_row = first_row + shown_rows;
        let divider_visible = separated && first_row < body_rows && body_rows < last_row;
        let width = columns as u16 * tile_width + 2;
        let height = shown_rows as u16 * tile_height + 2 + u16::from(divider_visible);
        let area = TuiRect::new(
            w.saturating_sub(width) / 2,
            h.saturating_sub(height) / 2,
            width,
            height,
        );
        let divider =
            divider_visible.then(|| area.y + 1 + (body_rows - first_row) as u16 * tile_height);
        let cells = (0..self.tiles.len())
            .filter_map(|index| {
                let (row, column) = self.tile_position(index, columns);
                (first_row..last_row).contains(&row).then(|| {
                    let y = area.y + 1 + (row - first_row) as u16 * tile_height;
                    let y = y + u16::from(divider_visible && row >= body_rows);
                    let x = area.x + 1 + column as u16 * tile_width;
                    (index, TuiRect::new(x, y, tile_width, tile_height))
                })
            })
            .collect();
        Grid {
            area,
            columns,
            cells,
            divider,
        }
    }

    /// Draw native icons and short captions, e.g. the focused tile has a blue background.
    pub(super) fn draw(&self, frame: &mut [RenderLine], size: (u16, u16)) {
        let grid = self.layout(size);
        let a = grid.area;
        draw_box(frame, a.x, a.y, a.width, a.height, &self.title);
        if let Some(divider) = grid.divider {
            overlay_text(
                frame,
                divider,
                a.x,
                &format!("├{}┤", "─".repeat(usize::from(a.width - 2))),
            );
        }
        for &(i, rect) in &grid.cells {
            let tile = &self.tiles[i];
            let selected = self.selected == i;
            let bg = if selected {
                (31, 75, 120)
            } else {
                (24, 33, 43)
            };
            let disabled = matches!(
                tile.action,
                Some(Action::Menu(MenuAction::Unavailable { .. }))
            );
            let ink = if disabled {
                (100, 116, 139)
            } else if i < self.footer {
                (103, 215, 231)
            } else {
                (179, 177, 240)
            };
            termframe::frame::fill(frame, rect, termframe::Style::new().bg(bg));
            let text = |frame: &mut [RenderLine], y, raw: &str, color| {
                let line = clip_text(raw, rect.width);
                let x = rect.x + (rect.width - display_width(&line) as u16) / 2;
                styled_overlay_text(frame, y, x, &line, color, bg, selected);
            };
            if rect.height >= 3 {
                for (row, line) in tile.icon.iter().enumerate() {
                    text(frame, rect.y + row as u16, line, ink);
                }
            }
            let label = &tile.label;
            text(
                frame,
                rect.y + rect.height.saturating_sub(1).min(2),
                label,
                if disabled {
                    (100, 116, 139)
                } else {
                    (230, 237, 243)
                },
            );
        }
    }

    /// Move across logical rows, e.g. Down reveals the next row in a short terminal.
    fn move_key(&mut self, key: KeyCode, size: (u16, u16)) {
        let count = self.tiles.len();
        if count == 0 {
            return;
        }
        match key {
            KeyCode::Tab | KeyCode::Right => self.selected = (self.selected + 1) % count,
            KeyCode::BackTab | KeyCode::Left => self.selected = (self.selected + count - 1) % count,
            KeyCode::Up | KeyCode::Down => {
                let columns = self.layout(size).columns;
                let (row, column) = self.tile_position(self.selected, columns);
                let next = (0..count)
                    .map(|i| (i, self.tile_position(i, columns)))
                    .filter(|(_, (target_row, _))| {
                        if key == KeyCode::Up {
                            *target_row < row
                        } else {
                            *target_row > row
                        }
                    })
                    .min_by_key(|(_, (y, x))| (row.abs_diff(*y), column.abs_diff(*x)));
                if let Some((i, _)) = next {
                    self.selected = i;
                }
            }
            _ => {}
        }
    }
}

impl TuiState {
    /// Open a palette above the active surface, e.g. a blank right click inside Helix.
    pub(super) fn open_quick_actions(&mut self, app: &mut WorkspaceApp, items: Vec<MenuItem>) {
        app.open_tui_layer(TuiLayer::Quick(QuickActions::new(app, self, items)));
        self.dirty = true;
    }

    /// Route a click or key to the front palette, e.g. Esc closes only that instance.
    pub(super) fn quick_input(&mut self, event: TerminalEvent, app: &mut WorkspaceApp) {
        let Some((id, _)) = app.ctl.top_input_layer() else {
            return;
        };
        let Some(TuiLayer::Quick(palette)) = app.tui_layer_mut(id) else {
            return;
        };
        let index = match event {
            TerminalEvent::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                KeyCode::Esc if key.kind == KeyEventKind::Press => {
                    app.close_tui_layer();
                    self.dirty = true;
                    return;
                }
                KeyCode::Enter | KeyCode::Char(' ') if key.kind == KeyEventKind::Press => {
                    palette.selected
                }
                code => {
                    palette.move_key(code, self.size);
                    self.dirty = true;
                    return;
                }
            },
            TerminalEvent::Mouse(event) => match event.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    let grid = palette.layout(self.size);
                    let Some((index, _)) = grid
                        .cells
                        .iter()
                        .find(|(_, rect)| rect.contains(event.column, event.row))
                    else {
                        if !grid.area.contains(event.column, event.row) {
                            app.close_tui_layer();
                            self.dirty = true;
                        }
                        return;
                    };
                    *index
                }
                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                    let key = if event.kind == MouseEventKind::ScrollUp {
                        KeyCode::Up
                    } else {
                        KeyCode::Down
                    };
                    palette.move_key(key, self.size);
                    self.dirty = true;
                    return;
                }
                _ => return,
            },
            _ => return,
        };
        palette.selected = index;
        if let Some(tile) = palette.tiles.get(index).cloned() {
            self.apply_quick_tile(tile, app);
        }
        self.dirty = true;
    }

    /// Stack submenus and dialogs, or execute an action and dismiss its palette chain.
    /// Example: Restart agent -> Resume session -> confirmation.
    fn apply_quick_tile(&mut self, tile: Tile, app: &mut WorkspaceApp) {
        match tile.action {
            Some(Action::Menu(MenuAction::Submenu { items, .. })) => {
                app.open_tui_layer(TuiLayer::Quick(QuickActions::from_menu(tile.label, items)));
            }
            // A disabled tile keeps the palette open and does nothing.
            Some(Action::Menu(MenuAction::Unavailable { .. })) => {}
            Some(Action::Menu(action @ (MenuAction::Form(_) | MenuAction::Confirm { .. }))) => {
                self.apply_menu_action(action, app);
            }
            Some(Action::Menu(action)) => {
                app.close_quick_layers();
                self.apply_menu_action(action, app);
            }
            Some(Action::Hit(action)) => {
                app.close_quick_layers();
                self.apply_hit_action(action, 0, 0, app);
            }
            None => app.close_tui_layer(),
        }
    }
}
