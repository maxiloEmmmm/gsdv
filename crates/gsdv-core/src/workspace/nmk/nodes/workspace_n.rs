//! Launch context of an N: who it is (the workspace N, or an intent's N with its documents),
//! and the repository list it writes in.
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_model::NmkRequirement;
use crate::workspace_repos::Repos;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

/// Documents an N's launch context lists by name; the rest are counted, e.g. 300 -> 40 + "另有 260 份".
const OWNED_LISTED: usize = 40;

/// What an N is told about itself and the workspace: `who` (its role line), the documents it
/// owns (path · graph ID), the repositories (name, path, spec or not, default branch, name
/// collisions) and how to read the reference graph.
/// Example: ("You are the N of intent x…", [step a1b2c3], two repos) ->
/// "You are the N of intent x…\n你的文档（路径 · ID）：\n- shop / 导出 / 按钮 · shop#p1/t1/a1b2c3\n仓库清单…".
pub(super) fn context(
    who: &str,
    owned: &[&NmkRequirement],
    requirements: &[NmkRequirement],
    repos: Option<&Repos>,
    branches: &BTreeMap<PathBuf, String>,
) -> String {
    let mut text = format!("{who}\n你的文档（路径 · ID）：\n");
    if owned.is_empty() {
        text.push_str("- （还没有）\n");
    }
    // The prompt is one launch argument (Linux caps one at 128 KiB): a workspace N may own
    // hundreds of documents, so only the first ones are listed; the graph has them all.
    for node in owned.iter().take(OWNED_LISTED) {
        let _ = writeln!(text, "- {} · {}", node.path, node.spec_id);
    }
    if owned.len() > OWNED_LISTED {
        let _ = writeln!(
            text,
            "- ……另有 {} 份，全部见 `\"${{GSDV_BIN:-gsdv}}\" spec graph`",
            owned.len() - OWNED_LISTED
        );
    }
    text.push_str("仓库清单（名字 · 相对路径 · spec · 默认分支）：\n");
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
                "未定默认分支（用户定了分支后 `\"${{GSDV_BIN:-gsdv}}\" nmk branch {} <分支>`，之后才能写它的规格）",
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
