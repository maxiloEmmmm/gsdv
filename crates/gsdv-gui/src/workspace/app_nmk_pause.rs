//! The workspace pause across the top of the desktop NMK view, one line high.
use super::app_nmk_side::Hit;
use super::*;
use egui::Align2;
use egui_antd::{IconColors, IconStyle, OfficialIcon};

/// Height of the line in points.
const HEIGHT: f32 = 32.0;

/// Who paused and why, what that stops, and 「确认恢复」 at the right. What does not fit is cut; the
/// pointer over it shows all. Example: m1:k13 halted for a full disk -> "(!) NMK paused by m1:k13:
/// disk full  Every M and K is stopped; nothing lands and no test starts  [Confirm resume]".
pub(super) fn pause_line(
    ui: &mut Ui,
    pause: &gsdv_core::nmk_ledger::EnvironmentPause,
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    let size = Vec2::new(ui.available_width(), HEIGHT);
    let (area, over) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(area, 6.0, theme::danger_soft());
    let inner = area.shrink2(Vec2::new(10.0, 0.0));
    let mut right = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::right_to_left(Align::Center)),
    );
    let label = i18n::text(language, "Confirm resume");
    let button = egui_antd::Button::primary(label).size(egui_antd::Size::Small);
    if right.add(button).clicked() {
        *hit = Some(Hit::Resume);
    }
    let end = right.min_rect().left() - 12.0;
    let middle = inner.center().y;
    if let Some(icon) = OfficialIcon::find("exclamation-circle", IconStyle::Filled) {
        let place =
            Rect::from_center_size(egui::pos2(inner.left() + 7.0, middle), Vec2::splat(14.0));
        icon.paint(ui, place, IconColors::solid(theme::danger()));
    }
    let note = i18n::text(
        language,
        "Every M and K is stopped; nothing lands and no test starts",
    );
    let line = pause.line(language);
    let mut left = inner.left() + 22.0;
    for (text, ink) in [(line.as_str(), theme::text()), (note, theme::muted())] {
        let galley = super::app_nmk_overview::line(ui, text, 13.0, ink, (end - left).max(1.0));
        let place = Align2::LEFT_CENTER.anchor_size(egui::pos2(left, middle), galley.size());
        left = place.right() + 12.0;
        ui.painter().galley(place.min, galley, ink);
        if left >= end {
            break;
        }
    }
    egui_antd::hint(over, &format!("{line}\n{note}"));
    ui.add_space(6.0);
}
