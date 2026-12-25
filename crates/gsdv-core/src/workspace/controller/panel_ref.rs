//! What documents refer to: other Markdown files ([`crate::panel::doc_file`]) and panels
//! (`panel:<uuid>`, see [`crate::panel::refs`]): `gsdv panel save` puts
//! an open panel into the repository's `gsdv-spec/.panels`, a click on the reference opens it.
//! While NMK runs in the workspace the file is committed to the repository's spec branch, like
//! every document; otherwise it is written into the repository for the user to commit.
use super::*;
use crate::panel::ack::EventAck;
use crate::panel::doc_file::Place;
use crate::panel::host::{SaveRequest, ShowHow};
use crate::panel::refs;
use crate::panel::saved::SavedPanel;
use crate::workspace_repos::{Repo, Repos};

impl WorkspaceController {
    /// Save what a `gsdv panel save` asked for off the UI thread, then answer the command.
    /// Example: panel "plan" for repository app -> app's `.panels/<uuid>.json`, ack ok.
    pub(super) fn save_doc_panels(&self, request: SaveRequest) {
        let SaveRequest {
            workspace,
            items,
            mut report,
            ack,
        } = request;
        let targets: Vec<_> = items
            .iter()
            .map(|item| {
                self.workspace
                    .nmk_panel_target(&workspace, item.repo.as_deref())
            })
            .collect();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            for (item, target) in items.into_iter().zip(targets) {
                let result = async {
                    let uuid = item.uuid.clone();
                    let bytes = crate::task::spawn_blocking(move || {
                        SavedPanel::for_document(&item.panel, &item.uuid)
                    })
                    .await
                    .map_err(|error| error.to_string())??;
                    match target {
                        Some(target) => target?.commit(&uuid, bytes).await,
                        None => write_into_repository(&workspace, item.repo, &uuid, bytes).await,
                    }
                }
                .await;
                if let (Err(error), Some(ack)) = (result, report.acks.get_mut(item.at)) {
                    *ack = EventAck::rejected(format!("save: {error}"), None);
                }
            }
            ack.send(report);
        });
    }

    /// Open what `document` refers to over the panel shown, read anew each time; a text without a
    /// file looks from the workspace. Example: a click on `panel:0b8e…` or `docs/x.md` in
    /// /w/app/gsdv-spec/ps/a.b/root.md -> that panel, or that file's text.
    pub fn open_reference(&self, document: Option<PathBuf>, link: &str) {
        let slot = self.workspace.slots.get(self.active_workspace());
        let Some(slot) = slot else {
            return;
        };
        let workspace = slot.data.path.clone();
        let trees = slot.workflow.tree.iter();
        let trees = trees.flat_map(|tree| std::iter::once(tree).chain(&tree.sub_workflows));
        let specs = trees
            .filter(|tree| !tree.is_virtual())
            .map(|tree| (tree.repo_path.clone(), workspace.join(&tree.spec_path)))
            .collect();
        let place = Place::new(workspace.clone(), document, specs);
        let link = link.to_owned();
        let Some(uuid) = refs::uuid_of(&link).map(str::to_owned) else {
            self.read_document(workspace, ShowHow::Over, move || {
                place.document(&link).ok_or(format!("{link}: no such file"))
            });
            return;
        };
        let events = self.events.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let read = crate::task::spawn_blocking(move || {
                let path = place
                    .panel(&uuid)
                    .ok_or_else(|| format!("no {} for this document", refs::repo_path(&uuid)))?;
                let bytes = fs::read(&path).map_err(|error| error.to_string())?;
                serde_json::from_slice::<SavedPanel>(&bytes).map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = events.send(match read {
                Ok(saved) => AppEvent::Panel(PanelAppEvent::Opened { workspace, saved }),
                Err(error) => AppEvent::ShowToast(format!("{link}: {error}"), ToastLevel::Error),
            });
        });
    }
}

/// Write the panel into the repository's working tree, for the user to commit. Example: ("/w",
/// Some("app"), "0b8e…") -> /w/app/gsdv-spec/.panels/0b8e….json.
async fn write_into_repository(
    workspace: &Path,
    repo: Option<String>,
    uuid: &str,
    bytes: Vec<u8>,
) -> Result<(), String> {
    let root = workspace.to_owned();
    let path = refs::repo_path(uuid);
    crate::task::spawn_blocking(move || {
        let repos = crate::workspace_repos::discover(&root);
        let repo = pick(&repos, repo.as_deref(), |repo| {
            repo.path.join(GSDV_SPEC_DIR).is_dir()
        })?;
        let path = repo.path.join(path);
        let write = || {
            fs::create_dir_all(path.parent().unwrap_or(&path))?;
            fs::write(&path, bytes)
        };
        write().map_err(|error: std::io::Error| format!("{}: {error}", path.display()))
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The repository a save goes to: the named one, else the only one with documents.
/// Example: (None, app and web both have documents) -> Err naming both.
pub(crate) fn pick<'a>(
    repos: &'a Repos,
    name: Option<&str>,
    has_documents: impl Fn(&Repo) -> bool,
) -> Result<&'a Repo, String> {
    if let Some(name) = name {
        let repo = repos.by_name(name).map_err(|error| error.to_string())?;
        return match has_documents(repo) {
            true => Ok(repo),
            false => Err(format!("repository {name} has no {GSDV_SPEC_DIR}")),
        };
    }
    let with: Vec<&Repo> = repos.list.iter().filter(|one| has_documents(one)).collect();
    match with.as_slice() {
        [one] => Ok(one),
        [] => Err(format!(
            "no repository of this workspace has a {GSDV_SPEC_DIR}"
        )),
        several => {
            let names: Vec<&str> = several.iter().map(|repo| repo.name.as_str()).collect();
            Err(format!(
                "several repositories have documents ({}): add --repo NAME",
                names.join(", ")
            ))
        }
    }
}
