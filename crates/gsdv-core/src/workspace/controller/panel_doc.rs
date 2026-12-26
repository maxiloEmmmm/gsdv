//! A document of the NMK view in a panel beside the agent: a click on a row of the 文档 tab shows
//! its text over the open panel, so the terminal in the center stays. It follows the document as the
//! workflow is loaded again. Editing takes the center, where the editor is. A figure clicked in any
//! text shows over the whole screen the same way.
use super::*;
use crate::nmk_view::NmkAction;
use crate::panel::figure::Figure;
use crate::panel::host::{PanelUiCommand, ShowHow};
use crate::panel::model::{BlockBuffer, Followed, ShownDocument};
use crate::panel::protocol::BlockKind;

impl WorkspaceController {
    /// Do what a panel command about a document asks for; false for any other command.
    /// Example: ShowDocument("shop#p1/t1") -> its panel, true; Hide("plan") -> false.
    pub(super) fn handle_document_command(&mut self, command: &PanelUiCommand) -> bool {
        match command {
            PanelUiCommand::ShowDocument(node) => {
                if !self.show_doc(node) {
                    let loading = i18n::text(self.app_language, "Loading...");
                    self.push_toast(loading, ToastLevel::Info);
                }
            }
            PanelUiCommand::EditDocument(node) => {
                let Some(path) = self.current_workspace().map(|one| one.path.clone()) else {
                    return true;
                };
                let work = self.panels.uncover(&path);
                self.panel_documents_changed(&path, work);
                self.edit_document = Some(node.clone());
                let open = NmkAction::OpenDoc(node.clone());
                self.queue_app_event(AppEvent::Nmk(RuntimeEvent::Action(path, open)));
            }
            PanelUiCommand::OpenDocumentAgent(node) => {
                let index = self.active_workspace();
                if let Some(slot) = self.workspace.slots.get(index) {
                    let open = NmkAction::OpenNode {
                        ns: slot.data.nmk_settings.place.ns.clone(),
                        node: node.clone(),
                    };
                    let path = slot.data.path.clone();
                    self.queue_app_event(AppEvent::Nmk(RuntimeEvent::Action(path, open)));
                }
            }
            PanelUiCommand::ShowFile(path) => {
                if let Some(workspace) = self.current_workspace().map(|one| one.path.clone()) {
                    let path = workspace.join(path);
                    self.read_document(workspace, ShowHow::Alone, move || Ok(path));
                }
            }
            PanelUiCommand::OpenReference { document, link } => {
                self.open_reference(document.clone(), link);
            }
            PanelUiCommand::ShowFigure(figure) => self.show_figure(figure.clone()),
            PanelUiCommand::ShowChart(rev) => {
                let panel = self.active_workspace_panels().and_then(|all| all.visible());
                let block = panel.and_then(|panel| panel.block_of(*rev));
                if let Some(block) = block
                    && let (BlockKind::Chart(chart), BlockBuffer::Chart(rows)) =
                        (&block.kind, &block.buffer)
                {
                    self.show_figure(Figure::of_chart(chart, rows.rows.iter()));
                }
            }
            _ => return false,
        }
        true
    }

    /// Show `figure` over the whole screen once the files it names are read. Example: a click on a
    /// ```mermaid file=d/a.mmd block -> that diagram alone; Esc -> back to the text.
    fn show_figure(&self, figure: Figure) {
        let Some(workspace) = self.current_workspace().map(|one| one.path.clone()) else {
            return;
        };
        let title = i18n::text(self.app_language, "Full screen · Esc closes").to_owned();
        let events = self.events.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let root = workspace.clone();
            let markdown = crate::task::spawn_blocking(move || figure.markdown(root)).await;
            if let Ok(markdown) = markdown {
                let _ = events.send(AppEvent::Panel(PanelAppEvent::Figure {
                    workspace,
                    title,
                    markdown,
                }));
            }
        });
    }

    /// Whether the center's document `node` is to be edited right away; true once. Example: 「编辑」
    /// in the panel of "shop#p1/t1" -> true when that document is in the center.
    pub fn take_document_edit(&mut self, node: &str) -> bool {
        self.edit_document
            .take_if(|wanted| wanted == node)
            .is_some()
    }

    /// The user opened `agent`, whose document is `node`, in the center of `workspace`: what shows
    /// beside it becomes that agent's. Example: n5's document shows, n6 is opened -> n6's document;
    /// a panel of n5 shows -> the latest one of n6, without one its document; nothing shows, or m1
    /// has no panel -> as it was.
    pub(super) fn panels_follow_agent(
        &mut self,
        workspace: &Path,
        agent: &str,
        node: Option<&str>,
    ) {
        if self
            .current_workspace()
            .is_none_or(|one| one.path != workspace)
        {
            return;
        }
        let terminal = format!("agent:{agent}");
        match (self.panels.follow(workspace, &terminal, node), node) {
            (Followed::Panel(work), _) => self.panel_documents_changed(workspace, work),
            (Followed::Document { stands_in }, Some(node)) => {
                if self.show_doc(node) && stands_in {
                    self.panels.stand_in(workspace);
                }
            }
            _ => {}
        }
    }

    /// Show the document of `node` with 「编辑」, 「Agent」 (its N) and, for a repository shown as one with its only
    /// project, the other one's button; false while the documents are still being read. Example:
    /// "shop#p1/t1" -> panel "shop / 导出", true.
    fn show_doc(&mut self, node: &str) -> bool {
        self.edit_document = None;
        let index = self.active_workspace();
        let Some(path) = self.current_workspace().map(|one| one.path.clone()) else {
            return false;
        };
        let model = self.workspace.nmk_view_model(&path);
        let (Some(model), Some((requirement, text))) =
            (model, self.workspace.nmk_doc_text(index, node))
        else {
            return false;
        };
        let label = |text| i18n::text(self.app_language, text).to_owned();
        let edit = PanelUiCommand::EditDocument(node.to_owned());
        let agent = PanelUiCommand::OpenDocumentAgent(node.to_owned());
        let mut buttons = vec![(label("Edit"), edit), (label("Agent"), agent)];
        if let Some((name, twin)) = model.twin_document(node) {
            let show = PanelUiCommand::ShowDocument(twin.to_owned());
            buttons.push((label(name), show));
        }
        let document = ShownDocument {
            node: Some(node.to_owned()),
            path: path.join(&requirement.document),
            buttons,
        };
        let (title, text) = (model.doc_title(node), text.to_owned());
        let now = Instant::now();
        let work = self.panels.show_document(&path, document, title, text, now);
        self.panel_documents_changed(&path, work);
        true
    }

    /// Bring the shown documents to their texts as just loaded; a file outside the document tree
    /// is read again. Example: n1 wrote a step -> the panel has it; a node that is gone -> its last
    /// text stays.
    pub(super) fn refresh_doc_panel(&mut self, index: usize) {
        let Some(path) = self.workspace.slots.get(index).map(|slot| &slot.data.path) else {
            return;
        };
        let path = path.clone();
        let panels = self.panels.workspace(&path);
        let shown = panels
            .into_iter()
            .flat_map(WorkspacePanels::shown_documents);
        for document in shown.cloned().collect::<Vec<_>>() {
            let Some(node) = &document.node else {
                let file = document.path.clone();
                self.read_document(path.clone(), ShowHow::Refresh, move || Ok(file));
                continue;
            };
            let Some((_, text)) = self.workspace.nmk_doc_text(index, node) else {
                continue;
            };
            let now = Instant::now();
            let work = self.panels.update_document(&path, &document, text, now);
            self.panel_documents_changed(&path, work);
        }
    }

    /// Read the Markdown file `locate` finds and show it; `locate` runs off the UI thread too.
    /// Example: Ok("/w/gsdv-spec/docs/a.md") -> the panel "docs/a.md"; Err("…") -> a toast, but
    /// none for a refresh: the last text stays.
    pub(super) fn read_document(
        &self,
        workspace: PathBuf,
        how: ShowHow,
        locate: impl FnOnce() -> Result<PathBuf, String> + Send + 'static,
    ) {
        let events = self.events.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let read = crate::task::spawn_blocking(move || {
                let path = locate()?;
                let text = fs::read_to_string(&path)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                Ok((path, text))
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = events.send(match read {
                Ok((path, text)) => AppEvent::Panel(PanelAppEvent::Document {
                    title: crate::panel::doc_file::title(&path),
                    document: ShownDocument {
                        node: None,
                        path,
                        buttons: Vec::new(),
                    },
                    workspace,
                    text,
                    how,
                }),
                Err(_) if how == ShowHow::Refresh => return,
                Err(error) => AppEvent::ShowToast(error, ToastLevel::Error),
            });
        });
    }

    /// Follow a change of what covers the panels: the modal layer, the frame, background work.
    fn panel_documents_changed(&mut self, workspace: &Path, work: Vec<PanelWork>) {
        self.sync_live_panel_overlay();
        self.render_dirty = true;
        for item in work {
            self.dispatch_panel_work(workspace.to_path_buf(), item);
        }
    }
}
