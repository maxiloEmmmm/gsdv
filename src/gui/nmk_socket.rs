//! Agent RPC over the workspace's existing authenticated Unix hook socket.

use crate::gui::{agent::AgentKind, hook, nmk_model::NmkTaskKind};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// Framed hook key for one command and one JSON response line.
pub(crate) const KEY: &str = "nmk";
/// Opaque capability set by the host for one running agent.
pub(crate) const TOKEN_ENV: &str = "GSDV_NMK_TOKEN";

/// A call bound to a specific workspace and agent process. Example: a manager dispatches ch-1 to k-2.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    /// Workspace root injected by the host.
    pub workspace: PathBuf,
    /// Workspace-local stable agent id.
    pub agent_id: String,
    /// Process capability checked by the event owner, never included in replies or logs.
    pub token: String,
    /// Role-specific action and its parameters.
    pub command: Command,
}

/// Operations accepted by the workspace registry. Example: one Submit creates one change.
#[derive(Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Command {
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
    /// List identities and current task information visible to the caller.
    List,
    /// Stop the workspace after a shared execution environment fails.
    ReportEnvironmentFailure {
        /// Fault and the last completed operation, reported by K or M.
        reason: String,
    },
    /// Deliver a message along a permitted relationship.
    Send {
        /// Recipient's stable agent id.
        target: String,
        /// Message to deliver.
        text: String,
    },
    /// Submit work from a requirement to its assigned manager.
    Submit {
        /// Development, smoke, or research.
        kind: NmkTaskKind,
        /// Change description from the source requirement.
        text: String,
    },
    /// Report an edit to the source document for an open change.
    Amend {
        /// Existing change owned by the source N.
        change_id: String,
        /// What changed in the document and how it affects acceptance.
        text: String,
    },
    /// Allocate a new independent worker owned by the calling manager.
    CreateK {
        /// Human-readable worker name, when supplied.
        label: Option<String>,
        /// Explicit agent provider, or the workspace default.
        provider: Option<AgentKind>,
    },
    /// Rename a worker owned by the calling manager.
    RenameK {
        /// Stable identity whose work and conversation history are retained.
        worker: String,
        /// Human-readable name for the next assignment.
        label: String,
    },
    /// Stop and hide a worker that has no unfinished assignment.
    ParkK {
        /// Stable identity retained for a future dispatch.
        worker: String,
    },
    /// Assign a particular change to a worker, optionally with a narrower task.
    Dispatch {
        /// Stable change identifier.
        change_id: String,
        /// Target worker's agent id.
        worker: String,
        /// Optional instructions for this assignment.
        text: Option<String>,
        /// Plan read by the manager before dispatching amended work.
        #[serde(default)]
        plan: Option<u64>,
    },
    /// Wake the assigned worker to continue its unfinished assignment.
    ResumeWork {
        /// Stable identifier of the manager's existing change.
        change_id: String,
        /// Worker already assigned to that change.
        worker: String,
    },
    /// Record that an agent's work needs an accepted change from another requirement.
    WaitForChange {
        /// Change containing the blocked work.
        change_id: String,
        /// Change that will unblock this work once accepted.
        blocker: String,
        /// Assigned worker, or the manager's own work when omitted.
        worker: Option<String>,
    },
    /// Schedule an assigned worker for an exclusive resource.
    ReserveResource {
        /// Workspace-local resource name, e.g. desktop.
        resource: String,
        /// Change for which the worker needs the resource.
        change_id: String,
        /// Worker assigned by the calling manager.
        worker: String,
    },
    /// Hand off a resource after its current user has finished.
    ReleaseResource {
        /// Workspace-local resource name.
        resource: String,
        /// Exact reservation ID from the grant.
        grant: String,
    },
    /// Report an assigned worker's result to the manager.
    Result {
        /// Change associated with the assignment.
        change_id: String,
        /// Work result for the manager.
        text: String,
        /// Assignment version echoed by the worker when reporting amended work.
        #[serde(default)]
        plan: Option<u64>,
    },
    /// Record an interim checkpoint from a worker without asking M to review.
    Progress {
        /// Assignment receiving the checkpoint.
        change_id: String,
        /// Current evidence or status from the worker.
        text: String,
        /// Current assignment plan.
        plan: u64,
    },
    /// Submit the manager's completed change to the originating requirement for human acceptance.
    ReadyForReview {
        /// Change being offered for review.
        change_id: String,
        /// Changes and verification evidence for the reviewer.
        summary: String,
        /// Plan checked by the manager before publishing amended work.
        #[serde(default)]
        plan: Option<u64>,
    },
    /// Apply the user's acceptance in the originating requirement's conversation.
    Accept {
        /// Change reviewed by the user.
        change_id: String,
        /// Specific delivery round shown to the user.
        round: u64,
    },
    /// Return a particular delivery to its manager with the user's feedback.
    Return {
        /// Change reviewed by the user.
        change_id: String,
        /// Specific delivery round shown to the user.
        round: u64,
        /// Changes the user requested.
        feedback: String,
    },
    /// Raise a decision for the requirement owning this change.
    Ask {
        /// Change whose source requirement makes the decision.
        change_id: String,
        /// Question for the decision owner.
        question: String,
    },
    /// Ask the assigned change's source N about behavior local to that requirement.
    AskSource {
        /// Change whose source requirement may answer.
        change_id: String,
        /// Question for the source requirement.
        question: String,
        /// Current assignment plan read by the worker.
        plan: u64,
    },
    /// Return a decision answer through its coordinating manager.
    Answer {
        /// Stable decision identifier.
        decision_id: String,
        /// Answer for the original requester.
        text: String,
    },
    /// Let the issuing manager retire an obsolete decision.
    Withdraw {
        /// Stable decision identifier.
        decision_id: String,
        /// Why the question no longer needs a user answer.
        reason: String,
    },
}

/// Send one response to the calling agent, e.g. Ok({change_id: ...}).
pub(crate) type Reply = std::result::Result<Value, String>;

const HELP: &str = "\
gsdv nmk list
gsdv nmk report-environment-failure REASON
gsdv nmk send TARGET TEXT
gsdv nmk submit development|smoke|research TEXT
gsdv nmk amend CHANGE TEXT
gsdv nmk create-k [--label NAME] [--provider codex|claude]
gsdv nmk rename-k WORKER NAME
gsdv nmk park-k WORKER
gsdv nmk dispatch CHANGE WORKER [TEXT] [--plan PLAN]
gsdv nmk resume-work CHANGE WORKER
gsdv nmk wait-for-change CHANGE BLOCKER [WORKER]
gsdv nmk reserve-resource RESOURCE CHANGE WORKER
gsdv nmk release-resource RESOURCE GRANT
gsdv nmk result CHANGE TEXT [--plan PLAN]
gsdv nmk progress CHANGE TEXT --plan PLAN
gsdv nmk ready-for-review CHANGE SUMMARY [--plan PLAN]
gsdv nmk accept CHANGE ROUND
gsdv nmk return CHANGE ROUND FEEDBACK
gsdv nmk ask CHANGE QUESTION
gsdv nmk ask-n CHANGE QUESTION --plan PLAN
gsdv nmk answer DECISION_OR_QUESTION TEXT
gsdv nmk withdraw DECISION REASON

Run inside a gsdv-managed N, M or K. Quote each message as one argument.
Successful commands print one JSON value. Errors go to stderr.
";

/// CLI entry point. Example: gsdv nmk list prints the authorized workspace's registry.
pub(crate) fn run_cli(args: impl IntoIterator<Item = String>) -> i32 {
    let args: Vec<_> = args.into_iter().collect();
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    if matches!(words.as_slice(), ["--help" | "-h" | "help"]) {
        print!("{HELP}");
        return 0;
    }
    match parse(&words).and_then(call) {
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

/// Parse one action. Example: dispatch c-1 k-1 "exercise IME" retains the worker instructions.
fn parse(args: &[&str]) -> Result<Command> {
    if args.iter().any(|arg| arg.trim().is_empty()) {
        bail!("arguments must contain text");
    }
    Ok(match args {
        // The native Codex shell injects the thread it actually opened, after directory trust.
        // Reading that id here also works on a new idle thread before any model turn.
        ["connect"] => Command::RegisterSession {
            kind: AgentKind::Codex,
            session_id: std::env::var("CODEX_THREAD_ID").context("missing Codex thread id")?,
            inbox: None,
        },
        ["list"] => Command::List,
        ["report-environment-failure", reason] => Command::ReportEnvironmentFailure {
            reason: (*reason).into(),
        },
        ["send", target, text] => Command::Send {
            target: (*target).into(),
            text: (*text).into(),
        },
        ["submit", kind, text] => Command::Submit {
            kind: serde_json::from_value(Value::from(*kind))
                .context("expected development, smoke or research")?,
            text: (*text).into(),
        },
        ["amend", change_id, text] => Command::Amend {
            change_id: (*change_id).into(),
            text: (*text).into(),
        },
        ["create-k", flags @ ..] => {
            let mut label = None;
            let mut provider = None;
            for flag in flags.chunks(2) {
                match flag {
                    ["--label", name] if label.is_none() => label = Some((*name).to_owned()),
                    ["--provider", name] if provider.is_none() => provider = Some(name.parse()?),
                    _ => bail!("expected create-k [--label NAME] [--provider codex|claude]"),
                }
            }
            Command::CreateK { label, provider }
        }
        ["rename-k", worker, label] => Command::RenameK {
            worker: (*worker).into(),
            label: (*label).into(),
        },
        ["park-k", worker] => Command::ParkK {
            worker: (*worker).into(),
        },
        ["dispatch", change_id, worker, rest @ ..] => {
            let (text, plan_args) = match rest {
                [text, flags @ ..] if *text != "--plan" => (Some((*text).into()), flags),
                _ => (None, rest),
            };
            Command::Dispatch {
                change_id: (*change_id).into(),
                worker: (*worker).into(),
                text,
                plan: parse_plan(plan_args)?,
            }
        }
        ["resume-work", change_id, worker] => Command::ResumeWork {
            change_id: (*change_id).into(),
            worker: (*worker).into(),
        },
        ["wait-for-change", change_id, blocker, worker @ ..] if worker.len() <= 1 => {
            Command::WaitForChange {
                change_id: (*change_id).into(),
                blocker: (*blocker).into(),
                worker: worker.first().map(|worker| (*worker).to_owned()),
            }
        }
        ["reserve-resource", resource, change_id, worker] => Command::ReserveResource {
            resource: (*resource).into(),
            change_id: (*change_id).into(),
            worker: (*worker).into(),
        },
        ["release-resource", resource, grant] => Command::ReleaseResource {
            resource: (*resource).into(),
            grant: (*grant).into(),
        },
        ["result", change_id, text, rest @ ..] => Command::Result {
            change_id: (*change_id).into(),
            text: (*text).into(),
            plan: parse_plan(rest)?,
        },
        ["progress", change_id, text, "--plan", plan] => Command::Progress {
            change_id: (*change_id).into(),
            text: (*text).into(),
            plan: plan.parse().context("expected an unsigned plan")?,
        },
        ["ready-for-review", change_id, summary, rest @ ..] => Command::ReadyForReview {
            change_id: (*change_id).into(),
            summary: (*summary).into(),
            plan: parse_plan(rest)?,
        },
        ["accept", change_id, round] => Command::Accept {
            change_id: (*change_id).into(),
            round: round.parse().context("expected an unsigned review round")?,
        },
        ["return", change_id, round, feedback] => Command::Return {
            change_id: (*change_id).into(),
            round: round.parse().context("expected an unsigned review round")?,
            feedback: (*feedback).into(),
        },
        ["ask", change_id, question] => Command::Ask {
            change_id: (*change_id).into(),
            question: (*question).into(),
        },
        ["ask-n", change_id, question, "--plan", plan] => Command::AskSource {
            change_id: (*change_id).into(),
            question: (*question).into(),
            plan: plan.parse().context("expected an unsigned plan")?,
        },
        ["answer", decision_id, text] => Command::Answer {
            decision_id: (*decision_id).into(),
            text: (*text).into(),
        },
        ["withdraw", decision_id, reason] => Command::Withdraw {
            decision_id: (*decision_id).into(),
            reason: (*reason).into(),
        },
        _ => bail!("{HELP}"),
    })
}

/// Parse the optional version attached to evidence, e.g. --plan 4 -> Some(4).
fn parse_plan(args: &[&str]) -> Result<Option<u64>> {
    match args {
        [] => Ok(None),
        ["--plan", value] => Ok(Some(value.parse().context("expected an unsigned plan")?)),
        _ => bail!("expected an optional --plan PLAN"),
    }
}

/// Send a single RPC using the host-injected identity. Example: a rejected dispatch exits with the drain's error.
#[cfg(unix)]
pub(super) fn call(command: Command) -> Result<Value> {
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
        token: required(TOKEN_ENV)?,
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
pub(super) fn call(_: Command) -> Result<Value> {
    bail!("NMK requires a Unix socket")
}

/// Decode a request and asynchronously write its drain-confirmed result back to the same Unix connection.
#[cfg(unix)]
pub(crate) async fn serve(
    mut stream: tokio::net::UnixStream,
    data: &str,
    enqueue: impl FnOnce(Request, tokio::sync::oneshot::Sender<Reply>) -> bool,
) {
    use tokio::io::AsyncWriteExt;
    let reply = match serde_json::from_str::<Request>(data) {
        Ok(request) => {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            if enqueue(request, sender) {
                receiver
                    .await
                    .unwrap_or_else(|_| Err("workspace closed before completion".into()))
            } else {
                Err("gsdv event loop is closed".into())
            }
        }
        Err(error) => Err(format!("invalid NMK command: {error}")),
    };
    if let Ok(mut bytes) = serde_json::to_vec(&reply) {
        bytes.push(b'\n');
        let _ = stream.write_all(&bytes).await;
    }
}
