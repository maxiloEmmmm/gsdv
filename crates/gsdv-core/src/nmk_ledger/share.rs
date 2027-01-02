//! Whose turn it is for a test machine: the M's take turns, so that one that hands in many tests does
//! not keep the others waiting until all of them ran. [`super::next`] then goes through the jobs in the
//! order made here ([`Shares::order`]).
use super::{Job, JobState, Ledger, machines_of};
use std::collections::BTreeMap;

/// What the M's have and had of the machines, e.g. m1 has two, m2 none since 10:45.
#[derive(Debug, Clone, Default)]
pub struct Shares {
    /// The M of each change, e.g. {"c34": "m1"}.
    ms: BTreeMap<String, String>,
    /// How many machines each M has now, e.g. {"m1": 2}.
    has: BTreeMap<String, usize>,
    /// When each M got a machine last, Unix ms; none yet: 0.
    last: BTreeMap<String, u64>,
}

impl Ledger {
    /// What the M's have and had of the machines now. Example: t12 of c34 of m1 on lab1+lab2 -> m1 has 2.
    pub fn shares(&self) -> Shares {
        let m = |job: &Job| self.changes.get(&job.change).map(|one| one.m.clone());
        let mut shares = Shares {
            last: self.served.clone(),
            ..Shares::default()
        };
        for job in &self.queue {
            let Some(m) = m(job) else {
                continue;
            };
            shares.ms.insert(job.change.clone(), m.clone());
            let held = matches!(job.state, JobState::Held { .. }) && job.rides.is_none();
            if let Some(place) = job.place().filter(|_| held) {
                *shares.has.entry(m).or_default() += machines_of(place).count();
            }
        }
        shares
    }

    /// The waiting jobs in the order they get a machine ([`Shares::order`]).
    pub fn waiting(&self) -> Vec<&Job> {
        let waiting = self.queue.iter();
        let waiting: Vec<&Job> = waiting
            .filter(|job| job.state == JobState::Waiting)
            .collect();
        self.shares().order(&waiting)
    }

    /// A job of `change` got a machine at `at`: its M comes after those that did not since.
    pub fn machine_given(&mut self, change: &str, at: u64) {
        if let Some(change) = self.changes.get(change) {
            self.served.insert(change.m.clone(), at);
        }
    }
}

impl Shares {
    /// The waiting jobs in the order they get a machine: first those the main dialogue put first, then
    /// always one of the M that has the fewest machines, of those with as many the one that got its last
    /// one the longest ago. Of one M in the order they were handed in; what may run together with the one before
    /// ([`Job::goes_with`]) comes with it.
    /// Example: m1 has lab1 and waits with t12, t13, m2 with t14, t15 -> [t14, t12, t15, t13].
    pub fn order<'a>(mut self, waiting: &[&'a Job]) -> Vec<&'a Job> {
        let (mut order, mut left): (Vec<&Job>, Vec<&Job>) =
            waiting.iter().copied().partition(|job| job.first);
        for job in &order {
            self.take(job);
        }
        while let Some(at) = (0..left.len()).min_by_key(|at| self.rank(left[*at])) {
            let job = left.remove(at);
            self.take(job);
            order.push(job);
            // (Nothing handed in before by the same M is overtaken by this.)
            let next = |left: &Vec<&Job>| left.iter().position(|one| self.m(one) == self.m(job));
            while let Some(at) = next(&left).filter(|at| left[*at].goes_with(job)) {
                order.push(left.remove(at));
            }
        }
        order
    }

    /// The M of `job`; "" of a change that is gone.
    fn m(&self, job: &Job) -> &str {
        self.ms.get(&job.change).map_or("", String::as_str)
    }

    /// The smaller, the sooner it is the turn of the job's M: (machines it has, when it got the last).
    fn rank(&self, job: &Job) -> (usize, u64) {
        let m = self.m(job);
        let of = |all: &BTreeMap<String, u64>| all.get(m).copied().unwrap_or_default();
        (self.has.get(m).copied().unwrap_or_default(), of(&self.last))
    }

    /// Count a machine for the M of `job`, as the last one given.
    fn take(&mut self, job: &Job) {
        let m = self.m(job).to_owned();
        let last = self.last.values().max().copied().unwrap_or_default();
        *self.has.entry(m.clone()).or_default() += 1;
        self.last.insert(m, last + 1);
    }
}
