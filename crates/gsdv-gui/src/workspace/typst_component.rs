//! Typst 组件（`gsdv-typst` 侧车）的启动检查与自动下载：app 起来后一个后台异步任务（[`start`]）检查
//! `~/.gsdv/components/typst/<protocol_version>/`，没装好就下载、验证、安装（`typst_install`），失败按
//! [`BACKOFF`] 退避重试（下次启动也会再试）。它是组件状态唯一的来源：每次变化投递
//! `AppEvent::TypstComponent(`[`ComponentStatus`]`)`，app 只存状态（块上方的提示文字），变成就绪时
//! 重新提交 Typst 块。从不阻塞 UI。已装好时就绪后再静默检查一次更新（同一协议版本下的重新发布，
//! `typst_install::update`：清单没变只花一个 304，离线时什么都不说）。
//!
//! 什么时候不联网：设了 `GSDV_TYPST_BIN`（开发、测试直接指定可执行文件，就绪）；隔离运行（设了
//! `GSDV_STORE_PATH`）且没设 `GSDV_TYPST_DOWNLOAD_BASE`（只查本地，没装就报未安装）。

use crate::workspace::typst_install::{Update, install, install_dir, installed, update};
use crate::workspace::typst_release::{BASE_ENV, default_base, target, trusted_key};
use crate::workspace::typst_sidecar::BIN_ENV;
use gsdv_core::task::AsHandle;
use std::time::Duration;

/// 下载失败后的等待（依次；用完后一直用最后一个）。
const BACKOFF: [Duration; 4] = [
    Duration::from_secs(30),
    Duration::from_secs(120),
    Duration::from_secs(600),
    Duration::from_secs(1800),
];

/// 组件状态。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ComponentStatus {
    /// 正在检查本地安装。
    Checking,
    /// 正在下载归档（百分比）。
    Downloading(u8),
    /// 可用（装好了，或 `GSDV_TYPST_BIN` 指定了可执行文件）。
    Ready,
    /// 不可用：一行原因（未安装且不能下载、下载或验证失败等待重试）。
    Unavailable(String),
}

impl ComponentStatus {
    /// Typst 块上方的提示；就绪时 `None`（块按编译结果显示）。
    /// 示例：`Downloading(42)` -> `Some("Typst component downloading 42%")`；
    /// `Unavailable("offline")` -> `Some("Typst component unavailable: offline")`。
    pub(crate) fn notice(&self) -> Option<String> {
        match self {
            ComponentStatus::Checking => Some("Typst component: checking the installation".into()),
            ComponentStatus::Downloading(percent) => {
                Some(format!("Typst component downloading {percent}%"))
            }
            ComponentStatus::Ready => None,
            ComponentStatus::Unavailable(reason) => {
                Some(format!("Typst component unavailable: {reason}"))
            }
        }
    }
}

/// 状态回调：在后台任务上调用，只能投递事件。
pub(crate) type Report = Box<dyn Fn(ComponentStatus) + Send + Sync>;

/// 在 `runtime` 上启动检查 / 下载任务（分离；app 退出时随 runtime 结束）。
/// 示例：`start(&rt, Box::new(|s| tx.send(AppEvent::TypstComponent(s))))` -> 稍后 `Ready` 或下载进度。
pub(crate) fn start(runtime: &impl AsHandle, report: Report) {
    drop(gsdv_core::task::spawn_on(runtime, run(report)));
}

/// 检查、按需下载安装、失败退避重试，直到就绪或确定不能下载。
/// 示例：已装好 -> `Checking`、`Ready`；没装、能联网 -> `Checking`、`Downloading(0..=100)`、`Ready`。
async fn run(report: Report) {
    if std::env::var_os(BIN_ENV).is_some() {
        report(ComponentStatus::Ready);
        return;
    }
    let Some(dir) = install_dir() else {
        report(ComponentStatus::Unavailable(
            "not installed (no gsdv home directory)".into(),
        ));
        return;
    };
    report(ComponentStatus::Checking);
    let base = std::env::var(BASE_ENV).ok();
    let online = base.is_some() || std::env::var_os("GSDV_STORE_PATH").is_none();
    if installed(&dir).await {
        report(ComponentStatus::Ready);
        if online && let (Some(target), Ok(key)) = (target(), trusted_key()) {
            let base = base.unwrap_or_else(default_base);
            // 同一协议版本下的重新发布：静默更新；离线或出错时继续用装着的。
            match update(&dir, &base, &key, target).await {
                Ok(Update::Installed) => {
                    log::info!("Typst component updated in {}", dir.display())
                }
                Ok(Update::Unchanged) => log::debug!("Typst component is up to date"),
                Err(reason) => log::info!("Typst component update check skipped: {reason}"),
            }
        }
        return;
    }
    if !online {
        report(ComponentStatus::Unavailable(
            "not installed (downloads are off in isolated runs with GSDV_STORE_PATH)".into(),
        ));
        return;
    }
    let Some(target) = target() else {
        report(ComponentStatus::Unavailable(format!(
            "no build for {}-{}",
            std::env::consts::ARCH,
            std::env::consts::OS
        )));
        return;
    };
    let key = match trusted_key() {
        Ok(key) => key,
        Err(reason) => {
            report(ComponentStatus::Unavailable(reason));
            return;
        }
    };
    let base = base.unwrap_or_else(default_base);
    let progress = |percent| report(ComponentStatus::Downloading(percent));
    for attempt in 0.. {
        report(ComponentStatus::Downloading(0));
        match install(&dir, &base, &key, target, &progress).await {
            Ok(()) => {
                log::info!("Typst component installed into {}", dir.display());
                report(ComponentStatus::Ready);
                return;
            }
            Err(reason) => {
                log::warn!("Typst component download failed: {reason}");
                report(ComponentStatus::Unavailable(reason));
            }
        }
        let wait = BACKOFF[attempt.min(BACKOFF.len() - 1)];
        tokio::time::sleep(wait).await;
    }
}
