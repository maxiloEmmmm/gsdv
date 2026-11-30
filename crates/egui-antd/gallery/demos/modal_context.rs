//! Controlled modal examples corresponding to the official hooks and destroyAll demos.
use egui::{Id, Ui};
use egui_antd::{
    Button, ConfirmOptions, DialogAction, IconStyle, OfficialIcon, Status, TextKind, modal_confirm,
    typography,
};
use std::time::Duration;

/// Per-instance state retained by the gallery. Example: three timed confirmations share a presented stack.
#[derive(Clone, Default)]
struct State {
    /// Pending launch time for the next static confirmation.
    next: Option<f64>,
    /// Number of timed openings dispatched in this invocation.
    launched: usize,
    /// Visibility of the three independent confirmations.
    windows: [bool; 3],
    /// Which scoped confirmation or notice is active.
    notice: Option<usize>,
    /// Last decision from the scoped confirmation.
    decision: Option<bool>,
}

/// Render the official timed stack and scoped notices. Example: destroy all clears three open windows in one click.
pub(crate) fn show(ui: &mut Ui, id: Id) {
    let scope = egui::UiStackInfo::default().with_tag_value("reachable", "Light");
    ui.scope_builder(egui::UiBuilder::new().ui_stack_info(scope), |ui| {
        show_scoped(ui, id)
    });
}

/// Read context at the holder before constructing the detached overlay. Example: a sibling tag resolves to None.
fn show_scoped(ui: &mut Ui, id: Id) {
    let mut state = ui
        .ctx()
        .data_mut(|d| d.get_temp::<State>(id))
        .unwrap_or_default();
    let now = ui.input(|i| i.time);
    if ui.add(Button::new("Open three confirmations")).clicked() {
        state.next = Some(now);
        state.launched = 0;
    }
    while let Some(deadline) = state.next
        && now >= deadline
    {
        state.windows[state.launched] = true;
        state.launched += 1;
        state.next = (state.launched < 3).then_some(deadline + 0.5);
    }
    if let Some(next) = state.next {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64((next - now).max(0.0)));
    }
    ui.horizontal(|ui| {
        for (i, label) in ["Confirm", "Warning", "Info", "Error"].iter().enumerate() {
            if ui.add(Button::new(*label)).clicked() {
                state.notice = Some(i);
                state.decision = None;
            }
        }
    });
    let mut destroy = false;
    for i in 0..3 {
        let mut options = ConfirmOptions::confirm();
        options.icon = OfficialIcon::find("exclamation-circle", IconStyle::Outlined);
        if modal_confirm(
            ui.ctx(),
            id.with(i),
            &mut state.windows[i],
            "",
            options,
            |ui| ui.add(Button::new("Click to destroy all")).clicked(),
        )
        .is_some_and(|r| r.inner)
        {
            destroy = true;
        }
    }
    if destroy {
        state.windows.fill(false);
        state.next = None;
        ui.ctx().request_repaint();
    }
    if let Some(i) = state.notice {
        let mut open = true;
        let options = match i {
            0 => ConfirmOptions::confirm(),
            1 => ConfirmOptions::notice(Status::Warning),
            2 => ConfirmOptions::notice(Status::Info),
            _ => ConfirmOptions::notice(Status::Error),
        };
        // Bind the body to the provider surrounding the dialog host. Sibling scopes have no access.
        let lookup = |key| {
            ui.stack()
                .iter()
                .find_map(|s| s.tags().get_downcast::<&'static str>(key).copied())
                .unwrap_or("null")
        };
        let reachable = lookup("reachable");
        let unreachable = lookup("unreachable");
        let result = modal_confirm(
            ui.ctx(),
            id.with("scoped"),
            &mut open,
            "Use Hook!",
            options,
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                typography(ui, TextKind::Body, format!("Reachable: {reachable}!"));
                typography(ui, TextKind::Body, format!("Unreachable: {unreachable}!"));
            },
        );
        if !open {
            state.notice = None;
            if i == 0 {
                state.decision =
                    Some(result.is_some_and(|r| r.action == Some(DialogAction::Confirm)));
            }
        }
    }
    if let Some(confirmed) = state.decision {
        typography(ui, TextKind::Body, format!("Confirmed: {confirmed}"));
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
}
