//! 公式排版服务：一条专用 `texmath` 线程拥有 LaTeX 快照与引擎池，按文档顺序排版公式。
//!
//! - 快照（format + 导言区）在第一份任务到达时才建（几百毫秒，CPU 活，所以是线程而不是协程）；
//!   建不出来时每份任务都回 [`MathOutput::Unavailable`]。
//! - 引擎池两台：文档预览一台、Live Panel 一台（[`MathTarget::engine`]）。引擎记着自上次恢复快照
//!   以来排过的公式（`applied`）；新任务的键以它为前缀时只排后缀，否则恢复快照后从头重排。
//!   公式键是链式哈希（见 `markdown_math`），所以同一个键的结果与在哪个文档里排无关，前缀结果直接复用。
//! - 同一目标排队的多份任务只排最新的一份。
//! - 看门狗：每条公式 2 秒，超时经 `Engine::interrupt_handle` 打断（texmath 回 `Fatal`，引擎已恢复快照）。
//! - 结果经构造时给的 `deliver` 回调交给 app（app 包成 `AppEvent` 投递）；这里不碰 UI 状态。

use crate::workspace::math_paint::Formula;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use texmath::{DEFAULT_PREAMBLE, Diagnostic, Engine, MathError, MemFiles, Mode, Snapshot};

/// 一条公式的排版上限；超时由看门狗打断。
const FORMULA_TIME_LIMIT: Duration = Duration::from_secs(2);

/// 引擎池大小：文档预览、Live Panel 各一台。
const ENGINES: usize = 2;

/// 公式键：前一条公式的键、本条源码与模式的哈希（见 `markdown_math::chain_key`）。
pub(crate) type FormulaKey = u64;

/// 一条公式的排版结果：盒子（附绘制数据），或 texmath 的分类错误。
pub(crate) type FormulaResult = Result<Arc<Formula>, MathError>;

/// 任务归属：结果按它路由回状态持有者，也决定用哪台引擎。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MathTarget {
    /// workspace 文档预览（按 workspace 路径路由：关闭 workspace 会让序号移位）。
    Document {
        /// workspace 根路径。
        workspace: PathBuf,
    },
    /// Live Panel 的一份 Markdown（P5 接入）。
    LivePanel {
        /// 面板块的键。
        key: String,
    },
}

impl MathTarget {
    /// 这个目标用的引擎序号。示例：`Document { .. }` -> 0，`LivePanel { .. }` -> 1。
    fn engine(&self) -> usize {
        match self {
            MathTarget::Document { .. } => 0,
            MathTarget::LivePanel { .. } => 1,
        }
    }
}

/// 一条待排版公式。
#[derive(Clone, Debug)]
pub(crate) struct MathFormula {
    /// 链式公式键。
    pub(crate) key: FormulaKey,
    /// 交给 texmath 的源码（标题、表格里的块公式已加 `\displaystyle `）。
    pub(crate) source: Arc<str>,
    /// 行内或块公式。
    pub(crate) mode: Mode,
}

/// 一份排版任务：一个文档的全部公式，按文档顺序。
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
pub(crate) enum MathOutput {
    /// 任务里每条公式的结果（含前缀复用的），按文档顺序。
    Typeset {
        /// 归属。
        target: MathTarget,
        /// 任务的代数。
        generation: u64,
        /// `(公式键, 结果)`。
        results: Vec<(FormulaKey, FormulaResult)>,
    },
    /// 快照建不出来（LaTeX 资源缺失或损坏）：公式显示源码。
    Unavailable {
        /// 归属。
        target: MathTarget,
        /// 任务的代数。
        generation: u64,
        /// 一行原因。
        reason: Arc<str>,
    },
}

/// 结果回调：在 `texmath` 线程上调用，只能投递事件。
type Deliver = Box<dyn Fn(MathOutput) + Send>;

/// app 持有的服务句柄：第一份任务到达时才启动线程。
pub(crate) struct MathService {
    /// 结果回调，启动线程时交给它。
    deliver: Option<Deliver>,
    /// 任务通道（线程启动后才有）。
    jobs: Option<Sender<MathJob>>,
}

impl MathService {
    /// 还没启动线程的服务。示例：`MathService::new(Box::new(|out| tx.send(..)))`。
    pub(crate) fn new(deliver: Deliver) -> MathService {
        MathService {
            deliver: Some(deliver),
            jobs: None,
        }
    }

    /// 提交一份任务（第一次调用时启动 `texmath` 线程）；线程已退出时丢弃。
    /// 示例：`submit(job)` -> 稍后 `deliver(MathOutput::Typeset { .. })`。
    pub(crate) fn submit(&mut self, job: MathJob) {
        if self.jobs.is_none()
            && let Some(deliver) = self.deliver.take()
        {
            let (tx, rx) = mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name("texmath".to_string())
                .spawn(move || run(rx, deliver));
            if spawned.is_ok() {
                self.jobs = Some(tx);
            }
        }
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }
}

/// 一台引擎与它自上次恢复快照以来排过的公式。
struct EngineSlot {
    /// texmath 引擎（第一次用时从快照克隆）。
    engine: Engine,
    /// 引擎状态 = 快照 + 这些公式（按排版顺序）；结果留着给前缀复用。
    applied: Vec<(FormulaKey, FormulaResult)>,
}

/// `texmath` 线程主循环：取出排队任务，每个目标只排最新一份。
/// 示例：队列 `[A1, B1, A2]` -> 排 `B1`、`A2`。
fn run(rx: Receiver<MathJob>, deliver: Deliver) {
    let watchdog = Watchdog::start();
    let mut snapshot: Option<Result<Arc<Snapshot>, Arc<str>>> = None;
    let mut engines: [Option<EngineSlot>; ENGINES] = [None, None];
    while let Ok(first) = rx.recv() {
        let mut queued = vec![first];
        queued.extend(rx.try_iter());
        for job in newest_per_target(queued) {
            let snap = snapshot.get_or_insert_with(build_snapshot).clone();
            let output = match snap {
                Ok(snap) => {
                    let slot = engines[job.target.engine()].get_or_insert_with(|| EngineSlot {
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

/// 每个目标只留最新一份任务，保持各目标最后一次出现的先后。
/// 示例：`[A1, B1, A2]` -> `[B1, A2]`。
fn newest_per_target(jobs: Vec<MathJob>) -> Vec<MathJob> {
    let mut out: Vec<MathJob> = Vec::with_capacity(jobs.len());
    for job in jobs {
        out.retain(|queued| queued.target != job.target);
        out.push(job);
    }
    out
}

/// 在一台引擎上排一份任务：`applied` 的键是任务键的前缀时复用前缀、只排后缀；否则恢复快照从头排。
/// Fatal（含超时、内部 panic）后引擎回到快照，`applied` 清空，后面的公式接着排。
/// 示例：applied `[k1, k2]`，任务 `[k1, k2, k3]` -> 只排 k3，返回三条结果。
fn typeset_job(
    slot: &mut EngineSlot,
    snapshot: &Arc<Snapshot>,
    formulas: &[MathFormula],
    watchdog: &Watchdog,
) -> Vec<(FormulaKey, FormulaResult)> {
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
    let mut results: Vec<(FormulaKey, FormulaResult)> = slot.applied[..start].to_vec();
    for formula in &formulas[start..] {
        let result = typeset_one(slot, snapshot, formula, watchdog);
        if matches!(result, Err(MathError::Fatal(_))) {
            // 引擎已回到快照：之后排的公式从空文档算起。
            slot.applied.clear();
        } else {
            slot.applied.push((formula.key, result.clone()));
        }
        results.push((formula.key, result));
    }
    results
}

/// 排一条公式：看门狗计时，内部 panic 时换一台新引擎并报 Fatal。
/// 示例：`x^2` -> `Ok(Formula)`；`\frac{a}{` -> `Err(Incomplete(..))`。
fn typeset_one(
    slot: &mut EngineSlot,
    snapshot: &Arc<Snapshot>,
    formula: &MathFormula,
    watchdog: &Watchdog,
) -> FormulaResult {
    watchdog.arm(slot.engine.interrupt_handle(), FORMULA_TIME_LIMIT);
    let engine = &mut slot.engine;
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        engine.typeset(&formula.source, formula.mode)
    }));
    watchdog.disarm();
    match outcome {
        Ok(result) => result.map(|mbox| Arc::new(Formula::new(mbox))),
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

/// 建快照：LaTeX 文件 -> 内存 INITEX -> 快照。快照来源只在这里（P3 换成内嵌资源）。
/// 示例：资源齐全 -> `Ok(snapshot)`；目录不存在 -> `Err("LaTeX sources: …")`。
fn build_snapshot() -> Result<Arc<Snapshot>, Arc<str>> {
    let started = Instant::now();
    let files = latex_files().map_err(|e| Arc::from(format!("LaTeX sources: {e}")))?;
    let fmt = texmath::build_format(&files, "latex.ltx")
        .map_err(|e| Arc::from(format!("LaTeX format: {e}")))?;
    let snapshot = Snapshot::new(fmt, files, DEFAULT_PREAMBLE)
        .map_err(|e| Arc::from(format!("LaTeX snapshot: {e}")))?;
    log::info!("texmath snapshot ready in {:?}", started.elapsed());
    Ok(Arc::new(snapshot))
}

/// 磁盘上的 LaTeX 源文件，按 TeX 打开它们的名字装进内存，与 `rtex_latex_format.sh` 拼的树相同：
/// 顶层文件（除 `MANIFEST.tsv`、`language.dat`）与 `TeXfonts/*.tfm`。目录取 `GSDV_TEXMATH_SOURCES`，
/// 默认 `~/.cache/gsdv-work/tex-ref/latex`（临时来源，`crates/texbundle` 内嵌资源后替换）。
/// 示例：`latex/amsmath.sty` -> 键 `amsmath.sty`；`latex/TeXfonts/cmr10.tfm` -> `TeXfonts/cmr10.tfm`。
fn latex_files() -> Result<MemFiles, String> {
    let dir = latex_sources_dir().ok_or("no LaTeX source directory (set GSDV_TEXMATH_SOURCES)")?;
    let mut files = MemFiles::new();
    let mut add = |dir: &std::path::Path, prefix: &str, keep: &dyn Fn(&str) -> bool| {
        let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if path.is_file() && keep(&name) {
                let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                files.insert(format!("{prefix}{name}"), Arc::from(data));
            }
        }
        Ok::<(), String>(())
    };
    add(&dir, "", &|name| !matches!(name, "MANIFEST.tsv" | "language.dat"))?;
    add(&dir.join("TeXfonts"), "TeXfonts/", &|name| name.ends_with(".tfm"))?;
    if !files.contains_key("latex.ltx") {
        return Err(format!("{}: no latex.ltx", dir.display()));
    }
    Ok(files)
}

/// LaTeX 源目录。示例：`GSDV_TEXMATH_SOURCES=/x` -> `/x`；否则 `$HOME/.cache/gsdv-work/tex-ref/latex`。
fn latex_sources_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("GSDV_TEXMATH_SOURCES") {
        return Some(PathBuf::from(dir));
    }
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".cache/gsdv-work/tex-ref/latex"))
}

/// 看门狗命令。
enum Watch {
    /// 到 `deadline` 还没撤就打断这个引擎。
    Arm(Arc<AtomicBool>, Instant),
    /// 公式排完了，撤销。
    Disarm,
}

/// 看门狗线程的句柄：`texmath` 线程排每条公式前武装、排完撤销。
struct Watchdog {
    /// 命令通道；句柄丢弃时线程退出。
    commands: Sender<Watch>,
}

impl Watchdog {
    /// 启动看门狗线程。示例：`Watchdog::start().arm(handle, 2s)`。
    fn start() -> Watchdog {
        let (commands, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("texmath-watchdog".to_string())
            .spawn(move || watch(rx));
        Watchdog { commands }
    }

    /// `limit` 之后打断 `handle` 所属引擎（除非先 [`Self::disarm`]）。
    fn arm(&self, handle: Arc<AtomicBool>, limit: Duration) {
        let _ = self.commands.send(Watch::Arm(handle, Instant::now() + limit));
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
