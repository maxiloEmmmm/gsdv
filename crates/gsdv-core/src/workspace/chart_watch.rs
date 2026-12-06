//! Tracks chart data files and reports changed blocks to the owning workspace.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use termchart::source::Dep;

/// File dependencies registered by each workspace and block.
#[derive(Default)]
struct Shared {
    /// (Document, block) → resolved file dependencies.
    entries: HashMap<(ChartWatchOwner, u64), Vec<Dep>>,
    /// A nonempty registration set shares a single polling task.
    running: bool,
    /// Optional UI wake after publishing a batch.
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}
/// 轮询间隔：编辑器保存后半秒内刷新。
pub const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// 最多观察的文件数（超出的块不自动刷新，防止病态文档让轮询变重）。
pub const MAX_WATCHED_FILES: usize = 512;

/// 依赖所属的图表块集合。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ChartWatchOwner {
    /// GUI 文档预览（按 workspace 路径路由）。
    Markdown { workspace: PathBuf },
    /// TUI Markdown 工作台。
    Tui { workbench: String },
}

/// 外部文件观察（app 拥有一个，GUI 与 TUI 共用）。
#[derive(Clone)]
pub struct ChartFileWatch {
    shared: Arc<Mutex<Shared>>,
    runtime: Arc<tokio::runtime::Runtime>,
    publish: Arc<dyn Fn(ChartWatchOwner, Vec<u64>) + Send + Sync>,
}
impl ChartFileWatch {
    /// Attach the workspace event publisher, e.g. changed file → invalidate matching blocks.
    pub fn new(
        runtime: Arc<tokio::runtime::Runtime>,
        publish: impl Fn(ChartWatchOwner, Vec<u64>) + Send + Sync + 'static,
    ) -> Self {
        Self {
            shared: Arc::default(),
            runtime,
            publish: Arc::new(publish),
        }
    }

    /// Install the wake signal used after a batch, e.g. request an egui repaint.
    pub fn set_wake(&self, wake: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.wake = Some(Arc::new(wake));
        }
    }

    /// 登记（替换）一个块的依赖；没有依赖时移除。必要时启动轮询任务。
    pub fn watch(&self, owner: ChartWatchOwner, id: u64, deps: Vec<Dep>) {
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
    pub fn retain(&self, owner: &ChartWatchOwner, alive: impl Fn(u64) -> bool) {
        if let Ok(mut shared) = self.shared.lock() {
            shared
                .entries
                .retain(|(other, id), _| other != owner || alive(*id));
        }
    }

    /// 移除一个块（事件到达时块已不存在）。
    pub fn forget(&self, owner: &ChartWatchOwner, id: u64) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.entries.remove(&(owner.clone(), id));
        }
    }

    /// 检查一轮：返回版本戳变了的块（同时移除它们的登记，重建后重新登记）。
    pub fn poll_once(&self) -> Vec<(ChartWatchOwner, u64)> {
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
                    (watch.publish)(owner, ids);
                }
                if let Some(wake) = wake {
                    wake();
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "chart_watch_test.rs"]
mod tests;
