//! Which file a document means by `docs/x.md`: relative to the document's folder, to a folder above
//! it in its `gsdv-spec`, to its repository, or by the name of a repository of the workspace
//! (`app/docs/x.md`). Everything here reads the disk: call it off the UI thread.
use super::refs;
use crate::workflow::GSDV_SPEC_DIR;
use crate::workflow_docs::DOCS_DIR;
use std::path::{Component, Path, PathBuf};

/// Where a reference is written and what is around it.
#[derive(Debug, Clone)]
pub struct Place {
    /// The workspace, e.g. "/w".
    workspace: PathBuf,
    /// The document's file; None for a text without one, e.g. a panel of an agent.
    document: Option<PathBuf>,
    /// Each repository with documents (relative to the workspace) and the `gsdv-spec` gsdv reads
    /// them from, e.g. ("app", "/store/spec/app-1a2b/gsdv-spec").
    specs: Vec<(PathBuf, PathBuf)>,
}

impl Place {
    /// The place of a text; a document of a repository's working tree stands for the same one where
    /// gsdv reads it. Example: /w/app/gsdv-spec/a.root.md, app read from /store/spec/app-1a2b ->
    /// /store/spec/app-1a2b/gsdv-spec/a.root.md.
    pub fn new(
        workspace: PathBuf,
        document: Option<PathBuf>,
        specs: Vec<(PathBuf, PathBuf)>,
    ) -> Self {
        let document = document.map(|document| {
            let read = specs.iter().find_map(|(repo, spec)| {
                let tree = workspace.join(repo).join(GSDV_SPEC_DIR);
                Some(spec.join(document.strip_prefix(tree).ok()?))
            });
            read.unwrap_or(document)
        });
        Self {
            workspace,
            document,
            specs,
        }
    }

    /// The Markdown file `link` means, if there is one. Example: "docs/x.md#a" in
    /// /w/app/gsdv-spec/ps/a.b/root.md -> /w/app/gsdv-spec/ps/a.b/docs/x.md, else
    /// /w/app/gsdv-spec/docs/x.md, else /w/app/docs/x.md.
    pub fn document(&self, link: &str) -> Option<PathBuf> {
        let path = markdoc::refs::document_of(link)?;
        // An editor writes a space of a name as %20.
        let plain = path.replace("%20", " ");
        let path = Path::new(&plain);
        let own = self.document.as_deref().and_then(|document| {
            self.specs
                .iter()
                .find(|(_, spec)| document.starts_with(spec))
        });
        // The folders from the document's own up to the one its `gsdv-spec` is in.
        let top = own
            .and_then(|(_, spec)| spec.parent())
            .unwrap_or(&self.workspace);
        let above = self.document.iter().flat_map(|document| {
            let folders = document.ancestors().skip(1);
            folders
                .take_while(|dir| dir.starts_with(top))
                .map(Path::to_path_buf)
        });
        let own = own.map(|(repo, _)| self.workspace.join(repo));
        let near = above.chain(own).chain([self.workspace.clone()]);
        near.map(|dir| join(&dir, path))
            .find(|file| file.is_file())
            .or_else(|| self.by_repository(path))
    }

    /// The file `path` names by its repository. Example: "app/docs/x.md" -> /w/libs/app/docs/x.md,
    /// else the one in app's `gsdv-spec`.
    fn by_repository(&self, path: &Path) -> Option<PathBuf> {
        let mut parts = path.components();
        let name = parts.next()?.as_os_str().to_str()?;
        let rest = parts.as_path();
        let repos = crate::workspace_repos::discover(&self.workspace);
        let repo = repos.by_name(name).ok()?;
        let spec = self.specs.iter().find(|(rel, _)| *rel == repo.rel);
        let spec = spec.map(|(_, spec)| spec.clone());
        let inside = spec.iter().flat_map(|spec| {
            let checkout = spec.parent().unwrap_or(spec);
            [checkout.join(rest), spec.join(rest)]
        });
        inside
            .chain([repo.path.join(rest)])
            .find(|file| file.is_file())
    }

    /// The file of the panel `uuid`: near the document, else in any repository of the workspace.
    /// Example: "0b8e…" -> /w/app/gsdv-spec/.panels/0b8e….json.
    pub fn panel(&self, uuid: &str) -> Option<PathBuf> {
        let near = self.document.as_deref();
        near.and_then(|document| refs::locate(document, uuid))
            .or_else(|| {
                let files = self.specs.iter().filter_map(|(_, spec)| {
                    let checkout = spec.parent()?;
                    Some(checkout.join(refs::repo_path(uuid)))
                });
                files.into_iter().find(|file| file.is_file())
            })
    }
}

/// `path` from `dir` without its `..`, so one file has one path. Example: ("/w/docs/ui",
/// "../a.md") -> "/w/docs/a.md".
fn join(dir: &Path, path: &Path) -> PathBuf {
    let mut whole = dir.to_path_buf();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(whole.pop()),
            Component::CurDir => {}
            part => whole.push(part),
        }
    }
    whole
}

/// What a file is called over its text: from its `docs/` on, else its name. Example:
/// "/w/app/gsdv-spec/ps/a.b/docs/ui/list.md" -> "docs/ui/list.md"; "/w/app/README.md" ->
/// "README.md".
pub fn title(path: &Path) -> String {
    let text = path.to_string_lossy();
    let spec = text.rfind(&format!("/{GSDV_SPEC_DIR}/")).unwrap_or(0);
    let folder = text[spec..].find(&format!("/{DOCS_DIR}/"));
    let from = folder.map_or_else(|| text.rfind('/'), |at| Some(spec + at));
    text[from.map_or(0, |at| at + 1)..].to_owned()
}
