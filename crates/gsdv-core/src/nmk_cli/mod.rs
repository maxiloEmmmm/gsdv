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
use crate::nmk_model::NmkTaskKind;
use crate::nmk_socket::CallFlags;
use crate::nmk_verify::NmkCaseClaim;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

pub use common::StateFilter;
pub use plain::parse_agent;

/// Every command an NMK agent (or its provider hook) sends, grouped by the role that may run
/// it. Example: `gsdv nmk --as k13 result "done" --case a1 --cmd "make t"` -> Result.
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
    /// Provider hook: whether a Claude turn is in progress, e.g. Stop -> false.
    ClaudeActivity {
        /// True after a prompt or tool activity, false on Stop or SessionEnd.
        busy: bool,
    },
    /// Provider hook: a sub-agent of the session (a K inside its M) finished, e.g. Claude
    /// SubagentStop with agent_id "a5d1…". The M's next turn is fed by it, not a spin.
    SubagentStop,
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
    /// Any role: changes with state, K and marks, e.g. `changes --m m1 --state all`.
    Changes {
        /// `--ns NS`: one NS; None for the caller's (every NS with `--m` / `--n`).
        ns: Option<String>,
        /// `--m M`: one M's changes.
        m: Option<String>,
        /// `--n N`: the changes N requested and those of the M it is bound to.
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
    /// Any role: the overview Live Panel of the whole workspace.
    Overview {
        /// `--panel ID`: the panel to update.
        panel: Option<String>,
        /// `--markdown`: print the Markdown instead of showing a panel.
        markdown: bool,
    },
    /// Main: a proposal the user confirms in 待确认, e.g. `propose bind n1 m2 "…"`.
    Propose {
        /// What it does.
        what: Proposal,
        /// One line why.
        reason: String,
    },
    /// Main: answer the NS's focus question, e.g. `answer d155 "用 CSV"` / `--yes` / `--no R`.
    Answer {
        /// The question, e.g. "d155".
        id: String,
        /// The answer.
        body: AnswerBody,
    },
    /// Main: hand a document node to an M, e.g. `assign shop#p1/t1 m2`.
    Assign {
        /// The node.
        node: String,
        /// The M.
        m: String,
    },
    /// Main: stop an M (`m stop M`); with open changes it asks the user first.
    MStop {
        /// The M, e.g. "m1".
        m: String,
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
    /// Main or N: request a smoke or research of a node from an M.
    Submit {
        /// Smoke or research (development is opened by the M with `start`).
        kind: NmkTaskKind,
        /// The node, e.g. "shop#p1".
        node: String,
        /// What to check.
        text: String,
        /// `--m M`: the M, when the caller is bound to several.
        m: Option<String>,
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
    /// N (its own smoke / research) or M: accept a delivery round.
    Accept {
        /// The change.
        change: String,
        /// The round, e.g. 2.
        round: u64,
    },
    /// N (its own smoke / research) or M: send a delivery round back.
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
    /// M: hand in a smoke / research round.
    Review {
        /// The change.
        change: String,
        /// Summary.
        summary: String,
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
    /// M: retry gsdv's held action on a change once its cause is gone.
    Continue {
        /// The change.
        change: String,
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
        /// `--case ID` with `--cmd`, `--on … --evidence …` or `--note`.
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
    /// Plain agent (`gsdv spec add-step`), after the user's `ok`: add a step to a task.
    PlainAddStep {
        /// The task, e.g. "zettos-task#a1b2/c3d4".
        task: String,
        /// Step title.
        title: String,
        /// Step body.
        body: String,
    },
    /// Plain agent (`gsdv spec submit`), after the user's `ok`: hand a step to an M.
    PlainSubmit {
        /// The step, e.g. "zettos-task#k3f9aa".
        step: String,
        /// What to develop.
        text: String,
        /// `--m M`: the M the user chose; needed when the step's M is ambiguous.
        m: Option<String>,
    },
}

/// What a Main proposes, e.g. Bind {n1, m2}.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Proposal {
    /// A new NS, e.g. "search".
    Ns {
        /// Its ID and name.
        name: String,
    },
    /// A new N in the caller's NS.
    N {
        /// Its name, e.g. "ui-entry".
        name: String,
    },
    /// A new M in the caller's NS.
    M {
        /// Its name, e.g. "billing".
        name: String,
    },
    /// Bind an N to an M.
    Bind {
        /// The N, e.g. "n1".
        n: String,
        /// The M, e.g. "m2".
        m: String,
    },
    /// Remove an N–M binding.
    Unbind {
        /// The N.
        n: String,
        /// The M.
        m: String,
    },
}

/// The Main's answer to a question, e.g. Text("用 CSV"), or Yes / No for a proposal.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerBody {
    /// The conclusion in words.
    Text(String),
    /// `--yes`: confirm a proposal or a stop.
    Yes,
    /// `--no REASON`: reject it.
    No(String),
}

impl Command {
    /// The verb as typed, for replies, e.g. BlockHold -> "block", MStop -> "m stop".
    pub fn verb(&self) -> &'static str {
        match self {
            Self::RegisterSession { .. } => "register-session",
            Self::ClaudeActivity { .. } => "claude-activity",
            Self::SubagentStop => "subagent-stop",
            Self::Rules => "rules",
            Self::Whoami => "whoami",
            Self::Status { .. } => "status",
            Self::Changes { .. } => "changes",
            Self::Change { .. } => "change",
            Self::Docs { .. } => "docs",
            Self::Questions { .. } => "questions",
            Self::Question { .. } => "question",
            Self::Log { .. } => "log",
            Self::Overview { .. } => "overview",
            Self::Propose { .. } => "propose",
            Self::Answer { .. } => "answer",
            Self::Assign { .. } => "assign",
            Self::MStop { .. } => "m stop",
            Self::MStart { .. } => "m start",
            Self::SpecEdit { .. } => "spec edit",
            Self::SpecAddStep { .. } => "spec add-step",
            Self::SpecAddTask { .. } => "spec add-task",
            Self::SpecAddProject { .. } => "spec add-project",
            Self::SpecInit { .. } => "spec init",
            Self::SpecDrop { .. } => "spec drop",
            Self::Submit { .. } => "submit",
            Self::Cancel { .. } => "cancel",
            Self::Fact { .. } => "fact",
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
            Self::Review { .. } => "review",
            Self::Block { .. } | Self::BlockHold { .. } => "block",
            Self::Continue { .. } => "continue",
            Self::Halt { .. } => "halt",
            Self::Worktree { .. } => "worktree",
            Self::Result { .. } => "result",
            Self::Depend { .. } => "depend",
            Self::PlainAddStep { .. } => "spec add-step",
            Self::PlainSubmit { .. } => "spec submit",
        }
    }

    /// A provider hook signal, acknowledged before the drain handles it, e.g. ClaudeActivity
    /// -> true; Whoami -> false.
    pub fn is_signal(&self) -> bool {
        matches!(
            self,
            Self::RegisterSession { .. } | Self::ClaudeActivity { .. } | Self::SubagentStop
        )
    }

    /// Whether it only reads the ledger (allowed while NMK is paused), e.g. Changes -> true,
    /// Inbox -> false (reading marks mail read).
    pub fn reads_only(&self) -> bool {
        matches!(
            self,
            Self::Rules
                | Self::Whoami
                | Self::Status { .. }
                | Self::Changes { .. }
                | Self::Change { .. }
                | Self::Docs { .. }
                | Self::Questions { .. }
                | Self::Question { .. }
                | Self::Log { .. }
                | Self::Overview { .. }
                | Self::Declarations
        )
    }
}

const HELP: &str = "\
Usage: gsdv nmk [--as kNN] [--json] COMMAND …
  --as kNN   a K inside its M runs every command with its name, e.g. gsdv nmk --as k13 inbox
  --json     reply with JSON instead of compact text
Replies to an M or a K end with 「未读 N 条」.

Any role (read-only):
  help [c|n|m|k]                           this text, or that role's rules
  rules                                    your role's rules (K: --as kNN rules)
  whoami                                   who gsdv takes you for
  status [--ns NS | --all]                 NS, N, M rows (K, unread, open changes, 停摆 / 空转)
  changes [--ns NS] [--m M] [--n N] [--state open|landed|all]
                                           changes with state, K, unread and marks
  change C                                 everything about one change
  docs [NODE] [--ns NS] [--all]            document tree, owner M per node (unfinished unless --all)
  questions [--ns NS] [--mine] [--all]     questions waiting for the user
  question D                               one question in full
  log [C | --agent ID] [-n N]              the journal's tail, newest last
  overview [--markdown]                    the whole workspace as Markdown
Read commands: 20 per minute per caller, each K name its own count.
Main dialogue (c):
  propose ns NAME REASON | propose n|m NAME REASON | propose bind|unbind N M REASON
  answer D TEXT | answer D --yes | answer D --no REASON
                                           only the question the user opened
  withdraw D REASON
  assign NODE M                            hand a document node to an M
  m stop M | m start M
  cancel C REASON
  spec …, submit smoke|research …          as N
N:
  spec edit NODE --old-file F --new-file F --why T
  spec add-step REPO#PPPP/TTTT --title T --file F --why T
  spec add-step REPO --coord NODE --title T --file F --why T
  spec add-task REPO#PPPP --name N --file F --why T
  spec add-project REPO --name N --file F --why T
  spec init REPO --file F --why T
  spec drop NODE --why T
  submit smoke|research NODE TEXT [--m M]
  fact TEXT --scope NODE
  branch [REPO|REPO#STEP [BRANCH [--from BASE] | --unset]]
  amend C --invalidates CASE [--invalidates CASE]… TEXT
  cancel C REASON
  accept C ROUND | return C ROUND FEEDBACK   your own smoke / research
M:
  inbox
  start NODE                               open a development change on a step
  declare kNN C… | declare kNN --none      what a K works on; prints each worktree
  declarations
  ask QUESTION [--option A]… [--recommend A] [--detail-file F] [--change C]
  withdraw D REASON
  accept C ROUND | return C ROUND FEEDBACK
  review C SUMMARY                         hand in a smoke / research round
  block C REASON --wait ID…
  block C --hold land --wait ID…
  continue C
  halt REASON
K (always with --as kNN):
  inbox
  worktree [C | --change C]
  result TEXT (--case ID (--cmd CMD | --on MACHINE --evidence FILE… | --note TEXT))… [--change C]
  depend [ID…] [--change C]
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
    match parse(words).and_then(|command| crate::nmk_socket::call(command, flags)) {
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

/// `help [ROLE]`, answered without gsdv; None for any other command. Example: [] or ["help"]
/// -> the command list; ["help", "k"] -> k.md; ["help", "x"] -> Err.
fn help(words: &[&str]) -> Option<Result<String>> {
    use crate::nmk_ledger::AgentRole;
    Some(match words {
        [] | ["help" | "--help" | "-h"] => Ok(HELP.to_owned()),
        ["help", role] => match *role {
            "c" | "main" => Ok(AgentRole::Main.rules().to_owned()),
            "n" => Ok(AgentRole::N.rules().to_owned()),
            "m" => Ok(AgentRole::M.rules().to_owned()),
            "k" => Ok(crate::nmk_ledger::K_RULES.to_owned()),
            other => Err(anyhow::anyhow!(
                "no role {other:?}: help c|n|m|k (c is the main dialogue)"
            )),
        },
        _ => return None,
    })
}

/// Parse one command after the global flags; each role's file knows its verbs.
/// Example: ["declare", "k13", "c34"] -> Declare; ["show"] -> Err with the command list.
pub fn parse(args: &[&str]) -> Result<Command> {
    if args.iter().any(|arg| arg.trim().is_empty()) {
        bail!("arguments must contain text");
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
