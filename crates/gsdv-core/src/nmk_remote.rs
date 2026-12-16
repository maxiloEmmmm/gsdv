//! Read-only view of a target branch's remote (O-64, G12=b): `git fetch` the branch's upstream
//! (else `origin`) into its remote-tracking ref and count how far the local branch is behind.
//! gsdv never pushes and never moves a local branch: K branches are still cut from the local
//! target branch, so a squash holds only the change (the user's own pull brings the remote's
//! commits). It only shows the user that a pull is due. The fetch runs as the user's own git
//! (their credential helpers, `insteadOf` and ssh settings), never prompting: a failure
//! (offline, authentication) degrades to showing nothing. A remote that does not have the
//! branch yet (the user has not pushed it) is a normal state of its own, not a failure.
use crate::nmk_git::{git, git_exit};
use std::path::Path;
use std::time::Duration;
use tokio::process::Command;

/// Longest a fetch may take before gsdv gives up on it, e.g. a hung network.
const FETCH_TIMEOUT: Duration = Duration::from_secs(60);

/// Remote used when the branch has no upstream.
const DEFAULT_REMOTE: &str = "origin";

/// Inherited variables that would point the user's git at another repository or index.
const REPO_ENV: [&str; 5] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_COMMON_DIR",
];

/// What a fetch of a target branch's remote came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetched {
    /// The repository has neither an upstream for the branch nor an `origin`: nothing to compare.
    NoRemote,
    /// The remote answered but has no such branch (a local-only branch the user has not pushed
    /// yet): nothing to compare, not a failure. Holds the ref looked for, e.g. "origin/dev".
    NoBranch(String),
    /// The fetch or the comparison failed (offline, authentication): the reason, journaled only.
    Failed(String),
    /// The local branch compared with the freshly fetched remote-tracking ref.
    Compared(RemoteStatus),
}

/// The local target branch against its remote after a fetch.
/// Example: {tracking: "origin/main", behind: 3, ahead: 2, remote_head: "1ac6326…"}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteStatus {
    /// The remote-tracking ref compared with, e.g. "origin/main".
    pub tracking: String,
    /// Commits the remote has that the local branch does not, e.g. 3.
    pub behind: u64,
    /// Commits the local branch has that the remote does not (NMK's and the user's unpushed work).
    pub ahead: u64,
    /// The remote branch head, e.g. "1ac6326…".
    pub remote_head: String,
}

impl RemoteStatus {
    /// The hint shown while the local branch is behind; None when it is not.
    /// Example: ("main", behind 3 of origin/main) -> "本地 main 落后 origin/main 3 个提交，请先 pull（建议 `git pull --no-rebase`）".
    pub fn hint(&self, branch: &str) -> Option<String> {
        (self.behind > 0).then(|| {
            format!(
                "本地 {branch} 落后 {} {} 个提交，请先 pull（建议 `git pull --no-rebase`）",
                self.tracking, self.behind
            )
        })
    }
}

/// The remote and its branch the local `branch` follows: its upstream, else `origin`'s branch of
/// the same name; None without either. Example: ("main" tracking origin/main) -> ("origin", "main").
async fn upstream(repo: &Path, branch: &str) -> Option<(String, String)> {
    let remote_key = format!("branch.{branch}.remote");
    let merge_key = format!("branch.{branch}.merge");
    let configured = git(repo, &["config", "--get", &remote_key], &[])
        .await
        .ok()
        .filter(|remote| !remote.is_empty() && remote != ".");
    if let Some(remote) = configured {
        let merge = git(repo, &["config", "--get", &merge_key], &[])
            .await
            .ok()
            .and_then(|merge| {
                merge
                    .strip_prefix(crate::nmk_trunk::HEADS)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| branch.to_owned());
        return Some((remote, merge));
    }
    let remotes = git(repo, &["remote"], &[]).await.ok()?;
    remotes
        .lines()
        .any(|name| name == DEFAULT_REMOTE)
        .then(|| (DEFAULT_REMOTE.to_owned(), branch.to_owned()))
}

/// The user's own git in `repo`, without prompts and without inherited repository variables.
/// Example: user_git(/w/a) -> `git -C /w/a` with GIT_TERMINAL_PROMPT=0.
async fn user_git(repo: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(repo)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C");
    for key in REPO_ENV {
        command.env_remove(key);
    }
    // ssh must not ask for a passphrase on the terminal gsdv draws on; the user's own ssh
    // command (environment or core.sshCommand) is kept as it is.
    let own_ssh = std::env::var_os("GIT_SSH_COMMAND").is_some()
        || std::env::var_os("GIT_SSH").is_some()
        || Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["config", "--get", "core.sshCommand"])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
            .is_ok_and(|out| out.status.success() && !out.stdout.trim_ascii().is_empty());
    if !own_ssh {
        command.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    command
}

/// Whether `remote` answers but has no branch `merged`, asked after a failed fetch with
/// `git ls-remote --exit-code` (exit code 2 = no matching ref, documented); an unreachable
/// remote or any other failure is false, so it stays a fetch failure.
/// Example: (delta, "origin", "dev") with dev never pushed -> true; offline -> false.
async fn remote_lacks(repo: &Path, remote: &str, merged: &str) -> bool {
    let head = format!("{}{merged}", crate::nmk_trunk::HEADS);
    let mut command = user_git(repo).await;
    command
        .args(["ls-remote", "--exit-code", remote, head.as_str()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    matches!(
        tokio::time::timeout(FETCH_TIMEOUT, command.status()).await,
        Ok(Ok(status)) if status.code() == Some(2)
    )
}

/// Fetch the remote of `branch` into its remote-tracking ref and compare the local branch with
/// it. Read-only for the user's work: no push, no local branch moves, no FETCH_HEAD written.
/// Example: (orbit-api, "main") after a teammate pushed 1ac6326 -> Compared{behind: 1, …};
/// (orbit-api, "dev") never pushed -> NoBranch("origin/dev").
pub async fn fetch(repo: &Path, branch: &str) -> Fetched {
    let Some((remote, merged)) = upstream(repo, branch).await else {
        return Fetched::NoRemote;
    };
    let tracking = format!("refs/remotes/{remote}/{merged}");
    let refspec = format!("+{}{merged}:{tracking}", crate::nmk_trunk::HEADS);
    let mut command = user_git(repo).await;
    command.args([
        "fetch",
        "--quiet",
        "--no-tags",
        "--no-recurse-submodules",
        "--no-write-fetch-head",
        remote.as_str(),
        refspec.as_str(),
    ]);
    let output = match tokio::time::timeout(FETCH_TIMEOUT, command.output()).await {
        Err(_) => {
            return Fetched::Failed(format!(
                "git fetch {remote} timed out after {} s",
                FETCH_TIMEOUT.as_secs()
            ));
        }
        Ok(Err(error)) => return Fetched::Failed(format!("git fetch {remote}: {error}")),
        Ok(Ok(output)) => output,
    };
    if !output.status.success() {
        if remote_lacks(repo, &remote, &merged).await {
            return Fetched::NoBranch(format!("{remote}/{merged}"));
        }
        let reason = String::from_utf8_lossy(&output.stderr);
        let reason = reason.lines().next().unwrap_or_default().trim();
        return Fetched::Failed(format!("git fetch {remote}: {reason}"));
    }
    let local = format!("{}{branch}", crate::nmk_trunk::HEADS);
    let range = format!("{local}...{tracking}");
    let counted = git_exit(
        repo,
        &["rev-list", "--left-right", "--count", range.as_str()],
        &[],
    )
    .await;
    let remote_head = git(
        repo,
        &["rev-parse", "--verify", "-q", tracking.as_str()],
        &[],
    )
    .await;
    match (counted, remote_head) {
        (Ok((true, out, _)), Ok(remote_head)) => {
            let mut counts = out
                .split_whitespace()
                .map(|n| n.parse::<u64>().unwrap_or(0));
            let ahead = counts.next().unwrap_or(0);
            let behind = counts.next().unwrap_or(0);
            Fetched::Compared(RemoteStatus {
                tracking: format!("{remote}/{merged}"),
                behind,
                ahead,
                remote_head,
            })
        }
        (Ok((false, _, err)), _) => Fetched::Failed(format!("git rev-list {range}: {err}")),
        (Err(error), _) | (_, Err(error)) => Fetched::Failed(format!("{error:#}")),
    }
}
