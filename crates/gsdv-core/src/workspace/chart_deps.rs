//! Files read by chart blocks (`file=` specs, fetch data), checked only at explicit moments.
//!
//! Nothing polls: a check stats every registered file once in the background and publishes
//! the blocks whose files changed. GUI and TUI each own one registry.
use crate::workspace::controller::FileCheckMode;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use termchart::source::Dep;

/// Registered dependencies and the check in flight.
#[derive(Default)]
struct Shared {
    /// (Document, block) → resolved file dependencies.
    entries: HashMap<(ChartDepOwner, u64), Vec<Dep>>,
    /// A background check is running.
    checking: bool,
    /// Strongest check requested while one was running; runs right after it.
    pending: Option<FileCheckMode>,
    /// Optional UI wake after publishing a batch.
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// 最多登记的文件数（超出的块不自动刷新，防止病态文档让一次检查变重）。
pub const MAX_TRACKED_FILES: usize = 512;

/// 依赖所属的图表块集合。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ChartDepOwner {
    /// GUI 文档预览（按 workspace 路径路由）。
    Markdown { workspace: PathBuf },
    /// TUI Markdown 工作台。
    Tui { workbench: String },
}

/// Chart file dependencies of one frontend.
#[derive(Clone)]
pub struct ChartDeps {
    /// Registry shared with the background check.
    shared: Arc<Mutex<Shared>>,
    /// Runtime that runs the stat pass.
    runtime: Arc<tokio::runtime::Runtime>,
    /// Sends one owner's changed block ids to the frontend queue.
    publish: Arc<dyn Fn(ChartDepOwner, Vec<u64>) + Send + Sync>,
}
impl ChartDeps {
    /// Attach the workspace event publisher, e.g. changed file → invalidate matching blocks.
    pub fn new(
        runtime: Arc<tokio::runtime::Runtime>,
        publish: impl Fn(ChartDepOwner, Vec<u64>) + Send + Sync + 'static,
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

    /// 登记（替换）一个块的依赖；没有依赖时移除。
    pub fn track(&self, owner: ChartDepOwner, id: u64, deps: Vec<Dep>) {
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
        if total + deps.len() > MAX_TRACKED_FILES {
            return;
        }
        shared.entries.insert(key, deps);
    }

    /// 只保留 `owner` 里仍存在的块。
    pub fn retain(&self, owner: &ChartDepOwner, alive: impl Fn(u64) -> bool) {
        if let Ok(mut shared) = self.shared.lock() {
            shared
                .entries
                .retain(|(other, id), _| other != owner || alive(*id));
        }
    }

    /// 移除一个块（事件到达时块已不存在）。
    pub fn forget(&self, owner: &ChartDepOwner, id: u64) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.entries.remove(&(owner.clone(), id));
        }
    }

    /// Stat once now: `Stat` publishes blocks whose files changed, `Force` publishes all.
    ///
    /// Example: window regains focus after `sales.csv` was saved -> its chart rebuilds.
    pub fn check(&self, mode: FileCheckMode) {
        let Ok(mut shared) = self.shared.lock() else {
            return;
        };
        if shared.entries.is_empty() {
            return;
        }
        if shared.checking {
            shared.pending = shared.pending.max(Some(mode));
            return;
        }
        shared.checking = true;
        drop(shared);
        self.spawn_check(mode);
    }

    /// One pass: returns the blocks to rebuild and drops their registration (rebuilt blocks
    /// register their fresh stamps again).
    ///
    /// Example: `Stat` with `a.json` untouched -> empty.
    pub fn check_once(&self, mode: FileCheckMode) -> Vec<(ChartDepOwner, u64)> {
        crate::workspace::controller::note_file_check("fs.check_charts");
        let snapshot: Vec<((ChartDepOwner, u64), Vec<Dep>)> = match self.shared.lock() {
            Ok(shared) => shared
                .entries
                .iter()
                .map(|(key, deps)| (key.clone(), deps.clone()))
                .collect(),
            Err(_) => return Vec::new(),
        };
        let changed: Vec<(ChartDepOwner, u64)> = snapshot
            .into_iter()
            .filter(|(_, deps)| {
                mode == FileCheckMode::Force || termchart::source::deps_changed(deps)
            })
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

    /// Run [`ChartDeps::check_once`] off the UI thread, publish, then run a pending check.
    fn spawn_check(&self, mode: FileCheckMode) {
        let deps = self.clone();
        crate::task::spawn_on(&self.runtime, async move {
            let mut mode = mode;
            loop {
                let pass = deps.clone();
                let changed = crate::task::spawn_blocking(move || pass.check_once(mode))
                    .await
                    .unwrap_or_default();
                let (wake, next) = {
                    let Ok(mut shared) = deps.shared.lock() else {
                        return;
                    };
                    let next = shared.pending.take();
                    shared.checking = next.is_some();
                    (shared.wake.clone(), next)
                };
                if !changed.is_empty() {
                    let mut grouped: HashMap<ChartDepOwner, Vec<u64>> = HashMap::new();
                    for (owner, id) in changed {
                        grouped.entry(owner).or_default().push(id);
                    }
                    for (owner, ids) in grouped {
                        (deps.publish)(owner, ids);
                    }
                    if let Some(wake) = wake {
                        wake();
                    }
                }
                match next {
                    Some(pending) => mode = pending,
                    None => return,
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "chart_deps_test.rs"]
mod tests;
