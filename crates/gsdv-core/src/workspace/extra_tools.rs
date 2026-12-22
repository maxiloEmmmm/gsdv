//! External tool discovery, metadata, subprocess execution and runtime cards.
use crate::data::NetworkSettings;
use std::io;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::{io::AsyncReadExt, sync::oneshot};
pub const EXTRA_TOOL_CARD_WIDTH: f32 = 220.0;

pub const EXTRA_TOOL_CARD_BASE_HEIGHT: f32 = 126.0;

pub const EXTRA_TOOL_INPUT_ROW_HEIGHT: f32 = 24.0;

pub const EXTRA_TOOL_MAX_VISIBLE_INPUT_ROWS: usize = 4;

/// 外置工具脚本所在区块。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExtraToolScope {
    /// 用户目录全局脚本。
    Global,
    /// 当前 workspace 根目录脚本。
    Workspace,
}

/// 外置工具 card 的稳定标识。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ExtraToolKey {
    /// 脚本来自全局目录还是 workspace 根目录。
    pub scope: ExtraToolScope,
    /// 脚本绝对路径，用于区分同名脚本。
    pub path: PathBuf,
}

/// 脚本 metadata 子命令输出的协议结构。
#[derive(Debug, Clone, PartialEq)]
pub struct ExtraToolMetadata {
    /// 工具展示类型，默认按 card 处理。
    pub tool_type: ExtraToolType,
    /// Card 上要展示的 action 按钮，同时也是 `_gsdv_action` 值。
    pub actions: Vec<String>,
    /// action 执行时是否需要把输入框内容传入 `__gsdv_input`。
    pub input_need: bool,
    /// 首次加载 card 时填入 input 的默认值。
    pub input_value: String,
    /// input 多行文本框的期望行数，默认一行。
    pub input_rows: usize,
    /// value 自动刷新间隔，单位秒；小于等于 0 表示不自动刷新。
    pub refresh: f64,
}

/// 外置工具在抽屉中的展示类型。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ExtraToolType {
    /// 原有卡片式工具。
    #[default]
    Card,
    /// 布尔开关工具。
    Switch,
}

/// 扫描完成后可直接合并到 UI 状态的脚本信息。
#[derive(Debug)]
pub struct ExtraToolsScanResult {
    /// 全局脚本 card 列表。
    pub global: Vec<ExtraToolCard>,
    /// 当前 workspace 根目录脚本 card 列表。
    pub workspace: Vec<ExtraToolCard>,
}

/// 单个脚本 card 的 UI 状态。
#[derive(Debug)]
pub struct ExtraToolCard {
    /// Card 的稳定标识。
    pub key: ExtraToolKey,
    /// UI 上显示的脚本文件名。
    pub label: String,
    /// 脚本绝对路径。
    pub path: PathBuf,
    /// 脚本执行时使用的工作目录。
    pub workdir: PathBuf,
    /// 最近一次成功解析到的 metadata。
    pub metadata: Option<ExtraToolMetadata>,
    /// Card 当前展示的 value stdout。
    pub value: String,
    /// 用户在 card 输入框中编辑的文本。
    pub input: String,
    /// 最近一次 metadata/value/action 错误。
    pub error: Option<String>,
    /// value 刷新后台任务是否正在运行。
    pub value_in_flight: bool,
    /// action 后台任务是否正在运行。
    pub processing: bool,
    /// 当前正在执行的 action 名称。
    pub running_action: Option<String>,
    /// 当前 action 的中断控制柄。
    pub action_control: Option<ExtraToolActionControl>,
    /// 下一次 value 自动刷新时间。
    pub next_value_refresh_at: Option<Instant>,
}

/// 单个 action 的中断控制柄。
pub struct ExtraToolActionControl {
    /// 发给后台 action loop 的中断信号。
    pub cancel_tx: oneshot::Sender<()>,
}

impl std::fmt::Debug for ExtraToolActionControl {
    /// 避免 Debug 输出暴露 oneshot 内部实现。
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ExtraToolActionControl")
    }
}

/// action 执行完成后回到 UI 线程的结果。
#[derive(Debug)]
pub struct ExtraToolActionResult {
    /// action stdout 文本。
    pub stdout: String,
    /// action stderr 文本。
    pub stderr: String,
    /// 进程退出码；被信号终止时为空。
    pub status_code: Option<i32>,
    /// 进程状态的人类可读描述。
    pub status_text: String,
    /// action 是否被用户请求中断。
    pub interrupted: bool,
    /// 启动、等待或读管道错误。
    pub error: Option<String>,
}

/// 外置工具 modal 和后台任务的总体状态。
pub struct ExtraToolsState {
    /// 全局脚本 cards。
    pub global: Vec<ExtraToolCard>,
    /// 当前 workspace 根目录脚本 cards。
    pub workspace: Vec<ExtraToolCard>,
    /// 目录扫描后台任务是否正在运行。
    pub scan_in_flight: bool,
    /// 下一次全量扫描时间。
    pub next_scan_at: Instant,
    /// 最近一次扫描对应的 workspace root。
    pub scanned_workspace_path: Option<PathBuf>,
}

/// 脚本后台任务需要的不可变引用数据。
#[derive(Clone)]
pub struct ExtraToolScriptRef {
    /// Card 的稳定标识。
    pub key: ExtraToolKey,
    /// 脚本绝对路径。
    pub path: PathBuf,
    /// 执行脚本时使用的工作目录。
    pub workdir: PathBuf,
}

/// 外置工具 card 网格的统一尺寸。
#[derive(Clone, Copy)]
pub struct ExtraToolLayout {
    /// 每个 card 的宽度。
    pub card_width: f32,
    /// 每个 card 的统一高度。
    pub card_height: f32,
    /// 多行 input 的可见高度。
    pub input_height: f32,
}

/// 生成扫描阶段 metadata/value 失败的通知行。
pub fn extra_tool_scan_error_lines(result: &ExtraToolsScanResult) -> Vec<String> {
    result
        .global
        .iter()
        .chain(result.workspace.iter())
        .filter_map(|card| {
            card.error.as_ref().map(|error| {
                format!(
                    "[extra-tools] load failed for {}: {error}",
                    card.path.display()
                )
            })
        })
        .collect()
}

/// 扫描全局和当前 workspace 外置工具。
pub async fn scan_extra_tools(
    workspace_path: Option<PathBuf>,
    network_settings: NetworkSettings,
) -> Result<ExtraToolsScanResult, String> {
    let now = Instant::now();
    let global = match extra_tools_global_dir() {
        Some(global_dir) => {
            scan_extra_tool_dir(
                ExtraToolScope::Global,
                &global_dir,
                workspace_path.as_deref(),
                &network_settings,
                now,
            )
            .await?
        }
        // 测试进程不读用户真实的 ~/.gsdv/extra。
        None => Vec::new(),
    };
    let workspace = if let Some(workspace_path) = workspace_path.as_deref() {
        scan_extra_tool_dir(
            ExtraToolScope::Workspace,
            workspace_path,
            Some(workspace_path),
            &network_settings,
            now,
        )
        .await?
    } else {
        Vec::new()
    };
    Ok(ExtraToolsScanResult { global, workspace })
}

/// 扫描一个目录下直属的 `.sh` 脚本。
async fn scan_extra_tool_dir(
    scope: ExtraToolScope,
    dir: &Path,
    workspace_path: Option<&Path>,
    network_settings: &NetworkSettings,
    now: Instant,
) -> Result<Vec<ExtraToolCard>, String> {
    let mut scripts = list_extra_tool_scripts(scope, dir)?;
    scripts.sort_by(|left, right| left.label.cmp(&right.label));
    let mut cards = Vec::new();
    for script in scripts {
        let loaded = load_extra_tool_card(script, workspace_path, network_settings, now).await;
        cards.push(loaded);
    }
    Ok(cards)
}

/// 从目录中列出直属 shell 脚本。
fn list_extra_tool_scripts(
    scope: ExtraToolScope,
    dir: &Path,
) -> Result<Vec<ExtraToolScriptEntry>, String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut scripts = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        if !file_type.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("sh") {
            continue;
        }
        let Some(label) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        scripts.push(ExtraToolScriptEntry {
            key: ExtraToolKey {
                scope,
                path: path.clone(),
            },
            label: label.to_string(),
            path,
            workdir: dir.to_path_buf(),
        });
    }
    Ok(scripts)
}

/// 加载一个脚本的 metadata 和初始 value。
async fn load_extra_tool_card(
    script: ExtraToolScriptEntry,
    workspace_path: Option<&Path>,
    network_settings: &NetworkSettings,
    now: Instant,
) -> ExtraToolCard {
    match run_extra_tool_metadata(&script, workspace_path, network_settings).await {
        Ok(metadata) => {
            match run_extra_tool_value(&script.as_ref(), workspace_path, network_settings).await {
                Ok(value) => ExtraToolCard::loaded(
                    script.key,
                    script.label,
                    script.path,
                    script.workdir,
                    Some(metadata),
                    value,
                    None,
                    now,
                ),
                Err(error) => ExtraToolCard::loaded(
                    script.key,
                    script.label,
                    script.path,
                    script.workdir,
                    Some(metadata),
                    String::new(),
                    Some(error),
                    now,
                ),
            }
        }
        Err(error) => ExtraToolCard::loaded(
            script.key,
            script.label,
            script.path,
            script.workdir,
            None,
            String::new(),
            Some(error),
            now,
        ),
    }
}

/// 扫描阶段发现的脚本条目。
pub struct ExtraToolScriptEntry {
    /// Card 的稳定标识。
    pub key: ExtraToolKey,
    /// UI 上显示的脚本文件名。
    pub label: String,
    /// 脚本绝对路径。
    pub path: PathBuf,
    /// 脚本执行时使用的工作目录。
    pub workdir: PathBuf,
}

/// 执行 metadata 子命令并解析 JSON。
async fn run_extra_tool_metadata(
    script: &ExtraToolScriptEntry,
    workspace_path: Option<&Path>,
    network_settings: &NetworkSettings,
) -> Result<ExtraToolMetadata, String> {
    let output = run_extra_tool_output(
        &script.path,
        &script.workdir,
        "metadata",
        workspace_path,
        network_settings,
        None,
    )
    .await?;
    parse_extra_tool_metadata(&output.stdout)
}

/// 解析外置工具 metadata 文本协议。
pub fn parse_extra_tool_metadata(text: &str) -> Result<ExtraToolMetadata, String> {
    let mut actions = BTreeMap::new();
    let mut tool_type = ExtraToolType::Card;
    let mut input_need = false;
    let mut input_value = String::new();
    let mut input_rows = 1;
    let mut refresh = 0.0;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            return Err(format!("metadata line missing ':' near `{line}`"));
        };
        let key = key.trim();
        let value = value.trim_start();
        if let Some(index) = extra_tool_action_key_index(key) {
            actions.insert(index, value.to_string());
        } else {
            match key {
                "type" => {
                    tool_type = ExtraToolType::parse(value)?;
                }
                "input_need" => {
                    input_need = parse_metadata_bool(value)?;
                }
                "input_value" => {
                    input_value = value.to_string();
                }
                "input_rows" => {
                    input_rows = parse_metadata_usize(value)?.max(1);
                }
                "refresh" => {
                    refresh = value
                        .trim()
                        .parse::<f64>()
                        .map_err(|error| format!("metadata refresh parse failed: {error}"))?;
                }
                _ => {}
            }
        }
    }
    Ok(ExtraToolMetadata {
        tool_type,
        actions: actions.into_values().collect(),
        input_need,
        input_value,
        input_rows,
        refresh,
    })
}

/// 解析 `action.N.key` 中的序号。
fn extra_tool_action_key_index(key: &str) -> Option<usize> {
    let rest = key.strip_prefix("action.")?;
    let index = rest.strip_suffix(".key")?;
    index.parse::<usize>().ok()
}

/// 解析 metadata 中的布尔值。
fn parse_metadata_bool(value: &str) -> Result<bool, String> {
    match value.trim() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(format!("metadata bool parse failed: `{other}`")),
    }
}

/// 解析 metadata 中的正整数值。
fn parse_metadata_usize(value: &str) -> Result<usize, String> {
    value
        .trim()
        .parse::<usize>()
        .map_err(|error| format!("metadata usize parse failed: {error}"))
}

/// 执行 value 子命令并返回 stdout。
pub async fn run_extra_tool_value(
    script: &ExtraToolScriptRef,
    workspace_path: Option<&Path>,
    network_settings: &NetworkSettings,
) -> Result<String, String> {
    let output = run_extra_tool_output(
        &script.path,
        &script.workdir,
        "value",
        workspace_path,
        network_settings,
        None,
    )
    .await?;
    if output.status_code == Some(0) {
        Ok(output.stdout)
    } else {
        Err(format!(
            "value exited with {}; stderr: {}",
            output.status_text,
            output.stderr.trim()
        ))
    }
}

/// 执行 action 子命令并支持用户中断。
pub async fn run_extra_tool_action(
    script: &ExtraToolScriptRef,
    action: &str,
    input: Option<&str>,
    workspace_path: Option<&Path>,
    network_settings: &NetworkSettings,
    mut cancel_rx: oneshot::Receiver<()>,
) -> ExtraToolActionResult {
    let mut command = extra_tool_command(
        &script.path,
        &script.workdir,
        "action",
        workspace_path,
        network_settings,
    );
    command.env("_gsdv_action", action);
    if let Some(input) = input {
        command.env("__gsdv_input", input);
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return ExtraToolActionResult {
                stdout: String::new(),
                stderr: String::new(),
                status_code: None,
                status_text: "spawn failed".to_string(),
                interrupted: false,
                error: Some(error.to_string()),
            };
        }
    };
    let stdout_task = child.stdout.take().map(read_process_pipe);
    let stderr_task = child.stderr.take().map(read_process_pipe);
    let mut interrupted = false;
    let wait_result = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {}
            Err(error) => break Err(error),
        }
        if !interrupted && cancel_rx.try_recv().is_ok() {
            interrupted = true;
            let _ = child.start_kill();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let stdout = read_joined_pipe(stdout_task).await;
    let stderr = read_joined_pipe(stderr_task).await;
    match wait_result {
        Ok(status) => ExtraToolActionResult {
            stdout: stdout.unwrap_or_default(),
            stderr: stderr.unwrap_or_default(),
            status_code: status.code(),
            status_text: status.to_string(),
            interrupted,
            error: None,
        },
        Err(error) => ExtraToolActionResult {
            stdout: stdout.unwrap_or_default(),
            stderr: stderr.unwrap_or_default(),
            status_code: None,
            status_text: "wait failed".to_string(),
            interrupted,
            error: Some(error.to_string()),
        },
    }
}

/// 执行 metadata/value 这类无需中断的子命令。
async fn run_extra_tool_output(
    path: &Path,
    workdir: &Path,
    command_name: &str,
    workspace_path: Option<&Path>,
    network_settings: &NetworkSettings,
    extra_env: Option<(&str, &str)>,
) -> Result<ExtraToolProcessOutput, String> {
    let mut command = extra_tool_command(
        path,
        workdir,
        command_name,
        workspace_path,
        network_settings,
    );
    if let Some((key, value)) = extra_env {
        command.env(key, value);
    }
    let output = command.output().await.map_err(|error| error.to_string())?;
    let result = ExtraToolProcessOutput {
        stdout: String::from_utf8_lossy(&output.stdout).to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        status_code: output.status.code(),
        status_text: output.status.to_string(),
    };
    if result.status_code == Some(0) {
        Ok(result)
    } else {
        Err(format!(
            "{command_name} exited with {}; stderr: {}",
            result.status_text,
            result.stderr.trim()
        ))
    }
}

/// 构造外置工具脚本命令。
fn extra_tool_command(
    path: &Path,
    workdir: &Path,
    command_name: &str,
    workspace_path: Option<&Path>,
    network_settings: &NetworkSettings,
) -> tokio::process::Command {
    let mut command = tokio::process::Command::new("sh");
    crate::own_session::own_session(&mut command)
        .arg(path)
        .arg(command_name)
        .current_dir(workdir)
        .envs(network_settings.env_vars())
        .env("GSDV_EXTRA_TOOL", path)
        .stdin(Stdio::null());
    if let Some(workspace_path) = workspace_path {
        command.env("GSDV_WORKSPACE_DIR", workspace_path);
    }
    command
}

/// 进程 stdout/stderr 的完整输出。
struct ExtraToolProcessOutput {
    /// stdout 文本。
    stdout: String,
    /// stderr 文本。
    stderr: String,
    /// 进程退出码；被信号终止时为空。
    status_code: Option<i32>,
    /// 进程状态的人类可读描述。
    status_text: String,
}

/// 异步读取一个进程管道。
fn read_process_pipe<R>(mut pipe: R) -> tokio::task::JoinHandle<Result<String, String>>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes)
            .await
            .map_err(|error| error.to_string())?;
        Ok(String::from_utf8_lossy(&bytes).to_string())
    })
}

/// 等待读管道任务结束并返回文本。
async fn read_joined_pipe(
    task: Option<tokio::task::JoinHandle<Result<String, String>>>,
) -> Option<String> {
    let task = task?;
    task.await.ok().and_then(Result::ok)
}

/// 返回全局外置工具目录。示例：正式入口 -> `~/.gsdv/extra`；测试进程 -> `None`。
fn extra_tools_global_dir() -> Option<PathBuf> {
    crate::data::home_gsdv_dir().map(|dir| dir.join("extra"))
}

/// 根据 metadata 计算下一次 value 刷新时间。
pub fn extra_tool_next_refresh(metadata: &ExtraToolMetadata, now: Instant) -> Option<Instant> {
    if metadata.refresh <= 0.0 {
        return None;
    }
    Some(now + Duration::from_secs_f64(metadata.refresh))
}
impl ExtraToolScope {
    /// 返回 UI 分区标题。
    pub fn title(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Workspace => "workspace",
        }
    }
}
impl ExtraToolType {
    /// 从 metadata 文本值解析工具类型。
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim() {
            "" | "card" => Ok(Self::Card),
            "switch" => Ok(Self::Switch),
            other => Err(format!("metadata type parse failed: `{other}`")),
        }
    }
}
impl ExtraToolCard {
    /// 创建一个已加载 metadata 和 value 的 card。
    pub fn loaded(
        key: ExtraToolKey,
        label: String,
        path: PathBuf,
        workdir: PathBuf,
        metadata: Option<ExtraToolMetadata>,
        value: String,
        error: Option<String>,
        now: Instant,
    ) -> Self {
        let next_value_refresh_at = metadata
            .as_ref()
            .and_then(|metadata| extra_tool_next_refresh(metadata, now));
        let input = metadata
            .as_ref()
            .map(|metadata| metadata.input_value.clone())
            .unwrap_or_default();
        Self {
            key,
            label,
            path,
            workdir,
            metadata,
            value,
            input,
            error,
            value_in_flight: false,
            processing: false,
            running_action: None,
            action_control: None,
            next_value_refresh_at,
        }
    }
}
impl ExtraToolActionControl {
    /// 请求中断当前 action，适用于用户点击 card 上的中断按钮。
    pub fn interrupt(self) {
        let _ = self.cancel_tx.send(());
    }
}
impl ExtraToolActionResult {
    /// 返回 action 是否按协议成功结束。
    pub fn succeeded(&self) -> bool {
        self.error.is_none() && !self.interrupted && self.status_code == Some(0)
    }
}
impl ExtraToolsState {
    /// 创建新 app 会话中的外置工具状态。
    pub fn new(now: Instant) -> Self {
        Self {
            global: Vec::new(),
            workspace: Vec::new(),
            scan_in_flight: false,
            next_scan_at: now,
            scanned_workspace_path: None,
        }
    }
}

impl ExtraToolScriptEntry {
    /// 转成后台任务使用的不可变脚本引用。
    fn as_ref(&self) -> ExtraToolScriptRef {
        ExtraToolScriptRef {
            key: self.key.clone(),
            path: self.path.clone(),
            workdir: self.workdir.clone(),
        }
    }
}
impl ExtraToolScriptRef {
    /// 从 UI card 拷贝后台任务所需字段。
    pub fn from_card(card: &ExtraToolCard) -> Self {
        Self {
            key: card.key.clone(),
            path: card.path.clone(),
            workdir: card.workdir.clone(),
        }
    }
}
