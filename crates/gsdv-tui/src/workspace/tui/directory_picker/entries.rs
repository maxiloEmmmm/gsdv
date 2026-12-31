//! Directory listing and creation performed on the workspace background runtime.

use super::*;
use std::path::Component;
use tokio::io::AsyncWriteExt;

/// Kind of entry created by a directory action, e.g. New markdown creates a .md file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace::app) enum EntryKind {
    /// A new directory.
    Folder,
    /// A Markdown file with an initial heading.
    Markdown,
}

/// Surface to refresh after creation, e.g. a new folder in the workspace picker.
#[derive(Clone, Debug)]
pub(in crate::workspace::app) enum Owner {
    /// The Dir browser and the parent row that opened the form.
    Browser {
        /// Stable workspace path for matching asynchronous results.
        workspace: PathBuf,
        /// Outline key of the folder.
        key: PathBuf,
        /// Column containing that key.
        depth: usize,
    },
    /// Destination of a folder created from the picker.
    Picker {
        /// Modal that opened the form.
        id: uiloop::OverlayId,
        /// Contents column in which the new folder belongs.
        column: usize,
    },
}

/// Result sent back to the application event loop rather than mutating the UI from a task.
#[derive(Debug)]
pub(in crate::workspace::app) enum Event {
    /// Contents of a selected directory.
    Listed {
        /// Picker instance that requested this listing.
        id: uiloop::OverlayId,
        /// Monotonic request number within the picker.
        request: u64,
        /// Folder entries or an error to render in the column.
        result: Result<Vec<PathBuf>, String>,
    },
    /// A user's requested filesystem change completed.
    Created {
        /// Surface that asked for the change.
        owner: Owner,
        /// Kind of item created.
        kind: EntryKind,
        /// Absolute new path or an error to show the user.
        result: Result<PathBuf, String>,
    },
}

/// List a selected folder off the event loop, e.g. a read-only directory shows an error row.
pub(super) fn list(app: &WorkspaceApp, id: uiloop::OverlayId, request: u64, path: PathBuf) {
    let tx = app.app_event_tx.clone();
    gsdv_core::task::spawn_on(&app.ctl.workspace.background_runtime, async move {
        let result = list_folders(&path).await.map_err(|error| error.to_string());
        let _ = tx.send(AppEvent::TuiDirectory(Event::Listed {
            id,
            request,
            result,
        }));
    });
}

/// Read only the immediate subdirectories. Example: README.md is skipped.
async fn list_folders(path: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut children = tokio::fs::read_dir(path).await?;
    let mut folders = Vec::new();
    while let Some(entry) = children.next_entry().await? {
        let Ok(kind) = entry.file_type().await else {
            continue;
        };
        if kind.is_dir()
            || (kind.is_symlink()
                && tokio::fs::metadata(entry.path())
                    .await
                    .is_ok_and(|meta| meta.is_dir()))
        {
            folders.push(entry.path());
        }
    }
    folders.sort_unstable();
    Ok(folders)
}

/// Build the filename prompt used by the browser and picker, e.g. New folder → Name.
pub(super) fn create_form(
    parent: PathBuf,
    owner: Owner,
    kind: EntryKind,
    app: &WorkspaceApp,
) -> FormDialog {
    let tr = |key| i18n::text(app.ctl.app_language, key);
    FormDialog {
        title: tr(match kind {
            EntryKind::Folder => "Create New Folder",
            EntryKind::Markdown => "Create New Markdown File",
        })
        .into(),
        fields: vec![FormField::Text {
            label: tr("Name").into(),
            value: String::new(),
        }],
        active: 0,
        submit: FormSubmit::CreateDirectoryEntry {
            parent,
            owner,
            kind,
        },
        second_submit: None,
        error: None,
    }
}

/// Validate one entry name before any I/O; the error is an i18n key.
///
/// Example: Notes → Notes.md, ../Notes → `Err("Enter a single file or folder name.")`.
pub(in crate::workspace::app::tui_runtime) fn entry_name(
    name: &str,
    kind: EntryKind,
) -> Result<String, &'static str> {
    let name = name.trim();
    if name.contains(['/', '\\'])
        || !matches!(
            Path::new(name).components().next(),
            Some(Component::Normal(_))
        )
    {
        return Err("Enter a single file or folder name.");
    }
    if kind == EntryKind::Markdown
        && !Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
    {
        Ok(format!("{name}.md"))
    } else {
        Ok(name.into())
    }
}

/// Create a child without overwriting an existing file, e.g. Notes.md gets an initial heading.
async fn create(path: &Path, kind: EntryKind) -> std::io::Result<()> {
    if kind == EntryKind::Folder {
        return tokio::fs::create_dir(path).await;
    }
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .await?;
    let title = path.file_stem().unwrap_or_default().to_string_lossy();
    if let Err(error) = file.write_all(format!("# {title}\n").as_bytes()).await {
        drop(file);
        let _ = tokio::fs::remove_file(path).await;
        return Err(error);
    }
    Ok(())
}

/// Start a create operation through the workspace runtime, e.g. clicking Submit creates Notes.md.
pub(in crate::workspace::app::tui_runtime) fn spawn_create(
    app: &WorkspaceApp,
    path: PathBuf,
    owner: Owner,
    kind: EntryKind,
) {
    let tx = app.app_event_tx.clone();
    gsdv_core::task::spawn_on(&app.ctl.workspace.background_runtime, async move {
        let result = create(&path, kind)
            .await
            .map(|()| path)
            .map_err(|error| error.to_string());
        let _ = tx.send(AppEvent::TuiDirectory(Event::Created {
            owner,
            kind,
            result,
        }));
    });
}
