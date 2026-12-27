//! Files of a spec's `docs/` folders are written straight into the user's checkout, so when a
//! commit of the same files reaches the branch it has out, they are there already, uncommitted. git
//! refuses to write over them even when the content is the same. Before a checkout moves from one
//! commit to the next, its index is told about the docs files it already has as the new commit has
//! them; a file that differs is left alone, and git refuses the move as for any uncommitted edit.
//! Nothing here writes a file of the working tree.
use crate::nmk_git::{git_input, git_raw};
use crate::workflow_docs::{SpecFile, spec_file};
use anyhow::Result;
use std::collections::HashMap;
use std::path::Path;

/// Mode git writes for a side that does not have the file.
const ABSENT: &str = "000000";

/// One docs file two commits have differently, e.g. {old: ("000000", "0000…"), new: ("100644",
/// "3f2a…"), path: "gsdv-spec/docs/a.md"} for a new one.
struct Moved {
    /// Mode and blob in the old commit.
    old: (String, String),
    /// Mode and blob in the new commit.
    new: (String, String),
    /// Repository-relative path.
    path: String,
}

/// The docs files that differ between two commits, from `git diff-tree --raw -z`. A path that is
/// not UTF-8 is left out. Example: (main, main + a new docs/a.md) -> [that file].
async fn moved(repo: &Path, old: &str, new: &str) -> Result<Vec<Moved>> {
    let args = ["diff-tree", "-r", "-z", "--raw", "--no-renames", old, new];
    let raw = git_raw(repo, &args, &[]).await?;
    let mut fields = raw.split(|byte| *byte == 0);
    let mut found = Vec::new();
    // Each file is `:<old mode> <new mode> <old blob> <new blob> <status>`, then its path.
    while let (Some(meta), Some(path)) = (fields.next(), fields.next()) {
        let (Ok(meta), Ok(path)) = (std::str::from_utf8(meta), std::str::from_utf8(path)) else {
            continue;
        };
        let words: Vec<&str> = meta.trim_start_matches(':').split(' ').collect();
        if let [old_mode, new_mode, old_blob, new_blob, _] = words[..]
            && spec_file(path) == Some(SpecFile::Docs)
        {
            found.push(Moved {
                old: (old_mode.to_owned(), old_blob.to_owned()),
                new: (new_mode.to_owned(), new_blob.to_owned()),
                path: path.to_owned(),
            });
        }
    }
    Ok(found)
}

/// Mode and blob of each file under `gsdv-spec/` in the checkout's index, by path; a conflicted
/// file counts as neither side's. Example: -> {"gsdv-spec/docs/a.md": ("100644", "3f2a…")}.
async fn indexed(checkout: &Path) -> Result<HashMap<String, (String, String)>> {
    let args = ["ls-files", "-s", "-z", "--", crate::workflow::GSDV_SPEC_DIR];
    let raw = git_raw(checkout, &args, &[]).await?;
    let mut found = HashMap::new();
    // Each entry is `<mode> <blob> <stage>\t<path>`.
    for entry in raw.split(|byte| *byte == 0) {
        let Ok(entry) = std::str::from_utf8(entry) else {
            continue;
        };
        if let Some((meta, path)) = entry.split_once('\t')
            && let [mode, blob, stage] = meta.split(' ').collect::<Vec<_>>()[..]
        {
            let blob = if stage == "0" { blob } else { "" };
            found.insert(path.to_owned(), (mode.to_owned(), blob.to_owned()));
        }
    }
    Ok(found)
}

/// Whether the working tree holds `file` exactly as the new commit does: the same bytes and
/// executable bit, or gone in both. Links and submodules never count. Example: an uncommitted
/// docs/a.md with the committed text -> true; one character off -> false.
async fn same_on_disk(checkout: &Path, file: &Moved) -> Result<bool> {
    let path = checkout.join(&file.path);
    let meta = tokio::fs::symlink_metadata(&path).await;
    let (mode, blob) = &file.new;
    if mode == ABSENT {
        return Ok(meta.is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound));
    }
    let Ok(meta) = meta else {
        return Ok(false);
    };
    if !meta.is_file() || !matches!(mode.as_str(), "100644" | "100755") {
        return Ok(false);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if (meta.permissions().mode() & 0o100 != 0) != (mode == "100755") {
            return Ok(false);
        }
    }
    let bytes = tokio::fs::read(&path).await?;
    let here = git_input(checkout, &["hash-object", "--stdin"], &[], bytes).await?;
    Ok(here == *blob)
}

/// One `update-index -z --index-info` line; an absent file is removed. Example: (("100644",
/// "3f2a…"), "gsdv-spec/docs/a.md") -> b"100644 3f2a…\tgsdv-spec/docs/a.md\0".
fn line((mode, blob): &(String, String), path: &str) -> Vec<u8> {
    format!("{mode} {blob}\t{path}\0").into_bytes()
}

/// Write index entries, e.g. those of [`line`]; none -> nothing runs.
async fn write(checkout: &Path, lines: Vec<u8>) -> Result<()> {
    if !lines.is_empty() {
        let args = ["update-index", "-z", "--index-info"];
        git_input(checkout, &args, &[], lines).await?;
    }
    Ok(())
}

/// Index entries [`adopt`] replaced, to put back when the checkout does not move after all.
#[derive(Debug, Default)]
pub struct Adopted(Vec<u8>);

/// Tell the checkout's index about the docs files it already has as `new` has them, before the
/// checkout moves from `old` to `new`. Only entries still at `old` change: what the user staged
/// stays. Example: docs/a.md uncommitted, `new` adds it with the same bytes -> in the index;
/// different bytes -> left alone.
pub async fn adopt(checkout: &Path, old: &str, new: &str) -> Result<Adopted> {
    let files = moved(checkout, old, new).await?;
    if files.is_empty() {
        return Ok(Adopted::default());
    }
    let index = indexed(checkout).await?;
    let (mut forth, mut back) = (Vec::new(), Vec::new());
    for file in &files {
        let at_old = match index.get(&file.path) {
            Some(entry) => *entry == file.old,
            None => file.old.0 == ABSENT,
        };
        if at_old && same_on_disk(checkout, file).await? {
            forth.extend(line(&file.new, &file.path));
            back.extend(line(&file.old, &file.path));
        }
    }
    write(checkout, forth).await?;
    Ok(Adopted(back))
}

/// Put the entries [`adopt`] replaced back, e.g. after the branch moved under gsdv: the files are
/// uncommitted again.
pub async fn put_back(checkout: &Path, adopted: Adopted) -> Result<()> {
    write(checkout, adopted.0).await
}
