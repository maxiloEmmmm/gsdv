//! Terminal-native quick actions triggered by a standalone modifier tap.
use super::*;

/// Which physical modifier the terminal's keyboard uses, e.g. Command on macOS.
#[derive(Clone, Copy)]
enum LauncherKey {
    /// Windows and Linux Alt (either side).
    Alt,
    /// macOS Command, encoded by the terminal as Super.
    Command,
    /// An SSH or multiplexer connection can carry keys from different client platforms.
    Remote,
}

impl LauncherKey {
    /// Prefer the identified terminal over the server OS, e.g. Windows SSH into a Mac.
    fn detect() -> Self {
        let has_env = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        if has_env("WT_SESSION") {
            Self::Alt
        } else if matches!(
            std::env::var("TERM_PROGRAM").as_deref(),
            Ok("Apple_Terminal" | "iTerm.app")
        ) || std::env::var("LC_TERMINAL").as_deref() == Ok("iTerm2")
        {
            Self::Command
        } else if ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY", "TMUX", "STY"]
            .into_iter()
            .any(has_env)
        {
            Self::Remote
        } else if cfg!(target_os = "macos") {
            Self::Command
        } else {
            Self::Alt
        }
    }

    /// Map a candidate to its held-key bit and allowed modifier, e.g. right Command -> Super.
    fn binding(self, code: KeyCode) -> Option<(u8, KeyModifiers)> {
        use ModifierKeyCode::{LeftAlt, LeftSuper, RightAlt, RightSuper};
        match (self, code) {
            (Self::Alt | Self::Remote, KeyCode::Modifier(LeftAlt)) => Some((1, KeyModifiers::ALT)),
            (Self::Alt | Self::Remote, KeyCode::Modifier(RightAlt)) => Some((2, KeyModifiers::ALT)),
            (Self::Command | Self::Remote, KeyCode::Modifier(LeftSuper)) => {
                Some((4, KeyModifiers::SUPER))
            }
            (Self::Command | Self::Remote, KeyCode::Modifier(RightSuper)) => {
                Some((8, KeyModifiers::SUPER))
            }
            _ => None,
        }
    }
}

/// Follow one physical modifier through presses, repeats and the matching release.
pub(super) struct ModifierTap {
    /// Shortcut appropriate for the client terminal.
    launcher: LauncherKey,
    /// Key currently eligible to open the palette on release.
    candidate: Option<KeyCode>,
    /// Depressed launcher modifiers, including keys from a canceled chord.
    held: u8,
    /// Depressed ordinary keys when the terminal reports releases.
    held_keys: Option<std::collections::HashSet<KeyCode>>,
}

impl ModifierTap {
    /// Track ordinary keys on a release-reporting terminal, e.g. Kitty.
    pub(super) fn new(releases: bool) -> Self {
        Self {
            launcher: LauncherKey::detect(),
            candidate: None,
            held: 0,
            held_keys: releases.then(Default::default),
        }
    }

    /// Caption for the clickable status-bar launcher, e.g. Command -> [⌘].
    pub(super) fn label(&self) -> &'static str {
        match self.launcher {
            LauncherKey::Alt => "[Alt]",
            LauncherKey::Command => "[⌘]",
            LauncherKey::Remote => "[Alt]/[⌘]",
        }
    }

    /// Consume only the chosen modifiers themselves, e.g. Option remains available on macOS.
    pub(super) fn owns(&self, code: KeyCode) -> bool {
        self.launcher.binding(code).is_some()
    }

    /// Recognize only an uninterrupted press and matching release, e.g. Alt+A then Alt-up -> false.
    pub(super) fn observe(&mut self, event: &TerminalEvent) -> bool {
        match event {
            TerminalEvent::Key(key)
                if let Some((bit, modifier)) = self.launcher.binding(key.code) =>
            {
                if !(key.modifiers - modifier).is_empty() {
                    self.candidate = None;
                }
                match key.kind {
                    KeyEventKind::Press if self.held & bit == 0 => {
                        let alone = self.held == 0
                            && (key.modifiers - modifier).is_empty()
                            && self.held_keys.as_ref().is_none_or(|keys| keys.is_empty());
                        self.candidate = alone.then_some(key.code);
                        self.held |= bit;
                    }
                    KeyEventKind::Release => {
                        self.held &= !bit;
                        return self.candidate.take() == Some(key.code);
                    }
                    _ => {}
                }
            }
            TerminalEvent::Key(key) => {
                self.candidate = None;
                if let Some(keys) = &mut self.held_keys {
                    if key.kind == KeyEventKind::Release {
                        keys.remove(&key.code);
                    } else {
                        keys.insert(key.code);
                    }
                }
            }
            TerminalEvent::FocusLost => {
                self.held = 0;
                self.candidate = None;
                if let Some(keys) = &mut self.held_keys {
                    keys.clear();
                }
            }
            TerminalEvent::Paste(_)
            | TerminalEvent::Mouse(MouseEvent {
                kind:
                    MouseEventKind::Down(_)
                    | MouseEventKind::Drag(_)
                    | MouseEventKind::ScrollUp
                    | MouseEventKind::ScrollDown,
                ..
            }) => self.candidate = None,
            _ => {}
        }
        false
    }
}

/// A labeled, clickable character tile, e.g. the split-window glyph toggles the rail.
#[derive(Clone, Debug)]
struct Tile {
    /// Short translatable caption.
    label: &'static str,
    /// Three lines of terminal art.
    icon: [&'static str; 3],
    /// Existing workspace operation; Back simply uncovers the underlying modal.
    action: Option<HitAction>,
}

/// Current context and common shortcuts, retaining focus while the terminal resizes.
#[derive(Clone, Debug, Default)]
pub(super) struct QuickActions {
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
    /// Tile rectangles in keyboard order.
    cells: Vec<TuiRect>,
    /// Horizontal separator above the footer.
    divider: u16,
}

impl QuickActions {
    /// Build actions for the current route, e.g. a single-workspace NMK graph omits the hidden rail.
    fn new(app: &WorkspaceApp, state: &TuiState) -> Self {
        let mut palette = Self::default();
        let covered = app.tui_input_layer().is_some();
        let agents = app.tui_page() == TuiMainView::Agents;
        if covered {
            palette.add("Back", ["    │", "←───┘", "     "], None);
        } else {
            if agents && (!app.tui_nmk_active() || app.common.workspace.workspaces.len() != 1) {
                palette.add(
                    "Sidebar",
                    ["┌─┬─┐", "│ │ │", "└─┴─┘"],
                    Some(HitAction::ToggleSidebar),
                );
            }
            if agents {
                palette.add(
                    "Focus",
                    ["┌   ┐", "  ◆  ", "└   ┘"],
                    Some(HitAction::ToggleSpotlight),
                );
            } else {
                palette.add(
                    "Back",
                    ["    │", "←───┘", "     "],
                    Some(HitAction::ExitAuxiliaryView),
                );
            }
            if state.nmk.terminal_selected(app) {
                palette.add(
                    "Close",
                    ["┌───┐", "│ × │", "└───┘"],
                    Some(HitAction::CloseNmkTerminal),
                );
            }
            if let Some(ws) = app.current_workspace() {
                palette.add(
                    if ws.nmk.enabled { "Agents" } else { "N:M:K" },
                    ["  □  ", "┌─┴─┐", "□   □"],
                    Some(HitAction::SetNmkMode(ws.path.clone(), !ws.nmk.enabled)),
                );
            }
        }
        palette.footer = palette.tiles.len();
        if !covered {
            for (page, label, icon, action) in [
                (
                    TuiMainView::Directory,
                    "[Dir]",
                    ["┌─┐  ", "│ └─┐", "└───┘"],
                    HitAction::OpenDirectory,
                ),
                (
                    TuiMainView::Workflow,
                    "Workflow",
                    ["□──┐ ", "   □ ", "   └□"],
                    HitAction::OpenWorkflow,
                ),
                (
                    TuiMainView::Terminal,
                    "Terminal",
                    ["┌───┐", "│>_ │", "└───┘"],
                    HitAction::OpenWorkspaceTerminal,
                ),
                (
                    TuiMainView::Helix,
                    "Helix",
                    ["╲   ╱", " ╳─╳ ", "╱   ╲"],
                    HitAction::OpenWorkspaceHelix,
                ),
            ] {
                if app.tui_page() != page {
                    palette.add(label, icon, Some(action));
                }
            }
        }
        palette.add(
            "New workspace",
            ["┌───┐", "│ + │", "└───┘"],
            Some(HitAction::NewWorkspace),
        );
        palette.add(
            "Settings",
            ["─●───", "───●─", "─●───"],
            Some(HitAction::OpenSettings),
        );
        palette.add(
            "Pomodoro",
            ["  ┬  ", "╭─┴─╮", "╰─┴─╯"],
            Some(HitAction::PomodoroMenu),
        );
        palette
    }

    /// Add one existing command to the visible grid, e.g. Settings opens its usual form.
    fn add(&mut self, label: &'static str, icon: [&'static str; 3], action: Option<HitAction>) {
        self.tiles.push(Tile {
            label,
            icon,
            action,
        });
    }

    /// Fit both sections to the viewport, e.g. a short window keeps all captions clickable.
    fn layout(&self, (w, h): (u16, u16)) -> Grid {
        let columns = usize::from((w.saturating_sub(4) / 13).clamp(1, 5));
        let tile_width = (w.saturating_sub(4) / columns as u16).min(14);
        let body_rows = self.footer.div_ceil(columns);
        let rows = body_rows + (self.tiles.len() - self.footer).div_ceil(columns);
        let tile_height = (h.saturating_sub(3) / rows as u16).clamp(1, 5);
        let width = columns as u16 * tile_width + 2;
        let height = rows as u16 * tile_height + 3;
        let area = TuiRect::new(
            w.saturating_sub(width) / 2,
            h.saturating_sub(height) / 2,
            width,
            height,
        );
        let divider = area.y + 1 + body_rows as u16 * tile_height;
        let cells = (0..self.tiles.len())
            .map(|i| {
                let (n, top) = if i < self.footer {
                    (i, area.y + 1)
                } else {
                    (i - self.footer, divider + 1)
                };
                TuiRect::new(
                    area.x + 1 + (n % columns) as u16 * tile_width,
                    top + (n / columns) as u16 * tile_height,
                    tile_width,
                    tile_height,
                )
            })
            .collect();
        Grid {
            area,
            cells,
            divider,
        }
    }

    /// Draw native icons and short captions, e.g. the focused tile has a blue background.
    pub(super) fn draw(&self, frame: &mut [RenderLine], size: (u16, u16), lang: AppLanguage) {
        let grid = self.layout(size);
        let a = grid.area;
        draw_box(
            frame,
            a.x,
            a.y,
            a.width,
            a.height,
            i18n::text(lang, "Quick actions"),
        );
        overlay_text(
            frame,
            grid.divider,
            a.x,
            &format!("├{}┤", "─".repeat(usize::from(a.width - 2))),
        );
        for (i, (tile, rect)) in self.tiles.iter().zip(&grid.cells).enumerate() {
            let selected = self.selected == i;
            let bg = if selected {
                (31, 75, 120)
            } else {
                (24, 33, 43)
            };
            let ink = if i < self.footer {
                (103, 215, 231)
            } else {
                (179, 177, 240)
            };
            termframe::frame::fill(frame, *rect, termframe::Style::new().bg(bg));
            let text = |frame: &mut [RenderLine], y, raw: &str, color| {
                let line = clip_text(raw, rect.width);
                let x = rect.x + (rect.width - display_width(&line) as u16) / 2;
                styled_overlay_text(frame, y, x, &line, color, bg, selected);
            };
            if rect.height >= 4 {
                for (row, line) in tile.icon.iter().enumerate() {
                    text(frame, rect.y + row as u16, line, ink);
                }
            }
            let label = i18n::text(lang, tile.label).trim_matches(['[', ']']);
            text(
                frame,
                rect.y + rect.height.saturating_sub(1).min(3),
                label,
                (230, 237, 243),
            );
        }
    }

    /// Move by actual rows, including across the divider, e.g. Down from Sidebar selects Dir.
    fn move_key(&mut self, key: KeyCode, size: (u16, u16)) {
        let count = self.tiles.len();
        match key {
            KeyCode::Tab | KeyCode::Right => self.selected = (self.selected + 1) % count,
            KeyCode::BackTab | KeyCode::Left => self.selected = (self.selected + count - 1) % count,
            KeyCode::Up | KeyCode::Down => {
                let cells = self.layout(size).cells;
                let from = cells[self.selected];
                let next = cells
                    .iter()
                    .enumerate()
                    .filter(|(_, to)| {
                        if key == KeyCode::Up {
                            to.y < from.y
                        } else {
                            to.y > from.y
                        }
                    })
                    .min_by_key(|(_, to)| (from.y.abs_diff(to.y), from.x.abs_diff(to.x)));
                if let Some((i, _)) = next {
                    self.selected = i;
                }
            }
            _ => {}
        }
    }
}

impl TuiState {
    /// Open above the focused surface or dismiss the top palette, e.g. Alt inside Helix.
    pub(super) fn toggle_quick_actions(&mut self, app: &mut WorkspaceApp) {
        if matches!(app.tui_layer(), Some(TuiLayer::Quick(_))) {
            app.close_tui_layer();
        } else {
            app.open_tui_layer(TuiLayer::Quick(QuickActions::new(app, self)));
        }
        self.dirty = true;
    }

    /// Consume palette input and reuse the normal action dispatch, e.g. Enter opens the selected page.
    pub(super) fn quick_input(&mut self, event: TerminalEvent, app: &mut WorkspaceApp) {
        let Some((id, _)) = app.tui_input_layer() else {
            return;
        };
        let Some(TuiLayer::Quick(palette)) = app.tui_layer_mut(id) else {
            return;
        };
        let choice = match event {
            TerminalEvent::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                KeyCode::Esc => None,
                KeyCode::Enter | KeyCode::Char(' ') => {
                    palette.tiles[palette.selected].action.clone()
                }
                code => {
                    palette.move_key(code, self.size);
                    self.dirty = true;
                    return;
                }
            },
            TerminalEvent::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                ..
            }) => {
                let grid = palette.layout(self.size);
                if let Some(i) = grid.cells.iter().position(|r| r.contains(column, row)) {
                    palette.tiles[i].action.clone()
                } else if grid.area.contains(column, row) {
                    return;
                } else {
                    None
                }
            }
            _ => return,
        };
        app.close_tui_layer();
        if let Some(action) = choice {
            self.apply_hit_action(action, 0, 0, app);
        }
        self.dirty = true;
    }
}
