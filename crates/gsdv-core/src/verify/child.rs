//! The processes of one run: each in a session of its own, without gsdv's identity, its output
//! read line by line into a log and to a listener, ended when its time is up or nobody waits for
//! the run any more.
use super::Ask;
use crate::nmk_procs;
use crate::nmk_verify::Kept;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader, BufWriter};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::time::{Instant, sleep, timeout_at};

/// Time a test has to clean up after SIGTERM before it is killed.
const GRACE: Duration = Duration::from_secs(30);
/// How often the grace looks whether everything is gone already.
const GRACE_POLL: Duration = Duration::from_millis(100);
/// How long an ended process's output is waited for while something it left running keeps it open.
const REST: Duration = Duration::from_secs(1);
/// Lines of output quoted in a reason; the log has all.
const TAIL_LINES: usize = 20;
/// Longest quoted line, in characters.
const TAIL_WIDTH: usize = 400;
/// Overrides the time limit of every process of a run, in seconds, e.g. "5".
const LIMIT_ENV: &str = "GSDV_NMK_CMD_TIMEOUT_SECS";
/// Why a run has no report: nobody waits for it any more.
const STOPPED: &str = "the run was stopped";

/// One process to run, e.g. tests/e2e/tasks.sh for up to 10 minutes.
pub(super) struct Job {
    /// Program and arguments, e.g. ["sh", "-c", "make unit"].
    pub words: Vec<OsString>,
    /// Variables besides those every process of the run gets, e.g. [("DIR", "/w/svc")].
    pub env: Vec<(&'static str, OsString)>,
    /// Where its output goes, e.g. <out>/tasks.log; None: nowhere.
    pub log: Option<PathBuf>,
    /// Longest it may take, e.g. 10 minutes.
    pub limit: Duration,
}

/// How a process ended.
pub(super) struct Ended {
    /// Its exit status; None: its time was up and it was stopped.
    pub status: Option<ExitStatus>,
    /// The time it had, e.g. 10 minutes.
    pub limit: Duration,
    /// The last lines it printed, e.g. "cp: no such file".
    pub tail: String,
}

impl Ended {
    /// Why it did not end well; None when it exited with 0.
    /// Example: exit 3 -> "exit status: 3：\n<tail>"; over its limit -> "超过 10 分钟没有结束：\n<tail>".
    pub fn why(&self) -> Option<String> {
        let what = match self.status {
            Some(status) if status.success() => return None,
            Some(status) => status.to_string(),
            None => match self.limit.as_secs() {
                secs if secs % 60 == 0 => format!("超过 {} 分钟没有结束", secs / 60),
                secs => format!("超过 {secs} 秒没有结束"),
            },
        };
        Some(match self.tail.is_empty() {
            true => what,
            false => format!("{what}：\n{}", self.tail),
        })
    }
}

/// Start of the name of a run's directory in the temporary folder; the PID of its gsdv follows.
const ROOM: &str = "gsdv-verify-";

/// Delete the directories of runs whose gsdv was killed before it could.
/// Example: /tmp/gsdv-verify-812-9c1f… and no process 812 -> gone.
#[cfg(unix)]
pub async fn sweep_rooms() {
    let Ok(mut entries) = tokio::fs::read_dir(std::env::temp_dir()).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name();
        let pid = name
            .to_str()
            .and_then(|name| name.strip_prefix(ROOM)?.split_once('-')?.0.parse().ok());
        if pid.is_some_and(|pid| !crate::hook::pid_is_alive(pid)) {
            let _ = tokio::fs::remove_dir_all(entry.path()).await;
        }
    }
}

/// Nothing tells a dead PID off Unix, so nothing is deleted.
#[cfg(not(unix))]
pub async fn sweep_rooms() {}

/// Where the processes of one run live: what they share, and what goes away with the run.
pub(super) struct Room<'a> {
    /// The run.
    ask: &'a Ask,
    /// Holds the `$TMPDIR` of each process, e.g. /tmp/gsdv-verify-812-9c1f….
    tmp: PathBuf,
    /// How many were started; names their directories below `tmp`.
    started: u32,
}

impl<'a> Room<'a> {
    /// Get ready to run processes for `ask`; nothing is created yet.
    pub fn open(ask: &'a Ask) -> Self {
        let pid = std::process::id();
        let name = format!("{ROOM}{pid}-{:08x}", rand::random::<u32>());
        Self {
            ask,
            tmp: std::env::temp_dir().join(name),
            started: 0,
        }
    }

    /// Run one process in the code root until it ends or its time is up; `heard` gets every line of
    /// its output. What it leaves running goes on until [`Room::close`]: a deployment may start a
    /// server here. Err: it could not be started, or `kept` ended and it was stopped.
    /// Example: `echo hi; exit 3` -> heard "hi", status 3, tail "hi".
    pub async fn run(
        &mut self,
        job: Job,
        heard: &mut (dyn FnMut(&str) + Send),
        kept: &mut Kept,
    ) -> Result<Ended, String> {
        if kept.has_changed().is_err() {
            return Err(STOPPED.into());
        }
        let limit = std::env::var(LIMIT_ENV)
            .ok()
            .and_then(|value| value.parse().ok())
            .filter(|secs| *secs > 0)
            .map_or(job.limit, Duration::from_secs);
        let log = match &job.log {
            Some(path) => Some(
                tokio::fs::File::create(path)
                    .await
                    .map_err(|error| format!("{}: {error}", path.display()))?,
            ),
            None => None,
        };
        let mut child = self
            .start(&job)
            .await
            .map_err(|error| format!("cannot start {:?}: {error}", job.words))?;
        let group = child.id();
        let (sender, mut lines) = unbounded_channel();
        if let Some(output) = child.stdout.take() {
            crate::task::spawn(pump(output, log, sender));
        }
        let mut tail = VecDeque::with_capacity(TAIL_LINES);
        let mut hear = |line: String| {
            heard(&line);
            if tail.len() == TAIL_LINES {
                tail.pop_front();
            }
            tail.push_back(line.chars().take(TAIL_WIDTH).collect::<String>());
        };
        let up = sleep(limit);
        tokio::pin!(up);
        // Ok: it exited by itself. Err: it has to be stopped, and whether its time was up.
        let ended = loop {
            tokio::select! {
                Some(line) = lines.recv() => hear(line),
                status = child.wait() => break Ok(status),
                () = &mut up => break Err(true),
                Err(_) = kept.changed() => break Err(false),
            }
        };
        if ended.is_err() {
            signal_group(group, Stop::Term);
            let until = Instant::now() + GRACE;
            while Instant::now() < until {
                // Reaped here: a dead leader would keep its group.
                let _ = child.try_wait();
                if !group_lives(group) {
                    break;
                }
                tokio::select! {
                    Some(line) = lines.recv() => hear(line),
                    () = sleep(GRACE_POLL) => {}
                }
            }
            signal_group(group, Stop::Kill);
            let _ = child.kill().await;
        }
        let until = Instant::now() + REST;
        while let Ok(Some(line)) = timeout_at(until, lines.recv()).await {
            hear(line);
        }
        let status = match ended {
            Ok(status) => Some(status.map_err(|error| error.to_string())?),
            Err(true) => None,
            Err(false) => return Err(STOPPED.into()),
        };
        Ok(Ended {
            status,
            limit,
            tail: Vec::from(tail).join("\n"),
        })
    }

    /// Start `job`: stdout and stderr in one pipe, so their lines keep their order; the variables
    /// that make a process an agent of gsdv removed.
    async fn start(&mut self, job: &Job) -> std::io::Result<tokio::process::Child> {
        self.started += 1;
        let tmp = self.tmp.join(self.started.to_string());
        tokio::fs::create_dir_all(&tmp).await?;
        let mut command = tokio::process::Command::new("sh");
        crate::own_session::own_session(&mut command)
            .args(["-c", "exec 2>&1; exec \"$@\"", "sh"])
            .args(&job.words)
            .current_dir(&self.ask.dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        for (key, _) in std::env::vars_os() {
            if key.to_str().is_some_and(|key| {
                key.starts_with("GSDV_") || key.starts_with("NMK_") || key.starts_with("CODEX_")
            }) {
                command.env_remove(key);
            }
        }
        let (machine, peers) = self.ask.machines();
        command
            .env("MACHINE", machine)
            .env("PEERS", peers)
            .env("HOLDER", &self.ask.holder)
            .env("WORKSPACE", &self.ask.workspace)
            .env("OUT", &self.ask.out)
            .env("TMPDIR", &tmp)
            .env(nmk_procs::MARKER_ENV, &self.ask.marker)
            .envs(job.env.iter().map(|(key, value)| (key, value)))
            .spawn()
    }

    /// End everything the run left behind: processes, also detached ones, and their `$TMPDIR`s.
    pub async fn close(self) {
        nmk_procs::stop_marked(vec![self.ask.marker.clone()], Vec::new()).await;
        let _ = tokio::fs::remove_dir_all(&self.tmp).await;
    }
}

/// Read a process's output to its end: each line into `log`, then to `sender`, without its line
/// break. It goes on when nobody listens any more, so a server left running never writes into a
/// closed pipe. Example: "a\nb" -> "a", "b".
async fn pump(
    output: impl AsyncRead + Unpin + Send,
    log: Option<tokio::fs::File>,
    sender: UnboundedSender<String>,
) {
    let mut reader = BufReader::new(output);
    let mut log = log.map(BufWriter::new);
    let mut bytes = Vec::new();
    while matches!(reader.read_until(b'\n', &mut bytes).await, Ok(read) if read > 0) {
        if let Some(log) = &mut log {
            let _ = log.write_all(&bytes).await;
            // Nothing more came with it: show it to whoever reads the log now.
            if reader.buffer().is_empty() {
                let _ = log.flush().await;
            }
        }
        let text = String::from_utf8_lossy(&bytes);
        let _ = sender.send(text.trim_end_matches(['\r', '\n']).to_owned());
        bytes.clear();
    }
    if let Some(log) = &mut log {
        let _ = log.flush().await;
    }
}

/// How a process group is stopped.
#[derive(Clone, Copy)]
enum Stop {
    /// Asked to clean up and end.
    Term,
    /// Ended at once.
    Kill,
}

/// Signal the process group `leader` leads, if it still has processes.
/// Example: (Some(812), Term) -> the script and the curl it waits for get SIGTERM.
#[cfg(unix)]
fn signal_group(leader: Option<u32>, stop: Stop) {
    let number = match stop {
        Stop::Term => libc::SIGTERM,
        Stop::Kill => libc::SIGKILL,
    };
    if let Some(leader) = leader {
        // SAFETY: kill(2) only takes integers; a group that is gone yields ESRCH.
        unsafe {
            libc::kill(-(leader as i32), number);
        }
    }
}

/// Whether the process group `leader` led still has processes. Example: all ended -> false.
#[cfg(unix)]
fn group_lives(leader: Option<u32>) -> bool {
    // SAFETY: signal 0 only checks; kill(2) takes integers.
    leader.is_some_and(|leader| unsafe { libc::kill(-(leader as i32), 0) == 0 })
}

/// No process groups off Unix: the process itself is killed by its caller.
#[cfg(not(unix))]
fn signal_group(_leader: Option<u32>, _stop: Stop) {}

/// Nothing was asked to end off Unix, so nothing is waited for.
#[cfg(not(unix))]
fn group_lives(_leader: Option<u32>) -> bool {
    false
}
