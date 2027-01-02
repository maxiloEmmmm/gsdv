//! The queue for the test machines at work: the one place that takes a machine for tests of the
//! workspace, runs them there, gives it back, and says what came of them. What waits, runs or still has
//! to be given back is in the ledger ([`crate::nmk_ledger::Job`]); this module brings the world in line
//! with it after every event ([`WorkspaceRuntime::nmk_queue_follow`]):
//!
//! - a look at the machines ([`look`]) gives back and takes, one at a time, when something changed and
//!   every few seconds while a job waits;
//! - a job that has its machine is written down first, then its tests start in a process of their own
//!   ([`crate::verify::scene`]), which goes on when gsdv ends; [`watch`] follows it;
//! - its end is one step in the ledger: the result goes out and the machine is owed back. It stays owed
//!   until it is back.
//!
//! So a gsdv that ends at any moment finds at its next start, in the ledger, in the jobs' folders and in
//! the leases, what is left to do. [`hand`] is how jobs come in and what is answered.
mod hand;
mod look;
mod watch;

use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{Borrow, Job, JobState, Ledger, MailKind, Stop, Told, Work};
use crate::nmk_machines::{Machines, Wait};
use crate::nmk_verify::{CaseResult, Keep};
use crate::verify::scene::{Ended, RunnerJob, Scene};
use crate::verify::{Report, TestReport, Verdict};
pub(crate) use hand::{GateAsk, GateSaid};
use serde_json::json;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// Between two looks while a job waits for a machine somebody else has, or one could not be given back.
const RETRY_SECS: u64 = 15;
/// How long before the end of its time a K hears that the machine it borrowed goes back.
const SOON_MS: u64 = 5 * 60_000;
/// Runs of one job that may die without a word before it counts as not tested.
const DEATHS: u32 = 2;

/// What goes on here for the queue of one workspace (never saved).
#[derive(Default)]
pub struct QueueState {
    /// The look that goes on; what any other one found is ignored.
    looking: Option<u64>,
    /// Something changed since the last look began: look again.
    changed: bool,
    /// The next look, when there is still something to do.
    due: Option<Instant>,
    /// The first look saw to what jobs that are gone left behind, and nothing is left.
    clean: bool,
    /// The revision of the ledger that has the last change of the queue.
    rev: u64,
    /// The runs followed here, by job.
    runs: BTreeMap<String, Running>,
    /// Why a job waits or its machine is not back yet, by job, e.g. {"t13": "lab1：ws/m1/k4 占着"}.
    why: BTreeMap<String, String>,
    /// Why the machines could not be looked at, e.g. "make lease-list: no answer in 60 s".
    problem: Option<String>,
    /// Who waits for a word on a job. Written only by `hand.rs`.
    hand: hand::Hands,
}

/// A run followed here, e.g. run 1 of t12.
struct Running {
    /// Which run of the job.
    run: u32,
    /// What it is at, e.g. "lab1 · 1/3 · 重启后还在：重启".
    at: String,
    /// It was asked to end.
    asked: bool,
    /// Dropped with this entry, which ends the following, not the run.
    _keep: Keep,
}

/// What the background says of the queue.
pub enum QueueEvent {
    /// The look with this number ended.
    Found(u64, Box<FoundBox>),
    /// (job, run, what it is at).
    At(String, u32, String),
    /// (job, run, what came of it).
    Ended(String, u32, Box<Ended>),
    /// (job, run, the last it said): it is gone without a result.
    Died(String, u32, String),
    /// A run of a change's tests needs a machine.
    Gate(Box<GateAsk>),
}

/// What a look found, opaque outside this module.
pub struct FoundBox(look::Found);

/// Sends [`QueueEvent`]s of one workspace to the event queue.
#[derive(Clone)]
struct QueueTell {
    /// The workspace, e.g. /w.
    path: PathBuf,
    /// The application's event queue.
    sink: EventSink,
}

impl QueueTell {
    /// Send one.
    fn send(&self, event: QueueEvent) {
        let done = line::LineDone::Queue(self.path.clone(), Box::new(event));
        (self.sink)(RuntimeEvent::Line(Box::new(done)));
    }
}

/// A run of a change's tests asks for a machine of the workspace at `path`; it hears over `ask.tell`.
pub(crate) fn queue_gate(sink: &EventSink, path: &Path, ask: GateAsk) {
    let tell = QueueTell {
        path: path.to_owned(),
        sink: sink.clone(),
    };
    tell.send(QueueEvent::Gate(Box::new(ask)));
}

/// A time of day for a K, e.g. 1798732800000 -> "10:45".
fn clock(at: u64) -> String {
    use chrono::TimeZone;
    let at = chrono::Local.timestamp_millis_opt(at as i64).single();
    at.map(|at| at.format("%H:%M").to_string())
        .unwrap_or_default()
}

/// What came of a job's tests, for the mail on its change. Example: "t12 在 lab1 上跑完了（3f2a9c1）：\n
/// 通过 …\n细节 `gsdv verify show …`".
fn told(
    job: &Job,
    tests: &crate::nmk_ledger::JobTests,
    place: &str,
    results: &[(String, CaseResult)],
) -> String {
    let commit = tests.commit.get(..7).unwrap_or(&tests.commit);
    let mut text = format!("{} 在 {place} 上跑完了（提交 {commit}）：", job.id);
    for (test, result) in results {
        text.push_str(&format!("\n  {test}：{}", result.words()));
    }
    text.push_str(&format!(
        "\n步骤、日志：`gsdv verify show {} '测试'`",
        tests.out.display()
    ));
    if results.iter().all(|(_, result)| result.delivers()) {
        text.push_str(&format!(
            "\n交付的就是这份代码时直接用这次的结果：result 里写 `--run 测试 --machine {place}`，gsdv 不再跑。"
        ));
    }
    text
}

impl WorkspaceRuntime {
    /// What goes on for the queue of the workspace at `index`.
    fn nmk_queue(&mut self, index: usize) -> &mut QueueState {
        &mut self.nmk_line(index).queue
    }

    /// The ledger to change the queue in; nothing that follows from the change begins before it is
    /// saved.
    pub(super) fn nmk_queue_edit(&mut self, index: usize) -> Result<&mut Ledger, String> {
        self.nmk_ledger_mut(index)?;
        let rev = self.slots[index].data.nmk_ledger.rev();
        let queue = self.nmk_queue(index);
        queue.changed = true;
        // (Each borrow counts as one more change.)
        queue.rev = rev + 1;
        self.nmk_ledger_mut(index)
    }

    /// Note in the journal that a job went on. Example: (t12, "held", {"place": "lab1"}).
    fn nmk_queue_note(&self, index: usize, job: &Job, state: &str, more: serde_json::Value) {
        let mut row = json!({"job": job.id, "change": job.change, "k": job.k, "state": state});
        if let (Some(row), serde_json::Value::Object(more)) = (row.as_object_mut(), more) {
            row.extend(more);
        }
        nmk_journal::record(&self.slots[index].data.path, NmkEvent::Queue, row);
    }

    /// Bring every workspace's machines in line with its queue, e.g. after the ledgers were saved.
    pub(crate) fn nmk_queues_follow(&mut self) {
        for index in 0..self.slots.len() {
            self.nmk_queue_follow(index);
        }
    }

    /// Bring the machines of a workspace in line with its queue; cheap when there is nothing to do, as
    /// it follows every event. Example: c34 was cancelled -> its waiting job is gone, its running one
    /// is asked to end.
    pub(super) fn nmk_queue_follow(&mut self, index: usize) {
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return;
        };
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let queue = &view.line.queue;
        if ledger.queue.is_empty() && queue.clean && !queue.changed && queue.hand.is_empty()
            || !view.line.resumed
            || !self.nmk_line_ready(index)
        {
            return;
        }
        self.nmk_queue_unwanted(index);
        self.nmk_queue_runs(index);
        self.nmk_queue_lent(index);
        self.nmk_queue_look(index);
        self.nmk_queue_answer(index);
    }

    /// Take the jobs nobody wants any more out: of a closed change, and of a run of a change's tests
    /// that is no longer the one its change asks for.
    fn nmk_queue_unwanted(&mut self, index: usize) {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let wanted = |job: &Job| {
            let change = ledger.changes.get(&job.change).filter(|one| one.is_open());
            change.is_some_and(|change| {
                let run = change.verify.as_ref();
                job.gate().is_none_or(|gate| {
                    run.is_some_and(|run| run.purpose == gate.purpose && run.head == gate.head)
                })
            })
        };
        let ended = |job: &Job| {
            job.stop == Some(Stop::Withdrawn)
                || matches!(job.state, JobState::Returning { again: false, .. })
        };
        let jobs = ledger.queue.iter();
        let gone: Vec<String> = jobs
            .filter(|job| !ended(job) && !wanted(job))
            .map(|job| job.id.clone())
            .collect();
        for id in gone {
            self.nmk_queue_withdraw(index, &id);
        }
    }

    /// Nobody wants job `id` any more: it leaves the queue, or ends and gives its machine back.
    pub(super) fn nmk_queue_withdraw(&mut self, index: usize, id: &str) {
        let Some(job) = self
            .nmk_ledger(index)
            .ok()
            .and_then(|one| one.job(id))
            .cloned()
        else {
            return;
        };
        if let Ok(ledger) = self.nmk_queue_edit(index) {
            ledger.withdraw_job(id);
        }
        self.nmk_queue_note(index, &job, "withdrawn", json!({}));
    }

    /// Follow the run of every job that has its machine, once that is on disk; a job that is to end is
    /// told so. Example: t12 was given lab1 and saved -> its tests start.
    fn nmk_queue_runs(&mut self, index: usize) {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let held: Vec<Job> = ledger
            .queue
            .iter()
            .filter(|job| matches!(job.state, JobState::Held { .. }) && job.tests().is_some())
            .cloned()
            .collect();
        let rev = self.nmk_queue(index).rev;
        let saved = self.slots[index].data.nmk_ledger.has_saved(rev);
        let runs = &mut self.nmk_queue(index).runs;
        runs.retain(|id, run| held.iter().any(|job| job.id == *id && job.run == run.run));
        for job in held {
            match self.nmk_queue(index).runs.get_mut(&job.id) {
                Some(run) if job.stop.is_some() && !run.asked => {
                    run.asked = true;
                    self.nmk_queue_ask_stop(index, &job.id);
                }
                None if saved => self.nmk_queue_run(index, &job),
                _ => {}
            }
        }
    }

    /// Ask the run of job `id` to end, in the background.
    fn nmk_queue_ask_stop(&self, index: usize, id: &str) {
        let Some(nmk) = crate::nmk_worktree::workspace_dir(&self.slots[index].data.path) else {
            return;
        };
        let scene = Scene::of(&nmk, id);
        crate::task::spawn_blocking_on(&self.background_runtime, move || {
            if let Err(error) = scene.ask_stop() {
                log::warn!("queue: {error}");
            }
        });
    }

    /// Start or find again the run of `job` and follow it.
    fn nmk_queue_run(&mut self, index: usize, job: &Job) {
        let path = self.slots[index].data.path.clone();
        let (Some(tests), Some(place)) = (job.tests(), job.place()) else {
            return;
        };
        let Some(nmk) = crate::nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let runner = RunnerJob {
            run: job.run,
            repo: self.nmk_repo_path(index, &tests.repo),
            repo_key: self.nmk_repo_key(index, &tests.repo),
            commit: tests.commit.clone(),
            tree: tests.tree.clone(),
            tests: tests.tests.clone(),
            command: tests.command,
            machine: place.to_owned(),
            holder: self.nmk_queue_holder(index, &job.id),
            out: tests.out.clone(),
            workspace: path,
        };
        let (keep, kept) = tokio::sync::watch::channel(());
        let running = Running {
            run: job.run,
            at: place.to_owned(),
            asked: false,
            _keep: keep,
        };
        self.nmk_queue(index).runs.insert(job.id.clone(), running);
        let follow = watch::follow(
            job.id.clone(),
            Scene::of(&nmk, &job.id),
            runner,
            self.nmk_queue_tell(index),
            kept,
        );
        crate::task::spawn_on(&self.background_runtime, follow);
    }

    /// Who holds the machine of job `id`, e.g. "t12" -> "ws/gsdv/t12".
    pub(super) fn nmk_queue_holder(&self, index: usize, id: &str) -> String {
        let name = self.slots[index].data.path.file_name().unwrap_or_default();
        format!("{}/gsdv/{id}", name.to_string_lossy())
    }

    /// Where the background of a workspace's queue sends its events.
    fn nmk_queue_tell(&self, index: usize) -> QueueTell {
        QueueTell {
            path: self.slots[index].data.path.clone(),
            sink: self.app_event_tx.clone(),
        }
    }

    /// Tell a K that its time with a borrowed machine is nearly over.
    /// Example: t13 until 10:45, it is 10:40 -> mail on its change.
    fn nmk_queue_lent(&mut self, index: usize) {
        let now = crate::file_sink::now_ms();
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let soon = |job: &&Job| match (&job.state, &job.work) {
            (
                JobState::Held {
                    until: Some(until), ..
                },
                Work::Borrow(borrow),
            ) => {
                // (Half of a time shorter than that is not "soon".)
                let before = SOON_MS.min(borrow.minutes * 60_000 / 2);
                borrow.told == Told::Nothing && now + before >= *until
            }
            _ => false,
        };
        let soon: Vec<Job> = ledger.queue.iter().filter(soon).cloned().collect();
        for mut job in soon {
            let (JobState::Held { place, until, .. }, Work::Borrow(borrow)) =
                (&job.state, &mut job.work)
            else {
                continue;
            };
            borrow.told = Told::Soon;
            let (id, k) = (&job.id, job.k.as_deref().unwrap_or_default());
            let more = match borrow.extended {
                true => String::new(),
                false => {
                    format!("；还要用就 `gsdv verify --as {k} extend {id} --minutes N`，只能延一次")
                }
            };
            let text = format!(
                "你借的 {place}（{id}）到 {} 为止。用完就 `gsdv verify --as {k} return {id}`{more}。到点没有测试在上面跑，gsdv 就收回。",
                clock(until.unwrap_or_default())
            );
            if let Ok(ledger) = self.nmk_queue_edit(index) {
                if let Some(now) = ledger.job_mut(&job.id) {
                    now.work = job.work.clone();
                }
                ledger.mail_job(&job.change, MailKind::Machine, &text, now);
            }
        }
    }

    /// Look at the machines when something changed or the next look is due, one look at a time. Not
    /// before the queue is on disk: a machine is only ever taken for a job that a gsdv started after
    /// this one finds.
    /// Example: t12 handed in -> at once; lab1 held by another -> again in 15 s.
    fn nmk_queue_look(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        let now = crate::file_sink::now_ms();
        let open = self.workspace_store_paused.borrow().is_none();
        let Some(nmk) = crate::nmk_worktree::workspace_dir(&path) else {
            return;
        };
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let over = |job: &&Job| matches!(job.state, JobState::Held { until: Some(until), .. } if until <= now);
        let over: Vec<String> = ledger
            .queue
            .iter()
            .filter(over)
            .map(|job| job.id.clone())
            .collect();
        let stopped = !open || ledger.queue_stopped || ledger.environment_pause.is_some();
        let paused = |job: &Job| {
            let change = ledger.changes.get(&job.change);
            stopped || change.is_some_and(|change| change.paused_at.is_some())
        };
        let not_now = ledger.queue.iter().filter(|job| paused(job));
        let not_now: BTreeSet<String> = not_now.map(|job| job.id.clone()).collect();
        let waits = ledger.queue.iter().any(|job| match job.state {
            JobState::Waiting => true,
            JobState::Returning { .. } => true,
            JobState::Held { .. } => false,
        });
        let jobs = ledger.queue.clone();
        let rev = self.nmk_queue(index).rev;
        if !self.slots[index].data.nmk_ledger.has_saved(rev) {
            return;
        }
        let queue = self.nmk_queue(index);
        let wanted = waits || !over.is_empty() || !queue.clean;
        let due = queue.changed || queue.due.is_none_or(|due| due <= Instant::now());
        if queue.looking.is_some() || !wanted || !due {
            return;
        }
        let number = rand::random();
        queue.looking = Some(number);
        queue.changed = false;
        let ask = look::Ask {
            workspace: path,
            nmk,
            jobs,
            not_now,
            over,
        };
        let tell = self.nmk_queue_tell(index);
        crate::task::spawn_on(&self.background_runtime, async move {
            let found = look::look(ask, &tell.sink).await;
            tell.send(QueueEvent::Found(number, Box::new(FoundBox(found))));
        });
    }

    /// Something happened to the queue of the workspace at `path`.
    pub(super) fn nmk_queue_event(&mut self, path: &Path, event: QueueEvent) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        match event {
            QueueEvent::Found(number, found) => self.nmk_queue_found(index, number, found.0),
            QueueEvent::At(id, run, at) => {
                let running = self.nmk_queue(index).runs.get_mut(&id);
                if let Some(running) = running.filter(|running| running.run == run) {
                    running.at = at;
                }
            }
            QueueEvent::Ended(id, run, ended) => self.nmk_queue_ended(index, &id, run, *ended),
            QueueEvent::Died(id, run, why) => self.nmk_queue_died(index, &id, run, &why),
            QueueEvent::Gate(ask) => self.nmk_queue_gate(index, *ask),
        }
        self.mark_render_dirty();
    }

    /// A look ended: write down what it took and gave back.
    fn nmk_queue_found(&mut self, index: usize, number: u64, found: look::Found) {
        let queue = self.nmk_queue(index);
        if queue.looking != Some(number) {
            // Of a session of this workspace that was closed meanwhile: whatever it took is given back.
            queue.clean = false;
            queue.changed = true;
            return;
        }
        queue.looking = None;
        queue.due = Some(
            Instant::now() + crate::nmk_guard::seconds("GSDV_NMK_MACHINE_RETRY_SECS", RETRY_SECS),
        );
        let failed = found.problem.is_some();
        queue.problem = found.problem;
        if !failed {
            queue.clean = found.clean;
            queue.why = found.why;
        }
        for (id, place) in found.given {
            self.nmk_queue_given(index, &id, place);
        }
        for id in found.returned {
            let job = self
                .nmk_ledger(index)
                .ok()
                .and_then(|one| one.job(&id))
                .cloned();
            if let (Some(job), Ok(ledger)) = (job, self.nmk_queue_edit(index)) {
                ledger.job_returned(&id);
                self.nmk_queue(index).clean = false;
                self.nmk_queue_note(index, &job, "returned", json!({"place": job.place()}));
            }
        }
        for (id, why) in found.refused {
            self.nmk_queue_refused(index, &id, &why);
        }
        for (id, in_use) in found.over {
            self.nmk_queue_over(index, &id, in_use);
        }
    }

    /// Job `id` has its machine now. Example: t12 -> Held on lab1, its first run to start; withdrawn
    /// meanwhile -> the next look gives the machine back.
    fn nmk_queue_given(&mut self, index: usize, id: &str, place: String) {
        let now = crate::file_sink::now_ms();
        let waits = |job: &&Job| job.state == JobState::Waiting;
        let job = self
            .nmk_ledger(index)
            .ok()
            .and_then(|one| one.job(id))
            .filter(waits);
        let Some(mut job) = job.cloned() else {
            let queue = self.nmk_queue(index);
            queue.clean = false;
            queue.changed = true;
            return;
        };
        let until = match &job.work {
            Work::Borrow(borrow) => Some(now + borrow.minutes * 60_000),
            Work::Tests(_) => None,
        };
        job.run += 1;
        job.state = JobState::Held {
            place: place.clone(),
            since: now,
            until,
        };
        self.nmk_queue_note(
            index,
            &job,
            "held",
            json!({"place": place, "waited_ms": now.saturating_sub(job.at)}),
        );
        // The reply of `borrow` says it when it is still open.
        let lent = until.is_some() && !self.nmk_queue(index).hand.awaits(id);
        let text = self.nmk_queue_lent_words(index, &job);
        if let Ok(ledger) = self.nmk_queue_edit(index) {
            if lent {
                ledger.mail_job(&job.change, MailKind::Machine, &text, now);
            }
            if let Some(slot) = ledger.job_mut(id) {
                *slot = job;
            }
        }
    }

    /// Job `id` can never have a machine, e.g. there is no lab9: who handed it in hears that.
    fn nmk_queue_refused(&mut self, index: usize, id: &str, why: &str) {
        let job = self
            .nmk_ledger(index)
            .ok()
            .and_then(|one| one.job(id))
            .cloned();
        let Some(job) = job.filter(|job| job.state == JobState::Waiting) else {
            return;
        };
        if let Ok(ledger) = self.nmk_queue_edit(index) {
            ledger.withdraw_job(id);
        }
        self.nmk_queue_note(index, &job, "refused", json!({"why": why}));
        if self.nmk_queue_refuse_reply(index, id, why) {
            return;
        }
        match job.tests() {
            Some(_) if job.gate().is_some() => {
                self.nmk_queue_answer_gate(index, &job, Err(why.to_owned()));
            }
            _ => {
                let text = format!("{}（{}）没有机器可用：{why}", job.id, job.purpose());
                if let Ok(ledger) = self.nmk_ledger_mut(index) {
                    let now = crate::file_sink::now_ms();
                    ledger.mail_job(&job.change, MailKind::Machine, &text, now);
                }
            }
        }
    }

    /// The time of borrowed machine `id` is over: it goes back unless something runs there, which its
    /// M hears once. Example: nothing runs on lab1 -> taken back, mail on c34.
    fn nmk_queue_over(&mut self, index: usize, id: &str, in_use: bool) {
        let now = crate::file_sink::now_ms();
        let job = self
            .nmk_ledger(index)
            .ok()
            .and_then(|one| one.job(id))
            .cloned();
        let Some(mut job) = job else {
            return;
        };
        let JobState::Held {
            place,
            until: Some(until),
            ..
        } = job.state.clone()
        else {
            return;
        };
        let Work::Borrow(borrow) = &mut job.work else {
            return;
        };
        // It was extended, or its M knows already.
        if until > now || in_use && borrow.told == Told::Over {
            return;
        }
        let k = job.k.clone().unwrap_or_default();
        let (why, change) = (borrow.why.clone(), job.change.clone());
        borrow.told = Told::Over;
        if !in_use {
            job.state = JobState::Returning {
                place: place.clone(),
                again: false,
            };
        }
        let Ok(ledger) = self.nmk_queue_edit(index) else {
            return;
        };
        if let Some(slot) = ledger.job_mut(id) {
            *slot = job;
        }
        if in_use {
            let m = ledger.changes.get(&change).map(|one| one.m.clone());
            let text = format!(
                "{k} 借的 {place}（{id}，{change}，{why}）到点了，上面还有测试在跑，gsdv 没有打断。不该这么久的话问 {k}，或让它 `gsdv verify --as {k} return {id}`。"
            );
            if let Some(m) = m {
                let _ = ledger.append_mail(&m, None, MailKind::Machine, &text, now);
            }
        } else {
            let text =
                format!("你借的 {place}（{id}）到点了，gsdv 已经收回。还要用就再 `borrow`。");
            ledger.mail_job(&change, MailKind::Machine, &text, now);
        }
    }

    /// The job whose run `run` goes on here. Example: ("t12", 1) after t12 began run 2 -> None.
    fn nmk_queue_running(&mut self, index: usize, id: &str, run: u32) -> Option<(Job, String)> {
        let runs = &mut self.nmk_queue(index).runs;
        runs.get(id).filter(|running| running.run == run)?;
        runs.remove(id);
        let job = self.nmk_ledger(index).ok()?.job(id)?.clone();
        match &job.state {
            JobState::Held { place, .. } if job.run == run => {
                let place = place.clone();
                Some((job, place))
            }
            _ => None,
        }
    }

    /// The run of a job is over: in one step of the ledger its result goes out and its machine is owed
    /// back, or stays with the K that asked for that. Example: t12 passed on lab1 -> [测试结束] on c34,
    /// lab1 goes back.
    fn nmk_queue_ended(&mut self, index: usize, id: &str, run: u32, ended: Ended) {
        let Some((mut job, place)) = self.nmk_queue_running(index, id, run) else {
            return;
        };
        let now = crate::file_sink::now_ms();
        // What was over before it could be stopped counts.
        let again = job.stop == Some(Stop::Again) && ended.stopped;
        let back = |again| JobState::Returning {
            place: place.clone(),
            again,
        };
        if again || job.stop == Some(Stop::Withdrawn) {
            job.state = back(again);
            job.stop = None;
            self.nmk_queue_put(index, job);
            return;
        }
        job.stop = None;
        let Work::Tests(tests) = &job.work else {
            return;
        };
        let tests = tests.clone();
        let results: Vec<(String, CaseResult)> = tests
            .tests
            .iter()
            .map(|test| {
                let result = crate::nmk_verify::case_result(&ended.report, test, &tests.out);
                let none = || CaseResult::broken("没有给出结果", &tests.out);
                (test.clone(), result.unwrap_or_else(none))
            })
            .collect();
        let verdicts: BTreeMap<&str, Verdict> = results
            .iter()
            .map(|(test, result)| (test.as_str(), result.verdict))
            .collect();
        self.nmk_queue_note(
            index,
            &job,
            "ended",
            json!({"place": place, "results": verdicts}),
        );
        if job.gate().is_some() {
            job.state = back(false);
            self.nmk_queue_put(index, job.clone());
            self.nmk_queue_answer_gate(index, &job, Ok(ended.report));
            return;
        }
        let mut text = told(&job, &tests, &place, &results);
        let passed = results.iter().all(|(_, result)| result.delivers());
        if tests.keep > 0 && !passed {
            let until = now + tests.keep * 60_000;
            job.work = Work::Borrow(Borrow {
                minutes: tests.keep,
                why: "没通过，留着看".into(),
                extended: false,
                told: Told::Nothing,
            });
            job.state = JobState::Held {
                place: place.clone(),
                since: now,
                until: Some(until),
            };
            let k = job.k.clone().unwrap_or_default();
            text.push_str(&format!(
                "\n{place} 给你留到 {}：`gsdv verify --as {k} run 测试 --machine {place}` 直接在上面跑；看完马上 `gsdv verify --as {k} return {id}`。",
                clock(until)
            ));
        } else {
            job.state = back(false);
            text.push_str(&format!("\n{place} 已经还了。"));
        }
        let change = job.change.clone();
        self.nmk_queue_put(index, job);
        if let Ok(ledger) = self.nmk_queue_edit(index) {
            ledger.mail_job(&change, MailKind::TestsDone, &text, now);
        }
    }

    /// Put a job back into the ledger as it is now.
    pub(super) fn nmk_queue_put(&mut self, index: usize, job: Job) {
        if let Ok(ledger) = self.nmk_queue_edit(index)
            && let Some(slot) = ledger.job_mut(&job.id)
        {
            *slot = job;
        }
    }

    /// The process of a run is gone without a result, e.g. after a power cut: it runs once more on the
    /// machine it has; the second time its tests count as not tested.
    fn nmk_queue_died(&mut self, index: usize, id: &str, run: u32, why: &str) {
        let Some((mut job, place)) = self.nmk_queue_running(index, id, run) else {
            return;
        };
        self.nmk_queue_note(index, &job, "died", json!({"place": place, "why": why}));
        job.died += 1;
        if job.stop.is_none() && job.died < DEATHS {
            job.run += 1;
            self.nmk_queue_put(index, job);
            return;
        }
        let tests = job.tests().map(|tests| tests.tests.clone());
        let reason = format!("跑测试的进程没了 {} 次（{why}）", job.died);
        let broken = |test: String| {
            let report = TestReport {
                result: Verdict::Broken,
                reason: Some(reason.clone()),
                steps: Vec::new(),
                metrics: Vec::new(),
            };
            (test, report)
        };
        let report = Report {
            tests: tests.into_iter().flatten().map(broken).collect(),
            ..Report::default()
        };
        // Handled like any end; it is the run that goes on here once more for that.
        let (keep, _) = tokio::sync::watch::channel(());
        let running = Running {
            run,
            at: place,
            asked: true,
            _keep: keep,
        };
        let stopped = job.stop.is_some();
        self.nmk_queue(index).runs.insert(id.to_owned(), running);
        self.nmk_queue_ended(index, id, run, Ended { stopped, report });
    }

    /// How a job stands, in the words shown, and whether it waits for somebody else.
    /// Example: t12 running -> ("lab1 · 1/3 · …", false); waiting -> ("等 lab1：排在 t9 后面", true).
    pub(super) fn nmk_queue_at(&self, index: usize, job: &Job) -> (String, bool) {
        let queue = self.slots[index].nmk.as_ref().map(|view| &view.line.queue);
        let why = queue.and_then(|queue| queue.why.get(&job.id));
        let problem = queue.and_then(|queue| queue.problem.as_ref());
        let why = match (problem, why) {
            (Some(problem), _) => Some(format!("现在看不了机器：{problem}")),
            (None, why) => why.cloned(),
        };
        match &job.state {
            JobState::Waiting => {
                let stopped = self.nmk_ledger(index).is_ok_and(|one| one.queue_stopped);
                let why = match why {
                    _ if stopped => format!("{}（队列停着）", job.machines().join("、")),
                    Some(why) => why,
                    None => job.machines().join("、"),
                };
                (format!("等 {why}"), true)
            }
            JobState::Held { place, until, .. } => {
                let run = queue.and_then(|queue| queue.runs.get(&job.id));
                let at = match (run, until) {
                    (_, Some(until)) => format!("{place} · 借到 {}", clock(*until)),
                    (Some(run), _) if job.stop.is_some() => format!("{} · 停止中", run.at),
                    (Some(run), _) if !run.at.is_empty() => run.at.clone(),
                    _ => place.clone(),
                };
                (at, false)
            }
            JobState::Returning { place, .. } => {
                let why = why.map_or(String::new(), |why| format!("：{why}"));
                (format!("{place} 还机中{why}"), false)
            }
        }
    }

    /// Add to the machines found who waits for one and until when those lent are; a job of the queue that
    /// has one goes by its ID there too. Example: k13 has lab1 as t13 until 10:45 and it is 10:50 ->
    /// "t13", "… · 借到 10:45", late.
    pub(super) fn nmk_queue_show(&self, path: &Path, found: &mut Machines) {
        let index = self.slots.iter().position(|slot| slot.data.path == path);
        let (
            Some(index),
            Machines::Listed {
                machines,
                queue,
                stopped,
            },
        ) = (index, found)
        else {
            return;
        };
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        *stopped = ledger.queue_stopped;
        let waiting = |job: &&Job| job.state == JobState::Waiting;
        let wait = |job: &Job| Wait {
            id: job.id.clone(),
            what: job.purpose(),
            why: self.nmk_queue_at(index, job).0,
            since: Some(job.at),
        };
        *queue = ledger.queue.iter().filter(waiting).map(wait).collect();
        let now = crate::file_sink::now_ms();
        for holder in machines.iter_mut().flat_map(|machine| &mut machine.holders) {
            let id = holder.who.strip_prefix("gsdv / ").map(str::to_owned);
            let job = id.as_deref().and_then(|id| ledger.job(id));
            if let Some(JobState::Held {
                until: Some(until), ..
            }) = job.map(|job| &job.state)
            {
                holder.what.push_str(&format!(" · 借到 {}", clock(*until)));
                holder.late = *until < now;
            }
            if let Some(id) = id {
                holder.who = id;
            }
        }
    }

    /// What each K's job is at, by change, for the places that show a change.
    /// Example: -> {"c34": "t12 lab1 · 1/3 · 重启后还在：重启"}.
    pub(super) fn nmk_queue_by_change(&self, index: usize) -> BTreeMap<String, String> {
        let mut by: BTreeMap<String, String> = BTreeMap::new();
        let Ok(ledger) = self.nmk_ledger(index) else {
            return by;
        };
        for job in ledger.queue.iter().filter(|job| job.k.is_some()) {
            if matches!(job.state, JobState::Returning { again: false, .. }) {
                continue;
            }
            let at = format!("{} {}", job.id, self.nmk_queue_at(index, job).0);
            by.entry(job.change.clone())
                .and_modify(|text| text.push_str(&format!("；{at}")))
                .or_insert(at);
        }
        by
    }
}
