//! Agent RPC over the workspace's existing authenticated Unix hook socket.

mod progress;
pub use progress::Progress;

#[cfg(unix)]
use crate::hook;
use crate::{agent::AgentKind, nmk_model::NmkTaskKind};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// Framed hook key for one command and one JSON response line.
pub const KEY: &str = "nmk";
/// Opaque capability set by the host for one running agent.
pub const TOKEN_ENV: &str = "GSDV_NMK_TOKEN";
/// Rejection when the caller has no NMK identity, e.g. a plain agent asked to hand work to NMK.
pub const NOT_NMK: &str = "这是 gsdv 启动的 N/M/K 专用命令，你不是 NMK 角色；普通 agent 把工作交给 NMK 请按 `\"${GSDV_BIN:-gsdv}\" spec --help` 的流程（spec add-step / spec submit），不要寻找 token";

/// A call bound to a specific workspace and agent process. Example: a manager dispatches ch-1 to k-2.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// Workspace root injected by the host.
    pub workspace: PathBuf,
    /// Workspace-local stable agent id.
    pub agent_id: String,
    /// Process capability checked by the event owner, never included in replies or logs.
    pub token: String,
    /// Role-specific action and its parameters.
    pub command: Command,
    /// `--for-user TEXT`: one or two plain sentences telling the user what the command does
    /// and why, required when it becomes a draft for the user's `done`, e.g. "同意用 nas-lab-02
    /// 下载，失败先停下问你".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_user: Option<String>,
}

/// Operations accepted by the workspace registry, grouped by the role allowed to call them.
/// Example: one Submit from N creates one change; one Dispatch from M assigns one K.
#[derive(Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// Internal provider hook registration, e.g. SessionStart supplies Claude's live inbox.
    RegisterSession {
        /// Agent CLI that reported the session.
        kind: AgentKind,
        /// Native provider session identifier for resume and out-of-band messages.
        session_id: String,
        /// Local Claude inbox, when enabled by the provider.
        inbox: Option<PathBuf>,
    },
    /// Internal hook reporting whether a Claude turn is in progress.
    ClaudeActivity {
        /// True after a prompt or tool activity, false on Stop or SessionEnd.
        busy: bool,
    },
    /// Internal Claude UserPromptSubmit event containing the provider's actual prompt.
    ClaudePrompt {
        /// The provider session associated with the prompt.
        session_id: String,
        /// Provider-submitted prompt.
        prompt: String,
    },
    /// N: drop a draft by its change or decision ID.
    Discard {
        /// Draft target, e.g. c84 or d19.
        target: String,
    },
    /// Any role: read the caller's own slice of the ledger. Limited to 3 calls per turn.
    Show {
        /// Narrow the view to one change, e.g. c4.
        #[serde(default)]
        change_id: Option<String>,
        /// M: the K portrait of this change instead of the change itself (`--workers`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        workers: bool,
    },
    /// K or M: stop the whole workspace because the shared environment failed.
    Halt {
        /// Fault and the last completed operation.
        reason: String,
    },
    /// N: open a change for this node; development only from a step's N.
    Submit {
        /// Development, smoke, or research.
        kind: NmkTaskKind,
        /// What to do, referring to the already-written document.
        text: String,
    },
    /// Task N: start development for its unfinished Steps after a user request.
    StartSteps {
        /// `--parts`: also the unfinished Steps of its References parts (O-44), each Step N
        /// submitting for itself.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        parts: bool,
    },
    /// Repo, project or task N: tell the running Ns below it that its documents changed.
    Notify {
        /// What changed in which document.
        text: String,
        /// `--to NODE[,NODE…]` (O-56): only the Ns of these nodes below or among the parts,
        /// with the Ns between (the chain down to them); empty = every running N below.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        to: Vec<String>,
    },
    /// N: replace an exact fragment in an authorized requirement.
    SpecEdit {
        /// Target requirement.
        node: String,
        /// Existing fragment.
        old: String,
        /// Replacement fragment.
        new: String,
    },
    /// N: add a sibling step to its task; the workspace N adds to any task (`仓库名#pppp/tttt`).
    SpecAddStep {
        /// Target task.
        task: String,
        /// New step title.
        title: String,
        /// New step body.
        body: String,
    },
    /// Plain agent, after the user's `ok` in this turn: add a step to any task (2.11).
    AgentAddStep {
        /// Target task, e.g. "zettos-task#a1b2/c3d4".
        task: String,
        /// New step title.
        title: String,
        /// New step body.
        body: String,
    },
    /// Plain agent, after the user's `ok` in this turn: submit development for one step;
    /// the step's N is the change's source.
    AgentSubmit {
        /// Target step, e.g. "zettos-task#k3f9aa".
        step: String,
        /// Development instructions.
        text: String,
    },
    /// Workspace N: write the first root.md of a repository that has no spec yet.
    SpecInit {
        /// Repository name, e.g. `zettos-build`.
        repo: String,
        /// root.md body.
        body: String,
    },
    /// Workspace N: add a project to a repository's spec.
    SpecAddProject {
        /// Repository name, e.g. `zettos-build`.
        repo: String,
        /// Project directory name (without the generated ID).
        name: String,
        /// Project root.md body.
        body: String,
    },
    /// Workspace N: add a task to a project (`仓库名#pppp`).
    SpecAddTask {
        /// Target project.
        project: String,
        /// Task name (without the generated ID and `task-`).
        name: String,
        /// Task file body.
        body: String,
    },
    /// N: report a document edit for an open change; starts a new plan.
    Amend {
        /// Existing change owned by the source N.
        change_id: String,
        /// What changed in the document and how acceptance changes.
        text: String,
    },
    /// N: accept a delivered round after the user approves it.
    Accept {
        /// Change reviewed by the user.
        change_id: String,
        /// Delivery round shown to the user.
        round: u64,
    },
    /// N: return a delivered round with the user's feedback; gsdv redispatches.
    Return {
        /// Change reviewed by the user.
        change_id: String,
        /// Delivery round shown to the user.
        round: u64,
        /// The user's feedback, forwarded verbatim to the worker.
        feedback: String,
    },
    /// N answers a decision (d*), M answers a worker question (q*).
    Answer {
        /// Decision or question ID.
        id: String,
        /// The answer.
        text: String,
    },
    /// M: assign work to a K. Development names the K (`to`) or asks for a new one (`new`);
    /// other kinds without either let gsdv pick the K deterministically.
    Dispatch {
        /// Change to work on.
        change_id: String,
        /// Concrete work package for this K.
        text: String,
        /// Plan read from the digest; a stale plan is rejected.
        plan: u64,
        /// Explicit worker, or `None` for `new` or gsdv's pick.
        #[serde(default)]
        to: Option<String>,
        /// Create a new worker for this assignment (`--new`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        new: bool,
        /// Card name for the worker, e.g. "search smoke".
        #[serde(default)]
        label: Option<String>,
        /// Provider for a newly created worker.
        #[serde(default)]
        provider: Option<AgentKind>,
    },
    /// M: hand the current plan's results to the source N for acceptance.
    Review {
        /// Change being offered.
        change_id: String,
        /// Summary and evidence for the user.
        summary: String,
        /// Plan checked by M.
        plan: u64,
    },
    /// M: ask the source N (and its user) for a decision the documents do not settle.
    Escalate {
        /// Change the decision belongs to.
        change_id: String,
        /// Impact, options and recommendation.
        question: String,
    },
    /// M: tell another node's N about a defect or a needed companion change found while working
    /// on a change; that N decides with the user (a fix, or a new step) and answers M.
    Report {
        /// Change during which it was found.
        change_id: String,
        /// The node: a 6-character step ID, an N's ID, `仓库名` or `仓库名#id`.
        step: String,
        /// Symptom, reproduction and impact.
        text: String,
    },
    /// N: ask the N of another document (usually the project or task above) to change it.
    Request {
        /// The node whose document should change: `仓库名#id`, `仓库名` or the N's ID.
        node: String,
        /// What should change and why.
        text: String,
    },
    /// Workspace N, or the N that created the node (O-65): hand it over to its N with a note.
    Handoff {
        /// The node: `仓库名#id`, `仓库名` or the N's ID.
        node: String,
        /// Background, why it was split this way, what to discuss with the user next.
        text: String,
    },
    /// The sender: withdraw its handoffs to a node that its N has not received yet.
    HandoffWithdraw {
        /// The node: `仓库名#id`, `仓库名` or the N's ID.
        node: String,
    },
    /// The change's source N, with the user's confirmation: end the change for good (it is
    /// cancelled, not landed; its K stops, every item tied to it leaves every list).
    Cancel {
        /// Change to cancel.
        change_id: String,
        /// Why, as the user said it.
        reason: String,
    },
    /// M: retire a decision that no longer needs an answer.
    Withdraw {
        /// Decision ID.
        decision_id: String,
        /// Why it is obsolete.
        reason: String,
    },
    /// M: be woken by the next worker result on this change; the turn should end afterwards.
    Await {
        /// Change to watch.
        change_id: String,
    },
    /// M: hold unfinished work with a reason; it shows in the change's N pending list and
    /// only the user releases it ([Continue] or `done`).
    Block {
        /// Change containing the held work.
        change_id: String,
        /// Why, in M's words, for people only, e.g. "the shell needs both components".
        reason: String,
        /// Blocked worker, or M's own work when omitted.
        #[serde(default)]
        worker: Option<String>,
        /// `--wait`: changes or decisions it waits for, e.g. ["c11", "c13"]; gsdv releases it
        /// once all of them landed or were settled.
        #[serde(default)]
        waits: Vec<String>,
        /// `--user`: the reason is what the user must do; only the user releases it.
        #[serde(default)]
        user: bool,
    },
    /// M: one of gsdv's own holds on its change (a held Suite run, landing, or a K that did not
    /// connect) can only clear after other changes or decisions: gsdv redoes the held action
    /// once they are all done; held again, it is the user's with the new reason.
    BlockHold {
        /// Change whose action gsdv holds, e.g. "c12".
        change_id: String,
        /// The held action: "suite", "land", "ready" or "ready:k3" (a change with several Ks
        /// not ready), e.g. "suite".
        hold: String,
        /// `--wait`: changes or decisions it waits for, e.g. ["c2"]; replaces earlier ones.
        waits: Vec<String>,
    },
    /// M -> own K, or K -> peer K: a note copied to the ledger; M is not woken.
    Tell {
        /// Receiving K.
        to: String,
        /// Note text.
        text: String,
        /// Change the note is about.
        #[serde(default)]
        change_id: Option<String>,
    },
    /// K: save a checkpoint silently.
    Progress {
        /// Assignment's change.
        change_id: String,
        /// Evidence or status.
        text: String,
        /// Current plan.
        plan: u64,
    },
    /// K: declare that its current work needs a change from another step, or an answer to a
    /// pending decision (O-53).
    Depend {
        /// Prerequisite change or decision, e.g. "c7", "d24"; the ledger tells which.
        fix: String,
        /// Current assignment.
        change_id: String,
        /// Current assignment plan.
        plan: u64,
    },
    /// N: a pending decision addressed to it can only be answered after other changes or
    /// decisions (e.g. it forwarded a request and waits for its answer): it leaves the user's
    /// list until all are done, then comes back with their outcomes.
    DependDecision {
        /// The decision addressed to the caller, e.g. "d40".
        decision_id: String,
        /// Changes or decisions it waits for, e.g. ["d46"]; replaces earlier ones.
        waits: Vec<String>,
    },
    /// K: run the current step Suites against the committed assignment branch.
    Run {
        /// Assignment change ID.
        change_id: String,
        /// Current plan.
        plan: u64,
    },
    /// K: deliver the committed assignment to the Suite gate.
    Result {
        /// Assignment's change.
        change_id: String,
        /// What was done and how to use it.
        text: String,
        /// Current plan.
        plan: u64,
        /// Verdicts on the step's 实测 cases as written (`--case NAME=…`), e.g.
        /// [("op01", passed)]; gsdv resolves the names against the step.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        cases: Vec<(String, crate::nmk_contract::Reported)>,
    },
    /// K: ask M an execution question.
    Ask {
        /// Assignment's change.
        change_id: String,
        /// Question with options and recommendation.
        question: String,
        /// Current plan.
        plan: u64,
    },
    /// N: mark a local question pending; K: ask the source N about its requirement.
    AskN {
        /// Assignment's change.
        change_id: String,
        /// Question visible in the source N's reply list.
        question: String,
        /// Required for K's assignment; omitted for N's own question.
        plan: Option<u64>,
    },
}

/// Send one response to the calling agent, e.g. Ok({change_id: ...}).
pub type Reply = std::result::Result<Value, String>;

const HELP: &str = "\
Any role:
  gsdv nmk show [CHANGE]                       your slice of the ledger (max 3 per turn)
  gsdv nmk show --workers CHANGE               M: K portrait of CHANGE (counts as a show)
  gsdv nmk overview [--panel ID] [--markdown]  Live Panel of the whole workspace's NMK state
                                               (graph, lanes, K activity, blocks, open changes)
N (requirement):
  --for-user TEXT                              on any command that becomes a draft (accept, return,
                                               amend, answer always; the others until the user typed
                                               to you): one or two plain sentences, at most 120
                                               characters, saying what it does and why. The user reads
                                               it above your terminal before `done`; without it the
                                               draft is refused
  gsdv nmk ask-n CHANGE QUESTION               mark your own spoken question as awaiting reply
  gsdv nmk withdraw DECISION REASON            clear your obsolete local question
  gsdv nmk submit development|smoke|research TEXT   development: step N only
  gsdv nmk start-steps [--parts]               task N: start all unfinished Steps; --parts also the
                                               unfinished Steps of its References parts (each Step N
                                               submits for itself)
  gsdv nmk notify TEXT [--to NODE,...]         repo/project/task N: tell running Ns below; --to
                                               only those nodes' Ns and the Ns between
  gsdv nmk amend CHANGE TEXT
  gsdv nmk cancel CHANGE REASON                step N, user confirmed: drop your change for good (not
                                               landed; its K stops, its holds, questions and drafts go,
                                               waits on it are released; branch and commits stay)
  gsdv nmk spec edit NODE --old-file FILE --new-file FILE
  gsdv nmk spec add-step TASK --title TITLE --file FILE   TASK: your task, or REPO#pppp/tttt
  gsdv nmk request NODE TEXT                   ask the N of another document (仓库名#id | 仓库名 | N ID) to change
                                               it (n-ws: ask the workspace N to create a node);
                                               the answer comes back to you
  gsdv nmk depend ID... --decision DECISION    a pending decision to you that can only be answered
                                               after IDs (open changes / pending decisions): it leaves
                                               the user's list and comes back with their outcomes once
                                               all landed / were answered or withdrawn; again replaces
  gsdv nmk accept CHANGE ROUND
  gsdv nmk return CHANGE ROUND FEEDBACK
  gsdv nmk answer DECISION TEXT
Workspace N (n-ws; no document; edits only nodes it created until handoff or their first change):
  gsdv nmk spec init REPO --file FILE          first root.md of a repository without a spec
  gsdv nmk spec add-project REPO --name NAME --file FILE
  gsdv nmk spec add-task REPO#pppp --name NAME --file FILE
  gsdv nmk spec add-step REPO#pppp/tttt --title TITLE --file FILE
  gsdv nmk spec edit NODE --old-file FILE --new-file FILE   a node it created and still owns
  gsdv nmk handoff NODE TEXT                   hand a node (仓库名#id | 仓库名 | N ID) to its N with a note
  gsdv nmk handoff --withdraw NODE             withdraw your handoffs to NODE its N has not received yet
M (manager):
  gsdv nmk dispatch CHANGE TEXT --plan PLAN (--to K | --new) [--label NAME] [--provider codex|claude]
                                               development needs --to or --new; smoke/research may omit both
  gsdv nmk review CHANGE SUMMARY --plan PLAN
  gsdv nmk escalate CHANGE QUESTION
  gsdv nmk answer QUESTION TEXT
  gsdv nmk withdraw DECISION REASON
  gsdv nmk report CHANGE TARGET TEXT           defect or companion change found during CHANGE; TARGET is a
                                               step ID, N ID, 仓库名, 仓库名#id or the repository's relative
                                               path (infra/orbit-deploy[#id]); its N decides with the user
  gsdv nmk await CHANGE
  gsdv nmk block CHANGE REASON [--worker K] (--wait ID... | --user)
                                               hold work. --wait (repeatable) an open change or pending
                                               decision: released once all landed / were answered or
                                               withdrawn. --user: REASON is what the user must do; the
                                               user releases it. One of them is required; REASON is for
                                               people only. A shared device or environment is a lease,
                                               not a block
  gsdv nmk block CHANGE --hold suite|land|ready[:K] --wait ID...
                                               gsdv's own hold on CHANGE (held Suite run, landing, K
                                               not ready) that only clears after IDs: not the user's
                                               until then; gsdv redoes it once when all are done, held
                                               again it is the user's with the new reason
  gsdv nmk tell K TEXT [--change CHANGE]
K (worker):
  gsdv nmk progress CHANGE TEXT --plan PLAN
  gsdv nmk depend FIX --change CHANGE --plan PLAN
                                               FIX: a change (released when it lands) or a pending
                                               decision dX (released with its answer, or on withdrawal)
  gsdv nmk run CHANGE --plan PLAN             self-check: follow Suite progress until its verdict (Ctrl-C cancels)
  gsdv nmk discard TARGET
  gsdv nmk result CHANGE TEXT --plan PLAN [--case NAME=passed|failed[:reason]]...
                                               --case: your verdict on one 实测 case (NAME: STEP/CASE
                                               or CASE), found by operating the running system; once per case
  gsdv nmk ask CHANGE QUESTION --plan PLAN
  gsdv nmk ask-n CHANGE QUESTION --plan PLAN
  gsdv nmk tell K TEXT [--change CHANGE]
K or M:
  gsdv nmk halt REASON

Run inside a gsdv-managed N, M or K. Quote each message as one argument.
Successful commands print one JSON value. Errors go to stderr.

Suites (run, result gate, landing) call two targets of the project's root Makefile:
  make nmk-catalog                             stdout: {\"suites\":[{\"name\",\"cases\":[\"STEP/CASE\"],\"exclusive\":[KIND]}]}
  make nmk-run                                 env NMK_SUITE, NMK_OUTPUT_DIR, NMK_LEASE (held lease IDs)
                                               stdout: {\"cases\":{\"STEP/CASE\":{\"status\":\"passed|failed\",\"detail\",\"target\"}}}
Logs go to stderr. Exit 0 = ran (verdict in the JSON), 2 = input rejected (fails), other = no result
(retried once, then held for the user). A 实测 case (title `实测 … case`) has no Suite: the gate
judges it by result --case (unreported = missing); a step of only 实测 cases calls no make target.
Full contract: gsdv docs/nmk-suite-contract.md.
";

/// CLI entry point. Example: gsdv nmk show prints the caller's slice of the ledger.
pub fn run_cli(args: impl IntoIterator<Item = String>) -> i32 {
    let args: Vec<_> = args.into_iter().collect();
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    if matches!(words.as_slice(), ["--help" | "-h" | "help"]) {
        print!("{HELP}");
        return 0;
    }
    // Read-only and identity-free: any gsdv terminal (N, M, K, the user's shell) may ask.
    if let ["overview", rest @ ..] = words.as_slice() {
        return crate::nmk_overview::request::run_cli(rest);
    }
    let (words, for_user) = match for_user_flag(&words) {
        Ok(split) => split,
        Err(error) => {
            eprintln!("gsdv nmk: {error:#}");
            return 1;
        }
    };
    match parse(&words).and_then(|command| call(command, for_user)) {
        Ok(reply) => {
            println!("{reply}");
            0
        }
        Err(error) => {
            eprintln!("gsdv nmk: {error:#}");
            1
        }
    }
}

/// Take `--for-user TEXT` out of the words wherever it stands.
/// Example: ["answer","d1","x","--for-user","同意"] -> (["answer","d1","x"], Some("同意")).
fn for_user_flag<'a>(words: &[&'a str]) -> Result<(Vec<&'a str>, Option<String>)> {
    let mut rest = Vec::with_capacity(words.len());
    let mut for_user = None;
    let mut iter = words.iter();
    while let Some(word) = iter.next() {
        if *word == "--for-user" {
            let text = iter.next().context("--for-user needs TEXT")?;
            if for_user.replace((*text).to_owned()).is_some() {
                bail!("--for-user given twice");
            }
        } else {
            rest.push(*word);
        }
    }
    Ok((rest, for_user))
}

/// Split `--flag value` pairs off the end, e.g. ["--plan","2","--to","k3"] -> {plan:2, to:k3}.
fn flags<'a>(
    args: &[&'a str],
    allowed: &[&str],
) -> Result<std::collections::BTreeMap<&'a str, &'a str>> {
    let mut out = std::collections::BTreeMap::new();
    for pair in args.chunks(2) {
        match pair {
            [flag, value] if allowed.contains(flag) && !out.contains_key(flag) => {
                out.insert(*flag, *value);
            }
            _ => bail!(
                "unexpected arguments {pair:?}; allowed flags: {}",
                allowed.join(", ")
            ),
        }
    }
    Ok(out)
}

/// Dispatch switch that asks for a new worker.
const NEW_FLAG: &str = "--new";

/// Take a value-less switch out of `--flag value` pairs, e.g. ["--new","--plan","2"] ->
/// (true, ["--plan","2"]). Only flag positions count, so `--label --new` stays a label.
fn switch<'a>(args: &[&'a str], name: &str) -> (bool, Vec<&'a str>) {
    let mut found = false;
    let mut rest = Vec::with_capacity(args.len());
    let mut index = 0;
    while index < args.len() {
        if args[index] == name {
            found = true;
            index += 1;
            continue;
        }
        rest.extend(args[index..].iter().take(2));
        index += 2;
    }
    (found, rest)
}

/// `result` flag carrying a K's verdict on one 实测 case; repeatable.
const CASE_FLAG: &str = "--case";

/// Take every `name VALUE` pair out of `--flag value` pairs, e.g.
/// (["--case","a=passed","--plan","0","--case","b=failed"], "--case") ->
/// (["a=passed","b=failed"], ["--plan","0"]). A trailing `name` without value stays.
fn repeated<'a>(args: &[&'a str], name: &str) -> (Vec<&'a str>, Vec<&'a str>) {
    let mut values = Vec::new();
    let mut rest = Vec::with_capacity(args.len());
    for pair in args.chunks(2) {
        match pair {
            [flag, value] if *flag == name => values.push(*value),
            _ => rest.extend_from_slice(pair),
        }
    }
    (values, rest)
}

/// Read a required `--plan`, e.g. {"--plan": "2"} -> 2.
fn plan(flags: &std::collections::BTreeMap<&str, &str>) -> Result<u64> {
    flags
        .get("--plan")
        .context("--plan PLAN is required; copy it from the message")?
        .parse()
        .context("expected an unsigned plan")
}

/// Read a bounded UTF-8 fragment in the calling CLI, e.g. an empty replacement file.
fn spec_fragment(path: &str) -> Result<String> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(path)?
        .take(256 * 1024 + 1)
        .read_to_string(&mut text)?;
    if text.len() > 256 * 1024 {
        bail!("spec fragment exceeds 256 KiB");
    }
    Ok(text)
}

/// Parse a plain agent's `gsdv spec` write (2.11).
/// Example: ["add-step", "api#p1/t1", "--title", "X", "--file", "f.md"] -> AgentAddStep.
pub fn parse_agent(args: &[&str]) -> Result<Command> {
    if args.iter().any(|arg| arg.trim().is_empty()) {
        bail!("arguments must contain text");
    }
    Ok(match args {
        ["add-step", task, rest @ ..] => {
            let options = flags(rest, &["--title", "--file"])?;
            Command::AgentAddStep {
                task: (*task).to_owned(),
                title: (*options
                    .get("--title")
                    .context("--title TITLE is required")?)
                .to_owned(),
                body: spec_fragment(options.get("--file").context("--file FILE is required")?)?,
            }
        }
        ["submit", step, text] => Command::AgentSubmit {
            step: (*step).to_owned(),
            text: (*text).to_owned(),
        },
        _ => bail!(
            "expected `add-step REPO#PPPP/TTTT --title T --file F` or `submit REPO#STEP TEXT`"
        ),
    })
}

/// Parse one action. Example: dispatch c1 "verify IME" --plan 0 -> Dispatch.
fn parse(args: &[&str]) -> Result<Command> {
    if args.iter().any(|arg| arg.trim().is_empty()) {
        bail!("arguments must contain text");
    }
    let text = |value: &str| value.to_owned();
    Ok(match args {
        // The native Codex shell injects the thread it actually opened, after directory trust.
        // Reading that id here also works on a new idle thread before any model turn.
        ["connect"] => Command::RegisterSession {
            kind: AgentKind::Codex,
            session_id: std::env::var("CODEX_THREAD_ID").context("missing Codex thread id")?,
            inbox: None,
        },
        ["show"] => Command::Show {
            change_id: None,
            workers: false,
        },
        ["show", "--workers", change] => Command::Show {
            change_id: Some(text(change)),
            workers: true,
        },
        ["show", change] => Command::Show {
            change_id: Some(text(change)),
            workers: false,
        },
        ["halt", reason] => Command::Halt {
            reason: text(reason),
        },
        ["submit", kind, body] => Command::Submit {
            kind: serde_json::from_value(Value::from(*kind))
                .context("expected development, smoke or research")?,
            text: text(body),
        },
        ["submit", _, _, rest @ ..] => bail!(
            "unexpected arguments {rest:?}: submit takes no flags. `--node` was removed: each N submits for its own node, development only from a step's N"
        ),
        ["discard", target] => Command::Discard {
            target: text(target),
        },
        ["start-steps"] => Command::StartSteps { parts: false },
        ["start-steps", "--parts"] => Command::StartSteps { parts: true },
        ["notify", body, rest @ ..] => {
            let options = flags(rest, &["--to"])?;
            Command::Notify {
                text: text(body),
                to: options
                    .get("--to")
                    .map(|nodes| {
                        nodes
                            .split(',')
                            .map(str::trim)
                            .filter(|node| !node.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
            }
        }
        ["spec", "edit", node, rest @ ..] => {
            let options = flags(rest, &["--old-file", "--new-file"])?;
            Command::SpecEdit {
                node: text(node),
                old: spec_fragment(
                    options
                        .get("--old-file")
                        .context("--old-file FILE is required")?,
                )?,
                new: spec_fragment(
                    options
                        .get("--new-file")
                        .context("--new-file FILE is required")?,
                )?,
            }
        }
        ["spec", "add-step", task, rest @ ..] => {
            let options = flags(rest, &["--title", "--file"])?;
            Command::SpecAddStep {
                task: text(task),
                title: text(
                    options
                        .get("--title")
                        .context("--title TITLE is required")?,
                ),
                body: spec_fragment(options.get("--file").context("--file FILE is required")?)?,
            }
        }
        ["spec", "init", repo, rest @ ..] => {
            let options = flags(rest, &["--file"])?;
            Command::SpecInit {
                repo: text(repo),
                body: spec_fragment(options.get("--file").context("--file FILE is required")?)?,
            }
        }
        ["spec", "add-project", repo, rest @ ..] => {
            let options = flags(rest, &["--name", "--file"])?;
            Command::SpecAddProject {
                repo: text(repo),
                name: text(options.get("--name").context("--name NAME is required")?),
                body: spec_fragment(options.get("--file").context("--file FILE is required")?)?,
            }
        }
        ["spec", "add-task", project, rest @ ..] => {
            let options = flags(rest, &["--name", "--file"])?;
            Command::SpecAddTask {
                project: text(project),
                name: text(options.get("--name").context("--name NAME is required")?),
                body: spec_fragment(options.get("--file").context("--file FILE is required")?)?,
            }
        }
        ["amend", change, body] => Command::Amend {
            change_id: text(change),
            text: text(body),
        },
        ["accept", change, round] => Command::Accept {
            change_id: text(change),
            round: round.parse().context("expected an unsigned review round")?,
        },
        ["return", change, round, feedback] => Command::Return {
            change_id: text(change),
            round: round.parse().context("expected an unsigned review round")?,
            feedback: text(feedback),
        },
        ["answer", id, body] => Command::Answer {
            id: text(id),
            text: text(body),
        },
        ["dispatch", change, body, rest @ ..] => {
            let (new, rest) = switch(rest, NEW_FLAG);
            let flags = flags(&rest, &["--plan", "--to", "--label", "--provider"])?;
            Command::Dispatch {
                change_id: text(change),
                text: text(body),
                plan: plan(&flags)?,
                to: flags.get("--to").map(|v| text(v)),
                new,
                label: flags.get("--label").map(|v| text(v)),
                provider: flags.get("--provider").map(|v| v.parse()).transpose()?,
            }
        }
        ["review", change, summary, rest @ ..] => Command::Review {
            change_id: text(change),
            summary: text(summary),
            plan: plan(&flags(rest, &["--plan"])?)?,
        },
        ["escalate", change, question] => Command::Escalate {
            change_id: text(change),
            question: text(question),
        },
        ["report", change, step, body] => Command::Report {
            change_id: text(change),
            step: text(step),
            text: text(body),
        },
        ["request", node, body] => Command::Request {
            node: text(node),
            text: text(body),
        },
        ["handoff", "--withdraw", node] => Command::HandoffWithdraw { node: text(node) },
        ["handoff", node, body] => Command::Handoff {
            node: text(node),
            text: text(body),
        },
        ["cancel", change, reason] => Command::Cancel {
            change_id: text(change),
            reason: text(reason),
        },
        ["withdraw", decision, reason] => Command::Withdraw {
            decision_id: text(decision),
            reason: text(reason),
        },
        ["await", change] => Command::Await {
            change_id: text(change),
        },
        ["block", change, "--hold", hold, rest @ ..] => {
            let (waits, other) = repeated(rest, "--wait");
            if !other.is_empty() || waits.is_empty() {
                bail!(
                    "block CHANGE --hold ACTION takes one or more --wait ID and nothing else (got {rest:?})"
                );
            }
            Command::BlockHold {
                change_id: text(change),
                hold: text(hold),
                waits: waits.into_iter().map(text).collect(),
            }
        }
        ["block", _, _, rest @ ..] if rest.contains(&"--hold") => bail!(
            "block --hold takes no REASON: the held action keeps gsdv's reason. Use `block CHANGE --hold suite|land|ready[:K] --wait ID...`"
        ),
        ["block", change, reason, rest @ ..] => {
            let (user, rest) = switch(rest, "--user");
            // `--wait` repeats, one change or decision each.
            let mut worker = None;
            let mut waits = Vec::new();
            for pair in rest.chunks(2) {
                match pair {
                    ["--wait", id] => waits.push(text(id)),
                    ["--worker", agent] if worker.is_none() => worker = Some(text(agent)),
                    _ => bail!(
                        "unexpected arguments {pair:?}; allowed flags: --worker K, --wait ID (repeatable), --user"
                    ),
                }
            }
            Command::Block {
                change_id: text(change),
                reason: text(reason),
                worker,
                waits,
                user,
            }
        }
        ["tell", to, body, rest @ ..] => Command::Tell {
            to: text(to),
            text: text(body),
            change_id: flags(rest, &["--change"])?.get("--change").map(|v| text(v)),
        },
        ["progress", change, body, rest @ ..] => Command::Progress {
            change_id: text(change),
            text: text(body),
            plan: plan(&flags(rest, &["--plan"])?)?,
        },
        ["depend", rest @ ..] if rest.contains(&"--decision") => {
            let at = rest
                .iter()
                .position(|word| *word == "--decision")
                .unwrap_or_default();
            let decision = rest
                .get(at + 1)
                .filter(|word| !word.starts_with("--"))
                .context("--decision DECISION is required")?;
            let waits: Vec<String> = rest[..at]
                .iter()
                .chain(rest.get(at + 2..).unwrap_or_default())
                .map(|word| text(word))
                .collect();
            if let Some(flag) = waits.iter().find(|word| word.starts_with("--")) {
                bail!(
                    "unexpected flag {flag}: depend ID... --decision DECISION takes no other flags"
                );
            }
            if waits.is_empty() {
                bail!("depend --decision needs at least one ID it waits for");
            }
            Command::DependDecision {
                decision_id: text(decision),
                waits,
            }
        }
        ["depend", fix, rest @ ..] => {
            let options = flags(rest, &["--change", "--plan"])?;
            Command::Depend {
                fix: text(fix),
                change_id: text(
                    options
                        .get("--change")
                        .context("--change CHANGE is required")?,
                ),
                plan: plan(&options)?,
            }
        }
        ["run", change, rest @ ..] => Command::Run {
            change_id: text(change),
            plan: plan(&flags(rest, &["--plan"])?)?,
        },
        ["result", change, body, rest @ ..] => {
            let (cases, rest) = repeated(rest, CASE_FLAG);
            let flags = flags(&rest, &["--plan", CASE_FLAG])?;
            Command::Result {
                change_id: text(change),
                text: text(body),
                plan: plan(&flags)?,
                cases: cases
                    .into_iter()
                    .map(crate::nmk_contract::Reported::parse)
                    .collect::<std::result::Result<_, _>>()
                    .map_err(anyhow::Error::msg)?,
            }
        }
        ["ask", change, question, rest @ ..] => Command::Ask {
            change_id: text(change),
            question: text(question),
            plan: plan(&flags(rest, &["--plan"])?)?,
        },
        ["ask-n", change, question] => Command::AskN {
            change_id: text(change),
            question: text(question),
            plan: None,
        },
        ["ask-n", change, question, rest @ ..] => Command::AskN {
            change_id: text(change),
            question: text(question),
            plan: Some(plan(&flags(rest, &["--plan"])?)?),
        },
        _ => bail!("{HELP}"),
    })
}

/// Send a single RPC using the host-injected identity. Example: a rejected dispatch exits with the drain's error.
/// `for_user` is the `--for-user` text a draft carries.
#[cfg(unix)]
pub fn call(command: Command, for_user: Option<String>) -> Result<Value> {
    // No NMK identity: point plain agents at `gsdv spec` instead of a missing token.
    if std::env::var_os(TOKEN_ENV).is_none_or(|token| token.is_empty()) {
        bail!("{NOT_NMK}");
    }
    call_with(TOKEN_ENV, command, for_user)
}

/// Send one command with the capability in `token_env`, e.g. a plain agent's
/// `GSDV_SPEC_TOKEN` for `gsdv spec add-step`.
#[cfg(unix)]
pub fn call_with(token_env: &str, command: Command, for_user: Option<String>) -> Result<Value> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let required = |name| {
        std::env::var(name)
            .ok()
            .filter(|s| !s.is_empty())
            .with_context(|| format!("missing {name} in agent environment"))
    };
    let endpoint = required("GSDV_HOOK_ENDPOINT")?;
    let request = Request {
        workspace: required("GSDV_WORKSPACE_DIR")?.into(),
        agent_id: required("GSDV_AGENT_ID")?,
        token: required(token_env)?,
        command,
        for_user,
    };
    let follow = matches!(request.command, Command::Run { .. });
    let frame = hook::encode_hook_frame(KEY, &serde_json::to_string(&request)?)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut stream = tokio::net::UnixStream::connect(endpoint)
                .await
                .context("connect to gsdv")?;
            stream.write_all(&frame).await.context("send command")?;
            if follow {
                return progress::read_reply(stream)
                    .await?
                    .map_err(anyhow::Error::msg);
            }
            let mut bytes = Vec::new();
            stream
                .read_to_end(&mut bytes)
                .await
                .context("read command reply")?;
            let reply: Reply = serde_json::from_slice(&bytes).context("invalid gsdv reply")?;
            reply.map_err(anyhow::Error::msg)
        })
}

/// Report the transport availability on other platforms, e.g. --help still works on Windows.
#[cfg(not(unix))]
pub fn call(_: Command, _: Option<String>) -> Result<Value> {
    bail!("NMK requires a Unix socket")
}

/// Non-Unix builds have no socket.
#[cfg(not(unix))]
pub fn call_with(_: &str, _: Command, _: Option<String>) -> Result<Value> {
    bail!("NMK requires a Unix socket")
}

/// Decode a request and asynchronously write its drain-confirmed result back to the same Unix
/// connection; provider hook signals are acknowledged as soon as they are queued.
/// Example: ClaudeActivity -> `{"Ok":{}}` at once; dispatch -> the drain's reply.
#[cfg(unix)]
pub async fn serve(
    mut stream: tokio::net::UnixStream,
    data: &str,
    enqueue: impl FnOnce(Request, tokio::sync::oneshot::Sender<Reply>, Progress) -> bool,
) {
    use tokio::io::AsyncWriteExt;
    let reply = match serde_json::from_str::<Request>(data) {
        Ok(request) => {
            // Provider hooks (session binding, turn activity) are one-way signals; the hook
            // process must not wait for the UI drain, which under load takes seconds.
            let signal = matches!(
                request.command,
                Command::RegisterSession { .. } | Command::ClaudeActivity { .. }
            );
            let (sender, receiver) = tokio::sync::oneshot::channel();
            let (progress, diagnostics) = if matches!(request.command, Command::Run { .. }) {
                let (progress, diagnostics) = Progress::channel();
                (progress, Some(diagnostics))
            } else {
                (Progress::default(), None)
            };
            if !enqueue(request, sender, progress) {
                Err("gsdv event loop is closed".into())
            } else if signal {
                Ok(Value::Object(Default::default()))
            } else {
                if let Some(diagnostics) = diagnostics
                    && progress::forward(&mut stream, diagnostics).await.is_err()
                {
                    return;
                }
                receiver
                    .await
                    .unwrap_or_else(|_| Err("workspace closed before completion".into()))
            }
        }
        Err(error) => Err(format!("invalid NMK command: {error}")),
    };
    if let Ok(mut bytes) = serde_json::to_vec(&reply) {
        bytes.push(b'\n');
        let _ = stream.write_all(&bytes).await;
    }
}
