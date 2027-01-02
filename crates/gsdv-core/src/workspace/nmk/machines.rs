//! The machines of a workspace for the tab 「机器」: its standard `lease-list`, run in the background about
//! every second while someone looks at the tab and never two at once. Who shows the tab says so with
//! [`WorkspaceRuntime::nmk_look_at_machines`] each time it paints or is asked by a browser; when nobody
//! did since the last answer, nothing runs any more.
use super::*;
use crate::lease_cli::{Command, Request};
use crate::nmk_machines::Machines;
use crate::workspace_env::Source;
use std::time::{Duration, Instant};

/// From the start of one `lease-list` to the next.
const EVERY: Duration = Duration::from_secs(1);

/// The longest a `lease-list` may take.
const LIMIT: Duration = Duration::from_secs(10);

/// The looks at one workspace's machines (runtime state).
#[derive(Default)]
pub struct MachineWatch {
    /// What the last one found.
    found: Arc<Machines>,
    /// One runs, or the next one is set for its time.
    going: bool,
    /// When the last one started.
    started: Option<Instant>,
    /// Somebody looked at the tab since the last answer.
    wanted: bool,
}

/// What the background says of a workspace's machines.
pub enum MachineEvent {
    /// A second is over since the last look started.
    Due,
    /// A look ended.
    Read(Machines),
}

impl WorkspaceRuntime {
    /// The tab 「机器」 of the workspace at `path` shows: what is known, and it is kept fresh until the tab
    /// is left. Example: the tab opens -> Waiting, then the machines, read again each second.
    pub fn nmk_look_at_machines(&mut self, path: &Path) -> Arc<Machines> {
        let Some(watch) = self.nmk_view_mut(path).map(|view| &mut view.machines) else {
            return Arc::default();
        };
        watch.wanted = true;
        let found = watch.found.clone();
        self.nmk_next_look(path);
        found
    }

    /// Set the next look for its time unless one is under way. Example: the last one started 0.3 s ago ->
    /// `Due` in 0.7 s; 20 minutes ago -> at once.
    fn nmk_next_look(&mut self, path: &Path) {
        let Some(watch) = self.nmk_view_mut(path).map(|view| &mut view.machines) else {
            return;
        };
        if watch.going {
            return;
        }
        watch.going = true;
        let wait = watch
            .started
            .map_or(Duration::ZERO, |at| EVERY.saturating_sub(at.elapsed()));
        let (tx, path) = (self.app_event_tx.clone(), path.to_owned());
        crate::task::spawn_on(&self.background_runtime, async move {
            tokio::time::sleep(wait).await;
            (tx)(RuntimeEvent::Machines(path, MachineEvent::Due));
        });
    }

    /// Go on with the looks. Example: Due while the tab shows -> `lease-list` runs; Due after it was left
    /// -> nothing; Read -> the tab shows it, which asks for the next.
    pub(super) fn nmk_machines(&mut self, path: &Path, event: MachineEvent) {
        let Some(watch) = self.nmk_view_mut(path).map(|view| &mut view.machines) else {
            return;
        };
        match event {
            MachineEvent::Due if !watch.wanted => watch.going = false,
            MachineEvent::Due => {
                watch.started = Some(Instant::now());
                let (tx, path) = (self.app_event_tx.clone(), path.to_owned());
                crate::task::spawn_on(&self.background_runtime, async move {
                    let found = match look(&path, &tx).await {
                        Ok(found) => found,
                        Err(why) => Machines::Failed { why },
                    };
                    (tx)(RuntimeEvent::Machines(path, MachineEvent::Read(found)));
                });
            }
            MachineEvent::Read(mut found) => {
                self.nmk_queue_show(path, &mut found);
                let Some(watch) = self.nmk_view_mut(path).map(|view| &mut view.machines) else {
                    return;
                };
                watch.going = false;
                // Only a tab that still shows is painted, and says again that it wants to know.
                watch.wanted = false;
                if *watch.found != found {
                    watch.found = Arc::new(found);
                }
                self.mark_render_dirty();
            }
        }
    }
}

/// Run the `lease-list` the workspace at `path` chose. Example: its own Makefile -> `make -s lease-list`;
/// gsdv's lease set -> what `gsdv lease list` answers; tests on this computer only -> Local.
async fn look(path: &Path, tx: &EventSink) -> Result<Machines, String> {
    let root = path.to_owned();
    let source = crate::task::spawn_blocking(move || crate::workspace_env::source(&root)).await;
    let source = source.map_err(|error| error.to_string())?;
    let text = match source.map_err(|error| error.to_string())? {
        Source::Local => return Ok(Machines::Local),
        Source::Unsettled => return Ok(Machines::Unsettled),
        Source::Gsdv => {
            let (reply, answer) = tokio::sync::oneshot::channel();
            let request = Request {
                workspace: path.to_owned(),
                command: Command::List,
            };
            let request = lease::LeaseEvent::Request(request, reply);
            (tx)(RuntimeEvent::Lease(Box::new(request)));
            let answer = answer.await.map_err(|error| error.to_string())?;
            answer?.to_string()
        }
        Source::Own => own_list(path).await?,
    };
    let workspace = path.file_name().unwrap_or_default().to_string_lossy();
    let machines = crate::nmk_machines::read(&text, &workspace);
    let machines = machines.map_err(|why| format!("make lease-list: {why}"))?;
    Ok(Machines::Listed {
        machines,
        queue: Vec::new(),
        stopped: false,
    })
}

/// What the workspace's own `make lease-list` prints; with everything it started it ends after
/// [`LIMIT`]. Example: no such target -> Err("make lease-list: make: *** No rule to make target …").
async fn own_list(path: &Path) -> Result<String, String> {
    let mut make = tokio::process::Command::new("make");
    crate::own_session::own_session(&mut make)
        .args(["-s", "lease-list"])
        .current_dir(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let said = |text: &str| format!("make lease-list: {text}");
    let child = make.spawn().map_err(|error| said(&error.to_string()))?;
    let group = child.id();
    let output = child.wait_with_output();
    tokio::pin!(output);
    let Ok(output) = tokio::time::timeout(LIMIT, &mut output).await else {
        #[cfg(unix)]
        if let Some(group) = group {
            // SAFETY: kill has no preconditions; the child leads the group it began, and its ID is still
            // taken: the wait for it has not ended.
            unsafe { libc::kill(-(group as i32), libc::SIGKILL) };
        }
        return Err(said(&format!("no answer in {} s", LIMIT.as_secs())));
    };
    let output = output.map_err(|error| said(&error.to_string()))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let errors = String::from_utf8_lossy(&output.stderr);
    let first = errors.lines().find(|line| !line.trim().is_empty());
    Err(said(first.unwrap_or("failed without a word").trim()))
}
