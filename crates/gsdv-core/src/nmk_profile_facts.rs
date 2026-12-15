//! K 画像的后台取数：各份工作改过的文件（git）、step 正文提到的路径、worktree 落后其车道分支的
//! 提交数。文件以（仓库, 路径）为键，写成工作区相对路径（`仓库相对路径/仓库内路径`，设计 3.10）。
//! 只在后台任务里调用；结果交给 `nmk_profile::assemble`。
use super::nmk_git::{git, git_raw};
use super::nmk_profile::{Facts, FileSource, Input};
use std::collections::BTreeSet;
use std::path::Path;

/// 读出画像需要的全部事实；单项失败只让那一项缺省，不让整张画像失败。
/// Example: c80/k3 已合入 -> files[(c80,k3)] = {src/a.rs}；k3 worktree 落后 2 个提交。
pub async fn collect(input: &Input) -> Facts {
    let mut facts = Facts::default();
    for work in &input.works {
        let Some(source) = &work.source else {
            continue;
        };
        let files: BTreeSet<String> = match source {
            FileSource::Listed(files) => files.iter().cloned().collect(),
            FileSource::Commits { head } => match merge_base(&work.repo, &work.trunk, head).await {
                Some(base) => changed_between(&work.repo, &base, head).await,
                None => BTreeSet::new(),
            },
            FileSource::Tree { path } => changed_in_tree(path, &work.trunk).await,
        };
        let files: BTreeSet<String> = files
            .into_iter()
            .map(|file| keyed(&work.prefix, &file))
            .collect();
        if !files.is_empty() {
            facts
                .files
                .insert((work.change.clone(), work.worker.clone()), files);
        }
    }
    if let Some((document, step)) = &input.step_doc
        && let Some(repo) = &input.repo
        && let Some(text) = spec_text(repo, &input.spec_branch, document).await
        && let Some(body) = super::nmk_spec::step_body(&text, step)
    {
        facts.step_paths = existing_paths(body, repo)
            .await
            .into_iter()
            .map(|path| keyed(&input.prefix, &path))
            .collect();
    }
    for worker in &input.workers {
        let Some((path, trunk)) = &worker.tree else {
            continue;
        };
        if let Some(count) = behind(path, "HEAD", trunk).await {
            facts.trees.insert(worker.id.clone(), count);
        }
    }
    facts
}

/// 仓库内路径加上仓库前缀，成为工作区相对的（仓库, 路径）键。
/// Example: ("svc/a", "src/x.rs") -> "svc/a/src/x.rs"；("", "src/x.rs") -> "src/x.rs"。
fn keyed(prefix: &Path, path: &str) -> String {
    if prefix.as_os_str().is_empty() {
        path.to_owned()
    } else {
        format!("{}/{path}", prefix.display())
    }
}

/// 规格分支上的文档文本；读不到时 None。Example: (repo, "main", gsdv-spec/t.md) -> Some(text)。
async fn spec_text(repo: &Path, branch: &str, document: &Path) -> Option<String> {
    let spec = format!("refs/heads/{branch}:{}", document.to_str()?);
    let raw = git_raw(repo, &["show", &spec], &[]).await.ok()?;
    String::from_utf8(raw).ok()
}

/// Count implemented cases: a 实测 case always (the K verifies it, no Suite), any other case
/// when the local Catalog of the exact current trunk source tree declares it. A step of only
/// 实测 cases needs no Catalog. Example: 3 实测 cases, no Catalog -> 3/3; 1 Suite case and no
/// Catalog -> None (unknown).
pub async fn case_status(input: &Input) -> Option<super::nmk_profile::CaseStatus> {
    let (document, step) = input.step_doc.as_ref()?;
    let repo = input.repo.as_ref()?;
    let document = spec_text(repo, &input.spec_branch, document).await?;
    let cases = super::nmk_spec::cases(&document, step).ok()?;
    // The same split as a Suite run: only these cases go through the Catalog.
    let suite_cases = super::nmk_contract::suite_cases(&cases);
    let mut implemented = cases.len() - suite_cases.len();
    if !suite_cases.is_empty() {
        let base = super::nmk_worktree::workspace_dir(&input.workspace)?;
        let tree = git(
            repo,
            &["rev-parse", &format!("{}^{{tree}}", input.trunk)],
            &[],
        )
        .await
        .ok()?;
        let catalog = super::nmk_runs::cached_catalog(&base, &tree).await?;
        let suites = catalog.select(&suite_cases).ok()?;
        implemented += suite_cases
            .iter()
            .filter(|case| suites.iter().any(|suite| suite.cases.contains(&case.name)))
            .count();
    }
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

/// step 正文里提到、且在 step 所在仓库里存在的路径（相对仓库根）。目录以 `/` 结尾，匹配它下面的全部文件。
/// Example: repo=/w/app、正文写 src/a.rs 和 src/t -> {"src/a.rs", "src/t/"}。
async fn existing_paths(body: &str, repo: &Path) -> BTreeSet<String> {
    let mut paths = BTreeSet::new();
    for token in path_candidates(body) {
        let token = token.trim_end_matches('/');
        let Ok(meta) = tokio::fs::metadata(repo.join(token)).await else {
            continue;
        };
        let marker = if meta.is_dir() { "/" } else { "" };
        paths.insert(format!("{token}{marker}"));
    }
    paths
}
