use anyhow::{Context, Result, bail};
use std::io::Write;
use std::path::{Path, PathBuf};

/// 外部 hook 帧最大 payload，避免异常客户端撑爆内存。
pub const MAX_HOOK_PAYLOAD_LEN: usize = 64 * 1024;
/// Helix 当前文件位置 hook key。
pub const HELIX_CURRENT_KEY: &str = "helix.current";
/// Agent 会话开始的 hook key。
pub const AGENT_SESSION_KEY: &str = "agent.session";
/// Agent 写了文件，请 gsdv 检查一次可见文件的 hook key。
pub const AGENT_FILES_KEY: &str = "agent.files";
/// 请求前端展示本地图片的 hook key。
pub const IMAGE_SHOW_KEY: &str = "image.show";

/// 外部 hook 事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalHookEvent {
    /// hook key，用于区分不同来源和语义。
    pub key: String,
    /// key 后面的原始数据。
    pub data: String,
    /// 发来这一帧的进程和它的各级父进程，近的在前；读不到（对端已退出）时为空。
    /// 例：m1 里全局 hook 发的帧 -> [hook, codex, node]。
    pub peer: Vec<crate::process_ancestry::ProcId>,
}

/// 返回 app 级 hook socket/pipe 地址。
pub fn app_hook_endpoint() -> String {
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\gsdv-hook-{}", std::process::id())
    }
    #[cfg(not(windows))]
    {
        app_hook_socket_path().display().to_string()
    }
}

/// 返回 Helix 临时配置路径（私有运行时目录内）。
pub fn helix_hook_config_path() -> PathBuf {
    app_hook_socket_dir().join("helix-hook-config.toml")
}

/// 构建 Helix hook 配置内容。
pub fn helix_hook_config(endpoint: &str, gsdv_exe: &Path) -> String {
    let exe = crate::shell::shell_quote(&gsdv_exe.to_string_lossy());
    let endpoint = crate::shell::shell_quote(endpoint);
    let command = format!(
        "\":sh {exe} hook-client --endpoint {endpoint} --key {HELIX_CURRENT_KEY} --data %{{buffer_name}}:%{{cursor_line}}\""
    );
    let bindings = vec![format!("A-d = {command}"), format!("Cmd-d = {command}")];
    merge_helix_key_bindings(&read_user_helix_config().unwrap_or_default(), &bindings)
}

/// 合并 Helix keymap，避免重复 key 表头。
pub fn merge_helix_key_binding(config: &str, binding: &str) -> String {
    merge_helix_key_bindings(config, &[binding.to_string()])
}

/// 合并多条 Helix keymap，避免重复 key 表头。
pub fn merge_helix_key_bindings(config: &str, bindings: &[String]) -> String {
    let config = merge_helix_key_binding_table(config, "[keys.normal]", bindings);
    let config = merge_helix_key_binding_table(&config, "[keys.insert]", bindings);
    merge_helix_key_binding_table(&config, "[keys.select]", bindings)
}

/// 合并单个 Helix keymap 表。
fn merge_helix_key_binding_table(config: &str, table: &str, bindings: &[String]) -> String {
    let mut lines = config.lines().map(str::to_string).collect::<Vec<_>>();
    let mut table_start = None;
    let mut table_end = lines.len();

    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed == table {
            table_start = Some(index);
            continue;
        }
        if table_start.is_some()
            && index > table_start.unwrap()
            && trimmed.starts_with('[')
            && trimmed.ends_with(']')
        {
            table_end = index;
            break;
        }
    }

    if let Some(start) = table_start {
        let mut index = start + 1;
        while index < table_end {
            if toml_line_assigns_any_key(lines[index].trim(), &["A-d", "Cmd-d"]) {
                lines.remove(index);
                table_end -= 1;
                continue;
            }
            index += 1;
        }
        for binding in bindings.iter().rev() {
            lines.insert(start + 1, binding.to_string());
        }
    } else {
        if !lines.is_empty() && lines.last().is_some_and(|line| !line.is_empty()) {
            lines.push(String::new());
        }
        lines.push("# gsdv 临时 hook keymap，固定文件名会在每次启动 Helix 前重写。".to_string());
        lines.push(table.to_string());
        lines.extend(bindings.iter().cloned());
    }

    let mut merged = lines.join("\n");
    merged.push('\n');
    merged
}

/// 判断 TOML 行是否给任一 bare key 赋值。
fn toml_line_assigns_any_key(trimmed: &str, keys: &[&str]) -> bool {
    keys.iter().any(|key| toml_line_assigns_key(trimmed, key))
}

/// 读取用户 Helix 配置内容，用于生成临时合并配置。
fn read_user_helix_config() -> Option<String> {
    for path in user_helix_config_candidates() {
        if let Ok(content) = std::fs::read_to_string(path) {
            return Some(content);
        }
    }
    None
}

/// 返回 Helix 用户配置候选路径。
fn user_helix_config_candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(config_home) = std::env::var("XDG_CONFIG_HOME") {
        paths.push(PathBuf::from(config_home).join("helix/config.toml"));
    }
    if let Some(home) = crate::home::home_dir() {
        paths.push(home.join(".config/helix/config.toml"));
        paths.push(home.join(".helix/config.toml"));
    }
    paths
}

/// 判断 TOML 行是否给指定 key 赋值。
fn toml_line_assigns_key(trimmed: &str, key: &str) -> bool {
    let bare_key = trimmed.strip_prefix(key);
    let double_quoted = trimmed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_prefix(key))
        .and_then(|rest| rest.strip_prefix('"'));
    let single_quoted = trimmed
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_prefix(key))
        .and_then(|rest| rest.strip_prefix('\''));
    [bare_key, double_quoted, single_quoted]
        .into_iter()
        .flatten()
        .any(|rest| rest.trim_start().starts_with('='))
}

/// 写入固定路径的 Helix hook 配置。
pub fn write_helix_hook_config(endpoint: &str, gsdv_exe: &Path) -> Result<PathBuf> {
    let path = helix_hook_config_path();
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)
            .with_context(|| format!("failed to prepare {}", parent.display()))?;
    }
    // 私有目录里先删后建：不跟随别人留下的符号链接。
    let _ = std::fs::remove_file(&path);
    create_private_file(&path)
        .and_then(|mut file| file.write_all(helix_hook_config(endpoint, gsdv_exe).as_bytes()))
        .with_context(|| format!("failed to write {}", path.display()))?;
    hook_info(format_args!(
        "wrote helix config path={} endpoint={} exe={}",
        path.display(),
        endpoint,
        gsdv_exe.display()
    ));
    Ok(path)
}

/// 构建 big-endian 长度前缀 hook 帧。
pub fn encode_hook_frame(key: &str, data: &str) -> Result<Vec<u8>> {
    let payload = format!("{key}:{data}");
    let len = payload.len();
    if len > MAX_HOOK_PAYLOAD_LEN {
        bail!("hook payload too large: {len}");
    }
    let len = u32::try_from(len).context("hook payload length exceeds u32")?;
    let mut frame = Vec::with_capacity(4 + payload.len());
    frame.extend_from_slice(&len.to_be_bytes());
    frame.extend_from_slice(payload.as_bytes());
    Ok(frame)
}

/// 解析 hook payload。
pub fn parse_hook_payload(payload: &[u8]) -> Result<ExternalHookEvent> {
    let payload = std::str::from_utf8(payload).context("hook payload is not utf-8")?;
    let Some((key, data)) = payload.split_once(':') else {
        bail!("hook payload missing key separator");
    };
    if key.is_empty() {
        bail!("hook payload key is empty");
    }
    Ok(ExternalHookEvent {
        key: key.to_string(),
        data: data.to_string(),
        peer: Vec::new(),
    })
}

/// 连接对端进程和它的各级父进程，近的在前。要在对端还在等回应时调用：它退出后就查不到了。
///
/// 例：m1 里 K 的 `gsdv nmk` 连接 -> [cli, sh, codex, node]；对端已退出 -> []。
#[cfg(unix)]
pub async fn peer_ancestry(
    stream: &tokio::net::UnixStream,
) -> Vec<crate::process_ancestry::ProcId> {
    let Some(pid) = stream
        .peer_cred()
        .ok()
        .and_then(|cred| cred.pid())
        .and_then(|pid| u32::try_from(pid).ok())
    else {
        return Vec::new();
    };
    crate::task::spawn_blocking(move || crate::process_ancestry::ancestry(pid))
        .await
        .unwrap_or_default()
}

/// hook-client 子命令入口。
pub fn run_hook_client_from_args<I>(args: I) -> Result<()>
where
    I: IntoIterator<Item = String>,
{
    let mut endpoint = None;
    let mut key = None;
    let mut data = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--endpoint" => endpoint = args.next(),
            "--key" => key = args.next(),
            "--data" => data = args.next(),
            other => bail!("unknown hook-client argument: {other}"),
        }
    }
    let endpoint = endpoint.context("missing --endpoint")?;
    let key = key.context("missing --key")?;
    let data = data.context("missing --data")?;
    let data = normalize_client_data(&key, &data);
    send_hook_event(&endpoint, &key, &data)
}

/// 向指定 endpoint 发送 hook 事件。
pub fn send_hook_event(endpoint: &str, key: &str, data: &str) -> Result<()> {
    let frame = encode_hook_frame(key, data)?;
    write_hook_frame(endpoint, &frame)
}

/// 发送 hook 事件，并等 gsdv 读完关闭连接（最多 1 秒）：gsdv 按本进程的父进程链判断它属于哪个
/// agent，进程先退出就查不到了。
///
/// 例：m1 里全局 hook 发 `agent.session` -> gsdv 认出 m1，丢掉这一帧。
#[cfg(unix)]
pub fn send_hook_event_attributed(endpoint: &str, key: &str, data: &str) -> Result<()> {
    use std::io::Read;
    let mut stream = std::os::unix::net::UnixStream::connect(endpoint)
        .with_context(|| format!("failed to connect hook socket {endpoint}"))?;
    stream
        .write_all(&encode_hook_frame(key, data)?)
        .context("failed to write hook frame")?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(1)))?;
    // 只等关闭：gsdv 不回内容，超时也算送到。
    let _ = stream.read(&mut [0_u8; 1]);
    Ok(())
}

/// 非 unix 没有父进程链可查，直接发送。例：Windows -> 同 [`send_hook_event`]。
#[cfg(not(unix))]
pub fn send_hook_event_attributed(endpoint: &str, key: &str, data: &str) -> Result<()> {
    send_hook_event(endpoint, key, data)
}

/// 规范化 hook-client 数据，保证 Helix current 发送绝对路径。
pub fn normalize_client_data(key: &str, data: &str) -> String {
    if key == IMAGE_SHOW_KEY {
        let path = PathBuf::from(data);
        return if path.is_absolute() {
            path
        } else {
            std::env::current_dir()
                .map(|dir| dir.join(path))
                .unwrap_or_else(|_| PathBuf::from(data))
        }
        .to_string_lossy()
        .to_string();
    }
    if key != HELIX_CURRENT_KEY {
        return data.to_string();
    }
    let Some((file, line)) = data.rsplit_once(':') else {
        return data.to_string();
    };
    let path = PathBuf::from(file);
    let absolute = if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .map(|dir| dir.join(path))
            .unwrap_or_else(|_| PathBuf::from(file))
    };
    format!("{}:{line}", absolute.display())
}

/// 判断 hook 诊断日志是否开启。
pub fn hook_info_enabled() -> bool {
    std::env::var_os("GSDV_HOOK_INFO").is_some() || std::env::var_os("GSDV_HOOK_DEBUG").is_some()
}

/// 输出 hook 诊断日志，用于确认外部数据是否进入 app。
pub fn hook_info(args: std::fmt::Arguments<'_>) {
    if hook_info_enabled() {
        eprintln!("[gsdv][hook] {args}");
    }
}

/// 向 app hook endpoint 写入完整帧。
fn write_hook_frame(endpoint: &str, frame: &[u8]) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::net::UnixStream;

        let mut stream = UnixStream::connect(endpoint)
            .with_context(|| format!("failed to connect hook socket {endpoint}"))?;
        stream
            .write_all(frame)
            .context("failed to write hook frame")?;
        return Ok(());
    }

    #[cfg(windows)]
    {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(endpoint)
            .with_context(|| format!("failed to open hook pipe {endpoint}"))?;
        file.write_all(frame)
            .context("failed to write hook frame")?;
        return Ok(());
    }

    #[allow(unreachable_code)]
    {
        bail!("hook endpoint is unsupported on this platform")
    }
}

#[cfg(unix)]
fn app_hook_socket_path() -> PathBuf {
    app_hook_socket_dir().join(format!("{}.sock", std::process::id()))
}

/// 本用户私有的运行时目录（hook socket、data URL 图片、Helix 配置）。
///
/// `$XDG_RUNTIME_DIR/gsdv`（已是 0700 的用户目录），否则 `<temp>/gsdv-<uid>`。
/// 只计算路径；创建与校验见 [`ensure_private_dir`]。
#[cfg(unix)]
pub fn app_hook_socket_dir() -> PathBuf {
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_dir())
    {
        return runtime.join("gsdv");
    }
    // SAFETY: geteuid 无副作用。
    let uid = unsafe { libc::geteuid() };
    std::env::temp_dir().join(format!("gsdv-{uid}"))
}

/// 非 unix：只有 Helix 配置等用到，放临时目录下的子目录。
#[cfg(not(unix))]
pub fn app_hook_socket_dir() -> PathBuf {
    std::env::temp_dir().join("gsdv")
}

/// 创建（或校验）私有目录：必须是本用户拥有的真实目录（不是符号链接），权限收紧到 0700。
///
/// 别的本地用户预先创建同名目录 / 符号链接时返回错误，调用方不得使用该目录。
pub fn ensure_private_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
        match std::fs::DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let meta = std::fs::symlink_metadata(path)?;
        // SAFETY: geteuid 无副作用。
        let uid = unsafe { libc::geteuid() };
        if !meta.file_type().is_dir() || meta.uid() != uid {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!(
                    "{} is not a directory owned by uid {uid}; refusing to use it",
                    path.display()
                ),
            ));
        }
        if meta.mode() & 0o077 != 0 {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(path)
    }
}

/// 删除目录里已退出进程留下的 `<pid>.sock`（gsdv 退出时不会清理 socket 文件）。
///
/// 只删文件名是 `<pid>.sock`、且该 pid 已不存在的 socket；仍在运行的 gsdv（包括旧版本）
/// 不受影响。返回删除的数量。
#[cfg(unix)]
pub fn sweep_stale_sockets(dir: &Path) -> usize {
    sweep_stale_sockets_with(dir, pid_is_alive)
}

#[cfg(unix)]
pub fn sweep_stale_sockets_with(dir: &Path, alive: impl Fn(u32) -> bool) -> usize {
    use std::os::unix::fs::FileTypeExt;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let own = std::process::id();
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|name| name.strip_suffix(".sock"))
            .and_then(|pid| pid.parse::<u32>().ok())
        else {
            continue;
        };
        let is_socket = entry
            .file_type()
            .is_ok_and(|file_type| file_type.is_socket());
        if !is_socket || pid == own || alive(pid) {
            continue;
        }
        if std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// pid 是否仍存在（`kill(pid, 0)`；EPERM 也算存在）。
#[cfg(unix)]
pub(crate) fn pid_is_alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    // SAFETY: 信号 0 只做存在性 / 权限检查，不发送信号。
    let result = unsafe { libc::kill(pid, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// 在私有目录里新建文件：`create_new` + `O_NOFOLLOW`，不跟随也不覆盖已有路径。
pub fn create_private_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    options.open(path)
}

/// gsdv 启动的终端里 `gsdv` 命令所在的目录：私有运行时目录下的 `bin/gsdv` 符号链接指向当前可执行文件。
///
/// 进程内只创建一次；失败（例如目录被别的用户占用）返回 `None`，终端仍有 `GSDV_BIN`。
#[cfg(unix)]
pub fn gsdv_shim_dir() -> Option<PathBuf> {
    static DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let exe = crate::self_exe::path()?.to_path_buf();
        let runtime = app_hook_socket_dir();
        ensure_private_dir(&runtime).ok()?;
        // Concurrent checkouts can launch different builds. Each app's terminals
        // must keep resolving the executable that owns their socket.
        let identity = xxhash_rust::xxh3::xxh3_64(exe.as_os_str().as_encoded_bytes());
        let dir = runtime.join(format!("bin-{identity:016x}"));
        ensure_private_dir(&dir).ok()?;
        let link = dir.join("gsdv");
        if let Err(error) = std::os::unix::fs::symlink(&exe, &link)
            && (error.kind() != std::io::ErrorKind::AlreadyExists
                || std::fs::read_link(&link).ok().as_deref() != Some(exe.as_path()))
        {
            return None;
        }
        Some(dir)
    })
    .clone()
}

/// 非 unix：不建 shim 目录（终端里用 `GSDV_BIN`）。
#[cfg(not(unix))]
pub fn gsdv_shim_dir() -> Option<PathBuf> {
    None
}

/// 把 `dir` 放到 PATH 最前（已在其中时不重复）。
pub fn path_with_prefix(dir: &Path, path: Option<&std::ffi::OsStr>) -> Option<String> {
    let mut parts = vec![dir.to_path_buf()];
    if let Some(path) = path {
        parts.extend(std::env::split_paths(path).filter(|part| part != dir));
    }
    std::env::join_paths(parts)
        .ok()
        .map(|joined| joined.to_string_lossy().into_owned())
}

/// accept 时校验对端 uid：拒绝已知是别的用户的连接。
///
/// 单次命令（`gsdv panel open`）写完就关：accept 时对端可能已经断开，macOS 的 `getpeereid` 此时
/// 返回 `ENOTCONN`。取不到凭据时依赖文件系统权限（0700 目录 + 0600 socket 只有本用户能连）放行。
#[cfg(unix)]
pub fn peer_is_same_user(stream: &tokio::net::UnixStream) -> bool {
    // SAFETY: geteuid 无副作用。
    let uid = unsafe { libc::geteuid() };
    match stream.peer_cred() {
        Ok(cred) => peer_uid_allowed(Some(cred.uid()), uid),
        Err(error) => {
            hook_info(format_args!(
                "peer credentials unavailable ({error}); relying on socket permissions"
            ));
            true
        }
    }
}

/// 对端 uid 是否允许（与 [`peer_is_same_user`] 相同的规则，便于测试）。
#[cfg(unix)]
pub fn peer_uid_allowed(peer: Option<u32>, own: u32) -> bool {
    peer.is_none_or(|peer| peer == own)
}

/// 用单引号包裹 shell 参数。

#[cfg(test)]
#[path = "hook_test.rs"]
mod hook_test;
