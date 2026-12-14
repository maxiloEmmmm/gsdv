//! 排版服务：一条专用工作线程拥有一种 TeX 产物的排版状态（[`TypesetThread::Worker`]），按文档顺序排版。
//! 两种产物各一个服务（app 各持一个）：公式（`math_paint::Formula`，线程 `texmath`，公式快照）与 TikZ 图
//! （`tikz_picture::Picture`，线程 `texmath-tikz`，TikZ 快照）。两者没有共享状态，分开的线程让慢图不耽误公式，
//! TikZ 快照（约 0.5 s）也不推迟第一条公式。Typst 块不在这里：它们由独立进程编译（`typst_process`），
//! 只共用这里的任务与结果类型（[`MathJob`]、[`MathOutput`]、[`Request`]）和产物身份 [`Typeset`]。
//!
//! - 排版状态在第一份任务到达时才建（[`TypesetThread::start`]：TeX 建快照与引擎池，几百毫秒的 CPU 活，
//!   所以是线程而不是协程）；建不出来时每份任务都回 [`MathOutput::Unavailable`]。
//! - 同一目标排队的多份任务只排最新的一份；[`MathService::forget`] 丢掉一个目标排队的任务
//!   （Live Panel 关闭 / 切走时）。服务里没有别的按目标的状态。
//! - 怎么排、怎么复用前一份任务的结果、怎么限时，归各产物的 worker（`tex_worker`）。
//! - 结果经构造时给的 `deliver` 回调交给 app（app 包成 `AppEvent` 投递）；这里不碰 UI 状态。

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use texmath::Mode;

/// 一种排版产物的身份：错误类型、键怎么链、结果能否沿用旧结果、纹理归属。
pub(crate) trait Typeset: fmt::Debug + Send + Sync + Sized + 'static {
    /// 键是否沿文档顺序链下去（见 `markdown_math::chain_key`）：TeX 的项共享一份文档的定义（`true`），
    /// Typst 每块是一份独立文档（`false`，键只看自己的源码）。
    const CHAINED: bool;
    /// 一项排不出来的原因。示例：公式 `texmath::MathError`。
    type Error: fmt::Debug + Clone + Send + Sync + 'static;

    /// 两次结果画出来一样：沿用旧结果（同一个 id，纹理随之保留）。示例：同一公式排两次 -> `true`。
    fn same(&self, other: &Self) -> bool;

    /// 纹理缓存里的归属 id（`math_raster::next_item_id`）。示例：`f.id()` -> `f.id`。
    fn id(&self) -> u64;
}

/// 在本进程一条工作线程上排版的产物（TeX 的公式与 TikZ 图）：线程名与线程上的排版状态。
pub(crate) trait TypesetThread: Typeset {
    /// 工作线程名。示例：公式 `"texmath"`。
    const THREAD: &'static str;
    /// 工作线程上的排版状态（第一份任务时建，只在这条线程上用）。
    type Worker;

    /// 建排版状态；建不出来时的一行原因让每份任务回 [`MathOutput::Unavailable`]。
    /// 示例：公式 -> 快照建好的 `TexWorker`；LaTeX 资源损坏 -> `Err("LaTeX format: …")`。
    fn start() -> Result<Self::Worker, Arc<str>>;

    /// 排一份任务：文档顺序的每一项一条结果（可以复用前面任务的结果）。
    /// 示例：`[x^2, \frac{a}{]` -> `[(k1, Ok(..)), (k2, Err(Incomplete(..)))]`。
    fn typeset(worker: &mut Self::Worker, job: &MathJob) -> Vec<(FormulaKey, TypesetResult<Self>)>;
}

/// 项的键：TeX 是链式键（前一项的键、本项源码与模式的哈希），Typst 只看本项源码
/// （见 `markdown_math::chain_key`、[`Typeset::CHAINED`]）。
pub(crate) type FormulaKey = u64;

/// 一项的排版结果：产物，或这种产物的错误。
pub(crate) type TypesetResult<T> = Result<Arc<T>, <T as Typeset>::Error>;

/// 一条公式的排版结果。
pub(crate) type FormulaResult = TypesetResult<crate::workspace::math_paint::Formula>;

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

/// 一条待排版项（公式、TikZ 图或 Typst 块）。
#[derive(Clone, Debug)]
pub(crate) struct MathFormula {
    /// 键。
    pub(crate) key: FormulaKey,
    /// 交给排版器的源码（标题、表格里的块公式已加 `\displaystyle `；TikZ 图是完整环境；Typst 是块体）。
    pub(crate) source: Arc<str>,
    /// 行内公式、块公式，或 TikZ 图的 `Text`（Typst 块也记 `Text`，不用它）。
    pub(crate) mode: Mode,
}

/// 一份排版任务：一个文档的全部项（同一种产物），按文档顺序。
#[derive(Clone, Debug)]
pub(crate) struct MathJob {
    /// 归属。
    pub(crate) target: MathTarget,
    /// 提交时状态持有者的代数（结果原样带回）。
    pub(crate) generation: u64,
    /// 文档顺序的项。
    pub(crate) formulas: Vec<MathFormula>,
}

/// 服务交回 app 的结果。
#[derive(Debug)]
pub(crate) enum MathOutput<T: Typeset> {
    /// 任务里每一项的结果（含复用的），按文档顺序。
    Typeset {
        /// 归属。
        target: MathTarget,
        /// 任务的代数。
        generation: u64,
        /// `(键, 结果)`。
        results: Vec<(FormulaKey, TypesetResult<T>)>,
    },
    /// 排版状态建不出来（例如 LaTeX 资源缺失或损坏）：显示源码。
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

/// app 发给排版线程（或 Typst 进程的 owner）的请求。
pub(crate) enum Request {
    /// 排一份任务。
    Typeset(MathJob),
    /// 丢掉这个目标还在排队的任务。
    Forget(MathTarget),
}

/// app 持有的一种产物的服务句柄：第一份任务到达时才启动线程。
pub(crate) struct MathService<T: TypesetThread> {
    /// 结果回调，启动线程时交给它。
    deliver: Option<Deliver<T>>,
    /// 请求通道（线程启动后才有）。
    jobs: Option<Sender<Request>>,
}

impl<T: TypesetThread> MathService<T> {
    /// 还没启动线程的服务。示例：`MathService::<Formula>::new(Box::new(|out| tx.send(..)))`。
    pub(crate) fn new(deliver: Deliver<T>) -> MathService<T> {
        MathService {
            deliver: Some(deliver),
            jobs: None,
        }
    }

    /// 提交一份任务（第一次调用时启动 [`TypesetThread::THREAD`] 线程）；线程已退出时丢弃。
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

/// 工作线程主循环：取出排队请求，每个目标只排最新一份任务，被 forget 的目标不排；
/// 第一份任务时建排版状态（[`TypesetThread::start`]）。
/// 示例：队列 `[A1, B1, A2]` -> 排 `B1`、`A2`。
fn run<T: TypesetThread>(rx: Receiver<Request>, deliver: Deliver<T>) {
    let mut worker: Option<Result<T::Worker, Arc<str>>> = None;
    while let Ok(first) = rx.recv() {
        let mut queued = vec![first];
        queued.extend(rx.try_iter());
        for job in pending_jobs(queued) {
            let output = match worker.get_or_insert_with(T::start) {
                Ok(worker) => MathOutput::Typeset {
                    results: T::typeset(worker, &job),
                    target: job.target,
                    generation: job.generation,
                },
                Err(reason) => MathOutput::Unavailable {
                    target: job.target,
                    generation: job.generation,
                    reason: reason.clone(),
                },
            };
            deliver(output);
        }
    }
}

/// 排队请求 -> 要排的任务：每个目标只留最新一份（保持各目标最后一次出现的先后），
/// `Forget` 丢掉它之前同一目标的任务。
/// 示例：`[A1, B1, A2]` -> `[B1, A2]`；`[A1, B1, Forget(A)]` -> `[B1]`；`[Forget(A), A2]` -> `[A2]`。
pub(crate) fn pending_jobs(requests: Vec<Request>) -> Vec<MathJob> {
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
