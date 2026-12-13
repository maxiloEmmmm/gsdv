//! TeX 排版服务：一条专用工作线程拥有一种快照与它的引擎池，按文档顺序排版。
//! 两种产物各一个服务（app 各持一个，见 [`Typeset`]）：公式（`math_paint::Formula`，线程 `texmath`，
//! 公式快照）与 TikZ 图（`tikz_picture::Picture`，线程 `texmath-tikz`，TikZ 快照）。两者快照不同、
//! 引擎不同、没有共享状态，分开的线程让慢图不耽误公式，TikZ 快照（约 0.5 s）也不推迟第一条公式。
//!
//! - 快照（内嵌资源 `texbundle` 的 format + 导言区）在第一份任务到达时才建（几百毫秒，CPU 活，
//!   所以是线程而不是协程）；
//!   建不出来时每份任务都回 [`MathOutput::Unavailable`]。
//! - 引擎池（[`Typeset::ENGINES`]，归属到引擎见 [`Typeset::engine`]）：公式两台（文档预览、Live Panel），
//!   TikZ 一台。引擎记着自上次恢复快照以来排过的项（`applied`）；新任务的键以它为前缀时只排后缀，
//!   否则恢复快照后从头重排。键是链式哈希（见 `markdown_math`），所以同一个键的结果与在哪个文档里排无关，
//!   前缀结果直接复用。
//! - 同一目标排队的多份任务只排最新的一份；[`MathService::forget`] 丢掉一个目标排队的任务
//!   （Live Panel 关闭 / 切走时）。服务里没有别的按目标的状态：引擎只记键，不记归属。
//! - 看门狗：每项 [`Typeset::TIME_LIMIT`]（2 秒），超时经 `Engine::interrupt_handle` 打断
//!   （texmath 回 `Fatal`，引擎已恢复快照）。
//! - 结果经构造时给的 `deliver` 回调交给 app（app 包成 `AppEvent` 投递）；这里不碰 UI 状态。

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use texmath::{Diagnostic, Engine, MathBox, MathError, Mode, Snapshot};

/// 一种排版产物及其排版设置：工作线程、快照、引擎池、时限，以及从 texmath 盒子到产物的派生
/// （在工作线程上做，绘制路径只读结果）。
pub(crate) trait Typeset: fmt::Debug + Send + Sync + Sized + 'static {
    /// 工作线程名。示例：公式 `"texmath"`。
    const THREAD: &'static str;
    /// 引擎池大小。示例：公式 2（文档预览、Live Panel）。
    const ENGINES: usize;
    /// 每一项的排版上限；超时由看门狗打断。
    const TIME_LIMIT: Duration;

    /// 从内嵌资源建快照（工作线程上，第一份任务时一次）。
    /// 示例：公式 -> `texbundle::snapshot()`。
    fn snapshot() -> Result<Snapshot, texbundle::BundleError>;

    /// 归属用哪台引擎（小于 [`Self::ENGINES`]）。示例：公式 `LivePanel { .. }` -> 1。
    fn engine(target: &MathTarget) -> usize;

    /// 包装 texmath 的盒子（分配 id、派生绘制数据）。示例：`Formula::new(mbox)`。
    fn from_box(mbox: MathBox) -> Self;

    /// 盒子：两次结果的盒子相同时沿用旧结果（纹理随之保留）。
    fn mbox(&self) -> &MathBox;

    /// 纹理缓存里的归属 id（`math_raster::next_item_id`）。示例：`f.id()` -> `f.id`。
    fn id(&self) -> u64;
}

/// 链式键：前一项的键、本项源码与模式的哈希（见 `markdown_math::chain_key`）。
pub(crate) type FormulaKey = u64;

/// 一项的排版结果：产物，或 texmath 的分类错误。
pub(crate) type TexResult<T> = Result<Arc<T>, MathError>;

/// 一条公式的排版结果。
pub(crate) type FormulaResult = TexResult<crate::workspace::math_paint::Formula>;

/// 任务归属：结果按它路由回状态持有者，也决定用哪台引擎。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MathTarget {
    /// workspace 文档预览（按 workspace 路径路由：关闭 workspace 会让序号移位）。
    Document {
        /// workspace 根路径。
        workspace: PathBuf,
    },
    /// 一个 Live Panel 的全部 md 块（按面板顺序是一份文档，见 `live_panel_math`）。
    LivePanel {
        /// 面板文档键（作用域 + 面板 id）。
        key: String,
    },
}

/// 一条待排版项（公式或 TikZ 图）。
#[derive(Clone, Debug)]
pub(crate) struct MathFormula {
    /// 链式键。
    pub(crate) key: FormulaKey,
    /// 交给 texmath 的源码（标题、表格里的块公式已加 `\displaystyle `；TikZ 图是完整环境）。
    pub(crate) source: Arc<str>,
    /// 行内公式、块公式，或 TikZ 图的 `Text`。
    pub(crate) mode: Mode,
}

/// 一份排版任务：一个文档的全部项（同一种产物），按文档顺序。
#[derive(Clone, Debug)]
pub(crate) struct MathJob {
    /// 归属。
    pub(crate) target: MathTarget,
    /// 提交时状态持有者的代数（结果原样带回）。
    pub(crate) generation: u64,
    /// 文档顺序的公式。
    pub(crate) formulas: Vec<MathFormula>,
}

/// 服务交回 app 的结果。
#[derive(Debug)]
pub(crate) enum MathOutput<T> {
    /// 任务里每一项的结果（含前缀复用的），按文档顺序。
    Typeset {
        /// 归属。
        target: MathTarget,
        /// 任务的代数。
        generation: u64,
        /// `(键, 结果)`。
        results: Vec<(FormulaKey, TexResult<T>)>,
    },
    /// 快照建不出来（LaTeX 资源缺失或损坏）：显示源码。
    Unavailable {
        /// 归属。
        target: MathTarget,
        /// 任务的代数。
        generation: u64,
        /// 一行原因。
        reason: Arc<str>,
    },
}

/// 结果回调：在工作线程上调用，只能投递事件。
pub(crate) type Deliver<T> = Box<dyn Fn(MathOutput<T>) + Send>;

/// app 发给工作线程的请求。
enum Request {
    /// 排一份任务。
    Typeset(MathJob),
    /// 丢掉这个目标还在排队的任务。
    Forget(MathTarget),
}

/// app 持有的一种产物的服务句柄：第一份任务到达时才启动线程。
pub(crate) struct MathService<T: Typeset> {
    /// 结果回调，启动线程时交给它。
    deliver: Option<Deliver<T>>,
    /// 请求通道（线程启动后才有）。
    jobs: Option<Sender<Request>>,
}

impl<T: Typeset> MathService<T> {
    /// 还没启动线程的服务。示例：`MathService::<Formula>::new(Box::new(|out| tx.send(..)))`。
    pub(crate) fn new(deliver: Deliver<T>) -> MathService<T> {
        MathService {
            deliver: Some(deliver),
            jobs: None,
        }
    }

    /// 提交一份任务（第一次调用时启动 [`Typeset::THREAD`] 线程）；线程已退出时丢弃。
    /// 示例：`submit(job)` -> 稍后 `deliver(MathOutput::Typeset { .. })`。
    pub(crate) fn submit(&mut self, job: MathJob) {
        if self.jobs.is_none()
            && let Some(deliver) = self.deliver.take()
        {
            let (tx, rx) = mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name(T::THREAD.to_string())
                .spawn(move || run::<T>(rx, deliver));
            if spawned.is_ok() {
                self.jobs = Some(tx);
            }
        }
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Request::Typeset(job));
        }
    }

    /// 目标不再显示（面板关闭 / 切走）：丢掉它还在排队的任务；线程没启动时什么都不做。
    /// 已经在排的那份照常排完，结果由 app 按归属丢弃。
    /// 示例：排队 `[A1, B1]` 后 `forget(A)` -> 只排 `B1`。
    pub(crate) fn forget(&mut self, target: MathTarget) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Request::Forget(target));
        }
    }
}

/// 一台引擎与它自上次恢复快照以来排过的项。
struct EngineSlot<T> {
    /// texmath 引擎（第一次用时从快照克隆）。
    engine: Engine,
    /// 引擎状态 = 快照 + 这些项（按排版顺序）；结果留着给前缀复用。
    applied: Vec<(FormulaKey, TexResult<T>)>,
}

/// 工作线程主循环：取出排队请求，每个目标只排最新一份任务，被 forget 的目标不排。
/// 示例：队列 `[A1, B1, A2]` -> 排 `B1`、`A2`。
fn run<T: Typeset>(rx: Receiver<Request>, deliver: Deliver<T>) {
    let watchdog = Watchdog::start(T::THREAD);
    let mut snapshot: Option<Result<Arc<Snapshot>, Arc<str>>> = None;
    let mut engines: Vec<Option<EngineSlot<T>>> = (0..T::ENGINES).map(|_| None).collect();
    while let Ok(first) = rx.recv() {
        let mut queued = vec![first];
        queued.extend(rx.try_iter());
        for job in pending_jobs(queued) {
            let snap = snapshot.get_or_insert_with(build_snapshot::<T>).clone();
            let output = match snap {
                Ok(snap) => {
                    let slot = engines[T::engine(&job.target)].get_or_insert_with(|| EngineSlot {
                        engine: Engine::new(snap.clone()),
                        applied: Vec::new(),
                    });
                    MathOutput::Typeset {
                        results: typeset_job(slot, &snap, &job.formulas, &watchdog),
                        target: job.target,
                        generation: job.generation,
                    }
                }
                Err(reason) => MathOutput::Unavailable {
                    target: job.target,
                    generation: job.generation,
                    reason,
                },
            };
            deliver(output);
        }
    }
}

/// 排队请求 -> 要排的任务：每个目标只留最新一份（保持各目标最后一次出现的先后），
/// `Forget` 丢掉它之前同一目标的任务。
/// 示例：`[A1, B1, A2]` -> `[B1, A2]`；`[A1, B1, Forget(A)]` -> `[B1]`；`[Forget(A), A2]` -> `[A2]`。
fn pending_jobs(requests: Vec<Request>) -> Vec<MathJob> {
    let mut out: Vec<MathJob> = Vec::with_capacity(requests.len());
    for request in requests {
        match request {
            Request::Typeset(job) => {
                out.retain(|queued| queued.target != job.target);
                out.push(job);
            }
            Request::Forget(target) => out.retain(|queued| queued.target != target),
        }
    }
    out
}

/// 在一台引擎上排一份任务：`applied` 的键是任务键的前缀时复用前缀、只排后缀；否则恢复快照从头排。
/// Fatal（含超时、内部 panic）后引擎回到快照，`applied` 清空，后面的项接着排。
/// 示例：applied `[k1, k2]`，任务 `[k1, k2, k3]` -> 只排 k3，返回三条结果。
fn typeset_job<T: Typeset>(
    slot: &mut EngineSlot<T>,
    snapshot: &Arc<Snapshot>,
    formulas: &[MathFormula],
    watchdog: &Watchdog,
) -> Vec<(FormulaKey, TexResult<T>)> {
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
        let result = typeset_one(slot, snapshot, formula, watchdog);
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

/// 排一项：看门狗计时，内部 panic 时换一台新引擎并报 Fatal。
/// 示例：`x^2` -> `Ok(Formula)`；`\frac{a}{` -> `Err(Incomplete(..))`。
fn typeset_one<T: Typeset>(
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

/// 建快照：内嵌的 LaTeX 资源（`texbundle`）-> 内存 INITEX -> 快照，公式约 0.3 s、TikZ 约 0.5 s（release），
/// 第一份任务时做一次。
/// 示例：正常 -> `Ok(snapshot)`；资源损坏 -> `Err("LaTeX format: …")`。
fn build_snapshot<T: Typeset>() -> Result<Arc<Snapshot>, Arc<str>> {
    let started = Instant::now();
    let snapshot = T::snapshot().map_err(|e| Arc::from(e.to_string()))?;
    log::info!("{} snapshot ready in {:?}", T::THREAD, started.elapsed());
    Ok(Arc::new(snapshot))
}

/// 看门狗命令。
enum Watch {
    /// 到 `deadline` 还没撤就打断这个引擎。
    Arm(Arc<AtomicBool>, Instant),
    /// 这一项排完了，撤销。
    Disarm,
}

/// 看门狗线程的句柄：工作线程排每一项前武装、排完撤销。
struct Watchdog {
    /// 命令通道；句柄丢弃时线程退出。
    commands: Sender<Watch>,
}

impl Watchdog {
    /// 启动看门狗线程（线程名是 `工作线程名-watchdog`）。示例：`Watchdog::start("texmath").arm(handle, 2s)`。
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
