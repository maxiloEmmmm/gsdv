//! Bind NMK Workflow navigation and reply tabs to the existing native terminals.
use super::*;
pub(super) use crate::nmk_graph::ContextTarget;
use crate::workspace::nmk_canvas::NmkCanvasAction;
use gsdv_core::workspace::controller::ReplyPanelEvent;
use nmk_replies::{ReplyTabs, RowHit, has_pending, pending_tabs};

/// Which NMK area owns input. Example: clicking a reply tab moves typing to the lower terminal.
#[derive(Default, Clone, Copy, PartialEq, Eq, Hash)]
enum Focus {
    /// Workflow browser and manager view.
    #[default]
    Graph,
    /// Terminal opened from the upper graph.
    MainTerminal,
    /// Terminal opened from the lower reply list.
    ReplyTerminal,
}

/// One-row hint about where typing goes, e.g. after the reply pane closed under the user.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FocusNotice {
    /// The focused reply pane closed by itself (its N left the workflow). Keys are held until
    /// Esc or a click, so text meant for that N reaches neither the graph nor another agent.
    ReplyClosed,
    /// Text was typed while the Workflow had focus; it was ignored.
    GraphTyping,
}

impl FocusNotice {
    /// Localized text, e.g. GraphTyping in Chinese -> "工作流有焦点：键入的文字被忽略…".
    fn text(self, language: AppLanguage) -> &'static str {
        match (self, language) {
            (Self::ReplyClosed, AppLanguage::English) => {
                "Reply pane closed: its N is no longer in the workflow. Typing is paused - press Esc or click to continue"
            }
            (Self::ReplyClosed, AppLanguage::Chinese) => {
                "回复面板已收起：该 N 已不在工作流中。输入已暂停，按 Esc 或点击后继续"
            }
            (Self::ReplyClosed, AppLanguage::Japanese) => {
                "返信パネルを閉じました：この N はワークフローにありません。入力は一時停止中、Esc かクリックで再開"
            }
            (Self::GraphTyping, AppLanguage::English) => {
                "The Workflow has focus and ignores typed text. Enter opens the selected node"
            }
            (Self::GraphTyping, AppLanguage::Chinese) => {
                "工作流有焦点：键入的文字被忽略。Enter 打开选中节点"
            }
            (Self::GraphTyping, AppLanguage::Japanese) => {
                "ワークフローにフォーカスがあり、入力文字は無視されます。Enter で選択ノードを開く"
            }
        }
    }
}

/// The painted NMK workspace. Example: a pending decision adds a second terminal viewport.
#[derive(Default)]
pub(super) struct NmkTui {
    /// Workspace that owns these selections and targets.
    workspace: PathBuf,
    /// Keyboard cursor and graph hit targets.
    graph: nmk_graph::NmkGraph,
    /// Last upper workflow area.
    graph_rect: TuiRect,
    /// Reply area (questions and document changes) and its hit targets.
    tabs: ReplyTabs,
    /// Lower terminal owner, independent of the graph's selected agent.
    reply: Option<String>,
    /// Upper native terminal viewport.
    main_terminal: NativePane,
    /// Lower native terminal viewport.
    reply_terminal: NativePane,
    /// Current keyboard input owner.
    focus: Focus,
    /// Visible hint about the input owner; ReplyClosed also holds keys.
    notice: Option<FocusNotice>,
    /// The one quick-reply strip under the open terminal; empty when none is open.
    strip: TuiRect,
    /// Clickable chips in `strip`, e.g. "ok" and "next"; none while no terminal has focus.
    quick_replies: Vec<quick_replies::Chip>,
    /// The pointer over the NMK view, e.g. (3, 30); None when it is outside or under an overlay.
    /// The tip of what lies under it (a cut reply title, row or M tab) is painted on top.
    pointer: Option<(u16, u16)>,
    /// The tree folds of the other workspaces this session, by workspace path; the shown
    /// workspace's are the tree's own.
    folds: std::collections::HashMap<PathBuf, std::collections::BTreeMap<String, bool>>,
}

/// One native viewport, e.g. a manager's terminal stays mounted while a user replies to N.
#[derive(Default)]
struct NativePane {
    /// Stable node ID and provider for this viewport.
    target: Option<(String, AgentKind)>,
    /// PTY output cache and subscription.
    terminal: nmk_terminal::NodeTerminal,
    /// Last painted native terminal bounds.
    rect: TuiRect,
    /// Close control bounds.
    close: TuiRect,
}

impl NativePane {
    /// Bind the screen to its current agent, e.g. switching tabs starts with that agent's own grid.
    fn select(&mut self, owner: Option<(&str, AgentKind)>) {
        if owner != self.target.as_ref().map(|(id, kind)| (id.as_str(), *kind)) {
            *self = Self {
                target: owner.map(|(id, kind)| (id.to_owned(), kind)),
                ..Self::default()
            };
        }
    }

    /// Render a live terminal or its launch status. Example: an unopened PTY shows Starting Agent terminal….
    fn draw(
        &mut self,
        frame: &mut [RenderLine],
        header: TuiRect,
        rect: TuiRect,
        name: Option<&str>,
        workspace: &Path,
        app: &mut WorkspaceApp,
        notify: Option<&(tokio::runtime::Handle, uiloop::Coalescer<AppEvent>)>,
        busy_frame: usize,
    ) -> Option<(u16, u16)> {
        self.close = TuiRect::default();
        // Without an agent there is no terminal: an old rect would swallow clicks on the
        // worker rows painted in the same area (every K row below the first).
        self.rect = TuiRect::default();
        let (id, kind) = self.target.as_ref()?;
        self.rect = rect;
        if header.is_empty() || rect.is_empty() {
            self.rect = TuiRect::default();
            self.terminal = Default::default();
            return None;
        }
        let ws = app.ctl.current_workspace()?;
        let provider = (*kind == AgentKind::Codex)
            .then(|| app.ctl.workspace.nmk_node_codex_provider(ws, id))
            .flatten();
        // A node the user stopped stays stopped until started from its menu (O-52).
        let stopped = ws.nmk.agent_config(id).stopped
            && !app
                .ctl
                .workspace
                .nmk_host_running(app.ctl.active_workspace(), id);
        self.close = draw_terminal_header(
            frame,
            header,
            name.unwrap_or(id),
            *kind,
            provider.as_deref(),
            node_activity(app, id, busy_frame),
        );
        if stopped {
            self.terminal = Default::default();
            let hint = i18n::text(
                app.ctl.app_language,
                "Agent is stopped. Right-click → Start agent",
            );
            pane_note(frame, rect, hint);
            return None;
        }
        // A provider failure being retried (O-21) or why the node is not ready (O-30) is shown
        // in full above its terminal; the header keeps the name, CLI and provider (O-55).
        let mut rect = rect;
        if let Some(status) = app.ctl.workspace.nmk_node_attention(workspace, id) {
            let rows = attention_banner(frame, rect, status);
            rect.y += rows;
            rect.height -= rows;
            self.rect = rect;
        }
        let Some(host) = app.ctl.workspace.nmk_host_mut(workspace, id) else {
            self.terminal = Default::default();
            let status = app
                .ctl
                .workspace
                .nmk_terminal_status(workspace, id)
                .unwrap_or_else(|| i18n::text(app.ctl.app_language, "Starting Agent terminal..."));
            pane_note(frame, rect, status);
            return None;
        };
        self.terminal.draw(frame, rect, host, notify)
    }

    /// Forward keys using the child's native protocol. Example: an arrow is encoded for its current mode.
    fn key(&mut self, key: KeyEvent, app: &mut WorkspaceApp, workspace: &Path) {
        let Some((id, kind)) = &self.target else {
            return;
        };
        self.terminal.live();
        let modes = app
            .ctl
            .workspace
            .nmk_host(workspace, id)
            .map(WorkspaceTerminalHost::tui_key_modes)
            .unwrap_or_default();
        if let Some(bytes) = termframe::input::encode_key(&key, modes) {
            app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Input(
                    workspace.to_owned(),
                    id.clone(),
                    *kind,
                    NmkInput::Keys(bytes),
                ),
            )));
        }
    }

    /// Forward native mouse cells, e.g. wheel scroll in the PTY without scrolling the reply list.
    fn mouse(&mut self, event: MouseEvent, app: &mut WorkspaceApp, workspace: &Path) {
        let Some((id, _)) = &self.target else {
            return;
        };
        if let Some(click) = self.terminal.output_at(self.rect, event) {
            app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::OpenNmkOutput(
                workspace.to_owned(),
                id.clone(),
                click,
            )));
        } else if let Some(host) = app.ctl.workspace.nmk_host_mut(workspace, id) {
            self.terminal.mouse(host, self.rect, event);
        }
    }
}

impl NmkTui {
    /// Sync the drain-owned state, e.g. the final answer immediately invalidates its tab and input target.
    fn sync(&mut self, app: &WorkspaceApp) {
        let Some(ws) = app.ctl.current_workspace() else {
            return;
        };
        if self.workspace != ws.path {
            // Each workspace keeps its tree folds for the session.
            let mut folds = std::mem::take(&mut self.folds);
            folds.insert(self.workspace.clone(), self.graph.take_folds());
            let own = folds.remove(&ws.path).unwrap_or_default();
            *self = Self {
                workspace: ws.path.clone(),
                folds,
                ..Default::default()
            };
            self.graph.set_folds(own);
        }
        let Some(view) = app.ctl.workspace.nmk_view(&ws.path) else {
            return;
        };
        let requirements = app
            .ctl
            .workspace
            .nmk_requirements(app.ctl.active_workspace());
        // An N whose questions are all answered stays open with its terminal, so its reply is
        // visible and typing goes on (O-41); only its row leaves the reply list. The pane closes
        // when the N itself leaves the workflow, or the M or K that asked leaves the ledger.
        if self.reply.as_deref().is_some_and(|id| {
            !requirements.iter().any(|node| node.id == id)
                && !ws.nmk.managers.contains_key(id)
                && !ws.nmk.workers.contains_key(id)
        }) {
            // The user may still be typing to this N: hold the keys and say why.
            if self.focus == Focus::ReplyTerminal {
                self.notice = Some(FocusNotice::ReplyClosed);
                self.focus = Focus::Graph;
            }
            self.reply = None;
        }
        let owner = |id| (id, app.ctl.workspace.nmk_agent_kind(ws, id));
        let main = view
            .selected
            .as_deref()
            .filter(|id| Some(*id) != self.reply.as_deref());
        self.main_terminal.select(main.map(owner));
        self.reply_terminal.select(self.reply.as_deref().map(owner));
        if self.notice == Some(FocusNotice::ReplyClosed) || self.graph.tree_focused() {
            // Held: neither the graph nor the upper terminal takes keys until Esc or a click.
            // The tree with the keyboard keeps it until Esc or a click on the center.
            self.focus = Focus::Graph;
        } else if self.focus != Focus::ReplyTerminal || self.reply.is_none() {
            self.focus = if main.is_some() {
                Focus::MainTerminal
            } else {
                Focus::Graph
            };
        }
        let graph = view.canvas.columns(&ws.nmk, requirements, &view.facts);
        self.graph.sync(
            graph,
            view.active_manager
                .as_deref()
                .unwrap_or(crate::workspace::nmk_model::FIRST_MANAGER),
        );
    }

    /// Forget the last frame's shimmering titles before painting, e.g. leaving NMK stops the shimmer clock.
    pub(super) fn begin_frame(&mut self) {
        self.graph.begin_frame();
    }

    /// Whether the last frame painted a shimmering title, e.g. a busy Step's Task -> true.
    pub(super) fn shimmering(&self) -> bool {
        self.graph.shimmering()
    }

    /// Draw the Workflow and, when there are pending replies, split the lower half across all columns.
    /// `busy_frame` turns status spinners; `shimmer_frame` moves the active-title color wave.
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        app: &mut WorkspaceApp,
        notify: Option<&(tokio::runtime::Handle, uiloop::Coalescer<AppEvent>)>,
        busy_frame: usize,
        shimmer_frame: usize,
    ) -> Option<(u16, u16)> {
        self.sync(app);
        // A frame that stops early paints no strip: last frame's chips must not take clicks.
        self.strip = TuiRect::default();
        self.quick_replies.clear();
        let ws = app.ctl.current_workspace()?;
        let view = app.ctl.workspace.nmk_view(&ws.path)?;
        let requirements = app
            .ctl
            .workspace
            .nmk_requirements(app.ctl.active_workspace());
        let tabs = pending_tabs(&ws.nmk, requirements);
        let rows = self.tabs.build(&ws.nmk, requirements, app.ctl.app_language);
        let wanted = self.tabs.wanted(&rows, &ws.nmk);
        self.graph_rect = area;
        let preview = view.previewed_step();
        let main_area = self.graph.draw(
            frame,
            self.graph_rect,
            &view.canvas,
            &ws.nmk,
            view.startup.as_ref(),
            requirements,
            &view.facts,
            app.ctl.workspace.ledger_rev,
            view.active_manager
                .as_deref()
                .unwrap_or(crate::workspace::nmk_model::FIRST_MANAGER),
            self.reply.as_deref().or_else(|| {
                self.main_terminal
                    .target
                    .as_ref()
                    .map(|(id, _)| id.as_str())
            }),
            preview
                .filter(|_| self.reply.is_none())
                .map(|node| node.id.as_str()),
            wanted,
            app.ctl.app_language,
            shimmer_frame,
            &view.active_workflow_titles(&ws.nmk),
            &|id| app.ctl.workspace.nmk_node_stalled(&ws.path, id),
            |id| node_activity(app, id, busy_frame),
        );
        if wanted > 0 {
            self.tabs.draw(
                frame,
                self.graph.lower_area,
                &rows,
                self.reply.as_deref(),
                view.startup.as_ref(),
                app.ctl.app_language,
            );
        }
        let (main_area, reply_area) = if let Some(id) = self.reply.as_deref() {
            nmk_replies::current_item(
                frame,
                pane_row(main_area, 2),
                &tabs,
                id,
                app.ctl.app_language,
            );
            (
                TuiRect::default(),
                TuiRect::new(
                    main_area.x,
                    main_area.y + 1,
                    main_area.width,
                    main_area.height.saturating_sub(1),
                ),
            )
        } else {
            (main_area, TuiRect::default())
        };
        // The open N/M/K terminal gives its area's bottom row to the one quick-reply strip.
        // Only one of the two areas is non-empty, so at most one strip comes back.
        let open = self.reply.is_some() || self.main_terminal.target.is_some();
        let replies: &[String] = if open {
            &app.ctl.runtime_settings.agent_quick_replies
        } else {
            &[]
        };
        let (main_area, main_strip) = quick_replies::split(main_area, replies);
        let (reply_area, reply_strip) = quick_replies::split(reply_area, replies);
        self.strip = if self.reply.is_some() {
            reply_strip
        } else {
            main_strip
        };
        let main_name = self
            .main_terminal
            .target
            .as_ref()
            .and_then(|(id, _)| self.graph.node_label(id));
        let reply_name = self
            .reply
            .as_deref()
            .and_then(|id| self.graph.node_label(id));
        let main_body = pane_body(main_area);
        let reply_body = pane_body(reply_area);
        let main_cursor = self.main_terminal.draw(
            frame,
            pane_row(main_area, 1),
            main_body,
            main_name,
            &self.workspace,
            app,
            notify,
            busy_frame,
        );
        let reply_cursor = self.reply_terminal.draw(
            frame,
            pane_row(reply_area, 0),
            reply_body,
            reply_name,
            &self.workspace,
            app,
            notify,
            busy_frame,
        );
        // Chips type into the keyboard's terminal; without one they are dimmed and inert.
        let active = self
            .focused_target()
            .is_some_and(|(id, _)| app.ctl.workspace.nmk_host(&self.workspace, id).is_some());
        self.quick_replies = quick_replies::draw(
            frame,
            self.strip,
            &app.ctl.runtime_settings.agent_quick_replies,
            active,
        );
        if let Some(notice) = self.notice
            && area.height > 0
        {
            let row = TuiRect::new(area.x, area.bottom() - 1, area.width, 1);
            termframe::frame::fill(frame, row, termframe::Style::new().bg((58, 44, 10)));
            let text = termframe::text::clip_text_to(
                notice.text(app.ctl.app_language),
                usize::from(row.width),
            );
            styled_overlay_text(
                frame,
                row.y,
                row.x,
                text,
                (232, 179, 57),
                (58, 44, 10),
                true,
            );
        }
        match self.focus {
            // The open 「改」 input has the text cursor (the input method follows it).
            Focus::Graph => self.graph.caret(),
            Focus::MainTerminal => main_cursor,
            Focus::ReplyTerminal => reply_cursor,
        }
    }

    /// Paint the widened tree on top of the center view, after the Markdown workbench is drawn.
    /// Example: F5 over an open N terminal -> the tree covers its upper rows.
    pub(super) fn draw_overlay(&self, frame: &mut [RenderLine]) {
        self.graph.draw_overlay(frame);
    }

    /// Whether this key is the tree's: F5 (which gives it the keyboard), or any key while it has
    /// the keyboard. Example: F5 while an N terminal is open -> true.
    pub(super) fn tree_key(&self, key: &KeyEvent) -> bool {
        self.graph.tree_focused() || key.code == KeyCode::F(5) && key.modifiers.is_empty()
    }

    /// Whether (x, y) is on the tree, which takes the pointer before the center under it.
    /// Example: a widened row over the Markdown preview -> true.
    pub(super) fn over_tree(&self, x: u16, y: u16) -> bool {
        self.graph.over_tree(x, y)
    }

    /// Read damage for both PTYs before repainting. Example: the lower N can reply while M is streaming above it.
    pub(super) fn update(&mut self) -> bool {
        let main = self.main_terminal.terminal.update();
        let reply = self.reply_terminal.terminal.update();
        main || reply
    }

    /// Release hidden output subscriptions. Example: F8 switches to ordinary Agents.
    pub(super) fn unmount_terminal(&mut self) {
        self.main_terminal.terminal = Default::default();
        self.reply_terminal.terminal = Default::default();
    }

    /// Resolve NMK context for a right click, e.g. a pending N tab offers its Agent actions.
    pub(super) fn menu_at(&self, x: u16, y: u16) -> Option<(&Path, ContextTarget<'_>)> {
        // A widened tree lies over the terminals: it takes the pointer first.
        let target = if self.graph.over_tree(x, y) {
            self.graph.menu_at(x, y)?
        } else if self.reply_terminal.rect.contains(x, y) {
            ContextTarget::Terminal(&self.reply_terminal.target.as_ref()?.0)
        } else if self.main_terminal.rect.contains(x, y) {
            ContextTarget::Terminal(&self.main_terminal.target.as_ref()?.0)
        } else if let Some(id) = self.tabs.node_at(x, y) {
            ContextTarget::Node(id)
        } else if self.graph_rect.contains(x, y) {
            self.graph.menu_at(x, y)?
        } else {
            return None;
        };
        Some((&self.workspace, target))
    }

    /// Resolve the upper toolbar, e.g. NMK Settings opens its form.
    pub(super) fn toolbar_at(&self, x: u16, y: u16) -> Option<(&Path, ContextTarget<'_>)> {
        self.graph_rect.contains(x, y).then_some(())?;
        self.graph
            .toolbar_at(x, y)
            .map(|target| (self.workspace.as_path(), target))
    }

    /// Locate the Step workbench for rendering and pointer routing, e.g. beside the Step column.
    pub(super) fn markdown_area(&self) -> TuiRect {
        self.graph.preview_area
    }

    /// Focus the editor above a reply terminal, e.g. clicking Edit transfers keyboard input.
    pub(super) fn focus_markdown(&mut self) {
        self.focus = Focus::Graph;
        self.notice = None;
        self.graph.blur_tree();
    }

    /// Check live input ownership, e.g. an answered decision cannot capture the next queued shortcut.
    pub(super) fn terminal_selected(&self, app: &WorkspaceApp) -> bool {
        app.tui_nmk_active()
            && !self.graph.tree_focused()
            && app.ctl.current_workspace().is_some_and(|ws| {
                let reply_focused = self.workspace == ws.path
                    && self.focus == Focus::ReplyTerminal
                    && self.reply.is_some();
                reply_focused
                    || app
                        .ctl
                        .workspace
                        .nmk_view(&ws.path)
                        .is_some_and(|view| view.selected.is_some())
            })
    }

    /// A key of this TUI's own NMK view: the Workflow selection (the repository picked in the
    /// top bar included), which pane has focus, the reply pane's N and the upper terminal's
    /// node. A different key is a view switch and queues a file check (O-71: F7, switching the
    /// repository tree). Example: F7 closing the upper N terminal changes the key.
    pub(super) fn view_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        (
            &self.workspace,
            self.graph.selection(),
            self.focus,
            &self.reply,
            self.main_terminal.target.as_ref().map(|(id, _)| id),
        )
            .hash(&mut hasher);
        hasher.finish()
    }

    /// Route keys to the focused view. Example: F7 hides the reply PTY and keeps the tab.
    pub(super) fn key(&mut self, key: KeyEvent, app: &mut WorkspaceApp) {
        self.sync(app);
        if self.notice == Some(FocusNotice::ReplyClosed) {
            // Every key is held; Esc releases and the next sync picks the input owner again.
            if key.code == KeyCode::Esc && key.kind == KeyEventKind::Press {
                self.notice = None;
                self.sync(app);
            }
            return;
        }
        if key.kind == KeyEventKind::Press {
            self.notice = None;
        }
        // F5 gives the tree the keyboard from anywhere in the view; while it has it, keys are
        // the tree's (Esc gives them back).
        if self.tree_key(&key) {
            if key.kind != KeyEventKind::Release
                && let Some(action) = self.graph.key(key)
            {
                self.graph_action(action, app);
            }
            self.sync(app);
            return;
        }
        if self.focus != Focus::Graph {
            if key.code == KeyCode::F(7) && key.modifiers.is_empty() {
                if key.kind == KeyEventKind::Press {
                    self.close(self.focus, app);
                }
            } else {
                let pane = match self.focus {
                    Focus::MainTerminal => &mut self.main_terminal,
                    Focus::ReplyTerminal => &mut self.reply_terminal,
                    Focus::Graph => unreachable!(),
                };
                pane.key(key, app, &self.workspace);
            }
        } else if key.kind != KeyEventKind::Release
            && let Some(action) = self.graph.key(key)
        {
            self.graph_action(action, app);
        } else if key.kind == KeyEventKind::Press
            && !self.graph.tree_focused()
            && matches!(key.code, KeyCode::Char(_))
            && !key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::CONTROL | KeyModifiers::SUPER)
        {
            self.notice = Some(FocusNotice::GraphTyping);
        }
    }

    /// Paste to the currently focused native session, e.g. a multiline N answer stays in its composer.
    pub(super) fn paste(&mut self, text: &str, app: &mut WorkspaceApp) {
        self.sync(app);
        if self.notice == Some(FocusNotice::ReplyClosed) || self.graph.paste(text) {
            return;
        }
        let workspace = self.workspace.clone();
        if let Some(pane) = self.focused_terminal()
            && let Some((id, kind)) = &pane.target
        {
            pane.terminal.live();
            app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Input(
                    workspace,
                    id.clone(),
                    *kind,
                    NmkInput::Paste(text.to_owned()),
                ),
            )));
        }
    }

    /// Follow the pointer over reply rows and M tabs; None when it is outside the NMK view or
    /// under an overlay. Returns true when the tip under it changes. Example: onto "a / … / s"
    /// -> true.
    pub(super) fn hover(&mut self, pointer: Option<(u16, u16)>) -> bool {
        let before = self.tip().map(|(rect, tip)| (rect, tip.to_owned()));
        self.pointer = pointer;
        let after = self.tip().map(|(rect, tip)| (rect, tip.to_owned()));
        before != after
    }

    /// Paint the tip under the pointer (the whole text of a cut title, row or M tab) over
    /// everything in `bounds`, the Live Panel beside the view too, so a narrow view does not wrap
    /// it. Called after the panel is painted. Example: hovering "…并生成新索引文件" at 80
    /// columns with the panel open -> one box line "webapp-fork / 重构 / 接口 / 重新校验…文件".
    pub(super) fn draw_tip(&self, frame: &mut [RenderLine], bounds: TuiRect) {
        if let Some((anchor, tip)) = self.tip() {
            nmk_replies::draw_tip(frame, bounds, anchor, tip);
        }
    }

    /// The tip under the pointer from the last paint: a reply row's, else a cut M tab's name.
    /// Example: pointer on "[  M2 · dark-mo… ›]" -> Some((tab cells, "M2 · dark-mode-settings")).
    fn tip(&self) -> Option<(TuiRect, &str)> {
        let (x, y) = self.pointer?;
        self.tabs.tip_at(x, y).or_else(|| self.graph.tip_at(x, y))
    }

    /// Route pointer input by viewport, e.g. clicking M focuses M while the lower N remains open.
    pub(super) fn mouse(&mut self, event: MouseEvent, app: &mut WorkspaceApp) -> bool {
        let (x, y) = (event.column, event.row);
        let click = event.kind == MouseEventKind::Down(MouseButton::Left);
        if click {
            // A click names the input owner again, e.g. on the upper terminal.
            self.notice = None;
        }
        let (taken, hit) = if click {
            self.tabs.click(x, y)
        } else {
            (false, None)
        };
        if !taken && self.graph.over_tree(x, y) {
            // The tree (widened over the center, too) takes the pointer before what lies under.
            if let Some(action) = self.graph.mouse(event) {
                self.graph_action(action, app);
            }
            self.sync(app);
        } else if taken {
            match hit {
                Some(RowHit::Item(item)) => {
                    // One path for every reply-list row: its N comes to the center (a pending
                    // N to the reply pane) and the item shows in the right Live Panel.
                    let select = NmkCanvasAction::Select(item.n().to_owned());
                    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::NmkReplyPanel(
                        ReplyPanelEvent::Open {
                            workspace: self.workspace.clone(),
                            item,
                        },
                    )));
                    self.graph_action(select, app);
                }
                // A stall line's [重启] restarts the agent work is stuck on.
                Some(RowHit::Restart(agent)) => {
                    self.graph_action(NmkCanvasAction::Restart(agent), app);
                }
                None => {}
            }
        } else if click && self.reply_terminal.close.contains(x, y) {
            self.close(Focus::ReplyTerminal, app);
        } else if click && self.main_terminal.close.contains(x, y) {
            self.close(Focus::MainTerminal, app);
        } else if self.strip.contains(x, y) {
            // The strip is the terminal area's: gaps between chips do not reach the graph.
            if click {
                self.quick_reply(x, y, app);
            }
        } else if self.reply_terminal.rect.contains(x, y) {
            if click {
                // A click on the center gives it the keyboard and narrows the tree.
                self.graph.blur_tree();
                self.focus = Focus::ReplyTerminal;
            }
            self.reply_terminal.mouse(event, app, &self.workspace);
        } else if self.main_terminal.rect.contains(x, y) {
            if click {
                self.graph.blur_tree();
                self.focus = Focus::MainTerminal;
            }
            self.main_terminal.mouse(event, app, &self.workspace);
        } else if self.tabs.scroll(event) {
            return true;
        } else if self.graph_rect.contains(x, y) {
            if let Some(action) = self.graph.mouse(event) {
                self.graph_action(action, app);
            }
        } else {
            return false;
        }
        true
    }

    /// Type the clicked chip into the focused terminal like a typed line: one `NmkInput::Reply`
    /// through `RuntimeEvent::Input`, so `nmk_input` sees it. Focus stays where it was.
    /// Example: M focused, click on "next" -> Reply("next") to M; between chips -> nothing.
    fn quick_reply(&mut self, x: u16, y: u16, app: &mut WorkspaceApp) {
        let Some(text) = self
            .quick_replies
            .iter()
            .find(|chip| chip.rect.contains(x, y))
            .map(|chip| chip.text.clone())
        else {
            return;
        };
        let workspace = self.workspace.clone();
        let Some(pane) = self.focused_terminal() else {
            return;
        };
        let Some((id, kind)) = pane.target.clone() else {
            return;
        };
        pane.terminal.live();
        app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
            RuntimeEvent::Input(workspace, id, kind, NmkInput::Reply(text)),
        )));
    }

    /// The node typing goes to. Example: reply pane focused on n1 -> Some(("n1", Claude)).
    fn focused_target(&self) -> Option<&(String, AgentKind)> {
        match self.focus {
            Focus::Graph => None,
            Focus::MainTerminal => self.main_terminal.target.as_ref(),
            Focus::ReplyTerminal => self.reply_terminal.target.as_ref(),
        }
    }

    /// Return the keyboard-owned viewport. Example: the graph cursor alone has no PTY.
    fn focused_terminal(&mut self) -> Option<&mut NativePane> {
        match self.focus {
            Focus::Graph => None,
            Focus::MainTerminal => Some(&mut self.main_terminal),
            Focus::ReplyTerminal => Some(&mut self.reply_terminal),
        }
    }

    /// Reuse normal graph actions, e.g. opening a pending N from its tree row also opens its
    /// reply tab. The user's words about a node (「改」) go to its owner N, whose conversation
    /// then opens in the center like the node's `>_`.
    fn graph_action(&mut self, action: NmkCanvasAction, app: &mut WorkspaceApp) {
        let then = match &action {
            NmkCanvasAction::Tell { node, .. } => Some(NmkCanvasAction::Select(node.clone())),
            _ => None,
        };
        for action in std::iter::once(action).chain(then) {
            app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Canvas(self.workspace.clone(), action),
            )));
        }
    }

    /// Apply a graph selection after draft navigation is resolved, e.g. open its reply terminal.
    pub(super) fn apply_graph_action(&mut self, action: NmkCanvasAction, app: &mut WorkspaceApp) {
        match action {
            NmkCanvasAction::Select(id) => {
                // The opened conversation takes the center and the keyboard.
                self.graph.blur_tree();
                if app
                    .ctl
                    .current_workspace()
                    .is_some_and(|ws| has_pending(&ws.nmk, &id))
                {
                    self.open_reply(id, app);
                } else {
                    self.reply = None;
                    self.focus = Focus::MainTerminal;
                    app.ctl
                        .workspace
                        .nmk_canvas_action(&self.workspace, NmkCanvasAction::Select(id));
                }
            }
            action @ NmkCanvasAction::PreviewStep(_) => {
                self.reply = None;
                self.focus = Focus::Graph;
                app.ctl.workspace.nmk_canvas_action(&self.workspace, action);
            }
            action => app.ctl.workspace.nmk_canvas_action(&self.workspace, action),
        }
    }

    /// Open the existing N session on demand. Example: opening a tab while M is visible preserves M.
    fn open_reply(&mut self, id: String, app: &mut WorkspaceApp) {
        let Some(ws) = app
            .ctl
            .current_workspace()
            .filter(|ws| ws.path == self.workspace && has_pending(&ws.nmk, &id))
        else {
            return;
        };
        let kind = app.ctl.workspace.nmk_agent_kind(ws, &id);
        let index = app.ctl.active_workspace();
        if let Err(error) = app.ctl.workspace.start_nmk_node(index, &id) {
            app.ctl.push_toast(error, ToastLevel::Error);
            return;
        }
        // A question can arrive while this same N is open above. Move its view to the reply pane.
        app.ctl.workspace.nmk_close(&self.workspace, &id, kind);
        self.reply = Some(id);
        self.focus = Focus::ReplyTerminal;
    }

    /// Close a viewport without interrupting its Agent. Example: reopening a tab restores the live draft.
    fn close(&mut self, focus: Focus, app: &mut WorkspaceApp) {
        match focus {
            Focus::ReplyTerminal => {
                self.reply = None;
                self.reply_terminal = NativePane::default();
                self.focus = Focus::Graph;
            }
            Focus::MainTerminal => {
                if let Some((id, kind)) = &self.main_terminal.target {
                    app.ctl.workspace.nmk_close(&self.workspace, id, *kind);
                    self.main_terminal = NativePane::default();
                }
                if self.focus == Focus::MainTerminal {
                    self.focus = Focus::Graph;
                }
            }
            Focus::Graph => {}
        }
    }
}

/// Obtain a live status glyph, e.g. a busy decision agent animates in its own terminal header.
fn node_activity(app: &WorkspaceApp, id: &str, busy_frame: usize) -> nmk_graph::Activity {
    let Some(ws) = app.ctl.current_workspace() else {
        return nmk_graph::activity(nmk_graph::NodeState::default(), busy_frame);
    };
    nmk_graph::activity(
        nmk_graph::NodeState {
            busy: app.ctl.workspace.nmk_node_busy(&ws.path, id),
            running: app
                .ctl
                .workspace
                .nmk_host_running(app.ctl.active_workspace(), id),
            stopped: ws.nmk.agent_config(id).stopped,
            not_ready: app.ctl.workspace.nmk_node_stalled(&ws.path, id),
            undelivered: app.ctl.workspace.nmk_undelivered(&ws.path, id).is_some(),
            waiting: app.ctl.workspace.nmk_wait_status(&ws.path, id),
        },
        busy_frame,
    )
}

/// Pick a one-row header inside a terminal area. Example: the upper viewport reserves row zero for controls.
fn pane_row(area: TuiRect, offset: u16) -> TuiRect {
    TuiRect::new(
        area.x,
        area.y + offset,
        area.width,
        u16::from(area.height > offset),
    )
}

/// Share the terminal drawing convention, e.g. row two is the first terminal row.
fn pane_body(area: TuiRect) -> TuiRect {
    TuiRect::new(
        area.x,
        area.y + 2,
        area.width,
        area.height.saturating_sub(2),
    )
}

/// Paint a one-line note in a terminal area that has no PTY. It is an overlay: the graph's
/// background fill is one too and hides base text (O-52: the stopped N looked blank).
/// Example: a stopped N -> "Agent is stopped. Right-click → Start agent" on the first row.
fn pane_note(frame: &mut [RenderLine], area: TuiRect, text: &str) {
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

/// Paint a node's warning status in full, wrapped in gold above its terminal (at most four
/// rows and half the area), and return the rows it took. The header has no room for it (O-55).
/// Example: "agent 未就绪：启动失败：Error loading …（exit code 1，…）" at 60 columns -> 2.
fn attention_banner(frame: &mut [RenderLine], area: TuiRect, status: &str) -> u16 {
    let limit = usize::from((area.height / 2).min(4));
    let lines = termframe::markdown::wrap_display_text(status, area.width);
    let rows = lines.len().min(limit);
    for (row, line) in lines.iter().take(rows).enumerate() {
        styled_overlay_text(
            frame,
            area.y + row as u16,
            area.x,
            line,
            (232, 179, 57),
            (11, 16, 22),
            false,
        );
    }
    rows as u16
}

/// Paint the agent identity and native close control.
/// Example: "seedhub" -> "○ seedhub · codex   [F7 Back]".
fn draw_terminal_header(
    frame: &mut [RenderLine],
    area: TuiRect,
    name: &str,
    kind: AgentKind,
    provider: Option<&str>,
    (marker, color, _): nmk_graph::Activity,
) -> TuiRect {
    let y = area.y;
    let back = "[F7 Back]";
    let width = area.width.min(back.len() as u16);
    let close = TuiRect::new(area.right() - width, y, width, 1);
    styled_overlay_text(
        frame,
        y,
        close.x,
        back,
        (151, 166, 184),
        (11, 16, 22),
        false,
    );
    // The title ends one column before the close control.
    let end = close.x.saturating_sub(1);
    if end > area.x + 2 {
        styled_overlay_text(frame, y, area.x, marker, color, (11, 16, 22), true);
        let agent = kind.title();
        let title = match provider {
            Some(provider) => format!("{name}  ·  {agent} · {provider}"),
            None => format!("{name}  ·  {agent}"),
        };
        let title =
            termframe::text::clip_text_to(&title, usize::from(end.saturating_sub(area.x + 3)));
        styled_overlay_text(
            frame,
            y,
            area.x + 2,
            title,
            (216, 225, 237),
            (11, 16, 22),
            true,
        );
    }
    close
}
