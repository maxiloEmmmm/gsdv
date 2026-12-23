//! Panels a document refers to: the reference is `panel:<uuid>`, the panel itself is the file
//! `gsdv-spec/.panels/<uuid>.json` of the document's repository. Nothing is there until the user
//! asks for it (`gsdv panel save`).
use crate::workflow::GSDV_SPEC_DIR;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// How a reference starts, e.g. `panel:0b8e…`.
pub const MARK: &str = "panel:";
/// The folder in `gsdv-spec` that holds the panels.
pub const DIR: &str = ".panels";
/// Lengths of a UUID's groups.
const GROUPS: [usize; 5] = [8, 4, 4, 4, 12];
/// Characters of a UUID.
const UUID_LEN: usize = 36;

/// A new random UUID (version 4), e.g. "0b8e6f0e-3c55-4f0a-9d53-0d6a1c0f7a11".
pub fn new_uuid() -> String {
    let bits = rand::random::<u128>() & !(0xf << 76) & !(0x3 << 62) | (0x4 << 76) | (0x2 << 62);
    let hex = format!("{bits:032x}");
    let mut at = 0;
    let groups = GROUPS.map(|len| {
        at += len;
        &hex[at - len..at]
    });
    groups.join("-")
}

/// Whether `text` is a UUID in lower case. Example: "0b8e6f0e-3c55-…" -> true; "plan" -> false.
pub fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == GROUPS.len()
        && groups.iter().zip(GROUPS).all(|(group, len)| {
            group.len() == len
                && group
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// The UUID of a whole reference. Example: "panel:0b8e…" -> Some("0b8e…"); "docs/x.md" -> None.
pub fn uuid_of(text: &str) -> Option<&str> {
    text.strip_prefix(MARK).filter(|uuid| is_uuid(uuid))
}

/// Every reference in `text` as (byte offset, UUID). Example: "see panel:0b8e… now" ->
/// [(4, "0b8e…")].
pub fn find(text: &str) -> Vec<(usize, &str)> {
    text.match_indices(MARK)
        .filter_map(|(at, _)| {
            let start = at + MARK.len();
            let uuid = text.get(start..start + UUID_LEN)?;
            is_uuid(uuid).then_some((at, uuid))
        })
        .collect()
}

/// The file of `uuid` below a repository, e.g. "gsdv-spec/.panels/0b8e….json".
pub fn repo_path(uuid: &str) -> String {
    format!("{GSDV_SPEC_DIR}/{DIR}/{uuid}.json")
}

/// The panel file a document's reference means: in the `gsdv-spec` the document is in, or the one
/// of the nearest folder above it. Reads the disk. Example: (/w/app/gsdv-spec/ps/a.b/root.md,
/// "0b8e…") -> Some(/w/app/gsdv-spec/.panels/0b8e….json).
pub fn locate(document: &Path, uuid: &str) -> Option<PathBuf> {
    document
        .ancestors()
        .skip(1)
        .map(|dir| dir.join(repo_path(uuid)))
        .find(|path| path.is_file())
}

/// Panels in `spec_dir` that no document below it refers to, e.g. ["0b8e…"]. Reads the disk.
pub fn unused(spec_dir: &Path) -> Vec<String> {
    let Ok(files) = std::fs::read_dir(spec_dir.join(DIR)) else {
        return Vec::new();
    };
    let mut panels: BTreeSet<String> = files
        .flatten()
        .filter_map(|file| {
            let name = file.file_name().into_string().ok()?;
            let uuid = name.strip_suffix(".json")?;
            is_uuid(uuid).then(|| uuid.to_owned())
        })
        .collect();
    let mut folders = vec![spec_dir.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() && entry.file_name() != DIR => folders.push(path),
                Ok(kind) if kind.is_file() && path.extension().is_some_and(|ext| ext == "md") => {
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    for (_, uuid) in find(&text) {
                        panels.remove(uuid);
                    }
                }
                _ => {}
            }
        }
    }
    panels.into_iter().collect()
}
