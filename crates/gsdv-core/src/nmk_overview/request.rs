//! `gsdv nmk overview [--panel ID] [--markdown]`：经 gsdv 的 hook socket 请 app 打开（并持续更新）
//! 全局视图面板，或返回同样内容的 Markdown。只读，不需要 NMK 身份：gsdv 启动的任何终端都能调用。
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// hook 帧的 key。
pub const KEY: &str = "nmk_overview";

/// 用法。
const USAGE: &str = "\
usage: gsdv nmk overview [--panel ID] [--markdown]

Open a Live Panel (default id nmk-overview) with the workspace's NMK overview, computed from the
ledger, the reference graph and events.jsonl: the requirement graph with coordination parts,
prerequisites and blocks (G6), lanes and K activity (G2), the block list and the open changes.
gsdv keeps the same panel up to date when the NMK state changes while it is visible.
--markdown prints the same content as Markdown instead. Run inside a gsdv terminal.
";

/// CLI 发给 app 的请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// 工作区根（gsdv 注入的 `GSDV_WORKSPACE_DIR`）。
    pub workspace: PathBuf,
    /// 面板 id；`None` 用默认的 `nmk-overview`。
    #[serde(default)]
    pub panel: Option<String>,
    /// 返回 Markdown 而不是打开面板。
    #[serde(default)]
    pub markdown: bool,
}

/// app 的回复：面板模式为 `{"panel": ID}`，Markdown 模式为字符串。
pub type Reply = std::result::Result<Value, String>;

/// 解析参数；`Ok(None)` 表示打印用法。
///
/// 例：`["--panel", "ov"]` -> `Some(("ov", false))`；`["--markdown"]` -> `Some((None, true))`。
fn parse(args: &[&str]) -> Result<Option<(Option<String>, bool)>> {
    let (mut panel, mut markdown) = (None, false);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match *arg {
            "--help" | "-h" => return Ok(None),
            "--markdown" => markdown = true,
            "--panel" => {
                let id = rest.next().context("--panel needs an id")?;
                panel = Some((*id).to_owned());
            }
            other => bail!("unexpected argument `{other}`\n{USAGE}"),
        }
    }
    Ok(Some((panel, markdown)))
}

/// 运行 `gsdv nmk overview …` 并返回退出码。
///
/// 例：`["--markdown"]` -> 打印 Markdown，0；不在 gsdv 里 -> 打印原因，1；`["--x"]` -> 2。
pub fn run_cli(args: &[&str]) -> i32 {
    let (panel, markdown) = match parse(args) {
        Ok(Some(parsed)) => parsed,
        Ok(None) => {
            print!("{USAGE}");
            return 0;
        }
        Err(error) => {
            eprintln!("gsdv nmk overview: {error:#}");
            return 2;
        }
    };
    match call(panel, markdown) {
        Ok(Value::String(text)) => {
            print!("{text}");
            0
        }
        Ok(value) => {
            println!("{value}");
            0
        }
        Err(error) => {
            eprintln!("gsdv nmk overview: {error:#}");
            1
        }
    }
}

/// 把请求发给本工作区的 gsdv 并等它回复。例：Markdown 模式 -> `Value::String(…)`。
#[cfg(unix)]
fn call(panel: Option<String>, markdown: bool) -> Result<Value> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let required = |name| {
        std::env::var(name)
            .ok()
            .filter(|value| !value.is_empty())
            .with_context(|| format!("missing {name}: run inside a gsdv terminal"))
    };
    let endpoint = required("GSDV_HOOK_ENDPOINT")?;
    let request = Request {
        workspace: required("GSDV_WORKSPACE_DIR")?.into(),
        panel,
        markdown,
    };
    let frame = crate::hook::encode_hook_frame(KEY, &serde_json::to_string(&request)?)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut stream = tokio::net::UnixStream::connect(endpoint)
                .await
                .context("connect to gsdv")?;
            stream.write_all(&frame).await.context("send request")?;
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.context("read reply")?;
            let reply: Reply = serde_json::from_slice(&bytes).context("invalid gsdv reply")?;
            reply.map_err(anyhow::Error::msg)
        })
}

/// 其他平台没有 socket。
#[cfg(not(unix))]
fn call(_: Option<String>, _: bool) -> Result<Value> {
    bail!("gsdv nmk overview requires a Unix socket")
}

/// 解码请求，交给 drain，把它的回复写回同一连接（一行 JSON）。
///
/// 例：NMK 未开启 -> `{"Err": "…"}`；打开面板 -> `{"Ok": {"panel": "nmk-overview"}}`。
#[cfg(unix)]
pub async fn serve(
    mut stream: tokio::net::UnixStream,
    data: &str,
    enqueue: impl FnOnce(Request, tokio::sync::oneshot::Sender<Reply>) -> bool,
) {
    use tokio::io::AsyncWriteExt;
    let reply = match serde_json::from_str::<Request>(data) {
        Ok(request) => {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            if enqueue(request, sender) {
                receiver
                    .await
                    .unwrap_or_else(|_| Err("workspace closed before completion".into()))
            } else {
                Err("gsdv event loop is closed".into())
            }
        }
        Err(error) => Err(format!("invalid overview request: {error}")),
    };
    if let Ok(mut bytes) = serde_json::to_vec(&reply) {
        bytes.push(b'\n');
        let _ = stream.write_all(&bytes).await;
    }
}
