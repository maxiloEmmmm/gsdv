//! The role prompt an NMK agent launches with, passed inline as developer instructions: who it
//! is, for a document's N which document, and where its rules are. The rules themselves come from
//! `gsdv nmk rules`, so a resumed session always reads the current ones.
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_ledger::AgentRole;
use crate::nmk_model::NmkRequirement;
use std::path::Path;

/// The prompt of agent `id`; `about` names the document of a document's N ([`about`]). Example:
/// ("m1", M, "billing", "Main", None) -> "你是 gsdv NMK 的 M：m1「billing」，属于 NS「Main」。… 每次启动后
/// 先跑一次 `"${GSDV_BIN:-gsdv}" nmk rules` …".
pub(super) fn role_prompt(
    id: &str,
    role: AgentRole,
    label: &str,
    ns: &str,
    about: Option<&str>,
) -> String {
    let who = match role {
        AgentRole::Main => format!("你是 gsdv NMK 中 NS「{ns}」的主对话（ID {id}）。"),
        AgentRole::N => format!(
            "你是 gsdv NMK 的 N：{id}「{label}」，属于 NS「{ns}」。{}",
            about.unwrap_or_default()
        ),
        AgentRole::M => format!(
            "你是 gsdv NMK 的 M：{id}「{label}」，属于 NS「{ns}」。你派出的 subagent 是 K，K 的每条命令都写成 `\"${{GSDV_BIN:-gsdv}}\" nmk --as kNN …`。"
        ),
    };
    format!(
        "{who}\ngsdv 的命令一律写成 `\"${{GSDV_BIN:-gsdv}}\" nmk …`。每次启动后先跑一次 `\"${{GSDV_BIN:-gsdv}}\" nmk rules` 读你的角色规则，以它为准，再做别的；之后的轮次不用重读。拿不准自己是谁时跑 `\"${{GSDV_BIN:-gsdv}}\" nmk whoami`。"
    )
}

/// Which document a document's N is for: its level, ID, title and file, then the files above it to
/// read first, from the top. Example: task shop#p1/t1 -> "你是这份 task 文档的 N：shop#p1/t1「导出」，
/// 文件 /w/gsdv-spec/ps/p1.app/t1.task-导出.md（只读，用 `spec` 改）。先从上到下读它上面的文档：
/// 1. 仓库：/w/gsdv-spec/a1b2.root.md；2. project：/w/gsdv-spec/ps/p1.app/root.md。"; step a1b2c3 in
/// it -> "你是这个 step 的 N：…", its task's introduction as the third; a repository with one project ->
/// "… 这个仓库只有一个 project：shop#p1「app」，文件 …"; one the loaded documents do not have -> "…
/// shop#p1/t1（现在的规格里没有它）。".
pub(super) fn about(node: &str, documents: &[NmkRequirement], workspace: &Path) -> String {
    use WorkflowAgentTargetKind as Kind;
    let Some(doc) = documents.iter().find(|doc| doc.spec_id == node) else {
        return format!("你是一份文档的 N：{node}（现在的规格里没有它）。");
    };
    let file = |doc: &NmkRequirement| workspace.join(&doc.document).display().to_string();
    let level = match doc.kind {
        Kind::Project => " project ",
        Kind::Task => " task ",
        _ => "仓库规格",
    };
    let own = match doc.kind {
        Kind::Step => {
            let id = node.rsplit('/').next().unwrap_or(node);
            format!(
                "你是这个 step 的 N：{node}「{}」，正文是文件 {} 里 `## [ ]{id}` 那一段（只读，用 `spec edit {node}` 改）。",
                doc.title(),
                file(doc)
            )
        }
        _ => format!(
            "你是这份{level}文档的 N：{node}「{}」，文件 {}（只读，用 `spec` 改）。",
            doc.title(),
            file(doc)
        ),
    };
    let only = crate::nmk_tree::lone_project(documents, &doc.id).map(|project| {
        format!(
            "这个仓库只有一个 project：{}「{}」，文件 {}；用户在界面上看到的仓库和它是一行，当成一份，两份文档都归你谈、归你写。",
            project.spec_id,
            project.title(),
            file(project)
        )
    });
    let above: Vec<String> = crate::nmk_model::above(doc, documents)
        .iter()
        .enumerate()
        .map(|(at, row)| match row.kind {
            Kind::Repo => format!("{}. 仓库：{}", at + 1, file(row)),
            Kind::Project => format!("{}. project：{}", at + 1, file(row)),
            _ => format!(
                "{}. task 的说明（第一个 step 之前那段）：{}",
                at + 1,
                file(row)
            ),
        })
        .collect();
    let above = match above.is_empty() {
        true => String::new(),
        false => format!("先从上到下读它上面的文档：{}。", above.join("；")),
    };
    format!("{own}{}{above}", only.unwrap_or_default())
}
