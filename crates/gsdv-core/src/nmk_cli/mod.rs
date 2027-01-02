//! `gsdv nmk`: the command set of NMK agents and its parser. Global flags come right after `nmk`
//! (`gsdv nmk --as k13 --json inbox`); each verb is parsed by the file of the role that owns it
//! (`common`, `main`, `n`, `m`, `k`; `plain` is a plain agent's `gsdv spec` write). The parsed
//! [`Command`] goes to the running gsdv over [`crate::nmk_socket`]; `help` is answered here.
mod common;
mod k;
mod m;
mod main;
mod n;
mod plain;
#[cfg(test)]
mod skills_test;

use crate::agent::AgentKind;
use crate::nmk_ledger::{Asked, Normal, Written};
use crate::nmk_socket::CallFlags;
use crate::nmk_verify::{NmkCaseClaim, Ran};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use common::StateFilter;
pub use plain::parse_agent;

/// Tests of one commit, e.g. [tasks] of 3f2a9c1.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct TestCode {
    /// The commit, e.g. "3f2a9c1…".
    pub commit: String,
    /// Its tree, e.g. "4be1…".
    pub tree: String,
    /// The tests, e.g. ["tasks/重启后还在"].
    pub tests: Vec<String>,
}

/// Every command an NMK agent (or its provider hook) sends, grouped by the role that may run
/// it. Example: `gsdv nmk --as k13 result "done" --case a1 --run tasks` -> Result.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// Provider hook: the agent's CLI session started, e.g. Codex thread "0199…".
    RegisterSession {
        /// Agent CLI that reported the session.
        kind: AgentKind,
        /// Native session identifier, for resume and nudges.
        session_id: String,
        /// Claude's inbox socket, when the provider published one.
        inbox: Option<PathBuf>,
    },
    /// Any role: the caller's role rules as plain text (K: `--as kNN rules`).
    Rules,
    /// Any role: who gsdv takes the caller for, e.g. "m1:k13 (K of m1, NS Main)".
    Whoami,
    /// Any role: NS, agents and counts, e.g. `status --all`.
    Status {
        /// `--ns NS`: one NS; None for the caller's.
        ns: Option<String>,
        /// `--all`: every NS.
        all: bool,
    },
    /// Any role: what is left to do, checked against the documents, e.g. `todo --all`.
    Todo {
        /// `--ns NS`: one NS; None for the caller's scope (an M's own, a K its M's, else the NS).
        ns: Option<String>,
        /// `--all`: every NS.
        all: bool,
    },
    /// Any role: changes with state, K and marks, e.g. `changes --m m1 --state all`.
    Changes {
        /// `--ns NS`: one NS; None for the caller's (every NS with `--m` / `--n`).
        ns: Option<String>,
        /// `--m M`: one M's changes.
        m: Option<String>,
        /// `--n N`: the changes of the M that N is bound to.
        n: Option<String>,
        /// `--state open|landed|all`, open by default.
        state: StateFilter,
    },
    /// Any role: one change in full (snapshot, amendments, results, reviews), e.g. "c34".
    Change {
        /// The change.
        change: String,
    },
    /// Any role: the document tree (unfinished nodes), or one node.
    Docs {
        /// One node, e.g. "shop#p1/t1".
        node: Option<String>,
        /// `--ns NS`: the nodes owned by M of that NS.
        ns: Option<String>,
        /// `--all`: finished nodes too.
        all: bool,
    },
    /// Any role: pending questions for the user.
    Questions {
        /// `--ns NS`: one NS; None for the caller's.
        ns: Option<String>,
        /// `--mine`: only the caller's (an M's include its K's).
        mine: bool,
        /// `--all`: every NS, closed ones too.
        all: bool,
    },
    /// Any role: one question in full, e.g. "d155".
    Question {
        /// The question.
        id: String,
    },
    /// Any role: the tail of the event journal, newest last, e.g. `log c34 -n 20`.
    Log {
        /// `C`: rows about one change.
        change: Option<String>,
        /// `--agent A`, e.g. "m1" (with its K) or "m1:k13".
        agent: Option<String>,
        /// `-n N`, e.g. 50.
        limit: Option<usize>,
    },
    /// Any role: the whole workspace as one Markdown page.
    Overview,
    /// Any role: the caller's conversation before a new session replaced it, e.g. `history
    /// --before 73112`.
    History {
        /// `--before N`: what is older than position N, as the last page said.
        before: Option<u64>,
    },
    /// Main: create an NS, N or M the user agreed to, e.g. `m new billing`.
    New {
        /// What.
        what: NewWhat,
        /// Its name; an NS's is its ID too, e.g. "search".
        name: String,
    },
    /// Main: call its NS, an M or an N without a document something else, e.g. `m rename m1 billing`.
    Rename {
        /// What.
        what: NewWhat,
        /// Its ID, an NS's also its name, e.g. "m1".
        id: String,
        /// Its new name.
        name: String,
    },
    /// Main: remove another NS, by ID or name, e.g. `ns remove search`.
    NsRemove {
        /// The NS.
        ns: String,
    },
    /// Main, an N for itself: bind an N to an M, e.g. `bind n1 m2`.
    Bind {
        /// The N, e.g. "n1".
        n: String,
        /// The M, e.g. "m2".
        m: String,
    },
    /// Main, an N for itself: remove an N–M binding, e.g. `unbind n1 m2`.
    Unbind {
        /// The N.
        n: String,
        /// The M.
        m: String,
    },
    /// Main, N: answer a question that is its own, e.g. `answer d155 "用 CSV"` / `--yes` / `--no R`.
    Answer {
        /// The question, e.g. "d155".
        id: String,
        /// The answer.
        body: AnswerBody,
    },
    /// Main, an N for a node without an M: hand a document node to an M, e.g. `assign shop#p1/t1
    /// m2` / `assign shop#p1/t1 --new billing`.
    Assign {
        /// The node.
        node: String,
        /// The M.
        to: AssignTo,
    },
    /// Main, N: the user begins a document and what is under it, or leaves it alone, e.g.
    /// `unlist shop-old n4` / `relist shop-old`: rows of tab N of the caller's NS.
    Listing {
        /// Nodes and N, e.g. ["shop-old", "n4"].
        items: Vec<String>,
        /// Put them back; false takes them off.
        on: bool,
    },
    /// `joint web#a1b2c3 --wait api#d4e5f6 --wait dev#g7h8i9` / `joint web#a1b2c3 --off`.
    Joint {
        /// The step that tries the parts of the feature together.
        step: String,
        /// The steps it waits for; none for `--off`.
        parts: Vec<String>,
    },
    /// `activate shop#p1/t1` / `deactivate shop#p1/t1/a1b2c3`.
    Activate {
        /// The node.
        node: String,
        /// Begin it; false leaves it alone.
        on: bool,
    },
    /// Main: stop an M; with open changes only by `--force`, e.g. `m stop m1 --force`.
    MStop {
        /// The M, e.g. "m1".
        m: String,
        /// The user agreed to leave its open changes where they are.
        force: bool,
    },
    /// Main: start a stopped M again (`m start M`).
    MStart {
        /// The M, e.g. "m1".
        m: String,
    },
    /// Main or N: replace an exact fragment of a node's body.
    SpecEdit {
        /// The node, e.g. "a1b2c3".
        node: String,
        /// Existing fragment.
        old: String,
        /// Replacement fragment.
        new: String,
        /// `--why`: one line for the document change feed.
        why: Option<String>,
    },
    /// Main or N: add a step to a task, or (`--coord`) to a repository for a coordination task.
    SpecAddStep {
        /// The task (`仓库名#pppp/tttt`), or the repository with `--coord`.
        task: String,
        /// Step title.
        title: String,
        /// Step body.
        body: String,
        /// `--why`.
        why: Option<String>,
        /// `--coord NODE`: the coordination task the new step belongs to.
        coord: Option<String>,
    },
    /// Main or N: add a task to a project (`仓库名#pppp`).
    SpecAddTask {
        /// The project.
        project: String,
        /// Task name.
        name: String,
        /// Task body.
        body: String,
        /// `--why`.
        why: Option<String>,
    },
    /// Main or N: add a project to a repository.
    SpecAddProject {
        /// Repository name.
        repo: String,
        /// Project name.
        name: String,
        /// Project root.md body.
        body: String,
        /// `--why`.
        why: Option<String>,
    },
    /// Main or N: the first root.md of a repository without a spec.
    SpecInit {
        /// Repository name.
        repo: String,
        /// root.md body.
        body: String,
        /// `--why`.
        why: Option<String>,
    },
    /// Main or N: delete a step, task or project; its open changes are cancelled.
    SpecDrop {
        /// The node.
        node: String,
        /// `--why`.
        why: Option<String>,
    },
    /// Main or N: commit the uncommitted files of a `docs/` folder in the user's checkout.
    SpecDocs {
        /// The repository or project whose folder it is; a task or step means its project.
        node: String,
        /// `--why`.
        why: Option<String>,
    },
    /// Main or N: cancel a change for good (branch kept).
    Cancel {
        /// The change.
        change: String,
        /// Why, in the user's words.
        reason: String,
    },
    /// N: a standing fact the user said, written into NODE's `## 测试环境` / `## 约定`.
    Fact {
        /// The fact, one line, e.g. "测试机：lab-b".
        text: String,
        /// `--scope NODE`.
        scope: String,
    },
    /// N: standing facts that no longer hold go out of NODE's `## 测试环境` / `## 约定`.
    DropFacts {
        /// Their text before the first colon, e.g. ["测试机"].
        keys: Vec<String>,
        /// `--scope NODE`.
        scope: String,
        /// `--why`, for the feed and the mail.
        why: Option<String>,
    },
    /// N: list, set or unset the target branch of a repository or a step.
    Branch {
        /// A repository or a step; None lists them.
        node: Option<String>,
        /// The branch to set, e.g. "release/1.0".
        branch: Option<String>,
        /// `--unset`.
        unset: bool,
        /// `--from BASE`: create a missing branch from BASE.
        from: Option<String>,
    },
    /// N: the user's words changed the expected result of cases of a change.
    Amend {
        /// The change.
        change: String,
        /// What changed.
        text: String,
        /// `--invalidates CASE` (repeatable).
        invalidates: Vec<String>,
    },
    /// M: accept a round gsdv handed it to read the diff.
    Accept {
        /// The change.
        change: String,
        /// The round, e.g. 2.
        round: u64,
        /// `--run TEST [--machine M]…` (repeatable): to pass before it lands.
        tests: Vec<Ran>,
    },
    /// M: send such a round back to its K.
    Return {
        /// The change.
        change: String,
        /// The round.
        round: u64,
        /// What to change.
        feedback: String,
    },
    /// M or K: read the inbox (marks it read).
    Inbox,
    /// M: open a development change on a step.
    Start {
        /// The step, e.g. "shop#p1/t1/a1b2c3".
        node: String,
    },
    /// M: what K `k` works on (`--none`: nothing); returns each change's worktree.
    Declare {
        /// The K label, e.g. "k13".
        k: String,
        /// Its changes; empty with `--none`.
        changes: Vec<String>,
    },
    /// M: every K declaration of the M.
    Declarations,
    /// M or K: a question straight into the user's 待确认.
    Ask {
        /// One plain line.
        question: String,
        /// `--option` (repeatable).
        options: Vec<String>,
        /// `--recommend`: one of the options.
        recommend: Option<String>,
        /// `--detail-file`: Markdown read by the calling CLI.
        detail: Option<String>,
        /// `--change C`: the change it is about (a K with several changes must name it).
        change: Option<String>,
    },
    /// Main, M or K: withdraw a question that no longer needs an answer.
    Withdraw {
        /// The question, e.g. "d155".
        id: String,
        /// Why.
        reason: String,
    },
    /// M: hold work on a change until changes land or questions are settled.
    Block {
        /// The change.
        change: String,
        /// Why, for people.
        reason: String,
        /// `--wait ID` (repeatable, at least one).
        waits: Vec<String>,
    },
    /// M: gsdv's held landing of a change waits for other changes / questions.
    BlockHold {
        /// The change.
        change: String,
        /// `--wait ID` (repeatable, at least one).
        waits: Vec<String>,
    },
    /// M: go on with gsdv's held action on a change: its cause is gone, or it may land.
    Continue {
        /// The change.
        change: String,
        /// `--run TEST [--machine M]…` (repeatable): to pass before it lands.
        tests: Vec<Ran>,
    },
    /// M or K: stop the whole workspace (disk full, toolchain broken).
    Halt {
        /// The fault.
        reason: String,
    },
    /// K: the worktree of one of its changes (built or rebuilt idempotently).
    Worktree {
        /// The change; may be left out when the K has one.
        change: Option<String>,
    },
    /// K: deliver, every case of the step with how it was verified.
    Result {
        /// What was done.
        text: String,
        /// `--case ID` with `--run`, `--ui` or `--note`.
        cases: Vec<(String, NmkCaseClaim)>,
        /// `--change C`.
        change: Option<String>,
    },
    /// K: wait for changes to land or questions to be answered.
    Depend {
        /// Changes or questions; empty: the open changes of the step's prerequisites.
        ids: Vec<String>,
        /// `--change C`.
        change: Option<String>,
    },
    /// K (`gsdv verify run … --machine`): tests of a commit for the queue for the test machines.
    HandIn {
        /// The commit and the tests.
        code: TestCode,
        /// The machines they need at the same time, the one under test first.
        machines: Vec<Asked>,
        /// `--minutes`: longest one of them may take; None: not said.
        minutes: Option<u64>,
        /// What the scripts of these tests say of them; empty where the workspace runs its tests itself.
        written: BTreeMap<String, Written>,
        /// `--why`: why only the machine named does; None: none is named.
        only: Option<String>,
        /// `--keep`: minutes the K keeps the machine when one did not pass; 0: none.
        keep: u64,
        /// `--broken`: the code is broken on purpose, this is what it was before; they run there after it.
        normal: Option<Normal>,
        /// The change in whose worktree the code is, e.g. "c34".
        change: String,
    },
    /// K (`gsdv verify borrow`): machines for itself.
    Borrow {
        /// The machines, as above.
        machines: Vec<Asked>,
        /// For how long.
        minutes: u64,
        /// What for.
        why: String,
        /// `--test T`…: what it wants to run there, built before it gets them; None: nothing.
        code: Option<TestCode>,
        /// `--change C`.
        change: Option<String>,
    },
    /// K (`gsdv verify extend`): a borrowed machine for longer, once.
    Extend {
        /// The job, e.g. "t13".
        job: String,
        /// How many minutes more.
        minutes: u64,
    },
    /// K (`gsdv verify return`): a job is no longer wanted; its machine goes back.
    GiveBack {
        /// The job.
        job: String,
    },
    /// K (`gsdv verify run … --on T`): what it has borrowed as this job.
    Borrowed {
        /// The job, e.g. "t13".
        job: String,
    },
    /// Any role: the queue for the test machines.
    Queue,
    /// Main: a waiting job goes to the front, e.g. `queue --first t12`.
    QueueFirst {
        /// The job.
        job: String,
    },
    /// Main: stop the queue, with what runs, or let it go on, e.g. `queue --stop`.
    QueueStop {
        /// Stop it; false lets it go on.
        stop: bool,
    },
    /// Plain agent (`gsdv spec add-step`), after the user's `ok`: add a step to a task.
    PlainAddStep {
        /// The task, e.g. "shop-task#a1b2/c3d4".
        task: String,
        /// Step title.
        title: String,
        /// Step body.
        body: String,
    },
    /// Plain agent (`gsdv spec submit`), after the user's `ok`: hand a step to an M.
    PlainSubmit {
        /// The step, e.g. "shop-task#k3f9aa".
        step: String,
        /// What to develop.
        text: String,
        /// `--m M`: the M the user chose; needed when the step's M is ambiguous.
        m: Option<String>,
    },
}

/// What `new` creates and `rename` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NewWhat {
    /// An NS with its main dialogue.
    Ns,
    /// An N in the caller's NS.
    N,
    /// An M in the caller's NS.
    M,
}

/// The M of an `assign`, e.g. M("m2").
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AssignTo {
    /// This one.
    M(String),
    /// `--new NAME`: one created for it, e.g. "billing".
    New(String),
}

/// The answer to a question, e.g. Text("用 CSV"), or Yes / No to a "which M" item.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerBody {
    /// The conclusion in words.
    Text(String),
    /// `--yes [NAME]`: what the item recommends, or a new M; NAME names the new one, e.g.
    /// Some("billing").
    Yes(Option<String>),
    /// `--no REASON`: no M for now.
    No(String),
}

impl Command {
    /// The verb as typed, for replies, e.g. BlockHold -> "block", MStop -> "m stop".
    pub fn verb(&self) -> &'static str {
        match self {
            Self::RegisterSession { .. } => "register-session",
            Self::Rules => "rules",
            Self::Whoami => "whoami",
            Self::Status { .. } => "status",
            Self::Todo { .. } => "todo",
            Self::Changes { .. } => "changes",
            Self::Change { .. } => "change",
            Self::Docs { .. } => "docs",
            Self::Questions { .. } => "questions",
            Self::Question { .. } => "question",
            Self::Log { .. } => "log",
            Self::Overview => "overview",
            Self::History { .. } => "history",
            Self::New { what, .. } => match what {
                NewWhat::Ns => "ns new",
                NewWhat::N => "n new",
                NewWhat::M => "m new",
            },
            Self::Rename { what, .. } => match what {
                NewWhat::Ns => "ns rename",
                NewWhat::N => "n rename",
                NewWhat::M => "m rename",
            },
            Self::NsRemove { .. } => "ns remove",
            Self::Bind { .. } => "bind",
            Self::Unbind { .. } => "unbind",
            Self::Answer { .. } => "answer",
            Self::Assign { .. } => "assign",
            Self::Listing { on: false, .. } => "unlist",
            Self::Listing { on: true, .. } => "relist",
            Self::Joint { .. } => "joint",
            Self::Activate { on: true, .. } => "activate",
            Self::Activate { on: false, .. } => "deactivate",
            Self::MStop { .. } => "m stop",
            Self::MStart { .. } => "m start",
            Self::SpecEdit { .. } => "spec edit",
            Self::SpecAddStep { .. } => "spec add-step",
            Self::SpecAddTask { .. } => "spec add-task",
            Self::SpecAddProject { .. } => "spec add-project",
            Self::SpecInit { .. } => "spec init",
            Self::SpecDrop { .. } => "spec drop",
            Self::SpecDocs { .. } => "spec docs",
            Self::Cancel { .. } => "cancel",
            Self::Fact { .. } | Self::DropFacts { .. } => "fact",
            Self::Branch { .. } => "branch",
            Self::Amend { .. } => "amend",
            Self::Accept { .. } => "accept",
            Self::Return { .. } => "return",
            Self::Inbox => "inbox",
            Self::Start { .. } => "start",
            Self::Declare { .. } => "declare",
            Self::Declarations => "declarations",
            Self::Ask { .. } => "ask",
            Self::Withdraw { .. } => "withdraw",
            Self::Block { .. } | Self::BlockHold { .. } => "block",
            Self::Continue { .. } => "continue",
            Self::Halt { .. } => "halt",
            Self::Worktree { .. } => "worktree",
            Self::Result { .. } => "result",
            Self::Depend { .. } => "depend",
            Self::HandIn { .. } => "verify run",
            Self::Borrow { .. } => "verify borrow",
            Self::Extend { .. } => "verify extend",
            Self::GiveBack { .. } => "verify return",
            Self::Borrowed { .. } => "verify borrowed",
            Self::Queue => "queue",
            Self::QueueFirst { .. } => "queue --first",
            Self::QueueStop { stop: true } => "queue --stop",
            Self::QueueStop { stop: false } => "queue --go",
            Self::PlainAddStep { .. } => "spec add-step",
            Self::PlainSubmit { .. } => "spec submit",
        }
    }

    /// A provider hook signal, acknowledged before the drain handles it, e.g.
    /// RegisterSession -> true; Whoami -> false.
    pub fn is_signal(&self) -> bool {
        matches!(self, Self::RegisterSession { .. })
    }

    /// Whether it only reads the ledger (allowed while NMK is paused), e.g. Changes -> true,
    /// Inbox -> false (reading marks mail read).
    pub fn reads_only(&self) -> bool {
        matches!(
            self,
            Self::Rules
                | Self::Whoami
                | Self::Status { .. }
                | Self::Todo { .. }
                | Self::Changes { .. }
                | Self::Change { .. }
                | Self::Docs { .. }
                | Self::Questions { .. }
                | Self::Question { .. }
                | Self::Log { .. }
                | Self::Overview
                | Self::History { .. }
                | Self::Declarations
                | Self::Borrowed { .. }
                | Self::Queue
        )
    }
}

const HELP: &str = "\
Usage: gsdv nmk [--as kNN] [--json] COMMAND …
  --as kNN   a K inside its M runs every command with its name, e.g. gsdv nmk --as k13 inbox
  --json     reply with JSON instead of compact text
Replies to an M or a K end with 「未读 N 条」.

Any role (read-only):
  help [c|n|m|k | COMMAND]                 this text, that role's rules, or one command's usage
  rules                                    your role's rules (K: --as kNN rules)
  whoami                                   who gsdv takes you for
  status [--ns NS | --all]                 NS, N, M rows (K, unread, open changes, 停摆 / 空转)
  todo [--ns NS | --all]                   unticked steps not started, waiting, without an M; open changes
  changes [--ns NS] [--m M] [--n N] [--state open|landed|all]
                                           changes with state, K, unread and marks
  change C                                 everything about one change
  docs [NODE] [--ns NS] [--all]            document tree, owner M per node (unfinished unless --all)
  questions [--ns NS] [--mine] [--all]     questions waiting for the user
  question D                               one question in full
  log [C | --agent ID] [-n N]              the journal's tail, newest last
  overview                                 the whole workspace as Markdown
  queue                                    test machines: what runs there, who waits and why
  history [--before N]                     your conversation before the CLI or provider changed (K: --as kNN history)
Read commands: 20 per minute per caller, each K name its own count.
Main dialogue (c), each once the user said yes in your conversation:
  assign NODE M | assign NODE --new NAME   hand a document node to an M, or to a new one
  activate NODE | deactivate NODE          begin it and what is under it, or leave it alone
  joint STEP --wait STEP… | joint STEP --off
                                           STEP tries the feature's parts together once those steps landed
  unlist NODE|N… | relist NODE|N…          off the lists of your NS, or back; files stay as they are
  m new NAME | n new NAME | ns new NAME    create an M or N in your NS; an NS, or a removed one of that name back
  m rename M NAME | n rename N NAME | ns rename NS NAME
                                           only the name, of your NS and what is in it; IDs stay
  ns remove NS                             another NS, by ID or name; its documents and conversations stay
  bind N M | unbind N M
  m stop M [--force] | m start M           --force: also with open changes
Main dialogue (c), N: a question of yours (`questions --mine`), once settled with the user:
  answer D TEXT | answer D --yes [NAME] | answer D --no REASON
                                           which M gets a document: M's ID, --yes or --no
Main dialogue (c):
  queue --first T                          a waiting job for the test machines goes to the front
  queue --stop | queue --go                end what runs on the test machines and start nothing, or go on
  withdraw D REASON
  cancel C REASON
  spec …, fact, branch, amend              as N
N:
  spec edit NODE --old-file F --new-file F --why T
  spec add-step REPO#PPPP/TTTT --title T --file F --why T
  spec add-step REPO --coord NODE --title T --file F --why T
  spec add-task REPO#PPPP --name N --file F --why T
  spec add-project REPO --name N --file F --why T
  spec init REPO --file F --why T
  spec drop NODE --why T
  spec docs NODE --why T                   commit the uncommitted docs/ files of a repository or project to its spec branch
  fact TEXT --scope NODE                   a line of the same key (the text before its colon) is replaced
  fact --drop KEY [--drop KEY]… --scope NODE --why T
                                           those lines no longer hold: they go, the open changes below hear of it
  branch [REPO|REPO#STEP [BRANCH [--from BASE] | --unset]]
  amend C --invalidates CASE [--invalidates CASE]… TEXT
  cancel C REASON
  activate NODE | deactivate NODE          the user said to begin it (with what is under it), or not to
  joint STEP --wait STEP… | joint STEP --off
                                           STEP tries the feature's parts together once those steps landed; any NS
  unlist NODE|N… | relist NODE|N…          your document or below: off the N list, or back; files stay
  assign NODE M | assign NODE --new NAME   once the user said yes; only a node without an M
  bind N M | unbind N M                    N is you
M:
  inbox
  start NODE                               open a development change on a step
  declare kNN C… | declare kNN --none      what a K works on; prints each worktree
  declarations
  ask QUESTION [--option A]… [--recommend A] [--detail-file F] [--change C]
  withdraw D REASON
  accept C ROUND [--run TEST [--machine M]…]…   a round gsdv handed you to read: it lands, after these passed
  return C ROUND FEEDBACK                  or back to its K
  block C REASON --wait ID…
  block C --hold land --wait ID…
  continue C [--run TEST [--machine M]…]…   go on with what gsdv holds, or wait no longer; a landing after these passed
  halt REASON
K (always with --as kNN):
  inbox
  worktree [C | --change C]
  result TEXT (--case ID (--run TEST [--machine M]… | --ui TEXT [--evidence FILE]… | --note TEXT))… [--change C]
  depend [ID…] [--change C]
  (tests on a machine: `gsdv verify --as kNN run|borrow|extend|return`, see `gsdv verify --help`)
  ask QUESTION [--option A]… [--recommend A] [--detail-file F] [--change C]
  withdraw D REASON
  halt REASON
";

/// CLI entry point. Example: `gsdv nmk --as k13 inbox` -> prints k13's mail and the unread
/// line, 0; a refused command -> the reason on stderr, 1.
pub fn run_cli(args: impl IntoIterator<Item = String>) -> i32 {
    let args: Vec<String> = args.into_iter().collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (flags, words) = match global_flags(&words) {
        Ok(found) => found,
        Err(error) => {
            eprintln!("gsdv nmk: {error:#}");
            return 1;
        }
    };
    if let Some(text) = help(words) {
        return match text {
            Ok(text) => {
                print!("{text}");
                0
            }
            Err(error) => {
                eprintln!("gsdv nmk: {error:#}");
                1
            }
        };
    }
    let json = flags.json;
    let reply = parse(words).and_then(|command| crate::nmk_socket::call(command, flags));
    if reply.is_ok() {
        drop_fragments(words, &std::env::temp_dir());
    }
    match reply {
        Ok(Value::String(text)) => {
            println!("{text}");
            0
        }
        Ok(reply) => {
            println!("{reply}");
            0
        }
        // With `--json` a refusal from gsdv is already a JSON object: printed as is.
        Err(error) if json && error.to_string().starts_with('{') => {
            eprintln!("{error}");
            1
        }
        Err(error) => {
            eprintln!("gsdv nmk: {error:#}");
            1
        }
    }
}

/// Delete the fragment files of a `spec` command that went through, those in the agent's own
/// temporary folder `tmp`: they are in the document now, and an agent that had to clean up after
/// each edit ran `rm` on paths of variables, which its CLI stops to ask about.
/// Example: ["spec", "edit", "a1b2c3", "--old-file", "$TMPDIR/o", …] -> $TMPDIR/o is gone;
/// a file of the repository stays.
fn drop_fragments(words: &[&str], tmp: &Path) {
    let Ok(tmp) = tmp.canonicalize() else {
        return;
    };
    if words.first() != Some(&"spec") {
        return;
    }
    for pair in words.windows(2) {
        if let ["--old-file" | "--new-file" | "--file", path] = pair
            && let Ok(path) = Path::new(path).canonicalize()
            && path.starts_with(&tmp)
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Split the global flags off the front, e.g. ["--as", "k13", "--json", "inbox"] ->
/// ({as_k: k13, json}, ["inbox"]); a malformed K name -> Err.
fn global_flags<'a, 'b>(words: &'b [&'a str]) -> Result<(CallFlags, &'b [&'a str])> {
    let mut flags = CallFlags::default();
    let mut at = 0;
    loop {
        match words.get(at..) {
            Some(["--as", k, ..]) => {
                if !crate::nmk_ledger::is_k_label(k) {
                    bail!("--as takes a K name: k and digits, e.g. --as k13 (got {k:?})");
                }
                flags.as_k = Some((*k).to_owned());
                at += 2;
            }
            Some(["--as"]) => bail!("--as needs a K name, e.g. --as k13"),
            Some(["--json", ..]) => {
                flags.json = true;
                at += 1;
            }
            _ => return Ok((flags, &words[at..])),
        }
    }
}

/// `help [ROLE | COMMAND]`, answered without gsdv; None for any other command. Example: [] or
/// ["help"] -> the command list; ["help", "k"] -> k.md; ["help", "result"] -> its usage line;
/// ["help", "x"] -> Err.
fn help(words: &[&str]) -> Option<Result<String>> {
    use crate::nmk_ledger::AgentRole;
    Some(match words {
        [] | ["help" | "--help" | "-h"] => Ok(HELP.to_owned()),
        ["help", role] => match *role {
            "c" | "main" => Ok(AgentRole::Main.rules().to_owned()),
            "n" => Ok(AgentRole::N.rules().to_owned()),
            "m" => Ok(AgentRole::M.rules().to_owned()),
            "k" => Ok(crate::nmk_ledger::K_RULES.to_owned()),
            verb => usage(verb).ok_or_else(|| {
                anyhow::anyhow!(
                    "no role or command {verb:?}: help c|n|m|k (c is the main dialogue) or help COMMAND"
                )
            }),
        },
        _ => return None,
    })
}

/// The lines of [`HELP`] about one command, each once; None when it has none.
/// Example: "result" -> "result TEXT (--case ID …"; "nope" -> None.
fn usage(verb: &str) -> Option<String> {
    let mut found: Vec<&str> = Vec::new();
    for line in HELP.lines() {
        let line = line.trim();
        let about = line
            .split(" | ")
            .any(|form| form.split_whitespace().next() == Some(verb));
        if about && !found.contains(&line) {
            found.push(line);
        }
    }
    (!found.is_empty()).then(|| found.join("\n") + "\n")
}

/// Parse one command after the global flags; each role's file knows its verbs.
/// Example: ["declare", "k13", "c34"] -> Declare; ["show"] -> Err with the command list; ["panel",
/// "open"] -> Err naming `gsdv panel`.
pub fn parse(args: &[&str]) -> Result<Command> {
    if args.iter().any(|arg| arg.trim().is_empty()) {
        bail!("arguments must contain text");
    }
    // Told only that it is unknown here, an agent concluded that gsdv has no panels.
    if let Some(verb @ ("panel" | "watch" | "chart-check" | "lease" | "verify")) =
        args.first().copied()
    {
        bail!(
            "`{verb}` is a command of gsdv itself: `\"${{GSDV_BIN:-gsdv}}\" {verb} …`, without `nmk`"
        );
    }
    common::parse(args)
        .or_else(|| main::parse(args))
        .or_else(|| n::parse(args))
        .or_else(|| m::parse(args))
        .or_else(|| k::parse(args))
        .unwrap_or_else(|| bail!("unknown command {:?}\n{HELP}", args.join(" ")))
}

/// Split `--flag value` pairs, each allowed flag at most once, e.g. (["--ns","main"], ["--ns"])
/// -> {"--ns": "main"}; an unknown flag -> Err naming the allowed ones.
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

/// Take a value-less switch out of the words, e.g. (["--all","--ns","x"], "--all") -> (true,
/// ["--ns","x"]).
fn switch<'a>(args: &[&'a str], name: &str) -> (bool, Vec<&'a str>) {
    let rest: Vec<&str> = args.iter().copied().filter(|word| *word != name).collect();
    (rest.len() != args.len(), rest)
}

/// Take every `name VALUE` pair out of the words, e.g. (["--wait","c1","--wait","d2"],
/// "--wait") -> (["c1","d2"], []); a trailing `name` without value stays.
fn repeated<'a>(args: &[&'a str], name: &str) -> (Vec<&'a str>, Vec<&'a str>) {
    let mut values = Vec::new();
    let mut rest = Vec::with_capacity(args.len());
    let mut at = 0;
    while at < args.len() {
        if args[at] == name && at + 1 < args.len() {
            values.push(args[at + 1]);
            at += 2;
        } else {
            rest.push(args[at]);
            at += 1;
        }
    }
    (values, rest)
}

/// The `--run TEST [--machine M]…` groups an M adds to `accept` or `continue`; nothing else may be
/// there. Example: ["--run", "tasks", "--machine", "x86"] -> [tasks on an x86 machine]; ["now"] -> Err.
fn tests(args: &[&str]) -> Result<Vec<Ran>> {
    let mut tests: Vec<Ran> = Vec::new();
    let (pairs, left) = args.as_chunks::<2>();
    for [flag, value] in pairs {
        match (*flag, tests.last_mut()) {
            ("--run", _) => tests.push(Ran {
                test: (*value).to_owned(),
                machines: Vec::new(),
                result: None,
            }),
            ("--machine", Some(ran)) => ran.machines.push(machine(value)),
            ("--machine", None) => bail!("--machine goes after --run TEST"),
            _ => bail!("unexpected {flag}: only `--run TEST [--machine M]…` may follow"),
        }
    }
    match left {
        [] => Ok(tests),
        [word, ..] => bail!("unexpected {word}: only `--run TEST [--machine M]…` may follow"),
    }
}

/// What one `--machine` says the machine has to be. Example: "ui, x86" -> "ui,x86"; "any" -> "any".
fn machine(value: &str) -> String {
    crate::nmk_ledger::condition(crate::nmk_ledger::words(value))
}

/// Split leading positional words from the `--flag` words after them, e.g. ["c4", "done",
/// "--case", "a"] -> (["c4", "done"], ["--case", "a"]).
fn positionals<'a, 'b>(args: &'b [&'a str]) -> (&'b [&'a str], &'b [&'a str]) {
    let at = args
        .iter()
        .position(|word| word.starts_with("--"))
        .unwrap_or(args.len());
    args.split_at(at)
}

/// An optional flag value as text, e.g. ({"--ns": "main"}, "--ns") -> Some("main").
fn text_of(flags: &std::collections::BTreeMap<&str, &str>, name: &str) -> Option<String> {
    flags.get(name).map(|value| (*value).to_owned())
}

/// Largest `--detail-file` of `ask`: it is kept in the ledger with the question.
const DETAIL_LIMIT: usize = 32 * 1024;

/// Read a spec fragment file (at most 256 KiB) in the calling CLI, e.g. "new.md" -> its text.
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

/// A delivery round number, e.g. "2" -> 2; "x" -> Err.
fn round(word: &str) -> Result<u64> {
    word.parse().context("expected an unsigned delivery round")
}
