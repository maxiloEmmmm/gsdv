//! Test machines as gsdv knows them: per machine, the components a K registered with a
//! read-only probe that prints the commit deployed there, and variables `--cmd` cases get.
//! gsdv never takes, queues or deploys a machine: Ks use the project's own commands for that,
//! like a developer. gsdv only reads what is deployed when a K delivers `--on MACHINE`: it runs
//! the probe then ([`look`]) and decides by content ([`crate::nmk_patch`]) whether the build
//! holds the change. `env set` is the one writer.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Default time a probe may take, e.g. an ssh `cat` of a version file.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Every machine gsdv knows of, by name, e.g. {"lab1": …, "lab2": …}. Older ledgers' lease and
/// deploy fields are ignored on load.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkEnvs {
    /// Machines by name, e.g. "lab1".
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub machines: BTreeMap<String, NmkMachine>,
}

/// One test machine, e.g. lab1 with svc registered and LAB1_URL set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkMachine {
    /// Registered components by name, e.g. "svc".
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: BTreeMap<String, NmkComponent>,
    /// Variables `--cmd` cases get, e.g. {"LAB1_URL": "http://10.0.0.5"}.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vars: BTreeMap<String, String>,
}

/// One registered component, e.g. svc on lab1 with probe `python3 tools/labctl.py rev lab1 svc`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkComponent {
    /// Repository the component is built from (workspace-relative), e.g. "svc".
    pub repo: PathBuf,
    /// Read-only shell command printing the commit the machine runs (`-dirty` suffix for a
    /// build with uncommitted edits), run in the repository, e.g. "curl -fsS $LAB1/svc/version".
    pub probe: String,
}

/// What a probe saw, e.g. 283ba1b2… clean.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkFingerprint {
    /// Full commit in the component's repository, e.g. "283ba1b2…".
    pub commit: String,
    /// The build carries uncommitted edits: it holds no commit for sure.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dirty: bool,
}

/// The commit and dirty mark a probe printed: the first word of its first non-empty line, a
/// `-dirty` suffix (or a second word `dirty`) marking uncommitted edits.
/// Example: "283ba1b2-dirty\n" -> Some(("283ba1b2", true)); "v=9eba316 dirty" -> Some(("v=9eba316",
/// true)); "" -> None.
pub fn parse_probe(output: &str) -> Option<(String, bool)> {
    let line = output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let mut words = line.split_whitespace();
    let first = words.next()?;
    let dirty_word = words.next() == Some("dirty");
    match first.strip_suffix("-dirty") {
        Some(commit) => Some((commit.to_owned(), true)),
        None => Some((first.to_owned(), dirty_word)),
    }
}

/// Run a component's probe in its repository and resolve what it printed to a commit there.
/// Errors are the words for why the machine could not be read.
/// Example: (svc, "cat /opt/svc/REV") printing "9eba316" -> Ok({commit: "9eba316…", dirty:
/// false}); a probe that exits 1 -> Err("探测命令失败（exit status: 1）：…").
pub async fn look(repo: &Path, probe: &str) -> Result<NmkFingerprint, String> {
    let timeout = std::env::var("GSDV_NMK_PROBE_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.parse().ok())
        .map_or(PROBE_TIMEOUT, Duration::from_secs);
    let mut command = tokio::process::Command::new("sh");
    command
        .args(["-c", probe])
        .current_dir(repo)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let output = match tokio::time::timeout(timeout, command.output()).await {
        Err(_) => return Err(format!("探测命令超过 {} 秒没有结束", timeout.as_secs())),
        Ok(Err(error)) => return Err(format!("探测命令无法启动：{error}")),
        Ok(Ok(output)) => output,
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "探测命令失败（{}）：{}",
            output.status,
            stderr.trim().lines().last().unwrap_or_default()
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let (rev, dirty) =
        parse_probe(&stdout).ok_or_else(|| "探测命令成功了，但没有输出提交号".to_owned())?;
    let spec = format!("{rev}^{{commit}}");
    match crate::nmk_git::git_exit(repo, &["rev-parse", "--verify", "-q", &spec], &[]).await {
        Ok((true, out, _)) => Ok(NmkFingerprint {
            commit: out.trim().to_owned(),
            dirty,
        }),
        _ => Err(format!("探测输出的 {rev} 不是仓库里的提交")),
    }
}

/// A short commit for messages, e.g. "283ba1b2c3…" -> "283ba1b2".
pub fn short(commit: &str) -> &str {
    &commit[..commit.len().min(8)]
}

/// The refusal of a `--on` case whose machine does not hold the candidate, word for word.
/// Example: ("lab1", "283ba1b2…", false) -> "lab1 上是 283ba1b2，不含你的改动：用项目自己的命令占用
/// lab1、部署你的分支，在上面重新验证后再 result".
pub fn not_contained_text(machine: &str, commit: &str, dirty: bool) -> String {
    let dirty = if dirty { "-dirty" } else { "" };
    format!(
        "{machine} 上是 {}{dirty}，不含你的改动：用项目自己的命令占用 {machine}、部署你的分支，在上面重新验证后再 result",
        short(commit)
    )
}
