//! The machines of a workspace as its `lease-list` tells them (docs/nmk-workflow.md, 「lease-list 的输出」):
//! which are free, who holds what on them, what for and since when. [`read`] takes the output of gsdv's
//! own lease set and of a workspace's Makefile; [`lines`] are the rows of the tab 「机器」, the same in
//! every front end. Nothing here runs a command: that is `workspace::nmk::machines`.
use crate::data::AppLanguage;
use crate::i18n;
use crate::nmk_model::NmkFolds;
use serde::Serialize;
use serde_json::{Map, Value};

/// What is known of a workspace's machines.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Machines {
    /// Not read yet.
    #[default]
    Waiting,
    /// The workspace tests on this computer only: no machines.
    Local,
    /// How the workspace uses machines is not settled yet.
    Unsettled,
    /// Its `lease-list` failed or printed something else.
    Failed {
        /// Why, e.g. "make lease-list: No rule to make target".
        why: String,
    },
    /// The machines in the order of `lease-list`.
    Listed {
        /// None registered: empty.
        machines: Vec<Machine>,
        /// Who waits for one in gsdv's queue, the next one first.
        queue: Vec<Wait>,
        /// The queue starts nothing until the main dialogue lets it go on.
        stopped: bool,
    },
}

/// A job that waits for a machine, e.g. {id: "t12", what: "c34 k13：tasks", why: "等 lab1：…"}.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Wait {
    /// The job, e.g. "t12".
    pub id: String,
    /// What for.
    pub what: String,
    /// What it waits for.
    pub why: String,
    /// Since when, Unix ms.
    pub since: Option<u64>,
}

/// One machine, e.g. {name: "lab1", address: "10.0.0.5", holders: [ws/m1/k4]}.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Machine {
    /// Its name in the lease commands, e.g. "lab1".
    pub name: String,
    /// How to reach it, e.g. "10.0.0.5"; "" when it is not told.
    pub address: String,
    /// What it is or is for; "" when it is not told.
    pub about: String,
    /// What tests can ask for, e.g. ["x86"].
    pub tags: Vec<String>,
    /// How much of it is taken.
    pub taken: Taken,
    /// Who holds something on it, as listed.
    pub holders: Vec<Holder>,
}

/// How much of a machine is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Taken {
    /// Nobody holds anything.
    Free,
    /// Someone holds some of its resources.
    Partly,
    /// Someone holds the whole machine (`*`).
    Whole,
    /// It is switched off for leases.
    Off,
}

impl Taken {
    /// In words. Example: Whole -> "Whole machine in use" (整台占用).
    pub fn text(self, language: AppLanguage) -> &'static str {
        let source = match self {
            Self::Free => "Free",
            Self::Partly => "Partly in use",
            Self::Whole => "Whole machine in use",
            Self::Off => "Out of use",
        };
        i18n::text(language, source)
    }

    /// As a glyph where there are only characters. Example: Partly -> "◐".
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Free => "●",
            Self::Partly => "◐",
            Self::Whole => "■",
            Self::Off => "○",
        }
    }
}

/// Who holds something on a machine; several leases of one holder there are one of these. Example:
/// {who: "m1 / k4", what: "c12 upload", since: 1767196800000, exclusive: ["svc-a"], shared: []}.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Holder {
    /// The holder without the name of this workspace, e.g. "m1 / k4" for "ws/m1/k4".
    pub who: String,
    /// What for, as they said; "" when they did not.
    pub what: String,
    /// Since when, Unix ms; None when it is not told.
    pub since: Option<u64>,
    /// What they hold alone, by name; `*` is the whole machine.
    pub exclusive: Vec<String>,
    /// What they share with others.
    pub shared: Vec<String>,
    /// They borrowed it from gsdv and their time is over.
    pub late: bool,
}

/// A text field of `object`, "" when it is absent or empty. Example: ({"name": "lab1"}, ["machine",
/// "name"]) -> "lab1": the first name that has one.
fn field(object: &Value, names: &[&str]) -> String {
    let found = names.iter().filter_map(|name| object.get(name)?.as_str());
    let mut found = found.map(str::trim).filter(|text| !text.is_empty());
    found.next().unwrap_or_default().to_owned()
}

/// The words of a list. Example: ["x86", " ui "] -> [x86, ui]; absent -> [].
fn words(list: Option<&Value>) -> Vec<String> {
    let list = list.and_then(Value::as_array).into_iter().flatten();
    let list = list.filter_map(Value::as_str).map(str::trim);
    let list = list.filter(|word| !word.is_empty());
    list.map(str::to_owned).collect()
}

/// A time of `object` in Unix ms. Example: {"since": "2027-01-01T00:00:00+08:00"} -> Some(1798732800000).
fn since(object: &Value) -> Option<u64> {
    let at = object.get("since")?.as_str()?;
    let at = chrono::DateTime::parse_from_rfc3339(at).ok()?;
    u64::try_from(at.timestamp_millis()).ok()
}

/// The machines in the output of `lease-list`; `workspace` is the name of the workspace's folder, which
/// starts the holders in it. `tags` are a list of words. A machine is named by `machine` or `name`, what is held by `claims`
/// (`{"svc-a": "shared"}`) or `resources` (`{"svc-a": {"mode": "shared", "since": "…"}}`). Example:
/// {"machines": [{"machine": "lab1", "address": "…", "leases": []}]} -> [lab1, free].
pub fn read(text: &str, workspace: &str) -> Result<Vec<Machine>, String> {
    let value: Value = serde_json::from_str(text.trim()).map_err(|error| error.to_string())?;
    let machines = value.get("machines").and_then(Value::as_array);
    let machines = machines.ok_or("no \"machines\" in its output")?;
    let machines = machines.iter().map(|row| {
        let mut holders: Vec<Holder> = Vec::new();
        let leases = row.get("leases").and_then(Value::as_array);
        for lease in leases.into_iter().flatten() {
            hold(&mut holders, lease, workspace);
        }
        let whole = |holder: &Holder| {
            holder
                .exclusive
                .iter()
                .any(|name| name == crate::lease::WHOLE)
        };
        let off = row.get("disabled").and_then(Value::as_bool) == Some(true);
        Machine {
            name: field(row, &["machine", "name"]),
            address: field(row, &["address"]),
            about: field(row, &["usage", "description"]),
            tags: words(row.get("tags")),
            taken: match () {
                _ if holders.iter().any(whole) => Taken::Whole,
                _ if !holders.is_empty() => Taken::Partly,
                _ if off => Taken::Off,
                _ => Taken::Free,
            },
            holders,
        }
    });
    Ok(machines.collect())
}

/// Add a lease to its holder among `holders`. Example: a second lease of k4, on svc-b -> k4 holds both,
/// since the earlier one.
fn hold(holders: &mut Vec<Holder>, lease: &Value, workspace: &str) {
    let info = lease.get("info").unwrap_or(&Value::Null);
    let mut name = field(lease, &["holder"]);
    if name.is_empty() {
        name = field(info, &["holder"]);
    }
    let own = name.strip_prefix(workspace);
    let own = own.and_then(|rest| rest.strip_prefix('/'));
    let who = own.unwrap_or(&name).replace('/', " / ");
    let at = match holders.iter().position(|holder| holder.who == who) {
        Some(at) => at,
        None => {
            holders.push(Holder {
                who,
                what: String::new(),
                since: None,
                exclusive: Vec::new(),
                shared: Vec::new(),
                late: false,
            });
            holders.len() - 1
        }
    };
    let holder = &mut holders[at];
    if holder.what.is_empty() {
        holder.what = field(info, &["purpose"]);
    }
    let mut times = vec![since(lease)];
    let none = Map::new();
    let held = lease.get("resources").or_else(|| lease.get("claims"));
    for (name, claim) in held.and_then(Value::as_object).unwrap_or(&none) {
        times.push(since(claim));
        let mode = claim.as_str().or_else(|| claim.get("mode")?.as_str());
        let list = match mode {
            Some("shared") => &mut holder.shared,
            _ => &mut holder.exclusive,
        };
        if !list.contains(name) {
            list.push(name.clone());
        }
    }
    let earliest = times.into_iter().chain([holder.since]).flatten().min();
    holder.since = earliest;
}

/// A row of the tab 「机器」.
#[derive(Debug, Clone, PartialEq)]
pub enum MachineLine<'a> {
    /// A sentence instead of machines and whether it is a problem, e.g. ("make lease-list: …", true).
    Say(String, bool),
    /// A machine and whether what is under it shows all.
    Machine(&'a Machine, bool),
    /// Of an open one: its address and what it is.
    About(String),
    /// Who holds something on the machine above.
    Holder(&'a Holder),
    /// Of an open one: what the holder above holds, e.g. "Exclusive: svc-a, svc-b".
    Claims(String),
    /// Above those who wait, e.g. "Queue (3)", and whether the queue is stopped.
    Queue(String, bool),
    /// Somebody who waits; why is the next row.
    Wait(&'a Wait),
    /// Why, e.g. "等 lab1：ws/m1/k4 占着".
    Why(&'a str),
}

/// The rows of the tab: each machine with its holders, and under one the user opened its address and
/// what each holds. Example: lab1 free, lab2 held by k4, lab2 opened -> [lab1, lab2, its address, k4,
/// "Exclusive: svc-a"]; below them who waits for one, if anybody does.
pub fn lines<'a>(
    machines: &'a Machines,
    folds: &NmkFolds,
    language: AppLanguage,
) -> Vec<MachineLine<'a>> {
    let say = |source| {
        vec![MachineLine::Say(
            i18n::text(language, source).to_owned(),
            false,
        )]
    };
    let machines = match machines {
        Machines::Waiting => return say("Reading the machines..."),
        Machines::Local => return say("This workspace tests on this computer only"),
        Machines::Unsettled => return say("How tests use machines is not settled yet"),
        Machines::Failed { why } => return vec![MachineLine::Say(why.clone(), true)],
        Machines::Listed { machines, .. } if machines.is_empty() => {
            return say("No machines registered");
        }
        Machines::Listed {
            machines,
            queue,
            stopped,
        } => (machines, queue, *stopped),
    };
    let (machines, queue, stopped) = machines;
    let mut lines = Vec::new();
    for machine in machines {
        let open = folds.machine_open(&machine.name);
        lines.push(MachineLine::Machine(machine, open));
        let tags = machine.tags.join(i18n::text(language, ", "));
        let about = [
            machine.address.as_str(),
            machine.about.as_str(),
            tags.as_str(),
        ];
        let about: Vec<&str> = about.into_iter().filter(|text| !text.is_empty()).collect();
        if open && !about.is_empty() {
            lines.push(MachineLine::About(about.join(" · ")));
        }
        for holder in &machine.holders {
            lines.push(MachineLine::Holder(holder));
            let held = [
                ("Exclusive: {names}", &holder.exclusive),
                ("Shared: {names}", &holder.shared),
            ];
            for (source, names) in held
                .into_iter()
                .filter(|(_, names)| open && !names.is_empty())
            {
                let whole = i18n::text(language, "the whole machine");
                let names: Vec<&str> = names
                    .iter()
                    .map(|name| {
                        if name == crate::lease::WHOLE {
                            whole
                        } else {
                            name
                        }
                    })
                    .collect();
                let names = names.join(i18n::text(language, ", "));
                let text = i18n::text_with_arg(language, source, "{names}", names);
                lines.push(MachineLine::Claims(text));
            }
        }
    }
    if stopped || !queue.is_empty() {
        let source = match stopped {
            true => "Queue ({count}), stopped",
            false => "Queue ({count})",
        };
        let count = queue.len().to_string();
        let text = i18n::text_with_arg(language, source, "{count}", count);
        lines.push(MachineLine::Queue(text, stopped));
    }
    for wait in queue {
        lines.push(MachineLine::Wait(wait));
        lines.push(MachineLine::Why(&wait.why));
    }
    lines
}
