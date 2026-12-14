//! 常驻侧车后端 [`Sidecar`]：一个 `gsdv-typst` 子进程，在它的 stdin / stdout 上按 `typst-protocol` 一问一答。
//!
//! - 可执行文件（[`component_path`]）：环境变量 [`BIN_ENV`]，否则
//!   `~/.gsdv/components/typst/<protocol_version>/gsdv-typst`（只查找，不下载）；不存在时
//!   [`BackendError::NotInstalled`]。
//! - 第一次 [`TypstBackend::compile`] 时启动，读到握手（协议版本必须相同）才算就绪；进程退出、读写出错、
//!   回答对不上时丢掉进程（`kill_on_drop`），这一块报错，下一块重新启动。
//! - 全部 IO 是 tokio 异步的（没有线程）；时限、空闲关闭由 `typst_process` 的 owner 决定，它调用
//!   [`TypstBackend::stop`] 时杀掉并回收进程。

use crate::workspace::typst_backend::{
    BackendError, BlockRequest, BlockResult, Compiled, CompiledPage, TypstBackend,
};
use crate::workspace::typst_doc::{TypstDiagnostic, TypstError};
use std::io;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Instant;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use typst_protocol::{Diagnostic, Handshake, Outcome, PROTOCOL_VERSION, Request, Response};

/// 指定侧车可执行文件的环境变量（测试、开发时用）。示例：`GSDV_TYPST_BIN=target/release-fast/gsdv-typst`。
pub(crate) const BIN_ENV: &str = "GSDV_TYPST_BIN";

/// 侧车可执行文件的文件名。
const BIN_NAME: &str = "gsdv-typst";

/// 运行中的侧车进程与它的管道。
struct Running {
    /// 子进程（丢弃即被杀：`kill_on_drop`）。
    child: Child,
    /// 写请求帧。
    stdin: ChildStdin,
    /// 读握手与响应帧。
    stdout: BufReader<ChildStdout>,
}

/// 常驻侧车后端（只由 `typst_process` 的 owner 任务持有）。
#[derive(Default)]
pub(crate) struct Sidecar {
    /// 运行中的进程（第一次编译时启动，停掉或出错后为 `None`）。
    process: Option<Running>,
    /// 上一个请求编号。
    last_id: u64,
}

impl TypstBackend for Sidecar {
    /// 需要时启动侧车，发一帧请求、读一帧响应。进程出错时丢掉它（下次重启），这一块报
    /// [`BackendError::Failed`]。示例：`$x$` -> `Ok(Ok(Compiled { 一页 }))`；`#foo` -> `Ok(Err(..))`。
    async fn compile(&mut self, request: BlockRequest) -> BlockResult {
        if self.process.is_none() {
            self.process = Some(spawn().await?);
        }
        let running = self.process.as_mut().expect("just started");
        self.last_id += 1;
        let id = self.last_id;
        let (scale, ppp) = request.pixels.unwrap_or((0.0, 0.0));
        let frame = Request {
            id,
            source: request.source.to_string(),
            scale,
            ppp,
        }
        .encode();
        let started = Instant::now();
        let answer = exchange(running, &frame).await;
        log::debug!("typst block answered in {:?}", started.elapsed());
        let failed = |what: String| {
            BackendError::Failed(format!(
                "the Typst process failed ({what}); it restarts for the next block"
            ))
        };
        match answer {
            Ok(response) if response.id == id => Ok(convert(response.outcome)),
            Ok(response) => {
                self.process = None;
                Err(failed(format!(
                    "answered request {} instead of {id}",
                    response.id
                )))
            }
            Err(error) => {
                self.process = None;
                Err(failed(error.to_string()))
            }
        }
    }

    /// 杀掉并回收侧车（没有时什么都不做）。示例：超时后 -> 进程退出，`running()` 为 `false`。
    async fn stop(&mut self) {
        if let Some(mut running) = self.process.take() {
            // kill 发信号并等它退出（回收），不留僵尸进程。
            let _ = running.child.kill().await;
        }
    }

    /// 示例：启动后 -> `true`；`stop` 后 -> `false`。
    fn running(&self) -> bool {
        self.process.is_some()
    }
}

/// 侧车可执行文件的位置：[`BIN_ENV`]，否则 `~/.gsdv/components/typst/<protocol_version>/gsdv-typst`；
/// 进程没有 gsdv 主目录（测试没开 home store）时 `None`。
/// 示例：`GSDV_TYPST_BIN=/t/gsdv-typst` -> `Some(/t/gsdv-typst)`；生产 -> `~/.gsdv/components/typst/1/gsdv-typst`。
pub(crate) fn component_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(BIN_ENV) {
        return Some(PathBuf::from(path));
    }
    let home = crate::workspace::data::home_gsdv_dir()?;
    Some(
        home.join("components")
            .join("typst")
            .join(PROTOCOL_VERSION.to_string())
            .join(format!("{BIN_NAME}{}", std::env::consts::EXE_SUFFIX)),
    )
}

/// 找到可执行文件、启动侧车、读握手（协议版本必须是 [`PROTOCOL_VERSION`]）。
/// 示例：文件不存在 -> `Err(NotInstalled("Typst component not installed: … is missing"))`。
async fn spawn() -> Result<Running, BackendError> {
    let Some(program) = component_path() else {
        return Err(BackendError::NotInstalled(
            "Typst component not installed (no gsdv home directory)".to_string(),
        ));
    };
    match tokio::fs::metadata(&program).await {
        Ok(meta) if meta.is_file() => {}
        _ => {
            return Err(BackendError::NotInstalled(format!(
                "Typst component not installed: {} is missing",
                program.display()
            )));
        }
    }
    let started = Instant::now();
    let failed = |what: String| {
        BackendError::Failed(format!("could not start {}: {what}", program.display()))
    };
    let mut child = Command::new(&program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| failed(error.to_string()))?;
    let stdin = child.stdin.take().expect("stdin is piped");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout is piped"));
    let payload = read_frame(&mut stdout)
        .await
        .map_err(|error| failed(error.to_string()))?
        .ok_or_else(|| failed("it exited before its handshake".to_string()))?;
    let handshake = Handshake::decode(&payload).map_err(|error| failed(error.to_string()))?;
    if handshake.protocol_version != PROTOCOL_VERSION {
        return Err(failed(format!(
            "it speaks protocol {}, gsdv needs {PROTOCOL_VERSION}",
            handshake.protocol_version
        )));
    }
    log::info!(
        "Typst {} sidecar ready in {:?}",
        handshake.typst_version,
        started.elapsed()
    );
    Ok(Running {
        child,
        stdin,
        stdout,
    })
}

/// 发一帧请求、读一帧响应。示例：`$x$` 的请求 -> 同一 id 的 `Response`；进程已退出 -> `Err(..)`。
async fn exchange(running: &mut Running, frame: &[u8]) -> io::Result<Response> {
    write_frame(&mut running.stdin, frame).await?;
    let payload = read_frame(&mut running.stdout)
        .await?
        .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "the process exited"))?;
    Response::decode(&payload).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// 写一帧（4 字节小端长度加载荷）并 flush。示例：`b"Q.."` -> 长度前缀 + 载荷。
async fn write_frame(out: &mut ChildStdin, payload: &[u8]) -> io::Result<()> {
    let len = u32::try_from(payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "frame too large"))?;
    out.write_all(&len.to_le_bytes()).await?;
    out.write_all(payload).await?;
    out.flush().await
}

/// 读一帧；对方在帧边界关闭时 `Ok(None)`，长度超过协议上限时报错。示例：握手帧 -> `Some(b"H..")`。
async fn read_frame(input: &mut (impl AsyncRead + Unpin)) -> io::Result<Option<Vec<u8>>> {
    let mut prefix = [0u8; 4];
    match input.read_exact(&mut prefix).await {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let len = typst_protocol::frame::frame_len(prefix)?;
    let mut payload = vec![0u8; len];
    input.read_exact(&mut payload).await?;
    Ok(Some(payload))
}

/// 协议的结果 -> 后端结果。示例：`Errors([foo, line 2, col 2])` -> `Err(TypstError { at: Some((2, 2)) })`。
fn convert(outcome: Outcome) -> Result<Compiled, TypstError> {
    match outcome {
        Outcome::Pages {
            pages,
            warnings,
            fingerprint,
        } => Ok(Compiled {
            pages: pages
                .into_iter()
                .map(|page| CompiledPage {
                    size_pt: [page.width_pt, page.height_pt],
                    size_px: [page.width_px, page.height_px],
                    rgba: page.rgba,
                })
                .collect(),
            warnings: warnings.into_iter().map(diagnostic).collect(),
            fingerprint,
        }),
        Outcome::Errors(errors) => Err(TypstError {
            errors: errors.into_iter().map(diagnostic).collect(),
        }),
    }
}

/// 协议的诊断 -> gsdv 的诊断（行列 0 表示没有位置）。示例：`line 2, col 2` -> `at: Some((2, 2))`。
fn diagnostic(diagnostic: Diagnostic) -> TypstDiagnostic {
    TypstDiagnostic {
        message: diagnostic.message,
        hints: diagnostic.hints,
        at: (diagnostic.line > 0).then_some((diagnostic.line as usize, diagnostic.col as usize)),
    }
}
