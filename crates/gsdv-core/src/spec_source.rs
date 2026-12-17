//! gsdv 自管的规格检出（NMK 多仓库 G1=a）：每个有 `gsdv-spec` 的仓库一份，只含 `gsdv-spec/`，
//! 始终在该仓库规格分支头。
//!
//! 物化方式：私有索引 `<dir>/spec/<key>.index` + 独立工作树 `<dir>/spec/<key>/gsdv-spec`（`GIT_INDEX_FILE` /
//! `GIT_WORK_TREE`，cwd 仍是仓库目录）。首建 `read-tree <提交>:gsdv-spec` + `checkout-index -a -f`；之后两树
//! `read-tree -m -u 旧树 新树` 只改变化的文件，检出里挡路的未提交改动原样保留并报出来。当前检出的提交记在
//! `<dir>/spec/<key>.head`。不用 `git worktree add`（会注册 worktree）也不用 `sparse-checkout`（会给用户仓库写
//! `extensions.worktreeConfig`）：用户仓库的配置、索引、目录与 `.git` 内部（git 自己的对象写入除外）都不碰。
//! 机制论证：`tests/e2e/third_party/git_spec_checkout.sh`。

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::nmk_git::{git, git_exit, git_input, git_raw};
use crate::nmk_trunk::{self, Advanced};
use crate::workflow::GSDV_SPEC_DIR;
use crate::workspace_repos::{Repo, repo_key};

/// gsdv 自管目录下放规格检出的子目录名：`<store>/nmk/<ws>/spec`。
pub const SPEC_SUBDIR: &str = "spec";
/// 私有索引文件后缀。
const INDEX_SUFFIX: &str = ".index";
/// 记录当前检出提交的文件后缀。
const HEAD_SUFFIX: &str = ".head";
/// 分支被别人推进时（CAS 失败）重试的次数。
const MAX_TRIES: usize = 4;
/// 树对象的 `ls-tree` 模式。
const TREE_MODE: &str = "040000";

/// 检出是 gsdv 的，不属于用户仓库的 sparse-checkout：用户仓库开着 `core.sparseCheckout`（cone 模式只要
/// 顶层文件和列出的目录）时，`read-tree -m -u` 会把规格检出里新加的 `ps/…` 标成 skip-worktree、不写文件，
/// 加载就看不到新 project（只看得到顶层 root.md）。以命令行级配置关掉它（优先于仓库配置）。
/// 机制论证：`tests/e2e/third_party/git_spec_checkout.sh`。
///
/// 例：`unsparse()` -> `GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.sparseCheckout GIT_CONFIG_VALUE_0=false`。
fn unsparse() -> [(&'static str, &'static Path); 3] {
    [
        ("GIT_CONFIG_COUNT", Path::new("1")),
        ("GIT_CONFIG_KEY_0", Path::new("core.sparseCheckout")),
        ("GIT_CONFIG_VALUE_0", Path::new("false")),
    ]
}

/// 串行化所有规格检出的 git 操作：同一份私有索引一次只能有一个写者（加载、spec 命令、编辑器提交）。
static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// 一个仓库的规格检出（只有路径；是否已建立看 [`Checkout::current`]）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    /// 代替仓库根的目录：`<dir>/spec/<key>`，加载树时它就是 `repo_root`（`spec_path` 的父目录）。
    pub root: PathBuf,
    /// 检出的工作树：`<root>/gsdv-spec`。
    pub work: PathBuf,
    /// 私有索引：`<dir>/spec/<key>.index`。
    index: PathBuf,
    /// 当前检出的提交：`<dir>/spec/<key>.head`。
    head: PathBuf,
}

/// [`sync`] 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Synced {
    /// 检出在这个提交上（规格分支头）。
    Ready(String),
    /// 规格分支还不存在（仓库没有提交，或本地没有这个分支）。
    NoBranch,
    /// 规格分支上没有 `gsdv-spec/`。
    NoSpec,
    /// 检出里的未提交改动挡住了这些路径；检出原样留在旧提交上。
    Blocked(Vec<String>),
}

impl Checkout {
    /// 某个仓库在工作区自管目录 `dir`（`nmk_worktree::workspace_dir`）下的规格检出路径。
    ///
    /// 例：`(<store>/nmk/3f2a…, Repo{name: "a", rel: "svc/a"})` -> root `<store>/nmk/3f2a…/spec/a-1a2b3c4d`。
    pub fn of(dir: &Path, repo: &Repo) -> Self {
        let base = dir.join(SPEC_SUBDIR);
        let key = repo_key(&repo.name, &repo.rel);
        let root = base.join(&key);
        Self {
            work: root.join(GSDV_SPEC_DIR),
            root,
            index: base.join(format!("{key}{INDEX_SUFFIX}")),
            head: base.join(format!("{key}{HEAD_SUFFIX}")),
        }
    }

    /// 检出当前所在的提交；还没建立时 None。例：建好之后 -> `Some("3f2a…")`。
    pub async fn current(&self) -> Option<String> {
        let text = tokio::fs::read_to_string(&self.head).await.ok()?;
        let commit = text.trim();
        (!commit.is_empty()).then(|| commit.to_owned())
    }

    /// 是否装着这个路径（文档是否在这份检出里）。例：`<root>/gsdv-spec/ps/x/root.md` -> true。
    pub fn contains(&self, path: &Path) -> bool {
        path.starts_with(&self.work)
    }

    /// 以私有索引和检出工作树跑 git 时的环境（不带用户仓库的 sparse-checkout，见 [`unsparse`]）。
    fn env(&self) -> [(&'static str, &Path); 5] {
        let [count, key, value] = unsparse();
        [
            ("GIT_INDEX_FILE", self.index.as_path()),
            ("GIT_WORK_TREE", self.work.as_path()),
            count,
            key,
            value,
        ]
    }

    /// 只带私有索引的环境（不需要工作树的 plumbing）。
    fn index_env(&self) -> [(&'static str, &Path); 4] {
        let [count, key, value] = unsparse();
        [("GIT_INDEX_FILE", self.index.as_path()), count, key, value]
    }
}

/// 把仓库的规格检出同步到 `branch` 的头。
///
/// 适用场景：加载规格树前、spec 命令提交后。检出没有建立时首建；有未提交改动挡住变化的文件时不覆盖，返回
/// `Blocked`。例：`main` 前进一个改了 `ps/x/root.md` 的提交 -> 只重写这个文件，`Ready(新头)`。
pub async fn sync(repo: &Path, checkout: &Checkout, branch: &str) -> Result<Synced> {
    let _guard = LOCK.lock().await;
    sync_locked(repo, checkout, branch).await
}

/// [`sync`] 的本体（调用方已持有 [`LOCK`]）。
async fn sync_locked(repo: &Path, checkout: &Checkout, branch: &str) -> Result<Synced> {
    let Some(head) = nmk_trunk::branch_head(repo, branch).await? else {
        return Ok(Synced::NoBranch);
    };
    let Some(tree) = spec_tree(repo, &head).await? else {
        return Ok(Synced::NoSpec);
    };
    let current = checkout.current().await;
    let built = tokio::fs::try_exists(&checkout.index)
        .await
        .unwrap_or(false)
        && tokio::fs::try_exists(&checkout.work).await.unwrap_or(false);
    match current.filter(|_| built) {
        Some(current) if current == head => {
            unskip(repo, checkout).await?;
            Ok(Synced::Ready(head))
        }
        Some(current) => {
            let Some(old) = spec_tree(repo, &current).await? else {
                bail!(
                    "规格检出记录的提交 {current} 已不可读：移走 {} 后重试",
                    checkout.root.display()
                );
            };
            // 过期的 stat 信息会让没改的文件看起来改过；退出码 1 只表示「有改动」。
            let _ = git_exit(repo, &["update-index", "-q", "--refresh"], &checkout.env()).await?;
            let (ok, _, err) = git_exit(
                repo,
                &["read-tree", "-m", "-u", &old, &tree],
                &checkout.env(),
            )
            .await?;
            if !ok {
                let paths = refused_paths(&err);
                if paths.is_empty() {
                    bail!("git read-tree -m -u {old} {tree}: {err}");
                }
                return Ok(Synced::Blocked(paths));
            }
            unskip(repo, checkout).await?;
            write_head(checkout, &head).await?;
            Ok(Synced::Ready(head))
        }
        None => {
            build(repo, checkout, &tree).await?;
            write_head(checkout, &head).await?;
            Ok(Synced::Ready(head))
        }
    }
}

/// 把私有索引里带 skip-worktree 的条目（早先在用户 sparse-checkout 下同步时被跳过、文件没写出来）恢复成
/// 普通条目并写出文件；没有时只花一次 `ls-files`。
///
/// 适用场景：每次同步到分支头之后，让以前被跳过的检出自愈。例：`S ps/wehg.ops/root.md` -> 写出该文件，标记清除。
async fn unskip(repo: &Path, checkout: &Checkout) -> Result<()> {
    let listed = git_raw(repo, &["ls-files", "-t", "-z"], &checkout.env()).await?;
    let skipped: Vec<u8> = listed
        .split(|byte| *byte == 0)
        .filter_map(|entry| entry.strip_prefix(b"S "))
        .flat_map(|path| path.iter().copied().chain([0]))
        .collect();
    if skipped.is_empty() {
        return Ok(());
    }
    let unmark = ["update-index", "--no-skip-worktree", "-z", "--stdin"];
    git_input(repo, &unmark, &checkout.env(), skipped.clone()).await?;
    let write = ["checkout-index", "-f", "-z", "--stdin"];
    git_input(repo, &write, &checkout.env(), skipped).await?;
    Ok(())
}

/// 首建检出：工作树不存在或为空时才建，里面已有文件（状态丢失）时报错，不覆盖。
///
/// 例：全新的 `<dir>/spec/a-1a2b3c4d` -> 写出 `gsdv-spec/` 的全部文件。
async fn build(repo: &Path, checkout: &Checkout, tree: &str) -> Result<()> {
    if let Ok(mut entries) = tokio::fs::read_dir(&checkout.work).await
        && entries.next_entry().await?.is_some()
    {
        bail!(
            "规格检出 {} 已有文件但没有检出记录：移走它后重试（gsdv 不覆盖未知改动）",
            checkout.work.display()
        );
    }
    tokio::fs::create_dir_all(&checkout.work)
        .await
        .with_context(|| format!("create {}", checkout.work.display()))?;
    git(repo, &["read-tree", tree], &checkout.index_env()).await?;
    git(repo, &["checkout-index", "-a", "-f"], &checkout.env()).await?;
    Ok(())
}

/// 原子写入检出记录。例：`write_head(c, "3f2a…")` -> `<key>.head` 内容为 `3f2a…\n`。
async fn write_head(checkout: &Checkout, commit: &str) -> Result<()> {
    let temp = checkout
        .head
        .with_extension(format!("head.{:016x}", rand::random::<u64>()));
    tokio::fs::write(&temp, format!("{commit}\n")).await?;
    if let Err(error) = tokio::fs::rename(&temp, &checkout.head).await {
        let _ = tokio::fs::remove_file(&temp).await;
        return Err(error.into());
    }
    Ok(())
}

/// 提交里 `gsdv-spec/` 子树的对象名；没有（或它不是目录）时 None。例：`("3f2a…")` -> `Some("9c03…")`。
async fn spec_tree(repo: &Path, commit: &str) -> Result<Option<String>> {
    // `<提交>:<路径>^{tree}` 会把 `^{tree}` 当成路径的一部分：改用 ls-tree 读这一项。
    let listed = git_raw(repo, &["ls-tree", "-z", commit, "--", GSDV_SPEC_DIR], &[]).await?;
    let entry = listed.split(|byte| *byte == 0).next().unwrap_or_default();
    let entry = String::from_utf8_lossy(entry);
    let Some((meta, _name)) = entry.split_once('\t') else {
        return Ok(None);
    };
    let mut fields = meta.split(' ');
    let (_mode, kind, object) = (fields.next(), fields.next(), fields.next());
    Ok(match (kind, object) {
        (Some("tree"), Some(object)) => Some(object.to_owned()),
        _ => None,
    })
}

/// `read-tree -m -u` 拒绝覆盖的路径（取引号里的路径名）。
///
/// 例：`error: Entry 'ps/x/root.md' not uptodate. Cannot merge.` -> `["ps/x/root.md"]`；其他失败 -> `[]`。
fn refused_paths(err: &str) -> Vec<String> {
    let refused = ["not uptodate", "would be overwritten", "would be lost"]
        .iter()
        .any(|phrase| err.contains(phrase));
    if !refused {
        return Vec::new();
    }
    let mut paths = Vec::new();
    for line in err.lines() {
        if let Some((_, rest)) = line.split_once('\'')
            && let Some((path, _)) = rest.split_once('\'')
        {
            paths.push(path.to_owned());
        } else if let Some(path) = line.strip_prefix('\t') {
            // 列表写法："...would be overwritten by merge:\n\ta.md\n\tb.md"。
            paths.push(path.trim().to_owned());
        }
    }
    if paths.is_empty() {
        paths.push("(unnamed)".into());
    }
    paths.sort();
    paths.dedup();
    paths
}

/// 检出相对私有索引的未提交改动（改动、删除与未跟踪文件，尊重 `.gitignore` 并排除 workflow sidecar），路径相对 `gsdv-spec/`。
///
/// 适用场景：N 一轮结束后的审计。例：N 直接改了 `ps/x/root.md` -> `["ps/x/root.md"]`。
pub async fn dirty(repo: &Path, checkout: &Checkout) -> Result<Vec<String>> {
    let _guard = LOCK.lock().await;
    let _ = git_exit(repo, &["update-index", "-q", "--refresh"], &checkout.env()).await?;
    let changed = git_raw(repo, &["diff-files", "--name-only", "-z"], &checkout.env()).await?;
    // sidecar 的忽略规则由 gsdv 自己带上，不依赖仓库里的 `.gitignore`（O-12）。
    let mut args = vec!["ls-files", "--others", "--exclude-standard", "-z"];
    let excludes: Vec<String> = crate::workflow::WORKFLOW_SIDECAR_PATTERNS
        .iter()
        .map(|pattern| format!("--exclude={pattern}"))
        .collect();
    args.extend(excludes.iter().map(String::as_str));
    let untracked = git_raw(repo, &args, &checkout.env()).await?;
    let mut paths: Vec<String> = changed
        .split(|byte| *byte == 0)
        .chain(untracked.split(|byte| *byte == 0))
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect();
    paths.sort();
    paths.dedup();
    Ok(paths)
}

/// 把检出里一个已跟踪文件恢复成检出提交里的内容（私有索引与检出提交一致）。
///
/// 适用场景：审计撤回 N 绕过 spec 命令的直接写入。例：`"ps/x/root.md"` -> 文件回到规格分支上的字节。
pub async fn restore(repo: &Path, checkout: &Checkout, path: &str) -> Result<()> {
    let _guard = LOCK.lock().await;
    git(repo, &["checkout-index", "-f", "--", path], &checkout.env()).await?;
    Ok(())
}

/// 检出提交里一个文件的字节。例：`("ps/x/root.md")` -> 规格分支上的内容。
pub async fn committed(repo: &Path, checkout: &Checkout, path: &str) -> Result<Vec<u8>> {
    let head = checkout.current().await.context("规格检出还没有建立")?;
    git_raw(
        repo,
        &["show", &format!("{head}:{GSDV_SPEC_DIR}/{path}")],
        &[],
    )
    .await
}

/// 以用户身份把检出里的全部改动提交到规格分支：私有索引上 `add -A` -> `write-tree` -> 嫁接回完整根树 ->
/// `commit-tree` -> `nmk_trunk::advance`。没有改动时 `Ok(None)`。
///
/// 适用场景：GUI / TUI 编辑器在 NMK 工作区保存或增删改 project / task / step 之后（唯一入口）。分支被别人推进时先把
/// 检出同步过去再重试；失败时私有索引退回检出提交，改动留在检出里，下次提交一起带上。
/// 例：编辑器改了 `ps/x/root.md` -> `Ok(Some(新提交))`，`main` 前进一格，检出记录随之更新。
pub async fn commit_checkout(
    repo: &Path,
    checkout: &Checkout,
    branch: &str,
    message: &str,
) -> Result<Option<String>> {
    let _guard = LOCK.lock().await;
    for _ in 0..MAX_TRIES {
        let Some(old) = nmk_trunk::branch_head(repo, branch).await? else {
            bail!("规格分支 {branch} 不存在");
        };
        if checkout.current().await.as_deref() != Some(old.as_str()) {
            match sync_locked(repo, checkout, branch).await? {
                Synced::Ready(_) => {}
                Synced::Blocked(paths) => bail!(
                    "规格分支 {branch} 已前进，与检出里的未提交改动冲突：{}",
                    paths.join(", ")
                ),
                Synced::NoBranch => bail!("规格分支 {branch} 不存在"),
                Synced::NoSpec => bail!("规格分支 {branch} 上已没有 {GSDV_SPEC_DIR}/"),
            }
        }
        let Some(old_tree) = spec_tree(repo, &old).await? else {
            bail!("规格分支 {branch} 上没有 {GSDV_SPEC_DIR}/");
        };
        git(repo, &["add", "-A"], &checkout.env()).await?;
        let staged = async {
            let sub = git(repo, &["write-tree"], &checkout.index_env()).await?;
            if sub == old_tree {
                return Ok(None);
            }
            let root = graft(repo, &old, &sub).await?;
            let new = git(
                repo,
                &["commit-tree", &root, "-p", &old, "-m", message],
                &[],
            )
            .await?;
            Ok::<_, anyhow::Error>(Some(new))
        }
        .await;
        let new = match staged {
            Ok(Some(new)) => new,
            Ok(None) => return Ok(None),
            Err(error) => {
                reset_index(repo, checkout, &old_tree).await;
                return Err(error);
            }
        };
        let outcome = nmk_trunk::advance(repo, branch, &old, &new).await;
        match outcome {
            Ok(Advanced::Done) => {
                write_head(checkout, &new).await?;
                return Ok(Some(new));
            }
            Ok(Advanced::Moved(_)) => {
                reset_index(repo, checkout, &old_tree).await;
                continue;
            }
            Ok(Advanced::Overlap {
                checkout: holder,
                paths,
            }) => {
                reset_index(repo, checkout, &old_tree).await;
                bail!(
                    "{} 里的未提交改动挡住了 {branch} 的更新：{}",
                    holder.display(),
                    paths.join(", ")
                );
            }
            Err(error) => {
                reset_index(repo, checkout, &old_tree).await;
                return Err(error);
            }
        }
    }
    bail!("规格分支 {branch} 一直在前进，提交没有完成")
}

/// 私有索引退回检出提交的 `gsdv-spec` 树（只动索引，检出里的文件不变）。
///
/// 例：提交失败后 -> 改动重新变成未暂存，下次 `commit_checkout` 会再带上。
async fn reset_index(repo: &Path, checkout: &Checkout, tree: &str) {
    if let Err(error) = git(repo, &["read-tree", tree], &checkout.index_env()).await {
        log::warn!(
            "spec checkout index reset failed for {}: {error:#}",
            checkout.root.display()
        );
    }
}

/// 把新的 `gsdv-spec` 子树嫁接到 `commit` 的根树里（其余路径不变），返回新根树。
///
/// 例：`("3f2a…", "9c03…")` -> 根树里 `gsdv-spec` 指向 `9c03…`、`src/` 等原样。
async fn graft(repo: &Path, commit: &str, sub: &str) -> Result<String> {
    let listed = git_raw(repo, &["ls-tree", "-z", commit], &[]).await?;
    let mut input = Vec::new();
    let mut replaced = false;
    for entry in listed
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        let name = entry
            .iter()
            .position(|byte| *byte == b'\t')
            .map(|at| &entry[at + 1..]);
        if name == Some(GSDV_SPEC_DIR.as_bytes()) {
            input.extend_from_slice(format!("{TREE_MODE} tree {sub}\t{GSDV_SPEC_DIR}").as_bytes());
            replaced = true;
        } else {
            input.extend_from_slice(entry);
        }
        input.push(0);
    }
    if !replaced {
        input.extend_from_slice(format!("{TREE_MODE} tree {sub}\t{GSDV_SPEC_DIR}").as_bytes());
        input.push(0);
    }
    git_input(repo, &["mktree", "-z"], &[], input).await
}

/// 不碰任何工作树与用户索引，从 `old` 做一个改多个文件的提交（临时索引放在系统临时目录）。
///
/// 适用场景：spec 命令新建 project / task / 仓库首份 root.md（多路径），`spec drop` 删除 task /
/// project（`removed`）。路径相对仓库根。
/// 例：`(old, [("gsdv-spec/ps/a1b2.p/root.md", b"…")], [], "spec: add project")` -> 新提交。
pub async fn commit_files(
    repo: &Path,
    old: &str,
    files: &[(String, Vec<u8>)],
    removed: &[String],
    message: &str,
) -> Result<String> {
    let index =
        std::env::temp_dir().join(format!("gsdv-spec-{:032x}.index", rand::random::<u128>()));
    let env = [("GIT_INDEX_FILE", index.as_path())];
    let result = async {
        git(repo, &["read-tree", old], &env).await?;
        for (path, text) in files {
            let blob =
                git_input(repo, &["hash-object", "-w", "--stdin"], &[], text.clone()).await?;
            git(
                repo,
                &[
                    "update-index",
                    "--add",
                    "--cacheinfo",
                    &format!("100644,{blob},{path}"),
                ],
                &env,
            )
            .await?;
        }
        for path in removed {
            git(repo, &["update-index", "--force-remove", "--", path], &env).await?;
        }
        let tree = git(repo, &["write-tree"], &env).await?;
        git(repo, &["commit-tree", &tree, "-p", old, "-m", message], &[]).await
    }
    .await;
    let _ = tokio::fs::remove_file(&index).await;
    result
}

/// Files whose change means a repository's spec branch may have moved outside gsdv: the
/// loose ref of `branch` and `packed-refs` in the repository's common git dir (a linked
/// worktree's `.git` file is followed). The explicit file checks stat them, so a user commit
/// on the spec branch reloads the tree and with it the checkout; nothing watches or polls.
///
/// Example: (/w/svc/a, "main") -> [/w/svc/a/.git/refs/heads/main, /w/svc/a/.git/packed-refs].
pub fn branch_ref_files(repo: &Path, branch: &str) -> Vec<PathBuf> {
    let marker = repo.join(".git");
    let git_dir = if marker.is_dir() {
        marker
    } else {
        let Ok(text) = std::fs::read_to_string(&marker) else {
            return Vec::new();
        };
        let Some(dir) = text
            .lines()
            .find_map(|line| line.trim().strip_prefix("gitdir:"))
            .map(|dir| repo.join(dir.trim()))
        else {
            return Vec::new();
        };
        // A linked worktree keeps branch refs in the common dir it names.
        match std::fs::read_to_string(dir.join("commondir")) {
            Ok(common) => dir.join(common.trim()),
            Err(_) => dir,
        }
    };
    vec![
        git_dir.join("refs").join("heads").join(branch),
        git_dir.join("packed-refs"),
    ]
}
