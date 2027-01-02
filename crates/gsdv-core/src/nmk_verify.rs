//! How a K delivers the cases of its step, and what gsdv recorded for each:
//!
//! - `--run TEST [--machine M]`: a test that can be run again. What `gsdv verify run` said of it on
//!   exactly the delivered code counts ([`ran`]); otherwise gsdv runs it itself ([`run`]) on the
//!   candidate (target branch plus the branch squashed);
//! - `--ui TEXT [--evidence FILE]…`: a UI case the K checked its own way; gsdv keeps the files;
//! - `--note TEXT`: nothing to run.
//!
//! Whatever passed, the M reads the code before it lands. It also says whether tests run again,
//! and which, when the target got other code since ([`NmkVerified::shown`]). The ledger keeps the run in flight
//! ([`NmkVerifyRun`]) and the proof of each delivered case ([`NmkVerified`]).
pub mod ran;
mod run;

use crate::nmk_spec::Case;
use crate::verify::{TestReport, Verdict};
use anyhow::Result;
pub use run::{RunAt, RunCase, RunJob, RunOutcome, case_result, run};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Largest evidence of one `--ui` case gsdv keeps.
pub const EVIDENCE_LIMIT: u64 = 50 * 1024 * 1024;

/// Why tests run: a K's delivery, or its M wants some to pass before the accepted change lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    /// The tests of a K's `result`, on trunk + its branch.
    Gate,
    /// The tests its M named at `accept` or `continue`, on the landing candidate.
    Land,
}

impl Purpose {
    /// Journal and digest name, e.g. Gate -> "gate".
    pub fn name(self) -> &'static str {
        match self {
            Self::Gate => "gate",
            Self::Land => "land",
        }
    }
}

/// How a K says it verified one case at `result`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkCaseClaim {
    /// gsdv runs this test, e.g. "tasks/重启后还在" on lab1.
    Run {
        /// Test name or command, e.g. "tasks/重启后还在".
        test: String,
        /// The machine it needs, e.g. Some("lab1"); None: this computer.
        machine: Option<String>,
    },
    /// A UI case, checked the K's own way.
    Ui {
        /// What it did and saw, e.g. "打开首屏，任务列表在".
        text: String,
        /// Absolute evidence files, e.g. ["/tmp/k5/home.png"]; may be empty.
        evidence: Vec<PathBuf>,
    },
    /// Verified by reading, in the K's words, e.g. "读代码确认只删下载产生的文件".
    Note(String),
}

/// What gsdv recorded for one delivered case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkCaseProof {
    /// A test gsdv runs.
    Run(Ran),
    /// A UI case the K checked.
    Ui {
        /// What it did and saw.
        text: String,
        /// Its files as gsdv keeps them, e.g. ["<store>/evidence/c12/r…/fe85/home.png"].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        evidence: Vec<String>,
    },
    /// The K's words; M reads the code.
    Note(String),
    /// Of an older gsdv: a command that passed on the candidate.
    Cmd(String),
    /// Of an older gsdv: the K's evidence from a machine.
    On {
        /// Machine name, e.g. "lab1".
        machine: String,
        /// Evidence files as gsdv keeps them.
        evidence: Vec<String>,
    },
}

/// A test delivered for a case, or named by the M, e.g. tasks/重启后还在 on lab1, passed in 34 s.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    /// What `--run` named.
    pub test: String,
    /// The machine; None: this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// What came of its last run; None until the first ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<CaseResult>,
}

/// What came of running a case's test, e.g. Fail "任务少了 3 个", stopped at 检查.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseResult {
    /// How it ended.
    pub verdict: Verdict,
    /// Why not passed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The last step it was in, e.g. "检查"; None: it printed none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// Milliseconds of all its steps, e.g. 34200.
    #[serde(default)]
    pub ms: u64,
    /// What it measured, e.g. ["启动用时 1.2 s"].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub numbers: Vec<String>,
    /// Directory of the run's logs and report, for `gsdv verify show`.
    #[serde(default)]
    pub out: String,
    /// The machine it ran on, e.g. Some("lab2") for a test handed in for "any"; None: this computer, or
    /// it did not get that far.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
}

impl CaseResult {
    /// Read off what a run reports of a test. Example: {Pass, steps 重启 300 + 检查 600} ->
    /// {Pass, step 检查, 900 ms}.
    fn new(report: &TestReport, out: &Path) -> Self {
        Self {
            verdict: report.result,
            reason: report.reason.clone(),
            step: report.steps.last().map(|step| step.name.clone()),
            ms: report.steps.iter().map(|step| step.ms).sum(),
            numbers: report
                .metrics
                .iter()
                .map(|metric| {
                    let value = (metric.value * 1000.0).round() / 1000.0;
                    format!("{} {value} {}", metric.name, metric.unit)
                        .trim_end()
                        .to_owned()
                })
                .collect(),
            out: out.to_string_lossy().into_owned(),
            machine: None,
        }
    }

    /// A result without a run, e.g. (Broken, "没有测试机 lab9").
    fn without_run(verdict: Verdict, reason: String, out: &Path) -> Self {
        Self {
            verdict,
            reason: Some(reason),
            step: None,
            ms: 0,
            numbers: Vec::new(),
            out: out.to_string_lossy().into_owned(),
            machine: None,
        }
    }

    /// Nothing came of the test, e.g. "没有给出结果".
    pub fn broken(reason: &str, out: &Path) -> Self {
        Self::without_run(Verdict::Broken, reason.to_owned(), out)
    }

    /// Whether the case may be delivered with it: it passed, or works and is perhaps slower.
    /// Example: Suspect -> true; Broken -> false.
    pub fn delivers(&self) -> bool {
        matches!(self.verdict, Verdict::Pass | Verdict::Suspect)
    }

    /// The result in words. Example: Fail at 检查 -> "没有通过：任务少了 3 个（停在「检查」）";
    /// Pass in 34 s with a number -> "通过，34.2 秒，启动用时 1.2 s".
    pub fn words(&self) -> String {
        let mut words = match self.verdict {
            Verdict::Pass => "通过",
            Verdict::Suspect => "能用，但可能变慢了",
            Verdict::Fail => "没有通过",
            Verdict::Broken => "没有测成",
        }
        .to_owned();
        if let Some(reason) = &self.reason {
            words.push_str(&format!("：{reason}"));
        }
        if let (false, Some(step)) = (self.delivers(), &self.step) {
            words.push_str(&format!("（停在「{step}」）"));
        }
        if self.delivers() && self.ms > 0 {
            words.push_str(&format!("，{:.1} 秒", self.ms as f64 / 1000.0));
        }
        for number in &self.numbers {
            words.push_str(&format!("，{number}"));
        }
        words
    }
}

impl Ran {
    /// The machine it ran on, before that the one named. Example: "any", which got lab2 -> Some("lab2").
    pub fn at(&self) -> Option<&str> {
        let ran = self.result.as_ref();
        let ran = ran.and_then(|ran| ran.machine.as_deref());
        ran.or(self.machine.as_deref())
    }

    /// The test and where it ran or runs, e.g. "tasks/重启后还在（lab1）"; on this computer only its name.
    pub fn name(&self) -> String {
        match self.at() {
            Some(machine) => format!("{}（{machine}）", self.test),
            None => self.test.clone(),
        }
    }
}

impl NmkCaseProof {
    /// Whether `other` delivers the same case the same way (a repeated `result`; fresh copies of
    /// the evidence and results do not count). Example: Run a on lab1 vs Run a on lab2 -> false.
    fn repeats(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Run(a), Self::Run(b)) => a.test == b.test && a.machine == b.machine,
            (Self::Ui { text: a, .. }, Self::Ui { text: b, .. })
            | (Self::Note(a), Self::Note(b)) => a == b,
            _ => false,
        }
    }

    /// The proof as its M and K read it. Example: Run on lab1, passed -> "--run
    /// tasks/重启后还在（lab1）：通过，34.2 秒"; Note -> "--note 读代码确认…".
    pub fn words(&self) -> String {
        let files = |evidence: &[String]| {
            if evidence.is_empty() {
                String::new()
            } else {
                format!("（证据：{}）", evidence.join(" "))
            }
        };
        match self {
            Self::Run(ran) => match &ran.result {
                Some(result) => format!("--run {}：{}", ran.name(), result.words()),
                None => format!("--run {}", ran.name()),
            },
            Self::Ui { text, evidence } => format!("--ui {text}{}", files(evidence)),
            Self::Note(note) => format!("--note {note}"),
            Self::Cmd(command) => format!("命令 {command}：通过"),
            Self::On { machine, evidence } => format!("在 {machine} 上验过{}", files(evidence)),
        }
    }
}

/// The proofs of a delivery, e.g. 55b0 by its test on tree 4be1, fe85 looked at by the K.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkVerified {
    /// The code it may land as, up to requirement documents: the tree its tests passed on, or the
    /// one its M let go on, e.g. "4be1…". None: no test, so nobody is asked before it lands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree: Option<String>,
    /// The landing candidate its M was told of and has not decided on: the target got other code
    /// since `tree`, or a test the M wanted did not simply pass. Its word makes it `tree`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
    /// Tests its M wanted to pass before it lands, e.g. [tasks/重启后还在 on lab1].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asked: Vec<Ran>,
    /// Proof of each case by ID, e.g. {"55b0": Run(…), "fe85": Ui{…}}.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cases: BTreeMap<String, NmkCaseProof>,
    /// What its M should mind when it reads the code, e.g. "改动全在测试路径（tests/e2e/a.sh 等）";
    /// None: nothing beyond the code itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
    /// The steps its joint acceptance waited for when it was delivered, each with the change that
    /// landed on it last, e.g. {"api#p1/t1/b2": Some("c130")}; a step checked off without one -> None.
    /// Empty: its step did no joint acceptance. None: recorded by an older gsdv, which kept none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<BTreeMap<String, Option<String>>>,
}

impl NmkVerified {
    /// What gsdv still has to run for it, e.g. [55b0: tasks/重启后还在 on lab1]; a test its M named
    /// goes by its own name.
    pub fn runs(&self) -> Vec<RunCase> {
        let one = |id: String, ran: &Ran| RunCase {
            id,
            test: ran.test.clone(),
            machine: ran.machine.clone(),
            command: false,
        };
        self.cases
            .iter()
            .filter_map(|(id, proof)| match proof {
                NmkCaseProof::Run(ran) if ran.result.is_none() => Some(one(id.clone(), ran)),
                NmkCaseProof::Cmd(command) if self.tree.is_none() => Some(RunCase {
                    id: id.clone(),
                    test: command.clone(),
                    machine: None,
                    command: true,
                }),
                _ => None,
            })
            .chain(
                self.asked
                    .iter()
                    .filter(|ran| ran.result.is_none())
                    .map(|ran| one(ran.name(), ran)),
            )
            .collect()
    }

    /// The M's go on what it was told of: it lands as that, without another question.
    /// Example: shown 9c03 -> tree 9c03; nothing shown -> as before.
    pub fn go_on(&mut self) {
        if let Some(shown) = self.shown.take() {
            self.tree = Some(shown);
        }
    }

    /// The M wants `tests` to pass first: they have no result until they ran.
    /// Example: [tasks] named a second time -> once, to run again.
    pub fn ask(&mut self, tests: Vec<Ran>) {
        self.shown = None;
        for test in tests {
            self.asked.retain(|ran| ran.name() != test.name());
            self.asked.push(test);
        }
    }

    /// Take in what came of a run. Example: {55b0: Pass} -> 55b0's proof holds it.
    pub fn record(&mut self, results: BTreeMap<String, CaseResult>) {
        for (id, result) in results {
            let case = match self.cases.get_mut(&id) {
                Some(NmkCaseProof::Run(ran)) => Some(ran),
                _ => self.asked.iter_mut().find(|ran| ran.name() == id),
            };
            if let Some(ran) = case {
                ran.result = Some(result);
            }
        }
    }

    /// Whether `cases` deliver the same proofs again, as a repeated `result` does.
    /// Example: {55b0: Run a} vs {55b0: Run a} -> true.
    pub fn repeats(&self, cases: &BTreeMap<String, NmkCaseProof>) -> bool {
        self.cases.len() == cases.len()
            && self
                .cases
                .iter()
                .all(|(id, proof)| cases.get(id).is_some_and(|other| proof.repeats(other)))
    }
}

/// Where a recorded run stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkVerifyState {
    /// Waiting to be started (again), e.g. after a restart.
    Queued,
    /// A background task runs it in this process.
    Running,
}

/// The run of a change in flight, written to the ledger before it starts: of one branch
/// head, e.g. the gate of c84 plan 0 at 9f1e2a.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkVerifyRun {
    /// Gate or Land.
    pub purpose: Purpose,
    /// Plan the delivery answers, e.g. 0.
    pub plan: u64,
    /// Delivered branch head it runs on, squashed onto the trunk, e.g. "9f1e2a".
    pub head: String,
    /// The `result` text, recorded with the delivery once a gate passes.
    pub text: String,
    /// The branch changes nothing against the trunk.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub empty: bool,
    /// The delivery's proofs, the tests still to pass here.
    pub verified: NmkVerified,
    /// Queued or running.
    pub state: NmkVerifyState,
    /// The attempt running it (`LineState::verifies_live` names the same); 0 while queued.
    #[serde(default)]
    pub attempt: u64,
    /// Runs gsdv itself could not carry out so far (checkout, git); the third pauses NMK.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub errors: u32,
}

/// Whether a name is one safe path segment (a change or run ID under `evidence/`).
/// Example: "c12" -> true; "../x" -> false; "" -> false.
pub fn safe_segment(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// Serde helper: leave a zero count out. Example: 0 -> true.
fn is_zero(count: &u32) -> bool {
    *count == 0
}

/// Match a K's case names to the step's cases: a name is the case ID, `STEP/ID` or the exact
/// title. Every case needs exactly one claim. Example: cases {55b0, fe85}, claims [55b0 run]
/// -> Err("缺 fe85 的验证方式；这个 step 的 case：55b0 …、fe85 …").
pub fn resolve(
    cases: &[Case],
    step: &str,
    claims: Vec<(String, NmkCaseClaim)>,
) -> Result<Vec<(String, NmkCaseClaim)>, String> {
    let listing = || {
        cases
            .iter()
            .map(|case| format!("{} {}", case.id, case.title))
            .collect::<Vec<_>>()
            .join("、")
    };
    let mut resolved: Vec<(String, NmkCaseClaim)> = Vec::new();
    for (name, claim) in claims {
        let id = name
            .strip_prefix(&format!("{step}/"))
            .unwrap_or(&name)
            .to_owned();
        let case = cases
            .iter()
            .find(|case| case.id == id || case.title == name.trim())
            .ok_or_else(|| {
                format!(
                    "这个 step 没有 case「{name}」；--case 写 case ID：{}",
                    listing()
                )
            })?;
        if resolved.iter().any(|(seen, _)| *seen == case.id) {
            return Err(format!(
                "case {} 写了两次；每条 case 只写一种验证方式",
                case.id
            ));
        }
        resolved.push((case.id.clone(), claim));
    }
    let missing: Vec<&str> = cases
        .iter()
        .filter(|case| !resolved.iter().any(|(id, _)| *id == case.id))
        .map(|case| case.id.as_str())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "缺 {} 的验证方式：一条 result 交齐全部 case，每条 case 用 --case ID 加 --run 测试 [--machine any]、--ui \"怎么看的，看到什么\"（只给 UI 用例）或 --note \"说明\" 之一交付。这个 step 的 case：{}。没过或没法验的不要交付：没做到就接着做，卡在别人那里用 `depend` 或 `ask`",
            missing.join("、"),
            listing()
        ));
    }
    Ok(resolved)
}

/// Copy one case's evidence into gsdv's store (the K's `$TMPDIR` goes with its worktree):
/// `<dir>/<file name>`, at most [`EVIDENCE_LIMIT`] in all. Returns the stored paths.
/// Example: ("/s/evidence/c12/r1/fe85", ["/tmp/k5/fe85.png"]) -> ["/s/evidence/c12/r1/fe85/fe85.png"].
pub async fn keep_evidence(dir: &Path, files: &[PathBuf]) -> Result<Vec<String>, String> {
    let mut total = 0;
    for file in files {
        let meta = tokio::fs::metadata(file)
            .await
            .map_err(|error| format!("证据文件 {} 读不到：{error}", file.display()))?;
        if !meta.is_file() {
            return Err(format!("证据 {} 不是文件", file.display()));
        }
        total += meta.len();
    }
    if total > EVIDENCE_LIMIT {
        return Err(format!(
            "一条 case 的证据超过 {} MB",
            EVIDENCE_LIMIT / 1024 / 1024
        ));
    }
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    let mut kept = Vec::new();
    let mut names = BTreeSet::new();
    for file in files {
        let name = file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "evidence".into());
        // Two files of the same name keep both.
        let name = if names.insert(name.clone()) {
            name
        } else {
            format!("{}-{name}", names.len())
        };
        let target = dir.join(&name);
        tokio::fs::copy(file, &target)
            .await
            .map_err(|error| format!("证据文件 {} 复制失败：{error}", file.display()))?;
        kept.push(target.to_string_lossy().into_owned());
    }
    Ok(kept)
}

/// Keeps a run going while it lives, e.g. one per running change in `LineState`; dropping it
/// (the change was cancelled, amended or delivered again, its workspace closed) ends the run.
pub type Keep = tokio::sync::watch::Sender<()>;
/// The run's side of a [`Keep`]: `changed()` returns once that was dropped.
pub type Kept = tokio::sync::watch::Receiver<()>;
