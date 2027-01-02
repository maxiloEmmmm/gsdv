//! How jobs come into the queue and who is answered: a K once its job is on disk and the machines were
//! looked at, a run of a change's tests ([`crate::nmk_verify::run`]) while its job goes on and when it
//! is over.
use super::*;
use crate::nmk_verify::RunAt;
use crate::workspace::nmk::cmd::{Later, Out, refuse};
use tokio::sync::mpsc::UnboundedSender;

/// The longest a K waits for its answer while the machines cannot be looked at.
const REPLY: Duration = Duration::from_secs(10);

/// Who waits for a word on a job.
#[derive(Default)]
pub(super) struct Hands {
    /// K's whose command is not answered yet.
    replies: Vec<HandedIn>,
    /// Runs of a change's tests that follow their job.
    waiters: Vec<Waiter>,
    /// Gate jobs that ended while nobody followed them (gsdv was restarted and their run has not asked
    /// again yet), with what came of them.
    answers: Vec<(Job, Result<Report, String>)>,
}

/// An open reply to a K, e.g. to k13 about t12.
struct HandedIn {
    /// The job.
    job: String,
    /// Where the reply goes.
    later: Later,
    /// The revision of the ledger that has the job.
    rev: u64,
    /// Since when.
    since: Instant,
    /// The same tests of older code, which leave the queue with the answer if they still wait, e.g. ["t9"].
    instead: Vec<String>,
}

/// A run of a change's tests that waits for its job.
struct Waiter {
    /// The job, e.g. "t14".
    job: String,
    /// Where it hears of it.
    tell: UnboundedSender<GateSaid>,
    /// What it heard last.
    said: RunAt,
}

/// A run of a change's tests needs a machine.
pub struct GateAsk {
    /// What it hands in; its ID and time are given here.
    pub job: Job,
    /// Where it hears of it; closed without [`GateSaid::Done`]: nobody wants that run any more.
    pub tell: UnboundedSender<GateSaid>,
}

/// What such a run hears.
pub enum GateSaid {
    /// What its job is at.
    At(RunAt),
    /// It is over.
    Done(Done),
}

/// What came of a job of a change's tests.
pub struct Done {
    /// Where it ran, e.g. Some("lab1"); None: it got no machine.
    pub place: Option<String>,
    /// The directory of the logs.
    pub out: PathBuf,
    /// What came of it or why it never ran.
    pub report: Result<Report, String>,
}

impl Done {
    /// Of `job`, which ended with `report`.
    fn new(job: &Job, report: Result<Report, String>) -> Self {
        let out = job.tests().map(|tests| tests.out.clone());
        Self {
            place: job.place().map(str::to_owned),
            out: out.unwrap_or_default(),
            report,
        }
    }
}

impl Hands {
    /// Whether nobody waits.
    pub(super) fn is_empty(&self) -> bool {
        self.replies.is_empty() && self.waiters.is_empty()
    }

    /// Whether the reply about job `id` is still open.
    pub(super) fn awaits(&self, id: &str) -> bool {
        self.replies.iter().any(|reply| reply.job == id)
    }
}

/// Whether two jobs are the same tests of the same code for the same run of a change.
fn same(a: &Job, b: &Job) -> bool {
    let (Some(one), Some(other)) = (a.tests(), b.tests()) else {
        return false;
    };
    (&a.change, &a.machines, &a.k) == (&b.change, &b.machines, &b.k)
        && (&one.gate, &one.tree, &one.tests) == (&other.gate, &other.tree, &other.tests)
}

impl WorkspaceRuntime {
    /// Put `job` at the end of the queue, and the reply to its K for later, with the jobs it is instead of; the same tests of the same
    /// code are handed in once. Example: t12 is the same -> no new one, t12 is what it hears of.
    pub(in crate::workspace::nmk) fn nmk_queue_hand_in(
        &mut self,
        index: usize,
        job: Job,
        reply: Option<(Later, Vec<String>)>,
    ) -> Result<String, (Option<Later>, String)> {
        let (later, instead) = reply.unzip();
        let ledger = match self.nmk_ledger(index) {
            Ok(ledger) => ledger,
            Err(error) => return Err((later, error)),
        };
        let known = |one: &&Job| {
            let over = matches!(one.state, JobState::Returning { again: false, .. });
            one.stop != Some(Stop::Withdrawn) && !over && !one.over && same(one, &job)
        };
        let id = match ledger.queue.iter().find(known) {
            Some(known) => known.id.clone(),
            None => {
                let mut job = job;
                job.at = crate::file_sink::now_ms();
                let id = match self.nmk_queue_edit(index) {
                    Ok(ledger) => ledger.hand_in(job),
                    Err(error) => return Err((later, error)),
                };
                self.nmk_queue_logs(index, &id);
                let job = self.nmk_ledger(index).ok().and_then(|one| one.job(&id));
                if let Some(job) = job.cloned() {
                    let tests = job.tests().map(|tests| (&tests.tests, &tests.tree));
                    self.nmk_queue_note(
                        index,
                        &job,
                        "queued",
                        json!({"machines": job.conditions(), "tests": tests}),
                    );
                }
                id
            }
        };
        if let Some(later) = later {
            let queue = self.nmk_queue(index);
            let rev = queue.rev;
            queue.hand.replies.push(HandedIn {
                job: id.clone(),
                later,
                rev,
                since: Instant::now(),
                instead: instead.unwrap_or_default(),
            });
        }
        Ok(id)
    }

    /// Say where the logs of a K's job go, which its ID is part of.
    /// Each later run has its own place: what came of a job that shared an earlier one stays there.
    /// Example: t12 of tree 4be1… -> <nmk dir>/evidence/ran/4be1…/t12, its run 2 -> …/t12-2.
    pub(super) fn nmk_queue_logs(&mut self, index: usize, id: &str) {
        let path = self.slots[index].data.path.clone();
        let Ok(ledger) = self.nmk_queue_edit(index) else {
            return;
        };
        if let Some(Job {
            work: Work::Tests(tests),
            run,
            ..
        }) = ledger.job_mut(id)
            && tests.gate.is_none()
            && let name = match run {
                0 | 1 => id.to_owned(),
                _ => format!("{id}-{run}"),
            }
            && let Some(out) = crate::nmk_verify::ran::place_of(&path, &tests.tree, &name)
        {
            tests.out = out;
        }
    }

    /// Answer who waits: K's whose job is on disk and was looked at, and the runs of changes' tests
    /// whose job is at something else now.
    pub(super) fn nmk_queue_answer(&mut self, index: usize) {
        let replies = std::mem::take(&mut self.nmk_queue(index).hand.replies);
        for reply in replies {
            let job = self
                .nmk_ledger(index)
                .ok()
                .and_then(|one| one.job(&reply.job))
                .cloned();
            let saved = self.slots[index].data.nmk_ledger.has_saved(reply.rev);
            let held_up = self
                .nmk_ledger(index)
                .is_ok_and(|ledger| ledger.queue_stopped || ledger.environment_pause.is_some());
            let queue = self.nmk_queue(index);
            let known = job.as_ref().is_none_or(|job| {
                job.state != JobState::Waiting || queue.why.contains_key(&job.id)
            });
            let ready = saved && (known || held_up || reply.since.elapsed() >= REPLY);
            if !ready {
                queue.hand.replies.push(reply);
                continue;
            }
            let mut out = match &job {
                Some(job) => self.nmk_queue_words(index, job),
                None => Out {
                    text: format!("{} 已经结束，看 `inbox`。", reply.job),
                    json: json!({"job": reply.job, "state": "over"}),
                },
            };
            let ledger = self.nmk_ledger(index).ok();
            let old = reply.instead.iter().filter(|id| {
                let job = ledger.and_then(|one| one.job(id));
                job.is_some_and(|job| job.state == JobState::Waiting)
            });
            let old: Vec<String> = old.cloned().collect();
            if !old.is_empty() {
                let ids = old.join("、");
                out.text.push_str(&format!(
                    "\n{ids} 是旧代码的同样测试，还没轮到，不排了（要它也跑：交的时候加 `--with-old`）。"
                ));
            }
            for id in &old {
                self.nmk_queue_withdraw(index, id);
            }
            self.nmk_finish(reply.later, Ok(out));
        }
        let waiters = std::mem::take(&mut self.nmk_queue(index).hand.waiters);
        for mut waiter in waiters {
            let job = self
                .nmk_ledger(index)
                .ok()
                .and_then(|one| one.job(&waiter.job))
                .cloned();
            let Some(job) = job.filter(|_| !waiter.tell.is_closed()) else {
                continue;
            };
            let (text, waiting) = self.nmk_queue_at(index, &job);
            let at = RunAt { text, waiting };
            if at != waiter.said {
                waiter.said = at.clone();
                let _ = waiter.tell.send(GateSaid::At(at));
            }
            self.nmk_queue(index).hand.waiters.push(waiter);
        }
    }

    /// What a K hears of the job it handed in. Example: lab1 free -> "t12 已经在 lab1 上跑了 …"; taken ->
    /// "t12 排上了：等 lab1：ws/m1/k4 占着 …".
    fn nmk_queue_words(&self, index: usize, job: &Job) -> Out {
        let (mut at, _) = self.nmk_queue_at(index, job);
        let id = &job.id;
        // It waits for itself: what it took with the lease commands only it gives back.
        let own = self.nmk_queue_own(index, job);
        if own.is_some_and(|own| at.contains(&format!("{own} 占着"))) {
            at.push_str("（这是你自己占的：现在就 release，不然轮不到你）");
        }
        let waits = || match self.nmk_queue_building(index, id) {
            Some(at) => format!("收下了：{at}，编好就去排机器"),
            None => format!("排上了：{at}"),
        };
        let text = match (&job.work, &job.state) {
            (Work::Borrow(_), JobState::Held { .. }) => self.nmk_queue_lent_words(index, job),
            (Work::Borrow(_), _) => format!(
                "{id} {}。轮到时 [测试机] 来信，时间从那时算。不要等、不要反复看：没有别的可做就结束本轮。",
                waits()
            ),
            (Work::Tests(tests), state) => {
                let now = match state {
                    JobState::Waiting => waits(),
                    _ => format!("已经有机器了：{at}"),
                };
                let commit = tests.commit.get(..7).unwrap_or(&tests.commit);
                format!(
                    "{id} {now}。跑的是提交 {commit}，你可以继续改代码。跑完 [测试结束] 来信，写明每个测试的结果。不要等、不要反复看：没有别的可做就结束本轮。"
                )
            }
        };
        Out {
            text,
            json: json!({"job": id, "state": job.state, "at": at}),
        }
    }

    /// The name K of `job` holds machines under when it takes them itself, e.g. "ws/m1/k13".
    fn nmk_queue_own(&self, index: usize, job: &Job) -> Option<String> {
        let m = &self.nmk_ledger(index).ok()?.changes.get(&job.change)?.m;
        let workspace = self.slots[index].data.path.file_name()?.to_string_lossy();
        Some(format!("{workspace}/{m}/{}", job.k.as_ref()?))
    }

    /// What a K is told of the machine it has now. Example: "lab1 借给你了（t13），到 10:45：…".
    pub(in crate::workspace::nmk) fn nmk_queue_lent_words(
        &self,
        index: usize,
        job: &Job,
    ) -> String {
        let (JobState::Held { place, until, .. }, Some(k)) = (&job.state, &job.k) else {
            return String::new();
        };
        let run = match job.code() {
            Some(tests) => format!("{} 编好了，在上面跑", tests.tests.join("、")),
            None => "在上面跑测试".to_owned(),
        };
        let place = shown(place);
        format!(
            "{place} 借给你了（{}），到 {}，租约持有人是 {}。{run}：`gsdv verify --as {k} run 测试 --on {}`。用完马上 `gsdv verify --as {k} return {}`。",
            job.id,
            clock(until.unwrap_or_default()),
            self.nmk_queue_holder(index, &job.id),
            job.id,
            job.id
        )
    }

    /// Refuse the command that handed in job `id`, if it is still open. Example: no lab9 -> Err to k13,
    /// true; answered long ago -> false.
    pub(super) fn nmk_queue_refuse_reply(&mut self, index: usize, id: &str, why: &str) -> bool {
        let replies = &mut self.nmk_queue(index).hand.replies;
        let (open, rest): (Vec<_>, Vec<_>) = std::mem::take(replies)
            .into_iter()
            .partition(|one| one.job == id);
        *replies = rest;
        let any = !open.is_empty();
        for reply in open {
            self.nmk_finish(reply.later, Err(refuse(why)));
        }
        any
    }

    /// A run of a change's tests asks for a machine: it follows the job it handed in before gsdv was
    /// restarted, hears at once what came of that, or hands in a new one. An older job of its change
    /// for the same place goes. Example: c34's gate asks again after a restart, t14 still runs -> it
    /// follows t14.
    pub(super) fn nmk_queue_gate(&mut self, index: usize, ask: GateAsk) {
        let GateAsk { job, tell } = ask;
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let asked = ledger
            .changes
            .get(&job.change)
            .and_then(|one| one.verify.as_ref());
        let wanted = asked
            .zip(job.gate())
            .is_some_and(|(run, gate)| run.purpose == gate.purpose && run.head == gate.head);
        if !wanted {
            return;
        }
        let answers = &mut self.nmk_queue(index).hand.answers;
        if let Some(at) = answers.iter().position(|(one, _)| same(one, &job)) {
            let (one, report) = answers.remove(at);
            let _ = tell.send(GateSaid::Done(Done::new(&one, report)));
            return;
        }
        let older = |one: &&Job| {
            one.gate().is_some()
                && one.change == job.change
                // (Those of one delivery that need other machines are jobs of their own.)
                && one.conditions() == job.conditions()
                && !same(one, &job)
        };
        let older = self.nmk_ledger(index).map(|ledger| {
            let jobs = ledger.queue.iter().filter(older);
            jobs.map(|one| one.id.clone()).collect::<Vec<_>>()
        });
        for id in older.unwrap_or_default() {
            self.nmk_queue_withdraw(index, &id);
        }
        if let Ok(job) = self.nmk_queue_hand_in(index, job, None) {
            let said = RunAt::default();
            let hand = &mut self.nmk_queue(index).hand;
            hand.waiters.push(Waiter { job, tell, said });
        }
    }

    /// Tell the run of a change's tests what came of its job, or keep it until it asks.
    pub(super) fn nmk_queue_answer_gate(
        &mut self,
        index: usize,
        job: &Job,
        report: Result<Report, String>,
    ) {
        let hand = &mut self.nmk_queue(index).hand;
        let at = hand
            .waiters
            .iter()
            .position(|one| one.job == job.id && !one.tell.is_closed());
        match at {
            Some(at) => {
                let waiter = hand.waiters.remove(at);
                let _ = waiter.tell.send(GateSaid::Done(Done::new(job, report)));
            }
            None => {
                hand.answers
                    .retain(|(one, _)| one.change != job.change || same(one, job));
                hand.answers.push((job.clone(), report));
            }
        }
    }
}
