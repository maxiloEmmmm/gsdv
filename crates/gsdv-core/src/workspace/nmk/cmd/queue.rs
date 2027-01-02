//! The commands about the test machines: a K hands in tests, borrows a machine, extends it, gives it
//! back (`gsdv verify --as kNN run|borrow|extend|return`); anyone reads the queue (`gsdv nmk queue`), the
//! main dialogue moves a job to the front or stops the queue. What goes on for them is
//! [`crate::workspace::nmk::queue`].
use super::{Caller, Handled, Later, Out, refuse};
use crate::nmk_cli::{Command, TestCode};
use crate::nmk_ledger::{
    Asked, Borrow, Job, JobState, JobTests, Ledger, Normal, Said, Told, Want, Work, ids_of, shown,
};
use crate::workspace::nmk::WorkspaceRuntime;
use serde_json::json;
use std::path::PathBuf;

/// A job of K `k` for `change` that waits for its turn.
fn job(k: &str, change: &str, machines: Vec<Want>, only: Option<String>, work: Work) -> Job {
    Job {
        id: String::new(),
        change: change.to_owned(),
        k: Some(k.to_owned()),
        at: 0,
        machines,
        places: Vec::new(),
        only,
        let_by: Vec::new(),
        first: false,
        prepared: None,
        built_for: Vec::new(),
        work,
        state: JobState::Waiting,
        stop: None,
        rides: None,
        over: false,
        run: 0,
        died: 0,
    }
}

/// The tests of `code`, which together may take `minutes`; `normal`: what it was before it was broken on purpose.
fn tests_of(
    code: TestCode,
    repo: PathBuf,
    minutes: u64,
    keep: u64,
    normal: Option<Normal>,
) -> Box<JobTests> {
    Box::new(JobTests {
        repo,
        commit: code.commit,
        tree: code.tree,
        tests: code.tests,
        minutes,
        out: PathBuf::new(),
        keep,
        gate: None,
        normal,
    })
}

/// The repository of the open change `id`. Example: c34 -> "svc"; c12, landed -> Err.
fn repo_of(rt: &WorkspaceRuntime, caller: &Caller, id: &str) -> Result<PathBuf, Out> {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let record = &ledger.changes[id];
    if let Some(end) = super::m::ended(record) {
        return Err(refuse(format!("{id} {end}，不用再测")));
    }
    let repo = rt.nmk_change_repo(caller.index, record);
    repo.ok_or_else(|| refuse(format!("{id} 还没有仓库")))
}

/// The machines K `k` wants for itself, e.g. an x86 one for 30 minutes, "换一份配置看看", with the tests it is
/// going to run there.
pub(super) fn borrow(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    k: &str,
    command: Command,
    later: &mut Option<Later>,
) -> Handled {
    let Command::Borrow {
        machines,
        minutes,
        why,
        code,
        change,
    } = command
    else {
        return Err(refuse("not a borrow"));
    };
    let change = super::k::k_change(rt, caller, k, change.as_deref())?;
    let said = needs(&machines, Some(minutes), None, None)?;
    let tests = match code {
        None => None,
        Some(code) => {
            let repo = repo_of(rt, caller, &change)?;
            Some(tests_of(code, repo, minutes, 0, None))
        }
    };
    let borrow = Borrow {
        minutes,
        why,
        tests,
        extended: false,
        told: Told::Nothing,
    };
    let job = job(k, &change, said.machines, None, Work::Borrow(borrow));
    wait(rt, caller, job, Vec::new(), later)
}

/// What a command says it needs, filled up from the script and from before; Err names what is missing.
fn needs(
    asked: &[Asked],
    minutes: Option<u64>,
    written: Option<&crate::nmk_ledger::Written>,
    before: Option<&Said>,
) -> Result<Said, Out> {
    let said = Said::settle(asked, minutes, written, before);
    said.map_err(|missing| refuse(format!("没有写 {missing}")))
}

/// Put `job` into the queue; its K is answered once that is on disk and the machines were looked at. Those of
/// `instead` that still wait then leave the queue.
pub(super) fn wait(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    job: Job,
    instead: Vec<String>,
    later: &mut Option<Later>,
) -> Handled {
    let Some(later) = later.take() else {
        return Err(refuse("this reply cannot wait"));
    };
    let reply = Some((later, instead));
    if let Err((later, error)) = rt.nmk_queue_hand_in(caller.index, job, reply) {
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
        code,
        machines,
        minutes,
        written,
        only,
        keep,
        normal,
        change,
    } = command
    else {
        return Err(refuse("not tests"));
    };
    let change = super::k::k_change(rt, caller, k, Some(&change))?;
    let repo = repo_of(rt, caller, &change)?;
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let each = code.tests.iter().map(|test| {
        let before = ledger.said(&repo, test);
        let said = needs(&machines, minutes, written.get(test), before);
        let said = said.map_err(|missing| {
            refuse(format!(
                "{test}：{}。写过一次，以后再交可以不写",
                missing.text
            ))
        })?;
        Ok((test.clone(), said))
    });
    let each: Vec<(String, Said)> = each.collect::<Result<_, Out>>()?;
    // (Each has as many machines as the command says.)
    let all = Said::together(each.iter().map(|(_, said)| said)).unwrap_or_default();
    // What they do on code that is no longer theirs says nothing any more; broken code is never theirs.
    let older = ledger.jobs_of(&change).filter(|job| {
        job.k.as_deref() == Some(k)
            && normal.is_none()
            && job.tests().is_some_and(|tests| {
                tests.repo == repo
                    && tests.normal.is_none()
                    && tests.tree != code.tree
                    && tests.tests.iter().all(|test| code.tests.contains(test))
            })
    });
    let older: Vec<String> = older.map(|job| job.id.clone()).collect();
    let ledger = rt.nmk_queue_edit(caller.index).map_err(refuse)?;
    for (test, said) in each {
        ledger.say(&repo, &test, said);
    }
    let tests = tests_of(code, repo, all.minutes, keep, normal);
    let job = job(k, &change, all.machines, only, Work::Tests(tests));
    wait(rt, caller, job, older, later)
}

/// Job `id` of K `k`, whose command names it. Example: t12 of k14 -> Err("t12 不是你的 …").
fn own(rt: &WorkspaceRuntime, caller: &Caller, k: &str, id: &str) -> Result<Job, Out> {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let mine = ledger.k_changes(&caller.agent, k);
    let job = ledger.job(id).filter(|job| job.k.is_some() && !job.over);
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
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let shared = ledger.open_parts(job.rides.as_deref().unwrap_or(id));
    let others = ids_of(shared.filter(|one| one.id != id));
    rt.nmk_queue_withdraw(caller.index, id);
    let text = match (&job.state, &job.work) {
        (JobState::Waiting, _) => format!("{id} 不排了"),
        (JobState::Held { .. }, Work::Tests(_)) if !others.is_empty() => {
            format!("{id} 不要了，不再来信；同一次运行里的 {others} 接着跑")
        }
        (_, Work::Tests(_)) => format!("{id} 停掉，测试清理完 gsdv 就还机器"),
        _ => format!("{id}：gsdv 在还 {}", shown(job.place().unwrap_or_default())),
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

/// What K `k` has borrowed as job `id`, for its `gsdv verify run --on` there.
/// Example: lab1 borrowed as t13 -> {"job": "t13", "place": "lab1", "holder": "ws/gsdv/t13", …}; t13 still waits -> Err.
pub(super) fn has(rt: &WorkspaceRuntime, caller: &Caller, k: &str, id: &str) -> Handled {
    let job = own(rt, caller, k, id)?;
    let (
        JobState::Held {
            place,
            until: Some(until),
            ..
        },
        Work::Borrow(borrow),
    ) = (&job.state, &job.work)
    else {
        return Err(refuse(format!("{id} 现在没有借着机器")));
    };
    let path = &rt.slots[caller.index].data.path;
    let nmk = crate::nmk_worktree::workspace_dir(path);
    let prepared = job.prepared.as_ref().zip(nmk);
    let left = until.saturating_sub(crate::file_sink::now_ms());
    let code = borrow.tests.as_ref();
    let lent = crate::verify::client::Lent {
        job: id.to_owned(),
        place: place.clone(),
        wanted: job.conditions(),
        takes: job
            .machines
            .first()
            .map(|want| want.takes.clone())
            .unwrap_or_default(),
        holder: rt.nmk_queue_holder(caller.index, id),
        minutes: (left / 60_000).max(1),
        code: code.map(|tests| TestCode {
            commit: tests.commit.clone(),
            tree: tests.tree.clone(),
            tests: tests.tests.clone(),
        }),
        prepared: prepared.map(|(key, nmk)| crate::verify::scene::built_files(&nmk, key)),
    };
    Ok(Out {
        text: format!("{id}：{}", shown(place)),
        json: json!(lent),
    })
}

/// Jobs on one line each; those that run together are one line, without what is over.
/// Example: -> ["t9、t11 c34 k13：tasks、notes · lab1 · 1/2 · 重启（3 分钟）", "t12 c35 k14：sync · 等 lab1：t9
/// 占着（12 分钟）"].
fn rows<'a>(
    rt: &WorkspaceRuntime,
    index: usize,
    ledger: &'a Ledger,
    jobs: impl Iterator<Item = &'a Job>,
) -> Vec<String> {
    let jobs = jobs.filter(|job| job.rides.is_none());
    jobs.map(|job| {
        row(
            rt,
            index,
            job,
            &ledger.open_parts(&job.id).collect::<Vec<_>>(),
        )
    })
    .collect()
}

/// The line of `job` and those of its run that are not over.
fn row(rt: &WorkspaceRuntime, index: usize, job: &Job, open: &[&Job]) -> String {
    let now = crate::file_sink::now_ms();
    let since = match job.state {
        JobState::Held { since, .. } => since,
        _ => job.at,
    };
    let minutes = now.saturating_sub(since) / 60_000;
    let (at, _) = rt.nmk_queue_at(index, job);
    let (ids, purpose) = match open.split_first() {
        Some((first, others)) => (ids_of(open.iter().copied()), first.purpose_with(others)),
        // Everything was returned; it still has to end.
        None => (job.id.clone(), job.purpose()),
    };
    let only = job.only.as_ref();
    let only = only.map_or(String::new(), |why| format!(" · 只能在这：{why}"));
    format!("{ids} {purpose} · {at}（{minutes} 分钟）{only}")
}

/// `queue`: what has a machine, what is built first, then what waits, in the order it gets one.
pub(super) fn list(rt: &WorkspaceRuntime, index: usize) -> Handled {
    let ledger = rt.nmk_ledger(index).map_err(refuse)?;
    let going = ledger.queue.iter();
    let going: Vec<&Job> = going.filter(|job| job.state != JobState::Waiting).collect();
    let (builds, waiting): (Vec<&Job>, Vec<&Job>) = ledger
        .waiting()
        .into_iter()
        .partition(|job| rt.nmk_queue_building(index, &job.id).is_some());
    let mut text = Vec::new();
    if ledger.queue_stopped {
        text.push("队列停着（主对话 `queue --go` 继续）".to_owned());
    }
    for (title, jobs) in [
        ("在用机器", &going),
        ("先编译，不占机器", &builds),
        ("排队", &waiting),
    ] {
        let rows = rows(rt, index, ledger, jobs.iter().copied());
        if !rows.is_empty() {
            text.push(format!("{title} {}：", rows.len()));
            text.extend(rows.iter().map(|row| format!("  {row}")));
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
    let all = ledger.queue.iter();
    let all = all.filter(|job| job.k.is_some() && mine.contains(job.change.as_str()));
    let all = all.filter(|job| ledger.open_parts(&job.id).next().is_some());
    let rows = rows(rt, caller.index, ledger, all);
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
