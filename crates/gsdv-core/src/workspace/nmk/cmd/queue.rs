//! The commands about the test machines: a K hands in tests, borrows a machine, extends it, gives it
//! back (`gsdv verify --as kNN run|borrow|extend|return`); anyone reads the queue (`gsdv nmk queue`), the
//! main dialogue moves a job to the front or stops the queue. What goes on for them is
//! [`crate::workspace::nmk::queue`].
use super::{Caller, Handled, Later, Out, refuse};
use crate::lease::Claims;
use crate::nmk_cli::Command;
use crate::nmk_ledger::{Borrow, Job, JobState, JobTests, Told, Work};
use crate::workspace::nmk::WorkspaceRuntime;
use serde_json::json;
use std::path::PathBuf;

/// A job of K `k` for `change` that waits for its turn.
fn job(k: &str, change: &str, places: Vec<String>, claims: Claims, work: Work) -> Job {
    Job {
        id: String::new(),
        change: change.to_owned(),
        k: Some(k.to_owned()),
        at: 0,
        places,
        claims,
        work,
        state: JobState::Waiting,
        stop: None,
        run: 0,
        died: 0,
    }
}

/// The machine K `k` wants for itself, e.g. lab1 for 30 minutes, "查日志".
pub(super) fn borrowed(
    k: &str,
    change: &str,
    places: Vec<String>,
    claims: Claims,
    minutes: u64,
    why: String,
) -> Job {
    let borrow = Borrow {
        minutes,
        why,
        extended: false,
        told: Told::Nothing,
    };
    job(k, change, places, claims, Work::Borrow(borrow))
}

/// Put `job` into the queue; its K is answered once that is on disk and the machines were looked at.
pub(super) fn wait(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    job: Job,
    later: &mut Option<Later>,
) -> Handled {
    let Some(later) = later.take() else {
        return Err(refuse("this reply cannot wait"));
    };
    if let Err((later, error)) = rt.nmk_queue_hand_in(caller.index, job, Some(later)) {
        if let Some(later) = later {
            rt.nmk_finish(later, Err(refuse(error)));
        }
    }
    // The reply was taken; this value is not sent.
    Ok(Out {
        text: String::new(),
        json: json!({}),
    })
}

/// Tests of a commit of a change of K `k`. Example: k13 in c34's worktree -> "t12 排上了：等 lab1：ws/m1/k4
/// 占着 …"; a change it does not have -> Err.
pub(super) fn hand_in(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    k: &str,
    command: Command,
    later: &mut Option<Later>,
) -> Handled {
    let Command::HandIn {
        commit,
        tree,
        tests,
        places,
        claims,
        keep,
        change,
    } = command
    else {
        return Err(refuse("not tests"));
    };
    let change = super::k::k_change(rt, caller, k, Some(&change))?;
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let record = &ledger.changes[&change];
    if let Some(end) = super::m::ended(record) {
        return Err(refuse(format!("{change} {end}，不用再测")));
    }
    let repo = rt
        .nmk_change_repo(caller.index, record)
        .ok_or_else(|| refuse(format!("{change} 还没有仓库")))?;
    let tests = JobTests {
        repo,
        commit,
        tree,
        tests,
        command: false,
        out: PathBuf::new(),
        keep,
        gate: None,
    };
    let job = job(k, &change, places, claims, Work::Tests(Box::new(tests)));
    wait(rt, caller, job, later)
}

/// Job `id` of K `k`, whose command names it. Example: t12 of k14 -> Err("t12 不是你的 …").
fn own(rt: &WorkspaceRuntime, caller: &Caller, k: &str, id: &str) -> Result<Job, Out> {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let mine = ledger.k_changes(&caller.agent, k);
    let job = ledger.job(id).filter(|job| job.k.is_some());
    let job = job.filter(|job| mine.contains(job.change.as_str()));
    job.cloned().ok_or_else(|| {
        let jobs = mine.iter().flat_map(|change| ledger.jobs_of(change));
        let jobs: Vec<&str> = jobs.map(|job| job.id.as_str()).collect();
        refuse(match jobs.is_empty() {
            true => format!("{id} 不在队列里：已经结束，或不是你的。你现在什么都没排、没借"),
            false => format!("{id} 不在队列里，或不是你的；你的是 {}", jobs.join("、")),
        })
    })
}

/// `return T`: a waiting job leaves the queue, a running one is ended, a borrowed machine goes back.
/// Example: k13 `return t13` -> "t13：lab1 在还了".
pub(super) fn give_back(rt: &mut WorkspaceRuntime, caller: &Caller, k: &str, id: &str) -> Handled {
    let job = own(rt, caller, k, id)?;
    rt.nmk_queue_withdraw(caller.index, id);
    let text = match (&job.state, &job.work) {
        (JobState::Waiting, _) => format!("{id} 不排了"),
        (_, Work::Tests(_)) => format!("{id} 停掉，测试清理完 gsdv 就还机器"),
        _ => format!("{id}：gsdv 在还 {}", job.place().unwrap_or_default()),
    };
    Ok(Out {
        text: format!("{text}，你不用再管。"),
        json: json!({"job": id}),
    })
}

/// `extend T --minutes N`: a borrowed machine for longer, once. Example: t13 until 10:45, 15 more ->
/// until 11:00; again -> Err.
pub(super) fn extend(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    k: &str,
    id: &str,
    minutes: u64,
) -> Handled {
    let mut job = own(rt, caller, k, id)?;
    let JobState::Held {
        until: Some(until), ..
    } = &mut job.state
    else {
        return Err(refuse(format!("{id} 现在没有借着机器")));
    };
    let Work::Borrow(borrow) = &mut job.work else {
        return Err(refuse(format!("{id} 不是借的机器")));
    };
    if borrow.extended {
        return Err(refuse(format!(
            "{id} 已经延过一次：用完就 return，还要用再 borrow"
        )));
    }
    borrow.extended = true;
    borrow.minutes += minutes;
    borrow.told = Told::Nothing;
    *until += minutes * 60_000;
    let text = rt.nmk_queue_lent_words(caller.index, &job);
    rt.nmk_queue_put(caller.index, job);
    Ok(Out {
        text,
        json: json!({"job": id}),
    })
}

/// Whether K `k` has one of `places` borrowed now, for its `gsdv verify run --machine` there.
/// Example: lab1 borrowed as t13 -> {"job": "t13", "place": "lab1", "holder": "ws/gsdv/t13"}.
pub(super) fn has(rt: &WorkspaceRuntime, caller: &Caller, k: &str, places: &[String]) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let mine = ledger.k_changes(&caller.agent, k);
    let lent = ledger.queue.iter().find_map(|job| {
        let held = matches!(
            (&job.state, &job.work),
            (JobState::Held { .. }, Work::Borrow(_))
        );
        let place = job
            .place()
            .filter(|place| held && places.iter().any(|one| one == place))?;
        (job.k.is_some() && mine.contains(job.change.as_str())).then(|| {
            json!({"job": job.id, "place": place,
                "holder": rt.nmk_queue_holder(caller.index, &job.id)})
        })
    });
    Ok(Out {
        text: lent.as_ref().map(ToString::to_string).unwrap_or_default(),
        json: json!({ "lent": lent }),
    })
}

/// One job on one line. Example: "t12 c34 k13：tasks/重启后还在 · 等 lab1：排在 t9 后面（12 分钟）".
fn row(rt: &WorkspaceRuntime, index: usize, job: &Job) -> String {
    let now = crate::file_sink::now_ms();
    let since = match job.state {
        JobState::Held { since, .. } => since,
        _ => job.at,
    };
    let minutes = now.saturating_sub(since) / 60_000;
    let (at, _) = rt.nmk_queue_at(index, job);
    format!("{} {} · {at}（{minutes} 分钟）", job.id, job.purpose())
}

/// `queue`: what has a machine, then what waits, in the order of the queue.
pub(super) fn list(rt: &WorkspaceRuntime, index: usize) -> Handled {
    let ledger = rt.nmk_ledger(index).map_err(refuse)?;
    let (waiting, going): (Vec<&Job>, Vec<&Job>) = ledger
        .queue
        .iter()
        .partition(|job| job.state == JobState::Waiting);
    let mut text = Vec::new();
    if ledger.queue_stopped {
        text.push("队列停着（主对话 `queue --go` 继续）".to_owned());
    }
    for (title, jobs) in [("在用机器", &going), ("排队", &waiting)] {
        if !jobs.is_empty() {
            text.push(format!("{title} {}：", jobs.len()));
            text.extend(jobs.iter().map(|job| format!("  {}", row(rt, index, job))));
        }
    }
    if ledger.queue.is_empty() {
        text.push("测试机没有在跑、在排的。".to_owned());
    }
    Ok(Out {
        text: text.join("\n"),
        json: json!({"queue": ledger.queue, "stopped": ledger.queue_stopped}),
    })
}

/// A K's jobs below its inbox, so that it does not hand them in again.
pub(super) fn to_inbox(rt: &WorkspaceRuntime, caller: &Caller, k: &str, out: &mut Out) {
    let Ok(ledger) = rt.nmk_ledger(caller.index) else {
        return;
    };
    let mine = ledger.k_changes(&caller.agent, k);
    let jobs: Vec<&Job> = mine
        .iter()
        .flat_map(|change| ledger.jobs_of(change))
        .collect();
    if jobs.is_empty() {
        return;
    }
    let rows: Vec<String> = jobs.iter().map(|job| row(rt, caller.index, job)).collect();
    out.text
        .push_str(&format!("\n测试机上的：\n{}", rows.join("\n")));
    out.json["jobs"] = json!(jobs);
}

/// `queue --first T`. Example: t12 behind t9 -> t12 is looked at first.
pub(super) fn first(rt: &mut WorkspaceRuntime, caller: &Caller, id: &str) -> Handled {
    let moved = rt
        .nmk_queue_edit(caller.index)
        .map_err(refuse)?
        .job_first(id);
    if !moved {
        return Err(refuse(format!("{id} 没有在排队")));
    }
    list(rt, caller.index)
}

/// `queue --stop` ends what runs on the machines, which runs again from the start later, and starts
/// nothing more; `queue --go` lets the queue go on. A borrowed machine stays with its K.
pub(super) fn stop(rt: &mut WorkspaceRuntime, caller: &Caller, stop: bool) -> Handled {
    let ledger = rt.nmk_queue_edit(caller.index).map_err(refuse)?;
    ledger.stop_queue(stop);
    list(rt, caller.index)
}
