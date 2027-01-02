//! One look at the test machines, in the background: who holds what, give back what is owed, take what
//! the next jobs in the queue need. Only one goes on per workspace, and nothing else takes or gives back
//! a machine for the queue. It changes no state of gsdv: what it did comes back as [`Found`].
use crate::lease::Claims;
use crate::nmk_ledger::{Job, JobState, Occupied, Placed, claims_of, machines_of, next};
use crate::verify::leases::Leases;
use crate::verify::scene::Scene;
use crate::workspace::nmk::EventSink;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// What a look is given.
pub(super) struct Ask {
    /// Workspace root.
    pub(super) workspace: PathBuf,
    /// Its NMK folder, where the jobs have theirs ([`Scene`]).
    pub(super) nmk: PathBuf,
    /// The queue as it is now, on disk too.
    pub(super) jobs: Vec<Job>,
    /// Jobs that get no machine now, e.g. all while the queue is stopped.
    pub(super) not_now: BTreeSet<String>,
    /// Borrowed machines whose time is over, e.g. ["t13"].
    pub(super) over: Vec<String>,
}

/// What a look did and saw.
#[derive(Default)]
pub(super) struct Found {
    /// Why it could do nothing at all, e.g. "make lease-list: no answer in 60 s".
    pub(super) problem: Option<String>,
    /// Jobs that have a machine now, with those that ride with them.
    pub(super) given: Vec<Placed>,
    /// Jobs whose machine is back.
    pub(super) returned: Vec<String>,
    /// Why each other one goes on waiting, or its machine is not back yet.
    pub(super) why: BTreeMap<String, String>,
    /// Jobs that can never have a machine, with the reason.
    pub(super) refused: Vec<(String, String)>,
    /// The borrowed machines asked about: whether something runs there.
    pub(super) over: Vec<(String, bool)>,
    /// No folder and no lease is left of a job that is gone.
    pub(super) clean: bool,
}

/// The machines during one look.
struct Machines {
    /// The leases of the workspace.
    leases: Leases,
    /// What is held, kept up with what the look gives back and takes.
    now: BTreeMap<String, Occupied>,
    /// Start of the holders of this queue, e.g. "ws/gsdv/".
    own: String,
}

impl Machines {
    /// Whether job `id` holds something on `machine`.
    fn has(&self, id: &str, machine: &str) -> bool {
        let holder = format!("{}{id}", self.own);
        let held = self.now.get(machine).map(|machine| &machine.held);
        held.is_some_and(|held| held.iter().any(|(who, _)| *who == holder))
    }

    /// Give back whatever job `id` has, on any machine; Err: something is still held.
    /// Example: t12 on lab1 -> lab1 is free again; nothing held -> Ok.
    async fn give_back(&mut self, id: &str) -> Result<(), String> {
        let holder = format!("{}{id}", self.own);
        let mut failed = Ok(());
        let names: Vec<String> = self.now.keys().cloned().collect();
        for name in &names {
            if !self.has(id, name) {
                continue;
            }
            match self.leases.release(name, &holder).await {
                Ok(()) => {
                    if let Some(machine) = self.now.get_mut(name) {
                        machine.held.retain(|(who, _)| *who != holder);
                    }
                }
                Err(error) => failed = Err(format!("{name} 还没还回去：{error}")),
            }
        }
        // (What is no longer listed is back, whoever gave it back.)
        failed
    }

    /// Take `claims` of every machine of `place` for `job` and the jobs that ride with it, or none.
    /// Example: lab2 of "lab1+lab2" was taken meanwhile -> lab1 is given back, Err.
    async fn take(
        &mut self,
        job: &Job,
        riders: &[&Job],
        claims: &Claims,
        place: &str,
    ) -> Result<(), String> {
        let holder = format!("{}{}", self.own, job.id);
        let purpose = job.purpose_with(riders);
        for name in machines_of(place) {
            if self.has(&job.id, name) {
                continue;
            }
            let taken = self.leases.acquire(name, claims, &holder, &purpose).await;
            if let Some(machine) = self.now.get_mut(name)
                && taken.is_ok()
            {
                machine.held.push((holder.clone(), claims.clone()));
            }
            if let Err(error) = taken {
                return Err(format!(
                    "{name}：{}",
                    error.lines().next().unwrap_or_default()
                ));
            }
        }
        Ok(())
    }
}

/// Look once. Example: t12 first in the queue, lab1 free -> lab1 is leased to ws/gsdv/t12, given:
/// [(t12, lab1)]; the lease service does not answer -> problem, nothing touched.
pub(super) async fn look(ask: Ask, sink: &EventSink) -> Found {
    let mut found = Found::default();
    let nmk = ask.nmk.clone();
    let left = crate::task::spawn_blocking(move || Scene::all(&nmk)).await;
    if ask.jobs.is_empty() && matches!(left, Ok(Ok(left)) if left.is_empty()) {
        // No job and nothing left of one: the lease service need not be asked.
        found.clean = true;
        return found;
    }
    let leases = match Leases::of(sink, &ask.workspace).await {
        Ok(leases) => leases,
        Err(why) => {
            let waiting = ask.jobs.iter().filter(|job| job.state == JobState::Waiting);
            found.refused = waiting.map(|job| (job.id.clone(), why.clone())).collect();
            found.problem = Some(why);
            return found;
        }
    };
    let workspace = ask.workspace.file_name().unwrap_or_default();
    let mut machines = match leases.machines().await {
        Ok(now) => Machines {
            leases,
            now,
            own: format!("{}/gsdv/", workspace.to_string_lossy()),
        },
        Err(why) => {
            found.problem = Some(why);
            return found;
        }
    };
    found.clean = clear_left(&ask, &mut machines).await;
    for job in &ask.jobs {
        match &job.state {
            // A gsdv that ended between taking it and writing that down left it.
            JobState::Waiting => {
                if let Err(why) = machines.give_back(&job.id).await {
                    log::warn!("{}: {why}", job.id);
                }
            }
            JobState::Returning { .. } => match machines.give_back(&job.id).await {
                Ok(()) => found.returned.push(job.id.clone()),
                Err(why) => {
                    found.why.insert(job.id.clone(), why);
                }
            },
            // The one it rides with has it.
            JobState::Held { .. } if job.rides.is_some() => {}
            // The lease service lost it, or somebody took it: whatever runs there goes on.
            JobState::Held { place, .. } => {
                let riders = ask.jobs.iter();
                let riders = riders.filter(|one| one.rides.as_ref() == Some(&job.id));
                let riders: Vec<&Job> = riders.collect();
                let claims = claims_of([job].into_iter().chain(riders.iter().copied()));
                if let Err(why) = machines.take(job, &riders, &claims, place).await {
                    found.why.insert(job.id.clone(), why);
                }
            }
        }
    }
    give(&ask, &mut machines, &mut found).await;
    let nmk = ask.nmk.clone();
    let over = crate::task::spawn_blocking(move || {
        let uses = |id: String| {
            let uses = Scene::of(&nmk, &id).in_use();
            (id, uses)
        };
        ask.over.into_iter().map(uses).collect()
    });
    found.over = over.await.unwrap_or_default();
    found
}

/// Take machines for the jobs whose turn it is.
async fn give(ask: &Ask, machines: &mut Machines, found: &mut Found) {
    let mut waiting: Vec<&Job> = Vec::new();
    for job in ask.jobs.iter().filter(|job| job.state == JobState::Waiting) {
        let there = |place: &String| machines_of(place).all(|name| machines.now.contains_key(name));
        if !job.places.iter().any(there) {
            let names: Vec<&str> = machines.now.keys().map(String::as_str).collect();
            let wanted = job.places.join("、");
            let why = match names.is_empty() {
                true => format!("没有测试机 {wanted}：一台都没有登记"),
                false => format!("没有测试机 {wanted}：有 {}", names.join("、")),
            };
            found.refused.push((job.id.clone(), why));
        } else if !ask.not_now.contains(&job.id) {
            waiting.push(job);
        }
    }
    let turn = next(&waiting, &machines.now, &machines.own);
    found.why.extend(turn.why);
    for given in turn.given {
        let (id, place) = (&given.id, &given.place);
        let Some(job) = waiting.iter().find(|job| job.id == *id) else {
            continue;
        };
        let riders = waiting.iter().copied();
        let riders: Vec<&Job> = riders
            .filter(|job| given.riders.contains(&job.id))
            .collect();
        // Its folder is there before its lease: so a lease nobody knows of can be told to be ours.
        let scene = Scene::of(&ask.nmk, id);
        let made = crate::task::spawn_blocking(move || scene.make()).await;
        let made = made.map_err(|error| error.to_string());
        let taken = match made.and_then(|made| made.map_err(|error| error.to_string())) {
            Ok(()) => machines.take(job, &riders, &given.claims, place).await,
            Err(error) => Err(error),
        };
        match taken {
            Ok(()) => found.given.push(given),
            Err(why) => {
                // Also what a target that failed late took after all.
                let holder = format!("{}{id}", machines.own);
                for name in machines_of(place) {
                    let _ = machines.leases.release(name, &holder).await;
                }
                for id in [id].into_iter().chain(&given.riders) {
                    found.why.insert(id.clone(), why.clone());
                }
            }
        }
    }
}

/// Give back what jobs that are no longer in the queue still hold, and delete their folders; whether
/// none is left. Example: t12 was withdrawn while a look took lab1 for it -> lab1 is back, queue/t12
/// gone.
async fn clear_left(ask: &Ask, machines: &mut Machines) -> bool {
    let nmk = ask.nmk.clone();
    let all = crate::task::spawn_blocking(move || Scene::all(&nmk)).await;
    let Ok(Ok(all)) = all else {
        return false;
    };
    let mut clean = true;
    for id in all {
        if ask.jobs.iter().any(|job| job.id == id) {
            continue;
        }
        if machines.give_back(&id).await.is_err() {
            clean = false;
            continue;
        }
        let scene = Scene::of(&ask.nmk, &id);
        let gone = crate::task::spawn_blocking(move || scene.remove()).await;
        clean &= matches!(gone, Ok(Ok(())));
    }
    clean
}
