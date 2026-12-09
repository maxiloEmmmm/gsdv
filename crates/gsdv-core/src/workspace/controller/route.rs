use super::*;
/// A workspace history entry retaining its native location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppRoute<P> {
    /// Workspace shown by this entry; [`NO_WORKSPACE`] before any workspace opens.
    pub workspace: WorkspaceId,
    pub mode: CenterMode,
    pub spotlight: bool,
    pub page: P,
}
impl<P: Default> AppRoute<P> {
    /// Route to a workspace's last page. Example: entry 1 left in Editor -> `{ ws1, Editor }`.
    pub fn remembered<D: Default>(index: usize, slots: &[WorkspaceSlot<D>]) -> Self {
        Self {
            workspace: slots.get(index).map_or(NO_WORKSPACE, |slot| slot.id),
            mode: slots
                .get(index)
                .map_or(CenterMode::Agent, |slot| slot.data.center_mode),
            spotlight: false,
            page: Default::default(),
        }
    }
    pub fn center_mode(&self) -> CenterMode {
        self.mode
    }
}
