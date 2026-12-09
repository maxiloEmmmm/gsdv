//! Run Suite recipes and own their lease processes until cleanup completes.
use crate::{nmk_procs, nmk_qa, nmk_socket::Progress};
use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};

/// Makefile target that grants a project lease; a grant racing cancellation is still released.
const LEASE_ACQUIRE: &str = "lease-acquire";

/// One isolated checkout and its recipe execution context, e.g. probe c4 in slot r1.
pub(super) struct Make<'a> {
    /// Candidate checkout containing the Makefile.
    pub(super) cwd: &'a Path,
    /// Evidence directory for this attempt.
    pub(super) evidence: &'a Path,
    /// Prefix identifying children owned by this attempt.
    pub(super) marker: &'a str,
    /// Optional observer for this invocation.
    pub(super) progress: &'a Progress,
}

/// Project lease and its heartbeating process.
pub(super) struct Lease {
    /// Resource selector, e.g. desktop.
    resource: String,
    /// Project-issued lease ID.
    pub(super) id: String,
    /// The Makefile's lease-hold process.
    hold: Option<Child>,
}

impl Make<'_> {
    /// Run one target, e.g. qa-run streams stderr and saves both logs under its suite name.
    pub(super) async fn run(
        &self,
        target: &str,
        env: &[(&str, &str)],
        suite: Option<&str>,
    ) -> Result<Output> {
        let timeout = std::env::var("GSDV_NMK_RUN_TIMEOUT_SECS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|max| *max > 0)
            .unwrap_or(600);
        let invocation = format!("{}/{:032x}", self.marker, rand::random::<u128>());
        let mut command = self.command(target, &invocation, env);
        let label = suite.unwrap_or(target);
        self.progress
            .send(format!("Running {label} (make {target})\n").as_bytes());
        let mut stderr_log = None;
        if let Some(name) = suite {
            let stdout =
                tokio::fs::File::create(self.evidence.join(format!("{name}.stdout.log"))).await?;
            command.stdout(stdout.into_std().await);
            stderr_log = Some(
                tokio::fs::File::create(self.evidence.join(format!("{name}.stderr.log"))).await?,
            );
        } else {
            command.stdout(Stdio::piped());
        }
        if self.progress.is_cancelled() {
            bail!("Suite probe cancelled");
        }
        let mut child = command
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("start {target}"))?;
        let mut stderr = child.stderr.take().context("missing recipe stderr")?;
        let drain = async {
            let mut captured = Vec::new();
            let mut buf = [0; 8192];
            loop {
                let count = stderr.read(&mut buf).await?;
                if count == 0 {
                    break;
                }
                if let Some(log) = &mut stderr_log {
                    log.write_all(&buf[..count]).await?;
                } else {
                    captured.extend_from_slice(&buf[..count]);
                }
                self.progress.send(&buf[..count]);
            }
            if let Some(log) = &mut stderr_log {
                log.flush().await?;
            }
            Ok::<_, std::io::Error>(captured)
        };
        let complete = async { tokio::try_join!(child.wait_with_output(), drain) };
        tokio::pin!(complete);
        let interrupted = tokio::select! {
            biased;
            result = &mut complete => {
                match result {
                    Ok((mut output, captured)) => {
                        output.stderr = captured;
                        return Ok(output);
                    }
                    Err(error) => {
                        nmk_procs::stop_marked(vec![invocation], Vec::new()).await;
                        return Err(error.into());
                    }
                }
            }
            _ = self.progress.cancelled() => "cancelled",
            _ = tokio::time::sleep(Duration::from_secs(timeout)) => "timed out",
        };
        // Keep draining diagnostics during termination. A concurrently granted lease must reach release().
        let stop = nmk_procs::stop_marked(vec![invocation], Vec::new());
        let drain = tokio::time::timeout(Duration::from_secs(5), complete);
        let (_, remaining) = tokio::join!(stop, drain);
        if target == LEASE_ACQUIRE
            && let Ok(Ok((mut output, stderr))) = remaining
            && output.status.success()
        {
            output.stderr = stderr;
            return Ok(output);
        }
        bail!("{target} {interrupted}")
    }

    /// Build a clean local invocation: inherited `QA_*` and make flags are cleared, e.g. a stray QA_OUTPUT_DIR.
    fn command(&self, target: &str, marker: &str, env: &[(&str, &str)]) -> Command {
        let mut command = Command::new("make");
        command
            .args(["-s", "--no-print-directory", target])
            .current_dir(self.cwd)
            .env(nmk_procs::MARKER_ENV, marker)
            .kill_on_drop(true);
        for (key, _) in std::env::vars_os() {
            if key.to_str().is_some_and(|key| key.starts_with("QA_")) {
                command.env_remove(key);
            }
        }
        command
            .env_remove("NOWAIT")
            .env_remove("MAKEFLAGS")
            .env_remove("MFLAGS");
        command
            .env("QA_PROFILE", "0")
            .env("QA_OUTPUT_DIR", self.evidence)
            .envs(env.iter().copied());
        command
    }

    /// Acquire one named resource and register it for release even if the heartbeat cannot start.
    pub(super) async fn acquire(&self, resource: &str, leases: &mut Vec<Lease>) -> Result<()> {
        self.progress
            .send(format!("Acquiring lease for {resource}\n").as_bytes());
        let output = self.run(LEASE_ACQUIRE, &[("KIND", resource)], None).await?;
        if !output.status.success() {
            bail!(
                "lease-acquire {resource} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        let reply: serde_json::Value = nmk_qa::decode(&output.stdout, LEASE_ACQUIRE)?;
        let id = reply
            .get("lease_id")
            .and_then(serde_json::Value::as_str)
            .filter(|id| nmk_qa::safe_segment(id))
            .context("lease-acquire returned no valid lease ID")?
            .to_owned();
        leases.push(Lease {
            resource: resource.to_owned(),
            id,
            hold: None,
        });
        let lease = leases.last_mut().expect("just acquired");
        let owner = std::process::id().to_string();
        let mut heartbeat = self.command(
            "lease-hold",
            self.marker,
            &[("KIND", resource), ("LEASE", &lease.id), ("OWNER", &owner)],
        );
        // A Makefile can launch a nested provider. Own both processes until lease-release.
        #[cfg(unix)]
        heartbeat.process_group(0);
        lease.hold = Some(
            heartbeat
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?,
        );
        Ok(())
    }

    /// Stop every heartbeat and release slots in reverse order, even if one release fails.
    pub(super) async fn release(&self, leases: Vec<Lease>) -> Result<()> {
        let unattended = Progress::default();
        let cleanup = Make {
            progress: &unattended,
            ..*self
        };
        let mut result = Ok(());
        for mut lease in leases.into_iter().rev() {
            if let Some(mut hold) = lease.hold.take() {
                match hold.try_wait() {
                    Ok(None) => {
                        #[cfg(unix)]
                        if let Some(pid) = hold.id() {
                            // SAFETY: the unreaped child leads the private heartbeat group.
                            unsafe { libc::killpg(pid as i32, libc::SIGKILL) };
                        }
                    }
                    Ok(Some(_)) => {
                        result = Err(anyhow::anyhow!("lost {} lease during QA", lease.resource))
                    }
                    Err(error) => result = Err(error.into()),
                }
                let _ = hold.kill().await;
            }
            let released = cleanup
                .run(
                    "lease-release",
                    &[("KIND", &lease.resource), ("LEASE", &lease.id)],
                    None,
                )
                .await;
            match released {
                Ok(output) if output.status.success() => {}
                Ok(_) => result = Err(anyhow::anyhow!("lease-release {} failed", lease.resource)),
                Err(error) => result = Err(error),
            }
        }
        result
    }
}
