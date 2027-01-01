//! The test scripts of a repository: what lies in `tests/e2e/` and what their first lines say.
use super::Listed;
use crate::lease::{Claims, Mode, parse_resources};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Where the scripts are, below the code root.
const ROOT: &str = "tests/e2e";
/// Name of the script that puts the product there before the others run.
const DEPLOY: &str = "deploy";
/// How many lines at the top of a script may hold its `resources:` and `minutes:`.
const HEADER_LINES: usize = 20;
/// Most bytes read for those.
const HEADER_BYTES: u64 = 16 * 1024;

/// One script, e.g. tests/e2e/tasks.sh.
#[derive(Debug, Clone)]
pub(super) struct Script {
    /// Its path below `tests/e2e` without the extension, e.g. "tasks".
    pub name: String,
    /// The file.
    pub path: PathBuf,
    /// Whether it can be started itself; else `sh` reads it.
    pub executable: bool,
    /// What it occupies, e.g. {svc-a: Shared}; None: it does not say, the whole machine.
    resources: Option<Claims>,
    /// Longest it may take; None: it does not say.
    pub minutes: Option<u64>,
}

/// The scripts of one tree.
#[derive(Debug, Default)]
pub(super) struct Found {
    /// The one that deploys, if any.
    pub deploy: Option<Script>,
    /// The tests, by name.
    pub scripts: Vec<Script>,
}

impl Found {
    /// The scripts as tests. What a deployment occupies counts for each: it runs before them.
    /// Example: tasks.sh says svc-a:shared, deploy.sh svc-b -> tasks {svc-a: shared, svc-b:
    /// exclusive}; one of the two says nothing -> {} (the whole machine).
    pub fn listed(&self) -> Vec<Listed> {
        let claims = |script: &Script| -> Option<Claims> {
            let mut claims = script.resources.clone()?;
            if let Some(deploy) = &self.deploy {
                for (name, mode) in deploy.resources.clone()? {
                    let mine = claims.entry(name).or_insert(mode);
                    if mode == Mode::Exclusive {
                        *mine = mode;
                    }
                }
            }
            Some(claims)
        };
        self.scripts
            .iter()
            .map(|script| Listed {
                name: script.name.clone(),
                resources: claims(script)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(name, mode)| (name, mode.as_str().to_owned()))
                    .collect(),
                minutes: script.minutes,
            })
            .collect()
    }
}

/// Look through `<dir>/tests/e2e` (blocking). Hidden directories and links to directories are left
/// out. Of several files with one name the `.sh` counts, else the first by path.
/// Example: deploy.sh, tasks.sh, ui/list.py (executable), notes.md -> deploy, [tasks, ui/list].
pub(super) fn scan(dir: &Path) -> Result<Found, String> {
    let root = dir.join(ROOT);
    let mut found = Found::default();
    let mut dirs = vec![root.clone()];
    while let Some(at) = dirs.pop() {
        let entries = match std::fs::read_dir(&at) {
            Ok(entries) => entries,
            Err(error) if at == root && error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => return Err(format!("{}: {error}", at.display())),
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                dirs.push(path);
            } else if let Some(script) = script(&root, path) {
                found.scripts.push(script);
            }
        }
    }
    let other = |script: &Script| script.path.extension().is_none_or(|ext| ext != "sh");
    found
        .scripts
        .sort_by_cached_key(|script| (script.name.clone(), other(script), script.path.clone()));
    found.scripts.dedup_by(|next, kept| next.name == kept.name);
    if let Some(at) = found.scripts.iter().position(|one| one.name == DEPLOY) {
        found.deploy = Some(found.scripts.remove(at));
    }
    Ok(found)
}

/// The script `path` is, or None: neither executable nor `*.sh`.
/// Example: (tests/e2e, tests/e2e/ui/list.sh) -> "ui/list".
fn script(root: &Path, path: PathBuf) -> Option<Script> {
    let meta = std::fs::metadata(&path)
        .ok()
        .filter(|meta| meta.is_file())?;
    let executable = is_executable(&meta);
    if !executable && path.extension().is_none_or(|ext| ext != "sh") {
        return None;
    }
    let name = path.strip_prefix(root).ok()?.with_extension("");
    let name = name.to_str()?.to_owned();
    let (resources, minutes) = header(&path);
    Some(Script {
        name,
        path,
        executable,
        resources,
        minutes,
    })
}

/// Whether anybody may execute the file. Example: mode 755 -> true.
#[cfg(unix)]
fn is_executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

/// Off Unix only `*.sh` are scripts.
#[cfg(not(unix))]
fn is_executable(_meta: &std::fs::Metadata) -> bool {
    false
}

/// What the comments at the top of a script say about it; what cannot be read says nothing.
/// Example: "# resources: svc-a:shared\n# minutes: 10" -> ({svc-a: Shared}, 10); "// minutes: x"
/// -> (None, None).
fn header(path: &Path) -> (Option<Claims>, Option<u64>) {
    let mut bytes = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = file.take(HEADER_BYTES).read_to_end(&mut bytes);
    }
    let text = String::from_utf8_lossy(&bytes);
    let says = |key: &str| {
        text.lines().take(HEADER_LINES).find_map(|line| {
            let line = line.trim();
            let comment = line.strip_prefix('#').or_else(|| line.strip_prefix("//"))?;
            Some(comment.trim_start().strip_prefix(key)?.trim().to_owned())
        })
    };
    let resources = says("resources:").and_then(|text| parse_resources(&text).ok());
    let minutes = says("minutes:").and_then(|text| text.parse().ok());
    (resources, minutes.filter(|minutes| *minutes > 0))
}
