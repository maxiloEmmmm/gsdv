//! Read-only look at a target branch's remote: `git fetch` the branch's upstream (else `origin`)
//! into its remote-tracking ref when asked, and count how far the local branch is behind. gsdv
//! never pushes and never moves a local branch: a pull is the user's, gsdv only shows that one is
//! due. The fetch runs as the user's own git (their credential helpers, `insteadOf` and ssh
//! settings), never prompting; when it fails (offline, authentication, a branch never pushed) the
//! refs already there decide, and without a remote-tracking ref nothing is shown.
use crate::nmk_git::git;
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

/// The local target branch against its remote-tracking ref.
/// Example: {tracking: "origin/main", behind: 3}.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RemoteStatus {
    /// The remote-tracking ref compared with, e.g. "origin/main".
    pub tracking: String,
    /// Commits the remote has that the local branch does not, e.g. 3.
    pub behind: u64,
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
    // The user's own ssh command or a credential helper may ask on the terminal: it finds none.
    crate::own_session::own_session(&mut command)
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

/// Fetch `merged` of `remote` into its remote-tracking ref `tracking`; Err says why not. No
/// push, no local branch moves, no FETCH_HEAD, no maintenance of the user's repository. Example:
/// (/w, "origin", "main", "refs/remotes/origin/main") after a teammate pushed -> that ref moves.
async fn fetch(repo: &Path, remote: &str, merged: &str, tracking: &str) -> Result<(), String> {
    let refspec = format!("+{}{merged}:{tracking}", crate::nmk_trunk::HEADS);
    let mut command = user_git(repo).await;
    command.args([
        "fetch",
        "--quiet",
        "--no-tags",
        "--no-recurse-submodules",
        "--no-write-fetch-head",
        "--no-auto-maintenance",
        remote,
        refspec.as_str(),
    ]);
    match tokio::time::timeout(FETCH_TIMEOUT, command.output()).await {
        Err(_) => Err(format!("no answer in {} s", FETCH_TIMEOUT.as_secs())),
        Ok(Err(error)) => Err(error.to_string()),
        Ok(Ok(output)) if output.status.success() => Ok(()),
        Ok(Ok(output)) => {
            let reason = String::from_utf8_lossy(&output.stderr);
            Err(reason.lines().next().unwrap_or_default().trim().to_owned())
        }
    }
}

/// The local `branch` against its remote, fetched first when `fetch_first`; None without a
/// remote or a remote-tracking ref. Example: (orbit-api, "main", true) after a teammate pushed
/// one commit -> Some({"origin/main", behind: 1}); offline before any fetch -> None.
pub async fn look(repo: &Path, branch: &str, fetch_first: bool) -> Option<RemoteStatus> {
    let (remote, merged) = upstream(repo, branch).await?;
    let tracking = format!("refs/remotes/{remote}/{merged}");
    if fetch_first && let Err(error) = fetch(repo, &remote, &merged, &tracking).await {
        log::debug!("git fetch {remote} {merged} in {}: {error}", repo.display());
    }
    let range = format!("{}{branch}..{tracking}", crate::nmk_trunk::HEADS);
    let behind = git(repo, &["rev-list", "--count", range.as_str()], &[])
        .await
        .ok()?
        .parse()
        .ok()?;
    Some(RemoteStatus {
        tracking: format!("{remote}/{merged}"),
        behind,
    })
}
