//! The user's own Codex `developer_instructions`, so gsdv adds to them instead of replacing them.
//!
//! Codex takes `-c developer_instructions=…` over its config file, so a launch that passes
//! gsdv's text (NMK role prompt, continue note) puts the user's value first.
use crate::agent::AgentLaunchConfig;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Set after the first unreadable-config warning: one per process, not one per launch.
static WARNED: AtomicBool = AtomicBool::new(false);

/// Developer instructions for a Codex launch: the user's own value, a blank line, gsdv's text.
/// Blocking (reads the config file): call it only on a blocking thread (a terminal spawn).
/// An unreadable or invalid config logs one warning and leaves gsdv's text alone.
/// Example: config `developer_instructions = "Be terse."`, "[gsdv] 这是新会话…" ->
/// "Be terse.\n\n[gsdv] 这是新会话…"; no value in the config -> "[gsdv] 这是新会话…".
pub fn with_user_instructions(launch: &AgentLaunchConfig, gsdv_text: &str) -> String {
    let user = user_instructions(launch).unwrap_or_else(|error| {
        if !WARNED.swap(true, Ordering::Relaxed) {
            log::warn!("Codex developer_instructions not read, gsdv's are used alone: {error}");
        }
        None
    });
    match user.filter(|text| !text.trim().is_empty()) {
        Some(user) => format!("{user}\n\n{gsdv_text}"),
        None => gsdv_text.to_owned(),
    }
}

/// The user's value as Codex would resolve it for this launch: a `-c developer_instructions=`
/// in gsdv's launch args, else the active profile's, else the top-level one.
/// Example: `--coder-arg -p --coder-arg work` and `[profiles.work]` holding one -> that one;
/// no config file -> Ok(None); a broken file -> Err("…config.toml: …").
fn user_instructions(launch: &AgentLaunchConfig) -> Result<Option<String>, String> {
    if let Some(value) = launch.codex_launch_value("developer_instructions") {
        return Ok(Some(value));
    }
    let Some(path) = user_config_path() else {
        return Ok(None);
    };
    let profile = profile_arg(&launch.coder_args).or(launch.codex_launch_value("profile"));
    read_instructions(&path, profile.as_deref())
}

/// The config file of the user's Codex. Example: -> Some("/home/u/.codex/config.toml").
pub(crate) fn user_config_path() -> Option<PathBuf> {
    config_path(std::env::var_os("CODEX_HOME"), crate::home::home_dir())
}

/// Codex config file: `$CODEX_HOME/config.toml`, else `~/.codex/config.toml`.
/// Example: (Some("/x"), Some("/home/u")) -> /x/config.toml; (None, Some("/home/u")) ->
/// /home/u/.codex/config.toml; (Some(""), None) -> None.
fn config_path(codex_home: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    let dir = match codex_home.filter(|value| !value.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => home?.join(".codex"),
    };
    Some(dir.join("config.toml"))
}

/// Profile chosen by Codex's own flag in launch args, before any `--`.
/// Example: ["-p", "work"] -> Some("work"); ["--profile=ci"] -> Some("ci"); [] -> None.
fn profile_arg(args: &[String]) -> Option<String> {
    let mut profile = None;
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        match arg {
            "--" => break,
            "-p" | "--profile" => profile = args.next().map(str::to_owned),
            // `-c` and `-m` take a value that must not be read as a flag.
            "-c" | "--config" | "-m" | "--model" => {
                args.next();
            }
            _ => {
                if let Some(name) = arg.strip_prefix("--profile=") {
                    profile = Some(name.to_owned());
                }
            }
        }
    }
    profile.filter(|name| !name.is_empty())
}

/// Reads the user's value from one config file. A missing file is no value, not an error.
/// Example: missing path -> Ok(None); `profile = "work"` with `[profiles.work]` holding one ->
/// that value; "x = [" -> Err.
fn read_instructions(path: &Path, profile: Option<&str>) -> Result<Option<String>, String> {
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    instructions_from_config(&content, profile)
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// The value in one config text: the active profile's (`profile` argument, else the file's
/// `profile = "…"`) wins over the top-level `developer_instructions`.
/// Example: `developer_instructions = "a"` + `[profiles.w] developer_instructions = "b"`,
/// Some("w") -> Some("b"); None and no `profile` key -> Some("a").
fn instructions_from_config(
    content: &str,
    profile: Option<&str>,
) -> Result<Option<String>, toml::de::Error> {
    let config = content.parse::<toml::Table>()?;
    let text = |table: &toml::Table| {
        table
            .get("developer_instructions")
            .and_then(toml::Value::as_str)
            .map(str::to_owned)
    };
    let profile = profile.or_else(|| config.get("profile").and_then(toml::Value::as_str));
    let from_profile = profile.and_then(|name| {
        config
            .get("profiles")?
            .as_table()?
            .get(name)?
            .as_table()
            .and_then(text)
    });
    Ok(from_profile.or_else(|| text(&config)))
}

#[cfg(test)]
#[path = "codex_config_test.rs"]
mod tests;
