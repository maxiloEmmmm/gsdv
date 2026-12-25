//! The Markdown files of a `docs/` folder beside a repository's or project's own document:
//! designs, contracts, notes that tasks cite. They have no ID, no state and no owner; gsdv only
//! lists and shows them. They are read from the repository's folder as they are on the disk,
//! committed or not, unlike the documents themselves, whose spec branch counts.
use std::fs;
use std::path::{Path, PathBuf};

/// The folder, in `gsdv-spec` for a repository and in `ps/<id>.<name>` for a project.
pub const DOCS_DIR: &str = "docs";

/// One Markdown file of a `docs/` folder, e.g. {path: "app/gsdv-spec/docs/ui/list.md", name:
/// "ui/list.md"}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocFile {
    /// Joinable with the workspace path, like the documents of the workflow tree.
    pub path: PathBuf,
    /// Its path in the folder.
    pub name: String,
}

/// The Markdown files of the `docs/` folder at one level, by name; hidden ones and symbolic links
/// are left out. `folder` is the level's folder in the repository, `read` the one gsdv read the
/// document from: that one counts only while the repository has no such level, e.g. on a branch
/// without the project. Reads the disk. Example: /w/app/gsdv-spec with
/// docs/{b.md,a.md,ui/list.md,x.png} -> ["a.md", "b.md", "ui/list.md"].
pub fn load(workspace: &Path, folder: &Path, read: &Path) -> Vec<DocFile> {
    let dir = if folder.is_dir() { folder } else { read };
    let root = dir.join(DOCS_DIR);
    let mut files = Vec::new();
    let mut folders = vec![root.clone()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            match entry.file_type() {
                _ if hidden => {}
                Ok(kind) if kind.is_dir() => folders.push(path),
                Ok(kind) if kind.is_file() && path.extension().is_some_and(|ext| ext == "md") => {
                    let name = path.strip_prefix(&root).unwrap_or(&path);
                    files.push(DocFile {
                        name: name.to_string_lossy().into_owned(),
                        path: path
                            .strip_prefix(workspace)
                            .map_or_else(|_| path.clone(), Path::to_path_buf),
                    });
                }
                _ => {}
            }
        }
    }
    files.sort_by(|left, right| left.name.cmp(&right.name));
    files
}

/// What tells the `docs/` folders of a repository from what they were before: names, sizes and
/// times of their files. Reads the disk. Example: /w/app/gsdv-spec, a file written -> another
/// number; nothing changed -> the same one.
pub fn stamp(spec: &Path) -> u64 {
    let projects = fs::read_dir(spec.join(crate::workflow::WORKFLOW_PROJECTS_DIR));
    let mut levels = vec![spec.to_path_buf()];
    levels.extend(
        projects
            .into_iter()
            .flatten()
            .flatten()
            .map(|one| one.path()),
    );
    levels.sort();
    let mut text = String::new();
    for level in levels {
        for file in load(spec, &level, &level) {
            let meta = fs::metadata(spec.join(&file.path));
            let time = meta.as_ref().ok().and_then(|meta| meta.modified().ok());
            let size = meta.map_or(0, |meta| meta.len());
            text.push_str(&format!("{} {size} {time:?}\n", file.path.display()));
        }
    }
    xxhash_rust::xxh3::xxh3_64(text.as_bytes())
}
