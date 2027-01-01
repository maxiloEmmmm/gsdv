//! How the lists of the left part of the desktop NMK view look: rows of one height with a caret or
//! an icon, the title, what is known of it as small tags, and a button that opens the agent; section
//! headers with a count; the filters as chips. Painting only: what a row is and does comes from
//! [`super::app_nmk_side`].
use super::app_nmk_keys::{Keys, Row, Rows, mark};
use super::app_nmk_overview::{line, put};
use super::app_nmk_side::{Hit, live_color, live_icon};
use super::*;
use egui::{Color32, CornerRadius, FontId, Rect, Sense, Stroke, pos2, vec2};
use egui_antd::{IconColors, IconStyle, OfficialIcon};
use gsdv_core::nmk_read::Live;

/// Height of a row in points.
const ROW: f32 = 22.0;
/// Indent of one level of a tree.
const INDENT: f32 = 12.0;
/// Space at both ends inside a row.
const PAD: f32 = 4.0;
/// The place of a caret or an icon before the title.
const SLOT: f32 = 16.0;
/// Size of the icons.
const ICON: f32 = 12.0;
/// Width of the button that opens an agent, from the row's right end.
const BUTTON: f32 = 24.0;
/// Text size of a title.
const TITLE: f32 = 12.0;
/// Text size of everything beside it.
const SMALL: f32 = 11.0;
/// How much lower the small text is centered, to stand on the line of the title.
const DROP: f32 = 0.5;
/// Height of a tag.
const TAG: f32 = 15.0;
/// Points of a title that the tags leave, about seven Chinese characters.
const TITLE_KEEP: f32 = 88.0;
/// A tag narrower than this says nothing and is left out.
const TAG_LEAST: f32 = 34.0;

/// How a text reads, e.g. Warn for 停摆.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    /// Normal text.
    Normal,
    /// Secondary text, e.g. what is finished.
    Muted,
    /// What wants attention: 停摆, 疑似空转, 没有 M.
    Warn,
}

impl Tone {
    /// Its color.
    fn ink(self) -> Color32 {
        match self {
            Self::Normal => theme::text(),
            Self::Muted => theme::muted(),
            Self::Warn => theme::warning(),
        }
    }
}

/// What stands in the place before a title.
#[derive(Clone, Copy)]
pub(super) enum Lead {
    /// An icon in this color, e.g. a folder.
    Icon(OfficialIcon, Color32),
    /// A dot in the color of a step's state; None: a ring, nothing goes on.
    Dot(Option<Color32>),
    /// Nothing.
    Empty,
}

/// A small label on a row, e.g. {text: "开发中", color: Some(blue)}.
pub(super) struct Tag {
    /// Its text.
    pub(super) text: String,
    /// Its color, over a faint ground of it; None: quiet text without a ground.
    pub(super) color: Option<Color32>,
}

impl Tag {
    /// A tag in `color`. Example: ("没有 M", amber).
    pub(super) fn new(text: impl Into<String>, color: Color32) -> Self {
        Self {
            text: text.into(),
            color: Some(color),
        }
    }

    /// Quiet words. Example: "已激活", "12 分钟前".
    pub(super) fn quiet(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            color: None,
        }
    }
}

/// One row of a list, e.g. 「导出」 at depth 2, folded, with the tags "3" and "开发中" and the button of
/// its N.
pub(super) struct Item {
    /// Its title, e.g. "导出订单".
    pub(super) title: String,
    /// Small words before it, e.g. "d1 m1:k13"; empty for none.
    pub(super) before: String,
    /// How the title reads.
    pub(super) tone: Tone,
    /// Its depth in a tree.
    pub(super) depth: usize,
    /// Some(open) when rows fold under it: a caret stands before it.
    pub(super) fold: Option<bool>,
    /// What the caret folds, e.g. "shop#p1/t1".
    pub(super) key: String,
    /// What stands before the title of a row without a caret.
    pub(super) lead: Lead,
    /// From left to right; the first one gives way first when there is no room.
    pub(super) tags: Vec<Tag>,
    /// The process of its agent, whose state stands before the button.
    pub(super) agent: Option<Live>,
    /// What the button at the right end opens; None: it has none.
    pub(super) open: Option<Hit>,
    /// What the button says under the pointer, e.g. "打开 N 的终端".
    pub(super) open_tip: &'static str,
    /// What a click beside the caret and the button does; None: the row is only read.
    pub(super) hit: Option<Hit>,
    /// The center shows it.
    pub(super) selected: bool,
    /// It is closed and hides the open agent's row: a bar at its left edge says so.
    pub(super) hides: bool,
}

impl Item {
    /// A row with a title and what a click on it does. Example: ("设计", Some(File(…))).
    pub(super) fn new(title: impl Into<String>, hit: Option<Hit>) -> Self {
        Self {
            title: title.into(),
            before: String::new(),
            tone: Tone::Normal,
            depth: 0,
            fold: None,
            key: String::new(),
            lead: Lead::Empty,
            tags: Vec::new(),
            agent: None,
            open: None,
            open_tip: "",
            hit,
            selected: false,
            hides: false,
        }
    }

    /// Whether it is the open agent's row or the closed one that hides it.
    pub(super) fn has_center(&self) -> bool {
        self.selected || self.hides
    }
}

/// One line of a list.
pub(super) enum Line {
    /// The header of a section with its count, e.g. ("待确认", Some(2)); a count that wants the user is
    /// amber.
    Section {
        /// Its name.
        title: String,
        /// How many of its rows are new to the user; 0 shows none.
        count: usize,
        /// They wait for the user.
        waits: bool,
    },
    /// A name over a group of rows, e.g. an NS in 待确认.
    Group(String),
    /// A sentence without a click, wrapped, e.g. "没有待确认".
    Text(String, Tone),
    /// More about the row above, quiet and wrapped, e.g. "独占：svc-a、svc-b".
    Under(String),
    /// A row.
    Item(Box<Item>),
}

/// A filter over a list, e.g. {name: "未激活", count: 3, on: false}.
pub(super) struct Chip {
    /// Its short name.
    pub(super) name: &'static str,
    /// What it does, under the pointer, e.g. "仅未激活（3）".
    pub(super) tip: String,
    /// How many rows it is about.
    pub(super) count: usize,
    /// It is on.
    pub(super) on: bool,
    /// What a click does.
    pub(super) hit: Hit,
}

/// Paint one of the bundled icons centered at `at`.
fn icon(ui: &Ui, icon: OfficialIcon, at: egui::Pos2, size: f32, color: Color32) {
    let rect = Rect::from_center_size(at, egui::Vec2::splat(size));
    icon.paint(ui, rect, IconColors::solid(color));
}

/// An Ant icon by its name, e.g. "folder".
pub(super) fn outlined(name: &str) -> OfficialIcon {
    OfficialIcon::find(name, IconStyle::Outlined).expect("bundled Ant icon")
}

/// Paint a count or a few words on a ground of `color` with its right or left end at `x`; returns the
/// other end. Example: "2" in amber after 「待确认」.
pub(super) fn badge(
    ui: &Ui,
    text: Arc<egui::Galley>,
    (x, y): (f32, f32),
    from_right: bool,
    ground: Color32,
) -> f32 {
    let width = (text.size().x + 8.0).max(TAG);
    let left = if from_right { x - width } else { x };
    let rect = Rect::from_min_size(pos2(left, y - TAG / 2.0), vec2(width, TAG));
    ui.painter().rect_filled(rect, TAG / 2.0, ground);
    put(
        ui.painter(),
        text.clone(),
        rect.center().x - text.size().x / 2.0,
        y,
    );
    if from_right {
        rect.left()
    } else {
        rect.right()
    }
}

/// Help under the pointer. It lets clicks through, unlike [`egui_antd::tooltip`]: these controls stand
/// so close that it covers the next one.
pub(super) fn hint(response: egui::Response, text: &str) -> egui::Response {
    response.on_hover_ui(|ui| {
        ui.style_mut().interaction.selectable_labels = false;
        ui.label(egui::RichText::new(text).size(SMALL));
    })
}

/// The faint ground behind words in `color`. Example: blue -> blue at a seventh.
pub(super) fn faint(color: Color32) -> Color32 {
    color.gamma_multiply(0.16)
}

/// Paint the filters in a row, on to the next one when it is full, and report a click; each is a row
/// of `rows` for the keyboard. Example: [未激活 3] [活跃 1] [已完成 12], the second one on.
pub(super) fn chips(
    ui: &mut Ui,
    chips: &[Chip],
    keys: &Keys,
    rows: &mut Vec<Row>,
    hit: &mut Option<Hit>,
) {
    if chips.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for chip in chips {
            let color = |quiet: Color32| if chip.on { theme::primary() } else { quiet };
            let name = line(ui, chip.name, SMALL, color(theme::text()), 200.0);
            let count = chip.count.to_string();
            let count = line(ui, &count, SMALL, color(theme::muted()), 80.0);
            let size = vec2(name.size().x + count.size().x + 4.0 + 14.0, 18.0);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, true, chip.on, &chip.tip)
            });
            let (ground, edge) = match (chip.on, response.hovered()) {
                (true, _) => (theme::primary_soft(), theme::primary()),
                (false, true) => (theme::hover(), theme::border()),
                (false, false) => (Color32::TRANSPARENT, theme::border()),
            };
            ui.painter().rect(
                rect,
                rect.height() / 2.0,
                ground,
                Stroke::new(1.0, edge),
                egui::StrokeKind::Inside,
            );
            let end = put(ui.painter(), name, rect.left() + 7.0, rect.center().y);
            put(ui.painter(), count, end + 4.0, rect.center().y);
            if keys.on(&chip.hit) {
                let around = rect.expand(2.0);
                let frame = Stroke::new(1.5, theme::primary());
                let inside = egui::StrokeKind::Inside;
                ui.painter()
                    .rect_stroke(around, around.height() / 2.0, frame, inside);
            }
            if response.clicked() {
                *hit = Some(chip.hit.clone());
            }
            rows.push(Row {
                hit: chip.hit.clone(),
                fold: None,
                open: None,
            });
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            hint(response, &chip.tip);
        }
    });
}

/// Paint `lines` in a vertical scroll area and report a click: on a caret it folds, on the button at
/// the right end it opens the agent alone, elsewhere on the row it does what the row is for; a right
/// click on an agent's row is its menu's. Example: a click on 「导出超过一万行…」 -> Some(Pending("d1")).
/// The clickable rows are added to `rows` for the keyboard, whose cursor is marked; `reveal` scrolls
/// to the open agent's row.
pub(super) fn list(
    ui: &mut Ui,
    id: &str,
    lines: &[Line],
    (keys, reveal): (&Keys, bool),
    rows: &mut Rows,
    hit: &mut Option<Hit>,
) {
    rows.page = ((ui.available_height() / ROW) as usize).max(1);
    egui_antd::AntScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // As far from the edge as the tabs above.
            ui.set_max_width(ui.available_width() - 8.0);
            for (at, line) in lines.iter().enumerate() {
                match line {
                    Line::Section {
                        title,
                        count,
                        waits,
                    } => section(ui, title, *count, *waits, at > 0),
                    Line::Group(name) => group(ui, name),
                    Line::Text(text, tone) => sentence(ui, text, *tone, 0.0),
                    Line::Under(text) => sentence(ui, text, Tone::Muted, SLOT + INDENT),
                    Line::Item(item) => {
                        let response = row(ui, item, keys, hit);
                        if reveal && item.has_center() {
                            response.scroll_to_me(None);
                        }
                        if let Some(own) = &item.hit {
                            if keys.on(own) && keys.follow {
                                response.scroll_to_me(None);
                            }
                            rows.rows.push(Row {
                                hit: own.clone(),
                                fold: item.fold.map(|open| (item.key.clone(), open)),
                                open: item.open.clone(),
                            });
                        }
                    }
                }
            }
        });
}

/// A section's header: its name in bold with the count behind it, set off from what is above.
fn section(ui: &mut Ui, title: &str, count: usize, waits: bool, set_off: bool) {
    if set_off {
        ui.add_space(4.0);
        let width = ui.available_width();
        let (rule, _) = ui.allocate_exact_size(vec2(width, 5.0), Sense::hover());
        ui.painter().hline(
            rule.x_range(),
            rule.top(),
            Stroke::new(1.0, theme::border()),
        );
    }
    let size = vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, title));
    let font = FontId::new(TITLE, theme::markdown_strong_font_family());
    let name = ui
        .painter()
        .layout_no_wrap(title.to_owned(), font, theme::text());
    let end = put(ui.painter(), name, rect.left() + PAD, rect.center().y);
    if count > 0 {
        let color = match waits {
            true => theme::warning(),
            false => theme::primary(),
        };
        let text = line(ui, &count.to_string(), SMALL, color, 60.0);
        badge(ui, text, (end + 6.0, rect.center().y), false, faint(color));
    }
}

/// A name over a group of rows. Example: "会员中心" over its two questions.
fn group(ui: &mut Ui, name: &str) {
    let size = vec2(ui.available_width(), 18.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let text = line(ui, name, SMALL, theme::muted(), rect.width() - 2.0 * PAD);
    put(ui.painter(), text, rect.left() + PAD, rect.center().y);
}

/// A wrapped sentence under a row or in an empty section, `indent` points from the left.
fn sentence(ui: &mut Ui, text: &str, tone: Tone, indent: f32) {
    let width = (ui.available_width() - 2.0 * PAD - SLOT - indent).max(40.0);
    let font = FontId::proportional(SMALL);
    let text = ui
        .painter()
        .layout(text.trim().to_owned(), font, tone.ink(), width);
    let size = vec2(ui.available_width(), text.size().y + 4.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.min + vec2(PAD + indent, 2.0);
    ui.painter().galley(at, text, tone.ink());
}

/// Paint one row and report a click on one of its parts.
fn row(ui: &mut Ui, item: &Item, keys: &Keys, hit: &mut Option<Hit>) -> egui::Response {
    let sense = match item.hit {
        Some(_) => Sense::click(),
        None => Sense::hover(),
    };
    let size = vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::TreeItem, true, item.selected, &item.title)
    });
    if let Some(open) = item.fold {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_expanded(open));
    }
    // The button takes the pointer from the row.
    let button = item.open.as_ref().map(|_| {
        let place = Rect::from_x_y_ranges(rect.right() - BUTTON..=rect.right(), rect.y_range());
        let button = ui.interact(place, response.id.with("open"), Sense::click());
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, item.open_tip));
        button
    });
    if ui.is_rect_visible(rect) {
        ground(ui, rect, item, &response, button.as_ref());
        let cut = content(ui, rect, item, button.as_ref());
        if cut && response.hovered() {
            let tags = item.tags.iter().map(|tag| tag.text.as_str());
            let words: Vec<&str> = std::iter::once(item.title.as_str()).chain(tags).collect();
            let _ = hint(response.clone(), &words.join(" · "));
        }
        if item.hit.as_ref().is_some_and(|own| keys.on(own)) {
            mark(ui, rect);
        }
    }
    if response.clicked() {
        let caret = rect.left() + PAD + item.depth as f32 * INDENT + SLOT;
        let on_caret = item.fold.is_some()
            && response
                .interact_pointer_pos()
                .is_some_and(|at| at.x < caret);
        *hit = match on_caret {
            true => Some(Hit::Fold(item.key.clone())),
            false => item.hit.clone(),
        };
    }
    let mut asked = response.secondary_clicked();
    if let Some(button) = button {
        if button.clicked() {
            hit.clone_from(&item.open);
        }
        asked |= button.secondary_clicked();
        let button = button.on_hover_cursor(egui::CursorIcon::PointingHand);
        hint(button, item.open_tip);
    }
    if asked {
        match &item.hit {
            Some(Hit::Agent(id)) => *hit = Some(Hit::Menu(id.clone())),
            Some(Hit::Node(node) | Hit::Doc(node)) => *hit = Some(Hit::DocMenu(node.clone())),
            _ => {}
        }
    }
    match item.hit {
        Some(_) => response.on_hover_cursor(egui::CursorIcon::PointingHand),
        None => response,
    }
}

/// What is behind a row: the ground of the chosen or of the one under the pointer, the bar of one
/// that hides the open agent's, the ground of its button under the pointer.
fn ground(
    ui: &Ui,
    rect: Rect,
    item: &Item,
    response: &egui::Response,
    button: Option<&egui::Response>,
) {
    let over = button.is_some_and(egui::Response::hovered);
    let fill = match item.selected {
        true => Some(theme::primary_soft()),
        false if item.hit.is_some() && (response.hovered() || over) => Some(theme::hover()),
        false => None,
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, 4.0, fill);
    }
    if item.has_center() {
        let bar = Rect::from_min_size(rect.min + vec2(0.0, 4.0), vec2(3.0, rect.height() - 8.0));
        ui.painter().rect_filled(bar, 1.5, theme::primary());
    }
    if let (true, Some(button)) = (over, button) {
        let place = Rect::from_center_size(button.rect.center(), vec2(20.0, 18.0));
        let ground = faint(theme::primary());
        ui.painter()
            .rect_filled(place, CornerRadius::same(4), ground);
    }
}

/// The caret or icon, the title and what stands right of it; whether something was cut.
fn content(ui: &Ui, rect: Rect, item: &Item, button: Option<&egui::Response>) -> bool {
    let y = rect.center().y;
    let slot = rect.left() + PAD + item.depth as f32 * INDENT;
    let at = pos2(slot + SLOT / 2.0 - 1.0, y);
    match (item.fold, item.lead) {
        (Some(open), _) => {
            let name = if open { "down" } else { "right" };
            icon(ui, outlined(name), at, 9.0, theme::muted());
        }
        (None, Lead::Icon(shape, color)) => icon(ui, shape, at, ICON, color),
        (None, Lead::Dot(Some(color))) => {
            ui.painter().circle_filled(at, 3.0, color);
        }
        (None, Lead::Dot(None)) => {
            let ring = Stroke::new(1.25, theme::muted().gamma_multiply(0.8));
            ui.painter().circle_stroke(at, 2.75, ring);
        }
        (None, Lead::Empty) => {}
    }
    let slotted = item.fold.is_some() || !matches!(item.lead, Lead::Empty);
    let mut left = if slotted { slot + SLOT } else { slot };
    let mut right = rect.right() - PAD;
    if let Some(button) = button {
        // Dim without an agent: a click makes one.
        let color = match item.agent {
            _ if button.hovered() => theme::primary(),
            Some(live) if live.running => theme::text(),
            Some(_) => theme::muted(),
            None => theme::muted().gamma_multiply(0.55),
        };
        icon(
            ui,
            outlined("code"),
            button.rect.center(),
            ICON + 1.0,
            color,
        );
        right = button.rect.left();
        if let Some(live) = item.agent {
            let at = pos2(right - 6.0, y);
            icon(ui, live_icon(live), at, ICON - 1.0, live_color(live));
        }
        // The place of the state stays free without one, so that the tags end in one column.
        right -= 16.0;
    }
    if !item.before.is_empty() {
        let room = (right - left) * 0.5;
        let text = line(ui, &item.before, SMALL, theme::muted(), room);
        left = put(ui.painter(), text, left, y + DROP) + 6.0;
    }
    let ink = item.tone.ink();
    let whole = line(ui, &item.title, TITLE, ink, f32::INFINITY);
    let keep = whole.size().x.min(TITLE_KEEP);
    let (tags, cut) = fit(ui, &item.tags, right - left - keep - 8.0);
    for (text, color) in tags.into_iter().rev() {
        right = match color {
            Some(color) => {
                let width = text.size().x + 8.0;
                let place =
                    Rect::from_min_size(pos2(right - width, y - TAG / 2.0), vec2(width, TAG));
                ui.painter().rect_filled(place, 4.0, faint(color));
                put(ui.painter(), text, place.left() + 4.0, y);
                place.left() - 4.0
            }
            None => {
                let start = right - text.size().x - 2.0;
                put(ui.painter(), text, start, y + DROP);
                start - 6.0
            }
        };
    }
    let room = right - left - 4.0;
    if whole.size().x <= room {
        put(ui.painter(), whole, left, y);
        return cut;
    }
    let text = line(ui, &item.title, TITLE, ink, room);
    put(ui.painter(), text, left, y);
    true
}

/// The tags that fit into `room` points, the last ones first and one of them shortened, and whether
/// any is not whole. Example: ["3", "联合验收，等 导出接口"] in 90 points -> ["联合验收，等…"], true.
fn fit(ui: &Ui, tags: &[Tag], room: f32) -> (Vec<(Arc<egui::Galley>, Option<Color32>)>, bool) {
    let mut room = room;
    let mut shown = Vec::new();
    let mut cut = false;
    for tag in tags.iter().rev() {
        let around = if tag.color.is_some() { 12.0 } else { 8.0 };
        let ink = tag.color.unwrap_or(theme::muted());
        let mut text = line(ui, &tag.text, SMALL, ink, f32::INFINITY);
        if text.size().x + around > room {
            cut = true;
            if room - around < TAG_LEAST {
                continue;
            }
            text = line(ui, &tag.text, SMALL, ink, room - around);
        }
        room -= text.size().x + around;
        shown.push((text, tag.color));
    }
    shown.reverse();
    (shown, cut)
}
