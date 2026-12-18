//! Warm build state for a tree gsdv creates where builds run (a K's worktree, a `--cmd` run
//! checkout, a lane's trial tree, a deploy checkout): the shared checkout's git-ignored entries
//! (`target/`, `node_modules/`, `.venv/`, `dist/`, …, whatever the repository ignores) are
//! cloned copy-on-write into the same relative paths before anything builds there, so the first
//! build is incremental. Only a real clone is made: macOS clonefile(2) (APFS), Linux
//! `cp -a --reflink=always` (btrfs, XFS, bcachefs). Where the filesystem cannot clone, the
//! entry is skipped, never byte-copied. gsdv sets no build variable: the clones sit where the
//! project's own settings look. Proven by `tests/e2e/third_party/cow_clone.sh`.
use crate::nmk_git;
use serde::Serialize;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// What seeding one tree did; journaled with `worktree_ready` and written to gsdv.log.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Seeded {
    /// Entries cloned, relative to the checkout, e.g. ["node_modules/", "target/"].
    pub seeded: Vec<String>,
    /// Entries left out and why, e.g. [{path: "cache/", reason: "present in the tree"}].
    pub skipped: Vec<Skip>,
    /// Time the whole seeding took in milliseconds, e.g. 212.
    pub ms: u64,
}

/// One entry left out of the seeding.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Skip {
    /// Entry relative to the checkout, "*" for all of them, e.g. "cache/".
    pub path: String,
    /// Why, e.g. "present in the tree".
    pub reason: String,
}

/// macOS clonefile(2) flag: clone a symlink itself, not its target (sys/clonefile.h).
#[cfg(target_os = "macos")]
const CLONE_NOFOLLOW: u32 = 0x0001;

/// Linux `statfs.f_type` of the filesystems that clone files (FICLONE): btrfs, XFS, bcachefs.
#[cfg(target_os = "linux")]
const CLONING_FS: [i64; 3] = [0x9123_683e, 0x5846_5342, 0xca45_1a4e];

/// Clone the git-ignored entries of the shared checkout `source` into the new tree `tree` at
/// the same relative paths. Skipped: an entry holding a git worktree (gsdv's own trees, other
/// agents' checkouts) or a nested repository, one the tree already has (tracked there), one
/// whose directory the tree lacks, one on another filesystem, and every entry when the two
/// paths cannot share blocks. A failed clone costs only its entry. Logged to gsdv.log.
/// Example: (/w/app with ignored target/ and node_modules/, …/worktrees/k2) ->
/// seeded ["node_modules/", "target/"] in 40 ms; on ext4 -> skipped [("*", "filesystem
/// 0xef53 cannot clone")].
pub async fn seed(source: &Path, tree: &Path) -> Seeded {
    let started = std::time::Instant::now();
    let mut seeded = match listed(source).await {
        Ok((entries, worktrees)) => {
            let (source, tree) = (source.to_owned(), tree.to_owned());
            tokio::task::spawn_blocking(move || clone_all(&source, &tree, &entries, &worktrees))
                .await
                .unwrap_or_else(|error| all_skipped(format!("seeding stopped: {error}")))
        }
        Err(error) => all_skipped(format!("{error:#}")),
    };
    seeded.ms = started.elapsed().as_millis() as u64;
    let skipped: Vec<String> = seeded
        .skipped
        .iter()
        .map(|skip| format!("{} ({})", skip.path, skip.reason))
        .collect();
    log::info!(
        "NMK seeded {} from {} in {} ms: cloned [{}], skipped [{}]",
        tree.display(),
        source.display(),
        seeded.ms,
        seeded.seeded.join(", "),
        skipped.join(", ")
    );
    seeded
}

/// The ignored entries of `source` as git names them (top-most ignored path, directories end
/// in "/") and every registered worktree of its repository, resolved.
/// Example: /w/app -> (["node_modules/", "target/", ".env"], ["/w/app", "/s/nmk/…/k2"]).
async fn listed(source: &Path) -> anyhow::Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    let args = [
        "ls-files",
        "-z",
        "--others",
        "--ignored",
        "--exclude-standard",
        "--directory",
        "--no-empty-directory",
    ];
    let entries = nmk_git::git_raw(source, &args, &[]).await?;
    let worktrees =
        nmk_git::git_raw(source, &["worktree", "list", "--porcelain", "-z"], &[]).await?;
    let fields = |bytes: &[u8]| -> Vec<PathBuf> {
        bytes
            .split(|byte| *byte == 0)
            .filter(|field| !field.is_empty())
            .map(|field| PathBuf::from(std::ffi::OsStr::from_bytes(field)))
            .collect()
    };
    let worktrees = fields(&worktrees)
        .into_iter()
        .filter_map(|field| {
            let path = field.to_str()?.strip_prefix("worktree ")?;
            Some(canonical(Path::new(path)))
        })
        .collect();
    Ok((fields(&entries), worktrees))
}

/// Clone each entry or record why not (see [`seed`]). Blocking: runs on the blocking pool.
/// Example: (/w/app, …/k2, ["target/", "cache/"], worktrees) -> seeded ["target/"],
/// skipped [("cache/", "present in the tree")].
fn clone_all(source: &Path, tree: &Path, entries: &[PathBuf], worktrees: &[PathBuf]) -> Seeded {
    if let Err(reason) = can_clone(source, tree) {
        return all_skipped(reason);
    }
    let source = canonical(source);
    let device = std::fs::metadata(&source).map(|meta| meta.dev()).ok();
    let mut out = Seeded::default();
    for entry in entries {
        let name = entry.to_string_lossy().into_owned();
        // "target/" -> "target": a clone's new path takes no trailing slash.
        let entry: PathBuf = entry.components().collect();
        let (from, to) = (source.join(&entry), tree.join(&entry));
        let reason = if worktrees.iter().any(|worktree| worktree.starts_with(&from)) {
            Some("holds a git worktree".to_owned())
        } else if from.join(".git").exists() {
            Some("a nested repository".to_owned())
        } else if to.symlink_metadata().is_ok() {
            Some("present in the tree".to_owned())
        } else if !to.parent().is_some_and(Path::is_dir) {
            Some("its directory is not in the tree".to_owned())
        } else if from.symlink_metadata().map(|meta| meta.dev()).ok() != device {
            Some("on another filesystem".to_owned())
        } else if let Err(error) = clone(&from, &to) {
            // A partial clone holds no copied bytes; it goes so the tree stays as checked out.
            let _ = match to.symlink_metadata() {
                Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&to),
                _ => std::fs::remove_file(&to),
            };
            Some(format!("clone failed: {error}"))
        } else {
            None
        };
        match reason {
            None => out.seeded.push(name),
            Some(reason) => out.skipped.push(Skip { path: name, reason }),
        }
    }
    out
}

/// Whether `tree` can hold block-sharing clones of `source`: the same filesystem, and one that
/// clones. Err says why not. Example: (APFS /w/app, APFS ~/.gsdv/…/k2) -> Ok; (/home/app,
/// /mnt/data/k2) -> Err("the tree is on another filesystem than /home/app").
fn can_clone(source: &Path, tree: &Path) -> Result<(), String> {
    let device = |path: &Path| {
        std::fs::metadata(path)
            .map(|meta| meta.dev())
            .map_err(|error| format!("{}: {error}", path.display()))
    };
    if device(source)? != device(tree)? {
        return Err(format!(
            "the tree is on another filesystem than {}",
            source.display()
        ));
    }
    fs_clones(tree)
}

/// Whether the filesystem of `path` makes copy-on-write clones; Err names it otherwise.
/// Example: an APFS path -> Ok; an HFS+ path -> Err("hfs cannot clone").
#[cfg(target_os = "macos")]
fn fs_clones(path: &Path) -> Result<(), String> {
    let stat = statfs(path)?;
    let name: Vec<u8> = stat
        .f_fstypename
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    let name = String::from_utf8_lossy(&name);
    if name == "apfs" {
        Ok(())
    } else {
        Err(format!("{name} cannot clone"))
    }
}

/// Whether the filesystem of `path` makes copy-on-write clones; Err names it otherwise.
/// Example: a btrfs path -> Ok; an ext4 path -> Err("filesystem 0xef53 cannot clone").
#[cfg(target_os = "linux")]
fn fs_clones(path: &Path) -> Result<(), String> {
    let kind = statfs(path)?.f_type as i64;
    if CLONING_FS.contains(&kind) {
        Ok(())
    } else {
        Err(format!("filesystem {kind:#x} cannot clone"))
    }
}

/// Other systems: no clone gsdv knows to be copy-on-write only.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn fs_clones(_path: &Path) -> Result<(), String> {
    Err("no copy-on-write clone on this system".to_owned())
}

/// statfs(2) of `path`. Example: "/" -> Ok(the root filesystem's statfs).
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn statfs(path: &Path) -> Result<libc::statfs, String> {
    let c_path = c_path(path)?;
    let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: a NUL-terminated path and a buffer of the type statfs fills.
    if unsafe { libc::statfs(c_path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return Err(format!(
            "{}: {}",
            path.display(),
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: statfs returned 0, so it filled the buffer.
    Ok(unsafe { stat.assume_init() })
}

/// The path as a C string. Example: "/w/a" -> c"/w/a"; a path with NUL -> Err.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn c_path(path: &Path) -> Result<std::ffi::CString, String> {
    std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| format!("{}: NUL in path", path.display()))
}

/// Clone `from` (a file, directory or symlink) to the new path `to` in one clonefile(2), which
/// never copies bytes: it fails on another volume or a filesystem without clones.
/// Example: /w/app/target -> …/k2/target, Ok in ~0.2 s for 512 MB plus 3000 files.
#[cfg(target_os = "macos")]
fn clone(from: &Path, to: &Path) -> std::io::Result<()> {
    let (from, to) = (c_path(from), c_path(to));
    let (from, to) = (
        from.map_err(std::io::Error::other)?,
        to.map_err(std::io::Error::other)?,
    );
    // SAFETY: both NUL-terminated paths outlive the call.
    if unsafe { libc::clonefile(from.as_ptr(), to.as_ptr(), CLONE_NOFOLLOW) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Clone `from` to the new path `to` with `cp -a --reflink=always`: every file shares its
/// blocks (FICLONE) or cp fails; it never falls back to a copy. Modes, links and mtimes kept.
/// Example: /home/app/target -> …/k2/target, Ok in ~60 ms for 512 MB plus 3000 files.
#[cfg(target_os = "linux")]
fn clone(from: &Path, to: &Path) -> std::io::Result<()> {
    let output = std::process::Command::new("cp")
        .args(["-a", "--reflink=always", "--"])
        .arg(from)
        .arg(to)
        .stdin(std::process::Stdio::null())
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&output.stderr);
    Err(std::io::Error::other(
        error.lines().next().unwrap_or("cp failed").to_owned(),
    ))
}

/// Other systems never get here ([`fs_clones`] refuses first).
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn clone(_from: &Path, _to: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// A result where nothing was seeded for one reason, e.g. "ext4 cannot clone" -> skipped
/// [("*", "ext4 cannot clone")].
fn all_skipped(reason: String) -> Seeded {
    Seeded {
        skipped: vec![Skip {
            path: "*".to_owned(),
            reason,
        }],
        ..Seeded::default()
    }
}

/// The path with symlinks resolved, or as given when it cannot be resolved.
/// Example: /tmp/w on macOS -> /private/tmp/w.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}
