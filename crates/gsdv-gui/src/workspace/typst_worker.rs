//! Typst 块在 `typst` 排版线程上的状态 [`TypstWorker`]：共用的世界（`typst_world::TypstEnv`）、
//! 一条编译线程、上一份任务的结果（按键复用）。
//!
//! - 每块一份独立文档：任务里键已经在上一份任务结果里的块直接复用（插入、删除别的块不重编），
//!   其余逐块编译。Typst 自己的 comemo 缓存（进程内全局）让相近的源码也编得快；每份任务后
//!   `comemo::evict(`[`EVICT_AGE`]`)` 清掉久未用到的条目，内存不随编辑次数增长。
//! - 时限：Typst 没有打断编译的接口（0.15 的 `compile` 不接受取消信号，求值、排版都不查外部标志；
//!   `while` 有一万次迭代上限、调用深度上限 80，但 `for` 遍历巨大的 `range` 之类没有）。所以编译在单独的
//!   `typst-compile` 线程上做，排版线程最多等 [`TIME_LIMIT`]：超时的块报错，那条编译线程被放弃
//!   （它跑完这次编译后自行退出，期间仍占一个 CPU 核），下一块换一条新的编译线程。UI 线程从不等待。
//! - 被放弃、还在跑的编译线程最多 [`MAX_STUCK`] 条：再多时新块直接报“还有超时的编译在跑”，不再开线程，
//!   失控的源码不会把所有核占满；那些线程结束后恢复正常（这条错误不进复用表，块再提交就重编）。

use crate::workspace::math_service::{FormulaKey, MathJob, TypesetResult};
use crate::workspace::typst_doc::{TypstDiagnostic, TypstDoc, TypstError};
use crate::workspace::typst_world::{BlockWorld, TypstEnv};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use typst::WorldExt;
use typst::diag::{SourceDiagnostic, Warned};
use typst_layout::PagedDocument;

/// 一块的编译上限。release-fast 实测：第一块（冷缓存）约 27 ms，之后 p50 0.4 ms、p95 4.6 ms、最慢 7 ms；
/// `#for i in range(100000000) {}` 要 62 s。5 秒只拦失控的源码，也给 debug 构建（测试）留足余量。
pub(crate) const TIME_LIMIT: Duration = Duration::from_secs(5);

/// 被放弃、还在跑的编译线程上限。
const MAX_STUCK: usize = 2;

/// comemo 缓存条目多少次 `evict` 没被用到就清掉（与 typst CLI 的 watch 模式相同）。
const EVICT_AGE: usize = 10;

/// 编译线程的栈（与主线程默认一样大：深层嵌套的内容递归排版）。
const COMPILE_STACK: usize = 8 << 20;

/// 一条编译线程的句柄。
struct Compiler {
    /// 块体发过去。
    requests: Sender<Arc<str>>,
    /// 结果发回来。
    replies: Receiver<TypesetResult<TypstDoc>>,
    /// 排版线程放弃它时置位（线程退出时据此把 `stuck` 减一）。
    abandoned: Arc<AtomicBool>,
}

/// `typst` 排版线程上的状态。
pub(crate) struct TypstWorker {
    /// 标准库与内嵌字体（编译线程共用）。
    env: Arc<TypstEnv>,
    /// 当前的编译线程（第一次编译或上一条被放弃后才建）。
    compiler: Option<Compiler>,
    /// 被放弃、还在跑的编译线程数。
    stuck: Arc<AtomicUsize>,
    /// 上一份任务的结果（键 -> 结果），新任务里键相同的块直接复用。
    done: HashMap<FormulaKey, TypesetResult<TypstDoc>>,
}

impl TypstWorker {
    /// 解析内嵌字体、建标准库。示例：`TypstWorker::start()` -> 还没有编译线程的 worker。
    pub(crate) fn start() -> TypstWorker {
        let started = Instant::now();
        let env = Arc::new(TypstEnv::new());
        log::info!("typst fonts and library ready in {:?}", started.elapsed());
        TypstWorker {
            env,
            compiler: None,
            stuck: Arc::new(AtomicUsize::new(0)),
            done: HashMap::new(),
        }
    }

    /// 编一份任务的全部块：键在上一份任务结果里的复用，其余逐块编译（每块最多 [`TIME_LIMIT`]）。
    /// 示例：上一份 `[k1]`，这一份 `[k1, k2]` -> 只编 k2，返回两条结果。
    pub(crate) fn typeset(&mut self, job: &MathJob) -> Vec<(FormulaKey, TypesetResult<TypstDoc>)> {
        let mut done = HashMap::with_capacity(job.formulas.len());
        let mut results = Vec::with_capacity(job.formulas.len());
        for formula in &job.formulas {
            let reused = done
                .get(&formula.key)
                .or_else(|| self.done.get(&formula.key))
                .cloned();
            let (result, keep) = match reused {
                Some(result) => (result, true),
                None => self.compile(&formula.source),
            };
            if keep {
                done.insert(formula.key, result.clone());
            }
            results.push((formula.key, result));
        }
        self.done = done;
        typst::comemo::evict(EVICT_AGE);
        results
    }

    /// 在编译线程上编一块，最多等 [`TIME_LIMIT`]；返回结果与它能否复用（超时、线程不够时不复用）。
    /// 示例：`$x$` -> `(Ok(doc), true)`；死循环 -> 5 秒后 `(Err(超时), false)`，编译线程被放弃。
    fn compile(&mut self, source: &Arc<str>) -> (TypesetResult<TypstDoc>, bool) {
        let stuck = self.stuck.load(Ordering::SeqCst);
        if stuck >= MAX_STUCK {
            let error = TypstError::plain(format!(
                "{stuck} earlier Typst compiles ran past the {} s limit and are still running; \
                 this block compiles once they finish (Typst cannot be interrupted)",
                TIME_LIMIT.as_secs()
            ));
            return (Err(error), false);
        }
        if self.compiler.is_none() {
            match Compiler::spawn(self.env.clone(), self.stuck.clone()) {
                Some(compiler) => self.compiler = Some(compiler),
                None => {
                    return (
                        Err(TypstError::plain("could not start a Typst thread")),
                        false,
                    );
                }
            }
        }
        let compiler = self.compiler.as_ref().expect("just ensured");
        if compiler.requests.send(source.clone()).is_err() {
            self.compiler = None;
            return (Err(TypstError::plain("the Typst thread exited")), false);
        }
        match compiler.replies.recv_timeout(TIME_LIMIT) {
            Ok(result) => (result, true),
            Err(RecvTimeoutError::Timeout) => {
                // 先计数、再置位：线程看到通道关闭时一定已经看到放弃标记。
                self.stuck.fetch_add(1, Ordering::SeqCst);
                compiler.abandoned.store(true, Ordering::SeqCst);
                self.compiler = None;
                let error = TypstError::plain(format!(
                    "compile did not finish within {} s; Typst cannot be interrupted, \
                     so it keeps running in the background until it ends",
                    TIME_LIMIT.as_secs()
                ));
                (Err(error), false)
            }
            Err(RecvTimeoutError::Disconnected) => {
                self.compiler = None;
                (Err(TypstError::plain("the Typst thread exited")), false)
            }
        }
    }
}

impl Compiler {
    /// 启动一条 `typst-compile` 线程；系统不让开线程时 `None`。
    /// 示例：`Compiler::spawn(env, stuck)` -> 句柄，发块体、收结果。
    fn spawn(env: Arc<TypstEnv>, stuck: Arc<AtomicUsize>) -> Option<Compiler> {
        let (requests, request_rx) = mpsc::channel::<Arc<str>>();
        let (reply_tx, replies) = mpsc::channel();
        let abandoned = Arc::new(AtomicBool::new(false));
        let flag = abandoned.clone();
        std::thread::Builder::new()
            .name("typst-compile".to_string())
            .stack_size(COMPILE_STACK)
            .spawn(move || {
                while let Ok(source) = request_rx.recv() {
                    if reply_tx.send(compile(&env, &source)).is_err() {
                        break;
                    }
                }
                // 被放弃的线程跑完了：让出一个名额。
                if flag.load(Ordering::SeqCst) {
                    stuck.fetch_sub(1, Ordering::SeqCst);
                }
            })
            .ok()?;
        Some(Compiler {
            requests,
            replies,
            abandoned,
        })
    }
}

/// 编一块（编译线程上）：Typst 的分页文档，或带块内行列的错误；内部 panic 报成一条错误。
/// 示例：`$x^2$` -> `Ok(一页)`；`#foo` -> `Err(unknown variable: foo, line 1, col 2)`。
fn compile(env: &TypstEnv, source: &str) -> TypesetResult<TypstDoc> {
    let started = Instant::now();
    let world = BlockWorld::new(env, source);
    let outcome = catch_unwind(AssertUnwindSafe(|| typst::compile::<PagedDocument>(&world)));
    log::debug!("typst block compiled in {:?}", started.elapsed());
    let Warned { output, warnings } = match outcome {
        Ok(warned) => warned,
        Err(panic) => {
            let what = panic
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            return Err(TypstError::plain(format!(
                "internal error in Typst: {what}"
            )));
        }
    };
    match output {
        Ok(document) => {
            let warnings = warnings
                .iter()
                .map(|warning| format!("warning: {}", diagnostic(&world, warning).line()))
                .collect();
            Ok(Arc::new(TypstDoc::new(document, warnings)))
        }
        Err(errors) => Err(TypstError {
            errors: errors
                .iter()
                .map(|error| diagnostic(&world, error))
                .collect(),
        }),
    }
}

/// Typst 的诊断 -> 消息、提示与块内 1 起的行列（不指向块体时没有位置）。
/// 示例：块 `"a\n#foo"` 的 `unknown variable: foo` -> `at: Some((2, 2))`。
fn diagnostic(world: &BlockWorld<'_>, diagnostic: &SourceDiagnostic) -> TypstDiagnostic {
    let at = world.range(diagnostic.span).and_then(|range| {
        world
            .main_source()
            .lines()
            .byte_to_line_column(range.start)
            .map(|(line, column)| (line + 1, column + 1))
    });
    TypstDiagnostic {
        message: diagnostic.message.to_string(),
        hints: diagnostic
            .hints
            .iter()
            .map(|hint| hint.v.to_string())
            .collect(),
        at,
    }
}
