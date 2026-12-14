//! TeX 产物（公式、TikZ 图）在排版线程上的状态 [`TexWorker`]：一种快照与它的引擎池，按文档顺序排版。
//! `math_service` 的线程在第一份任务到达时建它（[`TexWorker::start`]），之后每份任务交给
//! [`TexWorker::typeset`]。
//!
//! - 快照（内嵌资源 `texbundle` 的 format + 导言区）建一次，几百毫秒的 CPU 活；建不出来时服务对每份任务
//!   回 `MathOutput::Unavailable`。
//! - 引擎池（[`TexItem::ENGINES`]，归属到引擎见 [`TexItem::engine`]）：公式两台（文档预览、Live Panel），
//!   TikZ 一台。引擎记着自上次恢复快照以来排过的项（`applied`）；新任务的键以它为前缀时只排后缀，
//!   否则恢复快照后从头重排。键是链式哈希（见 `markdown_math`），所以同一个键的结果与在哪个文档里排无关，
//!   前缀结果直接复用。
//! - 看门狗：每项 [`TexItem::TIME_LIMIT`]，超时经 `Engine::interrupt_handle` 打断
//!   （texmath 回 `Fatal`，引擎已恢复快照）。

use crate::workspace::math_service::{FormulaKey, MathFormula, MathJob, MathTarget, TypesetThread};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use texmath::{Diagnostic, Engine, MathBox, MathError, Snapshot};

/// TeX 产物的排版设置：快照、引擎池、时限，以及从 texmath 盒子到产物的派生（在排版线程上做）。
pub(crate) trait TexItem:
    TypesetThread<Error = MathError, Worker = TexWorker<Self>>
{
    /// 引擎池大小。示例：公式 2（文档预览、Live Panel）。
    const ENGINES: usize;
    /// 每一项的排版上限；超时由看门狗打断。
    const TIME_LIMIT: Duration;

    /// 从内嵌资源建快照（排版线程上，第一份任务时一次）。
    /// 示例：公式 -> `texbundle::snapshot()`。
    fn snapshot() -> Result<Snapshot, texbundle::BundleError>;

    /// 归属用哪台引擎（小于 [`Self::ENGINES`]）。示例：公式 `LivePanel { .. }` -> 1。
    fn engine(target: &MathTarget) -> usize;

    /// 包装 texmath 的盒子（分配 id、派生绘制数据）。示例：`Formula::new(mbox)`。
    fn from_box(mbox: MathBox) -> Self;
}

/// 一项的排版结果（TeX 产物）。
type TexResult<T> = Result<Arc<T>, MathError>;

/// 一台引擎与它自上次恢复快照以来排过的项。
struct EngineSlot<T> {
    /// texmath 引擎（第一次用时从快照克隆）。
    engine: Engine,
    /// 引擎状态 = 快照 + 这些项（按排版顺序）；结果留着给前缀复用。
    applied: Vec<(FormulaKey, TexResult<T>)>,
}

/// 一种 TeX 产物在排版线程上的状态：快照、引擎池、看门狗。
pub(crate) struct TexWorker<T> {
    /// 快照（恢复引擎用）。
    snapshot: Arc<Snapshot>,
    /// 引擎池（第一次用到时从快照克隆）。
    engines: Vec<Option<EngineSlot<T>>>,
    /// 每项计时的看门狗。
    watchdog: Watchdog,
}

impl<T: TexItem> TexWorker<T> {
    /// 建快照（公式约 0.3 s、TikZ 约 0.5 s，release）并启动看门狗线程。
    /// 示例：正常 -> `Ok(worker)`；资源损坏 -> `Err("LaTeX format: …")`。
    pub(crate) fn start() -> Result<TexWorker<T>, Arc<str>> {
        let started = Instant::now();
        let snapshot = T::snapshot().map_err(|e| Arc::from(e.to_string()))?;
        log::info!("{} snapshot ready in {:?}", T::THREAD, started.elapsed());
        Ok(TexWorker {
            snapshot: Arc::new(snapshot),
            engines: (0..T::ENGINES).map(|_| None).collect(),
            watchdog: Watchdog::start(T::THREAD),
        })
    }

    /// 在归属的引擎上排一份任务：`applied` 的键是任务键的前缀时复用前缀、只排后缀；否则恢复快照从头排。
    /// Fatal（含超时、内部 panic）后引擎回到快照，`applied` 清空，后面的项接着排。
    /// 示例：applied `[k1, k2]`，任务 `[k1, k2, k3]` -> 只排 k3，返回三条结果。
    pub(crate) fn typeset(&mut self, job: &MathJob) -> Vec<(FormulaKey, TexResult<T>)> {
        let snapshot = &self.snapshot;
        let slot = self.engines[T::engine(&job.target)].get_or_insert_with(|| EngineSlot {
            engine: Engine::new(snapshot.clone()),
            applied: Vec::new(),
        });
        let formulas = &job.formulas;
        let prefix = slot
            .applied
            .iter()
            .zip(formulas)
            .take_while(|((key, _), formula)| *key == formula.key)
            .count();
        let start = if prefix == slot.applied.len() {
            prefix
        } else {
            slot.engine.begin_document();
            slot.applied.clear();
            0
        };
        let mut results: Vec<(FormulaKey, TexResult<T>)> = slot.applied[..start].to_vec();
        for formula in &formulas[start..] {
            let result = typeset_one(slot, snapshot, formula, &self.watchdog);
            if matches!(result, Err(MathError::Fatal(_))) {
                // 引擎已回到快照：之后排的项从空文档算起。
                slot.applied.clear();
            } else {
                slot.applied.push((formula.key, result.clone()));
            }
            results.push((formula.key, result));
        }
        results
    }
}

/// 排一项：看门狗计时，内部 panic 时换一台新引擎并报 Fatal。
/// 示例：`x^2` -> `Ok(Formula)`；`\frac{a}{` -> `Err(Incomplete(..))`。
fn typeset_one<T: TexItem>(
    slot: &mut EngineSlot<T>,
    snapshot: &Arc<Snapshot>,
    formula: &MathFormula,
    watchdog: &Watchdog,
) -> TexResult<T> {
    watchdog.arm(slot.engine.interrupt_handle(), T::TIME_LIMIT);
    let engine = &mut slot.engine;
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        engine.typeset(&formula.source, formula.mode)
    }));
    watchdog.disarm();
    match outcome {
        Ok(result) => result.map(|mbox| Arc::new(T::from_box(mbox))),
        Err(panic) => {
            slot.engine = Engine::new(snapshot.clone());
            let what = panic
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            Err(MathError::Fatal(Diagnostic {
                message: "internal error in the TeX engine".to_string(),
                help: vec![what],
                position: 0,
            }))
        }
    }
}

/// 看门狗命令。
enum Watch {
    /// 到 `deadline` 还没撤就打断这个引擎。
    Arm(Arc<AtomicBool>, Instant),
    /// 这一项排完了，撤销。
    Disarm,
}

/// 看门狗线程的句柄：排版线程排每一项前武装、排完撤销。
struct Watchdog {
    /// 命令通道；句柄丢弃时线程退出。
    commands: Sender<Watch>,
}

impl Watchdog {
    /// 启动看门狗线程（线程名是 `排版线程名-watchdog`）。示例：`Watchdog::start("texmath").arm(handle, 2s)`。
    fn start(worker: &str) -> Watchdog {
        let (commands, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name(format!("{worker}-watchdog"))
            .spawn(move || watch(rx));
        Watchdog { commands }
    }

    /// `limit` 之后打断 `handle` 所属引擎（除非先 [`Self::disarm`]）。
    fn arm(&self, handle: Arc<AtomicBool>, limit: Duration) {
        let _ = self
            .commands
            .send(Watch::Arm(handle, Instant::now() + limit));
    }

    /// 撤销计时。迟到的打断无害：`typeset` 开始时会放下信号。
    fn disarm(&self) {
        let _ = self.commands.send(Watch::Disarm);
    }
}

/// 看门狗循环：等命令或到期；到期时置位打断信号。示例：Arm(h, now+2s) 后 2 秒无 Disarm -> `h == true`。
fn watch(rx: Receiver<Watch>) {
    let mut armed: Option<(Arc<AtomicBool>, Instant)> = None;
    loop {
        let next = match &armed {
            Some((_, deadline)) => {
                rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            }
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(Watch::Arm(handle, deadline)) => armed = Some((handle, deadline)),
            Ok(Watch::Disarm) => armed = None,
            Err(RecvTimeoutError::Timeout) => {
                if let Some((handle, _)) = armed.take() {
                    handle.store(true, Ordering::Relaxed);
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
