//! A click on a figure in a text or panel shows it over the whole screen. A press that moves is a
//! drag and stays one; what a click does inside a figure (legend, selecting, folding) it does there.
use super::*;
use gsdv_core::panel::figure::Figure;
use gsdv_core::panel::host::PanelUiCommand;

/// A figure on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum FigureRef {
    /// A fenced block: its workbench (a preview, or a panel's Markdown block) and ID.
    Fence {
        /// The workbench key, e.g. "/w/docs/a.md".
        key: String,
        /// The block's ID.
        id: u64,
    },
    /// A panel's own chart block, by its content revision.
    Chart(u64),
}

/// The mouse button on a figure.
#[derive(Debug, Default)]
pub(super) struct FigureClick {
    /// Pressed on one without browsing of its own, at (column, row).
    pressed: Option<(FigureRef, (u16, u16))>,
    /// Clicked: to be opened.
    clicked: Option<FigureRef>,
}

impl FigureClick {
    /// The button went down on `figure`.
    pub(super) fn press(&mut self, figure: FigureRef, x: u16, y: u16) {
        self.pressed = Some((figure, (x, y)));
    }

    /// `figure` was clicked, e.g. released where it was pressed.
    pub(super) fn click(&mut self, figure: FigureRef) {
        self.clicked = Some(figure);
    }

    /// Follow the pointer after a press. Example: released on the same cell -> clicked; moved to
    /// another one first -> nothing.
    pub(super) fn follow(&mut self, event: &MouseEvent) {
        let at = (event.column, event.row);
        match event.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                self.pressed.take_if(|(_, from)| *from != at);
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if let Some((figure, from)) = self.pressed.take()
                    && from == at
                {
                    self.clicked = Some(figure);
                }
            }
            _ => {}
        }
    }
}

impl TuiState {
    /// Open the figure clicked since the last call. Example: a click on a Mermaid block of a.md ->
    /// ShowFigure with its source, looked up from a.md.
    pub(super) fn open_clicked_figure(&mut self, app: &WorkspaceApp) {
        let command = match self.figure_click.clicked.take() {
            None => return,
            Some(FigureRef::Chart(rev)) => PanelUiCommand::ShowChart(rev),
            Some(FigureRef::Fence { key, id }) => {
                let Some((info, source)) =
                    self.fenced_blocks_mut(&key).and_then(|all| all.figure(id))
                else {
                    return;
                };
                let document = if key.starts_with(PANEL_CHART_PREFIX) {
                    let panel = app
                        .ctl
                        .active_workspace_panels()
                        .and_then(|all| all.active());
                    panel
                        .and_then(|panel| panel.document.as_ref())
                        .map(|one| one.path.clone())
                } else {
                    let item = self.markdown_workbenches.items.get(&key);
                    item.and_then(|item| item.markdown_file.clone())
                };
                PanelUiCommand::ShowFigure(Figure {
                    info,
                    source,
                    document,
                })
            }
        };
        app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Panel(
            gsdv_core::panel::host::PanelAppEvent::Ui(command),
        )));
    }

    /// Give the full-screen figure the wheel and the keys without its `keys` badge.
    pub(super) fn focus_full_figure(&mut self) {
        if !self.panel_view.full {
            return;
        }
        let region = self.hit_regions.iter().find_map(|hit| match &hit.left {
            Some(HitAction::ChartArea(region)) => Some((region.key.clone(), region.id)),
            _ => None,
        });
        if region.is_some() {
            self.markdown_workbenches.chart_pointer.focused = region;
        }
    }
}
