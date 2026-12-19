//! 目标分支、仓库默认分支与规格分支的解析（NMK 多仓库，设计 2.4 / 3.4，G2=c+a，G12=a）。
//!
//! 目标分支归 gsdv：台账里每个仓库一个设置，单个 step 可以另设（[`TargetBranches`]，只由
//! `gsdv nmk branch` 与加载时的旧行导入写），不写在文档里。优先级：step 的设置 > 仓库的设置 >
//! `refs/remotes/origin/HEAD` > 报错；仓库的默认分支同时是它的规格分支。只读本地引用，从不联网；git 走
//! `nmk_git` 的隔离封装。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::nmk_git;

/// gsdv 设置的目标分支（台账 `NmkState::branches`）。例：`{repos: {"svc/a": "release/1.0"},
/// steps: {"svc-a#p1/t1/a1b2c3": "hotfix/2"}}`。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetBranches {
    /// 仓库（相对工作区的路径，根仓库为空）的目标分支，也是它的规格分支。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub repos: BTreeMap<PathBuf, String>,
    /// 单个 step（图 ID）另设的目标分支。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub steps: BTreeMap<String, String>,
}

impl TargetBranches {
    /// 是否什么都没设。例：默认值 -> true。
    pub fn is_empty(&self) -> bool {
        self.repos.is_empty() && self.steps.is_empty()
    }

    /// 导入文档里还留着的旧行：只填没设过的仓库 / step，返回填了几条。
    ///
    /// 例：已有 `svc/a -> main`，导入 `{svc/a: release/1.0, svc/b: main}` -> 只加 svc/b，返回 1。
    pub fn import(
        &mut self,
        repos: &BTreeMap<PathBuf, String>,
        steps: &BTreeMap<String, String>,
    ) -> usize {
        let mut added = 0;
        for (rel, branch) in repos {
            if !self.repos.contains_key(rel) {
                self.repos.insert(rel.clone(), branch.clone());
                added += 1;
            }
        }
        for (step, branch) in steps {
            if !self.steps.contains_key(step) {
                self.steps.insert(step.clone(), branch.clone());
                added += 1;
            }
        }
        added
    }
}

/// 分支名是否能用（git 引用名的常见限制，不跑 git）。
///
/// 例：`release/1.0` -> true；`-x`、`a..b`、`a b`、`a.lock`、`` -> false。
pub fn valid_name(branch: &str) -> bool {
    !branch.is_empty()
        && !branch.starts_with(['-', '/', '.'])
        && !branch.ends_with(['/', '.'])
        && !branch.ends_with(".lock")
        && !branch.contains("..")
        && !branch.contains("//")
        && !branch.contains("@{")
        && !branch
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || "~^:?*[\\".contains(ch))
}

/// 远端 HEAD 的符号引用。
const ORIGIN_HEAD: &str = "refs/remotes/origin/HEAD";
/// 远端跟踪分支前缀。
const ORIGIN_PREFIX: &str = "refs/remotes/origin/";
/// 本地分支前缀。
const HEADS_PREFIX: &str = "refs/heads/";

/// 拿不到分支的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetError {
    /// gsdv 没设、`origin/HEAD` 也没设置。
    NoDefault,
    /// 本地与 `origin/<b>` 都没有这个分支。
    Missing(String),
    /// git 本身失败（文本为 git 的输出）。
    Git(String),
}

impl std::fmt::Display for TargetError {
    /// 面向用户 / agent 的说明。例：`Missing("release/3.2")` -> `本地与 origin 都没有分支 release/3.2`。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoDefault => write!(
                f,
                "无法确定默认分支：在 gsdv 里设置（让 N 运行 `gsdv nmk branch <仓库名> <分支>`，它也是规格分支），或在有 origin 时执行 `git remote set-head origin -a`"
            ),
            Self::Missing(branch) => write!(f, "本地与 origin 都没有分支 {branch}"),
            Self::Git(error) => write!(f, "git 失败：{error}"),
        }
    }
}

/// [`ensure_local`] 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Local {
    /// 本地分支已存在。
    Existed,
    /// 从 `origin/<b>` 建了本地分支（不设上游，不改仓库配置）。
    Created,
}

/// 仓库默认分支：gsdv 的设置 > `origin/HEAD` > `NoDefault`。
///
/// 适用场景：规格分支（每个仓库的 `gsdv-spec` 以它为准）、step 没另设时的目标。例：`(repo, None)` 且
/// origin/HEAD -> origin/main -> `Ok("main")`。
pub async fn default_branch(repo: &Path, setting: Option<&str>) -> Result<String, TargetError> {
    if let Some(branch) = setting {
        return Ok(branch.to_owned());
    }
    pick_default(None, origin_head(repo).await?.as_deref())
}

/// 已取到的事实里选默认分支（同步）：gsdv 的设置（还没导入时是文档里的旧行）> origin/HEAD。
///
/// 例：`(Some("main"), Some("dev"))` -> `Ok("main")`；`(None, None)` -> `Err(NoDefault)`。
pub fn pick_default(
    setting: Option<&str>,
    origin_head: Option<&str>,
) -> Result<String, TargetError> {
    setting
        .or(origin_head)
        .map(str::to_owned)
        .ok_or(TargetError::NoDefault)
}

/// `refs/remotes/origin/HEAD` 指向的分支名；未设置（或没有 origin）时 None。只读本地引用。
///
/// 例：origin/HEAD -> origin/main -> `Ok(Some("main"))`。
pub async fn origin_head(repo: &Path) -> Result<Option<String>, TargetError> {
    let (ok, out, err) = nmk_git::git_exit(repo, &["symbolic-ref", "-q", ORIGIN_HEAD], &[])
        .await
        .map_err(|error| TargetError::Git(format!("{error:#}")))?;
    if !ok {
        // `-q`：引用不存在或不是符号引用时退出码非零且不打印；其余错误带 stderr。
        return if err.is_empty() {
            Ok(None)
        } else {
            Err(TargetError::Git(err))
        };
    }
    Ok(out
        .trim()
        .strip_prefix(ORIGIN_PREFIX)
        .filter(|branch| !branch.is_empty())
        .map(str::to_owned))
}

/// 目标分支：step 的设置优先，否则取仓库默认分支。
///
/// 例：`(repo, Some("release/3.2"), Some("main"))` -> `Ok("release/3.2")`。
pub async fn target(
    repo: &Path,
    step: Option<&str>,
    setting: Option<&str>,
) -> Result<String, TargetError> {
    match step {
        Some(branch) => Ok(branch.to_owned()),
        None => default_branch(repo, setting).await,
    }
}

/// 分支在本地或 `origin/<b>` 上存在（不联网）。例：只有 `origin/release/1.0` -> `Ok(true)`。
pub async fn exists(repo: &Path, branch: &str) -> Result<bool, TargetError> {
    for reference in [
        format!("{HEADS_PREFIX}{branch}"),
        format!("{ORIGIN_PREFIX}{branch}"),
    ] {
        if commit_of(repo, &reference).await?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 确保本地分支存在：已存在 -> `Existed`；只有 `origin/<b>` -> 以 create-only CAS 建本地分支 -> `Created`；
/// 都没有 -> `Missing`。不联网。
///
/// 例：本地无 `release/3.2`、有 `origin/release/3.2` -> `Ok(Created)`。
pub async fn ensure_local(repo: &Path, branch: &str) -> Result<Local, TargetError> {
    let local = format!("{HEADS_PREFIX}{branch}");
    if commit_of(repo, &local).await?.is_some() {
        return Ok(Local::Existed);
    }
    let remote = format!("{ORIGIN_PREFIX}{branch}");
    let Some(commit) = commit_of(repo, &remote).await? else {
        return Err(TargetError::Missing(branch.to_owned()));
    };
    // 旧值为空：只在分支不存在时创建；并发建好了就当已存在。
    let (ok, _, err) = nmk_git::git_exit(repo, &["update-ref", &local, &commit, ""], &[])
        .await
        .map_err(|error| TargetError::Git(format!("{error:#}")))?;
    if ok {
        return Ok(Local::Created);
    }
    match commit_of(repo, &local).await? {
        Some(_) => Ok(Local::Existed),
        None => Err(TargetError::Git(err)),
    }
}

/// 用户要的新目标分支：本地没有时从基线 `base`（任意可解析的引用，如 `wycx/main`）以
/// create-only 建本地分支，不切换任何检出；已有就不动。不联网。
///
/// 例：本地无 `feat/x`、有 `wycx/main` -> `Ok(Created)`；基线不存在 -> `Err(Git("基线 … 不存在"))`。
pub async fn create_from(repo: &Path, branch: &str, base: &str) -> Result<Local, TargetError> {
    let local = format!("{HEADS_PREFIX}{branch}");
    if commit_of(repo, &local).await?.is_some() {
        return Ok(Local::Existed);
    }
    let Some(commit) = commit_of(repo, base).await? else {
        return Err(TargetError::Git(format!("基线 {base} 不存在")));
    };
    let (ok, _, err) = nmk_git::git_exit(repo, &["update-ref", &local, &commit, ""], &[])
        .await
        .map_err(|error| TargetError::Git(format!("{error:#}")))?;
    if ok {
        return Ok(Local::Created);
    }
    match commit_of(repo, &local).await? {
        Some(_) => Ok(Local::Existed),
        None => Err(TargetError::Git(err)),
    }
}

/// 引用指向的提交；不存在时 None。例：`refs/heads/main` -> `Some("3f2a…")`。
async fn commit_of(repo: &Path, reference: &str) -> Result<Option<String>, TargetError> {
    let spec = format!("{reference}^{{commit}}");
    let (ok, out, err) = nmk_git::git_exit(repo, &["rev-parse", "--verify", "-q", &spec], &[])
        .await
        .map_err(|error| TargetError::Git(format!("{error:#}")))?;
    match (ok, err.is_empty()) {
        (true, _) => Ok(Some(out.trim().to_owned())),
        (false, true) => Ok(None),
        (false, false) => Err(TargetError::Git(err)),
    }
}

#[cfg(test)]
#[path = "nmk_target_test.rs"]
mod tests;
