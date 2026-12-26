//! app 侧面板宿主：连接表 + 每个 workspace 的 [`WorkspacePanels`]。
//!
//! 只做内存合并；返回的 [`PanelWork`] 由 app 派发到后台。TUI 与 GUI 都只读这里的状态。

use super::ack::{AckReport, AckSender, EventAck};
use super::canvas::PanelViewports;
use super::client::PanelHello;
use super::model::{PanelWork, WorkspacePanels};
use super::protocol::{PanelEvent, PanelLayout, ProtocolError};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// hook 监听线程 / 后台任务 / UI 投递给 app 的面板事件。
#[derive(Debug, Clone)]
pub enum PanelAppEvent {
    /// 新的生产者连接（hello 已解析）。
    Connected { conn: u64, hello: PanelHello },
    /// 同一连接一批帧里的事件（监听线程已解析）。
    Batch {
        conn: u64,
        events: Vec<Result<PanelEvent, ProtocolError>>,
    },
    /// 连接断开：`clean` 表示收到过 bye。`ack`：请求回执的连接在这里取回每个事件的结果。
    Disconnected {
        conn: u64,
        clean: bool,
        ack: Option<AckSender>,
    },
    /// 后台读到 md 文件。
    FileLoaded {
        workspace: PathBuf,
        panel: String,
        path: PathBuf,
        /// 读取前的版本戳；下次检查据此判断是否要重读。
        stamp: crate::workspace::controller::FsStamp,
        text: String,
    },
    /// 后台测好的 md 块固有宽度（`rev` 是测量时块的版本）。
    MarkdownMeasured {
        workspace: PathBuf,
        panel: String,
        rev: u64,
        natural: u32,
    },
    /// A workspace's panels read from disk when it opened.
    Restored {
        /// The workspace, e.g. "/w".
        workspace: PathBuf,
        /// Its panels as they were when gsdv last ran.
        saved: super::saved::SavedPanels,
    },
    /// A panel a document refers to was read after a click on the reference.
    Opened {
        /// The workspace it opens in, e.g. "/w".
        workspace: PathBuf,
        /// The panel, e.g. "panel:0b8e…".
        saved: super::saved::SavedPanel,
    },
    /// A Markdown file that is not in the document tree was read, e.g. one of a `docs/` folder.
    Document {
        /// The workspace it shows in, e.g. "/w".
        workspace: PathBuf,
        /// The file.
        document: super::model::ShownDocument,
        /// Title, e.g. "docs/x.md".
        title: String,
        /// Its text.
        text: String,
        /// How it shows.
        how: ShowHow,
    },
    /// A clicked figure with the files it names read: it shows over the whole screen.
    Figure {
        /// The workspace it was clicked in.
        workspace: PathBuf,
        /// Title, e.g. "Full screen · Esc closes".
        title: String,
        /// One fenced block.
        markdown: String,
    },
    /// 用户操作（作用于 active workspace）。
    Ui(PanelUiCommand),
    /// 前端按当前窗口重算的面板视口（变化时投递；回执里告诉 agent）。
    Viewports(PanelViewports),
}

/// How a document read from its file shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowHow {
    /// In place of whatever covers the panels: a click in the 文档 tab.
    Alone,
    /// Over the text it was clicked in, which closing leads back to.
    Over,
    /// Where it already shows, with its new text; nothing once it is closed.
    Refresh,
}

/// 用户对面板的操作。
#[derive(Debug, Clone, PartialEq)]
pub enum PanelUiCommand {
    Select(String),
    Cycle {
        forward: bool,
    },
    Close(String),
    SetLayout {
        id: String,
        layout: PanelLayout,
    },
    SetSplit {
        id: String,
        fraction: f32,
    },
    Hide(String),
    /// 重新显示被收起的前台面板。
    Show,
    /// Show a node's document in a panel, e.g. a click on it in the 文档 tab. The app does it.
    ShowDocument(String),
    /// 「Agent」 in the panel of a document: its N opens in the center, created when there is none.
    OpenDocumentAgent(String),
    /// Show a Markdown file of a `docs/` folder in a panel, by its path (joinable with the
    /// workspace path). The app does it.
    ShowFile(PathBuf),
    /// Close the document's panel and open its editor in the center. The app does it.
    EditDocument(String),
    /// Show a figure over the whole screen, e.g. a click on it. The app does it.
    ShowFigure(super::figure::Figure),
    /// The same for a chart block of a panel, by its content revision. The app does it.
    ShowChart(u64),
    /// Open what a text refers to over it ([`markdoc::refs`]). The app does it.
    OpenReference {
        /// The file of the text; None for a text without one, e.g. an agent's panel.
        document: Option<PathBuf>,
        /// The reference, e.g. "docs/x.md", "panel:0b8e…".
        link: String,
    },
}

/// One `save` of a single command, taken when it arrived.
#[derive(Debug)]
pub struct SaveItem {
    /// Its place among the command's events, where its answer goes, e.g. 0.
    pub at: usize,
    /// The panel as it was.
    pub panel: super::model::Panel,
    /// The reference's UUID.
    pub uuid: String,
    /// The named repository, e.g. Some("app").
    pub repo: Option<String>,
}

/// The saves of a command that waits for its answer until they are done.
#[derive(Debug)]
pub struct SaveRequest {
    /// The command's workspace, e.g. "/w".
    pub workspace: PathBuf,
    /// What to save.
    pub items: Vec<SaveItem>,
    /// The answer so far; a save that fails is entered into it.
    pub report: AckReport,
    /// Where the answer goes.
    pub ack: AckSender,
}

struct ConnectionInfo {
    workspace: PathBuf,
    /// The producer's terminal from its scope, e.g. Some("agent:k13"); None without a scope.
    terminal: Option<String>,
    hello: PanelHello,
    /// 本连接写过的面板（断开时更新生命周期）。
    touched: BTreeSet<String>,
    /// 用户关掉的面板：本连接之后发给它们的事件全部丢弃（不让面板复活）。
    closed: BTreeSet<String>,
    /// 请求回执的连接：每个事件的结果（按到达顺序）。
    acks: Vec<EventAck>,
    /// Saves asked for on this connection, done when it ends.
    saves: Vec<SaveItem>,
}

/// 所有 workspace 的面板。
#[derive(Default)]
pub struct PanelHost {
    workspaces: HashMap<PathBuf, WorkspacePanels>,
    connections: HashMap<u64, ConnectionInfo>,
    /// 任何可见变化递增：前端据此判断是否重绘。
    rev: u64,
    /// 前端最近报告的面板视口（不影响绘制，不递增 `rev`）。
    viewports: PanelViewports,
    /// Saves for the app to do.
    saves: Vec<SaveRequest>,
}

/// 事件是否改变面板内容（不含标题 / 位置 / 状态 / 关闭）。
///
/// 适用场景：单次命令更新被收起的面板时决定是否重新显示。示例：`insert` -> true，`status` -> false。
fn changes_content(op: &super::protocol::PanelOp) -> bool {
    use super::protocol::PanelOp;
    matches!(
        op,
        PanelOp::Layout {
            blocks: Some(_),
            ..
        } | PanelOp::Set { .. }
            | PanelOp::Append { .. }
            | PanelOp::Insert { .. }
            | PanelOp::Remove { .. }
    )
}

/// 作用域：`GSDV_PANEL_SCOPE` 的 JSON（`{"workspace": ..., "terminal": ...}`）。
pub fn scope_value(workspace: &Path, terminal: &str) -> String {
    serde_json::json!({"workspace": workspace.display().to_string(), "terminal": terminal})
        .to_string()
}

/// The terminal named by a `GSDV_PANEL_SCOPE`. Example: `{"terminal":"agent:k1",…}` ->
/// Some("agent:k1"); no scope or no terminal -> None.
fn scope_terminal(scope: Option<&str>) -> Option<String> {
    let value = serde_json::from_str::<Value>(scope?).ok()?;
    value
        .get("terminal")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn scope_workspace(scope: Option<&str>) -> Option<PathBuf> {
    let value = serde_json::from_str::<Value>(scope?).ok()?;
    value
        .get("workspace")
        .and_then(Value::as_str)
        .map(PathBuf::from)
}

impl PanelHost {
    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// workspace 的面板（没有返回 `None`）。
    pub fn workspace(&self, path: &Path) -> Option<&WorkspacePanels> {
        self.workspaces
            .get(path)
            .filter(|panels| !panels.is_empty())
    }

    /// 前端最近报告的面板视口（前端据此判断是否需要重新投递）。
    ///
    /// 适用场景：每帧比较新算的视口。示例：窗口没变 -> 与新值相等，不投递。
    pub fn viewports(&self) -> &PanelViewports {
        &self.viewports
    }

    /// Show a document over the panels of `workspace`; returns the background work.
    pub fn show_document(
        &mut self,
        workspace: &Path,
        document: super::model::ShownDocument,
        title: String,
        text: String,
        now: Instant,
    ) -> Vec<PanelWork> {
        let panels = self.workspaces.entry(workspace.to_path_buf()).or_default();
        let work = panels.show_document(document, title, text, now);
        self.bump();
        work
    }

    /// The user opened the agent of `terminal`, whose document is `node`: see
    /// [`WorkspacePanels::follow`]. Example: ("/w", "agent:n6", Some("shop#p1/t2")) while a panel
    /// of n5 shows -> n6's latest panel in front.
    pub fn follow(
        &mut self,
        workspace: &Path,
        terminal: &str,
        node: Option<&str>,
    ) -> super::model::Followed {
        let Some(panels) = self.workspaces.get_mut(workspace) else {
            return super::model::Followed::Stays;
        };
        let followed = panels.follow(terminal, node);
        self.bump();
        followed
    }

    /// The document just shown in `workspace` stands in for a panel its agent does not have.
    pub fn stand_in(&mut self, workspace: &Path) {
        if let Some(panels) = self.workspaces.get_mut(workspace) {
            panels.stand_in();
        }
    }

    /// Bring a document shown in `workspace` to `text`; returns the background work.
    pub fn update_document(
        &mut self,
        workspace: &Path,
        document: &super::model::ShownDocument,
        text: &str,
        now: Instant,
    ) -> Vec<PanelWork> {
        let panels = self.workspaces.get_mut(workspace);
        let work = panels.and_then(|panels| panels.update_document(document, text, now));
        if work.is_some() {
            self.bump();
        }
        work.unwrap_or_default()
    }

    /// Close whatever covers the panels of `workspace`; returns the background work.
    pub fn uncover(&mut self, workspace: &Path) -> Vec<PanelWork> {
        let panels = self.workspaces.get_mut(workspace);
        let work = panels.map(WorkspacePanels::uncover).unwrap_or_default();
        self.bump();
        work
    }

    /// The saves asked for since the last call, for the app to do in the background.
    pub fn take_saves(&mut self) -> Vec<SaveRequest> {
        std::mem::take(&mut self.saves)
    }

    fn bump(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    /// 处理一个面板事件。`known` 是现有 workspace 路径，`active` 是当前 workspace。
    /// 返回需要后台执行的工作（附带所属 workspace）。
    pub fn handle(
        &mut self,
        event: PanelAppEvent,
        known: &[&Path],
        active: Option<&Path>,
        now: Instant,
    ) -> Vec<(PathBuf, PanelWork)> {
        let mut work = Vec::new();
        match event {
            PanelAppEvent::Connected { conn, hello } => {
                let workspace = scope_workspace(hello.scope.as_deref())
                    .filter(|path| known.contains(&path.as_path()))
                    .or_else(|| active.map(Path::to_path_buf));
                if let Some(workspace) = workspace {
                    self.connections.insert(
                        conn,
                        ConnectionInfo {
                            workspace,
                            terminal: scope_terminal(hello.scope.as_deref()),
                            hello,
                            touched: BTreeSet::new(),
                            closed: BTreeSet::new(),
                            acks: Vec::new(),
                            saves: Vec::new(),
                        },
                    );
                }
            }
            PanelAppEvent::Batch { conn, events } => {
                let Some(info) = self.connections.get_mut(&conn) else {
                    return work;
                };
                let panels = self.workspaces.entry(info.workspace.clone()).or_default();
                let base = info.hello.cwd.as_deref().map(Path::new);
                let strict = info.hello.ack;
                // Whether the sender is told of each refusal and is there to correct it.
                let answered = strict && info.hello.oneshot;
                for event in events {
                    match event {
                        Ok(event) => {
                            let target = event
                                .panel
                                .clone()
                                .unwrap_or_else(|| info.hello.panel.clone());
                            if info.closed.contains(&target) {
                                if strict {
                                    info.acks.push(EventAck::rejected(
                                        format!("panel `{target}` was closed by the user"),
                                        Some("open it again with `gsdv panel open`".into()),
                                    ));
                                }
                                continue;
                            }
                            let closing = matches!(event.op, super::protocol::PanelOp::Close);
                            let save = match &event.op {
                                super::protocol::PanelOp::Save { uuid, repo } if strict => {
                                    Some((uuid.clone(), repo.clone()))
                                }
                                _ => None,
                            };
                            // 单次命令改了内容：这是 agent 对用户刚才输入的回答，被收起的面板重新显示。
                            let answers = info.hello.oneshot && changes_content(&event.op);
                            let front = panels.active_id().map(str::to_owned);
                            let faults = panels.faults(&target);
                            let (items, result) =
                                panels.apply_checked(event, &info.hello.panel, base, now, strict);
                            // A command reads its own refusal and corrects it: the panel says
                            // nothing. A stream has no reader: the panel shows what was refused
                            // until an update applies again.
                            match result {
                                Ok(()) => panels.set_faults(&target, (0, None)),
                                Err(_) if answered => panels.set_faults(&target, faults),
                                Err(_) => {}
                            }
                            // The answer, a new or a failed panel shows: what covers it goes.
                            // A figure over the whole screen stays: the user is looking at it.
                            if panels.over_id().is_some_and(|over| over != target)
                                && !panels.active().is_some_and(|panel| panel.full)
                                && ((answers && result.is_ok())
                                    || panels.active_id() != front.as_deref())
                            {
                                let items = panels.uncover();
                                work.extend(
                                    items.into_iter().map(|item| (info.workspace.clone(), item)),
                                );
                            }
                            if answers
                                && result.is_ok()
                                && panels.panel(&target).is_some_and(|panel| panel.hidden)
                            {
                                panels.select(&target);
                            }
                            for item in items {
                                work.push((info.workspace.clone(), item));
                            }
                            if result.is_ok()
                                && let Some(terminal) = info.terminal.as_deref()
                            {
                                panels.set_terminal(&target, terminal);
                            }
                            if let Some((uuid, repo)) = save
                                && result.is_ok()
                                && let Some(panel) = panels.panel(&target)
                            {
                                info.saves.push(SaveItem {
                                    at: info.acks.len(),
                                    panel: panel.clone(),
                                    uuid,
                                    repo,
                                });
                            }
                            if strict {
                                info.acks.push(match result {
                                    Ok(()) => EventAck::ok(),
                                    Err(error) => EventAck::rejected(error.message, error.hint),
                                });
                                if !closing && panels.panel(&target).is_none() {
                                    // 被拒绝（面板不存在）或已关闭：不改生命周期。
                                    continue;
                                }
                            }
                            if closing {
                                info.touched.remove(&target);
                            } else if info.hello.oneshot {
                                // 单次命令写的面板没有流式生产者：静态、不计时。
                                panels.mark_static(&target);
                            } else if info.touched.insert(target.clone()) {
                                panels.producer_attached(&target);
                            }
                        }
                        Err(error) => {
                            if strict {
                                info.acks.push(EventAck::rejected(error.0.clone(), None));
                            }
                            if !answered {
                                panels.record_invalid(&info.hello.panel, error.0);
                            }
                        }
                    }
                }
                self.bump();
            }
            PanelAppEvent::Disconnected { conn, clean, ack } => {
                let mut info = self.connections.remove(&conn);
                let saves = info
                    .as_mut()
                    .map(|info| std::mem::take(&mut info.saves))
                    .unwrap_or_default();
                if let Some(ack) = ack {
                    // 不在任何 workspace 上的连接（没有 active workspace）没有结果：回空列表。
                    let report = info
                        .as_ref()
                        .map_or_else(AckReport::default, |info| AckReport {
                            acks: info.acks.clone(),
                            viewport: self.viewports.lookup(
                                &info.workspace,
                                self.workspaces.get(&info.workspace),
                                &info.hello.panel,
                            ),
                        });
                    match info.as_ref().filter(|_| !saves.is_empty()) {
                        Some(info) => self.saves.push(SaveRequest {
                            workspace: info.workspace.clone(),
                            items: saves,
                            report,
                            ack,
                        }),
                        None => ack.send(report),
                    }
                }
                let Some(info) = info else {
                    return work;
                };
                if info.hello.oneshot {
                    return work;
                }
                if let Some(panels) = self.workspaces.get_mut(&info.workspace) {
                    for panel in &info.touched {
                        panels.producer_detached(panel, clean, now);
                    }
                }
                self.bump();
            }
            PanelAppEvent::FileLoaded {
                workspace,
                panel,
                path,
                text,
                ..
            } => {
                if let Some(panels) = self.workspaces.get_mut(&workspace) {
                    let (changed, items) = panels.apply_file_text(&panel, &path, text);
                    work.extend(items.into_iter().map(|item| (workspace.clone(), item)));
                    if changed {
                        self.bump();
                    }
                }
            }
            PanelAppEvent::MarkdownMeasured {
                workspace,
                panel,
                rev,
                natural,
            } => {
                if let Some(panels) = self.workspaces.get_mut(&workspace)
                    && panels.apply_markdown_measure(&panel, rev, natural)
                {
                    self.bump();
                }
            }
            PanelAppEvent::Restored { workspace, saved } => {
                // Closed again before its files were read: nothing to bring back.
                if known.contains(&workspace.as_path()) && !saved.panels.is_empty() {
                    let panels = self.workspaces.entry(workspace.clone()).or_default();
                    let items = panels.restore(saved, now);
                    work.extend(items.into_iter().map(|item| (workspace.clone(), item)));
                    self.bump();
                }
            }
            PanelAppEvent::Opened { workspace, saved } => {
                if known.contains(&workspace.as_path()) {
                    let panels = self.workspaces.entry(workspace.clone()).or_default();
                    let items = panels.cover(saved, now);
                    work.extend(items.into_iter().map(|item| (workspace.clone(), item)));
                    self.bump();
                }
            }
            PanelAppEvent::Document {
                workspace,
                document,
                title,
                text,
                how,
            } => {
                if known.contains(&workspace.as_path()) {
                    let panels = self.workspaces.entry(workspace.clone()).or_default();
                    let items = match how {
                        ShowHow::Alone => Some(panels.show_document(document, title, text, now)),
                        ShowHow::Over => {
                            Some(panels.cover_with_document(document, title, text, now))
                        }
                        ShowHow::Refresh => panels.update_document(&document, &text, now),
                    };
                    if let Some(items) = items {
                        work.extend(items.into_iter().map(|item| (workspace.clone(), item)));
                        self.bump();
                    }
                }
            }
            PanelAppEvent::Figure {
                workspace,
                title,
                markdown,
            } => {
                if known.contains(&workspace.as_path()) {
                    let panels = self.workspaces.entry(workspace.clone()).or_default();
                    let items = panels.show_figure(title, markdown, now);
                    work.extend(items.into_iter().map(|item| (workspace.clone(), item)));
                    self.bump();
                }
            }
            PanelAppEvent::Viewports(viewports) => self.viewports = viewports,
            PanelAppEvent::Ui(command) => {
                let Some(active) = active else {
                    return work;
                };
                let Some(panels) = self.workspaces.get_mut(active) else {
                    return work;
                };
                // Folding or leaving the panel that covers the others closes it.
                let over = panels.over_id().map(str::to_owned);
                let command = match (command, over) {
                    (PanelUiCommand::Hide(id), Some(over)) if id == over => {
                        PanelUiCommand::Close(id)
                    }
                    (PanelUiCommand::Cycle { .. }, Some(over)) => PanelUiCommand::Close(over),
                    (command, _) => command,
                };
                let changed = match command {
                    PanelUiCommand::Select(id) => panels.select(&id),
                    PanelUiCommand::Cycle { forward } => panels.cycle(forward),
                    PanelUiCommand::Close(id) => {
                        for item in panels.close(&id) {
                            work.push((active.to_path_buf(), item));
                        }
                        // 墓碑：仍连着的生产者之后的事件不再让它复活。
                        for info in self.connections.values_mut() {
                            if info.workspace == active
                                && (info.touched.remove(&id) || info.hello.panel == id)
                            {
                                info.closed.insert(id.clone());
                            }
                        }
                        true
                    }
                    PanelUiCommand::SetLayout { id, layout } => panels.set_user_layout(&id, layout),
                    PanelUiCommand::SetSplit { id, fraction } => {
                        panels.set_user_split(&id, fraction)
                    }
                    PanelUiCommand::Hide(id) => panels.set_hidden(&id, true),
                    PanelUiCommand::Show => panels
                        .active_id()
                        .map(str::to_string)
                        .is_some_and(|id| panels.set_hidden(&id, false)),
                    PanelUiCommand::ShowDocument(_)
                    | PanelUiCommand::ShowFile(_)
                    | PanelUiCommand::EditDocument(_)
                    | PanelUiCommand::OpenDocumentAgent(_)
                    | PanelUiCommand::OpenReference { .. }
                    | PanelUiCommand::ShowFigure(_)
                    | PanelUiCommand::ShowChart(_) => false,
                };
                if changed {
                    self.bump();
                }
            }
        }
        self.retain_unreferenced_releases(&mut work);
        work
    }

    /// app 自己产生的面板事件（如 NMK 全局视图）：直接应用到 workspace 的面板 `panel`，不经连接；
    /// 面板没有流式生产者，标为静态。返回需要后台执行的工作与被拒事件的原因。
    ///
    /// 适用场景：drain 内投递后台算好的内容。示例：首个 `layout` -> 面板出现并成为前台。
    pub fn apply_owned(
        &mut self,
        workspace: &Path,
        panel: &str,
        events: Vec<PanelEvent>,
        now: Instant,
    ) -> (Vec<(PathBuf, PanelWork)>, Vec<String>) {
        let panels = self.workspaces.entry(workspace.to_path_buf()).or_default();
        let mut work = Vec::new();
        let mut errors = Vec::new();
        for event in events {
            let (items, result) = panels.apply_checked(event, panel, None, now, false);
            work.extend(
                items
                    .into_iter()
                    .map(|item| (workspace.to_path_buf(), item)),
            );
            if let Err(error) = result {
                errors.push(error.message);
            }
        }
        panels.mark_static(panel);
        self.bump();
        self.retain_unreferenced_releases(&mut work);
        (work, errors)
    }

    /// workspace 关闭：丢弃它的全部面板与连接（之后这些连接的事件被忽略）。
    /// 返回需要停止 / 释放的后台工作（md 轮询、data URL 图片）。
    pub fn remove_workspace(&mut self, workspace: &Path) -> Vec<PanelWork> {
        self.connections
            .retain(|_, info| info.workspace.as_path() != workspace);
        let Some(mut panels) = self.workspaces.remove(workspace) else {
            return Vec::new();
        };
        let mut work = Vec::new();
        for id in panels.panel_ids() {
            work.extend(panels.close(&id));
        }
        self.bump();
        let mut tagged = work
            .into_iter()
            .map(|item| (workspace.to_path_buf(), item))
            .collect::<Vec<_>>();
        self.retain_unreferenced_releases(&mut tagged);
        tagged.into_iter().map(|(_, item)| item).collect()
    }

    /// 同一 data URL 图片可能被别的面板引用：仍被引用的不释放。
    fn retain_unreferenced_releases(&self, work: &mut Vec<(PathBuf, PanelWork)>) {
        if !work
            .iter()
            .any(|(_, item)| matches!(item, PanelWork::ReleaseImage { .. }))
        {
            return;
        }
        let mut referenced = BTreeSet::new();
        for panels in self.workspaces.values() {
            for panel in panels.all() {
                super::model::collect_data_images(&panel.blocks, &mut referenced);
            }
        }
        work.retain(|(_, item)| match item {
            PanelWork::ReleaseImage { path } => !referenced.contains(path),
            _ => true,
        });
    }

    /// 有正在运行的面板（需要每秒刷新时长）。
    pub fn has_running_visible(&self, workspace: &Path) -> bool {
        self.workspace(workspace)
            .and_then(WorkspacePanels::visible)
            .is_some_and(|panel| !panel.finished())
    }
}

#[cfg(test)]
#[path = "host_test.rs"]
mod tests;
