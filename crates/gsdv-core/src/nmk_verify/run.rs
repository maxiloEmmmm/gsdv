//! One run of a change's tests: the candidate is checked out once, its tests are grouped by
//! machine, and each group has the machine for itself, is deployed once and reports every test.
//! Background only.
use super::{CaseResult, Kept};
use crate::nmk_runs::Checkout;
use crate::verify::hold::{self, Hold};
use crate::verify::{self, Ask, By, Line, Listed, Verdict};
use crate::workspace::nmk::EventSink;
use crate::{nmk_git, nmk_trunk};
use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use tokio::sync::watch;

/// Names of other tests told when a test does not exist.
const NAMES_TOLD: usize = 20;

/// A case and the test that proves it, e.g. 55b0: tasks/重启后还在 on lab1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCase {
    /// Case ID, e.g. "55b0".
    pub id: String,
    /// Test name or command.
    pub test: String,
    /// The machine; None: this computer.
    pub machine: Option<String>,
    /// Delivered to an older gsdv: a command, whatever the workspace runs its tests by.
    pub command: bool,
}

/// Immutable inputs of one run, e.g. the gate of c84 on main + nmk/c84.
#[derive(Debug, Clone)]
pub struct RunJob {
    /// Workspace using its own store.
    pub workspace: PathBuf,
    /// Repository of the change, e.g. /w/svc.
    pub repo: PathBuf,
    /// Directory name of the repository under `runs/`, e.g. "svc-1f2e3d4c".
    pub repo_key: String,
    /// Target branch the candidate is cut from, e.g. "main".
    pub trunk: String,
    /// Delivered head squashed onto it, e.g. "9f1e2a".
    pub head: String,
    /// Change, for the evidence directory and the holder of machines, e.g. "c84".
    pub change: String,
    /// What to run.
    pub cases: Vec<RunCase>,
}

/// What a run came to.
#[derive(Debug)]
pub enum RunOutcome {
    /// Every case has a result.
    Ran {
        /// Tree of the candidate, e.g. "4be1…".
        tree: String,
        /// Result of each case by ID.
        results: BTreeMap<String, CaseResult>,
    },
    /// The delivery no longer merges into the current trunk: conflicting paths.
    Conflict(Vec<String>),
    /// gsdv could not run it, e.g. "target branch main is gone".
    Error(String),
}

/// What a run is at, e.g. "lab1 · 1/3 · 重启后还在：重启".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunAt {
    /// In the words shown; empty before the first stage.
    pub text: String,
    /// It waits for a machine somebody else has: other changes may land meanwhile.
    pub waiting: bool,
}

/// Squash the delivered head onto the head of the target branch and run every case's test in a
/// checkout of it. Logs and reports go to `<store>/evidence/<change>/<run>/<machine>/`. `at`
/// follows what it does. Ends early once `kept` does.
/// Example: (main, 9f1e2a, [55b0: tasks]) -> Ran {tree, {55b0: Pass}}.
pub async fn run(
    job: &RunJob,
    sink: &EventSink,
    at: &watch::Sender<RunAt>,
    mut kept: Kept,
) -> RunOutcome {
    let outcome = async {
        let base = crate::nmk_worktree::workspace_dir(&job.workspace)
            .context("NMK store directory is unavailable")?;
        let old = nmk_trunk::branch_head(&job.repo, &job.trunk)
            .await?
            .ok_or_else(|| anyhow::anyhow!("target branch {} is gone", job.trunk))?;
        let candidate =
            match nmk_trunk::squash_commit(&job.repo, &old, &job.head, "NMK candidate").await? {
                nmk_trunk::Squashed::Commit(commit, _) => commit,
                nmk_trunk::Squashed::Conflict(files) => return Ok(RunOutcome::Conflict(files)),
            };
        let tree = nmk_git::git(
            &job.repo,
            &["rev-parse", &format!("{candidate}^{{tree}}")],
            &[],
        )
        .await?;
        let checkout =
            Checkout::take(&job.workspace, &job.repo, &job.repo_key, &candidate, &base).await?;
        let results = run_groups(job, &checkout, &base, sink, at, &mut kept).await;
        checkout.remove().await;
        let results = results?;
        Ok(RunOutcome::Ran { tree, results })
    }
    .await;
    outcome.unwrap_or_else(|error: anyhow::Error| RunOutcome::Error(format!("{error:#}")))
}

/// Run the tests of each machine one machine after another, those of this computer first. Err:
/// gsdv could not, or `kept` ended. Example: [55b0 here, fe85 on lab1] -> {55b0: Pass, fe85: Fail}.
async fn run_groups(
    job: &RunJob,
    checkout: &Checkout,
    base: &Path,
    sink: &EventSink,
    at: &watch::Sender<RunAt>,
    kept: &mut Kept,
) -> Result<BTreeMap<String, CaseResult>> {
    let workspace = job.workspace.clone();
    let chosen = crate::task::spawn_blocking(move || crate::workspace_env::verify_by(&workspace))
        .await
        .context("read the workspace's way of verification")??
        .unwrap_or(By::Gsdv);
    let evidence = base
        .join("evidence")
        .join(&job.change)
        .join(format!("r{:016x}", rand::random::<u64>()));
    let mut groups: BTreeMap<(Option<&str>, bool), Vec<&RunCase>> = BTreeMap::new();
    for case in &job.cases {
        let key = (case.machine.as_deref(), case.command);
        groups.entry(key).or_default().push(case);
    }
    let mut results = BTreeMap::new();
    for ((machine, command), cases) in groups {
        let by = if command { By::Gsdv } else { chosen };
        let out = evidence.join(match (machine, command) {
            (Some(machine), _) => machine,
            (None, false) => "local",
            (None, true) => "command",
        });
        tokio::fs::create_dir_all(&out).await?;
        let ask = ask(job, checkout, &cases, machine, out);
        results.extend(run_group(by, &cases, ask, sink, at, kept).await?);
    }
    Ok(results)
}

/// What to run of `cases` on `machine`, each test once.
/// Example: 55b0 and 55b1 both by `tasks` -> tests [tasks].
fn ask(
    job: &RunJob,
    checkout: &Checkout,
    cases: &[&RunCase],
    machine: Option<&str>,
    out: PathBuf,
) -> Ask {
    let tests: BTreeSet<&str> = cases.iter().map(|case| case.test.as_str()).collect();
    let workspace = job
        .workspace
        .file_name()
        .map_or_else(|| "ws".into(), |name| name.to_string_lossy());
    Ask {
        workspace: job.workspace.clone(),
        dir: checkout.tree.clone(),
        tests: tests.into_iter().map(str::to_owned).collect(),
        machine: machine.map(str::to_owned),
        holder: format!("{workspace}/gsdv/{}", job.change),
        out,
        marker: checkout.marker.clone(),
    }
}

/// Run one machine's tests: what the code does not have is broken at once, the rest run
/// together with the machine held for them. Err: `kept` ended.
/// Example: lab1 held by somebody -> waits, then deploys once and runs [重启后还在, 重名被拒绝].
async fn run_group(
    by: By,
    cases: &[&RunCase],
    mut ask: Ask,
    sink: &EventSink,
    at: &watch::Sender<RunAt>,
    kept: &mut Kept,
) -> Result<BTreeMap<String, CaseResult>> {
    let out = ask.out.clone();
    let all = |verdict: Verdict, reason: &str| -> BTreeMap<String, CaseResult> {
        let result = CaseResult::without_run(verdict, reason.to_owned(), &out);
        cases
            .iter()
            .map(|case| (case.id.clone(), result.clone()))
            .collect()
    };
    let listed = match verify::list(by, &ask).await {
        Ok(listed) => listed,
        Err(error) => return Ok(all(Verdict::Broken, &format!("列不出测试：{error}"))),
    };
    let (found, missing): (Vec<_>, Vec<_>) = std::mem::take(&mut ask.tests)
        .into_iter()
        .map(|test| (verify::find(by, &listed, &test), test))
        .partition(|(entry, _)| entry.is_some());
    let entries: Vec<Listed> = found
        .iter()
        .filter_map(|(entry, _)| entry.clone())
        .collect();
    ask.tests = found.into_iter().map(|(_, test)| test).collect();
    let missing: BTreeSet<String> = missing.into_iter().map(|(_, test)| test).collect();
    let mut results = BTreeMap::new();
    if !ask.tests.is_empty() {
        let report = with_machine(by, &ask, &listed, &entries, sink, at, kept).await;
        anyhow::ensure!(kept.has_changed().is_ok(), "the run was stopped");
        match report {
            Err(error) => results = all(Verdict::Broken, &error),
            Ok(report) => {
                for case in cases {
                    let result = case_result(&report, &case.test, &out).unwrap_or_else(|| {
                        CaseResult::without_run(Verdict::Broken, "没有给出结果".into(), &out)
                    });
                    results.insert(case.id.clone(), result);
                }
            }
        }
    }
    let names: Vec<&str> = listed
        .iter()
        .take(NAMES_TOLD)
        .map(|entry| entry.name.as_str())
        .collect();
    for case in cases.iter().filter(|case| missing.contains(&case.test)) {
        let reason = format!(
            "这份代码里没有测试 {}；有的是 {}",
            case.test,
            names.join("、")
        );
        let result = CaseResult::without_run(Verdict::Broken, reason, &out);
        results.insert(case.id.clone(), result);
    }
    Ok(results)
}

/// Run `ask` with its machine held, given back whatever comes of it; without a machine just run
/// it. Example: lab1 free -> held, run, free again.
async fn with_machine(
    by: By,
    ask: &Ask,
    listed: &[Listed],
    entries: &[Listed],
    sink: &EventSink,
    at: &watch::Sender<RunAt>,
    kept: &mut Kept,
) -> Result<verify::Report, String> {
    let place = ask.machine.as_deref().unwrap_or("本机").to_owned();
    let hold = ask.machine.as_ref().map(|machine| Hold {
        workspace: ask.workspace.clone(),
        machine: machine.clone(),
        resources: claims(entries),
        holder: ask.holder.clone(),
        purpose: format!("gsdv 验证 {}", ask.tests.join("、")),
    });
    if let Some(hold) = &hold {
        let mut waiting = |text: &str| {
            at.send_replace(RunAt {
                text: text.to_owned(),
                waiting: true,
            });
        };
        hold::take(sink, hold, &mut waiting, kept).await?;
    }
    let (mut ended, total) = (0, ask.tests.len());
    let mut heard = |line: &Line| {
        let what = match line {
            Line::Stage { stage } => stage.clone(),
            Line::Step { test, step } => format!("{test}：{step}"),
            Line::Result { .. } => {
                ended += 1;
                return;
            }
            _ => return,
        };
        at.send_replace(RunAt {
            text: format!("{place} · {}/{total} · {what}", ended.min(total)),
            waiting: false,
        });
    };
    at.send_replace(RunAt {
        text: place.clone(),
        waiting: false,
    });
    let report = verify::run(by, ask, listed, &mut heard, kept).await;
    if let Some(hold) = &hold {
        hold::give_back(sink, hold).await;
    }
    report
}

/// What the tests together claim of a machine; empty: all of it, as soon as one names nothing.
/// Example: [{svc-a: shared}, {svc-a: exclusive, svc-b: shared}] -> {svc-a: exclusive, svc-b: shared}.
fn claims(entries: &[Listed]) -> BTreeMap<String, String> {
    let mut all: BTreeMap<String, String> = BTreeMap::new();
    for entry in entries {
        if entry.resources.is_empty() {
            return BTreeMap::new();
        }
        for (name, mode) in &entry.resources {
            let known = all.entry(name.clone()).or_insert_with(|| mode.clone());
            if mode != "shared" {
                known.clone_from(mode);
            }
        }
    }
    all
}

/// What `report` says of `test`, whose logs are in `out`; None: nothing.
/// Example: (tasks/重启后还在 passed in 0.9 s, "tasks/重启后还在") -> Pass, 900 ms.
pub(super) fn case_result(report: &verify::Report, test: &str, out: &Path) -> Option<CaseResult> {
    let told = report.tests.get(test)?;
    let mut result = CaseResult::new(told, out);
    if told.steps.is_empty() {
        result.ms = below(report, test);
    }
    Some(result)
}

/// Milliseconds of the steps of every test a script printed, for one asked for as a whole.
/// Example: tasks/重启后还在 900, tasks/重名被拒绝 300, "tasks" -> 1200; a command -> 0.
fn below(report: &verify::Report, script: &str) -> u64 {
    report
        .tests
        .iter()
        .filter(|(name, _)| {
            name.strip_prefix(script)
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .flat_map(|(_, test)| &test.steps)
        .map(|step| step.ms)
        .sum()
}
