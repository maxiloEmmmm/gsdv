//! `gsdv watch [opts] -- cmd …`：透明运行命令，把它发出的面板事件送到 gsdv。
//!
//! - stdout / stderr 原样透传（只去掉合法的 `::gsdv {json}` 整行），stdin 继承，退出码照搬
//!   （信号按 128+N）。
//! - 事件来源：标记行，或 `GSDV_PANEL_FD=3` / `GSDV_PANEL_PIPE=/dev/fd/3` 旁路管道（每行一个 JSON）。
//! - 默认不开任何面板：只有命令发出事件时才打开。`--panel` 打开默认面板（命令行、日志尾部、
//!   结束状态），`--delay MS` 让默认面板只在命令运行超过 MS 后出现。
//! - 发送在独立线程，按 id 合并 `set`、截断 `append` 积压；socket 慢或不可用时丢弃，
//!   绝不阻塞子进程输出。不在 gsdv 里时静默降级。

#[cfg(unix)]
use super::client::{self, PanelConnection, PanelHello};
use super::protocol::{MARKER_PREFIX, PanelLayout, parse_marker_line};
use serde_json::Value;
use std::ffi::OsString;
use std::time::Duration;
// 发送线程与 PTY 转发只在 Unix 上运行（见 `run_watch`）。
#[cfg(unix)]
use {
    super::protocol::parse_events,
    serde_json::json,
    std::collections::{HashMap, VecDeque},
    std::io::{Read, Write},
    std::sync::{Arc, Condvar, Mutex},
    std::time::Instant,
};

/// 默认面板日志块 id。
pub const DEFAULT_LOG_ID: &str = "_log";
/// 默认面板状态块 id。
pub const DEFAULT_STATUS_ID: &str = "_status";
/// 默认日志保留行数。
const DEFAULT_LOG_LINES: usize = 200;
/// 标记行最大长度：超过就当普通输出透传。
const MAX_MARKER_LINE: usize = 1024 * 1024;
/// 日志单行最大字节数。
const MAX_LOG_LINE: usize = 4096;
/// 发送队列上限（事件数）：超出时丢弃最旧的 append。
#[cfg(unix)]
const MAX_PENDING_EVENTS: usize = 4096;
/// 发送队列里 append 行数上限。
#[cfg(unix)]
const MAX_PENDING_LINES: usize = 20_000;
/// 发送节奏：合并这段时间内的事件。
#[cfg(unix)]
const SEND_INTERVAL: Duration = Duration::from_millis(40);
/// socket 写超时：超过就放弃面板（降级）。
#[cfg(unix)]
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);
/// 结束时等待发送线程的上限。
#[cfg(unix)]
const FINISH_TIMEOUT: Duration = Duration::from_secs(3);

/// 命令行选项。
#[derive(Debug, Clone, PartialEq)]
pub struct WatchOptions {
    pub id: Option<String>,
    pub title: Option<String>,
    pub layout: Option<PanelLayout>,
    /// 打开默认面板。
    pub panel: bool,
    /// 默认面板延迟出现。
    pub delay: Option<Duration>,
    /// 日志保留行数。
    pub log_lines: usize,
    pub command: Vec<OsString>,
}

const USAGE: &str = "usage: gsdv watch [--id ID] [--title TITLE] [--layout right|bottom|modal|auto] \
[--panel] [--delay MS] [--lines N] -- cmd [args...]";

/// 解析 `gsdv watch` 参数。
pub fn parse_watch_args<I>(args: I) -> Result<WatchOptions, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut options = WatchOptions {
        id: None,
        title: None,
        layout: None,
        panel: false,
        delay: None,
        log_lines: DEFAULT_LOG_LINES,
        command: Vec::new(),
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let Some(text) = arg.to_str() else {
            options.command.push(arg);
            options.command.extend(args);
            break;
        };
        let mut value = |name: &str| {
            args.next()
                .and_then(|value| value.into_string().ok())
                .ok_or_else(|| format!("{name} needs a value\n{USAGE}"))
        };
        match text {
            "--" => {
                options.command.extend(args);
                break;
            }
            "--id" => options.id = Some(value("--id")?),
            "--title" => options.title = Some(value("--title")?),
            "--layout" => {
                options.layout =
                    Some(PanelLayout::parse(&value("--layout")?).map_err(|error| error.0)?)
            }
            "--panel" => options.panel = true,
            "--delay" => {
                let ms = value("--delay")?;
                let ms = ms
                    .parse::<u64>()
                    .map_err(|_| format!("--delay expects milliseconds, got `{ms}`"))?;
                options.delay = Some(Duration::from_millis(ms));
            }
            "--lines" => {
                let lines = value("--lines")?;
                options.log_lines = lines
                    .parse::<usize>()
                    .ok()
                    .filter(|lines| *lines > 0)
                    .ok_or_else(|| format!("--lines expects a positive number, got `{lines}`"))?
                    .min(2000);
            }
            "-h" | "--help" => return Err(USAGE.to_string()),
            flag if flag.starts_with("--") => {
                return Err(format!("unknown watch option `{flag}`\n{USAGE}"));
            }
            _ => {
                options.command.push(arg);
                options.command.extend(args);
                break;
            }
        }
    }
    if options.command.is_empty() {
        return Err(format!("missing command\n{USAGE}"));
    }
    Ok(options)
}

/// 标记行过滤器：逐块喂入字节，输出透传字节、事件与日志行。
///
/// 只有行首可能是 `::gsdv ` 前缀的少量字节会暂存等待下一块；其他字节立即透传，
/// 所以没有换行的提示符（`Password: `）不会被延迟。暂存的前缀在输入空闲
/// [`PREFIX_IDLE_FLUSH`] 后由读取线程用 [`MarkerFilter::flush_pending_prefix`] 原样输出
/// （例如以 `:` 开头、没有换行的提示符）。
#[derive(Debug, Default)]
pub struct MarkerFilter {
    /// 行首暂存（前缀匹配中或标记行内容）。
    held: Vec<u8>,
    /// 当前行已确定是普通输出。
    passing: bool,
    /// 当前行已确定是标记行。
    marker: bool,
    /// 日志行组装。
    log_partial: Vec<u8>,
}

/// 一次喂入的结果。
#[derive(Debug, Default, PartialEq)]
pub struct FilterOutput {
    pub passthrough: Vec<u8>,
    pub events: Vec<Value>,
    pub log_lines: Vec<String>,
    /// 看起来是面板事件、但不是合法 JSON 的行（错误说明）。原样透传，结束时汇总到 stderr。
    pub invalid: Vec<String>,
}

/// 行首暂存的前缀等待后续字节的最长时间：超过就当普通输出放行。
pub const PREFIX_IDLE_FLUSH: Duration = Duration::from_millis(50);

impl MarkerFilter {
    /// 行首有正在匹配、尚未确定的前缀字节。
    pub fn has_pending_prefix(&self) -> bool {
        !self.marker && !self.passing && !self.held.is_empty()
    }

    /// 输入空闲：把暂存的前缀字节当普通输出放行（本行之后的字节直接透传）。
    pub fn flush_pending_prefix(&mut self, out: &mut FilterOutput) {
        if self.has_pending_prefix() {
            let held = std::mem::take(&mut self.held);
            self.emit(&held, out);
            self.passing = true;
        }
    }

    pub fn feed(&mut self, chunk: &[u8], out: &mut FilterOutput) {
        let prefix = MARKER_PREFIX.as_bytes();
        let mut index = 0;
        while index < chunk.len() {
            if self.passing {
                let end = chunk[index..]
                    .iter()
                    .position(|byte| *byte == b'\n')
                    .map(|offset| index + offset + 1);
                let stop = end.unwrap_or(chunk.len());
                self.emit(&chunk[index..stop], out);
                index = stop;
                if end.is_some() {
                    self.passing = false;
                }
                continue;
            }
            if self.marker {
                let end = chunk[index..].iter().position(|byte| *byte == b'\n');
                let stop = end.map_or(chunk.len(), |offset| index + offset);
                self.held.extend_from_slice(&chunk[index..stop]);
                index = stop;
                if end.is_some() {
                    index += 1;
                    self.finish_marker_line(true, out);
                } else if self.held.len() > MAX_MARKER_LINE {
                    let held = std::mem::take(&mut self.held);
                    self.marker = false;
                    self.passing = true;
                    self.emit(&held, out);
                }
                continue;
            }
            // 行首：匹配前缀。
            let byte = chunk[index];
            if self.held.len() < prefix.len() && byte == prefix[self.held.len()] {
                self.held.push(byte);
                index += 1;
                if self.held.len() == prefix.len() {
                    self.marker = true;
                }
                continue;
            }
            let held = std::mem::take(&mut self.held);
            self.emit(&held, out);
            self.passing = true;
        }
    }

    /// 输入结束：暂存内容按原样或事件处理，未完结日志行也输出。
    pub fn finish(&mut self, out: &mut FilterOutput) {
        if self.marker {
            self.finish_marker_line(false, out);
        } else {
            let held = std::mem::take(&mut self.held);
            self.emit(&held, out);
        }
        self.passing = false;
        if !self.log_partial.is_empty() {
            let partial = std::mem::take(&mut self.log_partial);
            out.log_lines.push(log_line(&partial));
        }
    }

    fn finish_marker_line(&mut self, newline: bool, out: &mut FilterOutput) {
        self.marker = false;
        let held = std::mem::take(&mut self.held);
        let text = String::from_utf8_lossy(&held);
        match parse_marker_line(&text) {
            Some(Ok(value)) if value.is_object() || value.is_array() => match value {
                Value::Array(items) => out.events.extend(items),
                value => out.events.push(value),
            },
            parsed => {
                // 不是合法事件：原样透传，方便调用方看到自己的错误。
                let reason = match parsed {
                    Some(Err(error)) => error.to_string(),
                    _ => "expected a JSON object or array of objects".to_string(),
                };
                out.invalid.push(invalid_line(&reason, &text));
                self.emit(&held, out);
                if newline {
                    self.emit(b"\n", out);
                }
            }
        }
    }

    fn emit(&mut self, bytes: &[u8], out: &mut FilterOutput) {
        if bytes.is_empty() {
            return;
        }
        out.passthrough.extend_from_slice(bytes);
        for byte in bytes {
            if *byte == b'\n' {
                let partial = std::mem::take(&mut self.log_partial);
                out.log_lines.push(log_line(&partial));
            } else if self.log_partial.len() < MAX_LOG_LINE {
                self.log_partial.push(*byte);
            }
        }
    }
}

/// 无效事件说明：原因 + 行首片段。
fn invalid_line(reason: &str, line: &str) -> String {
    let line = line.trim_end();
    let snippet: String = line.chars().take(80).collect();
    let more = if snippet.len() < line.len() {
        "…"
    } else {
        ""
    };
    format!("{reason}\n    in: {snippet}{more}")
}

/// 日志行：去掉 `\r`，进度条式回车覆盖只取最后一段。
fn log_line(bytes: &[u8]) -> String {
    let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    let last = bytes
        .iter()
        .rposition(|byte| *byte == b'\r')
        .map_or(bytes, |index| &bytes[index + 1..]);
    String::from_utf8_lossy(last).into_owned()
}

/// 发送端共享状态（producer 线程写，发送线程读）。
#[cfg(unix)]
struct Outbox {
    state: Mutex<OutboxState>,
    wake: Condvar,
}

#[cfg(unix)]
struct OutboxState {
    /// 面板已打开（已发出首个事件）。
    opened: bool,
    /// `--panel` 默认面板。
    default_panel: bool,
    /// 默认面板延迟打开的时刻。
    open_at: Option<Instant>,
    /// 打开前的日志尾部（打开时作为初始内容）。
    tail: VecDeque<String>,
    log_capacity: usize,
    /// 日志行要不要追加到 `_log`。
    route_log: bool,
    /// 结束时要不要设置 `_status`。
    route_status: bool,
    title: String,
    layout: Option<PanelLayout>,
    pending: VecDeque<Value>,
    pending_lines: usize,
    /// 待发 `set`（无 replace）的位置：`(panel, id)` -> pending 下标偏移基准。
    set_index: HashMap<(Option<String>, String), u64>,
    /// pending 队首在全局序号里的位置（用于 set_index 定位）。
    pending_base: u64,
    dropped: u64,
    finished: Option<(i32, Duration)>,
    /// 发送线程已退出或 socket 不可用。
    disabled: bool,
    /// 无效事件数与第一条说明（结束时汇总到 stderr）。
    invalid: usize,
    first_invalid: Option<String>,
}

#[cfg(unix)]
impl Outbox {
    fn new(options: &WatchOptions, title: String, started: Instant) -> Self {
        Self {
            state: Mutex::new(OutboxState {
                opened: false,
                default_panel: options.panel,
                open_at: options
                    .panel
                    .then(|| started + options.delay.unwrap_or_default()),
                tail: VecDeque::new(),
                log_capacity: options.log_lines,
                route_log: options.panel,
                route_status: options.panel,
                title,
                layout: options.layout,
                pending: VecDeque::new(),
                pending_lines: 0,
                set_index: HashMap::new(),
                pending_base: 0,
                dropped: 0,
                finished: None,
                disabled: false,
                invalid: 0,
                first_invalid: None,
            }),
            wake: Condvar::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, OutboxState> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// 一次过滤结果入队：脚本事件立即打开面板；有事件或日志行时唤醒发送线程。
    ///
    /// 示例：面板已打开后命令又输出 `later-line` -> 一个 `append` 入队，约一个发送间隔后到达面板。
    fn push(&self, mut output: FilterOutput) {
        // 本地校验：结构错误（未知 op、缺字段）照常发送（面板头部计数），同时记下来汇总。
        for event in &output.events {
            if let Err(error) = parse_events(event) {
                output.invalid.push(invalid_line(
                    &error.to_string(),
                    &serde_json::to_string(event).unwrap_or_default(),
                ));
            }
        }
        if output.events.is_empty() && output.log_lines.is_empty() && output.invalid.is_empty() {
            return;
        }
        let mut state = self.lock();
        state.invalid += output.invalid.len();
        if state.first_invalid.is_none() {
            state.first_invalid = output.invalid.into_iter().next();
        }
        if state.disabled {
            return;
        }
        let has_events = !output.events.is_empty();
        let has_lines = !output.log_lines.is_empty();
        if has_events && !state.opened {
            state.open();
        }
        for event in output.events {
            state.observe_script_event(&event);
            state.enqueue(event);
        }
        for line in output.log_lines {
            state.push_log_line(line);
        }
        drop(state);
        // 普通输出行进了默认面板的日志也要唤醒发送线程：它在面板已打开、队列为空时一直睡，
        // 只等脚本事件就会让日志行卡到命令结束才出现。
        if has_events || has_lines {
            self.wake.notify_one();
        }
    }

    /// 结束时的无效事件汇总（没有就是 None）。
    fn invalid_summary(&self) -> Option<String> {
        let state = self.lock();
        let first = state.first_invalid.as_deref()?;
        Some(format!(
            "gsdv watch: {count} panel event line(s) were invalid and did not reach the panel; first: {first}",
            count = state.invalid
        ))
    }

    fn finish(&self, code: i32, elapsed: Duration) {
        let mut state = self.lock();
        state.finished = Some((code, elapsed));
        drop(state);
        self.wake.notify_one();
    }
}

#[cfg(unix)]
impl OutboxState {
    /// 发出打开事件：默认面板布局或只带标题的布局。
    fn open(&mut self) {
        self.opened = true;
        let layout = self.layout.map(PanelLayout::as_str);
        if self.default_panel {
            let tail = self.tail.drain(..).collect::<Vec<_>>();
            self.enqueue(json!({
                "op": "layout", "title": self.title, "layout": layout.unwrap_or("auto"),
                "blocks": [
                    {"id": DEFAULT_STATUS_ID, "type": "stat", "label": self.title, "value": "running"},
                    {"id": DEFAULT_LOG_ID, "type": "log", "lines": self.log_capacity, "text": tail},
                ]
            }));
        } else {
            let mut event = json!({"op": "layout", "title": self.title});
            if let Some(layout) = layout {
                event["layout"] = Value::String(layout.to_string());
            }
            self.enqueue(event);
        }
    }

    /// 脚本发出 `layout` 后，默认块只有在新布局里还存在时才继续更新。
    fn observe_script_event(&mut self, event: &Value) {
        let is_layout = matches!(
            event.get("op").and_then(Value::as_str),
            Some("layout" | "open")
        ) && event.get("panel").is_none();
        if !is_layout {
            return;
        }
        if let Some(blocks) = event.get("blocks").and_then(Value::as_array) {
            self.route_log = blocks_contain_id(blocks, DEFAULT_LOG_ID);
            self.route_status = blocks_contain_id(blocks, DEFAULT_STATUS_ID);
        }
    }

    fn push_log_line(&mut self, line: String) {
        if !self.opened {
            if self.default_panel {
                self.tail.push_back(line);
                while self.tail.len() > self.log_capacity {
                    self.tail.pop_front();
                }
            }
            return;
        }
        if !self.route_log {
            return;
        }
        // 合并到队尾同 id 的 append。
        if let Some(last) = self.pending.back_mut()
            && last.get("op").and_then(Value::as_str) == Some("append")
            && last.get("id").and_then(Value::as_str) == Some(DEFAULT_LOG_ID)
            && let Some(Value::Array(lines)) = last.get_mut("lines")
        {
            lines.push(Value::String(line));
            self.pending_lines += 1;
            self.trim();
            return;
        }
        self.enqueue(json!({"op": "append", "id": DEFAULT_LOG_ID, "lines": [line]}));
    }

    /// 入队并合并：同目标的 `set` 合并进尚未发送的那条（字段浅合并，steps 的 `patch` 按条目合并）。
    fn enqueue(&mut self, event: Value) {
        let op = event.get("op").and_then(Value::as_str).unwrap_or("");
        let panel = event
            .get("panel")
            .and_then(Value::as_str)
            .map(str::to_string);
        let id = event.get("id").and_then(Value::as_str).map(str::to_string);
        match (op, id) {
            ("set", Some(id)) if event.get("replace").and_then(Value::as_bool) != Some(true) => {
                let key = (panel, id);
                if let Some(seq) = self.set_index.get(&key).copied()
                    && seq >= self.pending_base
                    && let Some(Value::Object(existing)) =
                        self.pending.get_mut((seq - self.pending_base) as usize)
                    && let Value::Object(fields) = event
                {
                    merge_set_fields(existing, fields);
                    return;
                }
                self.set_index
                    .insert(key, self.pending_base + self.pending.len() as u64);
            }
            ("append", Some(id)) => {
                // 追加会改变语义顺序：之后的 set 不再合并到更早的位置。
                self.set_index.remove(&(panel, id));
                self.pending_lines += event
                    .get("lines")
                    .or_else(|| event.get("rows"))
                    .and_then(Value::as_array)
                    .map_or(1, Vec::len);
            }
            ("set" | "remove" | "insert", Some(id)) => {
                self.set_index.remove(&(panel, id));
            }
            _ => self.set_index.clear(),
        }
        self.pending.push_back(event);
        self.trim();
    }

    /// 背压：积压超限时丢弃最旧的 append（结构性事件保留）。
    fn trim(&mut self) {
        while self.pending.len() > MAX_PENDING_EVENTS || self.pending_lines > MAX_PENDING_LINES {
            let Some(index) = self
                .pending
                .iter()
                .position(|event| event.get("op").and_then(Value::as_str) == Some("append"))
            else {
                break;
            };
            let removed = self.pending.remove(index).expect("index in range");
            let count = removed
                .get("lines")
                .or_else(|| removed.get("rows"))
                .and_then(Value::as_array)
                .map_or(1, Vec::len);
            self.pending_lines = self.pending_lines.saturating_sub(count);
            self.dropped += count as u64;
            // 下标整体移动：合并索引失效。
            self.set_index.clear();
        }
    }

    fn take_pending(&mut self) -> Vec<Value> {
        self.pending_base += self.pending.len() as u64;
        self.pending_lines = 0;
        self.set_index.clear();
        self.pending.drain(..).collect()
    }

    /// 结束事件：状态块与面板状态。
    fn push_final(&mut self, code: i32, elapsed: Duration) {
        let ok = code == 0;
        // 用时由面板标题栏显示。
        let _ = elapsed;
        let text = format!("exit {code}");
        if self.route_status {
            self.enqueue(json!({
                "op": "set", "id": DEFAULT_STATUS_ID, "value": format!("exit {code}"),
                "tone": if ok { "good" } else { "bad" }
            }));
        }
        self.enqueue(json!({
            "op": "status", "state": if ok { "ok" } else { "failed" }, "text": text
        }));
    }
}

#[cfg(unix)]
fn blocks_contain_id(blocks: &[Value], id: &str) -> bool {
    blocks.iter().any(|block| {
        block.get("id").and_then(Value::as_str) == Some(id)
            || block
                .get("children")
                .and_then(Value::as_array)
                .is_some_and(|children| blocks_contain_id(children, id))
    })
}

/// 发送线程：按节奏取出积压、懒连接、发送；失败即降级。
#[cfg(unix)]
fn run_sender(outbox: Arc<Outbox>, endpoint: Option<String>, hello: PanelHello) {
    let mut connection: Option<PanelConnection> = None;
    let mut failed = endpoint.is_none();
    loop {
        let (batch, finished) = {
            let mut state = outbox.lock();
            loop {
                let now = Instant::now();
                if !state.opened
                    && let Some(open_at) = state.open_at
                    && now >= open_at
                {
                    state.open();
                }
                if let Some((code, elapsed)) = state.finished.take() {
                    // 默认面板没有延迟时，再快的命令也要打开。
                    if !state.opened
                        && state.default_panel
                        && state.open_at.is_some_and(|open_at| open_at <= now)
                    {
                        state.open();
                    }
                    if state.opened {
                        state.push_final(code, elapsed);
                    }
                    break (state.take_pending(), true);
                }
                if !state.pending.is_empty() {
                    break (state.take_pending(), false);
                }
                let wait = match (state.opened, state.open_at) {
                    (false, Some(open_at)) => open_at.saturating_duration_since(now),
                    _ => Duration::from_secs(3600),
                };
                state = outbox
                    .wake
                    .wait_timeout(state, wait)
                    .map(|(guard, _)| guard)
                    .unwrap_or_else(|poison| poison.into_inner().0);
            }
        };
        if !batch.is_empty() && !failed {
            if connection.is_none() {
                match PanelConnection::connect(
                    endpoint.as_deref().unwrap_or_default(),
                    &hello,
                    WRITE_TIMEOUT,
                ) {
                    Ok(opened) => connection = Some(opened),
                    Err(_) => failed = true,
                }
            }
            if let Some(active) = connection.as_mut()
                && active.send_events(&batch).is_err()
            {
                connection = None;
                failed = true;
            }
            if failed {
                outbox.lock().disabled = true;
            }
        }
        if finished {
            if let Some(connection) = connection.take() {
                let _ = connection.finish();
            }
            return;
        }
        // 合并一段时间内的事件再发。
        std::thread::sleep(SEND_INTERVAL);
    }
}

/// `gsdv watch` 入口：返回进程退出码。
pub fn run_watch<I>(args: I) -> i32
where
    I: IntoIterator<Item = OsString>,
{
    let options = match parse_watch_args(args) {
        Ok(options) => options,
        // `--help`：用法写到 stdout，正常退出。
        Err(message) if message == USAGE => {
            println!("{USAGE}");
            return 0;
        }
        Err(message) => {
            eprintln!("gsdv watch: {message}");
            return 2;
        }
    };
    #[cfg(unix)]
    {
        run_watch_unix(options)
    }
    #[cfg(not(unix))]
    {
        // 非 unix：直接运行命令，不支持面板。
        match std::process::Command::new(&options.command[0])
            .args(&options.command[1..])
            .status()
        {
            Ok(status) => status.code().unwrap_or(1),
            Err(error) => {
                eprintln!("gsdv watch: failed to run command: {error}");
                127
            }
        }
    }
}

#[cfg(unix)]
fn run_watch_unix(options: WatchOptions) -> i32 {
    use std::os::fd::AsRawFd;
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::process::{Command, Stdio};

    let started = Instant::now();
    let title = options.title.clone().unwrap_or_else(|| {
        options
            .command
            .iter()
            .map(|arg| arg.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ")
    });
    let panel_id = options
        .id
        .clone()
        .unwrap_or_else(|| format!("watch-{}", std::process::id()));
    let outbox = Arc::new(Outbox::new(&options, title, started));
    let hello = PanelHello {
        scope: client::env_scope(),
        panel: panel_id,
        producer: "watch".into(),
        oneshot: false,
        cwd: client::current_dir_string(),
        ack: false,
    };
    let endpoint_set = client::env_endpoint().is_some();
    let sender = {
        let outbox = outbox.clone();
        let endpoint = client::env_endpoint();
        std::thread::spawn(move || run_sender(outbox, endpoint, hello))
    };

    let (side_reader, side_writer) = match std::io::pipe() {
        Ok(pipe) => (Some(pipe.0), Some(pipe.1)),
        Err(_) => (None, None),
    };
    let mut command = Command::new(&options.command[0]);
    command
        .args(&options.command[1..])
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let side_fd = side_writer.as_ref().map(|writer| writer.as_raw_fd());
    if side_fd.is_some() {
        command.env("GSDV_PANEL_FD", "3");
        command.env("GSDV_PANEL_PIPE", "/dev/fd/3");
    }
    // 子进程总要恢复默认的 SIGINT / SIGQUIT（watch 自己忽略它们，忽略状态会跨 exec 继承），
    // 不论旁路管道是否创建成功。
    // SAFETY: pre_exec 里只调用 async-signal-safe 的 dup2 / fcntl / signal。
    unsafe {
        command.pre_exec(move || {
            let failed = match side_fd {
                Some(3) => libc::fcntl(3, libc::F_SETFD, 0) == -1,
                Some(fd) => libc::dup2(fd, 3) == -1,
                None => false,
            };
            if failed {
                return Err(std::io::Error::last_os_error());
            }
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGQUIT, libc::SIG_DFL);
            Ok(())
        });
    }
    // Ctrl-C 由前台进程组里的子进程处理；watch 自己忽略，才能照搬它的退出码。
    // SAFETY: 设置信号处置为忽略，不涉及 handler。
    let previous = unsafe {
        (
            libc::signal(libc::SIGINT, libc::SIG_IGN),
            libc::signal(libc::SIGQUIT, libc::SIG_IGN),
        )
    };
    let restore_signals = || unsafe {
        libc::signal(libc::SIGINT, previous.0);
        libc::signal(libc::SIGQUIT, previous.1);
    };
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            restore_signals();
            eprintln!(
                "gsdv watch: failed to run `{}`: {error}",
                options.command[0].to_string_lossy()
            );
            outbox.finish(127, started.elapsed());
            let _ = sender.join();
            return if error.kind() == std::io::ErrorKind::NotFound {
                127
            } else {
                126
            };
        }
    };
    drop(side_writer);

    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    // 直接写 fd 1 / 2：std 的 Stdout 是行缓冲，会延迟没有换行的提示符。
    let out_thread = spawn_forwarder(stdout, 1, outbox.clone());
    let err_thread = spawn_forwarder(stderr, 2, outbox.clone());
    let side_thread = side_reader.map(|reader| {
        let outbox = outbox.clone();
        std::thread::spawn(move || read_side_channel(reader, &outbox))
    });

    let status = child.wait();
    let _ = out_thread.join();
    let _ = err_thread.join();
    if let Some(side) = side_thread {
        // 后台孙进程可能还握着 fd 3：最多等一小会儿。
        let deadline = Instant::now() + Duration::from_millis(200);
        while !side.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    restore_signals();
    let code = match status {
        Ok(status) => status
            .code()
            .or_else(|| status.signal().map(|signal| 128 + signal))
            .unwrap_or(1),
        Err(_) => 1,
    };
    outbox.finish(code, started.elapsed());
    // 只在 gsdv 里汇总：不在 gsdv 时 watch 完全透明。
    if endpoint_set && let Some(summary) = outbox.invalid_summary() {
        eprintln!("{summary}");
    }
    let deadline = Instant::now() + FINISH_TIMEOUT;
    while !sender.is_finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    code
}

#[cfg(unix)]
fn spawn_forwarder(
    mut source: impl Read + std::os::fd::AsRawFd + Send + 'static,
    fd: i32,
    outbox: Arc<Outbox>,
) -> std::thread::JoinHandle<()> {
    use std::os::fd::FromRawFd;
    std::thread::spawn(move || {
        // SAFETY: fd 1 / 2 在进程生命周期内有效；ManuallyDrop 防止关闭。
        let mut sink = std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(fd) });
        let mut filter = MarkerFilter::default();
        let mut buffer = vec![0_u8; 64 * 1024];
        let source_fd = source.as_raw_fd();
        loop {
            // 行首前缀暂存中：等后续字节最多 PREFIX_IDLE_FLUSH，空闲就原样放行（不卡住提示符）。
            if filter.has_pending_prefix() && !wait_readable(source_fd, PREFIX_IDLE_FLUSH) {
                let mut output = FilterOutput::default();
                filter.flush_pending_prefix(&mut output);
                if sink.write_all(&output.passthrough).is_err() {
                    return;
                }
                continue;
            }
            let read = match source.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            let mut output = FilterOutput::default();
            filter.feed(&buffer[..read], &mut output);
            if !output.passthrough.is_empty() && sink.write_all(&output.passthrough).is_err() {
                // 下游关闭（例如 `| head`）：关掉读端，让子进程收到 SIGPIPE。
                outbox.push(output);
                return;
            }
            outbox.push(output);
        }
        let mut output = FilterOutput::default();
        filter.finish(&mut output);
        if !output.passthrough.is_empty() {
            let _ = sink.write_all(&output.passthrough);
        }
        outbox.push(output);
    })
}

/// 等 `fd` 可读（或挂断）最多 `timeout`；超时返回 false。
#[cfg(unix)]
fn wait_readable(fd: i32, timeout: Duration) -> bool {
    let mut poll = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let millis = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
    // SAFETY: 单个有效的 pollfd。
    let ready = unsafe { libc::poll(&mut poll, 1, millis) };
    ready != 0
}

/// 旁路管道：每行一个 JSON 事件（对象或数组），空行忽略。
#[cfg(unix)]
fn read_side_channel(reader: impl Read, outbox: &Outbox) {
    use std::io::BufRead;
    let mut reader = std::io::BufReader::new(reader);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let text = text.strip_prefix(MARKER_PREFIX.trim_end()).unwrap_or(text);
        let mut output = FilterOutput::default();
        match serde_json::from_str::<Value>(text.trim()) {
            Ok(Value::Array(items)) => output.events.extend(items),
            Ok(value @ Value::Object(_)) => output.events.push(value),
            Ok(_) => output.invalid.push(invalid_line(
                "side channel: expected a JSON object or array of objects",
                text,
            )),
            Err(error) => output.invalid.push(invalid_line(
                &format!("side channel: invalid panel event JSON: {error}"),
                text,
            )),
        }
        outbox.push(output);
    }
}

#[cfg(test)]
#[path = "watch_test.rs"]
mod tests;

/// 合并两个 `set` 的字段：后来的字段覆盖先前的；steps 的 `patch` 按条目（下标或 id）合并，
/// 否则连续的"上一步 done、这一步 doing"会只剩后一个。
#[cfg(unix)]
fn merge_set_fields(
    existing: &mut serde_json::Map<String, Value>,
    fields: serde_json::Map<String, Value>,
) {
    for (key, value) in fields {
        match (key.as_str(), existing.get_mut(&key), value) {
            ("patch", Some(Value::Object(old)), Value::Object(new)) => {
                for (item, change) in new {
                    match (old.get_mut(&item), change) {
                        (Some(Value::Object(old_item)), Value::Object(new_item)) => {
                            old_item.extend(new_item);
                        }
                        (_, change) => {
                            old.insert(item, change);
                        }
                    }
                }
            }
            (_, _, value) => {
                existing.insert(key, value);
            }
        }
    }
}
