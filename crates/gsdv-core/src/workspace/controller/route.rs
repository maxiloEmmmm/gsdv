use super::*;
/// A workspace history entry retaining its native location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppRoute<P> {
    pub workspace_index: usize,
    pub mode: CenterMode,
    pub spotlight: bool,
    pub page: P,
}
impl<P: Default> AppRoute<P> {
    pub fn remembered(index: usize, workspaces: &[WorkspaceViewData]) -> Self {
        Self {
            workspace_index: index,
            mode: workspaces
                .get(index)
                .map_or(CenterMode::Agent, |w| w.center_mode),
            spotlight: false,
            page: Default::default(),
        }
    }
    pub fn center_mode(&self) -> CenterMode {
        self.mode
    }
}
