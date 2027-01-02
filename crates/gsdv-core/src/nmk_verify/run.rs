//! One run of a change's tests: the candidate is checked out once and its tests are grouped by
//! where they run. Those of this computer run here; those of each machine are handed in to the queue for
//! the test machines (`workspace/nmk/queue.rs`), which runs them and says what came of them. Every test
//! has a result in the end. Background only.
use super::{CaseResult, Kept, Purpose, ran};
use crate::nmk_ledger::{Gate, Job, JobState, JobTests, Work};
use crate::nmk_runs::Checkout;
use crate::verify::{self, Ask, By, Listed, Progress};
use crate::workspace::nmk::{Done, EventSink, GateAsk, GateSaid, queue_gate};
use crate::{nmk_git, nmk_trunk};
use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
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
    /// Why they run.
    pub purpose: Purpose,
    /// Repository of the change, e.g. /w/svc.
    pub repo: PathBuf,
    /// The same relative to the workspace, e.g. "svc".
    pub repo_in: PathBuf,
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
    /// It only waits for a machine: other changes may land meanwhile.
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
    kept: Kept,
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
        let code = Code {
            commit: candidate,
            tree,
            checkout,
        };
        let results = run_groups(job, &code, &base, sink, at, &kept).await;
        code.checkout.remove().await;
        let results = results?;
        Ok(RunOutcome::Ran {
            tree: code.tree,
            results,
        })
    }
    .await;
    outcome.unwrap_or_else(|error: anyhow::Error| RunOutcome::Error(format!("{error:#}")))
}

/// The code a run tests.
struct Code {
    /// The candidate, e.g. "7c0d9e1…".
    commit: String,
    /// Its tree, e.g. "4be1…".
    tree: String,
    /// It checked out.
    checkout: Checkout,
}

/// The tests of one place, e.g. [55b0, fe85] on lab1.
struct Group<'a> {
    /// The run they belong to.
    job: &'a RunJob,
    /// The code.
    code: &'a Code,
    /// Who runs them.
    by: By,
    /// They are commands, whatever the workspace runs its tests by.
    command: bool,
    /// The machine or machines named, e.g. Some("lab1"); None: this computer.
    machine: Option<&'a str>,
    /// The cases.
    cases: Vec<&'a RunCase>,
    /// Directory for the logs of a run here or a new job.
    out: PathBuf,
}

/// What several groups of tests that run at the same time are at; None once one is done.
struct Ats(Mutex<Vec<Option<RunAt>>>);

impl Ats {
    /// `count` groups that did not say anything yet.
    fn new(count: usize) -> Self {
        Self(Mutex::new(vec![Some(RunAt::default()); count]))
    }

    /// Group `at` is at `now`: what all of them are at. Example: lab1 at "重启", lab2 waiting -> "lab1 ·
    /// 重启；等 lab2：…", which does not wait as a whole.
    fn set(&self, at: usize, now: Option<RunAt>) -> RunAt {
        let Ok(mut all) = self.0.lock() else {
            return RunAt::default();
        };
        all[at] = now;
        let open: Vec<&RunAt> = all.iter().flatten().collect();
        let texts: Vec<&str> = open.iter().map(|at| at.text.as_str()).collect();
        let texts = texts.into_iter().filter(|text| !text.is_empty());
        RunAt {
            text: texts.collect::<Vec<_>>().join("；"),
            waiting: !open.is_empty() && open.iter().all(|at| at.waiting),
        }
    }
}

/// Run the tests of every place, all places at once. Err: gsdv could not, or `kept` ended.
/// Example: [55b0 here, fe85 on lab1] -> {55b0: Pass, fe85: Fail}.
async fn run_groups(
    job: &RunJob,
    code: &Code,
    base: &Path,
    sink: &EventSink,
    at: &watch::Sender<RunAt>,
    kept: &Kept,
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
    let mut places: BTreeMap<(Option<&str>, bool), Vec<&RunCase>> = BTreeMap::new();
    for case in &job.cases {
        let key = (case.machine.as_deref(), case.command);
        places.entry(key).or_default().push(case);
    }
    let all = Ats::new(places.len());
    let say = |place: usize, now: Option<RunAt>| {
        at.send_replace(all.set(place, now));
    };
    let groups = places
        .into_iter()
        .enumerate()
        .map(|(number, ((machine, command), cases))| {
            let out = evidence.join(match (machine, command) {
                (Some(machine), _) => machine,
                (None, false) => "local",
                (None, true) => "command",
            });
            let group = Group {
                job,
                code,
                by: if command { By::Gsdv } else { chosen },
                command,
                machine,
                cases,
                out,
            };
            let say = &say;
            async move {
                let tell = |now| say(number, Some(now));
                let results = group.run(sink, &tell, kept.clone()).await;
                say(number, None);
                results
            }
        });
    let mut results = BTreeMap::new();
    for group in futures::future::join_all(groups).await {
        results.extend(group?);
    }
    Ok(results)
}

impl Group<'_> {
    /// Run them: what the code does not have is broken at once, the rest run together. A delivery's
    /// tests that passed on exactly this code before are not run again. Err: `kept` ended.
    /// Example: lab1 held by somebody -> waits in the queue, then [重启后还在, 重名被拒绝] run there.
    async fn run(
        &self,
        sink: &EventSink,
        say: &(dyn Fn(RunAt) + Sync),
        kept: Kept,
    ) -> Result<BTreeMap<String, CaseResult>> {
        let all = |reason: &str| -> BTreeMap<String, CaseResult> {
            let result = CaseResult::broken(reason, &self.out);
            let cases = self.cases.iter();
            cases
                .map(|case| (case.id.clone(), result.clone()))
                .collect()
        };
        let tests: BTreeSet<&str> = self.cases.iter().map(|case| case.test.as_str()).collect();
        let tests: Vec<String> = tests.into_iter().map(str::to_owned).collect();
        if self.job.purpose == Purpose::Gate
            && let Some(before) =
                ran::before(&self.job.workspace, &self.code.tree, &tests, self.machine).await
        {
            let before: BTreeMap<String, CaseResult> = before.into_iter().collect();
            let cases = self.cases.iter();
            let found =
                cases.filter_map(|case| Some((case.id.clone(), before.get(&case.test)?.clone())));
            return Ok(found.collect());
        }
        tokio::fs::create_dir_all(&self.out).await?;
        let mut ask = self.ask(tests);
        let listed = match verify::list(self.by, &ask).await {
            Ok(listed) => listed,
            Err(error) => return Ok(all(&format!("列不出测试：{error}"))),
        };
        let (found, missing): (Vec<_>, Vec<_>) = std::mem::take(&mut ask.tests)
            .into_iter()
            .map(|test| (verify::find(self.by, &listed, &test), test))
            .partition(|(entry, _)| entry.is_some());
        let found = found
            .into_iter()
            .filter_map(|(entry, test)| Some((entry?, test)));
        let found: Vec<(Listed, String)> = found.collect();
        ask.tests = found.iter().map(|(_, test)| test.clone()).collect();
        let missing: BTreeSet<String> = missing.into_iter().map(|(_, test)| test).collect();
        let mut results = BTreeMap::new();
        if !ask.tests.is_empty() {
            let runs = match self.machine {
                Some(machine) => self.queues(found, machine, sink, say, kept).await?,
                None => {
                    let report = here(self.by, &ask, &listed, say, kept).await?;
                    let out = self.out.clone();
                    let place = None;
                    vec![(ask.tests, Done { place, out, report })]
                }
            };
            for (tests, done) in runs {
                for case in self.cases.iter().filter(|case| tests.contains(&case.test)) {
                    let result = match &done.report {
                        Err(error) => CaseResult::broken(error, &done.out),
                        Ok(report) => case_result(report, &case.test, &done.out)
                            .unwrap_or_else(|| CaseResult::broken("没有给出结果", &done.out)),
                    };
                    let machine = done.place.clone();
                    results.insert(case.id.clone(), CaseResult { machine, ..result });
                }
            }
        }
        let names: Vec<&str> = listed
            .iter()
            .take(NAMES_TOLD)
            .map(|entry| entry.name.as_str())
            .collect();
        for case in self
            .cases
            .iter()
            .filter(|case| missing.contains(&case.test))
        {
            let reason = format!(
                "这份代码里没有测试 {}；有的是 {}",
                case.test,
                names.join("、")
            );
            results.insert(case.id.clone(), CaseResult::broken(&reason, &self.out));
        }
        Ok(results)
    }

    /// What to run on this computer, or to list. Example: 55b0 and 55b1 both by `tasks` -> [tasks].
    fn ask(&self, tests: Vec<String>) -> Ask {
        let workspace = self.job.workspace.file_name();
        let workspace = workspace.map_or_else(|| "ws".into(), |name| name.to_string_lossy());
        Ask {
            workspace: self.job.workspace.clone(),
            dir: self.code.checkout.tree.clone(),
            tests,
            machine: self.machine.map(str::to_owned),
            holder: format!("{workspace}/gsdv/{}", self.job.change),
            out: self.out.clone(),
            prepared: None,
            marker: self.code.checkout.marker.clone(),
        }
    }

    /// Hand the tests in for `machine`, and wait for all: the tests of each job and what came of them.
    /// When the machine is left open, those that need another one are a job of their own.
    /// Example: ("any", [tasks: x86, names: x86, sync: arm]) -> [tasks, names] and [sync].
    async fn queues(
        &self,
        found: Vec<(Listed, String)>,
        machine: &str,
        sink: &EventSink,
        say: &(dyn Fn(RunAt) + Sync),
        kept: Kept,
    ) -> Result<Vec<(Vec<String>, Done)>> {
        let open = verify::places(machine).any(crate::nmk_ledger::is_open);
        let mut jobs: BTreeMap<Vec<String>, (Vec<Listed>, Vec<String>)> = BTreeMap::new();
        for (entry, test) in found {
            let mut needs = match open {
                true => entry.needs.clone(),
                false => Vec::new(),
            };
            needs.sort();
            let (entries, tests) = jobs.entry(needs).or_default();
            entries.push(entry);
            tests.push(test);
        }
        let all = &Ats::new(jobs.len());
        let runs = jobs.into_values().enumerate();
        let runs = runs.map(|(at, (entries, tests))| {
            let kept = kept.clone();
            let out = match at {
                0 => self.out.clone(),
                _ => {
                    let name = self.out.file_name().unwrap_or_default().to_string_lossy();
                    self.out.with_file_name(format!("{name}-{}", at + 1))
                }
            };
            async move {
                let tell = |now| say(all.set(at, Some(now)));
                let run = self.queue(tests.clone(), machine, &entries, out, sink, &tell, kept);
                let run = run.await;
                say(all.set(at, None));
                run.map(|done| (tests, done))
            }
        });
        let runs = futures::future::join_all(runs).await;
        runs.into_iter().collect()
    }

    /// Hand `tests` in for a machine and wait for what comes of them. Err:
    /// nobody wants them any more. Example: [tasks] on lab1 -> the report of job t14.
    async fn queue(
        &self,
        tests: Vec<String>,
        machine: &str,
        entries: &[Listed],
        out: PathBuf,
        sink: &EventSink,
        say: &(dyn Fn(RunAt) + Sync),
        mut kept: Kept,
    ) -> Result<Done> {
        let claims = match verify::claims(entries) {
            Ok(claims) => claims,
            Err(error) => {
                return Ok(Done {
                    place: None,
                    out,
                    report: Err(error),
                });
            }
        };
        let job = Job {
            id: String::new(),
            change: self.job.change.clone(),
            k: None,
            at: 0,
            places: verify::places(machine).map(str::to_owned).collect(),
            needs: verify::needs(entries),
            only: None,
            let_by: Vec::new(),
            first: false,
            prepared: None,
            claims,
            work: Work::Tests(Box::new(JobTests {
                repo: self.job.repo_in.clone(),
                commit: self.code.commit.clone(),
                tree: self.code.tree.clone(),
                tests,
                command: self.command,
                out: out.clone(),
                keep: 0,
                gate: Some(Gate {
                    purpose: self.job.purpose,
                    head: self.job.head.clone(),
                }),
            })),
            state: JobState::Waiting,
            stop: None,
            rides: None,
            over: false,
            run: 0,
            died: 0,
        };
        let (tell, mut heard) = tokio::sync::mpsc::unbounded_channel();
        queue_gate(sink, &self.job.workspace, GateAsk { job, tell });
        loop {
            tokio::select! {
                said = heard.recv() => match said {
                    Some(GateSaid::At(now)) => say(now),
                    Some(GateSaid::Done(done)) => return Ok(done),
                    None => anyhow::bail!("the run was stopped"),
                },
                _ = kept.changed() => anyhow::bail!("the run was stopped"),
            }
        }
    }
}

/// Run `ask` on this computer. Err: `kept` ended. Example: [tasks] -> its report.
async fn here(
    by: By,
    ask: &Ask,
    listed: &[Listed],
    say: &(dyn Fn(RunAt) + Sync),
    mut kept: Kept,
) -> Result<Result<verify::Report, String>> {
    let mut progress = Progress::new(ask);
    let now = |text: String| RunAt {
        text,
        waiting: false,
    };
    say(now("本机".into()));
    let mut heard = |one: verify::Heard<'_>| {
        if let Some(text) = progress.heard(&one) {
            say(now(text));
        }
    };
    let report = verify::run(by, ask, listed, &mut heard, &mut kept).await;
    anyhow::ensure!(kept.has_changed().is_ok(), "the run was stopped");
    Ok(report)
}

/// What `report` says of `test`, whose logs are in `out`; None: nothing.
/// Example: (tasks/重启后还在 passed in 0.9 s, "tasks/重启后还在") -> Pass, 900 ms.
pub fn case_result(report: &verify::Report, test: &str, out: &Path) -> Option<CaseResult> {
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
