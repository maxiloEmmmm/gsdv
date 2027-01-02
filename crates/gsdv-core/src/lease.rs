//! Test-machine leases of one workspace: the registered machines (`<ws>/.gsdv/machines.json`,
//! written by the user or Main's main dialogue, only read here) and who holds what on them
//! (`<ws>/.gsdv/leases.json`): per machine one lease per holder, each claiming named resources
//! (`*` = the whole machine) shared or exclusive. The running gsdv owns the lease state of each
//! open workspace in memory (`workspace::nmk::lease`) and persists it with [`save`]; agents
//! reach it through `gsdv lease …` ([`crate::lease_cli`]). A lease never expires: a holder
//! releases it, or someone takes its resources over from the holder it names.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Registered machines, relative to the workspace root.
pub const MACHINES_FILE: &str = ".gsdv/machines.json";
/// Lease state, relative to the workspace root.
pub const LEASES_FILE: &str = ".gsdv/leases.json";
/// The whole machine as a resource name: it clashes with every resource of another holder.
pub const WHOLE: &str = "*";

/// One registered machine, e.g. {"address": "10.0.0.1", "usage": "svc-a 联调"}.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Machine {
    /// How to reach it, e.g. "10.0.0.1".
    pub address: String,
    /// A short, coarse note on what it is for; usually absent.
    #[serde(default)]
    pub usage: Option<String>,
    /// What tests can ask for (`needs`), in the project's words, e.g. ["x86"].
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Registered machines by name, e.g. {"lab1": Machine{…}}.
pub type Machines = BTreeMap<String, Machine>;

/// How a lease holds one resource; ordered weaker first. Example: "svc-a:shared" -> Shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Other holders may share it, e.g. only calling a service.
    Shared,
    /// No other holder may have it, e.g. deploying or changing a service.
    Exclusive,
}

impl Mode {
    /// Its name in RESOURCES and replies. Example: Shared -> "shared".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Exclusive => "exclusive",
        }
    }
}

/// The resources one lease holds, by name. Example: {"svc-a": Shared, "svc-b": Exclusive}.
pub type Claims = BTreeMap<String, Mode>;

/// The claims of a request without RESOURCES, and of a lease saved by an older gsdv.
/// Example: -> {"*": Exclusive}.
pub fn whole_machine() -> Claims {
    Claims::from([(WHOLE.to_owned(), Mode::Exclusive)])
}

/// Claims as [`parse_resources`] reads them. Example: {svc-a: Shared, svc-b: Exclusive} ->
/// "svc-a:shared,svc-b:exclusive"; the whole machine -> "*:exclusive"; {} -> "".
pub fn written(claims: &Claims) -> String {
    let each = claims.iter();
    let each = each.map(|(name, mode)| format!("{name}:{}", mode.as_str()));
    each.collect::<Vec<_>>().join(",")
}

/// Parse RESOURCES, a comma list of `name[:shared|:exclusive]` (mode omitted = exclusive).
/// Example: "svc-a:shared, svc-b" -> {svc-a: Shared, svc-b: Exclusive}; "*" -> {*: Exclusive};
/// "svc-a," / "svc-a:rw" / "*:shared" / "svc-a,svc-a" -> Err.
pub fn parse_resources(text: &str) -> Result<Claims, String> {
    let mut claims = Claims::new();
    for item in text.split(',').map(str::trim) {
        let (name, mode) = match item.split_once(':') {
            Some((name, mode)) => match mode.trim() {
                "shared" => (name.trim(), Mode::Shared),
                "exclusive" => (name.trim(), Mode::Exclusive),
                other => {
                    return Err(format!(
                        "RESOURCES item `{item}`: unknown mode `{other}` (shared or exclusive)"
                    ));
                }
            },
            None => (item, Mode::Exclusive),
        };
        if name.is_empty() {
            return Err(format!("RESOURCES `{text}` has an empty item"));
        }
        if name == WHOLE && mode != Mode::Exclusive {
            return Err(format!(
                "RESOURCES item `{item}`: `*` is the whole machine and is always exclusive"
            ));
        }
        if claims.insert(name.to_owned(), mode).is_some() {
            return Err(format!("RESOURCES `{text}` names {name} twice"));
        }
    }
    Ok(claims)
}

/// One holder's lease on a machine. Example: {"info": {"holder": "ws/k4", "change": "c12"},
/// "since": "…", "claims": {"svc-a": "shared"}}.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lease {
    /// What the taker said about itself, stored as given; `holder` is always a non-empty string.
    pub info: Map<String, Value>,
    /// Local time it was first acquired or taken, RFC 3339, e.g. "2026-12-20T10:00:00+08:00".
    pub since: String,
    /// The resources it holds, never empty; an older gsdv saved none: the whole machine,
    /// exclusive.
    #[serde(default = "whole_machine")]
    pub claims: Claims,
    /// The holder it last took resources over from, e.g. Some("ws/k2").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_from: Option<String>,
}

impl Lease {
    /// The holder named in its info. Example: {"holder": "ws/k4"} -> "ws/k4".
    pub fn holder(&self) -> &str {
        self.info
            .get("holder")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// Whether it already holds `name` at least as strongly (the whole machine covers all).
    /// Example: {svc-a: Exclusive} covers (svc-a, Shared); {svc-a: Shared} not (svc-a, Exclusive).
    fn covers(&self, name: &str, mode: Mode) -> bool {
        self.claims.contains_key(WHOLE) || self.claims.get(name).is_some_and(|held| *held >= mode)
    }

    /// The lease as replies show it: info, since, claims, taken_from.
    /// Example: -> {"info": {"holder": "ws/k4"}, "since": "…", "claims": {"*": "exclusive"}}.
    fn shown(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// Every lease of a workspace by machine, one per holder, e.g. {"lab1": [Lease{ws/k1}, …]};
/// a free machine has no entry.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "BTreeMap<String, Saved>")]
pub struct Leases(pub BTreeMap<String, Vec<Lease>>);

/// One machine's entry in leases.json: its holders, or an older gsdv's single lease.
/// Example: [{…}] -> Holders; {"info": {…}, "since": "…"} -> Single (whole machine, exclusive).
#[derive(Deserialize)]
#[serde(untagged)]
enum Saved {
    /// Today's format: one lease per holder.
    Holders(Vec<Lease>),
    /// An older gsdv's one lease of the whole machine.
    Single(Lease),
}

impl From<BTreeMap<String, Saved>> for Leases {
    /// Read both formats, dropping machines with no lease.
    /// Example: {"lab1": {old}} -> {"lab1": [old with claims {"*": exclusive}]}.
    fn from(saved: BTreeMap<String, Saved>) -> Self {
        Self(
            saved
                .into_iter()
                .map(|(machine, saved)| match saved {
                    Saved::Holders(holders) => (machine, holders),
                    Saved::Single(lease) => (machine, vec![lease]),
                })
                .filter(|(_, holders)| !holders.is_empty())
                .collect(),
        )
    }
}

/// Result of a lease command: the reply and whether the state changed (needs a save).
/// Example: acquire of a free machine -> (reply, true); list -> (reply, false).
pub type Outcome = Result<(Value, bool), String>;

impl Leases {
    /// Claim resources of a registered machine for the holder in `info`, all or nothing; they
    /// merge into the holder's own lease (a stronger mode upgrades, a weaker one keeps the held
    /// mode), and what it already holds is a no-op. Example: lab1 free, {svc-a: Shared} -> held
    /// by ws/k4; svc-a exclusive by ws/k2 -> Err naming svc-a, ws/k2, since and its info.
    pub fn acquire(
        &mut self,
        machines: &Machines,
        machine: &str,
        claims: Claims,
        info: Map<String, Value>,
    ) -> Outcome {
        registered(machines, machine)?;
        let holder = holder_of(&info)?.to_owned();
        if claims.is_empty() {
            return Err("no resources requested".into());
        }
        let holders = self.0.get(machine).map(Vec::as_slice).unwrap_or_default();
        let own = holders.iter().find(|lease| lease.holder() == holder);
        let wanted: Claims = claims
            .into_iter()
            .filter(|(name, mode)| !own.is_some_and(|lease| lease.covers(name, *mode)))
            .collect();
        if let (true, Some(own)) = (wanted.is_empty(), own) {
            return Ok((
                json!({"machine": machine, "lease": own.shown(), "already": true}),
                false,
            ));
        }
        let found = clashes(holders, &wanted, &[&holder]);
        if !found.is_empty() {
            return Err(refusal(machine, &found));
        }
        let holders = self.0.entry(machine.to_owned()).or_default();
        let lease = match holders.iter().position(|lease| lease.holder() == holder) {
            Some(index) => {
                merge(&mut holders[index].claims, &wanted);
                &holders[index]
            }
            None => {
                holders.push(Lease {
                    info,
                    since: now(),
                    claims: wanted,
                    taken_from: None,
                });
                &holders[holders.len() - 1]
            }
        };
        Ok((json!({"machine": machine, "lease": lease.shown()}), true))
    }

    /// Release the holder's resources on a machine: all of them, or only `resources`; only
    /// the holder may, and a lease left with none is removed. Example: ws/k4 holds {svc-a,
    /// svc-b}, Some([svc-a]) -> keeps svc-b; ws/k2 -> Err; Some([svc-z]) -> Err, nothing changed.
    pub fn release(
        &mut self,
        machine: &str,
        holder: &str,
        resources: Option<Vec<String>>,
    ) -> Outcome {
        let Some(holders) = self.0.get_mut(machine) else {
            return Err(format!("{machine} is not leased"));
        };
        let Some(index) = holders.iter().position(|lease| lease.holder() == holder) else {
            return Err(format!(
                "{machine} is held by {}, not {holder}: only its holder releases it",
                holder_names(holders)
            ));
        };
        let claims = &mut holders[index].claims;
        let names = resources.unwrap_or_else(|| claims.keys().cloned().collect());
        not_held(claims, &names, holder, machine, "released")?;
        for name in &names {
            claims.remove(name);
        }
        let left = if claims.is_empty() {
            holders.remove(index);
            Value::Null
        } else {
            holders[index].shown()
        };
        if holders.is_empty() {
            self.0.remove(machine);
        }
        Ok((
            json!({"machine": machine, "released": names, "lease": left}),
            true,
        ))
    }

    /// Take resources over from their holder `from` (all of its, or only `resources`): they
    /// move with their mode into the new holder's lease, which records `taken_from`; other
    /// sharers keep theirs. Example: ws/k2 and ws/k3 share svc-a, from ws/k2 -> ws/k4 and ws/k3
    /// share it, taken_from ws/k2; from ws/k9 -> Err naming the holders.
    pub fn take(
        &mut self,
        machines: &Machines,
        machine: &str,
        from: &str,
        resources: Option<Vec<String>>,
        info: Map<String, Value>,
    ) -> Outcome {
        registered(machines, machine)?;
        let taker = holder_of(&info)?.to_owned();
        if taker == from {
            return Err(format!("{from} cannot take from itself"));
        }
        let Some(holders) = self.0.get_mut(machine) else {
            return Err(format!("{machine} is free: acquire it instead"));
        };
        let Some(source) = holders.iter().position(|lease| lease.holder() == from) else {
            return Err(format!(
                "{machine} is held by {}, not {from}: --from must name a current holder",
                holder_names(holders)
            ));
        };
        let held = &holders[source].claims;
        let names = resources.unwrap_or_else(|| held.keys().cloned().collect());
        not_held(held, &names, from, machine, "taken")?;
        let moved: Claims = names
            .iter()
            .map(|name| (name.clone(), held[name]))
            .collect();
        let found = clashes(holders, &moved, &[from, &taker]);
        if !found.is_empty() {
            return Err(refusal(machine, &found));
        }
        for name in &names {
            holders[source].claims.remove(name);
        }
        match holders.iter().position(|lease| lease.holder() == taker) {
            Some(index) => {
                merge(&mut holders[index].claims, &moved);
                holders[index].taken_from = Some(from.to_owned());
            }
            None => holders.push(Lease {
                info,
                since: now(),
                claims: moved,
                taken_from: Some(from.to_owned()),
            }),
        }
        let reply = holders
            .iter()
            .find(|lease| lease.holder() == taker)
            .map(Lease::shown)
            .unwrap_or(Value::Null);
        // The new holder was found or pushed after `source`, so the index still holds.
        if holders[source].claims.is_empty() {
            holders.remove(source);
        }
        Ok((json!({"machine": machine, "lease": reply}), true))
    }

    /// Every registered machine with address, usage and tags (only when set) and its leases, free ones
    /// too; leases on a machine no longer registered are listed with `registered: false`.
    /// Example: -> {"machines": [{"machine": "lab1", "address": "…", "leases": []}]}.
    pub fn list(&self, machines: &Machines) -> Value {
        let shown = |name: &str| -> Value {
            self.0
                .get(name)
                .map(|holders| holders.iter().map(Lease::shown).collect())
                .unwrap_or_else(|| json!([]))
        };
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
                if !machine.tags.is_empty() {
                    row["tags"] = json!(machine.tags);
                }
                row["leases"] = shown(name);
                row
            })
            .collect();
        rows.extend(
            self.0
                .keys()
                .filter(|name| !machines.contains_key(*name))
                .map(|name| json!({"machine": name, "registered": false, "leases": shown(name)})),
        );
        json!({"machines": rows})
    }
}

/// Whether two claims of different holders on one machine clash: only shared+shared on one
/// resource coexist, different resources never clash, `*` clashes with anything.
/// Example: (svc-a, Shared) vs (svc-a, Shared) -> false; (*, Exclusive) vs (svc-b, Shared) -> true.
pub(crate) fn clash(a: (&str, Mode), b: (&str, Mode)) -> bool {
    let same = a.0 == b.0 || a.0 == WHOLE || b.0 == WHOLE;
    same && !(a.1 == Mode::Shared && b.1 == Mode::Shared)
}

/// Every clash of `wanted` with the leases of holders not in `skip`, one line each naming
/// the resource, its holder, since and info. Example: svc-a wanted, ws/k1 holds it exclusive ->
/// ["svc-a (exclusive): svc-a exclusive held by ws/k1 since …: {…}"].
fn clashes(holders: &[Lease], wanted: &Claims, skip: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    for lease in holders
        .iter()
        .filter(|lease| !skip.contains(&lease.holder()))
    {
        for (name, mode) in wanted {
            for (held, held_mode) in &lease.claims {
                if clash((name, *mode), (held, *held_mode)) {
                    found.push(format!(
                        "{name} ({}): {held} {} held by {} since {}: {}",
                        mode.as_str(),
                        held_mode.as_str(),
                        lease.holder(),
                        lease.since,
                        Value::Object(lease.info.clone())
                    ));
                }
            }
        }
    }
    found
}

/// The refusal of a request that clashes: nothing changed, each clash, then the choices.
/// Example: -> "lab1: nothing changed; svc-a (exclusive): svc-a shared held by ws/k2 …. …".
fn refusal(machine: &str, found: &[String]) -> String {
    format!(
        "{machine}: nothing changed; {}. 按占用人的信息决定：等、换资源或换一台登记的机器，或确认它已不再使用后 take（--from 占用人 --resources …）",
        found.join("; ")
    )
}

/// Refuse names a lease does not hold. Example: {svc-a}, [svc-z] -> Err("ws/k4 does not hold
/// svc-z on lab1 (holds svc-a): nothing released").
fn not_held(
    claims: &Claims,
    names: &[String],
    holder: &str,
    machine: &str,
    verb: &str,
) -> Result<(), String> {
    let missing: Vec<&str> = names
        .iter()
        .filter(|name| !claims.contains_key(*name))
        .map(String::as_str)
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let holds: Vec<&str> = claims.keys().map(String::as_str).collect();
    Err(format!(
        "{holder} does not hold {} on {machine} (holds {}): nothing {verb}",
        missing.join(", "),
        holds.join(", ")
    ))
}

/// Add claims to a lease, keeping the stronger mode of a resource it already holds.
/// Example: {svc-a: Shared} + {svc-a: Exclusive, svc-b: Shared} -> {svc-a: Exclusive, svc-b: Shared}.
fn merge(claims: &mut Claims, more: &Claims) {
    for (name, mode) in more {
        let held = claims.entry(name.clone()).or_insert(*mode);
        *held = (*held).max(*mode);
    }
}

/// The holders of a machine for messages. Example: [ws/k1, ws/k2] -> "ws/k1, ws/k2".
fn holder_names(holders: &[Lease]) -> String {
    let names: Vec<&str> = holders.iter().map(Lease::holder).collect();
    names.join(", ")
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

/// The holder an info names. Example: {"holder": "ws/k4"} -> Ok("ws/k4"); {} -> Err.
fn holder_of(info: &Map<String, Value>) -> Result<&str, String> {
    info.get("holder")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|holder| !holder.is_empty())
        .ok_or_else(|| "info needs a non-empty \"holder\"".to_owned())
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

/// Read the saved leases (blocking IO); a missing file holds none, and an older gsdv's single
/// lease of a machine reads as the whole machine, exclusive.
/// Example: {"lab1": [{"info": {"holder": "ws/k4"}, "since": "…", "claims": {…}}]} -> lab1 held.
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
