//! The queue for the test machines: what waits for one, what has one, and what still has to be given
//! back. A K hands in tests (or asks for a machine to look at something), gsdv hands in the tests of
//! a delivery; `workspace/nmk/queue.rs` is the only one that takes machines for them and gives them back.
//! The order of [`Ledger::queue`] is the one they were handed in; [`super::Shares`] makes the order they get a
//! machine in, [`next`] says who gets one now. Tests whose product can be built before wait for that first
//! ([`Job::prepared`]), without a machine.
//!
//! Tests of the same commit that were handed in as several jobs run together when their turn comes on
//! the same machine: the first of them holds it and the others ride with it ([`Job::rides`]), so that
//! the code is deployed once. Each job is over, and its K hears of it, when its own tests are.
use super::{Ledger, MailKind, Want};
use crate::lease::{Claims, WHOLE, clash};
use crate::nmk_verify::Purpose;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The most different reasons told of a job that waits for one of many machines.
const REASONS: usize = 3;

/// What joins the names of the machines a job has together, e.g. "lab1+lab2"; people read [`shown`].
pub(super) const BOTH: char = '+';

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
    /// The machines it needs at the same time, the one under test first, e.g. [an x86 one, any other].
    #[serde(default)]
    pub machines: Vec<Want>,
    /// Where it may run as the machines are now, found anew at each look ([`super::places_for`]), e.g.
    /// ["lab1+lab2", "lab1+lab3"]; the first free one is taken.
    #[serde(skip)]
    pub places: Vec<String>,
    /// Why only the machines named do, e.g. Some("旧版本只装在这台").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<String>,
    /// The machines a later job had while this one waited for another to go with them; once each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub let_by: Vec<String>,
    /// The main dialogue put it before all others (`queue --first`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub first: bool,
    /// What its tests need is built: its folder below `builds/` ([`crate::verify::scene::build_dir`]), e.g.
    /// Some("4be1…"). None: nothing to build before, or not done yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepared: Option<String>,
    /// The machines that what was built runs on, e.g. ["lab1", "lab2"]; empty: on each it may get.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub built_for: Vec<String>,
    /// What it does there.
    pub work: Work,
    /// How far it is.
    #[serde(default)]
    pub state: JobState,
    /// Why it has to end early; its machine goes back once it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<Stop>,
    /// The job whose machine and run it shares, e.g. Some("t12"); None: it has its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rides: Option<String>,
    /// Nobody waits for its own tests any more (they are over and told, or withdrawn); it still has its
    /// machine for the jobs that ride with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub over: bool,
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
    /// Longest all of them may take, e.g. 40.
    #[serde(default)]
    pub minutes: u64,
    /// Directory of the logs and the report.
    pub out: PathBuf,
    /// Minutes the K keeps the machine when a test did not pass, e.g. 15; 0: none.
    #[serde(default)]
    pub keep: u64,
    /// The run of the change it belongs to; None: a K's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<Gate>,
    /// The commit is broken on purpose, to see that the tests notice: they run on this normal code after it, on the same
    /// machine, so that no broken one stays there. None: nothing is broken, or the normal code runs already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<Normal>,
}

/// The code a commit that is broken on purpose was made from, e.g. 9f1e2a before 3f2a9c1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Normal {
    /// The commit before the broken one.
    pub commit: String,
    /// Its tree.
    pub tree: String,
    /// Where what its tests need is built, as [`Job::prepared`]; None: it is not built yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepared: Option<String>,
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
    /// What the K may run there, built before it got the machine; None: it looks or changes things by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tests: Option<Box<JobTests>>,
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

    /// The tests it is about, which need something built before it gets its machine: those gsdv runs, or those a K wants
    /// to run itself on a machine it borrows.
    pub fn code(&self) -> Option<&JobTests> {
        match &self.work {
            Work::Tests(tests) => Some(tests),
            Work::Borrow(borrow) => borrow.tests.as_deref(),
        }
    }

    /// What still has to be built before it gets a machine: (commit, tree); None: nothing.
    /// Example: 3f2a9c1, broken on purpose -> that, then the normal 9f1e2a, then None.
    pub fn unbuilt(&self) -> Option<(&str, &str)> {
        let tests = self.code()?;
        if self.prepared.is_none() {
            return Some((&tests.commit, &tests.tree));
        }
        let normal = tests.normal.as_ref();
        let normal = normal.filter(|normal| normal.prepared.is_none())?;
        Some((&normal.commit, &normal.tree))
    }

    /// What [`Self::unbuilt`] names is built as `key` and runs on `machines`.
    pub fn built(&mut self, key: &str, machines: &[String]) {
        let normal = match &mut self.work {
            Work::Tests(tests) if self.prepared.is_some() => tests.normal.as_mut(),
            _ => None,
        };
        let prepared = normal.map_or(&mut self.prepared, |normal| &mut normal.prepared);
        *prepared = Some(key.to_owned());
        self.built_for = machines.to_vec();
    }

    /// Its broken code is done with: what it runs from now on is the normal one.
    /// Example: t12 of the broken 3f2a9c1 -> of 9f1e2a, to be run as its next run.
    pub fn back_to_normal(&mut self) {
        let Work::Tests(tests) = &mut self.work else {
            return;
        };
        let Some(normal) = tests.normal.take() else {
            return;
        };
        tests.commit = normal.commit;
        tests.tree = normal.tree;
        self.prepared = normal.prepared;
        self.run += 1;
        self.died = 0;
    }

    /// The tests gsdv runs; None: a borrowed machine.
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

    /// Whether the two may run together, deployed once: tests of K's of the same code of a change. Not
    /// those that keep the machine when they do not pass, which is theirs alone then, nor broken code.
    /// Example: t12 and t14, both of 3f2a9c1 of c34 -> true; t14 of a later commit -> false.
    pub fn goes_with(&self, other: &Self) -> bool {
        let (Some(a), Some(b)) = (self.tests(), other.tests()) else {
            return false;
        };
        let alone =
            |tests: &JobTests| tests.gate.is_some() || tests.keep > 0 || tests.normal.is_some();
        (&self.change, &self.k, &a.repo, &a.tree) == (&other.change, &other.k, &b.repo, &b.tree)
            && !alone(a)
            && !alone(b)
    }

    /// Every machine it may get, each once. Example: places ["lab1+lab2", "lab1+lab3"] -> [lab1, lab2, lab3].
    pub fn names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        for name in self.places.iter().flat_map(|place| machines_of(place)) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// The machines of `place` with what it takes of each.
    /// Example: [svc-a of an x86 one, all of another] on "lab1+lab2" -> (lab1, {svc-a}), (lab2, {*}).
    fn taken<'a, 'p>(&'a self, place: &'p str) -> impl Iterator<Item = (&'p str, &'a Claims)> {
        machines_of(place).zip(self.machines.iter().map(|want| &want.takes))
    }

    /// What its machines have to be, one entry each, e.g. ["x86", "any"].
    pub fn conditions(&self) -> Vec<String> {
        self.machines.iter().map(|want| want.is.clone()).collect()
    }

    /// What it waits for, when who has that is not known.
    /// Example: [any] -> "1 台机器"; [x86, ui] -> "2 台机器（x86；ui）".
    pub fn wanted(&self) -> String {
        let count = self.machines.len();
        let all = self.conditions();
        match all.iter().all(|is| is == super::ANY) {
            true => format!("{count} 台机器"),
            false => format!("{count} 台机器（{}）", all.join("；")),
        }
    }

    /// Whether a later job may have `machine` while this one waits: it needs another machine together
    /// with it, so that one would only stand idle. Once for each, and not more often than it needs
    /// machines, so that its turn comes. Example: ["lab1+lab2"] waiting for lab1 -> lab2 once.
    fn lets_by(&self, machine: &str) -> bool {
        let with = |place: &&String| machines_of(place).any(|name| name == machine);
        let counts = self.places.iter().filter(with);
        let count = counts.map(|place| machines_of(place).count()).min();
        count.is_some_and(|count| count > 1 && self.let_by.len() < count)
            && !self.let_by.iter().any(|known| known == machine)
    }

    /// For whom and what, as the holder of the machine tells it to others.
    /// Example: -> "c34 k13：tasks/重启后还在"; of a delivery -> "c34 交付：…".
    pub fn purpose(&self) -> String {
        self.purpose_with(&[])
    }

    /// The same with the tests of `others` that [`Job::goes_with`] it.
    /// Example: t12 with t14 -> "c34 k13：tasks/重启后还在、notes".
    pub fn purpose_with(&self, others: &[&Job]) -> String {
        let who = match (&self.k, self.gate().map(|gate| gate.purpose)) {
            (Some(k), _) => k.as_str(),
            (None, Some(Purpose::Land)) => "合入前",
            (None, _) => "交付",
        };
        let what = match &self.work {
            Work::Tests(_) => tests_of([self].into_iter().chain(others.iter().copied())).join("、"),
            Work::Borrow(borrow) => format!("借用，{}", borrow.why),
        };
        format!("{} {who}：{what}", self.change)
    }
}

/// The tests of several jobs, each once, e.g. t12 [a, b] and t14 [b, c] -> [a, b, c].
pub fn tests_of<'a>(jobs: impl Iterator<Item = &'a Job>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for test in jobs.filter_map(Job::tests).flat_map(|tests| &tests.tests) {
        if !all.contains(test) {
            all.push(test.clone());
        }
    }
    all
}

/// What several jobs that run together take of each of their machines.
/// Example: [{svc-a: Shared}] and [{svc-b: Shared}] -> [both].
pub fn claims_of<'a>(jobs: impl Iterator<Item = &'a Job>) -> Vec<Claims> {
    let claims = jobs.map(|job| job.machines.iter().map(|want| want.takes.clone()).collect());
    let add = |a: Vec<Claims>, b: Vec<Claims>| a.iter().zip(&b).map(|(a, b)| both(a, b)).collect();
    claims.reduce(add).unwrap_or_default()
}

/// The IDs of several jobs in short. Example: [t26, t27, t28, t31] -> "t26-t28、t31"; [t26, t27] ->
/// "t26、t27".
pub fn ids_of<'a>(jobs: impl Iterator<Item = &'a Job>) -> String {
    let mut spans: Vec<(u64, u64)> = Vec::new();
    for serial in jobs.map(Job::serial) {
        match spans.last_mut() {
            Some((_, last)) if *last + 1 == serial => *last = serial,
            _ => spans.push((serial, serial)),
        }
    }
    let spans = spans.into_iter().map(|(first, last)| match last - first {
        0 => format!("t{first}"),
        1 => format!("t{first}、t{last}"),
        _ => format!("t{first}-t{last}"),
    });
    spans.collect::<Vec<_>>().join("、")
}

/// The machines of a place. Example: "lab1+lab2" -> lab1, lab2; "lab1" -> lab1.
pub fn machines_of(place: &str) -> impl Iterator<Item = &str> {
    place.split(BOTH)
}

/// The place these machines make together. Example: [lab1, lab2] -> "lab1+lab2".
pub fn place_of(names: &[&str]) -> String {
    names.join(&BOTH.to_string())
}

/// A place as people read it. Example: "lab1+lab2" -> "lab1、lab2".
pub fn shown(place: &str) -> String {
    place.replace(BOTH, "、")
}

/// A machine as [`next`] needs it: what is held there, by whom.
#[derive(Debug, Clone, Default)]
pub struct Occupied {
    /// It is switched off for leases.
    pub off: bool,
    /// What it is, in the project's words, e.g. ["x86"].
    pub tags: Vec<String>,
    /// Each holder with what it holds, e.g. [("ws/m1/k4", {"svc-a": Exclusive})].
    pub held: Vec<(String, Claims)>,
}

/// Who gets a machine now and why the others do not.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Turn {
    /// Who gets one, in the order of the queue.
    pub given: Vec<Placed>,
    /// The reason of each job that goes on waiting, e.g. {"t13": "lab1：排在 t9 后面"}.
    pub why: BTreeMap<String, String>,
}

/// A job whose turn it is, with those that run together with it, e.g. t12 on lab1 with t14 and t15.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The job, which holds the machine for all of them.
    pub id: String,
    /// Where, e.g. "lab1".
    pub place: String,
    /// What all of them together take of each machine of the place.
    pub claims: Vec<Claims>,
    /// The jobs that ride with it, e.g. ["t14", "t15"].
    pub riders: Vec<String>,
    /// The earlier jobs that let it have one of its machines, e.g. [("t9", "lab2")].
    pub past: Vec<(String, String)>,
}

/// Whether two sets of claims cannot be held side by side. Example: {svc-a: Shared} twice -> false;
/// {"*": Exclusive} with anything -> true.
fn meet(a: &Claims, b: &Claims) -> bool {
    a.iter().any(|(name, mode)| {
        b.iter()
            .any(|(other, held)| clash((name, *mode), (other, *held)))
    })
}

/// What both sets take. Example: {svc-a: Shared} and {svc-a: Exclusive, svc-b: Shared} ->
/// {svc-a: Exclusive, svc-b: Shared}; the whole machine and anything -> the whole machine.
pub(super) fn both(a: &Claims, b: &Claims) -> Claims {
    if [a, b].iter().any(|one| one.contains_key(WHOLE)) {
        return crate::lease::whole_machine();
    }
    let mut all = a.clone();
    for (name, mode) in b {
        let known = all.entry(name.clone()).or_insert(*mode);
        *known = (*mode).max(*known);
    }
    all
}

/// A queue while [`next`] goes through it.
struct Round<'a> {
    /// What is held on each machine.
    machines: &'a BTreeMap<String, Occupied>,
    /// Start of the holders that are jobs of this queue, e.g. "ws/gsdv/".
    own: &'a str,
    /// What is spoken for on each machine by the jobs looked at so far.
    spoken: BTreeMap<&'a str, Vec<Word<'a>>>,
}

/// What a job looked at earlier wants or has of a machine.
struct Word<'a> {
    /// The job.
    job: &'a Job,
    /// What of it.
    claims: &'a Claims,
    /// It lets one later job have the machine first.
    lets: bool,
}

impl<'a> Round<'a> {
    /// Why `job` cannot have `place` now and which machine that is about; None: it can. What the jobs in
    /// `with` have spoken for is no reason. Example: k4 has lab1 -> ("lab1", "ws/m1/k4 占着").
    fn blocked<'p>(
        &self,
        job: &Job,
        place: &'p str,
        with: &[&'a Job],
    ) -> Option<(&'p str, String)> {
        job.taken(place).find_map(|(name, claims)| {
            let why = match self.machines.get(name) {
                None => Some("没有这台".to_owned()),
                Some(machine) if machine.off => Some("停用了".to_owned()),
                Some(machine) => {
                    let holds = machine.held.iter();
                    let mut holds = holds.filter(|(_, held)| meet(held, claims));
                    holds.next().map(|(who, _)| {
                        let who = who.strip_prefix(self.own).unwrap_or(who);
                        format!("{who} 占着")
                    })
                }
            };
            let why = why.or_else(|| {
                let mut ahead = self.spoken.get(name).into_iter().flatten();
                ahead
                    .find(|one| {
                        !one.lets
                            && meet(one.claims, claims)
                            && !with.iter().any(|known| known.id == one.job.id)
                    })
                    .map(|one| format!("排在 {} 后面", one.job.id))
            });
            why.map(|why| (name, why))
        })
    }

    /// `job` gets `place`: who let it have a machine there does not do so again.
    /// Example: t12 on lab2, for which t9 waits together with lab1 -> [(t9, lab2)].
    fn give(&mut self, job: &'a Job, place: &'a str) -> Vec<(String, String)> {
        let mut past = Vec::new();
        for (name, claims) in job.taken(place) {
            let words = self.spoken.entry(name).or_default();
            for word in words.iter_mut().filter(|word| word.lets) {
                if meet(word.claims, claims) {
                    word.lets = false;
                    let one = (word.job.id.clone(), name.to_owned());
                    if !past.contains(&one) {
                        past.push(one);
                    }
                }
            }
            let lets = false;
            words.push(Word { job, claims, lets });
        }
        // Of the rest it is asked again only after this is known.
        for (id, _) in &past {
            let words = self.spoken.values_mut().flatten();
            words
                .filter(|word| word.job.id == *id)
                .for_each(|word| word.lets = false);
        }
        past
    }

    /// `job` waits for its places.
    fn wait(&mut self, job: &'a Job) {
        for (name, claims) in job.places.iter().flat_map(|place| job.taken(place)) {
            let lets = job.lets_by(name);
            let words = self.spoken.entry(name).or_default();
            // (It may want one thing of a machine as the first of a place, another as the second.)
            let known = |word: &Word<'_>| word.job.id == job.id && word.claims == claims;
            if !words.iter().any(known) {
                words.push(Word { job, claims, lets });
            }
        }
    }
}

/// Who comes first in `waiting` is served first: a job gets the first of its places where nothing it needs is held, and
/// nothing an earlier waiting job needs there either. So a later job goes first only when it keeps
/// no earlier one waiting. One that finds no other place rides with a job that got one now, when the two
/// [`Job::goes_with`] each other, it is content with that place and nobody else waits for it there
/// before: they are deployed once and run one after the other. One that needs several machines and
/// waits lets a later job have those that are free, each once ([`Job::let_by`]). `waiting` are the waiting jobs in
/// the order they get a machine ([`super::Shares::order`]); holders that start with `own` are jobs of this queue and go by their ID.
/// Example: t9 wants all of lab1, where k4 has svc-a; t12 wants svc-b of lab1 -> nobody, t12:
/// "lab1：排在 t9 后面"; were t12 content with lab2 too, free -> t12 on lab2. Any two of three machines
/// will do, t7 has two and t8 the third -> "lab1、lab2：t7 占着；lab3：t8 占着". Only lab1 is free, t12
/// and t14 are tests of the same commit -> t12 on lab1, t14 rides.
pub fn next<'a>(
    waiting: &[&'a Job],
    machines: &'a BTreeMap<String, Occupied>,
    own: &'a str,
) -> Turn {
    let mut round = Round {
        machines,
        own,
        spoken: BTreeMap::new(),
    };
    // Who got a machine, with those that ride.
    let mut given: Vec<(Placed, Vec<&'a Job>)> = Vec::new();
    let mut turn = Turn::default();
    for &job in waiting {
        // Each reason once, with every machine it is about.
        let mut whys: Vec<(String, Vec<&str>)> = Vec::new();
        let free = job.places.iter().find(|place| {
            let Some((name, why)) = round.blocked(job, place, &[]) else {
                // Where the same code is deployed just now it rides, whatever else is free there.
                let mut mates = given.iter().filter(|(_, jobs)| job.goes_with(jobs[0]));
                return !mates.any(|(one, _)| one.place == **place);
            };
            match whys.iter_mut().find(|(known, _)| *known == why) {
                Some((_, names)) if names.contains(&name) => {}
                Some((_, names)) => names.push(name),
                None => whys.push((why, vec![name])),
            }
            false
        });
        if let Some(place) = free {
            // It no longer needs the others.
            let past = round.give(job, place);
            let one = Placed {
                id: job.id.clone(),
                place: place.clone(),
                claims: claims_of(std::iter::once(job)),
                riders: Vec::new(),
                past,
            };
            given.push((one, vec![job]));
            continue;
        }
        let ride = given.iter_mut().find_map(|(one, jobs)| {
            let place = job.places.iter().find(|place| **place == one.place)?;
            (job.goes_with(jobs[0]) && round.blocked(job, place, jobs).is_none())
                .then_some((place, one, jobs))
        });
        if let Some((place, one, jobs)) = ride {
            one.past.extend(round.give(job, place));
            one.riders.push(job.id.clone());
            jobs.push(job);
            one.claims = claims_of(jobs.iter().copied());
            continue;
        }
        round.wait(job);
        if whys.len() > REASONS {
            let text = format!("能用的 {} 台都占着，或有人排在前面", job.names().len());
            turn.why.insert(job.id.clone(), text);
            continue;
        }
        let whys = whys.iter();
        let whys = whys.map(|(why, names)| format!("{}：{why}", names.join("、")));
        let whys: Vec<String> = whys.collect();
        turn.why.insert(job.id.clone(), whys.join("；"));
    }
    turn.given = given.into_iter().map(|(one, _)| one).collect();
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

    /// The jobs K's handed in for a change and still wait for, e.g. "c34" -> [t12]; none of gsdv's own.
    pub fn jobs_of<'a>(&'a self, change: &'a str) -> impl Iterator<Item = &'a Job> {
        self.queue
            .iter()
            .filter(move |job| job.k.is_some() && !job.over && job.change == change)
    }

    /// The jobs that ride with job `id`, e.g. "t12" -> [t14, t15].
    pub fn riders<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Job> {
        let mut jobs = self.queue.iter();
        std::iter::from_fn(move || jobs.find(|job| job.rides.as_deref() == Some(id)))
    }

    /// The jobs whose tests the run of job `id` is for and that are not over, in the order of the queue.
    /// Example: t12 is over, t14 and t15 ride with it -> [t14, t15]; t12 alone -> [t12].
    pub fn open_parts<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Job> {
        let jobs = self.queue.iter();
        jobs.filter(move |job| job.id == id && !job.over || job.rides.as_deref() == Some(id))
    }

    /// The tests of a job that runs are over and told, or nobody wants them any more: one that rides
    /// leaves the queue, the one they ride with keeps the machine for them. With the last one the run ends.
    /// Example: t14, which rides with t12 -> gone; t12 -> over, t15 goes on; t15 -> the run is stopped.
    pub fn job_over(&mut self, id: &str) {
        let Some(job) = self.job_mut(id) else {
            return;
        };
        let first = job.rides.clone().unwrap_or_else(|| id.to_owned());
        job.over = true;
        self.queue.retain(|job| job.id != id || job.rides.is_none());
        if self.open_parts(&first).next().is_none()
            && let Some(first) = self.job_mut(&first)
        {
            first.stop = Some(Stop::Withdrawn);
        }
    }

    /// Nobody wants a job any more: one that waits leaves the queue, one that has its machine ends and
    /// gives it back; of several that run together only the last one wanted ends the run.
    /// Example: t12 running -> it stops, nobody is told; t13 waiting -> gone.
    pub fn withdraw_job(&mut self, id: &str) {
        self.queue
            .retain(|job| job.id != id || job.state != JobState::Waiting);
        if self.job(id).is_some_and(|job| job.rides.is_some()) || self.riders(id).next().is_some() {
            return self.job_over(id);
        }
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

    /// Move a waiting job to the front, before those of every M; false: it waits no more. Example: [t9, t12], "t12" -> [t12, t9].
    pub fn job_first(&mut self, id: &str) -> bool {
        let waits = |job: &Job| job.id == id && job.state == JobState::Waiting;
        let Some(at) = self.queue.iter().position(waits) else {
            return false;
        };
        let mut job = self.queue.remove(at);
        job.first = true;
        self.queue.insert(0, job);
        true
    }

    /// Stop the queue, with the tests that run on machines, which then wait again; or let it go on.
    /// Example: t12 running, `true` -> t12 ends and keeps its position; `false` -> it runs again.
    pub fn stop_queue(&mut self, stop: bool) {
        self.queue_stopped = stop;
        for job in self.queue.iter_mut().filter(|_| stop) {
            let runs = matches!(job.state, JobState::Held { .. })
                && job.tests().is_some()
                && job.rides.is_none();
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
