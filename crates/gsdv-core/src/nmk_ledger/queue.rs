//! The queue for the test machines: what waits for one, what has one, and what still has to be given
//! back. A K hands in tests (or asks for a machine to look at something), gsdv hands in the tests of
//! a delivery; `workspace/nmk/queue.rs` is the only one that takes machines for them and gives them back.
//! The order of [`Ledger::queue`] is the order of the queue. [`next`] says who gets a machine now.
use super::{Ledger, MailKind};
use crate::lease::{Claims, clash};
use crate::nmk_verify::Purpose;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// What joins the machines of one place, all of them or none, e.g. "lab1+lab2".
const BOTH: char = '+';

/// One thing that needs a machine, e.g. t12: tasks/重启后还在 of c34 for k13, on lab1 or lab2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    /// Its ID, e.g. "t12".
    pub id: String,
    /// The change it is for, e.g. "c34".
    pub change: String,
    /// The K that handed it in, e.g. Some("k13"); None: gsdv, for a delivery or a landing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k: Option<String>,
    /// When it was handed in, Unix ms.
    pub at: u64,
    /// Where it may run, the first free one is taken, e.g. ["lab1", "lab2"]; "lab1+lab2" needs both.
    pub places: Vec<String>,
    /// What it takes of each machine, e.g. {"svc-a": Shared}.
    pub claims: Claims,
    /// What it does there.
    pub work: Work,
    /// How far it is.
    #[serde(default)]
    pub state: JobState,
    /// Why it has to end early; its machine goes back once it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<Stop>,
    /// Which run of its tests is the current one, counted up for each that is to start, e.g. 2.
    #[serde(default)]
    pub run: u32,
    /// How often a run died without a result, e.g. 1 after a power cut.
    #[serde(default)]
    pub died: u32,
}

/// What a job does on its machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Work {
    /// Tests of one commit, run by gsdv.
    Tests(Box<JobTests>),
    /// The K has the machine for itself, e.g. to look at the logs there.
    Borrow(Borrow),
}

/// The tests of a job, e.g. [tasks/重启后还在] of 3f2a9c1 in svc.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobTests {
    /// The repository, relative to the workspace, e.g. "svc".
    pub repo: PathBuf,
    /// The commit, e.g. "3f2a9c1…".
    pub commit: String,
    /// Its tree, by which results are kept, e.g. "4be1…".
    pub tree: String,
    /// The tests, e.g. ["tasks/重启后还在"].
    pub tests: Vec<String>,
    /// They are commands, whatever the workspace runs its tests by (delivered to an older gsdv).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub command: bool,
    /// Directory of the logs and the report.
    pub out: PathBuf,
    /// Minutes the K keeps the machine when a test did not pass, e.g. 15; 0: none.
    #[serde(default)]
    pub keep: u64,
    /// The run of the change it belongs to; None: a K's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<Gate>,
}

/// The run of a change ([`crate::nmk_verify::NmkVerifyRun`]) a job belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    /// Why it runs.
    pub purpose: Purpose,
    /// The delivered head, e.g. "9f1e2a…".
    pub head: String,
}

/// A machine lent to a K, e.g. 30 minutes for "查日志".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Borrow {
    /// For how long, e.g. 30.
    pub minutes: u64,
    /// What for.
    pub why: String,
    /// The time was made longer once already.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extended: bool,
    /// What the K, then the M was told of the end of its time.
    #[serde(default)]
    pub told: Told,
}

/// What was said about the end of a borrowed machine's time; later ones include the earlier.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Told {
    /// Nothing yet.
    #[default]
    Nothing,
    /// It is over in a few minutes.
    Soon,
    /// It is over, but something still runs there.
    Over,
}

/// How far a job is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    /// In the queue.
    #[default]
    Waiting,
    /// It has its machine.
    Held {
        /// Which of its places, e.g. "lab1".
        place: String,
        /// Since when, Unix ms.
        since: u64,
        /// Of a borrowed one: until when, Unix ms.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<u64>,
    },
    /// It is over; the machine still has to be given back.
    Returning {
        /// Which, e.g. "lab1".
        place: String,
        /// It waits for a machine again afterwards, at its old position in the queue.
        again: bool,
    },
}

/// Why a job that has its machine is ended early.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    /// Nobody wants it any more, e.g. its change was cancelled.
    Withdrawn,
    /// The queue was stopped: it runs again from the start once the queue goes on.
    Again,
}

impl Job {
    /// Its number, e.g. "t12" -> 12.
    pub fn serial(&self) -> u64 {
        super::serial_of(&self.id)
    }

    /// The place it has now, e.g. Some("lab1"); None while it waits.
    pub fn place(&self) -> Option<&str> {
        match &self.state {
            JobState::Waiting => None,
            JobState::Held { place, .. } | JobState::Returning { place, .. } => Some(place),
        }
    }

    /// Its tests; None: a borrowed machine.
    pub fn tests(&self) -> Option<&JobTests> {
        match &self.work {
            Work::Tests(tests) => Some(tests),
            Work::Borrow(_) => None,
        }
    }

    /// Whether it belongs to a run of its change, not to a K.
    pub fn gate(&self) -> Option<&Gate> {
        self.tests()?.gate.as_ref()
    }

    /// Every machine of its places, each once. Example: ["lab1+lab2", "lab1+lab3"] -> [lab1, lab2, lab3].
    pub fn machines(&self) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        for name in self.places.iter().flat_map(|place| machines_of(place)) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// For whom and what, as the holder of the machine tells it to others.
    /// Example: -> "c34 k13：tasks/重启后还在"; of a delivery -> "c34 交付：…".
    pub fn purpose(&self) -> String {
        let who = match (&self.k, self.gate().map(|gate| gate.purpose)) {
            (Some(k), _) => k.as_str(),
            (None, Some(Purpose::Land)) => "合入前",
            (None, _) => "交付",
        };
        let what = match &self.work {
            Work::Tests(tests) => tests.tests.join("、"),
            Work::Borrow(borrow) => format!("借用，{}", borrow.why),
        };
        format!("{} {who}：{what}", self.change)
    }
}

/// The machines of a place. Example: "lab1+lab2" -> lab1, lab2; "lab1" -> lab1.
pub fn machines_of(place: &str) -> impl Iterator<Item = &str> {
    place.split(BOTH)
}

/// A machine as [`next`] needs it: what is held there, by whom.
#[derive(Debug, Clone, Default)]
pub struct Occupied {
    /// It is switched off for leases.
    pub off: bool,
    /// Each holder with what it holds, e.g. [("ws/m1/k4", {"svc-a": Exclusive})].
    pub held: Vec<(String, Claims)>,
}

/// Who gets a machine now and why the others do not.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Turn {
    /// (job, place), e.g. [("t12", "lab1")].
    pub given: Vec<(String, String)>,
    /// The reason of each job that goes on waiting, e.g. {"t13": "lab1：排在 t9 后面"}.
    pub why: BTreeMap<String, String>,
}

/// Whether two sets of claims cannot be held side by side. Example: {svc-a: Shared} twice -> false;
/// {"*": Exclusive} with anything -> true.
fn meet(a: &Claims, b: &Claims) -> bool {
    a.iter().any(|(name, mode)| {
        b.iter()
            .any(|(other, held)| clash((name, *mode), (other, *held)))
    })
}

/// First come, first served: a job gets the first of its places where nothing it needs is held, and
/// nothing an earlier waiting job needs there either. So a later job goes first only when it keeps
/// no earlier one waiting. `waiting` are the waiting jobs in the order of the queue; holders that start
/// with `own` are jobs of this queue and go by their ID.
/// Example: t9 wants all of lab1, where k4 has svc-a; t12 wants svc-b of lab1 -> nobody, t12:
/// "lab1：排在 t9 后面"; were t12 content with lab2 too, free -> t12 on lab2. Any two of three machines
/// will do, t7 has two and t8 the third -> "lab1、lab2：t7 占着；lab3：t8 占着".
pub fn next(waiting: &[&Job], machines: &BTreeMap<String, Occupied>, own: &str) -> Turn {
    let mut turn = Turn::default();
    // What is spoken for on each machine by the jobs looked at so far.
    let mut spoken: BTreeMap<&str, Vec<(&str, &Claims)>> = BTreeMap::new();
    for job in waiting {
        // Each reason once, with every machine it is about.
        let mut whys: Vec<(String, Vec<&str>)> = Vec::new();
        let given = job.places.iter().find(|place| {
            let blocked = machines_of(place).find_map(|name| {
                let why = match machines.get(name) {
                    None => Some("没有这台".to_owned()),
                    Some(machine) if machine.off => Some("停用了".to_owned()),
                    Some(machine) => {
                        let holds = machine.held.iter();
                        let mut holds = holds.filter(|(_, held)| meet(held, &job.claims));
                        holds.next().map(|(who, _)| {
                            let who = who.strip_prefix(own).unwrap_or(who);
                            format!("{who} 占着")
                        })
                    }
                };
                let why = why.or_else(|| {
                    let mut ahead = spoken.get(name).into_iter().flatten();
                    ahead
                        .find(|(_, claims)| meet(claims, &job.claims))
                        .map(|(id, _)| format!("排在 {id} 后面"))
                });
                why.map(|why| (name, why))
            });
            match blocked {
                Some((name, why)) => {
                    match whys.iter_mut().find(|(known, _)| *known == why) {
                        Some((_, names)) if names.contains(&name) => {}
                        Some((_, names)) => names.push(name),
                        None => whys.push((why, vec![name])),
                    }
                    false
                }
                None => true,
            }
        });
        // One that got its place no longer needs the others.
        let places = given.map_or(job.places.as_slice(), std::slice::from_ref);
        for name in places.iter().flat_map(|place| machines_of(place)) {
            spoken.entry(name).or_default().push((&job.id, &job.claims));
        }
        match given {
            Some(place) => turn.given.push((job.id.clone(), place.clone())),
            None => {
                let whys = whys.iter();
                let whys = whys.map(|(why, names)| format!("{}：{why}", names.join("、")));
                let whys: Vec<String> = whys.collect();
                turn.why.insert(job.id.clone(), whys.join("；"));
            }
        }
    }
    turn
}

impl Ledger {
    /// Put a job at the end of the queue and return its ID. Example: t11 was the last one -> "t12".
    pub fn hand_in(&mut self, mut job: Job) -> String {
        self.serials.job += 1;
        job.id = format!("t{}", self.serials.job);
        let id = job.id.clone();
        self.queue.push(job);
        id
    }

    /// The job with this ID, e.g. "t12".
    pub fn job(&self, id: &str) -> Option<&Job> {
        self.queue.iter().find(|job| job.id == id)
    }

    /// The same, to change it.
    pub fn job_mut(&mut self, id: &str) -> Option<&mut Job> {
        self.queue.iter_mut().find(|job| job.id == id)
    }

    /// The jobs K's handed in for a change, e.g. "c34" -> [t12]; none of gsdv's own.
    pub fn jobs_of<'a>(&'a self, change: &'a str) -> impl Iterator<Item = &'a Job> {
        self.queue
            .iter()
            .filter(move |job| job.k.is_some() && job.change == change)
    }

    /// Nobody wants a job any more: one that waits leaves the queue, one that has its machine ends and
    /// gives it back. Example: t12 running -> it stops, nobody is told; t13 waiting -> gone.
    pub fn withdraw_job(&mut self, id: &str) {
        self.queue
            .retain(|job| job.id != id || job.state != JobState::Waiting);
        let Some(job) = self.job_mut(id) else {
            return;
        };
        match (&mut job.state, &job.work) {
            (JobState::Returning { again, .. }, _) => *again = false,
            (JobState::Held { .. }, Work::Tests(_)) => job.stop = Some(Stop::Withdrawn),
            (JobState::Held { place, .. }, Work::Borrow(_)) => {
                let place = std::mem::take(place);
                job.state = JobState::Returning {
                    place,
                    again: false,
                };
            }
            (JobState::Waiting, _) => {}
        }
    }

    /// Move a waiting job to the front; false: it waits no more. Example: [t9, t12], "t12" -> [t12, t9].
    pub fn job_first(&mut self, id: &str) -> bool {
        let waits = |job: &Job| job.id == id && job.state == JobState::Waiting;
        let Some(at) = self.queue.iter().position(waits) else {
            return false;
        };
        let job = self.queue.remove(at);
        self.queue.insert(0, job);
        true
    }

    /// Stop the queue, with the tests that run on machines, which then wait again; or let it go on.
    /// Example: t12 running, `true` -> t12 ends and keeps its position; `false` -> it runs again.
    pub fn stop_queue(&mut self, stop: bool) {
        self.queue_stopped = stop;
        for job in self.queue.iter_mut().filter(|_| stop) {
            let runs = matches!(job.state, JobState::Held { .. }) && job.tests().is_some();
            if runs && job.stop.is_none() {
                job.stop = Some(Stop::Again);
            }
        }
    }

    /// A job's machine is back: it leaves the queue, or waits again. Example: t12 passed -> gone;
    /// t13, ended by `queue --stop` -> Waiting.
    pub fn job_returned(&mut self, id: &str) {
        let Some(at) = self.queue.iter().position(|job| job.id == id) else {
            return;
        };
        match self.queue[at].state {
            JobState::Returning { again: true, .. } => self.queue[at].state = JobState::Waiting,
            JobState::Returning { .. } => {
                self.queue.remove(at);
            }
            _ => {}
        }
    }

    /// A word on a K's job: mail on its change. A change that is over needs none.
    /// Example: (t12 of c34, TestsDone, "t12 跑完了 …") -> #41 on c34.
    pub fn mail_job(&mut self, change: &str, kind: MailKind, text: &str, at: u64) {
        let Some(m) = self
            .changes
            .get(change)
            .filter(|one| one.is_open())
            .map(|one| one.m.clone())
        else {
            return;
        };
        if let Err(error) = self.append_mail(&m, Some(change), kind, text, at) {
            log::warn!("{change}: {error}");
        }
    }
}
