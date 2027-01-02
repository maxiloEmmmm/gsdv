//! The leases of a workspace as gsdv itself uses them for the test machines: who holds what, take
//! a machine, give it back; through the workspace's own make targets or gsdv's leases, whichever it
//! chose. Who gets a machine when is settled elsewhere (`workspace/nmk/queue.rs`).
use crate::lease::{Claims, Mode};
use crate::lease_cli::{Command, Request};
use crate::nmk_ledger::Occupied;
use crate::nmk_machines::{Holder, Taken};
use crate::workspace::nmk::{EventSink, LeaseEvent, RuntimeEvent};
use crate::workspace_env::Source;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

/// The longest one make target of the workspace's leases may take.
const LIMIT: Duration = Duration::from_secs(60);

/// The leases of one workspace.
#[derive(Clone)]
pub struct Leases {
    /// Workspace root.
    workspace: PathBuf,
    /// They are gsdv's: asked over this, without a process; None: the workspace's make targets.
    sink: Option<EventSink>,
}

impl Leases {
    /// The leases the workspace at `workspace` chose. Example: 「测试机租约：gsdv…」 -> gsdv's;
    /// 「测试机租约：只在本机测试」 -> Err.
    pub async fn of(sink: &EventSink, workspace: &Path) -> Result<Self, String> {
        let root = workspace.to_owned();
        let sink = crate::task::spawn_blocking(move || chosen(&root))
            .await
            .map_err(|error| error.to_string())??
            .then(|| sink.clone());
        Ok(Self {
            workspace: workspace.to_owned(),
            sink,
        })
    }

    /// Every machine with who holds what there, the holders by their full names.
    /// Example: -> {"lab1": held by ws/m1/k4 (svc-a), "lab2": nobody}.
    pub async fn machines(&self) -> Result<BTreeMap<String, Occupied>, String> {
        let text = match &self.sink {
            Some(sink) => self.ask(sink, Command::List).await?.to_string(),
            None => self.make("lease-list", &[]).await?,
        };
        // No workspace name to leave out: the holders are told in full.
        let machines =
            crate::nmk_machines::read(&text, "").map_err(|why| format!("lease-list: {why}"))?;
        let held = |holder: Holder| {
            let alone = holder
                .exclusive
                .into_iter()
                .map(|one| (one, Mode::Exclusive));
            let shared = holder.shared.into_iter().map(|one| (one, Mode::Shared));
            (
                holder.who.replace(" / ", "/"),
                shared.chain(alone).collect(),
            )
        };
        let machines = machines.into_iter().map(|machine| {
            let occupied = Occupied {
                off: machine.taken == Taken::Off,
                tags: machine.tags,
                held: machine.holders.into_iter().map(held).collect(),
            };
            (machine.name, occupied)
        });
        Ok(machines.collect())
    }

    /// Take `claims` of a machine for `holder`, all or nothing; `purpose` is told to whoever looks.
    /// Example: svc-a held by another -> Err with its refusal.
    pub async fn acquire(
        &self,
        machine: &str,
        claims: &Claims,
        holder: &str,
        purpose: &str,
    ) -> Result<(), String> {
        let info = Map::from_iter(
            [("holder", holder), ("purpose", purpose)]
                .map(|(name, text)| (name.to_owned(), Value::String(text.to_owned()))),
        );
        let Some(sink) = &self.sink else {
            let given = [
                ("MACHINE", machine.to_owned()),
                ("RESOURCES", resources(claims)),
                ("INFO", Value::Object(info).to_string()),
                ("HOLDER", holder.to_owned()),
            ];
            return self.make("lease-acquire", &given).await.map(drop);
        };
        let command = Command::Acquire {
            machine: machine.to_owned(),
            claims: claims.clone(),
            info,
        };
        self.ask(sink, command).await.map(drop)
    }

    /// Give back everything `holder` has on a machine; nobody else's.
    pub async fn release(&self, machine: &str, holder: &str) -> Result<(), String> {
        let Some(sink) = &self.sink else {
            let given = [
                ("MACHINE", machine.to_owned()),
                ("HOLDER", holder.to_owned()),
            ];
            return self.make("lease-release", &given).await.map(drop);
        };
        let command = Command::Release {
            machine: machine.to_owned(),
            holder: holder.to_owned(),
            resources: None,
        };
        self.ask(sink, command).await.map(drop)
    }

    /// Ask this gsdv's own leases and wait for the answer. Example: List -> {"machines": […]}.
    async fn ask(&self, sink: &EventSink, command: Command) -> Result<Value, String> {
        let (reply, answer) = tokio::sync::oneshot::channel();
        let workspace = self.workspace.clone();
        let request = LeaseEvent::Request(Request { workspace, command }, reply);
        (sink)(RuntimeEvent::Lease(Box::new(request)));
        answer
            .await
            .map_err(|_| "gsdv is closing".to_owned())
            .and_then(|reply| reply)
    }

    /// Run a lease target of the workspace's Makefile with what it reads from its environment; with
    /// everything it started it ends after [`LIMIT`]. Example: (lease-release, [MACHINE=lab1, …]) ->
    /// its standard output; exit 2 -> Err("make lease-release: …").
    async fn make(&self, target: &str, given: &[(&str, String)]) -> Result<String, String> {
        let mut make = tokio::process::Command::new("make");
        crate::own_session::own_session(&mut make)
            .arg("-s")
            .arg("-C")
            .arg(&self.workspace)
            .arg(target)
            .envs(given.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let said = |text: &str| format!("make {target}: {text}");
        let child = make.spawn().map_err(|error| said(&error.to_string()))?;
        let group = child.id();
        let output = child.wait_with_output();
        tokio::pin!(output);
        let Ok(output) = tokio::time::timeout(LIMIT, &mut output).await else {
            #[cfg(unix)]
            if let Some(group) = group {
                // SAFETY: kill has no preconditions; the child leads the group it began, and its ID is
                // still taken: the wait for it has not ended.
                unsafe { libc::kill(-(group as i32), libc::SIGKILL) };
            }
            return Err(said(&format!("no answer in {} s", LIMIT.as_secs())));
        };
        let output = output.map_err(|error| said(&error.to_string()))?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        let errors = String::from_utf8_lossy(&output.stderr);
        let first = errors.lines().find(|line| !line.trim().is_empty());
        Err(said(first.unwrap_or("failed without a word").trim()))
    }
}

/// Whether the workspace at `root` uses gsdv's leases, not its own make targets (blocking). Err: it
/// uses no machines. Also asked by `gsdv verify`, before anything is handed in.
pub fn chosen(root: &Path) -> Result<bool, String> {
    let source = crate::workspace_env::source(root)
        .map_err(|error| format!("AGENTS.md / Makefile: {error}"))?;
    match source {
        Source::Gsdv => Ok(true),
        Source::Own => Ok(false),
        Source::Local | Source::Unsettled => Err("这个工作区只在本机测试，没有登记测试机".into()),
    }
}

/// RESOURCES of the lease commands. Example: {"svc-a": Shared} -> "svc-a:shared"; the whole
/// machine -> "".
fn resources(claims: &Claims) -> String {
    if claims.contains_key(crate::lease::WHOLE) {
        return String::new();
    }
    let pairs = claims.iter();
    let text: Vec<String> = pairs
        .map(|(name, mode)| format!("{name}:{}", mode.as_str()))
        .collect();
    text.join(",")
}
