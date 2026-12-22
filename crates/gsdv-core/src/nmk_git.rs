//! Byte-exact git for NMK: every branch checkout, merge, squash commit and trunk advance moves
//! the user's bytes unchanged, whatever their git configuration says (I-29). Needs git 2.40.
//!
//! What can rewrite bytes or run code on the way, and how it is neutralized:
//! - global and system config (`core.autocrlf=true`, `apply.whitespace=fix`, LFS filters,
//!   `diff.noprefix`, hooks, gpg signing): not read (`GIT_CONFIG_GLOBAL=/dev/null`,
//!   `GIT_CONFIG_NOSYSTEM`); the repo's own `.git/config` is still read, so [`CONFIG`]
//!   overrides the keys that matter there too;
//! - `.gitattributes` (`text`, `eol`, `filter`, `ident`, `working-tree-encoding`): read from
//!   the empty tree (`GIT_ATTR_SOURCE`, git >= 2.40), the global attributes file is
//!   `/dev/null` and the system one is off;
//! - `GIT_*` variables gsdv inherited (`GIT_DIR`, `GIT_INDEX_FILE`, `GIT_CONFIG_PARAMETERS`).
//!
//! Kept from the user: the repo's filesystem facts (`core.fileMode`, `core.ignorecase`,
//! `core.symlinks`, `core.precomposeunicode`, written by `git init`), and from their global
//! config what defines the repo's content, trust and authorship: `core.excludesFile` (what
//! counts as ignored, as the user's `git status` shows it), `safe.directory`, and
//! `user.name` / `user.email` (gsdv commits as the user, D2).
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::process::Command;

/// Config every NMK git command runs with (`-c`, above every config file).
const CONFIG: [&str; 12] = [
    // Line endings: stored and checked out as they are.
    "core.autocrlf=false",
    "core.eol=lf",
    "core.safecrlf=false",
    // No global attributes file; in-tree attributes are off via GIT_ATTR_SOURCE.
    "core.attributesFile=/dev/null",
    // gsdv's bookkeeping runs no user code: no hooks, no fsmonitor daemon per worktree.
    "core.hooksPath=/dev/null",
    "core.fsmonitor=false",
    // Raw path names, so a conflicted file with a non-ASCII name can be opened.
    "core.quotePath=false",
    "commit.gpgSign=false",
    // Patches apply exactly as written.
    "apply.whitespace=nowarn",
    "apply.ignoreWhitespace=no",
    "merge.renormalize=false",
    "merge.ff=true",
];

/// Oldest git NMK runs with: `merge-tree --write-tree` needs 2.38, `GIT_ATTR_SOURCE` 2.40.
const MIN_VERSION: (u32, u32) = (2, 40);

/// Identity keys forwarded from the user's own config, e.g. "user.name".
const IDENTITY_KEYS: [&str; 2] = ["user.name", "user.email"];

/// Object format name git reports for SHA-256 repositories.
const SHA256: &str = "sha256";
/// The empty tree in a SHA-1 repository.
const EMPTY_TREE_SHA1: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// The empty tree in a SHA-256 repository.
const EMPTY_TREE_SHA256: &str = "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321";

/// Inherited `GIT_*` variable kept for the child, e.g. a relocated git install.
const KEEP_ENV: &str = "GIT_EXEC_PATH";

/// What NMK git needs to know about one directory, resolved once.
#[derive(Debug, Default)]
struct Profile {
    /// Empty tree of the repository's hash format, used as the attribute source,
    /// e.g. "4b825dc6…" (SHA-1); None outside a repository.
    attr_source: Option<String>,
    /// The user's settings carried over as `-c` pairs, e.g. "safe.directory=/srv/app",
    /// "user.name=Ada".
    forwarded: Vec<String>,
}

/// Profiles per directory (the repo, each K worktree, the integration worktree).
static PROFILES: Mutex<Option<HashMap<PathBuf, Arc<Profile>>>> = Mutex::new(None);

/// git with the fixed overrides and no inherited `GIT_*`, e.g. base(repo) -> `git -c core.autocrlf=false …`.
fn base(dir: &Path) -> Command {
    let mut command = Command::new("git");
    command.current_dir(dir).kill_on_drop(true);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") && key != KEEP_ENV {
            command.env_remove(key);
        }
    }
    // Messages in English: conflicts and full disks are recognized by their text.
    command
        .env("LC_ALL", "C")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1");
    for pair in CONFIG {
        command.arg("-c").arg(pair);
    }
    command
}

/// Run a git command and return its raw stdout, e.g. `config --get x` -> b"/a\n".
async fn output(mut command: Command) -> Option<Vec<u8>> {
    let output = command.output().await.ok()?;
    output.status.success().then_some(output.stdout)
}

/// Resolve the attribute source and forwarded settings of a directory, cached when it is
/// inside a repository. Example: /ws -> attr source = SHA-1 empty tree, excludes file kept.
async fn profile(dir: &Path) -> Arc<Profile> {
    if let Some(found) = PROFILES
        .lock()
        .ok()
        .and_then(|map| map.as_ref()?.get(dir).cloned())
    {
        return found;
    }
    let mut format = base(dir);
    format.args(["rev-parse", "--show-object-format"]);
    let attr_source = output(format).await.map(|out| {
        if String::from_utf8_lossy(&out).trim() == SHA256 {
            EMPTY_TREE_SHA256
        } else {
            EMPTY_TREE_SHA1
        }
        .to_owned()
    });
    // Read with the user's own configuration (global, system and this repo).
    let user = |args: &[&str]| {
        let mut command = Command::new("git");
        command.args(args).current_dir(dir).kill_on_drop(true);
        command
    };
    let mut forwarded = Vec::new();
    let excludes = user(&["config", "--type=path", "--get", "core.excludesFile"]);
    if let Some(out) = output(excludes).await {
        let path = String::from_utf8_lossy(&out).trim().to_owned();
        if !path.is_empty() {
            forwarded.push(format!("core.excludesFile={path}"));
        }
    }
    for key in IDENTITY_KEYS {
        if let Some(out) = output(user(&["config", "--get", key])).await {
            let value = String::from_utf8_lossy(&out).trim().to_owned();
            if !value.is_empty() {
                forwarded.push(format!("{key}={value}"));
            }
        }
    }
    if let Some(out) = output(user(&["config", "--get-all", "safe.directory"])).await {
        forwarded.extend(
            String::from_utf8_lossy(&out)
                .lines()
                .filter(|line| !line.is_empty())
                .map(|line| format!("safe.directory={line}")),
        );
    }
    let profile = Arc::new(Profile {
        attr_source,
        forwarded,
    });
    // Outside a repository nothing is cached: `git init` later must still be picked up.
    if profile.attr_source.is_some()
        && let Ok(mut map) = PROFILES.lock()
    {
        map.get_or_insert_with(HashMap::new)
            .insert(dir.to_owned(), profile.clone());
    }
    profile
}

/// Accept a workspace's own Git checkout, including linked worktrees, e.g. /repo/plain -> None.
pub async fn repo_root(workspace: &Path) -> Option<PathBuf> {
    let mut command = base(workspace);
    command.args(["--git-dir=.git", "rev-parse", "--is-bare-repository"]);
    (output(command).await?.trim_ascii() == b"false").then(|| workspace.to_owned())
}

/// Longest wait for one git probe of the NMK entry check, e.g. a hung credential helper.
pub const CHECK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Why NMK cannot use git yet; the frontend words it in its language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitProblem {
    /// No runnable `git`.
    Missing,
    /// Older than 2.40, with what `git version` printed.
    TooOld(String),
    /// A git probe did not finish within [`CHECK_TIMEOUT`].
    Timeout,
}

impl GitProblem {
    /// User-facing text, e.g. TooOld("git version 2.39.5") -> "NMK requires Git 2.40 … 2.39.5."
    pub fn message(&self, language: crate::data::AppLanguage) -> String {
        // The texts name MIN_VERSION (2.40) literally so each stays one translatable key.
        match self {
            Self::Missing => crate::i18n::text(
                language,
                "NMK requires Git 2.40 or newer. Install Git and retry.",
            )
            .to_owned(),
            Self::TooOld(found) => crate::i18n::text_with_arg(
                language,
                "NMK requires Git 2.40 or newer. Found {found}.",
                "{found}",
                found,
            ),
            Self::Timeout => crate::i18n::text(
                language,
                "Git did not answer within 10 s. Check the Git installation and retry.",
            )
            .to_owned(),
        }
    }
}

/// Run a short git probe with [`CHECK_TIMEOUT`]; None when it failed.
/// Example: `git version` hanging on a broken install -> Err(Timeout).
async fn probe(command: Command) -> Result<Option<Vec<u8>>, GitProblem> {
    tokio::time::timeout(CHECK_TIMEOUT, output(command))
        .await
        .map_err(|_| GitProblem::Timeout)
}

/// Check that git is new enough for NMK, e.g. "git version 2.39.5" -> Err(TooOld).
/// Example: "git version 2.50.1 (Apple Git-155)" -> Ok(()).
pub async fn require_version() -> Result<(), GitProblem> {
    let mut command = Command::new("git");
    command.arg("version").kill_on_drop(true);
    let Some(out) = probe(command).await? else {
        return Err(GitProblem::Missing);
    };
    let text = String::from_utf8_lossy(&out).trim().to_owned();
    let version = text
        .strip_prefix("git version ")
        .and_then(|suffix| suffix.split_whitespace().next())
        .and_then(|number| {
            let mut parts = number.split('.');
            Some((
                parts.next()?.parse::<u32>().ok()?,
                parts.next()?.parse::<u32>().ok()?,
            ))
        });
    if version.is_none_or(|number| number < MIN_VERSION) {
        return Err(GitProblem::TooOld(text));
    }
    Ok(())
}

/// The identity keys the user's git config does not set for commits in `dir`. Example: no
/// user.email in the repo or global config -> Ok(["user.email"]); both set -> Ok([]).
pub async fn missing_identity(dir: &Path) -> Result<Vec<&'static str>, GitProblem> {
    let mut missing = Vec::new();
    for key in IDENTITY_KEYS {
        // Read with the user's own configuration, like `profile`; never cached, so setting it
        // is enough.
        let mut command = Command::new("git");
        command
            .args(["config", "--get", key])
            .current_dir(dir)
            .kill_on_drop(true);
        let set = probe(command)
            .await?
            .is_some_and(|out| !String::from_utf8_lossy(&out).trim().is_empty());
        if !set {
            missing.push(key);
        }
    }
    // Profiles resolved before the identity was set (this repo, its spec checkout and trial
    // tree) would commit without it.
    if missing.is_empty()
        && let Ok(mut map) = PROFILES.lock()
        && let Some(map) = map.as_mut()
    {
        map.retain(|_, profile| {
            IDENTITY_KEYS.iter().all(|key| {
                profile
                    .forwarded
                    .iter()
                    .any(|pair| pair.split_once('=').is_some_and(|(name, _)| name == *key))
            })
        });
    }
    Ok(missing)
}

/// A byte-exact git command for `dir`, e.g. command(repo).args(["add", "-A"]).
pub async fn command(dir: &Path) -> Command {
    let profile = profile(dir).await;
    let mut command = base(dir);
    if let Some(tree) = &profile.attr_source {
        command.env("GIT_ATTR_SOURCE", tree);
    }
    for pair in &profile.forwarded {
        command.arg("-c").arg(pair);
    }
    command
}

/// Run git and return raw stdout, e.g. `cat-file blob 3f2a` -> the blob's exact bytes.
pub async fn git_raw(dir: &Path, args: &[&str], envs: &[(&str, &Path)]) -> Result<Vec<u8>> {
    let mut command = command(dir).await;
    command.args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    let output = command.output().await.context("run git")?;
    if !output.status.success() {
        bail!(
            "git {}: {}",
            args.first().copied().unwrap_or_default(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output.stdout)
}

/// Run git and return (succeeded, stdout, stderr) instead of failing on a non-zero exit.
/// Example: `merge-tree --write-tree a b` with a conflict -> (false, "<tree>\nsrc/a.rs\n", "").
pub async fn git_exit(
    dir: &Path,
    args: &[&str],
    envs: &[(&str, &Path)],
) -> Result<(bool, String, String)> {
    let mut command = command(dir).await;
    command.args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    let output = command.output().await.context("run git")?;
    Ok((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    ))
}

/// Run git and return trimmed stdout, e.g. `rev-parse HEAD` -> "3f2a…".
pub async fn git(dir: &Path, args: &[&str], envs: &[(&str, &Path)]) -> Result<String> {
    let stdout = git_raw(dir, args, envs).await?;
    Ok(String::from_utf8_lossy(&stdout).trim().to_owned())
}

/// Run git with `input` on stdin and return trimmed stdout.
/// Example: `update-index -z --index-info` with b"100644 3f2a…\tsrc/a.rs\0" -> "".
pub async fn git_input(
    dir: &Path,
    args: &[&str],
    envs: &[(&str, &Path)],
    input: Vec<u8>,
) -> Result<String> {
    let (ok, out, err) = git_input_exit(dir, args, envs, input).await?;
    if !ok {
        bail!("git {}: {err}", args.first().copied().unwrap_or_default());
    }
    Ok(out.trim().to_owned())
}

/// [`git_input`] that returns (succeeded, stdout, stderr) instead of failing on a non-zero
/// exit, e.g. `check-ignore --stdin` with nothing ignored -> (false, "", "").
pub async fn git_input_exit(
    dir: &Path,
    args: &[&str],
    envs: &[(&str, &Path)],
    input: Vec<u8>,
) -> Result<(bool, String, String)> {
    use tokio::io::AsyncWriteExt;
    let mut command = command(dir).await;
    command
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for (key, value) in envs {
        command.env(key, value);
    }
    let mut child = command.spawn().context("run git")?;
    let mut stdin = child.stdin.take().context("git stdin")?;
    // Written concurrently: a large answer could fill the pipe before all input is sent.
    let writer = crate::task::spawn(async move {
        let _ = stdin.write_all(&input).await;
    });
    let output = child.wait_with_output().await.context("run git")?;
    let _ = writer.await;
    Ok((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    ))
}
