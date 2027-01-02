//! The test scripts of a repository: what lies in `tests/e2e/` and what their first lines say.
use super::Listed;
use crate::lease::{Claims, Mode, parse_resources};
use crate::nmk_ledger::Written;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Where the scripts are, below the code root.
const ROOT: &str = "tests/e2e";
/// Name of the script that puts the product there before the others run.
const DEPLOY: &str = "deploy";
/// How many lines at the top of a script may hold its `resources:`, `needs:` and `minutes:`.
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
    /// What the machine has to be, e.g. ["x86"].
    needs: Vec<String>,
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
    /// The script `test` belongs to, the longest name that fits; None: it is a command.
    /// Example: [tasks, tasks/big], "tasks/big/重名" -> tasks/big; "make unit" -> None.
    pub fn script(&self, test: &str) -> Option<&Script> {
        let fits = |script: &&Script| {
            let rest = test.strip_prefix(&script.name);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        let fits = self.scripts.iter().filter(fits);
        fits.max_by_key(|script| script.name.len())
    }

    /// What a script says it needs. What the deployment takes and needs counts for each: it runs before them.
    /// Example: tasks.sh says svc-a:shared, deploy.sh svc-b -> {svc-a: shared, svc-b: exclusive}; one of
    /// the two says nothing -> None.
    pub fn written(&self, script: &Script) -> Written {
        let takes = || -> Option<Claims> {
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
        let mut needs = script.needs.clone();
        let deploy = self.deploy.iter().flat_map(|deploy| &deploy.needs);
        needs.extend(deploy.cloned());
        needs.sort();
        needs.dedup();
        Written {
            takes: takes(),
            needs,
            minutes: script.minutes,
        }
    }

    /// The scripts as tests. Example: tasks.sh that says svc-a:shared -> tasks {svc-a: shared}; it says
    /// nothing -> {} (the whole machine).
    pub fn listed(&self) -> Vec<Listed> {
        let each = self.scripts.iter().map(|script| {
            let written = self.written(script);
            let takes = written.takes.unwrap_or_default().into_iter();
            Listed {
                name: script.name.clone(),
                resources: takes
                    .map(|(name, mode)| (name, mode.as_str().to_owned()))
                    .collect(),
                needs: written.needs,
                minutes: written.minutes,
            }
        });
        each.collect()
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
    let Header {
        resources,
        needs,
        minutes,
    } = header(&path);
    Some(Script {
        name,
        path,
        executable,
        resources,
        needs,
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

/// What the comments at the top of a script say about it.
struct Header {
    /// `resources:`, e.g. {svc-a: Shared}; None: it does not say.
    resources: Option<Claims>,
    /// `needs:`, e.g. ["x86"].
    needs: Vec<String>,
    /// `minutes:`, e.g. 10; None: it does not say.
    minutes: Option<u64>,
}

/// Read them; what cannot be read says nothing.
/// Example: "# resources: svc-a:shared\n# needs: x86\n# minutes: 10" -> {svc-a: Shared}, [x86], 10;
/// "// minutes: x" -> nothing.
fn header(path: &Path) -> Header {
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
    Header {
        resources,
        needs: crate::nmk_ledger::words(&says("needs:").unwrap_or_default())
            .map(str::to_owned)
            .collect(),
        minutes: minutes.filter(|minutes| *minutes > 0),
    }
}
