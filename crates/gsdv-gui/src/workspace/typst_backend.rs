//! Typst 后端：在另一个进程里编一个 ```` ```typst ```` 块（并按需光栅）的方式。gsdv 本身不链接 Typst。
//!
//! 进程生命周期的策略（什么时候启动、时限、空闲关闭、崩溃后重来）归 `typst_process` 的 owner；后端只负责
//! “怎么跟进程说话”：现在是常驻的 `gsdv-typst` 侧车（`typst_sidecar`），以后也可以是每次编译起一个进程
//! （例如官方 `typst compile` 输出 PNG、解析诊断），实现同一个 [`TypstBackend`] 即可。

use crate::workspace::typst_doc::{TypstDiagnostic, TypstError};
use std::future::Future;
use std::sync::Arc;

/// 编一块的请求。
#[derive(Clone, Debug)]
pub(crate) struct BlockRequest {
    /// 块体（原样是 Typst 的整个文档，诊断行列按它算）。
    pub(crate) source: Arc<str>,
    /// 要像素时的 `(scale, ppp)`：每 Typst pt 的 point 数与每 point 的物理像素数（像素比是两者之积）；
    /// `None` 只编译、只要页尺寸。
    pub(crate) pixels: Option<(f32, f32)>,
}

/// 编好的一页。
#[derive(Clone, Debug)]
pub(crate) struct CompiledPage {
    /// 页宽高（Typst pt）。
    pub(crate) size_pt: [f64; 2],
    /// 像素宽高（只编译时 `[0, 0]`）。
    pub(crate) size_px: [u32; 2],
    /// 预乘 RGBA8（只编译时为空）。
    pub(crate) rgba: Vec<u8>,
}

/// 编好的块。
#[derive(Clone, Debug)]
pub(crate) struct Compiled {
    /// 页（按页序，至少一页）。
    pub(crate) pages: Vec<CompiledPage>,
    /// 编译警告。
    pub(crate) warnings: Vec<TypstDiagnostic>,
    /// 全部页内容的哈希（两次相同就画得一样）。
    pub(crate) fingerprint: u128,
}

/// 后端本身出了问题（不是块的错）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BackendError {
    /// 没有可执行文件：块显示源码与“Typst component not installed”提示（以后在这里接下载）。
    NotInstalled(String),
    /// 启动失败、握手不对、进程崩溃、协议错误：这一块报错，下次重新启动。
    Failed(String),
}

/// 一次编译的结果：块编好或编译错误；或后端出错。
pub(crate) type BlockResult = Result<Result<Compiled, TypstError>, BackendError>;

/// 一种 Typst 后端。只由 `typst_process` 的 owner 任务持有和调用（一次一个请求）。
pub(crate) trait TypstBackend: Send + 'static {
    /// 编一块（需要时先启动进程）。owner 给它套时限：超时后 future 被丢弃，接着调用 [`TypstBackend::stop`]。
    /// 示例：`$x$`、`pixels: None` -> `Ok(Ok(一页，只有尺寸))`；可执行文件不存在 -> `Err(NotInstalled(..))`。
    fn compile(&mut self, request: BlockRequest) -> impl Future<Output = BlockResult> + Send;

    /// 立刻停掉它运行着的进程（超时、空闲、退出时）；没有进程时什么都不做。
    /// 示例：编译卡住 5 秒后 -> 进程被杀并回收，下一次 `compile` 重新启动。
    fn stop(&mut self) -> impl Future<Output = ()> + Send;

    /// 有没有进程在运行（owner 据此决定要不要等空闲时限）。示例：刚 `stop` 过 -> `false`。
    fn running(&self) -> bool;
}
