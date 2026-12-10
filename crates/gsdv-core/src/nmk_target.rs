//! 目标分支、仓库默认分支与规格分支的解析（NMK 多仓库，设计 2.4 / 3.4，G2=c+a，G12=a）。
//!
//! 优先级：step 的 `目标分支：` > 仓库 root.md 的 `目标分支：` > 迁移根仓库的旧主干（legacy）>
//! `refs/remotes/origin/HEAD` > 报错。只读本地引用，从不联网；git 走 `nmk_git` 的隔离封装。

use std::path::Path;

use crate::nmk_git;

/// 远端 HEAD 的符号引用。
const ORIGIN_HEAD: &str = "refs/remotes/origin/HEAD";
/// 远端跟踪分支前缀。
const ORIGIN_PREFIX: &str = "refs/remotes/origin/";
/// 本地分支前缀。
const HEADS_PREFIX: &str = "refs/heads/";

/// 拿不到分支的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetError {
    /// 文档没写、没有旧主干、`origin/HEAD` 也没设置。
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
                "无法确定默认分支：由仓库 N 或工作区 N 用 `spec edit <仓库名>` 给仓库 root.md 加一行 `目标分支：<分支>`（这次提交直接进该分支，之后它就是规格分支），或在有 origin 时执行 `git remote set-head origin -a`"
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

/// 仓库默认分支：root.md 声明 > legacy 旧主干 > `origin/HEAD` > `NoDefault`。
///
/// 适用场景：规格分支（每个仓库的 `gsdv-spec` 以它为准）、step 没写目标分支时的目标。例：`(repo, None, None)` 且 origin/HEAD -> origin/main
/// -> `Ok("main")`。
pub async fn default_branch(
    repo: &Path,
    root_decl: Option<&str>,
    legacy: Option<&str>,
) -> Result<String, TargetError> {
    if let Some(branch) = root_decl.or(legacy) {
        return Ok(branch.to_owned());
    }
    pick_default(None, None, origin_head(repo).await?.as_deref())
}

/// 已取到的事实里选默认分支（同步，UI drain 里用缓存的 `origin/HEAD`）：root.md 声明 > legacy > origin/HEAD。
///
/// 例：`(None, Some("main"), Some("dev"))` -> `Ok("main")`；`(None, None, None)` -> `Err(NoDefault)`。
pub fn pick_default(
    root_decl: Option<&str>,
    legacy: Option<&str>,
    origin_head: Option<&str>,
) -> Result<String, TargetError> {
    root_decl
        .or(legacy)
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

/// 目标分支：step 声明优先，否则取仓库默认分支。
///
/// 例：`(repo, Some("release/3.2"), Some("main"), None)` -> `Ok("release/3.2")`。
pub async fn target(
    repo: &Path,
    step_decl: Option<&str>,
    root_decl: Option<&str>,
    legacy: Option<&str>,
) -> Result<String, TargetError> {
    match step_decl {
        Some(branch) => Ok(branch.to_owned()),
        None => default_branch(repo, root_decl, legacy).await,
    }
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
