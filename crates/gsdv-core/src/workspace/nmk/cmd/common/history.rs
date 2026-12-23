//! `history [--before N]`: the caller's conversation before a new session replaced it (its CLI or
//! provider changed), as plain text. The record file is read on the blocking pool, never in the
//! drain.
use super::super::{Caller, Handled, Out, refuse};
use crate::nmk_ledger::Ledger;
use crate::nmk_transcript::{Page, page};
use serde_json::json;

/// The blocking read of `history` for `caller`. Example: m1 after Claude -> Codex -> a job giving
/// the end of its Claude conversation; `--as k13` -> of k13's; none known -> a job giving "没有
/// m1 的上一段对话 …".
pub(super) fn job(
    ledger: &Ledger,
    caller: &Caller,
    before: Option<u64>,
) -> Box<dyn FnOnce() -> Handled + Send> {
    let who = caller.name();
    let agent = ledger.agents.get(&caller.agent);
    let former = agent.and_then(|agent| match &caller.k {
        Some(k) => agent.former_ks.get(k),
        None => agent.former.as_ref(),
    });
    let Some(former) = former.cloned() else {
        let text = format!("没有 {who} 的上一段对话：换供应商或换 CLI 开了新会话之后才有。");
        return Box::new(move || {
            Ok(Out {
                json: json!({"entries": [], "before": null}),
                text,
            })
        });
    };
    let k = caller.k.clone();
    Box::new(move || {
        let page = page(&former, k.as_deref(), before).map_err(refuse)?;
        let flag = k.as_ref().map_or(String::new(), |k| format!("--as {k} "));
        let mut text = format!(
            "{who} 的上一段对话（{}），从旧到新；{}",
            former.cli,
            older(&page, &flag)
        );
        for entry in &page.entries {
            text.push('\n');
            text.push_str(entry);
        }
        Ok(Out {
            text,
            json: json!({"entries": page.entries, "before": page.before}),
        })
    })
}

/// How to read further back. Example: ({before: Some(73112)}, "--as k13 ") -> "更早的：`gsdv nmk
/// --as k13 history --before 73112`"; at the start -> "前面没有了。".
fn older(page: &Page, flag: &str) -> String {
    match page.before {
        Some(at) => format!("更早的：`\"${{GSDV_BIN:-gsdv}}\" nmk {flag}history --before {at}`"),
        None => "前面没有了。".to_owned(),
    }
}
