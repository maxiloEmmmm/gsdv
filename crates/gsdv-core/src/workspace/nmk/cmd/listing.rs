//! `unlist NODE|N…` / `relist NODE|N…`: the user no longer cares about rows of tab N of the caller's
//! NS, or wants them back ([`WorkspaceRuntime::nmk_set_listed`]). A main dialogue does it for its NS,
//! an N for its document and what is under it. Nothing but the lists changes.
use super::{Caller, Handled, Out, refuse};
use crate::nmk_ledger::{AgentRole, at_or_below};
use crate::workspace::nmk::WorkspaceRuntime;
use serde_json::json;

/// Run it on each item; one refused keeps none of the others back, all refused is a refusal.
/// Example: (c-main, ["shop-old", "n4", "shop"], false) with c3 open under shop -> "移除了
/// shop-old「shop-old」、n4「n4 · ui」：…\n没移除 shop：「shop」还有在途变更 c3：先说不做，再移除".
pub(super) fn run(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    items: Vec<String>,
    on: bool,
) -> Handled {
    let (mut done, mut refused) = (Vec::new(), Vec::new());
    for item in items {
        let set = key_of(rt, caller, &item).and_then(|key| {
            let by = Some(caller.agent.as_str());
            let name = rt.nmk_set_listed(caller.index, &caller.ns, &key, on, by)?;
            Ok((key, name))
        });
        match set {
            Ok(one) => done.push(one),
            Err(error) => refused.push((item, error)),
        }
    }
    let mut lines = Vec::new();
    if !done.is_empty() {
        let names: Vec<String> = done
            .iter()
            .map(|(key, name)| match name.starts_with(key.as_str()) {
                true => name.clone(),
                false => format!("{key}「{name}」"),
            })
            .collect();
        lines.push(match on {
            false => format!(
                "从 N 列表移除了 {}：仓库、文档、对话都没动，`relist` 能放回来，用户也可以勾上 N 标签的「显示已完成和已移除」自己放回",
                names.join("、")
            ),
            true => format!("放回 N 列表了：{}", names.join("、")),
        });
    }
    let word = if on { "没放回" } else { "没移除" };
    lines.extend(
        refused
            .iter()
            .map(|(item, error)| format!("{word} {item}：{error}")),
    );
    let text = lines.join("\n");
    if done.is_empty() {
        return Err(refuse(text));
    }
    let keys: Vec<&String> = done.iter().map(|(key, _)| key).collect();
    let refused: Vec<_> = refused
        .iter()
        .map(|(item, error)| json!({"item": item, "error": error}))
        .collect();
    Ok(Out {
        text,
        json: json!({"listed": on, "nodes": keys, "refused": refused}),
    })
}

/// The row an item names: a node as the other commands take it, or an N's ID, which stands for its
/// document. Example: "shop" -> "shop"; "n3" of shop#p1/t1 -> "shop#p1/t1"; "n4" without a document
/// -> "n4"; (n3, "shop") -> Err.
fn key_of(rt: &WorkspaceRuntime, caller: &Caller, item: &str) -> Result<String, String> {
    let ledger = rt.nmk_ledger(caller.index)?;
    let key = match ledger.agents.get(item) {
        // (An N whose document is gone is a row by itself.)
        Some(agent) => match &agent.node {
            Some(node) if rt.nmk_spec_node(caller.index, node).is_some() => node.clone(),
            _ => item.to_owned(),
        },
        None => rt.nmk_spec_target(caller.index, item)?.spec_id,
    };
    let own = ledger.agents.get(&caller.agent);
    let own = own.and_then(|agent| agent.node.as_deref());
    let its = key == caller.agent || own.is_some_and(|own| at_or_below(&key, own));
    match caller.role == AgentRole::N && !its {
        true => Err("不在你这份文档下面：请用户对主对话说，或者在那一行右键移除".to_owned()),
        false => Ok(key),
    }
}
