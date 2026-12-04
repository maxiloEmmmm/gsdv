//! K 画像的后台取数：各份工作改过的文件（git）、step 正文提到的路径、worktree 落后与缓存。
//! 只在后台任务里调用；结果交给 `nmk_profile::assemble`。
use super::nmk_git::{git, git_raw};
use super::nmk_profile::{Facts, FileSource, Input};
use std::collections::BTreeSet;
use std::path::Path;

/// 读出画像需要的全部事实；单项失败只让那一项缺省，不让整张画像失败。
/// Example: c80/k3 已合入 -> files[(c80,k3)] = {src/a.rs}；k3 worktree 落后 2、缓存已预热。
pub(crate) async fn collect(input: &Input) -> Facts {
    let mut facts = Facts::default();
    for work in &input.works {
        let Some(source) = &work.source else {
            continue;
        };
        let files = match (source, &input.repo) {
            (FileSource::Listed(files), _) => files.iter().cloned().collect(),
            (FileSource::Commits { base, head }, Some(repo)) => {
                let base = match base {
                    Some(base) => Some(base.clone()),
                    None => merge_base(repo, &input.trunk, head).await,
                };
                match base {
                    Some(base) => changed_between(repo, &base, head).await,
                    None => BTreeSet::new(),
                }
            }
            (FileSource::Tree { path }, _) => changed_in_tree(path, &input.trunk).await,
            (FileSource::Commits { .. }, None) => BTreeSet::new(),
        };
        if !files.is_empty() {
            facts
                .files
                .insert((work.change.clone(), work.worker.clone()), files);
        }
    }
    if let Some((document, step)) = &input.step_doc
        && let Ok(text) = tokio::fs::read_to_string(document).await
        && let Some(body) = step_body(&text, step)
    {
        facts.step_paths = existing_paths(body, &input.workspace, input.repo.as_deref()).await;
    }
    for worker in &input.workers {
        let Some((path, base)) = &worker.tree else {
            continue;
        };
        let behind = behind(path, base, &input.trunk).await;
        let warm = match &worker.build {
            Some(build) => non_empty_dir(build).await,
            None => false,
        };
        // worktree 目录被手动删掉时按“没有”算：落后算不出、缓存视为未预热。
        let behind = if path.exists() { behind } else { None };
        facts.trees.insert(worker.id.clone(), (behind, warm));
    }
    facts
}

/// Count cases implemented by the local Catalog of the exact current trunk source tree.
pub(crate) async fn case_status(input: &Input) -> Option<super::nmk_profile::CaseStatus> {
    let (document, step) = input.step_doc.as_ref()?;
    let repo = input.repo.as_ref()?;
    let base = super::nmk_worktree::workspace_dir(&input.workspace)?;
    let relative = document.strip_prefix(repo).ok()?.to_str()?;
    let tree = git(
        repo,
        &["rev-parse", &format!("{}^{{tree}}", input.trunk)],
        &[],
    )
    .await
    .ok()?;
    let catalog = super::nmk_runs::cached_catalog(&base, &tree).await?;
    let suites = catalog.select(step).ok()?;
    let document = git_raw(repo, &["show", &format!("{}:{relative}", input.trunk)], &[])
        .await
        .ok()?;
    let cases = super::nmk_spec::cases(std::str::from_utf8(&document).ok()?, step).ok()?;
    let implemented = cases
        .iter()
        .filter(|case| {
            let kind = if case.target.is_some() {
                "benchmark"
            } else {
                "business"
            };
            suites
                .iter()
                .any(|suite| suite.kind == kind && suite.features.contains(&case.feature))
        })
        .count();
    Some(super::nmk_profile::CaseStatus {
        implemented,
        total: cases.len(),
    })
}

/// 把 `git … -z` 的输出拆成路径集合。Example: b"a\0b/c\0" -> {a, b/c}。
fn split_z(bytes: &[u8]) -> BTreeSet<String> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect()
}

/// 找到主干与交付头的最近共同祖先。Example: (main, nmk/c4) -> Some(commit)。
async fn merge_base(repo: &Path, trunk: &str, head: &str) -> Option<String> {
    git(repo, &["merge-base", trunk, head], &[]).await.ok()
}

/// 两个提交之间改过的文件。Example: (S1, H) -> {src/a.rs}；提交不存在 -> 空。
async fn changed_between(repo: &Path, base: &str, head: &str) -> BTreeSet<String> {
    git_raw(repo, &["diff", "--name-only", "-z", base, head], &[])
        .await
        .map(|out| split_z(&out))
        .unwrap_or_default()
}

/// worktree 相对起点的改动（已暂存、未暂存、未跟踪）。Example: 改了 a.rs、新建 b.rs -> {a.rs, b.rs}。
async fn changed_in_tree(path: &Path, trunk: &str) -> BTreeSet<String> {
    let Some(base) = merge_base(path, trunk, "HEAD").await else {
        return BTreeSet::new();
    };
    let mut files = git_raw(path, &["diff", "--name-only", "-z", &base], &[])
        .await
        .map(|out| split_z(&out))
        .unwrap_or_default();
    files.extend(
        git_raw(
            path,
            &["ls-files", "-z", "--others", "--exclude-standard"],
            &[],
        )
        .await
        .map(|out| split_z(&out))
        .unwrap_or_default(),
    );
    files
}

/// `base` 落后 `trunk` 几个提交。Example: 主干又多了 2 个提交 -> Some(2)；ref 不存在 -> None。
async fn behind(repo: &Path, base: &str, trunk: &str) -> Option<u64> {
    let range = format!("{base}..{trunk}");
    git(repo, &["rev-list", "--count", &range], &[])
        .await
        .ok()?
        .parse()
        .ok()
}

/// 目录存在且非空。Example: 预热过的构建缓存 -> true。
async fn non_empty_dir(dir: &Path) -> bool {
    match tokio::fs::read_dir(dir).await {
        Ok(mut entries) => entries.next_entry().await.ok().flatten().is_some(),
        Err(_) => false,
    }
}

/// task 文档里一个 step 的正文：标题行之后到下一个二级标题为止。
/// Example: "## [ ]aaaaaa 标题\n正文\n## [x]bbbbbb 下一个" + "aaaaaa" -> Some("正文\n")。
pub(crate) fn step_body<'a>(text: &'a str, step: &str) -> Option<&'a str> {
    let mut start = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let heading = line.starts_with("## ");
        if let Some(begin) = start
            && heading
        {
            return Some(&text[begin..offset]);
        }
        if heading && start.is_none() {
            let rest = line[3..].trim_start();
            let id = rest
                .strip_prefix("[ ]")
                .or_else(|| rest.strip_prefix("[x]"))
                .or_else(|| rest.strip_prefix("[X]"));
            if id.is_some_and(|id| id.starts_with(step)) {
                start = Some(offset + line.len());
            }
        }
        offset += line.len();
    }
    start.map(|begin| &text[begin..])
}

/// 正文里像路径的片段：含 `/`、不是 URL，去掉包裹的标点。
/// Example: "改 `src/a.rs`（见 docs/x.md）" -> ["src/a.rs", "docs/x.md"]。
fn path_candidates(body: &str) -> Vec<&str> {
    body.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '`' | '('
                    | ')'
                    | '（'
                    | '）'
                    | '，'
                    | '、'
                    | '：'
                    | '；'
                    | '"'
                    | '\''
                    | '['
                    | ']'
                    | '<'
                    | '>'
                    | '|'
            )
    })
    .map(|token| {
        token.trim_matches(|c: char| matches!(c, '.' | ',' | ':' | ';' | '。' | '*' | '@'))
    })
    .filter(|token| token.contains('/') && !token.contains("://") && !token.starts_with('/'))
    .collect()
}

/// step 正文里提到、且在 workspace 或仓库里存在的路径，统一成相对仓库根。
/// 目录以 `/` 结尾，匹配它下面的全部文件。
/// Example: workspace=/r/app、正文写 src/a.rs 和 src/t -> {"app/src/a.rs", "app/src/t/"}。
async fn existing_paths(body: &str, workspace: &Path, repo: Option<&Path>) -> BTreeSet<String> {
    let prefix = repo
        .and_then(|repo| workspace.strip_prefix(repo).ok())
        .map(|sub| sub.to_string_lossy().into_owned())
        .filter(|sub| !sub.is_empty());
    let mut paths = BTreeSet::new();
    for token in path_candidates(body) {
        let token = token.trim_end_matches('/');
        let in_workspace = tokio::fs::metadata(workspace.join(token)).await.ok();
        let (relative, meta) = match (&prefix, in_workspace) {
            (Some(prefix), Some(meta)) => (format!("{prefix}/{token}"), meta),
            (None, Some(meta)) => (token.to_owned(), meta),
            (_, None) => match repo {
                Some(repo) => match tokio::fs::metadata(repo.join(token)).await {
                    Ok(meta) => (token.to_owned(), meta),
                    Err(_) => continue,
                },
                None => continue,
            },
        };
        let marker = if meta.is_dir() { "/" } else { "" };
        paths.insert(format!("{relative}{marker}"));
    }
    paths
}
