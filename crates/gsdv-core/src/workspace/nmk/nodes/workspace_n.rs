//! Launch text of the workspace N (multi-repo 2.12): its rules section of n.md and the
//! repository list it works from.
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_model::NmkRequirement;
use crate::workspace_repos::Repos;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

/// Heading of the workspace N's section in n.md.
const SECTION: &str = "## 工作区 N";

/// The workspace N's rules: the 「工作区 N」 section of n.md (up to the next `## `), or the whole
/// file if the section is missing. Example: -> "## 工作区 N\n你没有文档…".
pub(super) fn rules() -> &'static str {
    let all = crate::nmk_model::NmkRole::N.rules();
    let Some(start) = all.find(SECTION) else {
        return all;
    };
    let rest = &all[start..];
    let end = rest[SECTION.len()..]
        .find("\n## ")
        .map_or(rest.len(), |at| at + SECTION.len() + 1);
    &rest[..end]
}

/// What the workspace N is told about the workspace: no own document, the repositories (name,
/// path, spec or not, default branch, name collisions) and how to read the reference graph.
/// Example: two repos, one without spec ->
/// "- zettos-task · svc/zettos-task · 无 spec（用 spec init 建首份 root.md） · 默认分支 main".
pub(super) fn context(
    requirements: &[NmkRequirement],
    repos: Option<&Repos>,
    branches: &BTreeMap<PathBuf, String>,
) -> String {
    let mut text = String::from(
        "You are the workspace N (scope workspace). You have no document of your own: create nodes in the repositories, then `\"${GSDV_BIN:-gsdv}\" nmk handoff NODE TEXT` them to their N.\n仓库清单（名字 · 相对路径 · spec · 默认分支）：\n",
    );
    let list = repos.map(|repos| repos.list.as_slice()).unwrap_or_default();
    if list.is_empty() {
        text.push_str("- （没有发现 git 仓库）\n");
    }
    for repo in list {
        let spec = requirements
            .iter()
            .any(|node| node.kind == WorkflowAgentTargetKind::Repo && node.repo == repo.rel);
        let branch = match branches.get(&repo.rel) {
            Some(branch) => format!("默认分支 {branch}"),
            None => format!(
                "未定默认分支（`spec edit {}` 给 root.md 加一行 `目标分支：<分支>`，提交直接进该分支；或 spec init 时写进首份 root.md）",
                repo.name
            ),
        };
        let _ = writeln!(
            text,
            "- {} · {} · {} · {branch}",
            repo.name,
            shown(&repo.rel),
            if spec {
                "有 spec"
            } else {
                "无 spec（用 spec init 建首份 root.md）"
            }
        );
    }
    for (name, paths) in repos.iter().flat_map(|repos| &repos.collisions) {
        let paths: Vec<String> = paths.iter().map(|rel| shown(rel)).collect();
        let _ = writeln!(
            text,
            "重名：{name} -> {}（按名引用它们会失败；只能改目录名）",
            paths.join("、")
        );
    }
    text.push_str(
        "关系图：`\"${GSDV_BIN:-gsdv}\" spec graph`（JSON），`\"${GSDV_BIN:-gsdv}\" spec graph --format g6`（可放进 ```g6 块或 Live Panel）。每次改完引用看一次：成环与竞争（入度 > 1）。\n\n",
    );
    text
}

/// A repository path as listed, the workspace itself as `.`. Example: "" -> ".".
fn shown(rel: &std::path::Path) -> String {
    if rel.as_os_str().is_empty() {
        ".".to_owned()
    } else {
        rel.display().to_string()
    }
}
