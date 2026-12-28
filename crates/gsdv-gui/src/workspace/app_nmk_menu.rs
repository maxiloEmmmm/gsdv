//! What a right click in the desktop NMK view puts first in the quick actions panel
//! ([`app_quick`](super::app_quick)): the entries of the agent under the pointer, then those of the
//! view. What they are is core's ([`NmkView::menu`]).
use super::app_nmk_side::Hit;
use super::app_quick::Under;
use super::*;
use gsdv_core::nmk_view::NmkView;

impl GsdvGuiApp {
    /// Note what a right click on `view` was on. `hit` holds [`Hit::Menu`] when it was on an agent's
    /// row, [`Hit::DocMenu`] on a document's without one, `center` is where the center stands. Example: a right click on m1's row, or on m1's open
    /// terminal -> [Restart, New session…, Stop, Overview, Role settings, New NS, Pause workspace].
    pub(super) fn nmk_menu(
        &mut self,
        ui: &Ui,
        (view, center): (&egui::Response, Rect),
        model: &NmkView,
        hit: &mut Option<Hit>,
    ) {
        if !view.contains_pointer() || !ui.input(|input| input.pointer.secondary_clicked()) {
            return;
        }
        let at = ui.input(|input| input.pointer.interact_pos());
        let terminal = model
            .center
            .agent()
            .filter(|_| at.is_some_and(|at| center.contains(at)));
        let (agent, node) = match (terminal, hit.take()) {
            (Some(id), _) => (Some(id.to_owned()), None),
            (None, Some(Hit::Menu(id))) => (Some(id), None),
            (None, Some(Hit::DocMenu(node))) => (None, Some(node)),
            _ => (None, None),
        };
        let language = self.ctl.app_language;
        let on = (agent.as_deref(), node.as_deref());
        let tiles = super::app_quick_tiles::nmk_tiles(model, on, &self.nmk.ns, language);
        self.quick_under = Under::Tiles(tiles);
    }
}
