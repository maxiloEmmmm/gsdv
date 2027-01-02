//! One run of a change's tests: the candidate is checked out once and its tests are grouped by
//! where they run. Those of this computer run here; those of each machine are handed in to the queue for
//! the test machines (`workspace/nmk/queue.rs`), which runs them and says what came of them. Every test
//! has a result in the end. Background only.
use super::{CaseResult, Kept, Purpose, ran};
use crate::nmk_ledger::{Asked, Gate, Job, JobState, JobTests, Said, Work};
use crate::nmk_runs::Checkout;
use crate::verify::{self, Ask, By, Progress};
use crate::workspace::nmk::{Done, EventSink, GateAsk, GateSaid, queue_gate};
use crate::{nmk_git, nmk_trunk};
use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tokio::sync::watch;

/// A case and the test that proves it, e.g. 55b0: tasks/重启后还在 on lab1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCase {
    /// Case ID, e.g. "55b0".
    pub id: String,
    /// Test name or command.
    pub test: String,
    /// What its machines have to be, e.g. ["x86"]; empty: this computer.
    pub machines: Vec<String>,
    /// What its K said the test needs when it handed it in; None: it never did.
    pub said: Option<Said>,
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

/// The tests that run on machines of one kind, e.g. [55b0, fe85] on an x86 one.
struct Group<'a> {
    /// The run they belong to.
    job: &'a RunJob,
    /// The code.
    code: &'a Code,
    /// Who runs them.
    by: By,
    /// What the machines have to be, e.g. ["x86"]; empty: this computer.
    machines: &'a [String],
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

/// Run the tests of every kind of machine, all at once. Err: gsdv could not, or `kept` ended.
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
    let mut places: BTreeMap<&[String], Vec<&RunCase>> = BTreeMap::new();
    for case in &job.cases {
        places.entry(&case.machines).or_default().push(case);
    }
    let all = Ats::new(places.len());
    let say = |place: usize, now: Option<RunAt>| {
        at.send_replace(all.set(place, now));
    };
    let groups = places
        .into_iter()
        .enumerate()
        .map(|(number, (machines, cases))| {
            let out = evidence.join(match machines {
                [] => "local".to_owned(),
                machines => {
                    let name = machines.join("-");
                    let name = name.replace(|c: char| !c.is_alphanumeric() && c != '-', "-");
                    format!("{name}.{number}")
                }
            });
            let group = Group {
                job,
                code,
                by: chosen,
                machines,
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
    /// Run them together. A delivery's tests that passed on exactly this code before are not run again; one on
    /// a machine nobody said the needs of is broken at once. Err: `kept` ended.
    /// Example: lab1 held by somebody -> waits in the queue, then [重启后还在, 重名被拒绝] run there.
    async fn run(
        &self,
        sink: &EventSink,
        say: &(dyn Fn(RunAt) + Sync),
        kept: Kept,
    ) -> Result<BTreeMap<String, CaseResult>> {
        let tests: BTreeSet<&str> = self.cases.iter().map(|case| case.test.as_str()).collect();
        let tests: Vec<String> = tests.into_iter().map(str::to_owned).collect();
        if self.job.purpose == Purpose::Gate
            && let Some(before) =
                ran::before(&self.job.workspace, &self.code.tree, &tests, self.machines).await
        {
            let before: BTreeMap<String, CaseResult> = before.into_iter().collect();
            let cases = self.cases.iter();
            let found =
                cases.filter_map(|case| Some((case.id.clone(), before.get(&case.test)?.clone())));
            return Ok(found.collect());
        }
        tokio::fs::create_dir_all(&self.out).await?;
        let runs = match self.machines {
            [] => {
                let report = here(self.by, &self.ask(tests.clone()), say, kept).await?;
                let (place, out) = (None, self.out.clone());
                vec![(tests, Done { place, out, report })]
            }
            _ => self.queues(tests, sink, say, kept).await?,
        };
        let mut results = BTreeMap::new();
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
        Ok(results)
    }

    /// What to run on this computer. Example: 55b0 and 55b1 both by `tasks` -> [tasks].
    fn ask(&self, tests: Vec<String>) -> Ask {
        let workspace = self.job.workspace.file_name();
        let workspace = workspace.map_or_else(|| "ws".into(), |name| name.to_string_lossy());
        Ask {
            workspace: self.job.workspace.clone(),
            dir: self.code.checkout.tree.clone(),
            minutes: verify::MINUTES * tests.len() as u64,
            tests,
            machine: None,
            takes: Default::default(),
            holder: format!("{workspace}/gsdv/{}", self.job.change),
            out: self.out.clone(),
            prepared: None,
            marker: self.code.checkout.marker.clone(),
        }
    }

    /// What `test` needs: as its K said last, or as its script says; Err: nobody said it.
    /// Example: handed in for an x86 machine, delivered with `--machine any` -> an x86 one.
    fn needs(
        &self,
        test: &str,
        written: &BTreeMap<String, crate::nmk_ledger::Written>,
    ) -> Result<Said, String> {
        let before = self.cases.iter().find(|case| case.test == test);
        let before = before.and_then(|case| case.said.as_ref());
        let same = before.filter(|before| before.machines.len() == self.machines.len());
        let asked = self.machines.iter().enumerate();
        let asked: Vec<Asked> = asked
            .map(|(at, is)| {
                let known = same.map_or("", |before| before.machines[at].is.as_str());
                let words = crate::nmk_ledger::words(is).chain(crate::nmk_ledger::words(known));
                let is = crate::nmk_ledger::condition(words);
                Asked { is, takes: None }
            })
            .collect();
        Said::settle(&asked, None, written.get(test), before).map_err(|missing| {
            format!("没有说过它要什么，缺 {missing}：K 先用 `gsdv verify --as kNN run` 交一次，写全这些，再交付")
        })
    }

    /// Hand the tests in, and wait for all: the tests of each job and what came of them. Those that
    /// need another machine are a job of their own.
    /// Example: [tasks: x86, names: x86, sync: arm] -> [tasks, names] and [sync].
    async fn queues(
        &self,
        tests: Vec<String>,
        sink: &EventSink,
        say: &(dyn Fn(RunAt) + Sync),
        kept: Kept,
    ) -> Result<Vec<(Vec<String>, Done)>> {
        let written = match self.by {
            By::Gsdv => verify::scripts::written(&self.code.checkout.tree, &tests).await,
            By::Own => Ok(BTreeMap::new()),
        };
        let broken = |tests: Vec<String>, why: String| {
            let out = self.out.clone();
            let report = Err(why);
            (
                tests,
                Done {
                    place: None,
                    out,
                    report,
                },
            )
        };
        let written = match written {
            Ok(written) => written,
            Err(why) => return Ok(vec![broken(tests, why)]),
        };
        let mut unknown = Vec::new();
        let mut jobs: BTreeMap<Vec<String>, (Vec<Said>, Vec<String>)> = BTreeMap::new();
        for test in tests {
            match self.needs(&test, &written) {
                Ok(said) => {
                    let is = said.machines.iter().map(|want| want.is.clone());
                    let (all, tests) = jobs.entry(is.collect()).or_default();
                    all.push(said);
                    tests.push(test);
                }
                Err(why) => unknown.push(broken(vec![test], why)),
            }
        }
        let all = &Ats::new(jobs.len());
        let runs = jobs.into_values().enumerate();
        let runs = runs.map(|(at, (needs, tests))| {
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
                // (They want the same machines.)
                let said = Said::together(needs.iter()).unwrap_or_default();
                let run = self
                    .queue(tests.clone(), said, out, sink, &tell, kept)
                    .await;
                say(all.set(at, None));
                run.map(|done| (tests, done))
            }
        });
        let runs = futures::future::join_all(runs).await;
        runs.into_iter()
            .chain(unknown.into_iter().map(Ok))
            .collect()
    }

    /// Hand `tests` in for a machine and wait for what comes of them. Err:
    /// nobody wants them any more. Example: [tasks] on lab1 -> the report of job t14.
    async fn queue(
        &self,
        tests: Vec<String>,
        said: Said,
        out: PathBuf,
        sink: &EventSink,
        say: &(dyn Fn(RunAt) + Sync),
        mut kept: Kept,
    ) -> Result<Done> {
        let job = Job {
            id: String::new(),
            change: self.job.change.clone(),
            k: None,
            at: 0,
            machines: said.machines,
            places: Vec::new(),
            only: None,
            let_by: Vec::new(),
            first: false,
            prepared: None,
            built_for: Vec::new(),
            work: Work::Tests(Box::new(JobTests {
                repo: self.job.repo_in.clone(),
                commit: self.code.commit.clone(),
                tree: self.code.tree.clone(),
                tests,
                minutes: said.minutes,
                out: out.clone(),
                keep: 0,
                gate: Some(Gate {
                    purpose: self.job.purpose,
                    head: self.job.head.clone(),
                }),
                normal: None,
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
    let report = verify::run(by, ask, &mut heard, &mut kept).await;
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
