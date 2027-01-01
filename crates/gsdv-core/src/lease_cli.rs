//! `gsdv lease acquire|release|take|list|setup`: sent over gsdv's hook socket to the running
//! gsdv, the single owner of the workspace's leases ([`crate::lease`]) and of its lease files
//! (`setup` goes to the workspace's lease gate job task, [`crate::workspace_env::setup`]); no
//! file locks. The workspace is `GSDV_WORKSPACE_DIR`, else the current directory. No NMK
//! identity is needed.
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::PathBuf;

/// Hook frame key.
pub const KEY: &str = "lease";

/// Usage text.
const USAGE: &str = "\
usage:
  gsdv lease list
  gsdv lease acquire MACHINE [--resources LIST] [--info JSON]
  gsdv lease take MACHINE --from HOLDER [--resources LIST] [--info JSON]
  gsdv lease release MACHINE [--resources LIST] [--holder HOLDER]
  gsdv lease setup gsdv|local
  gsdv lease --as kNN …   a K inside its M: the default holder is <workspace>/<M>/<kNN>

Test-machine leases of this workspace ($GSDV_WORKSPACE_DIR, else the current directory). Machines
are registered in .gsdv/machines.json; leases never expire. --resources is a comma list of
name[:shared|:exclusive] (mode omitted = exclusive; `*` = the whole machine, the default for
acquire): only shared+shared on one resource coexist, `*` conflicts with anything another
holder has there, and a request that conflicts anywhere changes nothing. Acquiring again merges
into your own lease. release and take without --resources cover all of the holder's resources
on that machine (modes in their LIST are ignored). --info is a JSON object about you and your
use (who you are, what for, what you deploy, how to reach you), stored as given; its \"holder\"
defaults to <workspace dir name>/$GSDV_AGENT_ID, like --holder. take needs --from naming a
current holder of those resources. setup records how the workspace uses test machines (AGENTS.md
`## gsdv`): gsdv writes .gsdv/lease.mk and includes it in the Makefile, local records
local-only testing; it prints the recorded line, the others one JSON value. Run inside a gsdv
terminal.
";

/// What the CLI sends to the app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// Workspace root, e.g. /w/ws.
    pub workspace: PathBuf,
    /// The lease operation.
    pub command: Command,
}

/// One lease operation. Example: Acquire{machine: "lab1", claims: {"*": Exclusive},
/// info: {"holder": "ws/k4"}}.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// Every registered machine and its leases.
    List,
    /// Claim resources of a machine.
    Acquire {
        /// Machine name, e.g. "lab1".
        machine: String,
        /// What to claim, e.g. {"svc-a": Shared}; RESOURCES omitted = {"*": Exclusive}.
        claims: crate::lease::Claims,
        /// The taker's information; `holder` is set.
        info: Map<String, Value>,
    },
    /// Take resources over from their holder.
    Take {
        /// Machine name.
        machine: String,
        /// The current holder, e.g. "ws/k2".
        from: String,
        /// The resources to take, e.g. Some(["svc-a"]); None = all of `from`'s.
        resources: Option<Vec<String>>,
        /// The new holder's information; `holder` is set.
        info: Map<String, Value>,
    },
    /// Release resources as their holder.
    Release {
        /// Machine name.
        machine: String,
        /// The holder releasing them.
        holder: String,
        /// The resources to release, e.g. Some(["svc-a"]); None = all of the holder's.
        resources: Option<Vec<String>>,
    },
    /// Record the workspace's lease choice; the reply is the recorded line.
    Setup {
        /// gsdv's set or local-only, e.g. Local.
        choice: crate::workspace_env::Setup,
    },
    /// Record that gsdv runs the workspace's tests itself (`gsdv verify setup gsdv`); the reply is
    /// the recorded line. It goes the same way as Setup: one task writes those lines.
    VerifySetup,
}

/// The app's reply.
pub type Reply = std::result::Result<Value, String>;

/// Run `gsdv lease …` and return the exit code.
/// Example: ["list"] -> prints the machines, 0; held machine -> prints why, 1; ["x"] -> 2.
pub fn run(args: impl IntoIterator<Item = String>) -> i32 {
    let args: Vec<String> = args.into_iter().collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    // `--as kNN` first: a K inside its M holds leases under its own name.
    let (as_k, words) = match words.as_slice() {
        ["--as", k, rest @ ..] if crate::nmk_ledger::is_k_label(k) => (Some(*k), rest.to_vec()),
        ["--as", ..] => {
            eprintln!("gsdv lease: --as takes a K name: k and digits, e.g. --as k13\n{USAGE}");
            return 2;
        }
        _ => (None, words),
    };
    if words.is_empty() || matches!(words.as_slice(), ["--help" | "-h" | "help", ..]) {
        print!("{USAGE}");
        return if words.is_empty() { 2 } else { 0 };
    }
    let request = match request(&words, as_k) {
        Ok(request) => request,
        Err(error) => {
            eprintln!("gsdv lease: {error:#}\n{USAGE}");
            return 2;
        }
    };
    match call(&request) {
        // setup's reply is the line it recorded.
        Ok(Value::String(line)) if matches!(request.command, Command::Setup { .. }) => {
            println!("AGENTS.md: {line}");
            0
        }
        Ok(value) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            );
            0
        }
        Err(error) => {
            eprintln!("gsdv lease: {error:#}");
            1
        }
    }
}

/// Run `gsdv verify setup gsdv` and return the exit code.
/// Example: -> prints "AGENTS.md: 反复验证：gsdv（…）", 0; no gsdv runs here -> prints why, 1.
pub fn verify_setup() -> i32 {
    let asked = workspace().and_then(|workspace| {
        call(&Request {
            workspace,
            command: Command::VerifySetup,
        })
    });
    match asked {
        Ok(line) => {
            println!("AGENTS.md: {}", line.as_str().unwrap_or_default());
            0
        }
        Err(error) => {
            eprintln!("gsdv verify: {error:#}");
            1
        }
    }
}

/// Build the request from the arguments, the caller's `--as kNN` and the environment.
/// Example: ["acquire", "lab1"] with GSDV_AGENT_ID=m1 in /w/ws -> Acquire{lab1, {"*": Exclusive},
/// {"holder": "ws/m1"}}; the same with `--as k13` -> holder "ws/m1/k13"; ["release", "lab1",
/// "--resources", "svc-a"] -> Release{…, Some([svc-a])}; ["setup", "local"] -> Setup{Local}.
fn request(words: &[&str], as_k: Option<&str>) -> Result<Request> {
    let workspace = workspace()?;
    let default_holder = || -> Result<String> {
        let agent = std::env::var("GSDV_AGENT_ID")
            .ok()
            .filter(|id| !id.is_empty())
            .context(
                "no holder: pass it (--holder / \"holder\" in --info); GSDV_AGENT_ID is not set",
            )?;
        let dir = workspace
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(match as_k {
            Some(k) => format!("{dir}/{agent}/{k}"),
            None => format!("{dir}/{agent}"),
        })
    };
    let (op, machine, flags) = match words {
        ["list"] => {
            return Ok(Request {
                workspace,
                command: Command::List,
            });
        }
        ["setup", choice] => {
            let choice = match *choice {
                "gsdv" => crate::workspace_env::Setup::Gsdv,
                "local" => crate::workspace_env::Setup::Local,
                _ => bail!("setup takes `gsdv` or `local`"),
            };
            return Ok(Request {
                workspace,
                command: Command::Setup { choice },
            });
        }
        [op @ ("acquire" | "take" | "release"), machine, rest @ ..]
            if !machine.starts_with('-') =>
        {
            (*op, machine.to_string(), flags(rest)?)
        }
        _ => bail!("unexpected arguments"),
    };
    let allowed: &[&str] = match op {
        "acquire" => &["--info", "--resources"],
        "take" => &["--info", "--from", "--resources"],
        _ => &["--holder", "--resources"],
    };
    if let Some(flag) = flags.keys().find(|flag| !allowed.contains(flag)) {
        bail!("{op} does not take {flag}");
    }
    // The one place RESOURCES is parsed; release and take use only its names.
    let claims = flags
        .get("--resources")
        .map(|text| crate::lease::parse_resources(text))
        .transpose()
        .map_err(anyhow::Error::msg)?;
    let names = claims
        .as_ref()
        .map(|claims| claims.keys().cloned().collect::<Vec<_>>());
    let info = || -> Result<Map<String, Value>> {
        let mut info = match flags.get("--info").filter(|text| !text.trim().is_empty()) {
            Some(text) => {
                match serde_json::from_str::<Value>(text).context("--info is not JSON")? {
                    Value::Object(map) => map,
                    _ => bail!("--info must be a JSON object"),
                }
            }
            None => Map::new(),
        };
        let missing = info
            .get("holder")
            .and_then(Value::as_str)
            .is_none_or(|holder| holder.trim().is_empty());
        if missing {
            info.insert("holder".into(), Value::String(default_holder()?));
        }
        Ok(info)
    };
    let command = match op {
        "acquire" => Command::Acquire {
            machine,
            claims: claims.unwrap_or_else(crate::lease::whole_machine),
            info: info()?,
        },
        "take" => Command::Take {
            machine,
            from: flags
                .get("--from")
                .filter(|from| !from.trim().is_empty())
                .context("take needs --from HOLDER (the current holder)")?
                .trim()
                .to_owned(),
            resources: names,
            info: info()?,
        },
        _ => Command::Release {
            machine,
            holder: match flags
                .get("--holder")
                .filter(|holder| !holder.trim().is_empty())
            {
                Some(holder) => holder.trim().to_owned(),
                None => default_holder()?,
            },
            resources: names,
        },
    };
    Ok(Request { workspace, command })
}

/// Pair `--flag value` arguments. Example: ["--from", "ws/k2"] -> {"--from": "ws/k2"}.
fn flags<'a>(rest: &[&'a str]) -> Result<std::collections::BTreeMap<&'a str, &'a str>> {
    let mut flags = std::collections::BTreeMap::new();
    let mut rest = rest.iter();
    while let Some(flag) = rest.next() {
        if !flag.starts_with("--") {
            bail!("unexpected argument `{flag}`");
        }
        let value = rest
            .next()
            .with_context(|| format!("{flag} needs a value"))?;
        flags.insert(*flag, *value);
    }
    Ok(flags)
}

/// The workspace root: `GSDV_WORKSPACE_DIR` as gsdv set it, else the current directory.
/// Example: GSDV_WORKSPACE_DIR=/w/ws -> /w/ws.
fn workspace() -> Result<PathBuf> {
    match std::env::var_os("GSDV_WORKSPACE_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => std::env::current_dir().context("current directory"),
    }
}

/// Send the request to this gsdv and wait for its reply.
/// Example: list -> Ok({"machines": […]}).
#[cfg(unix)]
fn call(request: &Request) -> Result<Value> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let endpoint = std::env::var("GSDV_HOOK_ENDPOINT")
        .ok()
        .filter(|value| !value.is_empty())
        .context("missing GSDV_HOOK_ENDPOINT: run inside a gsdv terminal")?;
    let frame = crate::hook::encode_hook_frame(KEY, &serde_json::to_string(request)?)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut stream = tokio::net::UnixStream::connect(endpoint)
                .await
                .context("connect to gsdv")?;
            stream.write_all(&frame).await.context("send request")?;
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.context("read reply")?;
            let reply: Reply = serde_json::from_slice(&bytes).context("invalid gsdv reply")?;
            reply.map_err(anyhow::Error::msg)
        })
}

/// Other platforms have no socket.
#[cfg(not(unix))]
fn call(_: &Request) -> Result<Value> {
    bail!("gsdv lease requires a Unix socket")
}

/// Decode a request, hand it to the drain, write its reply back on the same connection.
/// Example: list -> `{"Ok": {"machines": […]}}`.
#[cfg(unix)]
pub async fn serve(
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
        Err(error) => Err(format!("invalid lease request: {error}")),
    };
    if let Ok(mut bytes) = serde_json::to_vec(&reply) {
        bytes.push(b'\n');
        let _ = stream.write_all(&bytes).await;
    }
}
