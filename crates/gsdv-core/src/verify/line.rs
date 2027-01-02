//! What a run prints, one JSON object per line, and the report it adds up to. Every other line is
//! its log. The clock is the reader's: a step lasts until the next line of its test that starts
//! another, or its result.
//!
//! ```text
//! {"stage": "deploy"}
//! {"test": "重启后还在", "step": "重启"}
//! {"test": "重启后还在", "metric": "启动用时", "value": 1.2, "unit": "s", "better": "lower"}
//! {"test": "重启后还在", "result": "fail", "reason": "任务少了 3 个"}
//! {"end": true, "run": "r81"}
//! ```
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What came of a test. Ordered from good to bad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// It does what it should.
    Pass,
    /// It works, but may have become slower: its M reads the numbers.
    Suspect,
    /// It does not do what it should, or is slower for sure.
    Fail,
    /// Nothing was tested: the deployment failed, the machine went away.
    Broken,
}

/// One line of a run. Example: {"test": "重启后还在", "step": "重启"} -> Step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Line {
    /// The whole run goes on to another stage, e.g. "deploy".
    Stage {
        /// Its name.
        stage: String,
    },
    /// A test starts a step; the one before ends.
    Step {
        /// The test, e.g. "重启后还在".
        test: String,
        /// The step's fixed name, e.g. "重启".
        step: String,
    },
    /// A number a test measured.
    Metric {
        /// The test.
        test: String,
        /// The number.
        #[serde(flatten)]
        metric: Metric,
    },
    /// A test ended.
    Result {
        /// The test.
        test: String,
        /// How.
        result: Verdict,
        /// Why not passed, e.g. "任务少了 3 个".
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Of `verify-prepare`: what it built runs on these machines only, out of those it was given.
    Machines {
        /// Their names, e.g. ["lab2"].
        machines: Vec<String>,
    },
    /// The run ended.
    End {
        /// Always true.
        end: bool,
        /// What `verify-show RUN=` takes, e.g. "r81".
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<String>,
    },
}

/// A number a test measured, e.g. 启动用时 1.2 s, lower is better.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metric {
    /// Its fixed name, e.g. "启动用时".
    #[serde(rename = "metric")]
    pub name: String,
    /// Its value, e.g. 1.2.
    pub value: f64,
    /// Its unit, e.g. "s".
    #[serde(default)]
    pub unit: String,
    /// "lower" or "higher"; None: only told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub better: Option<String>,
}

/// One finished step, e.g. 重启, 320 ms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// Its name.
    pub name: String,
    /// How long it took, e.g. 320.
    pub ms: u64,
}

/// What came of one test, e.g. Fail "任务少了 3 个" after 重启 and 检查.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestReport {
    /// How it ended.
    pub result: Verdict,
    /// Why not passed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Its steps in order; the last one is where it stopped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
    /// What it measured.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub metrics: Vec<Metric>,
}

/// What came of a run.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// What `verify-show RUN=` takes, as the run said, e.g. Some("r81").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// The stages of the whole run with their times, e.g. deploy 41 s.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<Step>,
    /// Each test by name.
    pub tests: BTreeMap<String, TestReport>,
}

/// Read one line of output; None for a log line. Example: `{"stage": "deploy"}` -> Stage;
/// "compiling…" and `{"a": 1}` -> None.
pub fn parse(text: &str) -> Option<Line> {
    let text = text.trim();
    (text.starts_with('{'))
        .then(|| serde_json::from_str(text).ok())
        .flatten()
}

/// A test under way.
#[derive(Debug, Clone, Default)]
struct Open {
    /// Steps that ended.
    steps: Vec<Step>,
    /// The step it is in and when that began.
    now: Option<(String, u64)>,
    /// Numbers so far.
    metrics: Vec<Metric>,
    /// Its end, once said; the worst of several (a test run for more than one round).
    end: Option<(Verdict, Option<String>)>,
}

/// Adds lines up to a [`Report`]; times are milliseconds on any steady clock.
/// Example: step 重启 at 0, step 检查 at 300, result pass at 900 -> Pass, [重启 300, 检查 600].
#[derive(Debug, Clone, Default)]
pub struct Collector {
    /// What `verify-show` takes.
    run: Option<String>,
    /// Ended stages.
    stages: Vec<Step>,
    /// The stage under way and when it began.
    stage: Option<(String, u64)>,
    /// Tests heard of.
    tests: BTreeMap<String, Open>,
}

/// End what goes on and put its time into `done`. Example: (重启 since 0, 300) -> [重启 300].
fn close(now: &mut Option<(String, u64)>, done: &mut Vec<Step>, at: u64) {
    if let Some((name, since)) = now.take() {
        let ms = at.saturating_sub(since);
        done.push(Step { name, ms });
    }
}

impl Collector {
    /// Take in one line read at `at`. Example: (Step {重启后还在, 重启}, 0) -> 重启 goes on.
    pub fn add(&mut self, line: &Line, at: u64) {
        match line {
            Line::Stage { stage } => {
                close(&mut self.stage, &mut self.stages, at);
                self.stage = Some((stage.clone(), at));
            }
            Line::Step { test, step } => {
                let open = self.tests.entry(test.clone()).or_default();
                close(&mut open.now, &mut open.steps, at);
                open.now = Some((step.clone(), at));
            }
            Line::Metric { test, metric } => {
                let open = self.tests.entry(test.clone()).or_default();
                open.metrics.push(metric.clone());
            }
            Line::Result {
                test,
                result,
                reason,
            } => {
                let open = self.tests.entry(test.clone()).or_default();
                close(&mut open.now, &mut open.steps, at);
                if open.end.as_ref().is_none_or(|(worst, _)| result > worst) {
                    open.end = Some((*result, reason.clone()));
                }
            }
            Line::Machines { .. } => {}
            Line::End { run, .. } => self.run = run.clone().or(self.run.take()),
        }
    }

    /// The report at `at`. Every name of `asked` is in it: one without a result ended as
    /// `silent` says (its verdict and reason). Example: asked [重启后还在], nothing heard, silent
    /// (Fail, "没有给出结果") -> {重启后还在: Fail}.
    pub fn finish(mut self, asked: &[String], silent: (Verdict, &str), at: u64) -> Report {
        close(&mut self.stage, &mut self.stages, at);
        for name in asked {
            self.tests.entry(name.clone()).or_default();
        }
        let tests = self
            .tests
            .into_iter()
            .map(|(name, mut open)| {
                close(&mut open.now, &mut open.steps, at);
                let (result, reason) = open
                    .end
                    .unwrap_or_else(|| (silent.0, Some(silent.1.to_owned())));
                let report = TestReport {
                    result,
                    reason,
                    steps: open.steps,
                    metrics: open.metrics,
                };
                (name, report)
            })
            .collect();
        Report {
            run: self.run,
            stages: self.stages,
            tests,
        }
    }
}
