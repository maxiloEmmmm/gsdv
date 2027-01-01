//! `gsdv lease` in the runtime: each open workspace's slot owns its lease state
//! ([`crate::lease::Leases`]) in memory, loaded from `.gsdv/leases.json` by the first request.
//! A request reads machines.json off the drain, the drain applies it, and a change goes to the
//! workspace's one writer task, which saves the snapshots in order and only then replies.
use super::*;
use crate::lease::{Leases, Machines};
use crate::lease_cli::{Command, Reply, Request};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

/// Lease state of one open workspace (runtime; the file is its durable copy).
#[derive(Default)]
pub struct LeaseSlot {
    /// The leases; None until the first request loaded `.gsdv/leases.json`.
    state: Option<Leases>,
    /// The workspace's writer task, started by the first change.
    writer: Option<mpsc::UnboundedSender<Save>>,
}

/// One snapshot to save, then the reply to send.
struct Save {
    /// The leases after the change.
    leases: Leases,
    /// The command's reply once saved.
    value: Value,
    /// The waiting caller.
    reply: oneshot::Sender<Reply>,
}

/// Lease work addressed to the runtime.
pub enum LeaseEvent {
    /// A `gsdv lease` call arrived on the socket.
    Request(Request, oneshot::Sender<Reply>),
    /// The files a request needs were read off the drain.
    Read(Box<LeaseRead>),
}

/// What the background read of one request found.
pub struct LeaseRead {
    /// The request.
    request: Request,
    /// The registered machines, or why machines.json is unreadable.
    machines: Result<Machines, String>,
    /// The saved leases, read only while the slot had none.
    stored: Option<Result<Leases, String>>,
    /// The waiting caller.
    reply: oneshot::Sender<Reply>,
}

impl WorkspaceRuntime {
    /// Handle lease work. Example: acquire lab1 -> read machines.json, then take it and save.
    pub(super) fn nmk_lease(&mut self, event: LeaseEvent) {
        match event {
            // setup writes the gate's files: its job task owns them.
            LeaseEvent::Request(
                Request {
                    workspace,
                    command: Command::Setup { choice },
                },
                reply,
            ) => {
                let record = move |root: &Path| crate::workspace_env::setup(root, choice);
                self.workspace_env_setup(&workspace, record, reply);
            }
            LeaseEvent::Request(
                Request {
                    workspace,
                    command: Command::VerifySetup,
                },
                reply,
            ) => self.workspace_env_setup(&workspace, crate::workspace_env::setup_verify, reply),
            LeaseEvent::Request(request, reply) => self.lease_read(request, reply),
            LeaseEvent::Read(read) => self.lease_apply(*read),
        }
    }

    /// Read machines.json (and leases.json before the first load) in the background.
    /// Example: a workspace not open in this gsdv -> Err at once.
    fn lease_read(&mut self, request: Request, reply: oneshot::Sender<Reply>) {
        let Some(index) = self.slot_index_by_path(&request.workspace) else {
            let _ = reply.send(Err(format!(
                "{} is not open in this gsdv",
                request.workspace.display()
            )));
            return;
        };
        let load = self.slots[index].leases.state.is_none();
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let workspace = request.workspace.clone();
            let read = crate::task::spawn_blocking(move || {
                let machines = crate::lease::read_machines(&workspace);
                let stored = load.then(|| crate::lease::load(&workspace));
                (machines, stored)
            })
            .await;
            match read {
                Ok((machines, stored)) => {
                    (tx)(RuntimeEvent::Lease(Box::new(LeaseEvent::Read(Box::new(
                        LeaseRead {
                            request,
                            machines,
                            stored,
                            reply,
                        },
                    )))));
                }
                Err(error) => {
                    let _ = reply.send(Err(format!("read lease files: {error}")));
                }
            }
        });
    }

    /// Apply a request to the slot's leases; a change is saved before the reply.
    /// Example: release by someone else -> Err, nothing saved.
    fn lease_apply(&mut self, read: LeaseRead) {
        let LeaseRead {
            request,
            machines,
            stored,
            reply,
        } = read;
        let Some(index) = self.slot_index_by_path(&request.workspace) else {
            let _ = reply.send(Err("workspace closed before completion".into()));
            return;
        };
        let slot = &mut self.slots[index].leases;
        if slot.state.is_none() {
            match stored {
                Some(Ok(leases)) => slot.state = Some(leases),
                Some(Err(error)) => {
                    let _ = reply.send(Err(error));
                    return;
                }
                // Another request was reading at the same time; it installs them.
                None => {}
            }
        }
        let Some(state) = slot.state.as_mut() else {
            let _ = reply.send(Err("leases are still loading; try again".into()));
            return;
        };
        let machines = match machines {
            Ok(machines) => machines,
            Err(error) => {
                let _ = reply.send(Err(error));
                return;
            }
        };
        let outcome = match request.command {
            Command::List => Ok((state.list(&machines), false)),
            Command::Acquire {
                machine,
                claims,
                info,
            } => state.acquire(&machines, &machine, claims, info),
            Command::Take {
                machine,
                from,
                resources,
                info,
            } => state.take(&machines, &machine, &from, resources, info),
            Command::Release {
                machine,
                holder,
                resources,
            } => state.release(&machine, &holder, resources),
            // Routed to the gate's job task before any read.
            Command::Setup { .. } | Command::VerifySetup => {
                Err("setup is not a lease operation".into())
            }
        };
        match outcome {
            Ok((value, true)) => {
                let save = Save {
                    leases: state.clone(),
                    value,
                    reply,
                };
                let writer = slot.writer.get_or_insert_with(|| {
                    spawn_writer(&self.background_runtime, request.workspace.clone())
                });
                if let Err(mpsc::error::SendError(save)) = writer.send(save) {
                    let _ = save.reply.send(Err("lease writer stopped".into()));
                }
            }
            Ok((value, false)) => {
                let _ = reply.send(Ok(value));
            }
            Err(error) => {
                let _ = reply.send(Err(error));
            }
        }
    }
}

/// Start the writer task of a workspace: it saves each snapshot in order, then replies.
/// Example: two acquires in a row -> two saves, the second file has both leases.
fn spawn_writer(
    runtime: &Arc<tokio::runtime::Runtime>,
    workspace: PathBuf,
) -> mpsc::UnboundedSender<Save> {
    let (sender, mut receiver) = mpsc::unbounded_channel::<Save>();
    crate::task::spawn_on(runtime, async move {
        while let Some(save) = receiver.recv().await {
            let dir = workspace.clone();
            let leases = save.leases;
            let saved = crate::task::spawn_blocking(move || crate::lease::save(&dir, &leases))
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result.map_err(|error| error.to_string()));
            let reply = match saved {
                Ok(()) => Ok(save.value),
                Err(error) => Err(format!(
                    "lease recorded, but saving {} failed: {error}",
                    crate::lease::LEASES_FILE
                )),
            };
            let _ = save.reply.send(reply);
        }
    });
    sender
}
