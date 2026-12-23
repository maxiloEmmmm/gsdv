//! The overview page in the center of the desktop NMK view: tabs per NS, the timeline (one row
//! per piece of work, its bars, the now line, what waiting rows want and the next steps right of
//! it) and the strip of the selected row. The model, the axis and the words are core's
//! ([`gsdv_core::nmk_overview`]); painting reports what is opened as [`Hit`]s and keeps tab,
//! window and selection in [`PageState`].
use super::app_nmk_side::Hit;
use super::*;
use egui::{CornerRadius, FontId, Sense, vec2};
use gsdv_core::nmk_overview::{
    Axis, Group, Link, NsOverview, Overview, PageState, WorkRow, clock, words,
};
use gsdv_core::nmk_read::Phase;

/// Height of a row in points.
const ROW: f32 = 30.0;
/// Height of a bar in points.
const BAR: f32 = 16.0;
/// Text size of the page.
const TEXT: f32 = 13.0;
/// Text size of times, words on bars and counts.
const SMALL: f32 = 11.0;
/// Margin left and right of the page.
const SIDE: f32 = 12.0;
/// Height of the axis over the rows.
const AXIS: f32 = 26.0;
/// Points between two times on the axis.
const TICK: f64 = 64.0;
/// Turn of Ctrl + wheel that makes one zoom step, as egui's zoom factor.
const ZOOM_STEP: f32 = 1.15;

/// The page as the GUI keeps it. Example: tab download, last 2 h, c12 selected.
#[derive(Default)]
pub(super) struct OverviewGui {
    /// Tab, window and selection.
    pub(super) page: PageState,
    /// Ctrl + wheel turned since the last zoom step, as a factor's logarithm.
    turned: f32,
    /// Points dragged that were less than a millisecond's worth, kept for the next frame.
    sideways: f32,
}

/// The bar color of a phase, from the theme's tokens, e.g. Dev -> primary.
fn color(phase: Phase) -> Color32 {
    match phase {
        Phase::Dev => theme::primary(),
        Phase::Verify => theme::primary().lerp_to_gamma(Color32::WHITE, 0.55),
        Phase::Land => theme::success(),
        Phase::You => theme::attention(),
        Phase::Stuck => theme::danger(),
        Phase::Wait => gray(),
    }
}

/// The bar of a step not started, and of work that waits for other work.
fn gray() -> Color32 {
    theme::bg().lerp_to_gamma(theme::muted(), 0.38)
}

/// The color of a phase's words on the page, readable on its background.
fn ink(phase: Phase) -> Color32 {
    match phase {
        Phase::You => theme::warning(),
        Phase::Verify => theme::primary(),
        Phase::Wait => theme::muted(),
        other => color(other),
    }
}

/// White or near black, whichever reads better on `back`. Example: primary in light -> white.
fn on(back: Color32) -> Color32 {
    let bright =
        0.3 * f32::from(back.r()) + 0.59 * f32::from(back.g()) + 0.11 * f32::from(back.b());
    if bright < 150.0 {
        Color32::WHITE
    } else {
        Color32::from_rgb(0x11, 0x18, 0x27)
    }
}

/// `text` on one line of at most `width` points, shortened with "…". Example: a long title in
/// 160 pt -> "c12 断点续传协议的…".
pub(super) fn line(
    ui: &Ui,
    text: &str,
    size: f32,
    color: Color32,
    width: f32,
) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(FontId::proportional(size), color),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    ui.painter().layout_job(job)
}

/// Paint a line with its left end at `x`, centered on `y`; returns its right end.
pub(super) fn put(painter: &egui::Painter, galley: Arc<egui::Galley>, x: f32, y: f32) -> f32 {
    let size = galley.size();
    let color = Color32::PLACEHOLDER;
    painter.galley(egui::pos2(x, y - size.y / 2.0), galley, color);
    x + size.x
}

/// Paint the page and report what is opened into `hit`. Example: a click on "等你：…" of c12 ->
/// Hit::Pending("d7"), as a click on d7 in the 待确认 list.
pub(super) fn page(
    ui: &mut Ui,
    model: &Overview,
    state: &mut OverviewGui,
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
    tabs(ui, model, state, language, hit);
    let Some(ns) = state.page.ns(model) else {
        return;
    };
    let now = gsdv_core::file_sink::now_ms();
    if ns.rows.is_empty() {
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(SIDE);
            let note = i18n::text(language, "Nothing to do yet");
            egui_antd::typography(ui, egui_antd::TextKind::Secondary, note);
        });
        return;
    }
    if let Some(row) = state.page.row(ns) {
        Panel::bottom("nmk-overview-strip")
            .frame(
                Frame::new()
                    .fill(theme::surface())
                    .inner_margin(Margin::symmetric(SIDE as i8, 10)),
            )
            .show_separator_line(true)
            .show(ui, |ui| strip(ui, row, now, language, hit));
    }
    timeline(ui, ns, state, now, language, hit);
}

/// The page's title, then every NS with its orange and red counts, scrolling sideways when they
/// are many; at the right end the finished steps and 「Close」. Example: "Overview   Main  download
/// (1)(1)  search      12/18  [Close]".
fn tabs(
    ui: &mut Ui,
    model: &Overview,
    state: &mut OverviewGui,
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    let height = 36.0;
    let shown = state
        .page
        .ns(model)
        .map(|ns| (ns.id.clone(), ns.done, ns.steps));
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, theme::border()),
    );
    let mut right = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(SIDE, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    let close = egui_antd::Button::new(i18n::text(language, "Close")).size(egui_antd::Size::Small);
    if right.add(close).clicked() {
        *hit = Some(Hit::CloseCenter);
    }
    right.add_space(8.0);
    if let Some((_, done, steps)) = &shown {
        let text = format!("{done}/{steps}");
        egui_antd::typography(&mut right, egui_antd::TextKind::Secondary, text);
    }
    let title = i18n::text(language, "Overview");
    let title = line(ui, title, TEXT + 1.0, theme::text(), 200.0);
    let middle = rect.center().y;
    let end = put(ui.painter(), title, rect.left() + SIDE, middle) + 10.0;
    let rule = Stroke::new(1.0, theme::border());
    ui.painter().vline(end, middle - 8.0..=middle + 8.0, rule);
    let left = Rect::from_min_max(
        egui::pos2(end, rect.top()),
        egui::pos2(right.min_rect().left() - 12.0, rect.bottom()),
    );
    let mut area = ui.new_child(egui::UiBuilder::new().max_rect(left));
    ScrollArea::horizontal()
        .id_salt("nmk-overview-tabs")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut area, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for ns in &model.ns {
                    let on = shown.as_ref().is_some_and(|(id, ..)| *id == ns.id);
                    if tab(ui, ns, on, height).clicked() {
                        state.page.choose(&ns.id);
                    }
                }
            });
        });
}

/// One tab: its name, an orange count of what waits for the user and a red one of what is
/// stuck, underlined while it shows. Example: download with 1 and 1 -> "download ① ①".
fn tab(ui: &mut Ui, ns: &NsOverview, on_it: bool, height: f32) -> egui::Response {
    let ink = if on_it {
        theme::primary()
    } else {
        theme::text()
    };
    let name = line(ui, &ns.label, TEXT, ink, 200.0);
    let counts: Vec<(Arc<egui::Galley>, Color32)> =
        [(ns.you, Phase::You), (ns.stuck, Phase::Stuck)]
            .into_iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, phase)| {
                let back = color(phase);
                (line(ui, &count.to_string(), SMALL, on(back), 60.0), back)
            })
            .collect();
    let pill = |galley: &egui::Galley| (galley.size().x + 10.0).max(18.0);
    let wide: f32 = counts.iter().map(|(galley, _)| pill(galley) + 4.0).sum();
    let size = vec2(name.size().x + wide + 24.0, height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on_it, &ns.label));
    let painter = ui.painter();
    let mut x = put(painter, name, rect.left() + 12.0, rect.center().y);
    for (galley, back) in counts {
        let at = Rect::from_min_size(
            egui::pos2(x + 4.0, rect.center().y - 8.0),
            vec2(pill(&galley), 16.0),
        );
        painter.rect_filled(at, CornerRadius::same(8), back);
        let left = at.center().x - galley.size().x / 2.0;
        put(painter, galley, left, at.center().y);
        x = at.right();
    }
    if on_it {
        let from = rect.left() + 12.0..=rect.right() - 12.0;
        let under = Rect::from_x_y_ranges(from, rect.bottom() - 2.0..=rect.bottom());
        painter.rect_filled(under, CornerRadius::ZERO, theme::primary());
    }
    if ui.is_rect_visible(rect) && on_it && response.gained_focus() {
        response.scroll_to_me(None);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The axis with its zoom, then the rows, scrolling under it; the plot is dragged through time.
fn timeline(
    ui: &mut Ui,
    ns: &NsOverview,
    state: &mut OverviewGui,
    now: u64,
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    let area = ui.available_rect_before_wrap();
    // As wide as the longest title, within a quarter of the page.
    let longest = ns
        .rows
        .iter()
        .map(|row| line(ui, &row.title, TEXT, theme::text(), 400.0).size().x)
        .fold(0.0, f32::max);
    let titles = (longest + SIDE + 16.0).clamp(116.0, (area.width() * 0.25).max(116.0));
    let plot = Rect::from_min_max(
        area.min + vec2(titles, 0.0),
        egui::pos2(area.right() - SIDE, area.bottom()),
    );
    let whole = ui.interact(area, ui.scope_id().with("nmk-overview-drag"), Sense::drag());
    let axis = |state: &OverviewGui| {
        state
            .page
            .window
            .axis(f64::from(plot.left()), f64::from(plot.width()), now)
    };
    let shift = whole.drag_delta().x + sideways(ui, area, state);
    if shift != 0.0 {
        let by = (f64::from(shift + state.sideways) / axis(state).per_ms) as i64;
        state.page.window.pan(by, now, ns.oldest(now));
        state.sideways = 0.0;
    }
    axis_line(ui, area, plot, state, now, language);
    let axis = axis(state);
    let (rows, earlier) = ns.shown(axis.from());
    let columns = ns
        .rows
        .iter()
        .filter_map(|row| row.column)
        .max()
        .unwrap_or(0);
    let body = Rect::from_min_max(egui::pos2(area.left(), area.top() + AXIS), area.max);
    let mut list = ui.new_child(egui::UiBuilder::new().max_rect(body));
    let total = rows.len() + usize::from(earlier > 0);
    // The lines of the times and of now end with the rows.
    let end = (body.top() + rows.len() as f32 * ROW).min(body.bottom());
    for (_, x) in axis.ticks(TICK) {
        if x as f32 > plot.left() {
            let grid = Stroke::new(1.0, theme::border().gamma_multiply(0.7));
            ui.painter().vline(x as f32, body.top()..=end, grid);
        }
    }
    ScrollArea::vertical()
        .id_salt(("nmk-overview-rows", &ns.id))
        .auto_shrink([false, false])
        // A drag moves time; rows scroll with the wheel and the bar.
        .scroll_source(egui::scroll_area::ScrollSource {
            drag: egui::scroll_area::DragScroll::Never,
            ..Default::default()
        })
        .show_rows(&mut list, ROW, total, |ui, range| {
            for at in range {
                let size = vec2(ui.available_width(), ROW);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                let Some(row) = rows.get(at) else {
                    let text = i18n::text_with_arg(
                        language,
                        "{count} finished earlier",
                        "{count}",
                        earlier.to_string(),
                    );
                    let text = line(ui, &text, SMALL, theme::muted(), rect.width());
                    put(ui.painter(), text, rect.left() + SIDE, rect.center().y);
                    continue;
                };
                let selected = state.page.selected.as_ref() == Some(&row.key);
                response.widget_info(|| {
                    let kind = egui::Role::Button;
                    egui::WidgetInfo::selected(kind, true, selected, &row.title)
                });
                if selected || response.hovered() {
                    let fill = if selected {
                        theme::primary_soft()
                    } else {
                        theme::hover()
                    };
                    ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
                }
                let ink = if row.group == Group::Done {
                    theme::muted()
                } else {
                    theme::text()
                };
                let title = line(ui, &row.title, TEXT, ink, titles - SIDE - 12.0);
                put(ui.painter(), title, rect.left() + SIDE, rect.center().y);
                let lane = Rect::from_x_y_ranges(plot.x_range(), rect.y_range());
                let opened = bars(ui, lane, &axis, row, columns, language, hit);
                if response.clicked() && !opened {
                    state.page.selected = Some(row.key.clone());
                }
            }
        });
    let x = axis.now_x as f32;
    if plot.x_range().contains(x) {
        let line = Stroke::new(1.5, theme::text());
        ui.painter().vline(x, body.top() - 4.0..=end, line);
    }
    if ns.live() {
        ui.ctx().request_repaint_after(axis.next_change(1.0));
    }
}

/// Wheel turns that are not the rows': Ctrl zooms, a sideways turn pans; returns the points to
/// pan. Example: Ctrl + one notch down -> 2h becomes 8h.
fn sideways(ui: &Ui, area: Rect, state: &mut OverviewGui) -> f32 {
    if !ui.rect_contains_pointer(area) {
        return 0.0;
    }
    let (zoom, scroll) = ui.input(|input| (input.zoom_delta(), input.smooth_scroll_delta()));
    if zoom != 1.0 {
        state.turned += zoom.ln();
        if state.turned.abs() >= ZOOM_STEP.ln() {
            state.page.window.zoom(state.turned < 0.0);
            state.turned = 0.0;
        }
    }
    scroll.x
}

/// The line over the rows: zoom, 「现在」 after a pan, the local times, the clock of now over its
/// line and what the plain colors mean. Example: "- 2h +   21:00  21:30  21:57   ■开发 ■验证 ■合入".
fn axis_line(
    ui: &mut Ui,
    area: Rect,
    plot: Rect,
    state: &mut OverviewGui,
    now: u64,
    language: AppLanguage,
) {
    let top = Rect::from_min_size(area.min, vec2(area.width(), AXIS));
    let left = Rect::from_min_max(
        top.min + vec2(SIDE, 0.0),
        egui::pos2(plot.left() - 8.0, top.bottom()),
    );
    let mut tools = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(left)
            .layout(Layout::left_to_right(Align::Center)),
    );
    tools.spacing_mut().item_spacing.x = 4.0;
    for (name, icon, out) in [("Zoom out", "minus", true), ("Zoom in", "plus", false)] {
        if !out {
            let label = line(
                &tools,
                state.page.window.label(),
                SMALL,
                theme::muted(),
                60.0,
            );
            let (rect, _) = tools.allocate_exact_size(vec2(26.0, AXIS), Sense::hover());
            let x = rect.center().x - label.size().x / 2.0;
            put(tools.painter(), label, x, rect.center().y);
        }
        let icon = egui_antd::OfficialIcon::find(icon, egui_antd::IconStyle::Outlined)
            .expect("bundled Ant icon");
        let button = egui_antd::Button::icon_only(i18n::text(language, name), icon)
            .variant(egui_antd::ButtonVariant::Text)
            .size(egui_antd::Size::Small);
        if tools.add(button).clicked() {
            state.page.window.zoom(out);
        }
    }
    let axis = state
        .page
        .window
        .axis(f64::from(plot.left()), f64::from(plot.width()), now);
    let painter = ui.painter();
    let y = top.center().y;
    let shown = plot.x_range().contains(axis.now_x as f32);
    for (label, x) in axis.ticks(TICK) {
        let x = x as f32;
        let text = line(ui, &label, SMALL, theme::muted(), 60.0);
        let half = text.size().x / 2.0;
        let near = shown && x + half > axis.now_x as f32 - 28.0;
        if x - half >= plot.left() && !near {
            put(painter, text, x - half, y);
            let mark = Stroke::new(1.0, theme::border());
            painter.vline(x, top.bottom() - 5.0..=top.bottom(), mark);
        }
    }
    painter.hline(
        area.x_range(),
        top.bottom(),
        Stroke::new(1.0, theme::border()),
    );
    let mut right = plot.right();
    if shown {
        let text = line(ui, &clock(now), SMALL, theme::text(), 60.0);
        let half = text.size().x / 2.0;
        let end = put(painter, text, axis.now_x as f32 - half, y);
        let phases = [Phase::Land, Phase::Verify, Phase::Dev];
        for phase in phases {
            let text = line(
                ui,
                words::phase(phase, language),
                SMALL,
                theme::muted(),
                80.0,
            );
            let from = right - text.size().x;
            if from - 14.0 < end + 12.0 {
                break;
            }
            put(painter, text, from, y);
            let mark = Rect::from_center_size(egui::pos2(from - 8.0, y), vec2(8.0, 8.0));
            painter.rect_filled(mark, CornerRadius::same(2), color(phase));
            right = from - 24.0;
        }
    }
    if !state.page.window.live() {
        let mut back = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(top.with_max_x(plot.right()))
                .layout(Layout::right_to_left(Align::Center)),
        );
        let button = egui_antd::Button::primary(i18n::text(language, "Back to now"))
            .size(egui_antd::Size::Small);
        if back.add(button).clicked() {
            state.page.window.follow();
        }
    }
}

/// One row's bars with their words, the gray bar of a step not started and the text behind;
/// returns whether that text was clicked. Example: c12 -> 开发, 验证, 开发, 等你 up to the now
/// line, then "等你：覆盖还是改名？".
fn bars(
    ui: &Ui,
    lane: Rect,
    axis: &Axis,
    row: &WorkRow,
    columns: usize,
    language: AppLanguage,
    hit: &mut Option<Hit>,
) -> bool {
    let clip = lane.intersect(ui.clip_rect());
    let painter = ui.painter().with_clip_rect(clip);
    let y = lane.center().y;
    let bar = |from: f32, to: f32, fill: Color32, first: bool, last: bool| {
        let round = |on: bool| if on { 3 } else { 0 };
        let corners = CornerRadius {
            nw: round(first),
            sw: round(first),
            ne: round(last),
            se: round(last),
        };
        let rect = Rect::from_x_y_ranges(from..=to, y - BAR / 2.0..=y + BAR / 2.0);
        painter.rect_filled(rect, corners, fill);
    };
    for (at, one) in row.bars.iter().enumerate() {
        // A phase of seconds still leaves a mark, and what is going on shows beside the now line.
        let (from, to) = match one.to {
            Some(to) => {
                let from = axis.x(one.from) as f32;
                (from, (axis.x(to) as f32).max(from + 2.0))
            }
            None => {
                let to = axis.now_x as f32;
                ((axis.x(one.from) as f32).min(to - 5.0), to)
            }
        };
        if to < lane.left() || from > lane.right() {
            continue;
        }
        let joins = |other: Option<&gsdv_core::nmk_overview::Bar>, end: Option<u64>| {
            other.is_some_and(|other| Some(other.from) == end)
        };
        let first = at == 0 || !joins(Some(one), row.bars[at - 1].to);
        let last = one.to.is_some() && !joins(row.bars.get(at + 1), one.to);
        let fill = color(one.phase);
        // Finished work steps back behind what is still going on.
        let fill = match row.group {
            Group::Done => fill.lerp_to_gamma(theme::bg(), 0.35),
            _ => fill,
        };
        bar(from, to, fill, first, last);
        let from = from.max(lane.left());
        let word = line(
            ui,
            words::phase(one.phase, language),
            SMALL,
            on(fill),
            120.0,
        );
        if word.size().x + 16.0 <= to.min(lane.right()) - from {
            put(&painter, word, from + 8.0, y);
        }
    }
    if !lane.x_range().contains(axis.now_x as f32) {
        return false;
    }
    let mut x = axis.now_x as f32 + 10.0;
    let phase = match row.group {
        Group::You => Phase::You,
        Group::Stuck => Phase::Stuck,
        _ => Phase::Wait,
    };
    if let Some(column) = row.column {
        // Equal bars, narrower the more columns there are, so that words still fit behind.
        let room = (lane.right() - x - 110.0).max(0.0);
        let each = (room / (columns + 1) as f32).clamp(20.0, 76.0);
        let last = ((room - each) / each).max(0.0) as usize;
        x += column.min(last) as f32 * each;
        bar(x, x + each - 4.0, gray(), true, true);
        x += each + 4.0;
    }
    if row.text.is_empty() || x + 20.0 > lane.right() {
        return false;
    }
    let text = line(ui, &row.text, TEXT, ink(phase), lane.right() - x);
    let end = put(&painter, text, x, y);
    let Some(question) = &row.question else {
        return false;
    };
    let rect = Rect::from_x_y_ranges(x..=end, lane.y_range());
    let link = ui.interact(
        rect,
        ui.scope_id().with(("nmk-overview-ask", &row.key)),
        Sense::click(),
    );
    if link.hovered() {
        let under = Stroke::new(1.0, ink(phase));
        painter.hline(x..=end, y + 9.0, under);
    }
    if link
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        *hit = Some(Hit::Pending(question.clone()));
        return true;
    }
    false
}

/// The strip of the selected row: its title, M and time with what it opens, then its story in
/// full. Example: "c12 重名处理 · m1 · 1h10m   [回答] [文档] [对话]", "开发 32m → 验证 3m 没过：用例
/// 「重名」 → 开发 23m → 等你 12m：覆盖还是改名？".
fn strip(ui: &mut Ui, row: &WorkRow, now: u64, language: AppLanguage, hit: &mut Option<Hit>) {
    ui.set_min_width(ui.available_width());
    let head = vec2(ui.available_width(), 24.0);
    ui.allocate_ui_with_layout(head, Layout::right_to_left(Align::Center), |ui| {
        for (at, link) in row.links().into_iter().enumerate().rev() {
            let label = i18n::text(language, link.name());
            let button = match at {
                0 => egui_antd::Button::primary(label),
                _ => egui_antd::Button::new(label),
            };
            if ui.add(button.size(egui_antd::Size::Small)).clicked() {
                *hit = Some(match link {
                    Link::Answer(id) => Hit::Pending(id),
                    Link::Document(node) => Hit::Doc(node),
                    Link::Terminal(m) => Hit::Agent(m),
                });
            }
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            egui_antd::typography(ui, egui_antd::TextKind::Strong, row.head(now));
        });
    });
    ui.add_space(4.0);
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    let font = FontId::proportional(TEXT);
    let mut add = |text: &str, color: Color32| {
        job.append(text, 0.0, egui::TextFormat::simple(font.clone(), color));
    };
    for (at, part) in row.story(now, language).iter().enumerate() {
        if at > 0 {
            add("  →  ", theme::muted());
        }
        add(&part.text, part.phase.map_or(theme::text(), ink));
    }
    ui.add(egui::Label::new(job).wrap());
    let young = |bar: &gsdv_core::nmk_overview::Bar| {
        bar.to.is_none() && now.saturating_sub(bar.from) < 60_000
    };
    if row.bars.last().is_some_and(young) {
        // The first minute of a phase counts in seconds.
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
}
