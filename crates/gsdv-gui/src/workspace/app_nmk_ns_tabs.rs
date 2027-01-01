//! The NS on top of the left part of the desktop NMK view, as tabs: the main dialogue's state, the name,
//! what waits for the user in amber, the open changes in blue, alarm marks. Up to two rows of tabs;
//! beyond that the chosen NS's row and one other, scrolled with the wheel or the counts of hidden
//! NS at the right end ([`NsLines`]).
use super::app_nmk::NmkGui;
use super::app_nmk_overview::{line, put};
use super::app_nmk_rows::{faint, outlined};
use super::app_nmk_side::{Hit, hides_bar, live_color, live_icon};
use super::*;
use egui::{Align2, FontId, Sense, pos2, vec2};
use egui_antd::{IconColors, IconStyle, OfficialIcon};
use gsdv_core::nmk_view::{NmkView, NsLines, NsView};

/// Height of a tab in points.
const HEIGHT: f32 = 24.0;
/// Space between two tabs, and between two rows of them.
const GAP: f32 = 4.0;
/// Space left and right inside a tab.
const PAD: f32 = 7.0;
/// Width of the state icon with its gap.
const ICON: f32 = 16.0;
/// Width kept at the right end for the counts of hidden NS.
const MORE: f32 = 36.0;
/// Text size of a name.
const NAME: f32 = 12.0;
/// Text size of the counts.
const COUNTS: f32 = 11.0;
/// Points of the wheel that scroll one row of tabs.
const WHEEL: f32 = 28.0;

/// The texts of a tab: the name, then each count with its icon and color.
#[derive(Clone)]
struct Texts {
    /// The NS's name, cut to the width there is.
    name: Arc<egui::Galley>,
    /// Questions that wait for the user, open changes, alarm marks; what is none is left out.
    counts: Vec<(Option<&'static str>, Arc<egui::Galley>, Color32)>,
}

impl Texts {
    /// Width of a count's badge: its icon and its text. Example: a question mark and "2" -> 27.
    fn badge(icon: Option<&str>, text: &egui::Galley) -> f32 {
        let icon = if icon.is_some() { 12.0 } else { 0.0 };
        text.size().x + 8.0 + icon
    }

    /// Width of the tab.
    fn width(&self) -> f32 {
        let counts = self.counts.iter();
        let counts: f32 = counts
            .map(|(icon, text, _)| Self::badge(*icon, text) + 4.0)
            .sum();
        2.0 * PAD + ICON + self.name.size().x + counts
    }
}

/// Paint the tabs and report a click into `hit`. Example: Main (chosen) and search -> "✓ Main" [?2]
/// [Δ1], highlighted, then "Ⅱ search".
pub(super) fn ns_tabs(
    ui: &mut Ui,
    model: &NmkView,
    state: &mut NmkGui,
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    let width = ui.available_width() - 8.0;
    let texts: Vec<_> = model
        .ns
        .iter()
        .map(|ns| tab_text(ui, ns, ns.id == state.ns, width - ICON - 2.0 * PAD - 100.0))
        .collect();
    let widths: Vec<f32> = texts.iter().map(|text| text.width() + GAP).collect();
    let chosen = model
        .ns
        .iter()
        .position(|ns| ns.id == state.ns)
        .unwrap_or(0);
    let shown = NsLines::new(&widths, width, MORE, chosen, &mut state.ns_scroll);
    // An open agent of another NS than the chosen one marks its tab.
    let center = model.center_ns();
    let row_height = HEIGHT + GAP;
    let size = vec2(width, row_height * shown.lines.len() as f32 - GAP);
    let (area, over) = ui.allocate_exact_size(size, Sense::hover());
    for (row, line) in shown.lines.iter().enumerate() {
        let mut left = area.left();
        for at in line.clone() {
            let place = pos2(left, area.top() + row_height * row as f32);
            let rect = Rect::from_min_size(place, vec2(widths[at] - GAP, HEIGHT));
            tab(
                ui,
                rect,
                &model.ns[at],
                &texts[at],
                (at == chosen, language),
                hit,
            );
            if at != chosen && center == Some(model.ns[at].id.as_str()) {
                hides_bar(ui, rect);
            }
            if state.keys.on(&Hit::Ns(model.ns[at].id.clone())) {
                super::app_nmk_keys::mark(ui, rect);
            }
            left = rect.right() + GAP;
        }
    }
    let rows = shown.lines.len() as f32;
    for (count, icon, top, by) in [
        (shown.before, "up", 0.0, -1),
        (shown.after, "down", rows - 1.0, 1),
    ] {
        if count > 0 {
            let place = pos2(area.right() - MORE, area.top() + row_height * top);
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

/// The texts of a tab, the name cut to `width`. Example: Main stalled with 2 questions -> "Main", "2",
/// "!".
fn tab_text(ui: &Ui, ns: &NsView, on: bool, width: f32) -> Texts {
    let ink = if on { theme::primary() } else { theme::text() };
    let name = line(ui, &ns.label, NAME, ink, width);
    let (asked, open) = (ns.pending.len(), ns.in_flight.len());
    let number = |count: usize| {
        if count > 0 {
            count.to_string()
        } else {
            String::new()
        }
    };
    let counts = [
        (Some("question-circle"), number(asked), theme::warning()),
        (Some("branches"), number(open), theme::primary()),
        (None, ns.marks(), theme::danger()),
    ];
    let counts = counts.into_iter().filter(|(_, text, _)| !text.is_empty());
    Texts {
        name,
        counts: counts
            .map(|(icon, text, color)| (icon, line(ui, &text, COUNTS, color, 80.0), color))
            .collect(),
    }
}

/// One tab in `rect`: a click opens its NS, a right click is its main dialogue's menu.
fn tab(
    ui: &mut Ui,
    rect: Rect,
    ns: &NsView,
    texts: &Texts,
    (on, language): (bool, AppLanguage),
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
    let (ground, edge) = match on {
        true => (theme::primary_soft(), theme::primary_border()),
        false if response.hovered() || response.has_focus() => (theme::hover(), theme::border()),
        false => (theme::surface(), theme::border()),
    };
    let edge = Stroke::new(1.0, edge);
    ui.painter()
        .rect(rect, 4.0, ground, edge, egui::StrokeKind::Inside);
    let left = rect.left() + PAD;
    let y = rect.center().y;
    let icon = Rect::from_center_size(pos2(left + 6.0, y), vec2(12.0, 12.0));
    let ink = IconColors::solid(live_color(ns.main_live));
    live_icon(ns.main_live).paint(ui, icon, ink);
    let mut at = put(ui.painter(), texts.name.clone(), left + ICON, y);
    for (icon, text, color) in &texts.counts {
        at += 4.0;
        let ground = Rect::from_min_size(pos2(at, y - 7.5), vec2(Texts::badge(*icon, text), 15.0));
        ui.painter().rect_filled(ground, 7.5, faint(*color));
        let mut start = at + 4.0;
        if let Some(icon) = icon {
            let place = Rect::from_center_size(pos2(start + 5.0, y), vec2(10.0, 10.0));
            outlined(icon).paint(ui, place, IconColors::solid(*color));
            start += 12.0;
        }
        put(ui.painter(), text.clone(), start, y);
        at = ground.right();
    }
    let told = "{asked} to confirm · {open} under way";
    let told = i18n::text(language, told)
        .replace("{asked}", &ns.pending.len().to_string())
        .replace("{open}", &ns.in_flight.len().to_string());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    egui_antd::hint(response, &told);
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
    let at = Rect::from_center_size(center - vec2(9.0, 0.0), vec2(10.0, 10.0));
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
