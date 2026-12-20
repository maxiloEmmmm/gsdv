//! Test-machine leases of one workspace: the registered machines (`<ws>/.gsdv/machines.json`,
//! written by the user or the workspace N, only read here) and who holds which one
//! (`<ws>/.gsdv/leases.json`). The running gsdv owns the lease state of each open workspace in
//! memory (`workspace::nmk::lease`) and persists it with [`save`]; agents reach it through
//! `gsdv lease …` ([`crate::lease_cli`]). A lease never expires: a holder releases it, or
//! someone takes it over from the holder it names.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Registered machines, relative to the workspace root.
pub const MACHINES_FILE: &str = ".gsdv/machines.json";
/// Lease state, relative to the workspace root.
pub const LEASES_FILE: &str = ".gsdv/leases.json";

/// One registered machine, e.g. {"address": "192.168.32.69", "usage": "额外支持云平台业务"}.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Machine {
    /// How to reach it, e.g. "192.168.32.69".
    pub address: String,
    /// A short, coarse note on what it is for; usually absent.
    #[serde(default)]
    pub usage: Option<String>,
}

/// Registered machines by name, e.g. {"lab1": Machine{…}}.
pub type Machines = BTreeMap<String, Machine>;

/// One held machine. Example: {"info": {"holder": "com/k4", "change": "c12"}, "since": "…"}.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lease {
    /// What the taker said about itself, stored as given; `holder` is always a non-empty string.
    pub info: Map<String, Value>,
    /// Local time it was acquired or taken, RFC 3339, e.g. "2026-12-20T10:00:00+08:00".
    pub since: String,
    /// The holder it was taken over from, e.g. Some("com/k2").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_from: Option<String>,
}

impl Lease {
    /// The holder named in its info. Example: {"holder": "com/k4"} -> "com/k4".
    pub fn holder(&self) -> &str {
        self.info
            .get("holder")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// The lease as replies show it: info, since, taken_from.
    /// Example: -> {"info": {"holder": "com/k4"}, "since": "…"}.
    fn shown(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// Every held machine of a workspace, e.g. {"lab1": Lease{…}}; a free machine has no entry.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Leases(pub BTreeMap<String, Lease>);

/// Result of a lease command: the reply and whether the state changed (needs a save).
/// Example: acquire of a free machine -> (reply, true); list -> (reply, false).
pub type Outcome = Result<(Value, bool), String>;

impl Leases {
    /// Take a free registered machine for the holder in `info`; the holder's own lease again
    /// is a no-op. Example: lab1 free -> lab1 held by com/k4; held by com/k2 -> Err naming
    /// com/k2, since and its info.
    pub fn acquire(
        &mut self,
        machines: &Machines,
        machine: &str,
        info: Map<String, Value>,
    ) -> Outcome {
        registered(machines, machine)?;
        let holder = holder_of(&info)?;
        if let Some(lease) = self.0.get(machine) {
            if lease.holder() == holder {
                return Ok((
                    json!({"machine": machine, "lease": lease.shown(), "already": true}),
                    false,
                ));
            }
            return Err(held(machine, lease));
        }
        let lease = Lease {
            info,
            since: now(),
            taken_from: None,
        };
        let reply = json!({"machine": machine, "lease": lease.shown()});
        self.0.insert(machine.to_owned(), lease);
        Ok((reply, true))
    }

    /// Free a machine; only its holder may. Example: lab1 held by com/k4, ("lab1", "com/k4")
    /// -> free; ("lab1", "com/k2") -> Err.
    pub fn release(&mut self, machine: &str, holder: &str) -> Outcome {
        let Some(lease) = self.0.get(machine) else {
            return Err(format!("{machine} is not leased"));
        };
        if lease.holder() != holder {
            return Err(format!(
                "{machine} is held by {}, not {holder}: only its holder releases it",
                lease.holder()
            ));
        }
        self.0.remove(machine);
        Ok((json!({"machine": machine, "released": true}), true))
    }

    /// Take a held machine over from its current holder `from`, recording `taken_from`.
    /// Example: lab1 held by com/k2, from "com/k2" -> held by the new holder, taken_from com/k2;
    /// from "com/k9" -> Err naming com/k2.
    pub fn take(
        &mut self,
        machines: &Machines,
        machine: &str,
        from: &str,
        info: Map<String, Value>,
    ) -> Outcome {
        registered(machines, machine)?;
        holder_of(&info)?;
        let Some(current) = self.0.get(machine) else {
            return Err(format!("{machine} is free: acquire it instead"));
        };
        if current.holder() != from {
            return Err(format!(
                "{machine} is held by {}, not {from}: --from must name the current holder",
                current.holder()
            ));
        }
        let lease = Lease {
            info,
            since: now(),
            taken_from: Some(from.to_owned()),
        };
        let reply = json!({"machine": machine, "lease": lease.shown()});
        self.0.insert(machine.to_owned(), lease);
        Ok((reply, true))
    }

    /// Every registered machine with address, usage (only when set) and its lease, free ones
    /// too; a lease on a machine no longer registered is listed with `registered: false`.
    /// Example: -> {"machines": [{"machine": "lab1", "address": "…", "lease": null}]}.
    pub fn list(&self, machines: &Machines) -> Value {
        let mut rows: Vec<Value> = machines
            .iter()
            .map(|(name, machine)| {
                let mut row = json!({"machine": name, "address": machine.address});
                if let Some(usage) = machine
                    .usage
                    .as_deref()
                    .filter(|usage| !usage.trim().is_empty())
                {
                    row["usage"] = json!(usage);
                }
                row["lease"] = self.0.get(name).map(Lease::shown).unwrap_or(Value::Null);
                row
            })
            .collect();
        rows.extend(
            self.0
                .iter()
                .filter(|(name, _)| !machines.contains_key(*name))
                .map(|(name, lease)| json!({"machine": name, "registered": false, "lease": lease.shown()})),
        );
        json!({"machines": rows})
    }
}

/// Refuse a machine that is not registered, listing the registered ones.
/// Example: "lab9" with {lab1, lab2} -> Err("unknown machine lab9; registered: lab1, lab2 …").
fn registered(machines: &Machines, machine: &str) -> Result<(), String> {
    if machines.contains_key(machine) {
        return Ok(());
    }
    if machines.is_empty() {
        return Err(format!(
            "unknown machine {machine}: no machine is registered in {MACHINES_FILE}"
        ));
    }
    let names: Vec<&str> = machines.keys().map(String::as_str).collect();
    Err(format!(
        "unknown machine {machine}; registered: {} ({MACHINES_FILE})",
        names.join(", ")
    ))
}

/// The holder an info names. Example: {"holder": "com/k4"} -> Ok("com/k4"); {} -> Err.
fn holder_of(info: &Map<String, Value>) -> Result<&str, String> {
    info.get("holder")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|holder| !holder.is_empty())
        .ok_or_else(|| "info needs a non-empty \"holder\"".to_owned())
}

/// The refusal for a held machine: holder, since and the whole info, then the choices.
/// Example: -> "lab1 is held by com/k2 since …: {…}. …".
fn held(machine: &str, lease: &Lease) -> String {
    format!(
        "{machine} is held by {} since {}: {}. 按它的信息决定：等这台、换一台登记的机器，或确认它已不再使用后 take（--from {}）",
        lease.holder(),
        lease.since,
        Value::Object(lease.info.clone()),
        lease.holder()
    )
}

/// Local time now, RFC 3339 to the second. Example: -> "2026-12-20T10:00:00+08:00".
fn now() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// `<ws>/.gsdv/machines.json`. Example: /w -> /w/.gsdv/machines.json.
pub fn machines_path(workspace: &Path) -> PathBuf {
    workspace.join(MACHINES_FILE)
}

/// Read the registered machines (blocking IO); a missing file registers none.
/// Example: {"lab1": {"address": "10.0.0.5"}} -> {lab1}; no file -> {}; bad JSON -> Err.
pub fn read_machines(workspace: &Path) -> Result<Machines, String> {
    let path = machines_path(workspace);
    match std::fs::read(&path) {
        Ok(bytes) if bytes.iter().all(u8::is_ascii_whitespace) => Ok(Machines::new()),
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|error| format!("{}: {error}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Machines::new()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Read the saved leases (blocking IO); a missing file holds none.
/// Example: {"lab1": {"info": {"holder": "com/k4"}, "since": "…"}} -> lab1 held.
pub fn load(workspace: &Path) -> Result<Leases, String> {
    let path = workspace.join(LEASES_FILE);
    match std::fs::read(&path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|error| format!("{}: {error}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Leases::default()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Write the leases atomically (blocking IO), creating `.gsdv/`.
/// Example: one lease -> leases.json holds exactly it.
pub fn save(workspace: &Path, leases: &Leases) -> std::io::Result<()> {
    let path = workspace.join(LEASES_FILE);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = serde_json::to_string_pretty(leases).map_err(std::io::Error::other)?;
    text.push('\n');
    crate::data::write_file_atomic(&path, text)
}

#[cfg(test)]
#[path = "lease_test.rs"]
mod lease_test;
