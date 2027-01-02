//! Tests an agent ran itself with `gsdv verify run`, kept by the code they ran on. A `result` of
//! exactly that code takes what came of them instead of running them once more.
//!
//! `<nmk dir>/evidence/ran/<tree>/<run>.json` holds one run's report; its logs are in
//! `<run>/` beside it unless `--out` named another place.
use super::{CaseResult, NmkCaseProof, run};
use crate::nmk_git;
use crate::verify::{Report, Verdict};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Folder of these runs under `evidence/`; no change is called so.
pub const FOLDER: &str = "ran";

/// One run, e.g. tasks/重启后还在 on lab1, passed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Record {
    /// The machine; None: this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    machine: Option<String>,
    /// What its machines were asked for as, e.g. ["x86"]; empty: here, or on a machine named.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    wanted: Vec<String>,
    /// When it ended, Unix ms.
    at: u64,
    /// Directory of its logs.
    out: PathBuf,
    /// What came of its tests.
    report: Report,
}

/// Where the runs of `tree` are kept; None without a store.
/// Example: (/w, "4be1…") -> <nmk dir>/evidence/ran/4be1….
fn folder(workspace: &Path, tree: &str) -> Option<PathBuf> {
    let dir = crate::nmk_worktree::workspace_dir(workspace)?;
    Some(dir.join("evidence").join(FOLDER).join(tree))
}

/// The code of `dir` as a tree, when everything is committed; else why a run of it does not count.
/// Files git does not know count only when `untracked`: a run may leave some behind.
/// Example: clean at 3f2a -> Ok("4be1…"); src/a.rs edited -> Err("有没提交的改动：src/a.rs").
pub async fn committed(dir: &Path, untracked: bool) -> Result<String, String> {
    let files = if untracked { "-unormal" } else { "-uno" };
    let git = async |args: &[&str]| {
        nmk_git::git(dir, args, &[])
            .await
            .map_err(|error| format!("{error:#}"))
    };
    let changed = git(&["status", "--porcelain", files]).await?;
    if let Some(first) = changed.lines().next() {
        // " M src/a.rs", whose first space git() cut off: what follows the letters is the path.
        let path = first.trim_start().split_once(' ');
        let path = path.map_or(first, |(_, path)| path.trim_start());
        let more = match changed.lines().count() {
            1 => String::new(),
            count => format!(" 等 {count} 个文件"),
        };
        return Err(format!("有没提交的改动：{path}{more}"));
    }
    git(&["rev-parse", "HEAD^{tree}"]).await
}

/// A new directory for the logs of a run of `tree`. Example: -> <nmk dir>/evidence/ran/4be1…/r9c….
pub fn place(workspace: &Path, tree: &str) -> Option<PathBuf> {
    Some(folder(workspace, tree)?.join(format!("r{:016x}", rand::random::<u64>())))
}

/// The directory for the logs of job `id` of the queue. Example: "t12" -> …/evidence/ran/4be1…/t12.
pub fn place_of(workspace: &Path, tree: &str, id: &str) -> Option<PathBuf> {
    Some(folder(workspace, tree)?.join(id))
}

/// Keep what came of a run of `tree` whose logs are in `out`, on `machine`, asked for as `wanted`.
/// Example: (/w, 4be1…, lab1, [x86], /s/…/r9c, report) -> …/ran/4be1…/r9c.json.
pub async fn keep(
    workspace: &Path,
    tree: &str,
    machine: Option<&str>,
    wanted: &[String],
    out: &Path,
    report: &Report,
) -> Result<(), String> {
    let place = place(workspace, tree).ok_or("no store")?;
    let record = Record {
        machine: machine.map(str::to_owned),
        wanted: wanted.to_owned(),
        at: crate::file_sink::now_ms(),
        out: out.to_owned(),
        report: report.clone(),
    };
    let text = serde_json::to_vec(&record).map_err(|error| error.to_string())?;
    let folder = place.parent().unwrap_or(&place);
    tokio::fs::create_dir_all(folder)
        .await
        .map_err(|error| format!("{}: {error}", folder.display()))?;
    let file = place.with_extension("json");
    tokio::fs::write(&file, text)
        .await
        .map_err(|error| format!("{}: {error}", file.display()))
}

/// Every kept run of `tree`, oldest first. Example: none yet -> [].
async fn kept(workspace: &Path, tree: &str) -> Vec<Record> {
    let Some(folder) = folder(workspace, tree) else {
        return Vec::new();
    };
    let Ok(mut entries) = tokio::fs::read_dir(folder).await else {
        return Vec::new();
    };
    let mut records: Vec<Record> = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path.extension().is_none_or(|end| end != "json") {
            continue;
        }
        let text = tokio::fs::read(&path).await.unwrap_or_default();
        match serde_json::from_slice(&text) {
            Ok(record) => records.push(record),
            Err(error) => log::warn!("{}: {error}", path.display()),
        }
    }
    records.sort_by_key(|record| record.at);
    records
}

/// What the last run of `test` on machines that are as `asked` (none: on this computer) came to, when it may be
/// delivered. A test that also failed on this very code is left for gsdv to run.
/// Example: passed twice -> the later one; failed, then passed -> None.
fn last(records: &[Record], test: &str, asked: &[String]) -> Option<CaseResult> {
    let runs: Vec<CaseResult> = records
        .iter()
        .filter(|record| match record.machine.as_deref() {
            Some(place) => crate::nmk_ledger::is_at(asked, place, &record.wanted),
            None => asked.is_empty(),
        })
        .filter_map(|record| {
            let result = run::case_result(&record.report, test, &record.out)?;
            let machine = record.machine.clone();
            Some(CaseResult { machine, ..result })
        })
        .collect();
    if runs.iter().any(|result| result.verdict == Verdict::Fail) {
        return None;
    }
    runs.into_iter().rfind(CaseResult::delivers)
}

/// What came of each of `tests` on `tree` and machines that are as `asked` before, when all of them may be delivered
/// with it. Example: both passed there -> [(tasks, Pass), (names, Pass)]; one never ran -> None.
pub async fn before(
    workspace: &Path,
    tree: &str,
    tests: &[String],
    asked: &[String],
) -> Option<Vec<(String, CaseResult)>> {
    let records = kept(workspace, tree).await;
    tests
        .iter()
        .map(|test| Some((test.clone(), last(&records, test, asked)?)))
        .collect()
}

/// Fill in the tests of a delivery of `head` that were run on exactly its code already, and say
/// which tree that is; None when there is none. Example: 55b0's tasks/重启后还在 passed on lab1 on
/// 4be1… -> its proof holds that result, Some("4be1…").
pub async fn take_over(
    workspace: &Path,
    repo: &Path,
    head: &str,
    proofs: &mut BTreeMap<String, NmkCaseProof>,
) -> Option<String> {
    let tree = nmk_git::git(repo, &["rev-parse", &format!("{head}^{{tree}}")], &[])
        .await
        .ok()?;
    let records = kept(workspace, &tree).await;
    let mut taken = false;
    for proof in proofs.values_mut() {
        if let NmkCaseProof::Run(ran) = proof
            && let Some(result) = last(&records, &ran.test, &ran.machines)
        {
            ran.result = Some(result);
            taken = true;
        }
    }
    taken.then_some(tree)
}
