//! Discovers user-owned Claude settings profiles and resolves them at launch.

use std::fs;
use std::path::PathBuf;

/// Returns the local profile directory. Example: `/home/me` -> `/home/me/.gsdv/claudes`.
fn directory() -> Option<PathBuf> {
    crate::home::home_dir().map(|home| home.join(".gsdv").join("claudes"))
}

/// Accepts one filename stem. Example: `work.eu` -> valid, `../work` -> invalid.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && !matches!(name, "." | "..")
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

/// Lists profile titles without loading credentials. Example: `x.json` -> `x`.
pub(super) fn names() -> Vec<String> {
    let Some(directory) = directory() else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "json")
            && let Some(name) = path.file_stem().and_then(|stem| stem.to_str())
            && valid_name(name)
            && path.is_file()
        {
            names.push(name.to_owned());
        }
    }
    names.sort_unstable();
    names
}

/// Resolves a selected profile to the argument Claude reads. Example: `x` -> `…/claudes/x.json`.
pub(super) fn settings_arg(name: &str) -> anyhow::Result<String> {
    anyhow::ensure!(valid_name(name), "Invalid Claude provider name");
    let directory =
        directory().ok_or_else(|| anyhow::anyhow!("Cannot locate Claude provider directory"))?;
    let path = directory.join(format!("{name}.json"));
    // A deleted profile must surface a launch error before Claude can fall back to another host.
    anyhow::ensure!(
        path.is_file(),
        "Claude provider file not found: {}",
        path.display()
    );
    // Claude validates the settings schema. Check the JSON object here so malformed files cannot
    // silently fall back to the default provider, and keep file content out of error messages.
    let file = fs::File::open(&path).map_err(|error| {
        anyhow::anyhow!("Cannot open Claude provider {}: {error}", path.display())
    })?;
    anyhow::ensure!(
        file.metadata()?.len() <= 2 * 1024 * 1024,
        "Claude provider file exceeds 2 MiB: {}",
        path.display()
    );
    let settings = serde_json::from_reader::<_, serde_json::Map<String, serde_json::Value>>(
        std::io::BufReader::new(file),
    );
    anyhow::ensure!(
        settings.is_ok(),
        "Claude provider must be a JSON object: {}",
        path.display()
    );
    path.into_os_string()
        .into_string()
        .map_err(|_| anyhow::anyhow!("Claude provider path is not UTF-8"))
}

/// 深度合并两个 JSON：对象逐键递归，其余值由 `over` 覆盖 `base`。
/// 示例：{"a":{"x":1,"y":2}} + {"a":{"y":3}} -> {"a":{"x":1,"y":3}}；数组整体替换。
fn merge_json(base: &mut serde_json::Value, over: &serde_json::Value) {
    match (base, over) {
        (serde_json::Value::Object(base), serde_json::Value::Object(over)) => {
            for (key, value) in over {
                match base.get_mut(key) {
                    Some(slot) => merge_json(slot, value),
                    None => {
                        base.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (slot, value) => *slot = value.clone(),
    }
}

/// 把 provider profile 与额外设置合并后写入用户私有目录，额外设置优先；返回给 `--settings` 用的文件路径。
/// 用于 nmk 节点：它要注入自己的 hook，同时保留用户选的 provider。
/// 示例：profile {"env":{"K":"v"},"hooks":{"Stop":[A]}} + extra {"hooks":{"Stop":[B]}}
///   -> 写入 {"env":{"K":"v"},"hooks":{"Stop":[B]}}，返回 `<私有目录>/claude-settings/<key>.json`。
///
/// 为什么写文件而不是传 JSON 字符串：profile 里通常有凭据，放进命令行会被 `ps` 看到。
/// 目录经 `hook::ensure_private_dir` 校验为本人 0700，文件 0600、先写临时文件再改名。
pub(super) fn merged_settings_file(
    profile_path: &str,
    extra: &serde_json::Value,
    key: &str,
) -> anyhow::Result<String> {
    anyhow::ensure!(valid_name(key), "Invalid Claude settings key");
    let text = fs::read_to_string(profile_path)
        .map_err(|error| anyhow::anyhow!("Cannot read Claude provider {profile_path}: {error}"))?;
    let mut merged: serde_json::Value = serde_json::from_str(&text)
        .map_err(|_| anyhow::anyhow!("Claude provider must be a JSON object: {profile_path}"))?;
    anyhow::ensure!(
        merged.is_object(),
        "Claude provider must be a JSON object: {profile_path}"
    );
    merge_json(&mut merged, extra);

    let dir = super::hook::app_hook_socket_dir().join("claude-settings");
    super::hook::ensure_private_dir(&super::hook::app_hook_socket_dir())?;
    super::hook::ensure_private_dir(&dir)?;
    let path = dir.join(format!("{key}.json"));
    let temp = dir.join(format!(".{key}.json.tmp"));
    let _ = fs::remove_file(&temp);
    {
        use std::io::Write;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // create_new + O_NOFOLLOW：不跟随别人预先放下的符号链接。
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let mut file = options.open(&temp)?;
        file.write_all(merged.to_string().as_bytes())?;
    }
    fs::rename(&temp, &path)?;
    path.into_os_string()
        .into_string()
        .map_err(|_| anyhow::anyhow!("Claude settings path is not UTF-8"))
}
