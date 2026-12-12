//! NMK 全局视图面板的投递：打开、NMK 状态变化后合并重算、原地 `set` 更新。
//!
//! 事件驱动、不轮询：台账写入（`ledger_rev`）或 journal 事件（`nmk_journal::revision`）在 drain
//! 里被看到时标脏；面板可见才在合并延迟后拷快照、后台读 journal 并计算，结果回到 drain 投递。
use super::*;
use crate::nmk_overview::{self, Overview, Snapshot, request::Reply};

/// 状态变化到重算的合并延迟：连续的变化只算一次。
const COALESCE: Duration = Duration::from_millis(500);

/// 投递给 drain 的全局视图事件。
pub enum OverviewEvent {
    /// 打开（或带到前台并刷新）工作区的全局视图面板；CLI 请求带回复。
    Open {
        /// 工作区根。
        workspace: PathBuf,
        /// 面板 id，例：`nmk-overview`。
        panel: String,
        /// CLI 的回复通道；前端入口为 `None`。
        reply: Option<oneshot::Sender<Reply>>,
    },
    /// 只要 Markdown（`gsdv nmk overview --markdown`）。
    Markdown {
        /// 工作区根。
        workspace: PathBuf,
        /// CLI 的回复通道。
        reply: oneshot::Sender<Reply>,
    },
    /// 合并延迟结束：这个面板可以重算了。
    Due {
        /// 工作区根。
        workspace: PathBuf,
        /// 面板 id。
        panel: String,
    },
    /// 后台算完一次。
    Computed {
        /// 工作区根。
        workspace: PathBuf,
        /// 面板 id。
        panel: String,
        /// 计算结果。
        overview: Box<Overview>,
    },
}

/// 一个面板在途的工作：同一面板同时最多一个。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    /// 没有在途工作。
    Idle,
    /// 合并计时中，结束时投递 `Due`。
    Timer,
    /// 后台计算中，结束时投递 `Computed`。
    Computing,
}

/// 一个打开的全局视图面板的更新状态。
struct Subscription {
    /// 工作区根。
    workspace: PathBuf,
    /// 面板 id。
    panel: String,
    /// 上次开始计算之后 NMK 状态又变了。
    dirty: bool,
    /// 在途的工作。
    pending: Pending,
    /// 上次投递的内容（`set` 的比较基准）；还没投递过为 `None`。
    last: Option<Overview>,
}

/// 所有打开的全局视图面板（运行时状态，不持久化）。
#[derive(Default)]
pub struct Overviews {
    /// 各面板，按打开顺序。
    subs: Vec<Subscription>,
    /// 上次看到的 (台账版本, journal 版本)。
    seen: (u64, u64),
}

impl Overviews {
    /// 面板的下标。例：(/w, nmk-overview) -> `Some(0)`。
    fn find(&self, workspace: &Path, panel: &str) -> Option<usize> {
        self.subs
            .iter()
            .position(|sub| sub.workspace == workspace && sub.panel == panel)
    }
}

/// 全局视图面板的 drain 侧操作。
impl WorkspaceController {
    /// 处理一个全局视图事件（drain 内：只改内存状态，读 journal 与计算在后台）。
    ///
    /// 例：`Open` -> 回复 `{"panel": "nmk-overview"}`，后台算完后面板出现。
    pub fn handle_overview_event(&mut self, event: OverviewEvent) {
        match event {
            OverviewEvent::Open {
                workspace,
                panel,
                reply,
            } => {
                let result = self.open_overview(&workspace, &panel);
                if let Some(reply) = reply {
                    let _ = reply.send(result.map(|()| serde_json::json!({"panel": panel})));
                }
            }
            OverviewEvent::Markdown { workspace, reply } => {
                match self.overview_snapshot(&workspace) {
                    Ok(snapshot) => {
                        crate::task::spawn_on(&self.workspace.background_runtime, async move {
                            let done = tokio::task::spawn_blocking(move || compute(&snapshot))
                                .await
                                .map(|overview| serde_json::Value::String(overview.markdown()))
                                .map_err(|error| error.to_string());
                            let _ = reply.send(done);
                        });
                    }
                    Err(error) => {
                        let _ = reply.send(Err(error));
                    }
                }
            }
            OverviewEvent::Due { workspace, panel } => {
                let Some(at) = self.overviews.find(&workspace, &panel) else {
                    return;
                };
                self.overviews.subs[at].pending = Pending::Idle;
                // 计时期间被收起或切走：保持脏，等再次可见时由 wake 重新计时。
                if self.overviews.subs[at].dirty && self.overview_visible(&workspace, &panel) {
                    self.compute_overview(at);
                }
            }
            OverviewEvent::Computed {
                workspace,
                panel,
                overview,
            } => self.deliver_overview(&workspace, &panel, *overview),
        }
    }

    /// drain 处理完一个事件后调用：NMK 状态变了（`nmk` 为 NMK 事件或需求重载，或台账 / journal
    /// 版本前进）就把面板标脏，再为可见的脏面板起合并计时。
    ///
    /// 例：k1 变忙（journal 多一行）-> 面板标脏，500 ms 后重算。
    pub fn observe_overviews(&mut self, nmk: bool) {
        if self.overviews.subs.is_empty() {
            return;
        }
        let seen = (self.workspace.ledger_rev, crate::nmk_journal::revision());
        if nmk || seen != self.overviews.seen {
            self.overviews.seen = seen;
            for sub in &mut self.overviews.subs {
                sub.dirty = true;
            }
        }
        self.wake_overviews();
    }

    /// 注销失效的面板（工作区已关，或投递过而用户关掉了它），再为可见的脏面板起合并计时。
    ///
    /// 例：面板被收起时标脏 -> 不算；F3 重新显示后的下一个事件起计时。
    pub fn wake_overviews(&mut self) {
        let parts = &mut *self;
        let (panels, runtime) = (&parts.panels, &parts.workspace);
        parts.overviews.subs.retain(|sub| {
            let exists = panels
                .workspace(&sub.workspace)
                .and_then(|found| found.panel(&sub.panel))
                .is_some();
            runtime.slot_index_by_path(&sub.workspace).is_some()
                && (sub.last.is_none() || exists || sub.pending == Pending::Computing)
        });
        for at in 0..self.overviews.subs.len() {
            let sub = &self.overviews.subs[at];
            if sub.pending != Pending::Idle || !sub.dirty {
                continue;
            }
            let (workspace, panel) = (sub.workspace.clone(), sub.panel.clone());
            if sub.last.is_none() {
                self.compute_overview(at);
            } else if self.overview_visible(&workspace, &panel) {
                self.overviews.subs[at].pending = Pending::Timer;
                let tx = self.events.clone();
                crate::task::spawn_on(&self.workspace.background_runtime, async move {
                    tokio::time::sleep(COALESCE).await;
                    let _ = tx.send(AppEvent::NmkOverview(OverviewEvent::Due {
                        workspace,
                        panel,
                    }));
                });
            }
        }
    }

    /// 拷快照，后台读 journal 并计算一次。
    ///
    /// 例：Due 到达且面板在前台 -> 一次后台计算，结果以 `Computed` 回到 drain。
    pub fn compute_overview(&mut self, at: usize) {
        let sub = &self.overviews.subs[at];
        let (workspace, panel) = (sub.workspace.clone(), sub.panel.clone());
        let Ok(snapshot) = self.overview_snapshot(&workspace) else {
            return;
        };
        let sub = &mut self.overviews.subs[at];
        sub.dirty = false;
        sub.pending = Pending::Computing;
        let tx = self.events.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let Ok(overview) = tokio::task::spawn_blocking(move || compute(&snapshot)).await else {
                return;
            };
            let _ = tx.send(AppEvent::NmkOverview(OverviewEvent::Computed {
                workspace,
                panel,
                overview: Box::new(overview),
            }));
        });
    }

    /// 打开一个面板：登记（已登记的标脏并带到前台），立即开始第一次计算。
    ///
    /// NMK 运行时不依赖视图，所以不要求工作区正显示 N:M:K。
    /// 例：没在 gsdv 里打开的目录 -> `Err("… is not open in gsdv")`。
    pub fn open_overview(&mut self, workspace: &Path, panel: &str) -> Result<(), String> {
        if self.workspace.slot_index_by_path(workspace).is_none() {
            return Err(format!("{} is not open in gsdv", workspace.display()));
        }
        match self.overviews.find(workspace, panel) {
            Some(at) => {
                self.overviews.subs[at].dirty = true;
                let active = self.active_workspace();
                if self.workspace.slots[active].data.path == workspace {
                    let select = crate::panel::host::PanelUiCommand::Select(panel.to_owned());
                    self.handle_panel_event(PanelAppEvent::Ui(select));
                }
            }
            None => self.overviews.subs.push(Subscription {
                workspace: workspace.to_path_buf(),
                panel: panel.to_owned(),
                dirty: true,
                pending: Pending::Idle,
                last: None,
            }),
        }
        // 用户要看：不等合并计时；在途时它回来后再算一次。
        if let Some(at) = self.overviews.find(workspace, panel)
            && self.overviews.subs[at].pending == Pending::Idle
        {
            self.compute_overview(at);
        }
        Ok(())
    }

    /// 投递一次计算结果：第一次（或面板被替换后）发 `layout`，之后只对变了的块发 `set`。
    ///
    /// 例：只有 c12 多了阻塞项 -> 三四个 `set`；用户已关掉面板 -> 丢弃并注销。
    pub fn deliver_overview(&mut self, workspace: &Path, panel: &str, overview: Overview) {
        let Some(at) = self.overviews.find(workspace, panel) else {
            return;
        };
        self.overviews.subs[at].pending = Pending::Idle;
        let exists = self
            .panels
            .workspace(workspace)
            .and_then(|panels| panels.panel(panel))
            .is_some();
        let events = match &self.overviews.subs[at].last {
            Some(_) if !exists => {
                self.overviews.subs.remove(at);
                return;
            }
            Some(previous) => overview.set_events(previous),
            None => vec![overview.layout_event()],
        };
        self.overviews.subs[at].last = Some(overview);
        let events: Vec<_> = events
            .iter()
            .filter_map(|event| crate::panel::protocol::parse_event(event).ok())
            .collect();
        if !events.is_empty() {
            let (work, errors) = self
                .panels
                .apply_owned(workspace, panel, events, Instant::now());
            for error in errors {
                log::warn!("nmk overview panel {panel}: {error}");
            }
            self.sync_live_panel_overlay();
            self.render_dirty = true;
            for (workspace, item) in work {
                self.dispatch_panel_work(workspace, item);
            }
        }
        self.wake_overviews();
    }

    /// 面板正在被看：工作区在前台，且它是该工作区前台、未收起的面板。
    ///
    /// 例：用户切到另一个面板标签 -> false。
    pub fn overview_visible(&self, workspace: &Path, panel: &str) -> bool {
        let active = self
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| slot.data.path.as_path());
        active == Some(workspace)
            && self
                .panels
                .workspace(workspace)
                .and_then(WorkspacePanels::visible)
                .is_some_and(|visible| visible.id == panel)
    }

    /// 从台账与最新一次需求加载拷出计算输入（O(变更数 + 节点数)，图是 Arc）。
    ///
    /// 例：工作区没打开 -> `Err`。
    pub fn overview_snapshot(&self, workspace: &Path) -> Result<Snapshot, String> {
        let index = self
            .workspace
            .slot_index_by_path(workspace)
            .ok_or_else(|| format!("{} is not open in gsdv", workspace.display()))?;
        let slot = &self.workspace.slots[index];
        let (requirements, facts) = slot
            .nmk
            .as_ref()
            .map(|view| (view.requirements.clone(), view.facts.clone()))
            .unwrap_or_default();
        let mut ledger = nmk_overview::Ledger::from_state(&slot.data.nmk);
        // 「空闲 · 未交付」（O-29）与在等什么（worktree 排队 O-47、hold 等的变更 / 决策 O-53）是运行时
        // 状态，不在台账里。
        for worker in &mut ledger.workers {
            worker.undelivered = self
                .workspace
                .nmk_undelivered(workspace, &worker.id)
                .map(str::to_owned);
            worker.waiting = self.workspace.nmk_wait_status(workspace, &worker.id);
        }
        // 本地目标分支落后远端（O-64）同样是运行时状态（最近一次只读 fetch）。
        ledger.remotes = self.workspace.nmk_remote_hints(workspace);
        Ok(Snapshot {
            workspace: workspace.to_path_buf(),
            ledger,
            requirements,
            facts,
        })
    }
}

/// 后台：读 journal 尾部并计算。阻塞 IO。例：没有 journal -> K 时间线为空。
fn compute(snapshot: &Snapshot) -> Overview {
    let activity = nmk_overview::journal::read_tail(&snapshot.workspace);
    nmk_overview::build(snapshot, &activity, crate::file_sink::now_ms())
}
