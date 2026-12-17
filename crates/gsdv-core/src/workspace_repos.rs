//! 工作区内的 git 仓库发现与按名查找（NMK 多仓库，设计 2.1 / 3.1）。
//!
//! 同步纯函数：只读目录与 `.git` 文件，不调用 git。调用方自己决定在哪个线程跑（扫描可能慢）。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// 扫描时跳过的产物 / 依赖目录名（隐藏目录与符号链接另外跳过，G7=a 不限深度）。
pub const SKIP_DIRS: [&str; 10] = [
    "node_modules",
    "target",
    "build",
    "dist",
    "out",
    "vendor",
    "__pycache__",
    "venv",
    "Pods",
    "DerivedData",
];

/// 仓库标记：目录或文件。
const GIT_MARKER: &str = ".git";
/// `.git` 文件里指向 gitdir 的前缀，例：`gitdir: /r/.git/worktrees/k3`。
const GITDIR_PREFIX: &str = "gitdir:";
/// 链接 worktree 的 gitdir 路径段。
const LINKED_WORKTREE_SEGMENT: &str = "/worktrees/";

/// 工作区里的一个仓库。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    /// 相对工作区根的路径；工作区根本身是仓库时为空，例：`core/zettos-build`。
    pub rel: PathBuf,
    /// 目录名，用于按名引用，例：`zettos-build`。
    pub name: String,
    /// 绝对路径，例：`/w/zettos/core/zettos-build`。
    pub path: PathBuf,
}

/// 一次扫描的结果。
#[derive(Debug, Clone, Default)]
pub struct Repos {
    /// 全部仓库，按 `rel` 排序。
    pub list: Vec<Repo>,
    /// 名字 -> `list` 下标（重名时多个）。
    pub by_name: BTreeMap<String, Vec<usize>>,
    /// 重名的名字 -> 各仓库的相对路径（按 `rel` 排序）。
    pub collisions: BTreeMap<String, Vec<PathBuf>>,
}

/// 按名查找仓库失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoLookupError {
    /// 没有这个名字的仓库。
    Unknown(String),
    /// 重名：列出所有同名仓库的相对路径。
    Ambiguous(String, Vec<PathBuf>),
}

impl std::fmt::Display for RepoLookupError {
    /// 面向 agent / 用户的说明。例：`Unknown("x")` -> `工作区里没有仓库 x`。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(name) => write!(f, "工作区里没有仓库 {name}"),
            Self::Ambiguous(name, paths) => {
                let paths = paths
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
                    .join("、");
                write!(f, "仓库名 {name} 重名：{paths}（改目录名后才能按名引用）")
            }
        }
    }
}

impl Repos {
    /// 按名字取唯一仓库。
    ///
    /// 适用场景：解析 `仓库名#id` 与 `仓库名/路径`。例：`"zettos-build"` 有两个 -> `Ambiguous`。
    pub fn by_name(&self, name: &str) -> Result<&Repo, RepoLookupError> {
        match self.by_name.get(name).map(Vec::as_slice) {
            None | Some([]) => Err(RepoLookupError::Unknown(name.to_owned())),
            Some([index]) => Ok(&self.list[*index]),
            Some(indexes) => Err(RepoLookupError::Ambiguous(
                name.to_owned(),
                indexes.iter().map(|i| self.list[*i].rel.clone()).collect(),
            )),
        }
    }

    /// 按相对路径取仓库。例：`"svc/zettos-task"` -> `Some(repo)`；`"svc"` -> `None`。
    pub fn by_rel(&self, rel: &Path) -> Option<&Repo> {
        self.list.iter().find(|repo| repo.rel == rel)
    }
}

/// gsdv 自管目录里代表一个仓库的目录名：`<名字>-<相对路径哈希前 8 位>`，重名仓库也不冲突（设计 2.5）。
///
/// 适用场景：规格检出 `spec/<repo-key>`、试用树 `trial/<repo-key>/…`、`--cmd` 运行目录 `runs/<repo-key>/rN`。
/// 例：`("zettos-task", "svc/zettos-task")` -> `zettos-task-1a2b3c4d`。
pub fn repo_key(name: &str, rel: &Path) -> String {
    let hash = xxhash_rust::xxh3::xxh3_64(rel.as_os_str().as_encoded_bytes());
    format!("{name}-{:08x}", hash >> 32)
}

/// 从工作区根递归发现仓库。
///
/// 规则：有 `.git`（目录或文件）就是仓库，不再往下扫，工作区根例外（根仓库里的嵌套仓库照常发现）；
/// `.git` 文件指向 `…/worktrees/…` 的子目录是链接 worktree，不算仓库（工作区根是链接 worktree 时仍算）；
/// 跳过符号链接、隐藏目录与 [`SKIP_DIRS`]；读不了的目录静默跳过。
/// 例：`/w`（非 git）下有 `core/a/.git`、`svc/b/.git` -> `[core/a, svc/b]`。
pub fn discover(root: &Path) -> Repos {
    let mut list = Vec::new();
    if fs::symlink_metadata(root.join(GIT_MARKER)).is_ok() {
        list.push(repo_at(root, Path::new("")));
    }
    walk(root, Path::new(""), &mut list);
    list.sort_by(|left, right| left.rel.cmp(&right.rel));
    let mut by_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, repo) in list.iter().enumerate() {
        by_name.entry(repo.name.clone()).or_default().push(index);
    }
    let collisions = by_name
        .iter()
        .filter(|(_, indexes)| indexes.len() > 1)
        .map(|(name, indexes)| {
            let paths = indexes.iter().map(|i| list[*i].rel.clone()).collect();
            (name.clone(), paths)
        })
        .collect();
    Repos {
        list,
        by_name,
        collisions,
    }
}

/// 扫描 `root/rel` 的子目录，命中仓库就记下并停止深入。
///
/// 适用场景：`discover` 的递归体。例：`rel=core` 下 `zettos-build/.git` -> 记 `core/zettos-build`。
fn walk(root: &Path, rel: &Path, out: &mut Vec<Repo>) {
    let Ok(entries) = fs::read_dir(root.join(rel)) else {
        return;
    };
    for entry in entries.flatten() {
        // `file_type` 不跟随符号链接：链接目录在这里是 symlink，直接跳过。
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with('.') || SKIP_DIRS.contains(&name) {
            continue;
        }
        let child = rel.join(name);
        let marker = root.join(&child).join(GIT_MARKER);
        match fs::symlink_metadata(&marker) {
            Ok(meta) if meta.is_file() && is_linked_worktree(&marker) => {}
            Ok(_) => out.push(repo_at(root, &child)),
            Err(_) => walk(root, &child, out),
        }
    }
}

/// `.git` 文件是否指向某个仓库的链接 worktree。
///
/// 例：`gitdir: /r/.git/worktrees/k3` -> true；子模块 `gitdir: ../.git/modules/x` -> false。
fn is_linked_worktree(marker: &Path) -> bool {
    let Ok(text) = fs::read_to_string(marker) else {
        return false;
    };
    text.lines()
        .find_map(|line| line.trim().strip_prefix(GITDIR_PREFIX))
        .is_some_and(|gitdir| gitdir.trim().contains(LINKED_WORKTREE_SEGMENT))
}

/// 由工作区根与相对路径构造仓库；根仓库的名字取工作区目录名。
///
/// 例：`(/w/zettos, "svc/zettos-task")` -> `name = zettos-task`；`(/w/zettos, "")` -> `name = zettos`。
fn repo_at(root: &Path, rel: &Path) -> Repo {
    let path = if rel.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    };
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    Repo {
        rel: rel.to_path_buf(),
        name,
        path,
    }
}

#[cfg(test)]
#[path = "workspace_repos_test.rs"]
mod tests;
