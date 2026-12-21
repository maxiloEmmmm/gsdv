//! The NMK view while it is rebuilt for v2: the agents of the workspace's ledger (each NS's
//! main dialogue, N and M) on the left, the open agent's terminal on the right. Enter opens
//! the agent under the cursor (its process starts or resumes); F7 closes the terminal.
use super::*;

/// Width of the agent list, e.g. 32 columns.
const LIST_WIDTH: u16 = 32;

/// Which part takes the keyboard, e.g. the terminal after Enter opened an agent.
#[derive(Default, Clone, Copy, PartialEq, Eq, Hash)]
enum Focus {
    /// The agent list: Up / Down move, Enter opens.
    #[default]
    List,
    /// The open agent's terminal.
    Terminal,
}

/// The painted NMK view. Example: cursor on n1, m1's terminal open on the right.
#[derive(Default)]
pub(super) struct NmkTui {
    /// Workspace these selections belong to.
    workspace: PathBuf,
    /// Agent under the list cursor, e.g. "n1"; None picks the first.
    cursor: Option<String>,
    /// The list rows as last painted, with their agents, for clicks.
    rows: Vec<(TuiRect, String)>,
    /// The terminal pane of the open agent.
    pane: Pane,
    /// Current keyboard owner.
    focus: Focus,
}

/// The open agent's terminal viewport, e.g. c-main's Codex.
#[derive(Default)]
struct Pane {
    /// The agent and CLI shown.
    target: Option<(String, AgentKind)>,
    /// PTY output cache and subscription.
    terminal: nmk_terminal::NodeTerminal,
    /// Last painted terminal bounds.
    rect: TuiRect,
}

impl NmkTui {
    /// Follow the drain's state: the workspace shown and its open agent. Example: another
    /// workspace becomes active -> a fresh view on its list.
    fn sync(&mut self, app: &WorkspaceApp) {
        let Some(ws) = app.ctl.current_workspace() else {
            return;
        };
        if self.workspace != ws.path {
            *self = Self {
                workspace: ws.path.clone(),
                ..Default::default()
            };
        }
        let selected = app
            .ctl
            .workspace
            .nmk_view(&ws.path)
            .and_then(|view| view.selected.clone());
        let target = selected.map(|id| {
            let kind = app.ctl.workspace.nmk_agent_kind(ws, &id);
            (id, kind)
        });
        if target != self.pane.target {
            self.pane = Pane {
                target,
                ..Default::default()
            };
        }
        if self.pane.target.is_none() {
            self.focus = Focus::List;
        }
    }

    /// Draw the list and the open terminal; returns the cursor of the terminal with the keyboard.
    /// Example: c-main open -> "▸ c-main …" highlighted, its Codex screen on the right.
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        app: &mut WorkspaceApp,
        notify: Option<&(tokio::runtime::Handle, uiloop::Coalescer<AppEvent>)>,
    ) -> Option<(u16, u16)> {
        self.sync(app);
        self.rows.clear();
        let rows = app.ctl.workspace.nmk_agent_rows(&self.workspace);
        if self
            .cursor
            .as_ref()
            .is_none_or(|id| !rows.iter().any(|row| &row.id == id))
        {
            self.cursor = rows.first().map(|row| row.id.clone());
        }
        let list = TuiRect::new(area.x, area.y, area.width.min(LIST_WIDTH), area.height);
        let language = app.ctl.app_language;
        let title = i18n::text(language, "NMK agents (Enter opens, F7 closes)");
        styled_overlay_text(
            frame,
            list.y,
            list.x,
            termframe::text::clip_text_to(title, usize::from(list.width)),
            (151, 166, 184),
            (11, 16, 22),
            true,
        );
        for (offset, row) in rows.iter().enumerate() {
            let y = list.y + 1 + offset as u16;
            if y >= list.bottom() {
                break;
            }
            let cursor = self.cursor.as_deref() == Some(row.id.as_str());
            let marker = if row.busy {
                "◐"
            } else if row.running {
                "●"
            } else {
                "○"
            };
            let role = match row.role {
                gsdv_core::nmk_ledger::AgentRole::Main => "Main",
                gsdv_core::nmk_ledger::AgentRole::N => "N",
                gsdv_core::nmk_ledger::AgentRole::M => "M",
            };
            let text = format!(
                "{}{marker} {} · {role} · {} [{}]",
                if cursor { "▸" } else { " " },
                row.id,
                row.label,
                row.ns
            );
            let rect = TuiRect::new(list.x, y, list.width, 1);
            let (fg, bg) = if cursor && self.focus == Focus::List {
                ((216, 225, 237), (30, 58, 138))
            } else {
                ((216, 225, 237), (11, 16, 22))
            };
            styled_overlay_text(
                frame,
                y,
                list.x,
                termframe::text::clip_text_to(&text, usize::from(list.width)),
                fg,
                bg,
                cursor,
            );
            self.rows.push((rect, row.id.clone()));
        }
        let right = TuiRect::new(
            list.right() + 1,
            area.y,
            area.width.saturating_sub(list.width + 1),
            area.height,
        );
        self.pane.rect = TuiRect::default();
        let Some((id, _)) = self.pane.target.clone() else {
            let note = i18n::text(language, "Select an agent and press Enter to open it");
            pane_note(frame, right, note);
            return None;
        };
        let header = TuiRect::new(right.x, right.y, right.width, u16::from(right.height > 0));
        let body = TuiRect::new(
            right.x,
            right.y + 1,
            right.width,
            right.height.saturating_sub(1),
        );
        let status = rows
            .iter()
            .find(|row| row.id == id)
            .map(|row| format!("{} · {}", row.id, row.label))
            .unwrap_or_else(|| id.clone());
        styled_overlay_text(
            frame,
            header.y,
            header.x,
            termframe::text::clip_text_to(
                &format!("{status}   [F7 Back]"),
                usize::from(header.width),
            ),
            (216, 225, 237),
            (11, 16, 22),
            true,
        );
        let workspace = self.workspace.clone();
        let Some(host) = app.ctl.workspace.nmk_host_mut(&workspace, &id) else {
            self.pane.terminal = Default::default();
            let note = app
                .ctl
                .workspace
                .nmk_terminal_status(&workspace, &id)
                .unwrap_or_else(|| i18n::text(language, "Starting Agent terminal..."))
                .to_owned();
            pane_note(frame, body, &note);
            return None;
        };
        self.pane.rect = body;
        let cursor = self.pane.terminal.draw(frame, body, host, notify);
        (self.focus == Focus::Terminal).then_some(cursor).flatten()
    }

    /// Read damage of the open terminal before repainting. Example: m1 streams output -> true.
    pub(super) fn update(&mut self) -> bool {
        self.pane.terminal.update()
    }

    /// Release the hidden terminal's output subscription. Example: F8 back to the Agent grid.
    pub(super) fn unmount_terminal(&mut self) {
        self.pane.terminal = Default::default();
    }

    /// Whether keys go to an agent's terminal, e.g. after Enter opened c-main -> true.
    pub(super) fn terminal_selected(&self, app: &WorkspaceApp) -> bool {
        app.tui_nmk_active() && self.focus == Focus::Terminal && self.pane.target.is_some()
    }

    /// A key of what this view shows: the workspace, the open agent and the keyboard owner. A
    /// different key is a view switch and queues a file check. Example: F7 changes it.
    pub(super) fn view_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        (
            &self.workspace,
            self.pane.target.as_ref().map(|(id, _)| id),
            self.focus,
        )
            .hash(&mut hasher);
        hasher.finish()
    }

    /// Route a key: the list moves and opens, the terminal takes everything but F7.
    /// Example: Down, Enter on n1 -> n1 opens and takes the keyboard.
    pub(super) fn key(&mut self, key: KeyEvent, app: &mut WorkspaceApp) {
        self.sync(app);
        if self.focus == Focus::Terminal {
            if key.code == KeyCode::F(7) && key.modifiers.is_empty() {
                if key.kind == KeyEventKind::Press {
                    self.close(app);
                }
            } else {
                self.pane_key(key, app);
            }
            return;
        }
        if key.kind == KeyEventKind::Release {
            return;
        }
        let rows = app.ctl.workspace.nmk_agent_rows(&self.workspace);
        let at = rows
            .iter()
            .position(|row| Some(&row.id) == self.cursor.as_ref())
            .unwrap_or(0);
        match key.code {
            KeyCode::Up => {
                self.cursor = rows.get(at.saturating_sub(1)).map(|row| row.id.clone());
            }
            KeyCode::Down => {
                self.cursor = rows
                    .get((at + 1).min(rows.len().saturating_sub(1)))
                    .map(|row| row.id.clone());
            }
            KeyCode::Enter => {
                if let Some(id) = rows.get(at).map(|row| row.id.clone()) {
                    self.open(id, app);
                }
            }
            KeyCode::Tab if self.pane.target.is_some() => self.focus = Focus::Terminal,
            _ => {}
        }
    }

    /// Paste into the open terminal when it has the keyboard. Example: a multiline answer to n1.
    pub(super) fn paste(&mut self, text: &str, app: &mut WorkspaceApp) {
        self.sync(app);
        if self.focus != Focus::Terminal {
            return;
        }
        let Some((id, kind)) = self.pane.target.clone() else {
            return;
        };
        self.pane.terminal.live();
        app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
            RuntimeEvent::Input(
                self.workspace.clone(),
                id,
                kind,
                NmkInput::Paste(text.to_owned()),
            ),
        )));
    }

    /// Route the pointer: a list row opens its agent, the terminal takes its own events.
    /// Example: click on "m1 · M" -> m1 opens. Returns whether the view took the event.
    pub(super) fn mouse(&mut self, event: MouseEvent, app: &mut WorkspaceApp) -> bool {
        let (x, y) = (event.column, event.row);
        let click = event.kind == MouseEventKind::Down(MouseButton::Left);
        if let Some((_, id)) = self.rows.iter().find(|(rect, _)| rect.contains(x, y)) {
            if click {
                let id = id.clone();
                self.cursor = Some(id.clone());
                self.open(id, app);
            }
            return true;
        }
        if self.pane.rect.contains(x, y) {
            if click {
                self.focus = Focus::Terminal;
            }
            let workspace = self.workspace.clone();
            if let Some((id, _)) = &self.pane.target
                && let Some(host) = app.ctl.workspace.nmk_host_mut(&workspace, id)
            {
                self.pane.terminal.mouse(host, self.pane.rect, event);
            }
            return true;
        }
        false
    }

    /// Open an agent: its process starts or resumes and its terminal takes the keyboard.
    /// Example: "c-main" -> RuntimeEvent::Open.
    fn open(&mut self, id: String, app: &mut WorkspaceApp) {
        app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
            RuntimeEvent::Open(self.workspace.clone(), id),
        )));
        self.focus = Focus::Terminal;
    }

    /// Close the terminal without stopping the agent; the list takes the keyboard.
    /// Example: F7 on n1 -> n1 keeps running, the cursor stays on it.
    fn close(&mut self, app: &mut WorkspaceApp) {
        if let Some((id, kind)) = self.pane.target.take() {
            app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Close(self.workspace.clone(), id, kind),
            )));
        }
        self.pane = Pane::default();
        self.focus = Focus::List;
    }

    /// Forward a key to the open terminal in its native protocol. Example: an arrow encoded for
    /// the CLI's current mode.
    fn pane_key(&mut self, key: KeyEvent, app: &mut WorkspaceApp) {
        let Some((id, kind)) = self.pane.target.clone() else {
            return;
        };
        self.pane.terminal.live();
        let modes = app
            .ctl
            .workspace
            .nmk_host(&self.workspace, &id)
            .map(WorkspaceTerminalHost::tui_key_modes)
            .unwrap_or_default();
        if let Some(bytes) = termframe::input::encode_key(&key, modes) {
            app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Input(self.workspace.clone(), id, kind, NmkInput::Keys(bytes)),
            )));
        }
    }
}

/// Paint a one-line note where no terminal is, e.g. "Starting Agent terminal...".
fn pane_note(frame: &mut [RenderLine], area: TuiRect, text: &str) {
    if area.is_empty() {
        return;
    }
    let text = termframe::text::clip_text_to(text, usize::from(area.width));
    styled_overlay_text(
        frame,
        area.y,
        area.x,
        text,
        (151, 166, 184),
        (11, 16, 22),
        false,
    );
}
