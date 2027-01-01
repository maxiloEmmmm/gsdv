//! gsdv holding a test machine for a run, through the workspace's own leases.
use crate::lease::{Claims, Mode, WHOLE};
use crate::lease_cli::{Command, Request};
use crate::nmk_machines::Holder;
use crate::nmk_verify::Kept;
use crate::workspace::nmk::{EventSink, LeaseEvent, RuntimeEvent};
use crate::workspace_env::Source;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

/// What a run needs of a machine, e.g. svc-a of lab1 for c34.
#[derive(Debug, Clone)]
pub struct Hold {
    /// Workspace root.
    pub workspace: PathBuf,
    /// Machine name, e.g. "lab1".
    pub machine: String,
    /// What to claim, e.g. {"svc-a": "shared"}; empty: the whole machine.
    pub resources: BTreeMap<String, String>,
    /// Who holds it, e.g. "ws/gsdv/c34".
    pub holder: String,
    /// What for, told to whoever looks, e.g. "gsdv 验证 c34".
    pub purpose: String,
}

/// Between two tries to get a machine somebody else has.
const RETRY_SECS: u64 = 15;

/// The longest one make target of the workspace's leases may take.
const LIMIT: Duration = Duration::from_secs(60);

/// Why [`take`] ends when its run does.
const STOPPED: &str = "the run was stopped";

/// Get the machine, waiting while somebody else has it: `waiting` is told who, each time that
/// changes. Err: there is no such machine, the workspace uses none, or `kept` ended; then nothing
/// is held. Example: svc-a of lab1 held by ws/m1/k4 -> waiting("等 lab1：ws/m1/k4 占着"), and Ok
/// once k4 gave it back.
pub async fn take(
    sink: &EventSink,
    hold: &Hold,
    waiting: &mut (dyn FnMut(&str) + Send),
    kept: &mut Kept,
) -> Result<(), String> {
    let claims = claims(hold)?;
    let leases = Leases::of(sink, hold).await?;
    let mut holders = holders(&leases.list().await?, hold, &claims)?;
    let retry = crate::nmk_guard::seconds("GSDV_NMK_MACHINE_RETRY_SECS", RETRY_SECS);
    let mut told = String::new();
    loop {
        // Never cut short: a lease taken by a make that was ended would stay for good.
        let taken = leases.acquire(&claims).await;
        if kept.has_changed().is_err() {
            // (A target that failed late may have taken it too; without a lease this is refused.)
            let _ = leases.release().await;
            return Err(STOPPED.into());
        }
        let Err(why) = taken else {
            return Ok(());
        };
        if let Ok(machines) = leases.list().await {
            holders = self::holders(&machines, hold, &claims)?;
        }
        let who = match holders.is_empty() {
            true => format!("等 {}：{}", hold.machine, why.lines().next().unwrap_or("")),
            false => format!("等 {}：{} 占着", hold.machine, holders.join("、")),
        };
        if who != told {
            waiting(&who);
            told = who;
        }
        tokio::select! {
            _ = tokio::time::sleep(retry) => {}
            _ = kept.changed() => {
                let _ = leases.release().await;
                return Err(STOPPED.into());
            }
        }
    }
}

/// Give it back, whatever the run came to. Example: ws/gsdv/c34 -> its claims on lab1 are gone.
pub async fn give_back(sink: &EventSink, hold: &Hold) {
    let given = match Leases::of(sink, hold).await {
        Ok(leases) => leases.release().await,
        Err(error) => Err(error),
    };
    if let Err(error) = given {
        let Hold {
            machine, holder, ..
        } = hold;
        log::warn!("{holder} could not give back {machine}: {error}");
    }
}

/// The machines `holder` still has something on; none when the workspace uses no machines or they
/// cannot be read now. Example: ws/m1/k13 deployed to lab1 and did not give it back -> ["lab1"].
pub async fn held_by(sink: &EventSink, workspace: &Path, holder: &str) -> Vec<String> {
    let hold = Hold {
        workspace: workspace.to_owned(),
        machine: String::new(),
        resources: BTreeMap::new(),
        holder: holder.to_owned(),
        purpose: String::new(),
    };
    let text = match Leases::of(sink, &hold).await {
        Ok(leases) => leases.list().await,
        Err(_) => return Vec::new(),
    };
    let machines = text.and_then(|text| crate::nmk_machines::read(&text, ""));
    let machines = match machines {
        Ok(machines) => machines,
        Err(why) => {
            log::warn!("lease-list: {why}");
            return Vec::new();
        }
    };
    let holds = |who: &str| who.replace(" / ", "/") == holder;
    machines
        .into_iter()
        .filter(|machine| machine.holders.iter().any(|one| holds(&one.who)))
        .map(|machine| machine.name)
        .collect()
}

/// RESOURCES of the lease commands. Example: {"svc-a": "shared"} -> "svc-a:shared"; {} -> "": the
/// whole machine.
fn resources(hold: &Hold) -> String {
    let pairs = hold.resources.iter();
    let text: Vec<String> = pairs.map(|(name, mode)| format!("{name}:{mode}")).collect();
    text.join(",")
}

/// What to claim. Example: {"svc-a": "shared"} -> {svc-a: Shared};
/// {} -> the whole machine; {"svc-a": "rw"} -> Err.
fn claims(hold: &Hold) -> Result<Claims, String> {
    if hold.resources.is_empty() {
        return Ok(crate::lease::whole_machine());
    }
    crate::lease::parse_resources(&resources(hold))
}

/// Who keeps `hold` from `claims`, out of what `lease-list` printed. Example: svc-a wanted, held
/// by ws/m1/k4 -> ["ws/m1/k4"]; held by itself or only svc-b held -> []; no such machine -> Err
/// naming those there are.
fn holders(text: &str, hold: &Hold, claims: &Claims) -> Result<Vec<String>, String> {
    // No workspace name to leave out: the holders are told in full.
    let machines =
        crate::nmk_machines::read(text, "").map_err(|why| format!("lease-list: {why}"))?;
    let Some(machine) = machines.iter().find(|one| one.name == hold.machine) else {
        let names: Vec<&str> = machines.iter().map(|one| one.name.as_str()).collect();
        return Err(match names.is_empty() {
            true => format!("没有测试机 {}：一台都没有登记", hold.machine),
            false => format!("没有测试机 {}：有 {}", hold.machine, names.join("、")),
        });
    };
    let meets = |held: &[String], name: &str| {
        let mut held = held.iter();
        held.any(|held| held == name || held == WHOLE || name == WHOLE)
    };
    let blocks = |holder: &Holder| {
        claims.iter().any(|(name, mode)| {
            meets(&holder.exclusive, name)
                || *mode == Mode::Exclusive && meets(&holder.shared, name)
        })
    };
    let blocking = machine.holders.iter().filter(|holder| blocks(holder));
    Ok(blocking
        .map(|holder| holder.who.replace(" / ", "/"))
        .filter(|who| *who != hold.holder)
        .collect())
}

/// The leases of the workspace for one hold, however it has them.
struct Leases<'a> {
    /// They are gsdv's: asked over this, without a process; None: the workspace's make targets.
    sink: Option<&'a EventSink>,
    /// What for.
    hold: &'a Hold,
}

impl<'a> Leases<'a> {
    /// The leases the workspace chose. Example: 「测试机租约：gsdv…」 -> gsdv's;
    /// 「测试机租约：只在本机测试」 -> Err.
    async fn of(sink: &'a EventSink, hold: &'a Hold) -> Result<Self, String> {
        let root = hold.workspace.clone();
        let source = crate::task::spawn_blocking(move || crate::workspace_env::source(&root))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| format!("AGENTS.md / Makefile: {error}"))?;
        let sink = match source {
            Source::Gsdv => Some(sink),
            Source::Own => None,
            Source::Local | Source::Unsettled => {
                return Err("这个工作区只在本机测试，没有登记测试机".into());
            }
        };
        Ok(Self { sink, hold })
    }

    /// Every machine with its leases, as `lease-list` prints them.
    async fn list(&self) -> Result<String, String> {
        match self.sink {
            Some(sink) => Ok(ask(sink, self.hold, Command::List).await?.to_string()),
            None => make(self.hold, "lease-list", "").await,
        }
    }

    /// Claim `claims`, all or nothing. Example: svc-a held by another -> Err with its refusal.
    async fn acquire(&self, claims: &Claims) -> Result<(), String> {
        let Some(sink) = self.sink else {
            let claims = resources(self.hold);
            return make(self.hold, "lease-acquire", &claims).await.map(drop);
        };
        let command = Command::Acquire {
            machine: self.hold.machine.clone(),
            claims: claims.clone(),
            info: info(self.hold),
        };
        ask(sink, self.hold, command).await.map(drop)
    }

    /// Give back everything the holder has on the machine; nobody else's.
    async fn release(&self) -> Result<(), String> {
        let Some(sink) = self.sink else {
            return make(self.hold, "lease-release", "").await.map(drop);
        };
        let command = Command::Release {
            machine: self.hold.machine.clone(),
            holder: self.hold.holder.clone(),
            resources: None,
        };
        ask(sink, self.hold, command).await.map(drop)
    }
}

/// INFO of the lease. Example: -> {"holder": "ws/gsdv/c34", "purpose": "gsdv 验证 c34"}.
fn info(hold: &Hold) -> Map<String, Value> {
    let text = |text: &str| Value::String(text.to_owned());
    Map::from_iter([
        ("holder".to_owned(), text(&hold.holder)),
        ("purpose".to_owned(), text(&hold.purpose)),
    ])
}

/// Ask this gsdv's own leases and wait for the answer. Example: List -> {"machines": […]}.
async fn ask(sink: &EventSink, hold: &Hold, command: Command) -> Result<Value, String> {
    let (reply, answer) = tokio::sync::oneshot::channel();
    let workspace = hold.workspace.clone();
    let request = LeaseEvent::Request(Request { workspace, command }, reply);
    (sink)(RuntimeEvent::Lease(Box::new(request)));
    answer
        .await
        .map_err(|_| "gsdv is closing".to_owned())
        .and_then(|reply| reply)
}

/// Run a lease target of the workspace's Makefile with what it reads from its environment; with
/// everything it started it ends after [`LIMIT`]. Example: (lease-acquire, "svc-a:shared") -> its
/// standard output; exit 2 -> Err("make lease-acquire: svc-a is held by …").
async fn make(hold: &Hold, target: &str, resources: &str) -> Result<String, String> {
    let mut make = tokio::process::Command::new("make");
    crate::own_session::own_session(&mut make)
        .arg("-s")
        .arg("-C")
        .arg(&hold.workspace)
        .arg(target)
        .env("MACHINE", &hold.machine)
        .env("RESOURCES", resources)
        .env("INFO", Value::Object(info(hold)).to_string())
        .env("HOLDER", &hold.holder)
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
