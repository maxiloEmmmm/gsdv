//! The folder of one job for the test machines, `<nmk dir>/queue/<tN>/`: how gsdv and the process
//! that runs the job's tests ([`super::runner`]) know of each other. They are separate processes, so
//! that a gsdv that is restarted finds the run again, or what came of it:
//!
//! - `job.json`: what to run, written before the run starts;
//! - `lock`: held by the run as long as it lives. gsdv locks it and hands it over at the start, and the
//!   kernel lets go of it with the process, `kill -9` and a power cut included: a free lock says for
//!   certain that nothing runs;
//! - `at`: what it is at; `stop`: gsdv wants it to end;
//! - `part-<tN>.json`: of a run for several jobs, what came of one of them, put there in one step while
//!   the run goes on with the others;
//! - `report.json`: what came of it, put there in one step: it is there in full or not at all;
//! - `runner.log`: what the run says itself;
//! - `busy`: locked while the K uses a machine it borrowed with `gsdv verify run`.
//!
//! A build before the machine is taken ([`super::build`]) has one of its own, `<nmk dir>/builds/<key>/build/`, next to
//! `files/`, where it puts what it built. It goes as soon as it is over, `files/` when no job needs it any more.
//!
//! The folder is made before the machine is taken and goes after the machine is back and the ledger no
//! longer has the job. So a lease in the name of a job that has a folder here, but is not in the
//! ledger, is one gsdv left behind. Everything here is blocking.
use super::{Report, runner};
use serde::{Deserialize, Serialize};
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What to run, as the process of the run reads it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerJob {
    /// Which run of the job it is ([`crate::nmk_ledger::Job::run`]), e.g. 2 after the first one died.
    pub run: u32,
    /// Workspace root, e.g. /w.
    pub workspace: PathBuf,
    /// The repository, e.g. /w/svc.
    pub repo: PathBuf,
    /// Its name under `runs/`, e.g. "svc-1f2e3d4c".
    pub repo_key: String,
    /// The commit to test.
    pub commit: String,
    /// Its tree, by which the results are kept.
    pub tree: String,
    /// The tests.
    pub tests: Vec<String>,
    /// Longest they may take, e.g. 40.
    #[serde(default)]
    pub minutes: u64,
    /// The place, e.g. "lab1" or "lab1+lab2".
    pub machine: String,
    /// What its machines were asked for as, e.g. ["x86"]: the results are found by it.
    #[serde(default)]
    pub wanted: Vec<String>,
    /// What is taken of the machine under test.
    #[serde(default)]
    pub takes: crate::lease::Claims,
    /// Who holds it, e.g. "ws/gsdv/t12".
    pub holder: String,
    /// Directory for the logs.
    pub out: PathBuf,
    /// The jobs it is for when they are several, each over when its own tests are; else empty.
    #[serde(default)]
    pub parts: Vec<Part>,
    /// Where what the tests need was built before, or is to be; None: nothing was.
    #[serde(default)]
    pub prepared: Option<PathBuf>,
    /// Not empty: nothing is tested, what the tests need on any of these machines is built into `prepared`.
    #[serde(default)]
    pub build_for: Vec<String>,
}

/// One of several jobs that share a run, e.g. t14: [tasks/重启后还在].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Part {
    /// The job, e.g. "t14".
    pub job: String,
    /// Its tests.
    pub tests: Vec<String>,
}

/// What `report.json` holds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ended {
    /// gsdv stopped it before it was done.
    pub stopped: bool,
    /// What came of each test.
    pub report: Report,
    /// Of a build: the machines it is for, or why it is not built.
    #[serde(default)]
    pub built: Option<Result<Vec<String>, String>>,
}

/// How a run stands.
#[derive(Debug, Clone)]
pub enum Look {
    /// This run was not started yet.
    Fresh,
    /// It goes on, at this, e.g. "lab1 · 1/3 · 重启后还在：重启".
    Running(String),
    /// It is over.
    Ended(Box<Ended>),
    /// Its process is gone without a word; the last line it said.
    Died(String),
}

/// The folder of one job.
#[derive(Debug, Clone)]
pub struct Scene {
    /// E.g. <nmk dir>/queue/t12.
    dir: PathBuf,
}

/// The file of a part. Example: "t14" -> "part-t14.json".
fn part_file(job: &str) -> String {
    format!("part-{job}.json")
}

/// The job a file in the folder is the part of. Example: "part-t14.json" -> Some("t14"); "at" -> None.
fn part_job(file: &str) -> Option<&str> {
    file.strip_prefix("part-")?.strip_suffix(".json")
}

/// The folder of all of them under a workspace's NMK folder.
fn root(nmk: &Path) -> PathBuf {
    nmk.join("queue")
}

/// The folder of what is built before tests run. Example: (<nmk dir>, "4be1…") -> <nmk dir>/builds/4be1….
pub fn build_dir(nmk: &Path, key: &str) -> PathBuf {
    nmk.join("builds").join(key)
}

/// Where a build puts what it built, in its folder.
pub fn built_files(nmk: &Path, key: &str) -> PathBuf {
    build_dir(nmk, key).join("files")
}

/// The names of what is in `dir`; a folder that is not there has nothing.
fn names(dir: &Path) -> io::Result<Vec<String>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let names = entries.map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()));
    names.collect()
}

/// Every build that has a folder, by its key. Example: nothing was ever built -> [].
pub fn builds(nmk: &Path) -> io::Result<Vec<String>> {
    names(&nmk.join("builds"))
}

impl Scene {
    /// The folder of the build `key`, which need not exist.
    pub fn of_build(nmk: &Path, key: &str) -> Self {
        Self {
            dir: build_dir(nmk, key).join("build"),
        }
    }

    /// The folder of job `id`, which need not exist. Example: (<nmk dir>, "t12") -> …/queue/t12.
    pub fn of(nmk: &Path, id: &str) -> Self {
        Self {
            dir: root(nmk).join(id),
        }
    }

    /// The folder at `dir`, as the process of a run is told it.
    pub(super) fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Every job that has a folder. Example: -> ["t12", "t13"]; nothing ran yet -> [].
    pub fn all(nmk: &Path) -> io::Result<Vec<String>> {
        names(&root(nmk))
    }

    /// Its path, e.g. for the run's command line.
    pub(super) fn path(&self) -> &Path {
        &self.dir
    }

    /// Make the folder; it may be there.
    pub fn make(&self) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)
    }

    /// Delete it with everything in it.
    pub fn remove(&self) -> io::Result<()> {
        std::fs::remove_dir_all(&self.dir)
    }

    /// Start the run of `job` in a process of its own, which goes on without this gsdv; `marker` is its
    /// `GSDV_NMK_PROC`. One that goes on already is left alone. What an earlier run of the job left is
    /// cleared first. Example: t12 -> `gsdv verify runner …/queue/t12`.
    pub fn start(&self, job: &RunnerJob, marker: &str) -> io::Result<()> {
        self.make()?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join("lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(()),
            Err(TryLockError::Error(error)) => return Err(error),
        }
        let parts = self.part_jobs()?.into_iter().map(|job| part_file(&job));
        for old in ["report.json", "stop", "at"]
            .map(str::to_owned)
            .into_iter()
            .chain(parts)
        {
            match std::fs::remove_file(self.dir.join(old)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        let text = serde_json::to_vec_pretty(job).map_err(io::Error::other)?;
        crate::data::write_file_atomic(&self.dir.join("job.json"), text)?;
        let log = File::create(self.dir.join("runner.log"))?;
        runner::spawn(self, lock, log, marker)
    }

    /// Whether its process lives.
    pub fn goes_on(&self) -> bool {
        let lock = File::open(self.dir.join("lock"));
        lock.is_ok_and(|lock| lock.try_lock_shared().is_err())
    }

    /// How run number `run` of the job stands. Example: run 1 died, asked for run 2 -> Fresh.
    pub fn look(&self, run: u32) -> Look {
        let goes_on = self.goes_on();
        if self.job().is_ok_and(|job| job.run != run) || !self.dir.join("job.json").exists() {
            return Look::Fresh;
        }
        if goes_on {
            let at = std::fs::read_to_string(self.dir.join("at")).unwrap_or_default();
            return Look::Running(at);
        }
        let report = std::fs::read(self.dir.join("report.json")).ok();
        let report = report.and_then(|text| serde_json::from_slice(&text).ok());
        if let Some(ended) = report {
            return Look::Ended(Box::new(ended));
        }
        let log = std::fs::read(self.dir.join("runner.log")).unwrap_or_default();
        let log = String::from_utf8_lossy(&log);
        let last = log.lines().rfind(|line| !line.trim().is_empty());
        Look::Died(last.unwrap_or_default().trim().to_owned())
    }

    /// Ask its run to end; asked again, the first time counts. Example: t12 withdrawn -> its tests get
    /// SIGTERM and 30 s to clean up.
    pub fn ask_stop(&self) -> io::Result<()> {
        match File::create_new(self.dir.join("stop")) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
            _ => Ok(()),
        }
    }

    /// How long ago its run was asked to end; None: it was not. Example: -> Some(12 s).
    pub fn stop_asked(&self) -> Option<Duration> {
        let asked = std::fs::metadata(self.dir.join("stop")).ok()?;
        Some(asked.modified().ok()?.elapsed().unwrap_or_default())
    }

    /// What `start` was given last.
    pub fn job(&self) -> Result<RunnerJob, String> {
        let path = self.dir.join("job.json");
        let text = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        serde_json::from_slice(&text).map_err(|error| format!("{}: {error}", path.display()))
    }

    /// Say what the run is at.
    pub(super) fn say(&self, at: &str) {
        // Shown only: a reader that sees half of it reads the rest half a second later.
        let _ = std::fs::write(self.dir.join("at"), at);
    }

    /// Put down what came of the run, synced and in one step.
    pub(super) fn end(&self, ended: &Ended) -> io::Result<()> {
        let text = serde_json::to_vec_pretty(ended).map_err(io::Error::other)?;
        crate::data::write_file_atomic(&self.dir.join("report.json"), text)
    }

    /// Put down what came of the jobs in `parts`, which are over while the run goes on.
    pub(super) fn end_parts(&self, parts: &[Part], report: &Report) -> io::Result<()> {
        let text = serde_json::to_vec_pretty(report).map_err(io::Error::other)?;
        for part in parts {
            crate::data::write_file_atomic(&self.dir.join(part_file(&part.job)), &text)?;
        }
        Ok(())
    }

    /// The jobs that were over before the run was, e.g. ["t12"].
    fn part_jobs(&self) -> io::Result<Vec<String>> {
        let mut jobs = Vec::new();
        for entry in std::fs::read_dir(&self.dir)? {
            let name = entry?.file_name();
            jobs.extend(part_job(&name.to_string_lossy()).map(str::to_owned));
        }
        Ok(jobs)
    }

    /// The same with what came of them, without those in `known`. Example: t12 over, t14 goes on ->
    /// [(t12, report)].
    pub fn parts(&self, known: &[String]) -> Vec<(String, Report)> {
        let jobs = self.part_jobs().unwrap_or_default().into_iter();
        let jobs = jobs.filter(|job| !known.contains(job));
        jobs.filter_map(|job| {
            let text = std::fs::read(self.dir.join(part_file(&job))).ok()?;
            Some((job, serde_json::from_slice(&text).ok()?))
        })
        .collect()
    }

    /// The K uses the machine it borrowed while the file returned is open; several runs may at once.
    pub fn use_borrowed(&self) -> io::Result<File> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join("busy"))?;
        file.lock_shared()?;
        Ok(file)
    }

    /// Whether it does now. Example: `gsdv verify run` goes on there -> true.
    pub fn in_use(&self) -> bool {
        File::open(self.dir.join("busy"))
            .is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)))
    }
}
