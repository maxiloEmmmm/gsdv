//! The NS on top of the left part of the desktop NMK view, as tabs of two lines: the main
//! dialogue's state and the name, under it the counts and alarm marks. Up to two rows of tabs;
//! beyond that the chosen NS's row and one other, scrolled with the wheel or the counts of hidden
//! NS at the right end ([`NsLines`]).
use super::app_nmk::NmkGui;
use super::app_nmk_overview::{line, put};
use super::app_nmk_side::{Hit, hides_bar, live_color, live_icon};
use super::*;
use egui::{Align2, CornerRadius, FontId, Sense, pos2, vec2};
use egui_antd::{IconColors, IconStyle, OfficialIcon};
use gsdv_core::nmk_view::{NmkView, NsLines, NsView};

/// Height of a tab in points.
const HEIGHT: f32 = 46.0;
/// Space left and right inside a tab.
const PAD: f32 = 10.0;
/// Width of the state icon with its gap; the counts start under the name.
const ICON: f32 = 20.0;
/// Width kept at the right end for the counts of hidden NS.
const MORE: f32 = 44.0;
/// Text size of a name.
const NAME: f32 = 14.0;
/// Text size of the counts.
const COUNTS: f32 = 12.0;
/// Points of the wheel that scroll one row of tabs.
const WHEEL: f32 = 40.0;

/// Paint the tabs and report a click into `hit`. Example: Main (chosen) and search -> "✓ Main"
/// over "?2 Δ1", highlighted and underlined, then "Ⅱ search" over "?0 Δ0".
pub(super) fn ns_tabs(ui: &mut Ui, model: &NmkView, state: &mut NmkGui, hit: &mut Option<Hit>) {
    let width = ui.available_width() - 8.0;
    let texts: Vec<_> = model
        .ns
        .iter()
        .map(|ns| tab_text(ui, ns, ns.id == state.ns, width - ICON - 2.0 * PAD))
        .collect();
    let widths: Vec<f32> = texts
        .iter()
        .map(|(name, counts)| name.size().x.max(counts.size().x) + ICON + 2.0 * PAD)
        .collect();
    let chosen = model
        .ns
        .iter()
        .position(|ns| ns.id == state.ns)
        .unwrap_or(0);
    let shown = NsLines::new(&widths, width, MORE, chosen, &mut state.ns_scroll);
    // An open agent of another NS than the chosen one marks its tab.
    let center = model.center_ns();
    let size = vec2(width, HEIGHT * shown.lines.len() as f32);
    let (area, over) = ui.allocate_exact_size(size, Sense::hover());
    for (row, line) in shown.lines.iter().enumerate() {
        let mut left = area.left();
        for at in line.clone() {
            let place = pos2(left, area.top() + HEIGHT * row as f32);
            let rect = Rect::from_min_size(place, vec2(widths[at], HEIGHT));
            tab(
                ui,
                rect,
                &model.ns[at],
                texts[at].clone(),
                at == chosen,
                hit,
            );
            if at != chosen && center == Some(model.ns[at].id.as_str()) {
                hides_bar(ui, rect);
            }
            if state.keys.on(&Hit::Ns(model.ns[at].id.clone())) {
                super::app_nmk_keys::mark(ui, rect);
            }
            left = rect.right();
        }
    }
    let rows = shown.lines.len() as f32;
    for (count, icon, top, by) in [
        (shown.before, "up", 0.0, -1),
        (shown.after, "down", rows - 1.0, 1),
    ] {
        if count > 0 {
            let place = pos2(area.right() - MORE, area.top() + HEIGHT * top);
            let rect = Rect::from_min_size(place, vec2(MORE, HEIGHT));
            if more(ui, rect, icon, count).clicked() {
                state.ns_scroll = state.ns_scroll.saturating_add_signed(by);
            }
        }
    }
    if shown.before + shown.after > 0 && over.contains_pointer() {
        state.ns_wheel -= ui.input(|input| input.smooth_scroll_delta().y);
        let by = (state.ns_wheel / WHEEL).trunc();
        state.ns_wheel -= by * WHEEL;
        state.ns_scroll = state.ns_scroll.saturating_add_signed(by as isize);
    }
}

/// The two texts of a tab, the name cut to `width`: Δ counts open changes (the UI fonts have no
/// ↻), then the marks. Example: Main stalled -> ("Main", "?2 Δ1 !").
fn tab_text(ui: &Ui, ns: &NsView, on: bool, width: f32) -> (Arc<egui::Galley>, Arc<egui::Galley>) {
    let ink = if on { theme::primary() } else { theme::text() };
    let mut counts = egui::text::LayoutJob::default();
    let text = format!("?{} Δ{}", ns.pending.len(), ns.in_flight.len());
    for (text, ink) in [
        (text, theme::muted()),
        (format!(" {}", ns.marks()), theme::warning()),
    ] {
        let format = egui::TextFormat::simple(FontId::proportional(COUNTS), ink);
        counts.append(text.trim_end(), 0.0, format);
    }
    let counts = ui.painter().layout_job(counts);
    (line(ui, &ns.label, NAME, ink, width), counts)
}

/// One tab in `rect`: a click opens its NS, a right click is its main dialogue's menu.
fn tab(
    ui: &mut Ui,
    rect: Rect,
    ns: &NsView,
    (name, counts): (Arc<egui::Galley>, Arc<egui::Galley>),
    on: bool,
    hit: &mut Option<Hit>,
) {
    let response = ui.interact(rect, ui.scope_id().with(("nmk-ns", &ns.id)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &ns.label));
    if response.clicked() {
        *hit = Some(Hit::Ns(ns.id.clone()));
    }
    if response.secondary_clicked() {
        *hit = Some(Hit::Menu(ns.main.clone()));
    }
    if on || response.hovered() || response.has_focus() {
        let fill = if on {
            theme::primary_soft()
        } else {
            theme::hover()
        };
        let corners = CornerRadius {
            nw: 6,
            ne: 6,
            sw: 0,
            se: 0,
        };
        ui.painter().rect_filled(rect, corners, fill);
    }
    let left = rect.left() + PAD;
    let (first, second) = (rect.top() + 15.0, rect.top() + 33.0);
    let icon = Rect::from_center_size(pos2(left + 7.0, first), vec2(14.0, 14.0));
    let ink = IconColors::solid(live_color(ns.main_live));
    live_icon(ns.main_live).paint(ui, icon, ink);
    put(ui.painter(), name, left + ICON, first);
    put(ui.painter(), counts, left + ICON, second);
    if on {
        let under = Rect::from_x_y_ranges(rect.x_range(), rect.bottom() - 2.0..=rect.bottom());
        ui.painter()
            .rect_filled(under, CornerRadius::ZERO, theme::primary());
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// The count of NS hidden above or below, with an arrow. Example: ("down", 6) -> "⌄ 6".
fn more(ui: &mut Ui, rect: Rect, icon: &str, count: usize) -> egui::Response {
    let response = ui.interact(
        rect,
        ui.scope_id().with(("nmk-more-ns", icon)),
        Sense::click(),
    );
    let label = count.to_string();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let center = rect.center();
    let at = Rect::from_center_size(center - vec2(9.0, 0.0), vec2(12.0, 12.0));
    if let Some(icon) = OfficialIcon::find(icon, IconStyle::Outlined) {
        icon.paint(ui, at, IconColors::solid(theme::primary()));
    }
    ui.painter().text(
        center + vec2(2.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(COUNTS),
        theme::primary(),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
