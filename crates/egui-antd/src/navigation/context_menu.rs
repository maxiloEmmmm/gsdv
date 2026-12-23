//! Closure-based dropdown menus for actions assembled while rendering.
use super::*;

/// Open an action menu at a secondary click. Example: a workspace row opens its commands.
pub fn context_menu<R>(
    ui: &Ui,
    target: &Response,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<egui::InnerResponse<R>> {
    let frame = picker_popup_frame(ui);
    let target = target.interact(Sense::click());
    egui::Popup::context_menu(&target)
        .frame(frame)
        .show(|ui| menu_content(ui, target.layer_id, content))
}

/// One menu for a whole `area`, opened at the pointer in the frame `open` is true, whatever widget
/// is there. Example: a right click on empty space and one on a button of a view -> the same menu.
pub fn context_menu_over<R>(
    ui: &Ui,
    area: &Response,
    open: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<egui::InnerResponse<R>> {
    let frame = picker_popup_frame(ui);
    egui::Popup::context_menu(area)
        .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
        .frame(frame)
        .show(|ui| menu_content(ui, area.layer_id, content))
}

/// Add an action row. Example: `menu_action(ui, "Copy").clicked()` invokes Copy.
pub fn menu_action(ui: &mut Ui, label: impl AsRef<str>) -> Response {
    action_row(ui, DropdownItem::new(label.as_ref()), None, false)
}

/// Add a destructive command. Example: a Delete entry uses the themed error color.
pub fn menu_danger(ui: &mut Ui, label: impl AsRef<str>) -> Response {
    let mut item = DropdownItem::new(label.as_ref());
    item.danger = true;
    action_row(ui, item, None, false)
}

/// Add a selectable action. Example: the current effort level receives the selected fill.
pub fn menu_option(ui: &mut Ui, selected: bool, label: impl AsRef<str>) -> Response {
    action_row(ui, DropdownItem::new(label.as_ref()), Some(selected), false)
}

/// Add a nested action menu. Example: hovering Effort opens its available levels.
pub fn submenu<R>(
    ui: &mut Ui,
    label: impl AsRef<str>,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<egui::InnerResponse<R>> {
    let target = action_row(ui, DropdownItem::new(label.as_ref()), None, true);
    let frame = picker_popup_frame(ui);
    // SubMenu owns keyboard traversal and pointer handoff. Suppress its default
    // frame so the nested and root surfaces share the same Ant dropdown paint.
    let config = egui::containers::menu::MenuConfig::new().style(|style: &mut egui::Style| {
        style.spacing.menu_margin = egui::Margin::ZERO;
        style.visuals.window_fill = Color32::TRANSPARENT;
        style.visuals.window_stroke = Stroke::NONE;
        style.visuals.popup_shadow = egui::epaint::Shadow::NONE;
    });
    egui::containers::menu::SubMenu::new()
        .config(config)
        .show(ui, &target, |ui| {
            frame
                .show(ui, |ui| menu_content(ui, target.layer_id, content))
                .inner
        })
}

/// Cap tall menus to the screen and keep their rows together; the space a popup has is what it
/// took in the last frame, so a menu with more rows than then has to grow. Example: a long tab
/// menu scrolls.
fn menu_content<R>(ui: &mut Ui, parent: egui::LayerId, content: impl FnOnce(&mut Ui) -> R) -> R {
    register(ui.ctx(), ui.layer_id(), Some(parent), PopupType::Dropdown);
    ui.spacing_mut().item_spacing.y = 0.0;
    let height = (ui.ctx().content_rect().height() - 16.0).max(32.0);
    crate::AntScrollArea::vertical()
        .id_salt("action-scroll")
        .max_height(height)
        .min_scrolled_height(height)
        .show(ui, content)
        .inner
}

/// Measure the label before drawing the shared dropdown row. Example: a submenu reserves arrow space.
fn action_row(
    ui: &mut Ui,
    item: DropdownItem<'_>,
    selected: Option<bool>,
    nested: bool,
) -> Response {
    let metrics = ThemeMetrics::current(ui);
    let text = layout_label(ui, item.label, metrics.font(Size::Middle));
    let width = (text.width + if nested { 36.0 } else { 24.0 }).max(120.0);
    let (space, response) =
        ui.allocate_at_least(vec2(width, metrics.height(Size::Middle)), Sense::click());
    paint_dropdown_row(
        ui,
        space,
        response,
        item,
        Role::MenuItem,
        selected,
        nested,
        None,
    )
}
