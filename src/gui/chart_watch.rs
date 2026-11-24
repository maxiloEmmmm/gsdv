//! ```` ```chart ```` 块引用的外部文件（`file=` spec、fetch 数据）改动后自动刷新。
//!
//! 只观察已经构建过的块（GUI：画到过视口里的预览块；TUI：Preview 模式的工作台）读过的文件：
//! 构建结果合并时 [`ChartFileWatch::watch`] 登记依赖，块消失时 [`ChartFileWatch::retain`] /
//! [`ChartFileWatch::forget`] 移除。登记非空时有一个后台任务每 [`POLL_INTERVAL`] 对这些文件做一次
//! `stat`（不读内容），版本戳（mtime + 长度）变了就投递 `AppEvent::ChartFilesChanged`；登记清空后
//! 任务退出。处理函数只把块标成"待重建"，重建与动画走原有的构建管线（TUI 与 GUI 相同）。

use super::AppEvent;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use termchart::source::Dep;

/// 轮询间隔：编辑器保存后半秒内刷新。
pub(super) const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// 最多观察的文件数（超出的块不自动刷新，防止病态文档让轮询变重）。
pub(super) const MAX_WATCHED_FILES: usize = 512;

/// 依赖所属的图表块集合。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum ChartWatchOwner {
    /// GUI 文档预览（按 workspace 路径路由）。
    Markdown { workspace: PathBuf },
    /// TUI Markdown 工作台。
    Tui { workbench: String },
}

#[derive(Default)]
struct Shared {
    entries: HashMap<(ChartWatchOwner, u64), Vec<Dep>>,
    running: bool,
    wake: Option<(
        eframe::egui::Context,
        crate::gui::repaint_gate::RepaintController,
    )>,
}

/// 外部文件观察（app 拥有一个，GUI 与 TUI 共用）。
#[derive(Clone)]
pub(super) struct ChartFileWatch {
    shared: Arc<Mutex<Shared>>,
    runtime: Arc<tokio::runtime::Runtime>,
    tx: super::AppEventSender,
}

impl ChartFileWatch {
    pub(super) fn new(runtime: Arc<tokio::runtime::Runtime>, tx: super::AppEventSender) -> Self {
        Self {
            shared: Arc::default(),
            runtime,
            tx,
        }
    }

    /// GUI：投递事件后唤醒 egui（TUI 的事件循环收到事件自己会醒）。
    pub(super) fn set_wake(
        &self,
        ctx: eframe::egui::Context,
        controller: crate::gui::repaint_gate::RepaintController,
    ) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.wake = Some((ctx, controller));
        }
    }

    /// 登记（替换）一个块的依赖；没有依赖时移除。必要时启动轮询任务。
    pub(super) fn watch(&self, owner: ChartWatchOwner, id: u64, deps: Vec<Dep>) {
        let Ok(mut shared) = self.shared.lock() else {
            return;
        };
        let key = (owner, id);
        if deps.is_empty() {
            shared.entries.remove(&key);
            return;
        }
        let total: usize = shared
            .entries
            .iter()
            .filter(|(other, _)| **other != key)
            .map(|(_, deps)| deps.len())
            .sum();
        if total + deps.len() > MAX_WATCHED_FILES {
            return;
        }
        shared.entries.insert(key, deps);
        if !shared.running {
            shared.running = true;
            drop(shared);
            self.spawn_poller();
        }
    }

    /// 只保留 `owner` 里仍存在的块。
    pub(super) fn retain(&self, owner: &ChartWatchOwner, alive: impl Fn(u64) -> bool) {
        if let Ok(mut shared) = self.shared.lock() {
            shared
                .entries
                .retain(|(other, id), _| other != owner || alive(*id));
        }
    }

    /// 移除一个块（事件到达时块已不存在）。
    pub(super) fn forget(&self, owner: &ChartWatchOwner, id: u64) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.entries.remove(&(owner.clone(), id));
        }
    }

    /// 已登记的块数（测试用）。
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.shared.lock().map_or(0, |shared| shared.entries.len())
    }

    /// 检查一轮：返回版本戳变了的块（同时移除它们的登记，重建后重新登记）。
    pub(super) fn poll_once(&self) -> Vec<(ChartWatchOwner, u64)> {
        let snapshot: Vec<((ChartWatchOwner, u64), Vec<Dep>)> = match self.shared.lock() {
            Ok(shared) => shared
                .entries
                .iter()
                .map(|(key, deps)| (key.clone(), deps.clone()))
                .collect(),
            Err(_) => return Vec::new(),
        };
        let changed: Vec<(ChartWatchOwner, u64)> = snapshot
            .into_iter()
            .filter(|(_, deps)| termchart::source::deps_changed(deps))
            .map(|(key, _)| key)
            .collect();
        if !changed.is_empty()
            && let Ok(mut shared) = self.shared.lock()
        {
            for key in &changed {
                shared.entries.remove(key);
            }
        }
        changed
    }

    fn spawn_poller(&self) {
        let watch = self.clone();
        self.runtime.spawn(async move {
            loop {
                tokio::time::sleep(POLL_INTERVAL).await;
                let poll = watch.clone();
                let changed = tokio::task::spawn_blocking(move || poll.poll_once())
                    .await
                    .unwrap_or_default();
                let wake = {
                    let Ok(mut shared) = watch.shared.lock() else {
                        return;
                    };
                    if shared.entries.is_empty() && changed.is_empty() {
                        shared.running = false;
                        return;
                    }
                    shared.wake.clone()
                };
                if changed.is_empty() {
                    continue;
                }
                let mut grouped: HashMap<ChartWatchOwner, Vec<u64>> = HashMap::new();
                for (owner, id) in changed {
                    grouped.entry(owner).or_default().push(id);
                }
                for (owner, ids) in grouped {
                    let _ = watch.tx.send(AppEvent::ChartFilesChanged { owner, ids });
                }
                if let Some((ctx, controller)) = wake {
                    controller.request_repaint(&ctx);
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "chart_watch_test.rs"]
mod tests;
