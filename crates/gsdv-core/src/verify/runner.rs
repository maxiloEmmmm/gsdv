//! The process that runs the tests of one job on the machine gsdv took for it: `gsdv verify runner
//! DIR FD`, started by gsdv only. It tests the commit in a checkout of its own, keeps the results for
//! the deliveries of that code, or builds what they need ([`super::build`]), and puts down what came of it ([`super::scene`]). It neither takes nor
//! gives back a machine, and goes on when gsdv ends.
use super::parts::Parts;
use super::scene::{Ended, RunnerJob, Scene};
use super::{Ask, By, Heard, Progress, Report, Verdict, build, line, saved};
use crate::nmk_runs::Checkout;
use crate::nmk_verify::ran;
use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

/// How often it looks whether gsdv wants it to end, and the least time between two words on what it is
/// at.
pub(super) const EVERY: Duration = Duration::from_millis(500);

/// Start the process of a run (inside the tokio runtime) with the locked `lock`, which it keeps until it ends; its words go to
/// `log`. Example: t12 -> `gsdv verify runner …/queue/t12 9`, in a session of its own.
#[cfg(unix)]
pub(super) fn spawn(scene: &Scene, lock: File, log: File, marker: &str) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let gsdv = crate::self_exe::path().ok_or_else(|| io::Error::other("no path of gsdv itself"))?;
    let fd = lock.as_raw_fd();
    let mut command = tokio::process::Command::new(gsdv);
    command
        .args(["verify", "runner"])
        .arg(scene.path())
        .arg(fd.to_string())
        .env(crate::nmk_procs::MARKER_ENV, marker)
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    // SAFETY: setsid and fcntl are async-signal-safe and take integers only; `lock` is open until
    // after the spawn.
    unsafe {
        command.pre_exec(move || {
            libc::setsid();
            if libc::fcntl(fd, libc::F_SETFD, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    // Not waited for: the lock says when it ended, tokio takes care of the zombie.
    drop(command.spawn()?);
    drop(lock);
    Ok(())
}

/// Off Unix there is no NMK.
#[cfg(not(unix))]
pub(super) fn spawn(_: &Scene, _: File, _: File, _: &str) -> io::Result<()> {
    Err(io::Error::other("needs Unix"))
}

/// Keep the lock handed over as `fd` to this process alone.
/// Example: 9 -> the file; the tests it starts do not get it, so it is free once this process ends.
#[cfg(unix)]
fn take_over(fd: i32) -> Option<File> {
    use std::os::fd::FromRawFd;
    // SAFETY: gsdv passes an open file by this number for this process to own; fcntl fails on any
    // other number.
    unsafe {
        (libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) == 0).then(|| File::from_raw_fd(fd))
    }
}

/// Off Unix there is no NMK.
#[cfg(not(unix))]
fn take_over(_: i32) -> Option<File> {
    None
}

/// `gsdv verify runner DIR FD`: 0 once what came of it is put down.
pub(super) fn main(dir: &str, fd: &str) -> i32 {
    let scene = Scene::at(PathBuf::from(dir));
    let Some(_lock) = fd.parse().ok().and_then(take_over) else {
        eprintln!("gsdv starts this itself");
        return 2;
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let done = scene.job().and_then(|job| {
        let runtime = runtime.map_err(|error| error.to_string())?;
        let ended = runtime.block_on(run(&scene, &job));
        scene.end(&ended).map_err(|error| error.to_string())
    });
    match done {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}

/// Check the commit out, run the tests, keep their results. What keeps them from running is told of
/// each of them. Example: deploy failed -> every test Broken.
async fn run(scene: &Scene, job: &RunnerJob) -> Ended {
    let builds = !job.build_for.is_empty();
    scene.say(&match builds {
        true => "取代码".to_owned(),
        false => format!("{} · 准备代码", job.machine),
    });
    let broken = |why: &str| {
        let report = line::Collector::default().finish(&job.tests, (Verdict::Broken, why), 0);
        Ended {
            stopped: false,
            report,
            unbuilt: builds.then(|| why.to_owned()),
        }
    };
    let Some(base) = crate::nmk_worktree::workspace_dir(&job.workspace) else {
        return broken("no store");
    };
    let taken = Checkout::take(&job.workspace, &job.repo, &job.repo_key, &job.commit, &base);
    let checkout = match taken.await {
        Ok(checkout) => checkout,
        Err(error) => return broken(&format!("取不出 {}：{error:#}", job.commit)),
    };
    let ask = Ask {
        workspace: job.workspace.clone(),
        dir: checkout.tree.clone(),
        tests: job.tests.clone(),
        machine: (!builds).then(|| job.machine.clone()),
        holder: job.holder.clone(),
        out: job.out.clone(),
        prepared: job.prepared.clone(),
        marker: checkout.marker.clone(),
    };
    if builds {
        let (stopped, unbuilt) = build::run(scene, &ask, &job.build_for).await;
        checkout.remove().await;
        return Ended {
            stopped,
            report: Report::default(),
            unbuilt,
        };
    }
    let (stopped, report) = tests(scene, job, &ask).await;
    let ended = match report {
        Ok(report) => Ended {
            stopped,
            report,
            unbuilt: None,
        },
        Err(why) => Ended {
            stopped,
            ..broken(&why)
        },
    };
    checkout.remove().await;
    if !stopped {
        keep_results(job, &ended.report).await;
    }
    ended
}

/// Keep what came of the tests for the deliveries of that code.
async fn keep_results(job: &RunnerJob, report: &Report) {
    let machine = Some(job.machine.as_str());
    let kept = ran::keep(&job.workspace, &job.tree, machine, &job.out, report).await;
    if let Err(error) = kept {
        eprintln!("{error}");
    }
}

/// Run what is asked for until it is over or gsdv wants it to end: (that was so, what came of it).
async fn tests(scene: &Scene, job: &RunnerJob, ask: &Ask) -> (bool, Result<Report, String>) {
    let by = match crate::workspace_env::verify_by(&ask.workspace) {
        Ok(chosen) if !job.command => chosen.unwrap_or(By::Gsdv),
        Ok(_) => By::Gsdv,
        Err(error) => return (false, Err(error.to_string())),
    };
    if let Err(error) = tokio::fs::create_dir_all(&ask.out).await {
        return (false, Err(format!("{}: {error}", ask.out.display())));
    }
    let listed = match super::list(by, ask).await {
        Ok(listed) => listed,
        Err(error) => return (false, Err(format!("列不出测试：{error}"))),
    };
    let (keep, mut kept) = tokio::sync::watch::channel(());
    let at = std::sync::Mutex::new(ask.machine.clone().unwrap_or_default());
    let mut progress = Progress::new(ask);
    let parts = std::sync::Mutex::new(Parts::new(&job.parts));
    let mut heard = |one: Heard<'_>| {
        if let Ok(mut parts) = parts.lock() {
            parts.heard(&one);
        }
        if let (Some(text), Ok(mut at)) = (progress.heard(&one), at.lock()) {
            *at = text;
        }
    };
    let run = super::run(by, ask, &listed, &mut heard, &mut kept);
    tokio::pin!(run);
    let mut told = String::new();
    let mut keep = Some(keep);
    loop {
        let now = at.lock().map(|at| at.clone()).unwrap_or_default();
        if now != told {
            scene.say(&now);
            told = now;
        }
        // (What a test says while it is being stopped is no result.)
        let done = parts.lock().ok().filter(|_| keep.is_some());
        let done = done.and_then(|mut parts| parts.done());
        if let Some((done, report)) = done {
            // The results are kept and shown before the K hears of them.
            saved::save(&ask.out, &report).await;
            keep_results(job, &report).await;
            if let Err(error) = scene.end_parts(&done, &report) {
                eprintln!("{error}");
            }
        }
        if keep.is_some() && scene.stop_asked().is_some() {
            // The tests are ended and get time to clean up; the run returns after that.
            keep = None;
        }
        tokio::select! {
            report = &mut run => return (keep.is_none(), report),
            _ = tokio::time::sleep(EVERY) => {}
        }
    }
}
