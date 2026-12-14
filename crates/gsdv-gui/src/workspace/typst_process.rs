//! Typst 块的编译服务 [`TypstProcess`]：一个 tokio 任务（owner）独占 Typst 后端（`typst_backend`，现在是
//! `typst_sidecar` 的常驻 `gsdv-typst` 进程），是 Typst 进程唯一的控制者。app 只持有发请求的句柄。
//!
//! - 任务与结果沿用 `math_service` 的类型：[`TypstProcess::submit`] 一份文档的全部块（`MathJob`），结果经
//!   构造时给的 `deliver` 回调变成 `AppEvent::Typst`，与 TeX 的服务一样进 `MarkdownMath<TypstDoc>`。
//!   排队的任务每个目标只编最新一份、`forget` 丢掉目标的排队任务（`math_service::pending_jobs`）。
//! - 编译只要页尺寸（放置、居中、错误框都在 gsdv 这边算）；纹理需要的像素按缩放与像素比另外请求
//!   （[`TypstProcess::render`]，`AppEvent::MathRaster` 的 Typst 分支）。
//! - 键已在上一份任务结果里的块直接复用（插入、删除别的块不重编）；超时、进程出错的结果不复用。
//! - 生命周期：第一个请求时启动进程；每个请求最多 [`TIME_LIMIT`]（Typst 不能打断：超时就杀掉进程，
//!   这一块报超时，下一块重新启动）；[`IDLE_LIMIT`] 内没有请求时关掉进程；进程崩溃时在途的块报错，
//!   下一块重新启动；可执行文件不存在时任务回 `MathOutput::Unavailable`（块显示源码与未安装提示）。
//! - 全部 IO 是异步的，没有线程；UI 线程从不等待。app 退出时句柄被丢弃，owner 停掉进程后结束。

use crate::workspace::math_service::{
    Deliver, FormulaKey, MathJob, MathOutput, MathTarget, Request, TypesetResult, pending_jobs,
};
use crate::workspace::typst_backend::{
    BackendError, BlockRequest, BlockResult, Compiled, TypstBackend,
};
use crate::workspace::typst_doc::{TypstDoc, TypstError};
use gsdv_core::task::AsHandle;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

/// 一个请求（编译或渲染）的上限。release-fast 实测：一块编译 p50 不到 1 ms、最慢几毫秒；
/// `#for i in range(100000000) {}` 要一分钟。5 秒只拦失控的源码，也给 debug 构建（测试）留足余量。
pub(crate) const TIME_LIMIT: Duration = Duration::from_secs(5);

/// 多久没有请求就关掉进程（下一个块再启动，约几十毫秒）。
pub(crate) const IDLE_LIMIT: Duration = Duration::from_secs(60);

/// 渲染请求的回答：编好的页（带像素），或一行原因（编译错误、超时、进程出错、未安装）。
pub(crate) type RenderReply = Result<Compiled, String>;

/// app 发给 owner 的请求。
enum Call {
    /// 编一份任务，或丢掉一个目标排队的任务。
    Math(Request),
    /// 按缩放与像素比渲染一块。
    Render {
        /// 块体。
        source: Arc<str>,
        /// 每 Typst pt 的 point 数。
        scale: f32,
        /// 每 point 的物理像素数。
        ppp: f32,
        /// 回答（调用方丢掉接收端时不渲染）。
        reply: oneshot::Sender<RenderReply>,
    },
}

/// app 持有的句柄：把请求交给 owner 任务。
pub(crate) struct TypstProcess {
    /// owner 的请求队列。
    calls: mpsc::UnboundedSender<Call>,
}

impl TypstProcess {
    /// 在 `runtime` 上启动 owner 任务（进程要等第一个请求才启动）。
    /// 示例：`TypstProcess::start(&rt, Sidecar::default(), Box::new(|out| tx.send(AppEvent::Typst(out))))`。
    pub(crate) fn start<B: TypstBackend>(
        runtime: &impl AsHandle,
        backend: B,
        deliver: Deliver<TypstDoc>,
    ) -> TypstProcess {
        let (calls, rx) = mpsc::unbounded_channel();
        let owner = Owner {
            backend,
            done: HashMap::new(),
            deliver,
        };
        // 分离任务：句柄全部丢弃（app 退出）时它停掉进程后结束。
        drop(gsdv_core::task::spawn_on(runtime, run(owner, rx)));
        TypstProcess { calls }
    }

    /// 提交一份任务。示例：`submit(job)` -> 稍后 `deliver(MathOutput::Typeset { .. })`。
    pub(crate) fn submit(&self, job: MathJob) {
        let _ = self.calls.send(Call::Math(Request::Typeset(job)));
    }

    /// 目标不再显示：丢掉它还在排队的任务（在编的那份照常编完，结果由 app 按归属丢弃）。
    /// 示例：排队 `[A1, B1]` 后 `forget(A)` -> 只编 `B1`。
    pub(crate) fn forget(&self, target: MathTarget) {
        let _ = self.calls.send(Call::Math(Request::Forget(target)));
    }

    /// 请求块 `source` 在 `scale`、`ppp` 下的像素；回答从返回的接收端到达。
    /// 示例：`render("$x$", 1.5, 2.0)` -> 稍后 `Ok(Compiled { 一页 60×40 px })`。
    pub(crate) fn render(
        &self,
        source: Arc<str>,
        scale: f32,
        ppp: f32,
    ) -> oneshot::Receiver<RenderReply> {
        let (reply, answer) = oneshot::channel();
        let _ = self.calls.send(Call::Render {
            source,
            scale,
            ppp,
            reply,
        });
        answer
    }
}

/// owner 任务的状态：后端（进程）与上一份任务的结果。
struct Owner<B: TypstBackend> {
    /// 唯一持有 Typst 进程的后端。
    backend: B,
    /// 上一份任务的结果（键 -> 结果），新任务里键相同的块直接复用。
    done: HashMap<FormulaKey, TypesetResult<TypstDoc>>,
    /// 任务结果回调（投递 `AppEvent::Typst`）。
    deliver: Deliver<TypstDoc>,
}

/// owner 主循环：取出排队的请求，先渲染（可见的纹理在等），再编每个目标最新的任务；进程在运行时最多等
/// [`IDLE_LIMIT`]，到时关掉它。句柄全部丢弃时停掉进程并结束。
/// 示例：队列 `[A1, R, A2]` -> 渲染 R，编 A2。
async fn run<B: TypstBackend>(mut owner: Owner<B>, mut calls: mpsc::UnboundedReceiver<Call>) {
    loop {
        let first = if owner.backend.running() {
            match tokio::time::timeout(IDLE_LIMIT, calls.recv()).await {
                Ok(Some(call)) => call,
                Ok(None) => break,
                Err(_) => {
                    log::info!("Typst process idle for {IDLE_LIMIT:?}; stopping it");
                    owner.backend.stop().await;
                    continue;
                }
            }
        } else {
            match calls.recv().await {
                Some(call) => call,
                None => break,
            }
        };
        let mut math = Vec::new();
        let mut renders = Vec::new();
        let mut take = |call| match call {
            Call::Math(request) => math.push(request),
            Call::Render {
                source,
                scale,
                ppp,
                reply,
            } => renders.push((source, scale, ppp, reply)),
        };
        take(first);
        while let Ok(call) = calls.try_recv() {
            take(call);
        }
        for (source, scale, ppp, reply) in renders {
            owner.render(source, scale, ppp, reply).await;
        }
        for job in pending_jobs(math) {
            owner.typeset(job).await;
        }
    }
    owner.backend.stop().await;
}

impl<B: TypstBackend> Owner<B> {
    /// 交给后端一个请求，最多等 [`TIME_LIMIT`]；超时就停掉进程（下一个请求重新启动）。
    /// 示例：死循环的块 -> 5 秒后 `Err(Failed("compile did not finish within 5 s; …"))`。
    async fn request(&mut self, request: BlockRequest) -> BlockResult {
        match tokio::time::timeout(TIME_LIMIT, self.backend.compile(request)).await {
            Ok(result) => result,
            Err(_) => {
                self.backend.stop().await;
                Err(BackendError::Failed(format!(
                    "compile did not finish within {} s; the Typst process was stopped \
                     (it restarts for the next block)",
                    TIME_LIMIT.as_secs()
                )))
            }
        }
    }

    /// 编一份任务的全部块：键在上一份任务结果里的复用，其余逐块请求（只要页尺寸）。可执行文件不存在时
    /// 整份任务回 `Unavailable`。示例：上一份 `[k1]`，这一份 `[k1, k2]` -> 只编 k2，交回两条结果。
    async fn typeset(&mut self, job: MathJob) {
        let mut done = HashMap::with_capacity(job.formulas.len());
        let mut results = Vec::with_capacity(job.formulas.len());
        for formula in &job.formulas {
            let reused = done
                .get(&formula.key)
                .or_else(|| self.done.get(&formula.key))
                .cloned();
            let (result, keep) = match reused {
                Some(result) => (result, true),
                None => {
                    let request = BlockRequest {
                        source: formula.source.clone(),
                        pixels: None,
                    };
                    match self.request(request).await {
                        Ok(Ok(compiled)) => (Ok(Arc::new(doc(&formula.source, compiled))), true),
                        Ok(Err(error)) => (Err(error), true),
                        Err(BackendError::Failed(reason)) => {
                            (Err(TypstError::plain(reason)), false)
                        }
                        Err(BackendError::NotInstalled(reason)) => {
                            (self.deliver)(MathOutput::Unavailable {
                                target: job.target,
                                generation: job.generation,
                                reason: reason.into(),
                            });
                            return;
                        }
                    }
                }
            };
            if keep {
                done.insert(formula.key, result.clone());
            }
            results.push((formula.key, result));
        }
        self.done = done;
        (self.deliver)(MathOutput::Typeset {
            target: job.target,
            generation: job.generation,
            results,
        });
    }

    /// 渲染一块并回答；调用方已经不等了就不渲染。
    /// 示例：`$x$`、scale 1.5、ppp 2 -> `Ok(Compiled { 一页带像素 })`；超时 -> `Err("compile did not finish …")`。
    async fn render(
        &mut self,
        source: Arc<str>,
        scale: f32,
        ppp: f32,
        reply: oneshot::Sender<RenderReply>,
    ) {
        if reply.is_closed() {
            return;
        }
        let request = BlockRequest {
            source,
            pixels: Some((scale, ppp)),
        };
        let answer = match self.request(request).await {
            Ok(Ok(compiled)) => Ok(compiled),
            Ok(Err(error)) => Err(error.message()),
            Err(BackendError::NotInstalled(reason) | BackendError::Failed(reason)) => Err(reason),
        };
        let _ = reply.send(answer);
    }
}

/// 编好的块 -> 文档状态里的一项（页尺寸、警告行、内容哈希）。
/// 示例：一页 40×10 pt、一条警告 -> `TypstDoc { pages_pt: [[40, 10]], warnings: ["warning: …"] }`。
fn doc(source: &Arc<str>, compiled: Compiled) -> TypstDoc {
    TypstDoc::new(
        source.clone(),
        compiled.pages.iter().map(|page| page.size_pt).collect(),
        compiled
            .warnings
            .iter()
            .map(|warning| format!("warning: {}", warning.line()))
            .collect(),
        compiled.fingerprint,
    )
}
