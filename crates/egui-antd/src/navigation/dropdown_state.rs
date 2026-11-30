use egui::{Id, Response, Ui, UiBuilder};

use super::{
    DropdownChanges, DropdownItem, DropdownOptions, DropdownSelection, dropdown_is_open,
    show_dropdown,
};

/// State for the lifetime of one custom Dropdown body.
pub struct DropdownPopupState<T> {
    /// Value initialized the first time the popup opens.
    value: Option<T>,
    /// Changes when an accepted close destroys the body, resetting its widget identities.
    mount: u64,
    /// Frame that last drew the popup body, including any draw owned by a parent portal.
    last_drawn: Option<u64>,
}

impl<T> Default for DropdownPopupState<T> {
    /// Begin with no mounted body. Example: `DropdownPopupState::<String>::default()`.
    fn default() -> Self {
        Self {
            value: None,
            mount: 0,
            last_drawn: None,
        }
    }
}

impl<T> DropdownPopupState<T> {
    /// Inspect the mounted value. Example: after reopening a retained editor, read its draft.
    pub fn get(&self) -> Option<&T> {
        self.value.as_ref()
    }

    /// Release the mounted value on a committed dismissal. Example: reopening creates an empty editor.
    pub fn dismiss(&mut self, destroy: bool) {
        if destroy && self.value.take().is_some() {
            self.mount = self.mount.wrapping_add(1);
        }
    }

    /// Draw a single mount using its stable identities. Example: closing one editor leaves another untouched.
    fn draw(
        &mut self,
        ui: &mut Ui,
        id: Id,
        init: impl FnOnce() -> T,
        render: impl FnOnce(&mut Ui, &mut T),
    ) {
        self.last_drawn = Some(ui.ctx().cumulative_frame_nr());
        let value = self.value.get_or_insert_with(init);
        ui.scope_builder(
            UiBuilder::new().scope_id(id.with(("dropdown-content", self.mount))),
            |ui| render(ui, value),
        );
    }
}

/// Draw a custom dropdown with owned body state. Example: initialize a draft and draw an Input and the default menu.
#[allow(clippy::too_many_arguments)]
pub fn dropdown_with_popup_state<T>(
    ui: &mut Ui,
    trigger: &Response,
    items: &[DropdownItem<'_>],
    options: DropdownOptions,
    open: Option<bool>,
    selection: DropdownSelection<'_>,
    state: &mut DropdownPopupState<T>,
    init: impl FnOnce() -> T,
    render: impl FnOnce(&mut Ui, &mut T, &mut dyn FnMut(&mut Ui)),
) -> DropdownChanges {
    let id = egui::Popup::default_response_id(trigger);
    let frame = ui.ctx().cumulative_frame_nr();
    if state
        .last_drawn
        .is_some_and(|seen| frame.saturating_sub(seen) > 1)
    {
        state.dismiss(options.destroy_on_hidden);
    }
    let mut content = Some((init, render));
    let mut show = |ui: &mut Ui, menu: &mut dyn FnMut(&mut Ui)| {
        if let Some((init, render)) = content.take() {
            state.draw(ui, id, init, |ui, state| render(ui, state, menu));
        }
    };
    let changes = show_dropdown(
        ui,
        trigger,
        items,
        options,
        open,
        selection,
        Some(&mut show),
        None,
    );
    let expanded =
        !options.disabled && trigger.enabled() && open.unwrap_or_else(|| dropdown_is_open(ui, id));
    if !expanded {
        state.dismiss(options.destroy_on_hidden);
    }
    changes
}
