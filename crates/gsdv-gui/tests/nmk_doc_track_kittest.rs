//! GUI E2E: the 文档变更 feed of the desktop NMK view (docs/nmk-v2.md §7): the ledger's
//! document changes show under the global 待确认 list, newest first, each with its committer,
//! node and reason. Agents are the offline v2 provider.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;

/// Two feed rows of n1 and c-main -> painted newest first under "Document changes".
///
/// Example: rows 1 (n1 Export) and 2 (c-main Import) -> "c-main Import: 跳过表头" above
/// "n1 Export: 改成修改时间".
#[test]
fn doc_change_feed_lists_newest_first() {
    let sandbox = Sandbox::new("nmktrack");
    offline_nmk_agents(&sandbox);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let row = |id: u64, n: &str, label: &str, why: &str| {
        json!({"id": id, "at": now - 60_000 + id, "n": n, "label": label, "repo": "",
               "commit": "0000000000000000000000000000000000000000",
               "paths": ["gsdv-spec/ps/pa01.app/ta01.task-work.md"], "why": why})
    };
    let ledger = json!({
        "agents": {"n1": {"ns": "main", "role": "n", "label": "ui"}},
        "doc_changes": [row(1, "n1", "Export", "改成修改时间"), row(2, "c-main", "Import", "跳过表头")],
        "serials": {"n": 1}
    });
    nmk_workspace(
        &sandbox,
        "trackws",
        "## [ ]aaaaaa Export\n\n导出。\n\n## [ ]bbbbbb Import\n\n导入。\n",
        &ledger,
    );
    let mut gui = sandbox.launch();
    let (header, newer, older) = wait_for(&mut gui, "the feed rows", 60, |h| {
        Some((
            find_exact(h, "Document changes", 0.0..1560.0)?,
            find(h, "c-main Import: 跳过表头")?,
            find(h, "n1 Export: 改成修改时间")?,
        ))
    });
    assert!(
        header.bottom() <= newer.top() && newer.bottom() <= older.top(),
        "feed not newest first under its header: {header:?} {newer:?} {older:?}"
    );
    println!("PASS feed: newest first under Document changes");
    close(gui);
}
