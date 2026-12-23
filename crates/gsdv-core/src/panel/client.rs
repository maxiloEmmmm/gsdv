//! 面板长连接（客户端）：连接 hook socket，先发 hello，再连续发送长度前缀的事件帧。
//!
//! 帧格式与旧 hook 相同（4 字节大端长度 + `key:data`，单帧 ≤ 64KB），key 固定为 `panel`：
//! - `panel:{"hello":{...}}`：首帧，声明作用域、默认面板、生产者类型；
//! - `panel:[event, ...]`：一批事件；
//! - `panel:{"bye":{}}`：生产者正常结束（没有 bye 就断开 = 中断）。

use super::ack::EventAck;
use crate::hook::{self, MAX_HOOK_PAYLOAD_LEN};
#[cfg(unix)]
use anyhow::Context;
use anyhow::{Result, bail};
use serde_json::{Value, json};
#[cfg(unix)]
use std::io::Write;
use std::path::Path;
use std::time::Duration;

/// 面板 hook key。
pub const PANEL_KEY: &str = "panel";
/// 托管终端注入的作用域（workspace + 终端身份）。
pub const PANEL_SCOPE_ENV: &str = "GSDV_PANEL_SCOPE";
/// hook endpoint 环境变量。
pub const HOOK_ENDPOINT_ENV: &str = "GSDV_HOOK_ENDPOINT";
/// 单帧 JSON 预算：留出 key 与余量。
const FRAME_BUDGET: usize = MAX_HOOK_PAYLOAD_LEN - 64;

/// 连接握手信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelHello {
    /// `GSDV_PANEL_SCOPE` 原文。
    pub scope: Option<String>,
    /// 事件没写 `panel` 时的默认面板 id。
    pub panel: String,
    /// `watch` 或 `panel`。
    pub producer: String,
    /// 单次命令：断开不改变面板生命周期。
    pub oneshot: bool,
    /// 相对路径的解析目录。
    pub cwd: Option<String>,
    /// 请求确认回执（§5.1）：gsdv 应用完事件后逐个回报结果，且不自动创建面板。
    pub ack: bool,
}

impl PanelHello {
    pub fn to_value(&self) -> Value {
        json!({"hello": {
            "v": super::protocol::PANEL_PROTOCOL_VERSION,
            "scope": self.scope,
            "panel": self.panel,
            "producer": self.producer,
            "oneshot": self.oneshot,
            "cwd": self.cwd,
            "ack": self.ack,
        }})
    }

    /// 从 hello 帧解析。
    pub fn from_value(value: &Value) -> Option<Self> {
        let hello = value.get("hello")?.as_object()?;
        let text = |key: &str| hello.get(key).and_then(Value::as_str).map(str::to_string);
        Some(Self {
            scope: text("scope"),
            panel: text("panel").filter(|panel| !panel.is_empty())?,
            producer: text("producer").unwrap_or_else(|| "panel".into()),
            oneshot: hello
                .get("oneshot")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            cwd: text("cwd"),
            ack: hello.get("ack").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// 当前进程环境里的 hook endpoint。
pub fn env_endpoint() -> Option<String> {
    std::env::var(HOOK_ENDPOINT_ENV)
        .ok()
        .filter(|endpoint| !endpoint.is_empty())
}

/// 当前进程环境里的面板作用域。
pub fn env_scope() -> Option<String> {
    std::env::var(PANEL_SCOPE_ENV)
        .ok()
        .filter(|scope| !scope.is_empty())
}

/// 当前目录（相对路径解析用）。
pub fn current_dir_string() -> Option<String> {
    std::env::current_dir()
        .ok()
        .map(|dir| dir.display().to_string())
}

/// 把事件分批编码成帧 payload（每帧 ≤ 64KB）；单个事件超限时报错。
pub fn encode_event_frames(events: &[Value]) -> Result<Vec<Vec<u8>>, (usize, usize)> {
    let mut frames = Vec::new();
    let mut current = String::from("[");
    for (index, event) in events.iter().enumerate() {
        let text = event.to_string();
        if text.len() + 2 > FRAME_BUDGET {
            return Err((index, text.len()));
        }
        if current.len() + text.len() + 2 > FRAME_BUDGET {
            current.push(']');
            frames.push(std::mem::replace(&mut current, String::from("[")));
        }
        if current.len() > 1 {
            current.push(',');
        }
        current.push_str(&text);
    }
    if current.len() > 1 {
        current.push(']');
        frames.push(current);
    }
    frames
        .into_iter()
        .map(|payload| hook::encode_hook_frame(PANEL_KEY, &payload).map_err(|_| (0, payload.len())))
        .collect()
}

/// 已建立的面板连接。
pub struct PanelConnection {
    #[cfg(unix)]
    stream: std::os::unix::net::UnixStream,
}

impl PanelConnection {
    /// 连接并发送 hello。`timeout` 同时作为写超时：app 卡住时不无限阻塞发送线程。
    pub fn connect(endpoint: &str, hello: &PanelHello, timeout: Duration) -> Result<Self> {
        #[cfg(unix)]
        {
            let stream = std::os::unix::net::UnixStream::connect(endpoint)
                .with_context(|| format!("failed to connect panel socket {endpoint}"))?;
            stream.set_write_timeout(Some(timeout)).ok();
            let mut connection = Self { stream };
            connection.send_payload(&hello.to_value().to_string())?;
            Ok(connection)
        }
        #[cfg(not(unix))]
        {
            let _ = (endpoint, hello, timeout);
            bail!("panel streaming is only supported on unix")
        }
    }

    fn send_payload(&mut self, payload: &str) -> Result<()> {
        let frame = hook::encode_hook_frame(PANEL_KEY, payload)?;
        self.write_frame(&frame)
    }

    fn write_frame(&mut self, frame: &[u8]) -> Result<()> {
        #[cfg(unix)]
        {
            self.stream
                .write_all(frame)
                .context("failed to write panel frame")
        }
        #[cfg(not(unix))]
        {
            let _ = frame;
            bail!("panel streaming is only supported on unix")
        }
    }

    /// 发送一批事件；超限的单个事件丢弃并返回丢弃数。
    pub fn send_events(&mut self, events: &[Value]) -> Result<usize> {
        let mut dropped = 0;
        let mut start = 0;
        while start < events.len() {
            match encode_event_frames(&events[start..]) {
                Ok(frames) => {
                    for frame in frames {
                        self.write_frame(&frame)?;
                    }
                    break;
                }
                Err((index, _)) => {
                    if index > 0 {
                        for frame in encode_event_frames(&events[start..start + index])
                            .map_err(|(_, len)| anyhow::anyhow!("event too large: {len}"))?
                        {
                            self.write_frame(&frame)?;
                        }
                    }
                    dropped += 1;
                    start += index + 1;
                }
            }
        }
        Ok(dropped)
    }

    /// 发 bye、关闭写端，再读回执（hello 请求了 `ack`）。
    fn finish_with_acks(
        mut self,
        hello_timeout: Duration,
        result_timeout: Duration,
    ) -> Result<AckOutcome> {
        self.send_payload(&json!({"bye": {}}).to_string())?;
        #[cfg(unix)]
        {
            let _ = self.stream.flush();
            let _ = self.stream.shutdown(std::net::Shutdown::Write);
            let stream = self.stream;
            let mut reader = std::io::BufReader::new(&stream);
            Ok(read_acks(
                &mut reader,
                |timeout| {
                    let _ = stream.set_read_timeout(Some(timeout));
                },
                hello_timeout,
                result_timeout,
            ))
        }
        #[cfg(not(unix))]
        {
            let _ = (hello_timeout, result_timeout);
            Ok(AckOutcome::Unsupported)
        }
    }

    /// 正常结束：发 bye 再关闭。
    pub fn finish(mut self) -> Result<()> {
        self.send_payload(&json!({"bye": {}}).to_string())?;
        #[cfg(unix)]
        {
            let _ = self.stream.flush();
            let _ = self.stream.shutdown(std::net::Shutdown::Write);
        }
        Ok(())
    }
}

/// 等 hello 回执的最长时间：旧版 gsdv 不回执，超时即视为旧版、静默成功。
pub const HELLO_ACK_TIMEOUT: Duration = Duration::from_secs(1);
/// 等事件结果的最长时间（从发完事件算起）：app 忙时超时，提示后静默成功。
pub const RESULT_ACK_TIMEOUT: Duration = Duration::from_secs(2);
/// How long `gsdv panel save` waits for its result.
pub const SAVE_ACK_TIMEOUT: Duration = Duration::from_secs(20);

/// 单次命令的回执结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AckOutcome {
    /// gsdv 应用完事件：每个事件的结果（可能少于事件数：缺的视为成功）与目标面板视口。
    Acked {
        /// 每个事件的结果。
        acks: Vec<EventAck>,
        /// 目标面板正文的可见尺寸（spec px）。
        viewport: Option<super::canvas::PanelViewport>,
    },
    /// 对端不回执（旧版 gsdv）：与以前一样静默成功。
    Unsupported,
    /// 回执了 hello，但结果没在时限内到达。
    TimedOut,
}

/// 读回执：先等 hello 行（`hello_timeout`），再等到 `done` 行（`result_timeout`，从调用时算起）。
pub fn read_acks<R: std::io::BufRead>(
    reader: &mut R,
    mut set_timeout: impl FnMut(Duration),
    hello_timeout: Duration,
    result_timeout: Duration,
) -> AckOutcome {
    let start = std::time::Instant::now();
    let mut hello = false;
    let mut acks = Vec::new();
    loop {
        let limit = if hello { result_timeout } else { hello_timeout };
        let Some(remaining) = limit
            .checked_sub(start.elapsed())
            .filter(|left| !left.is_zero())
        else {
            break;
        };
        set_timeout(remaining);
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if value.get("ack").and_then(Value::as_str) == Some("hello") {
            hello = true;
        } else if value.get("done").is_some() {
            let viewport = value
                .get("viewport")
                .and_then(super::canvas::PanelViewport::from_value);
            return AckOutcome::Acked { acks, viewport };
        } else if let Some(ack) = EventAck::from_value(&value) {
            acks.push(ack);
        }
    }
    if hello {
        AckOutcome::TimedOut
    } else {
        AckOutcome::Unsupported
    }
}

/// 单次发送：连接、hello（请求回执）、事件、bye，再读回执。`gsdv panel` 用。
///
/// A `save` ends with a Git commit, so its result may take longer.
pub fn send_oneshot(endpoint: &str, panel: &str, events: &[Value]) -> Result<AckOutcome> {
    let saves = events.iter().any(|event| event["op"] == "save");
    send_oneshot_with(
        endpoint,
        panel,
        events,
        HELLO_ACK_TIMEOUT,
        if saves {
            SAVE_ACK_TIMEOUT
        } else {
            RESULT_ACK_TIMEOUT
        },
    )
}

pub fn send_oneshot_with(
    endpoint: &str,
    panel: &str,
    events: &[Value],
    hello_timeout: Duration,
    result_timeout: Duration,
) -> Result<AckOutcome> {
    for (index, event) in events.iter().enumerate() {
        let len = event.to_string().len();
        if len + 2 > FRAME_BUDGET {
            bail!(
                "event {index} is too large ({len} bytes > {} KB); use a file reference such as `--md-file`",
                MAX_HOOK_PAYLOAD_LEN / 1024
            );
        }
    }
    let hello = PanelHello {
        scope: env_scope(),
        panel: panel.to_string(),
        producer: "panel".into(),
        oneshot: true,
        cwd: current_dir_string(),
        ack: true,
    };
    let mut connection = PanelConnection::connect(endpoint, &hello, Duration::from_secs(5))?;
    connection.send_events(events)?;
    connection.finish_with_acks(hello_timeout, result_timeout)
}

/// 相对路径转绝对路径（`--md-file` 等 CLI 参数）。
pub fn absolute_path(path: &Path) -> String {
    if path.is_absolute() {
        return path.display().to_string();
    }
    std::env::current_dir()
        .map(|dir| dir.join(path))
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string()
}
