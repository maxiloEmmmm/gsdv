//! Agent RPC over the workspace's existing authenticated Unix hook socket.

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
    /// Any role: read the caller's own slice of the ledger. Limited to 3 calls per turn.
    Show {
        /// Narrow the view to one change, e.g. c4.
        #[serde(default)]
        change_id: Option<String>,
        /// M: the K portrait of this change instead of the change itself (`--workers`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        workers: bool,
    },
    /// Any role: print the caller's current role rules, the text a new session of it launches
    /// with (O-31). Not counted as a show.
    Rules,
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
        /// `--why TEXT`: the N's one plain line for the document change feed, e.g. "导出只保留
        /// CSV"; required (checked by the drain).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
    },
    /// N: add a sibling step to its task; the workspace N adds to any task (`仓库名#pppp/tttt`).
    SpecAddStep {
        /// Target task.
        task: String,
        /// New step title.
        title: String,
        /// New step body.
        body: String,
        /// `--why TEXT`: the N's one plain line for the document change feed, e.g. "导出只保留
        /// CSV"; required (checked by the drain).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
        /// `--coord NODE` (workspace N, TASK names a repository): the coordination task the new
        /// step belongs to; gsdv writes the repository's root, project and task, one line each
        /// pointing there, e.g. "ledger-core#2w35/tzqw".
        #[serde(default, skip_serializing_if = "Option::is_none")]
        coord: Option<String>,
    },
    /// Task N (project N for a task; the workspace N for what it still owns): delete a node;
    /// gsdv cancels the open changes on it.
    SpecDrop {
        /// The node to delete, e.g. "st1sss" or "shop#p1x2/t3k4".
        node: String,
        /// `--why TEXT`: the user's words for the feed, e.g. "用户：store 不做了"; required.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
    },
    /// N: record one standing fact or rule the user said; gsdv writes it into the `## 测试环境`
    /// or `## 约定` section of the node at `scope` and tells the Ks working below it at once.
    Fact {
        /// The fact in the user's words, one line, e.g. "测试机：lab-b".
        text: String,
        /// `--scope step|task|project` at or above the caller (default: the caller's own node);
        /// the workspace N and a repository N name a node, e.g. "shop-api#p1x2".
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<String>,
    },
    /// N: the target branches gsdv owns, as the user wants them: list them, or set (or
    /// `--unset`) one repository's (also its spec branch) or one step's own.
    Branch {
        /// A repository name or a step reference; None lists every repository.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        node: Option<String>,
        /// The branch to set, e.g. "release/1.0"; None with `unset` false shows the node's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        /// `--unset`: drop the setting (a step falls back to its repository, a repository to
        /// `origin/HEAD`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unset: bool,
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
        /// `--why TEXT`: the N's one plain line for the document change feed, e.g. "导出只保留
        /// CSV"; required (checked by the drain).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
    },
    /// Workspace N: add a project to a repository's spec.
    SpecAddProject {
        /// Repository name, e.g. `zettos-build`.
        repo: String,
        /// Project directory name (without the generated ID).
        name: String,
        /// Project root.md body.
        body: String,
        /// `--why TEXT`: the N's one plain line for the document change feed, e.g. "导出只保留
        /// CSV"; required (checked by the drain).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
    },
    /// Workspace N: add a task to a project (`仓库名#pppp`).
    SpecAddTask {
        /// Target project.
        project: String,
        /// Task name (without the generated ID and `task-`).
        name: String,
        /// Task file body.
        body: String,
        /// `--why TEXT`: the N's one plain line for the document change feed, e.g. "导出只保留
        /// CSV"; required (checked by the drain).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
    },
    /// N: the user's words changed the expected result of cases of an open change, so the work
    /// done for them is void; starts a new plan.
    Amend {
        /// Existing change owned by the source N.
        change_id: String,
        /// What changed in the document and how acceptance changes.
        text: String,
        /// `--invalidates CASE` (repeatable, required by the drain): titles or IDs of the cases
        /// whose expected result changed, e.g. ["实测 导出 case"].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        invalidates: Vec<String>,
    },
    /// N: accept a delivered round after the user approves it.
    Accept {
        /// Change reviewed by the user.
        change_id: String,
        /// Delivery round shown to the user.
        round: u64,
    },
    /// N: return a delivered round with what fails; gsdv redispatches.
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
    /// on a change; that N decides (a fix, or a new step) and answers M.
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
        /// Background, why it was split this way, what comes next.
        text: String,
    },
    /// The sender: withdraw its handoffs to a node that its N has not received yet.
    HandoffWithdraw {
        /// The node: `仓库名#id`, `仓库名` or the N's ID.
        node: String,
    },
    /// The change's source N: end the change for good (it is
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
    /// M: hold unfinished work with a reason until what it waits for is done: `--wait`
    /// changes or decisions, or `--user` (what only the user can do, relayed as a question to
    /// the change's N, answered there).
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
        /// `--user`: the reason is what only the user can do; gsdv asks the user through the
        /// change's N and releases the hold with the answer.
        #[serde(default)]
        user: bool,
    },
    /// M: one of gsdv's own holds on its change (a held landing, or a K that did not connect)
    /// can only clear after other changes or decisions: gsdv redoes the held action once they
    /// are all done; held again, it goes back to the N's inbox with the new reason.
    BlockHold {
        /// Change whose action gsdv holds, e.g. "c12".
        change_id: String,
        /// The held action: "land", "ready" or "ready:k3" (a change with several Ks not
        /// ready), e.g. "land".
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
    /// decisions (e.g. it asked the user, or forwarded a request): it leaves the N's inbox
    /// until all are done, then comes back with their outcomes.
    DependDecision {
        /// The decision addressed to the caller, e.g. "d40".
        decision_id: String,
        /// Changes or decisions it waits for, e.g. ["d46"]; replaces earlier ones.
        waits: Vec<String>,
    },
    /// K: deliver the committed assignment, every case of its step with how it was verified.
    Result {
        /// Assignment's change.
        change_id: String,
        /// What was done and how to use it.
        text: String,
        /// Current plan.
        plan: u64,
        /// `--case ID` with `--cmd`, `--on … --evidence …` or `--note`, e.g.
        /// [("55b0", Cmd("cargo test")), ("fe85", On{lab1, [/tmp/fe85.png]})]; gsdv resolves
        /// the names against the step.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        cases: Vec<(String, crate::nmk_verify::NmkCaseClaim)>,
    },
    /// Any role: what is on the test machines and who uses or waits for them.
    EnvShow {
        /// One machine, e.g. "lab1"; all when omitted.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },
    /// K: use a test machine with its candidate: gsdv probes it and, when its build does not
    /// hold the candidate, deploys a merged build (waiting until then; the worktree may go).
    EnvUse {
        /// Machine name, e.g. "lab1".
        machine: String,
    },
    /// K: register (or update) a component's deploy and probe commands on a machine, and/or
    /// machine variables; any K, last write wins.
    EnvSet {
        /// Machine name, e.g. "lab1".
        machine: String,
        /// Component, e.g. Some("svc"); None for variables only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<String>,
        /// `--deploy CMD`: runs in a gsdv checkout of the build, `{rev}` is its commit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        deploy: Option<String>,
        /// `--probe CMD`: read-only readiness check: succeeds only once the component serves,
        /// printing the commit it runs (`-dirty` for a dirty build).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        probe: Option<String>,
        /// `KEY=VALUE` machine variables, e.g. [("LAB1_URL", "http://10.0.0.5")].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        vars: Vec<(String, String)>,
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
    /// N: ask the user one question the documents and the intent cannot decide (a product
    /// behavior or an architecture-level choice); it is the only thing in the user's list.
    /// Answered with `answer` after the user replied.
    AskUser {
        /// The phenomenon in one plain line, e.g. "导出要不要同时给 Excel？".
        question: String,
        /// `--option` (repeatable): the choices, e.g. ["只要 CSV", "CSV 和 Excel"].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options: Vec<String>,
        /// `--recommend`: the N's recommended choice, one of the options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recommend: Option<String>,
        /// `--detail-file`: Markdown read by the calling CLI, e.g. the pseudocode of an
        /// architecture choice; the user reads it in the right panel.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// N: retry gsdv's held action on one of its changes once the cause is gone (a refused
    /// landing, a K that did not connect).
    Continue {
        /// The held change, e.g. "c84".
        change_id: String,
    },
}

/// Send one response to the calling agent, e.g. Ok({change_id: ...}).
pub type Reply = std::result::Result<Value, String>;

const HELP: &str = "\
Any role:
  gsdv nmk show [CHANGE]                       your slice of the ledger (max 3 per turn)
  gsdv nmk show --workers CHANGE               M: K portrait of CHANGE (counts as a show)
  gsdv nmk rules                               your current role rules as plain text (what a new
                                               session starts with); run it when a digest says so
  gsdv nmk overview [--panel ID] [--markdown]  Live Panel of the whole workspace's NMK state
                                               (graph, lanes, K activity, blocks, open changes)
N (requirement; every command takes effect at once):
  gsdv nmk ask-user QUESTION [--option A]... [--recommend A] [--detail-file F]
                                               one question the documents and the intent cannot decide (a
                                               product behavior or an architecture-level choice): one plain
                                               line, its choices and your pick; F is Markdown (the design or
                                               pseudocode) the user reads when clicking it. It is the only
                                               thing the user's list shows; answer it with `answer` after
                                               the user replied
  gsdv nmk withdraw DECISION REASON            withdraw your question to the user
  gsdv nmk submit development|smoke|research TEXT   development: step N only
  gsdv nmk start-steps [--parts]               task N: start all unfinished Steps; --parts also the
                                               unfinished Steps of its References parts (each Step N
                                               submits for itself)
  gsdv nmk notify TEXT [--to NODE,...]         repo/project/task N: tell running Ns below; --to
                                               only those nodes' Ns and the Ns between
  gsdv nmk fact TEXT [--scope step|task|project]
                                               a standing fact or rule the user said (test machine,
                                               account, temporary config, permission), one line in
                                               their words: gsdv writes it into that level's
                                               `## 测试环境` / `## 约定` (the same text before the
                                               first colon replaces the old line) and tells the Ks
                                               working below it at once; no new plan. Default: your
                                               own node; a narrower node's line wins over a wider one
  gsdv nmk branch [REPO|REPO#STEP [BRANCH|--unset]]
                                               the target branch gsdv keeps for a repository (also
                                               its spec branch) or one step, when the user asks to
                                               change it; without arguments lists them
  gsdv nmk amend CHANGE --invalidates CASE [--invalidates CASE]... TEXT
                                               only when the user's words change the expected result
                                               of a case: the work done for it is void (new plan).
                                               Other document edits need no amend
  gsdv nmk cancel CHANGE REASON                step N: drop your change for good (not landed; its K
                                               stops, its holds and questions go, waits on it are
                                               released; branch and commits stay)
  gsdv nmk spec edit NODE --old-file FILE --new-file FILE --why TEXT
  gsdv nmk spec add-step TASK --title TITLE --file FILE --why TEXT   TASK: your task, or REPO#pppp/tttt
  gsdv nmk spec drop NODE --why TEXT           task N: delete a step of your task (a project N a
                                               task of its project); gsdv cancels its open changes
                                               --why (every spec write): one plain line, at most 120
                                               characters, what changed and why; the user reads it in
                                               the document change feed and opens the diff
  gsdv nmk request NODE TEXT                   ask the N of another document (仓库名#id | 仓库名 | N ID) to change
                                               it (n-ws: ask the workspace N to create a node);
                                               the answer comes back to you
  gsdv nmk depend ID... --decision DECISION    a pending decision to you that can only be answered
                                               after IDs (open changes / pending decisions): it comes
                                               back with their outcomes once all landed / were answered
                                               or withdrawn; again replaces
  gsdv nmk accept CHANGE ROUND                 a delivery gsdv did not accept by itself
  gsdv nmk return CHANGE ROUND FEEDBACK
  gsdv nmk answer DECISION TEXT
  gsdv nmk continue CHANGE                     retry gsdv's held action on your change once its cause is gone
Workspace N (n-ws; no document; edits only nodes it created until handoff or their first change):
  gsdv nmk spec init REPO --file FILE --why TEXT          first root.md of a repository without a spec
  gsdv nmk spec add-project REPO --name NAME --file FILE --why TEXT
  gsdv nmk spec add-task REPO#pppp --name NAME --file FILE --why TEXT
  gsdv nmk spec add-step REPO#pppp/tttt --title TITLE --file FILE --why TEXT
  gsdv nmk spec add-step REPO --coord NODE --title TITLE --file FILE --why TEXT
                                               a step in another repository for coordination task
                                               NODE: gsdv writes that repository's root, project and
                                               task itself (the task cites NODE in its References)
  gsdv nmk fact TEXT --scope NODE              a standing fact for NODE (仓库名#pppp | 仓库名#pppp/tttt | 仓库名#ssssss)
  gsdv nmk branch REPO BRANCH                  a repository's target branch (needed before its first
                                               spec when it has no origin/HEAD)
  gsdv nmk spec edit NODE --old-file FILE --new-file FILE --why TEXT   a node it created and still owns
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
                                               path (infra/orbit-deploy[#id]); its N decides
  gsdv nmk await CHANGE
  gsdv nmk block CHANGE REASON [--worker K] (--wait ID... | --user)
                                               hold work. --wait (repeatable) an open change or pending
                                               decision: released once all landed / were answered or
                                               withdrawn. --user: REASON is what only the user can do (in
                                               plain words); gsdv asks the user through the change's N and
                                               releases it with the answer. One of them is required. A
                                               test machine is `env`, not a block
  gsdv nmk block CHANGE --hold land|ready[:K] --wait ID...
                                               gsdv's own hold on CHANGE (held landing, K not ready)
                                               that only clears after IDs: gsdv redoes it once when
                                               all are done; held again it is in the N's inbox with
                                               the new reason
  gsdv nmk accept CHANGE ROUND / return CHANGE ROUND FEEDBACK
                                               a round gsdv sent you to read its diff (only tests
                                               changed, or a --note case)
  gsdv nmk tell K TEXT [--change CHANGE]
K (worker):
  gsdv nmk progress CHANGE TEXT --plan PLAN
  gsdv nmk depend FIX --change CHANGE --plan PLAN
                                               FIX: a change (released when it lands) or a pending
                                               decision dX (released with its answer, or on withdrawal)
  gsdv nmk result CHANGE TEXT --plan PLAN (--case ID (--cmd CMD | --on MACHINE --evidence FILE... | --note TEXT))...
                                               every case of the step, each passed, with how:
                                               --cmd: gsdv runs CMD in a checkout of trunk + your branch
                                               (exit 0 passes; only `env set` variables are added);
                                               --on: evidence taken on MACHINE, whose build must hold
                                               your change (gsdv probes it; else `env use` first);
                                               --note: read, not run (M reads the diff). Not passed or
                                               not verifiable: do not deliver (keep working, `env use`,
                                               `depend` or `ask`)
  gsdv nmk env [MACHINE]                       machines, deployed components, maintainers, who uses them
  gsdv nmk env use MACHINE                     before verifying on MACHINE: gsdv probes it and, when its
                                               build lacks your branch, deploys one merged build for
                                               everyone waiting there; you wait (end the turn) until its
                                               probe reports that build (gsdv waits for the service to
                                               come up, never you)
  gsdv nmk env set MACHINE [COMPONENT --deploy CMD --probe CMD] [KEY=VALUE]...
                                               register a component once (any K; last write wins):
                                               --deploy runs in a gsdv checkout of the build ({rev} is
                                               its commit); --probe is read-only and is the readiness
                                               check: it succeeds only once the component serves and
                                               prints the commit it runs (`-dirty` suffix for a dirty
                                               build). Deploy failures, and a build whose probe does not
                                               come up in 10 min, come back to whoever registered them.
                                               KEY=VALUE: variables --cmd cases and deploys get
  gsdv nmk ask CHANGE QUESTION --plan PLAN
  gsdv nmk tell K TEXT [--change CHANGE]
K or M:
  gsdv nmk halt REASON

Run inside a gsdv-managed N, M or K. Quote each message as one argument.
Successful commands print one JSON value. Errors go to stderr.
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
    let command = parse(&words);
    // `rules` prints its text as is: the agent reads it, nothing parses it.
    let plain = matches!(command, Ok(Command::Rules));
    match command.and_then(call) {
        Ok(reply) => {
            match reply.get("rules").and_then(Value::as_str).filter(|_| plain) {
                Some(rules) => println!("{rules}"),
                None => println!("{reply}"),
            }
            0
        }
        Err(error) => {
            eprintln!("gsdv nmk: {error:#}");
            1
        }
    }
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

/// `result` flag naming one case; repeatable, each followed by how it was verified.
const CASE_FLAG: &str = "--case";

/// Read the `--case ID` groups of `result`, each with exactly one of `--cmd CMD`, `--on MACHINE
/// --evidence FILE...` or `--note TEXT`; evidence paths are made absolute here, in the K's own
/// directory. The other flags are returned.
/// Example: ["--case","55b0","--cmd","make t","--plan","0"] -> ([("55b0", Cmd("make t"))],
/// ["--plan","0"]).
fn case_claims(
    args: &[&str],
) -> Result<(Vec<(String, crate::nmk_verify::NmkCaseClaim)>, Vec<String>)> {
    use crate::nmk_verify::NmkCaseClaim;
    let mut claims: Vec<(String, Option<NmkCaseClaim>)> = Vec::new();
    let mut rest = Vec::new();
    let mut at = 0;
    let value = |at: usize, flag: &str| -> Result<String> {
        args.get(at + 1)
            .map(|value| (*value).to_owned())
            .with_context(|| format!("{flag} needs a value"))
    };
    let open = |claims: &mut Vec<(String, Option<NmkCaseClaim>)>, flag: &str| -> Result<()> {
        match claims.last() {
            Some((_, None)) => Ok(()),
            Some((id, Some(_))) => bail!(
                "case {id} already has its way of verification; {flag} needs its own --case ID before it"
            ),
            None => bail!("{flag} goes after --case ID"),
        }
    };
    while at < args.len() {
        match args[at] {
            CASE_FLAG => {
                if let Some((id, None)) = claims.last() {
                    bail!("case {id} needs --cmd, --on or --note");
                }
                claims.push((value(at, CASE_FLAG)?, None));
                at += 2;
            }
            "--cmd" => {
                open(&mut claims, "--cmd")?;
                let command = value(at, "--cmd")?;
                claims.last_mut().expect("open case").1 = Some(NmkCaseClaim::Cmd(command));
                at += 2;
            }
            "--note" => {
                open(&mut claims, "--note")?;
                let note = value(at, "--note")?;
                claims.last_mut().expect("open case").1 = Some(NmkCaseClaim::Note(note));
                at += 2;
            }
            "--on" => {
                open(&mut claims, "--on")?;
                let machine = value(at, "--on")?;
                at += 2;
                let mut evidence = Vec::new();
                while args.get(at) == Some(&"--evidence") {
                    let file = value(at, "--evidence")?;
                    let path = std::fs::canonicalize(&file)
                        .with_context(|| format!("evidence file {file}"))?;
                    evidence.push(path);
                    at += 2;
                }
                if evidence.is_empty() {
                    bail!("--on {machine} needs --evidence FILE (repeatable) right after it");
                }
                claims.last_mut().expect("open case").1 =
                    Some(NmkCaseClaim::On { machine, evidence });
            }
            "--evidence" => bail!("--evidence goes right after --on MACHINE"),
            other => {
                rest.push(other.to_owned());
                at += 1;
            }
        }
    }
    let claims = claims
        .into_iter()
        .map(|(id, claim)| {
            claim
                .map(|claim| (id.clone(), claim))
                .with_context(|| format!("case {id} needs --cmd, --on or --note"))
        })
        .collect::<Result<_>>()?;
    Ok((claims, rest))
}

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

/// Largest `--detail-file` of `ask-user`: it is saved in the ledger with the question.
const DETAIL_LIMIT: usize = 32 * 1024;

/// Read a bounded UTF-8 fragment in the calling CLI, e.g. an empty replacement file.
fn spec_fragment(path: &str) -> Result<String> {
    bounded_text(path, 256 * 1024, "spec fragment")
}

/// Read a UTF-8 file of at most `limit` bytes in the calling CLI; `what` names it in the
/// error. Example: ("d.md", 32 KiB, "--detail-file") on a 40 KiB file -> Err("--detail-file
/// exceeds 32 KiB").
fn bounded_text(path: &str, limit: usize, what: &str) -> Result<String> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(path)
        .with_context(|| format!("{what} {path}"))?
        .take(limit as u64 + 1)
        .read_to_string(&mut text)?;
    if text.len() > limit {
        bail!("{what} exceeds {} KiB", limit / 1024);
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

/// Parse `amend CHANGE` with its `--invalidates CASE` pairs anywhere and one TEXT.
/// Example: ("c3", ["--invalidates", "实测 导出 case", "导出改成 CSV"]) -> Amend { invalidates:
/// ["实测 导出 case"], text: "导出改成 CSV" }; ("c3", ["a", "b"]) -> Err.
fn amend(change: &str, rest: &[&str]) -> Result<Command> {
    let mut invalidates = Vec::new();
    let mut texts = Vec::new();
    let mut words = rest.iter();
    while let Some(word) = words.next() {
        if *word == "--invalidates" {
            let case = words.next().context("--invalidates needs a case title")?;
            invalidates.push((*case).to_owned());
        } else {
            texts.push(*word);
        }
    }
    let [text] = texts.as_slice() else {
        bail!("expected `amend CHANGE --invalidates CASE TEXT` (TEXT is one quoted argument)");
    };
    Ok(Command::Amend {
        change_id: change.to_owned(),
        text: (*text).to_owned(),
        invalidates,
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
        ["rules"] => Command::Rules,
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
            let options = flags(rest, &["--old-file", "--new-file", "--why"])?;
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
                why: options.get("--why").map(|why| text(why)),
            }
        }
        ["spec", "add-step", task, rest @ ..] => {
            let options = flags(rest, &["--title", "--file", "--why", "--coord"])?;
            Command::SpecAddStep {
                task: text(task),
                title: text(
                    options
                        .get("--title")
                        .context("--title TITLE is required")?,
                ),
                body: spec_fragment(options.get("--file").context("--file FILE is required")?)?,
                why: options.get("--why").map(|why| text(why)),
                coord: options.get("--coord").map(|coord| text(coord)),
            }
        }
        ["spec", "drop", node, rest @ ..] => Command::SpecDrop {
            node: text(node),
            why: flags(rest, &["--why"])?.get("--why").map(|why| text(why)),
        },
        ["fact", body, rest @ ..] => Command::Fact {
            text: text(body),
            scope: flags(rest, &["--scope"])?
                .get("--scope")
                .map(|scope| text(scope)),
        },
        ["branch"] => Command::Branch {
            node: None,
            branch: None,
            unset: false,
        },
        ["branch", node] => Command::Branch {
            node: Some(text(node)),
            branch: None,
            unset: false,
        },
        ["branch", node, "--unset"] => Command::Branch {
            node: Some(text(node)),
            branch: None,
            unset: true,
        },
        ["branch", node, branch] => Command::Branch {
            node: Some(text(node)),
            branch: Some(text(branch)),
            unset: false,
        },
        ["spec", "init", repo, rest @ ..] => {
            let options = flags(rest, &["--file", "--why"])?;
            Command::SpecInit {
                repo: text(repo),
                body: spec_fragment(options.get("--file").context("--file FILE is required")?)?,
                why: options.get("--why").map(|why| text(why)),
            }
        }
        ["spec", "add-project", repo, rest @ ..] => {
            let options = flags(rest, &["--name", "--file", "--why"])?;
            Command::SpecAddProject {
                repo: text(repo),
                name: text(options.get("--name").context("--name NAME is required")?),
                body: spec_fragment(options.get("--file").context("--file FILE is required")?)?,
                why: options.get("--why").map(|why| text(why)),
            }
        }
        ["spec", "add-task", project, rest @ ..] => {
            let options = flags(rest, &["--name", "--file", "--why"])?;
            Command::SpecAddTask {
                project: text(project),
                name: text(options.get("--name").context("--name NAME is required")?),
                body: spec_fragment(options.get("--file").context("--file FILE is required")?)?,
                why: options.get("--why").map(|why| text(why)),
            }
        }
        ["amend", change, rest @ ..] => amend(change, rest)?,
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
            "block --hold takes no REASON: the held action keeps gsdv's reason. Use `block CHANGE --hold land|ready[:K] --wait ID...`"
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
        ["run", ..] => bail!(
            "`run` was removed: deliver with `result`, each case with --cmd (gsdv runs it), --on (evidence from a test machine) or --note"
        ),
        ["result", change, body, rest @ ..] => {
            let (cases, rest) = case_claims(rest)?;
            let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
            let flags = flags(&rest, &["--plan"])?;
            Command::Result {
                change_id: text(change),
                text: text(body),
                plan: plan(&flags)?,
                cases,
            }
        }
        ["env"] => Command::EnvShow { machine: None },
        ["env", "use", machine] => Command::EnvUse {
            machine: text(machine),
        },
        ["env", "set", machine, rest @ ..] => {
            let mut component = None;
            let mut deploy = None;
            let mut probe = None;
            let mut vars = Vec::new();
            let mut words = rest.iter();
            while let Some(word) = words.next() {
                match *word {
                    "--deploy" => {
                        let command = words.next().context("--deploy CMD needs the command")?;
                        deploy = Some(text(command));
                    }
                    "--probe" => {
                        let command = words.next().context("--probe CMD needs the command")?;
                        probe = Some(text(command));
                    }
                    word if word.contains('=') => {
                        let (key, value) = word.split_once('=').expect("contains =");
                        if key.is_empty() {
                            bail!("expected KEY=VALUE, got {word:?}");
                        }
                        vars.push((text(key), text(value)));
                    }
                    word if component.is_none() && !word.starts_with("--") => {
                        component = Some(text(word));
                    }
                    word => bail!(
                        "expected COMPONENT, --deploy CMD, --probe CMD or KEY=VALUE, got {word:?}"
                    ),
                }
            }
            if component.is_none() && vars.is_empty() {
                bail!("env set MACHINE needs COMPONENT (with --deploy / --probe) or KEY=VALUE");
            }
            Command::EnvSet {
                machine: text(machine),
                component,
                deploy,
                probe,
                vars,
            }
        }
        ["env", "need" | "release", ..] => bail!(
            "`env need` / `env release` were removed: `env use MACHINE` before verifying on it; gsdv deploys and releases machines by itself"
        ),
        ["env", machine] => Command::EnvShow {
            machine: Some(text(machine)),
        },
        ["ask", change, question, rest @ ..] => Command::Ask {
            change_id: text(change),
            question: text(question),
            plan: plan(&flags(rest, &["--plan"])?)?,
        },
        ["ask-user", question, rest @ ..] => {
            let (options, rest) = repeated(rest, "--option");
            let flags = flags(&rest, &["--recommend", "--detail-file"])?;
            Command::AskUser {
                question: text(question),
                options: options.into_iter().map(text).collect(),
                recommend: flags.get("--recommend").map(|choice| text(choice)),
                detail: flags
                    .get("--detail-file")
                    .map(|path| bounded_text(path, DETAIL_LIMIT, "--detail-file"))
                    .transpose()?,
            }
        }
        ["continue", change] => Command::Continue {
            change_id: text(change),
        },
        _ => bail!("{HELP}"),
    })
}

/// Send a single RPC using the host-injected identity. Example: a rejected dispatch exits with the drain's error.
#[cfg(unix)]
pub fn call(command: Command) -> Result<Value> {
    // No NMK identity: point plain agents at `gsdv spec` instead of a missing token.
    if std::env::var_os(TOKEN_ENV).is_none_or(|token| token.is_empty()) {
        bail!("{NOT_NMK}");
    }
    call_with(TOKEN_ENV, command)
}

/// Send one command with the capability in `token_env`, e.g. a plain agent's
/// `GSDV_SPEC_TOKEN` for `gsdv spec add-step`.
#[cfg(unix)]
pub fn call_with(token_env: &str, command: Command) -> Result<Value> {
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
    };
    let frame = hook::encode_hook_frame(KEY, &serde_json::to_string(&request)?)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut stream = tokio::net::UnixStream::connect(endpoint)
                .await
                .context("connect to gsdv")?;
            stream.write_all(&frame).await.context("send command")?;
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
pub fn call(_: Command) -> Result<Value> {
    bail!("NMK requires a Unix socket")
}

/// Non-Unix builds have no socket.
#[cfg(not(unix))]
pub fn call_with(_: &str, _: Command) -> Result<Value> {
    bail!("NMK requires a Unix socket")
}

/// Decode a request and asynchronously write its drain-confirmed result back to the same Unix
/// connection; provider hook signals are acknowledged as soon as they are queued.
/// Example: ClaudeActivity -> `{"Ok":{}}` at once; dispatch -> the drain's reply.
#[cfg(unix)]
pub async fn serve(
    mut stream: tokio::net::UnixStream,
    data: &str,
    enqueue: impl FnOnce(Request, tokio::sync::oneshot::Sender<Reply>) -> bool,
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
            if !enqueue(request, sender) {
                Err("gsdv event loop is closed".into())
            } else if signal {
                Ok(Value::Object(Default::default()))
            } else {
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
