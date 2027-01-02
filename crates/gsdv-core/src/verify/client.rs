//! What a K asks the running gsdv about the test machines: `gsdv verify --as kNN run … --machine M` hands
//! the tests in, `borrow`, `extend` and `return` are about a machine for itself. gsdv queues, takes the
//! machine, runs, gives it back and mails what came of it ([`crate::workspace`]'s queue).
use super::{By, leases, scene::Scene};
use crate::nmk_cli::Command;
use crate::nmk_git;
use crate::nmk_ledger::is_open;
use crate::nmk_socket::{CallFlags, call};
use serde::Deserialize;
use std::fs::File;
use std::path::Path;

/// A machine a K has borrowed, as gsdv names it.
#[derive(Deserialize)]
pub(super) struct Lent {
    /// The job, e.g. "t13".
    pub(super) job: String,
    /// The place, e.g. "lab1".
    pub(super) place: String,
    /// Who holds it in the lease, e.g. "ws/gsdv/t13".
    pub(super) holder: String,
}

/// Ask gsdv as K `k`; the answer is text. Example: (k13, return t13) -> "t13：gsdv 在还 lab1，…".
pub(super) fn say(k: &str, command: Command) -> Result<String, String> {
    let value = ask(k, command, false)?;
    Ok(value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned))
}

/// Ask gsdv as K `k`, for text or JSON.
fn ask(k: &str, command: Command, json: bool) -> Result<serde_json::Value, String> {
    let as_k = Some(k.to_owned());
    call(command, CallFlags { as_k, json }).map_err(|error| format!("{error:#}"))
}

/// The one of `places` that K `k` has borrowed, if any. Example: lab1 as t13 -> Some(lab1, t13).
pub(super) fn lent(k: &str, places: Vec<String>) -> Result<Option<Lent>, String> {
    /// The reply.
    #[derive(Deserialize)]
    struct Reply {
        /// The machine.
        lent: Option<Lent>,
    }
    let value = ask(k, Command::Borrowed { places }, true)?;
    let reply: Reply = serde_json::from_value(value).map_err(|error| error.to_string())?;
    Ok(reply.lent)
}

/// Tell gsdv, while the file returned is open, that something runs on the borrowed machine: it does
/// not take it back meanwhile.
pub(super) fn in_use(workspace: &Path, lent: &Lent) -> Result<File, String> {
    let nmk = crate::nmk_worktree::workspace_dir(workspace).ok_or("no store")?;
    Scene::of(&nmk, &lent.job)
        .use_borrowed()
        .map_err(|error| format!("{}: {error}", lent.job))
}

/// Hand in `ask`'s tests of the committed `tree` as K `k`, who keeps the machine for `keep` minutes
/// when one does not pass; `only`: why none but the machines named do.
/// Example: -> "t12 排上了：等 lab1：…".
pub(super) async fn tests(
    by: By,
    ask: &super::Ask,
    tree: String,
    keep: u64,
    only: Option<String>,
) -> Result<Command, String> {
    let places = places(ask.machine.as_deref().unwrap_or_default())?;
    if only.is_none() && !places.iter().all(|place| is_open(place)) {
        return Err(format!(
            "写死了机器「{}」：别的机器空着也轮不到它。写 `--machine any`（要两台 any+any），gsdv 在满足测试 needs 的机器里挑空的；真的只能在这几台上跑，加 --why 说明原因",
            places.join(",")
        ));
    }
    let listed = super::list(by, ask).await?;
    super::cli::known(by, &listed, &ask.tests)?;
    let found = ask.tests.iter();
    let found: Vec<_> = found
        .filter_map(|test| super::find(by, &listed, test))
        .collect();
    let head = nmk_git::git(&ask.dir, &["rev-parse", "HEAD"], &[]).await;
    Ok(Command::HandIn {
        commit: head.map_err(|error| format!("{error:#}"))?,
        tree,
        tests: ask.tests.clone(),
        places,
        needs: super::needs(&found),
        only,
        claims: super::claims(&found)?,
        keep,
        change: change(&ask.workspace, &ask.dir)?,
    })
}

/// The change in whose worktree `dir` is (blocking). Example: <nmk dir>/worktrees/c34/src -> "c34"; the
/// repository's own checkout -> Err.
fn change(workspace: &Path, dir: &Path) -> Result<String, String> {
    let nmk = crate::nmk_worktree::workspace_dir(workspace).ok_or("no store")?;
    // `dir` is without symlinks already, as the current directory is.
    let trees = nmk.join("worktrees");
    let trees = std::fs::canonicalize(&trees).unwrap_or(trees);
    let inside = dir.strip_prefix(&trees).ok();
    let change = inside.and_then(|inside| inside.components().next());
    let change = change.map(|change| change.as_os_str().to_string_lossy().into_owned());
    change.ok_or_else(|| {
        format!(
            "{} 不在变更的 worktree 里：到 `worktree C` 给的目录提交，再在那里跑",
            dir.display()
        )
    })
}

/// The places `machine` names. Example: "lab1,lab2+lab3" -> [lab1, lab2+lab3]; "," -> Err.
pub(super) fn places(machine: &str) -> Result<Vec<String>, String> {
    let places: Vec<String> = super::places(machine).map(str::to_owned).collect();
    match places.is_empty() {
        true => Err(format!("「{machine}」不是机器")),
        false => Ok(places),
    }
}

/// Err when the workspace has no machines to queue for.
pub(super) fn has_machines(workspace: &Path) -> Result<(), String> {
    leases::chosen(workspace).map(|_| ())
}
