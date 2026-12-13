use crate::{DividerVariant, Size, Theme, ThemeMetrics};
use egui::{Color32, Frame, Id, InnerResponse, Response, Stroke, Ui, vec2};

/// A caller-owned reorder request. Move the item at `source` to index `target`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListSortMove {
    /// Original index within the current order.
    pub source: usize,
    /// Destination index within the current order.
    pub target: usize,
}

/// Pointer and keyboard interaction for one sortable row or grid item.
#[derive(Clone, Copy, Debug)]
pub struct ListSortItem<'a> {
    /// Identity shared by every item in one sortable collection.
    pub group: Id,
    /// Stable item identity, independent of its current position.
    pub key: Id,
    /// Position within the caller's current item order.
    pub index: usize,
    /// Total number of items in the current order.
    pub len: usize,
    /// Name exposed to assistive technology.
    pub label: &'a str,
    /// Full area that accepts a drop.
    pub bounds: egui::Rect,
    /// Optional drag handle. Without a handle the full item initiates pointer drags.
    pub handle: Option<egui::Rect>,
}

/// Attach sorting to an Ant List, card grid, or Listy item. Apply the returned move after rendering the collection.
/// Example: dropping index 0 on the row at index 2 yields `ListSortMove { source: 0, target: 2 }`.
pub fn list_sort_item(ui: &Ui, item: ListSortItem<'_>) -> Option<ListSortMove> {
    if !ui.is_enabled() || !item.bounds.intersects(ui.clip_rect()) {
        return None;
    }
    let id = item.group.with(item.key);
    let drag_area = item.handle.unwrap_or(item.bounds);
    let sense = if item.handle.is_some() {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::drag()
    };
    let drag = ui.interact(drag_area, id, sense);
    drag.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, item.label));
    drag.dnd_set_drag_payload((item.group, item.index));
    let drag = drag.on_hover_and_drag_cursor(egui::CursorIcon::Move);
    let drop_target = ui.interact(item.bounds, id.with("sort target"), egui::Sense::hover());
    let keyboard_move = list_sort_keyboard(ui, item, &drag);
    let pointer_move = drop_target
        .dnd_hover_payload::<(Id, usize)>()
        .filter(|payload| payload.0 == item.group && payload.1 != item.index)
        .map(|payload| ListSortMove {
            source: payload.1,
            target: item.index,
        });
    let keyboard_target =
        ui.data(|data| data.get_temp::<ListSortMove>(item.group.with("keyboard sort")));
    if pointer_move.is_some()
        || keyboard_target.is_some_and(|movement| movement.target == item.index)
    {
        ui.painter().rect_stroke(
            item.bounds,
            4,
            egui::Stroke::new(1.0, Theme::current(ui).primary.normal),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(movement) = pointer_move {
        if drop_target.dnd_release_payload::<(Id, usize)>().is_some() {
            return Some(movement);
        }
    }
    keyboard_move
}

/// Move a keyboard selection with Space, arrows and Enter. Escape cancels the proposed move.
fn list_sort_keyboard(ui: &Ui, item: ListSortItem<'_>, drag: &Response) -> Option<ListSortMove> {
    let key = item.group.with("keyboard sort");
    let movement = ui.data(|data| data.get_temp::<ListSortMove>(key));
    if drag.lost_focus() && movement.is_some_and(|movement| movement.source == item.index) {
        ui.data_mut(|data| data.remove::<ListSortMove>(key));
    }
    if !drag.has_focus() {
        return None;
    }
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            drag.id,
            egui::EventFilter {
                vertical_arrows: true,
                escape: true,
                ..Default::default()
            },
        )
    });
    let movement = movement.filter(|movement| movement.source == item.index);
    let (toggle, cancel, delta) = ui.input_mut(|input| {
        let key_pressed =
            |input: &mut egui::InputState, key| input.consume_key(egui::Modifiers::NONE, key);
        let toggle = key_pressed(input, egui::Key::Space) || key_pressed(input, egui::Key::Enter);
        let cancel = movement.is_some() && key_pressed(input, egui::Key::Escape);
        let delta = if movement.is_some() {
            i32::from(key_pressed(input, egui::Key::ArrowDown))
                - i32::from(key_pressed(input, egui::Key::ArrowUp))
        } else {
            0
        };
        (toggle, cancel, delta)
    });
    if cancel || (toggle && movement.is_some()) {
        ui.data_mut(|data| data.remove::<ListSortMove>(key));
        return movement.filter(|movement| !cancel && movement.source != movement.target);
    }
    if toggle || delta != 0 {
        let mut movement = movement.unwrap_or(ListSortMove {
            source: item.index,
            target: item.index,
        });
        movement.target = movement
            .target
            .saturating_add_signed(delta as isize)
            .min(item.len.saturating_sub(1));
        ui.data_mut(|data| data.insert_temp(key, movement));
        ui.ctx().request_repaint();
    }
    None
}

/// Common text treatments.
#[derive(Clone, Copy, Debug)]
pub enum TextKind {
    /// Third-level heading, kept as the default heading treatment.
    Title,
    /// Explicit heading level from one to five.
    Heading(HeadingLevel),
    /// Normal body text.
    Body,
    /// Semibold text using the body size.
    Strong,
    /// Muted supporting text.
    Secondary,
    /// Fixed-width code on a subtle surface.
    Code,
    /// Success feedback ink.
    Success,
    /// Warning feedback ink.
    Warning,
    /// Destructive or error ink.
    Danger,
    /// Disabled foreground.
    Disabled,
    /// Gold highlight.
    Mark,
    /// Monospace keyboard hint with a raised border.
    Keyboard,
    /// Underlined text.
    Underline,
    /// Deleted text with a strike through it.
    Delete,
    /// Slanted text.
    Italic,
}

/// Semantic level in the Ant Design heading scale.
#[derive(Clone, Copy, Debug)]
pub enum HeadingLevel {
    /// Primary page heading.
    One = 1,
    /// Major section.
    Two,
    /// Section heading.
    Three,
    /// Subsection heading.
    Four,
    /// Smallest heading.
    Five,
}

/// Read the semantic heading level. Example: the original Title treatment maps to level three.
pub(crate) fn typography_heading_level(kind: TextKind) -> Option<HeadingLevel> {
    match kind {
        TextKind::Title => Some(HeadingLevel::Three),
        TextKind::Heading(level) => Some(level),
        _ => None,
    }
}

/// Draw styled text. Example: `typography(ui, TextKind::Title, "Overview")`.
pub fn typography(ui: &mut Ui, kind: TextKind, text: impl AsRef<str>) -> Response {
    let format = typography_format(ui, kind);
    let text = text.as_ref();
    let response = if matches!(kind, TextKind::Code | TextKind::Keyboard) {
        paint_typography_badge(ui, text, kind, format)
    } else {
        paint_text_format(ui, text, format)
    };
    if let Some(level) = typography_heading_level(kind) {
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_role(egui::Role::Heading);
            node.set_label(text);
            node.clear_value();
            // AccessKit indexes levels from zero, while the public heading enum follows HTML.
            node.set_level(level as usize - 1);
        });
    }
    response
}

/// Resolve text colors, size and line height for a Typography variant. Example: Body uses a 22-point line.
pub(crate) fn typography_format(ui: &Ui, kind: TextKind) -> egui::text::TextFormat {
    let theme = Theme::current(ui);
    let mut font = ThemeMetrics::current(ui).font(Size::Middle);
    let mut line_height = font.size + 8.0;
    let mut format = egui::text::TextFormat::simple(font.clone(), theme.text);
    match kind {
        TextKind::Title | TextKind::Heading(_) => {
            let level = typography_heading_level(kind).expect("heading treatment");
            // Ant maps h1–h5 to font scale indices 6–2, rounded down to even sizes.
            font.size = ThemeMetrics::current(ui).heading_size(level as u8);
            line_height = font.size + 8.0;
            format.coords.push("wght", 600.0);
            format.coords.push("opsz", font.size);
        }
        TextKind::Strong => {
            format.coords.push("wght", 600.0);
        }
        TextKind::Secondary => format.color = theme.tertiary_text(),
        TextKind::Success => format.color = theme.success.normal,
        TextKind::Warning => format.color = theme.warning.normal,
        TextKind::Danger => format.color = theme.error.normal,
        TextKind::Disabled => format.color = theme.muted,
        TextKind::Mark => {
            format.color = Color32::BLACK;
            format.background = Color32::from_rgb(255, 229, 143);
        }
        TextKind::Code | TextKind::Keyboard => {
            font.family = egui::FontFamily::Monospace;
            font.size *= if matches!(kind, TextKind::Code) {
                0.85
            } else {
                0.9
            };
        }
        TextKind::Underline => format.underline = egui::Stroke::new(1.0, theme.text),
        TextKind::Delete => format.strikethrough = egui::Stroke::new(1.0, theme.text),
        TextKind::Italic => format.italics = true,
        TextKind::Body => {}
    }
    format.font_id = font;
    format.line_height = Some(line_height);
    format
}

/// Draw bordered monospace text. Example: a keyboard hint has a heavier bottom border.
fn paint_typography_badge(
    ui: &mut Ui,
    text: &str,
    kind: TextKind,
    format: egui::text::TextFormat,
) -> Response {
    let keyboard = matches!(kind, TextKind::Keyboard);
    let fill = Color32::from_rgba_unmultiplied(150, 150, 150, if keyboard { 15 } else { 26 });
    let stroke = Color32::from_rgba_unmultiplied(100, 100, 100, 51);
    let size = format.font_id.size;
    let margin = egui::Margin::symmetric((size * 0.4).round() as i8, 0);
    Frame::new()
        .inner_margin(margin)
        .outer_margin(egui::Margin::symmetric((size * 0.2).round() as i8, 0))
        .show(ui, |ui| {
            let area = ui.painter().add(egui::Shape::Noop);
            let response = paint_text_format(ui, text, format);
            let rect = response.rect.expand2(vec2(f32::from(margin.left), -1.0));
            ui.painter()
                .set(area, egui::Shape::rect_filled(rect, 3, fill));
            ui.painter().rect_stroke(
                rect,
                3,
                egui::Stroke::new(1.0, stroke),
                egui::StrokeKind::Inside,
            );
            if keyboard {
                ui.painter().hline(
                    rect.left() + 2.0..=rect.right() - 2.0,
                    rect.bottom() - 1.5,
                    egui::Stroke::new(1.0, stroke),
                );
            }
            response
        })
        .inner
}

/// Draw a hyperlink and emit a platform URL action. Example: set new_tab for external documentation.
pub fn typography_link(ui: &mut Ui, text: &str, href: &str, new_tab: bool) -> Response {
    let theme = Theme::current(ui);
    let mut format = typography_format(ui, TextKind::Body);
    let width = ui.available_width().max(1.0);
    let layout = |ui: &mut Ui, format| {
        let mut job = egui::text::LayoutJob::simple_format(text.to_owned(), format);
        job.wrap.max_width = width;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let measure = layout(ui, format.clone());
    let (rect, response) = ui.allocate_exact_size(measure.size(), egui::Sense::click());
    format.color = if !response.enabled() {
        theme.muted
    } else if response.is_pointer_button_down_on() {
        theme.primary.active
    } else if response.hovered() {
        theme.primary.hover
    } else {
        theme.primary.normal
    };
    if response.has_focus() && ThemeMetrics::current(ui).focus_outline {
        ui.painter().rect_stroke(
            rect.expand(1.0),
            2,
            egui::Stroke::new(2.0, theme.primary.background_active),
            egui::StrokeKind::Outside,
        );
    }
    if ui.is_rect_visible(rect) {
        let galley = layout(ui, format);
        ui.painter().galley(rect.min, galley, Color32::PLACEHOLDER);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, response.enabled(), text));
    if response.clicked() {
        ui.ctx().open_url(egui::OpenUrl {
            url: href.to_owned(),
            new_tab,
        });
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Draw text using an explicit font and token color. Example: `paint_text(ui, "Help", font, color)`.
pub fn paint_text(
    ui: &mut Ui,
    text: impl AsRef<str>,
    font: egui::FontId,
    color: Color32,
) -> Response {
    let mut format = egui::text::TextFormat::simple(font, color);
    format.line_height = Some((format.font_id.size * (22.0 / 14.0)).round());
    paint_text_format(ui, text.as_ref(), format)
}

/// Lay out and paint bounded text with label semantics. Example: a long message wraps to the parent width.
pub(crate) fn paint_text_format(
    ui: &mut Ui,
    text: &str,
    format: egui::text::TextFormat,
) -> Response {
    if let Some(width) = crate::layout::grid_min_content_width(ui, text, &format) {
        // A Grid sizing pass probes the unbreakable width without painting or adding a label.
        return ui.allocate_response(vec2(width, 0.0), egui::Sense::hover());
    }
    let mut job = egui::text::LayoutJob::default();
    if ui.layout().main_dir().is_vertical() || ui.layout().main_wrap() {
        job.wrap.max_width = ui.available_width().max(1.0);
    }
    job.append(text, 0.0, format);
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let (rect, response) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::accesskit::Role::Label, ui.is_enabled(), text)
    });
    if ui.is_rect_visible(rect) {
        ui.painter().galley(rect.min, galley, Color32::PLACEHOLDER);
    }
    response
}

/// Draw a circle containing initials. Example: `avatar(ui, "AL", 40.0)`.
pub fn avatar(ui: &mut Ui, initials: &str, size: f32) -> Response {
    let theme = Theme::current(ui);
    avatar_with(
        ui,
        AvatarItem {
            label: initials,
            background: Some(theme.primary.normal),
            ..Default::default()
        },
        AvatarOptions {
            size: AvatarSize::Exact(size),
            ..Default::default()
        },
    )
}

/// Shape of an avatar.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AvatarShape {
    /// Circular silhouette.
    #[default]
    Circle,
    /// Square silhouette with size-specific rounded corners.
    Square,
}

/// Avatar diameter in points or at viewport breakpoints.
#[derive(Clone, Copy, Debug)]
pub enum AvatarSize<'a> {
    /// Component token sizing.
    Standard(Size),
    /// Fixed diameter.
    Exact(f32),
    /// Pairs of minimum viewport width and diameter. The highest matching breakpoint wins.
    Responsive(&'a [(f32, f32)]),
}

/// Image source and fallback for one avatar.
#[derive(Clone, Copy, Debug, Default)]
pub struct AvatarItem<'a> {
    /// Accessible name and text fallback.
    pub label: &'a str,
    /// Loaded texture. An unavailable or released texture uses the fallback.
    pub image: Option<egui::TextureId>,
    /// Preferred fallback icon before text.
    pub icon: Option<crate::OfficialIcon>,
    /// Override the theme's default avatar background.
    pub background: Option<Color32>,
    /// Override the text or icon color.
    pub color: Option<Color32>,
}

/// Size and silhouette shared by a single avatar or an avatar group.
#[derive(Clone, Copy, Debug)]
pub struct AvatarOptions<'a> {
    /// Visual diameter and matching font metrics.
    pub size: AvatarSize<'a>,
    /// Shape of the icon or image background.
    pub shape: AvatarShape,
    /// Horizontal text inset used when fitting long initials.
    pub gap: f32,
}

impl Default for AvatarOptions<'_> {
    /// Use an Ant Design medium circular avatar. Example: diameter 32 points.
    fn default() -> Self {
        Self {
            size: AvatarSize::Standard(Size::Middle),
            shape: AvatarShape::Circle,
            gap: 4.0,
        }
    }
}

/// Draw a themed avatar. Example: a missing texture falls back to an icon or initials.
pub fn avatar_with(ui: &mut Ui, item: AvatarItem<'_>, options: AvatarOptions<'_>) -> Response {
    let viewport = ui.ctx().content_rect().width();
    let (diameter, text_size) = avatar_size(ui, options.size, viewport, item.icon.is_some());
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(diameter), egui::Sense::hover());
    paint_avatar(ui, rect, item, options, text_size, false);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, ui.is_enabled(), item.label));
    response
}

/// Configure overlapping avatars and their overflow popover.
#[derive(Clone, Copy, Debug)]
pub struct AvatarGroupOptions<'a> {
    /// Appearance inherited by each member.
    pub avatar: AvatarOptions<'a>,
    /// Maximum visible members before adding the overflow badge.
    pub max: Option<usize>,
    /// Pairs of minimum viewport width and maximum visible members. Falls back to `max`.
    pub responsive_max: &'a [(f32, usize)],
    /// Background of the overflow avatar.
    pub overflow_background: Option<Color32>,
    /// Text color of the overflow avatar.
    pub overflow_color: Option<Color32>,
    /// Position and trigger for the hidden members.
    pub popover: crate::PopupOptions,
}

impl Default for AvatarGroupOptions<'_> {
    /// Show all avatars. Example: adding a limit of two enables hover on the overflow badge.
    fn default() -> Self {
        Self {
            avatar: AvatarOptions::default(),
            max: None,
            responsive_max: &[],
            overflow_background: None,
            overflow_color: None,
            popover: crate::PopupOptions::default(),
        }
    }
}

/// Render overlapping avatars. Example: four members and a limit of two show a +2 badge.
pub fn avatar_group(
    ui: &mut Ui,
    id: Id,
    items: &[AvatarItem<'_>],
    options: AvatarGroupOptions<'_>,
) -> Response {
    let viewport = ui.ctx().content_rect().width();
    let cap = avatar_breakpoint(options.responsive_max, viewport).or(options.max);
    let visible = cap.unwrap_or(items.len()).min(items.len());
    let hidden = items.len() - visible;
    let (diameter, text_size) = avatar_size(ui, options.avatar.size, viewport, false);
    let count = visible + usize::from(hidden > 0);
    let step = (diameter - 8.0).max(diameter * 0.5);
    let width = if count == 0 {
        0.0
    } else {
        diameter + step * (count - 1) as f32
    };
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, if count == 0 { 0.0 } else { diameter }),
        egui::Sense::hover(),
    );
    let rtl = crate::AntDirection::current(ui) == crate::AntDirection::Rtl;
    let member_rect = |index: usize| {
        let offset = step * index as f32;
        let x = if rtl {
            rect.right() - diameter - offset
        } else {
            rect.left() + offset
        };
        egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::Vec2::splat(diameter))
    };
    for (index, item) in items[..visible].iter().copied().enumerate() {
        let rect = member_rect(index);
        let (_, text_size) = avatar_size(ui, options.avatar.size, viewport, item.icon.is_some());
        paint_avatar(ui, rect, item, options.avatar, text_size, true);
        ui.interact(rect, id.with(index), egui::Sense::hover())
            .widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Image, ui.is_enabled(), item.label)
            });
    }
    if hidden > 0 {
        let label = format!("+{hidden}");
        let rect = member_rect(visible);
        let overflow = AvatarItem {
            label: &label,
            background: options.overflow_background,
            color: options.overflow_color,
            ..Default::default()
        };
        paint_avatar(ui, rect, overflow, options.avatar, text_size, true);
        let trigger = ui.interact(rect, id.with("overflow"), egui::Sense::click());
        trigger
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
        if trigger.has_focus() && ThemeMetrics::current(ui).focus_outline {
            ui.painter().rect_stroke(
                rect,
                avatar_radius(diameter, options.avatar.shape),
                egui::Stroke::new(2.0, Theme::current(ui).primary.border_hover),
                egui::StrokeKind::Outside,
            );
        }
        crate::popover_on(ui, &trigger, options.popover, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                // A popup lives in its own layout. Match its physical order to the trigger row.
                let hidden_items = &items[visible..];
                for i in 0..hidden {
                    let i = if rtl == ui.layout().prefer_right_to_left() {
                        i
                    } else {
                        hidden - 1 - i
                    };
                    avatar_with(ui, hidden_items[i], options.avatar);
                }
            });
        });
    }
    response
}

/// Choose the highest matching breakpoint. Example: width 800 matches 768 ahead of 576.
fn avatar_breakpoint<T: Copy>(breakpoints: &[(f32, T)], width: f32) -> Option<T> {
    breakpoints
        .iter()
        .filter(|(breakpoint, _)| *breakpoint <= width)
        .max_by(|left, right| left.0.total_cmp(&right.0))
        .map(|(_, value)| *value)
}

/// Resolve diameter and font size. Example: medium icon avatars use an 18-point glyph.
fn avatar_size(ui: &Ui, size: AvatarSize<'_>, viewport: f32, icon: bool) -> (f32, f32) {
    let metrics = ThemeMetrics::current(ui);
    let standard = |size| {
        let font_size = if icon {
            match size {
                Size::Small => 14.0,
                Size::Large => 24.0,
                _ => 18.0,
            }
        } else {
            metrics.font(size).size
        };
        (metrics.height(size), font_size)
    };
    match size {
        AvatarSize::Standard(size) => standard(size),
        AvatarSize::Exact(size) if size.is_finite() => (
            size.max(12.0),
            if icon { size.max(12.0) / 2.0 } else { 18.0 },
        ),
        AvatarSize::Responsive(breakpoints) => avatar_breakpoint(breakpoints, viewport)
            .filter(|size| size.is_finite() && *size > 0.0)
            .map_or_else(|| standard(Size::Middle), |size| (size, size / 2.0)),
        _ => standard(Size::Middle),
    }
}

/// Get the Ant Design corner radius for a given avatar shape.
fn avatar_radius(size: f32, shape: AvatarShape) -> f32 {
    match shape {
        AvatarShape::Circle => size / 2.0,
        AvatarShape::Square if size <= 24.0 => 4.0,
        AvatarShape::Square if size >= 40.0 => 8.0,
        AvatarShape::Square => 6.0,
    }
}

/// Paint the avatar image or fallback. Example: a wide texture is center-cropped to a circle.
fn paint_avatar(
    ui: &Ui,
    rect: egui::Rect,
    item: AvatarItem<'_>,
    options: AvatarOptions<'_>,
    text_size: f32,
    group: bool,
) {
    if !ui.is_rect_visible(rect) || !rect.is_positive() {
        return;
    }
    let theme = Theme::current(ui);
    let radius = avatar_radius(rect.width(), options.shape);
    let stroke = if group {
        egui::Stroke::new(1.0, theme.surface)
    } else {
        egui::Stroke::NONE
    };
    let background = item.background.unwrap_or(theme.muted);
    let color = item.color.unwrap_or(theme.on_accent);
    if let Some(texture) = item.image
        && let Some(size) = ui
            .ctx()
            .tex_manager()
            .read()
            .meta(texture)
            .map(|meta| meta.resolution)
        && size[0] > 0
        && size[1] > 0
    {
        paint_avatar_image(
            ui,
            rect.shrink(stroke.width),
            (radius - stroke.width).max(0.0),
            texture,
            size,
        );
    } else {
        ui.painter().rect_filled(rect, radius, background);
        if let Some(icon) = item.icon {
            icon.paint(
                ui,
                egui::Rect::from_center_size(
                    rect.center(),
                    egui::Vec2::splat(text_size.min(rect.width())),
                ),
                crate::IconColors {
                    primary: color,
                    secondary: background,
                },
            );
        } else {
            let max_width = (rect.width() - 2.0 * options.gap.max(0.0)).max(1.0);
            let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
            let full = painter.layout_no_wrap(
                item.label.to_owned(),
                egui::FontId::proportional(text_size),
                color,
            );
            let galley = if full.size().x > max_width {
                let size = text_size * max_width / full.size().x;
                painter.layout_no_wrap(
                    item.label.to_owned(),
                    egui::FontId::proportional(size),
                    color,
                )
            } else {
                full
            };
            painter.galley(rect.center() - galley.size() / 2.0, galley, color);
        }
    }
    ui.painter()
        .rect_stroke(rect, radius, stroke, egui::StrokeKind::Inside);
}

/// Cover a rounded avatar bounds with a center-cropped image mesh.
fn paint_avatar_image(
    ui: &Ui,
    rect: egui::Rect,
    radius: f32,
    texture: egui::TextureId,
    size: [usize; 2],
) {
    let width = size[0] as f32;
    let height = size[1] as f32;
    let uv_size = vec2((height / width).min(1.0), (width / height).min(1.0));
    let uv_origin = egui::pos2(0.5, 0.5) - uv_size * 0.5;
    let mut mesh = egui::Mesh::with_texture(texture);
    let vertex = |position: egui::Pos2| egui::epaint::Vertex {
        pos: position,
        uv: uv_origin
            + vec2(
                (position.x - rect.left()) / rect.width() * uv_size.x,
                (position.y - rect.top()) / rect.height() * uv_size.y,
            ),
        color: Color32::WHITE,
    };
    mesh.vertices.push(vertex(rect.center()));
    let corners = [
        rect.right_top() + vec2(-radius, radius),
        rect.right_bottom() + vec2(-radius, -radius),
        rect.left_bottom() + vec2(radius, -radius),
        rect.left_top() + vec2(radius, radius),
    ];
    for (corner, center) in corners.into_iter().enumerate() {
        for sample in 0..=8 {
            let turns = (corner as f32 - 1.0) + sample as f32 / 8.0;
            mesh.vertices.push(vertex(
                center + egui::Vec2::angled(turns * std::f32::consts::FRAC_PI_2) * radius,
            ));
        }
    }
    let edges = mesh.vertices.len() as u32 - 1;
    for edge in 0..edges {
        mesh.add_triangle(0, edge + 1, (edge + 1) % edges + 1);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

pub use crate::palette::PresetColor;

/// Dot meaning used in a badge.
#[derive(Clone, Copy, Debug)]
pub enum BadgeStatus {
    /// Completed or healthy.
    Success,
    /// Awaiting work.
    Processing,
    /// Neutral status.
    Default,
    /// Failed.
    Error,
    /// Requires attention.
    Warning,
}

/// Displayed indicator within a badge.
#[derive(Clone, Copy, Debug)]
pub enum BadgeContent<'a> {
    /// Numeric count, with an optional overflow indicator.
    Count(usize),
    /// A notification dot.
    Dot,
    /// A dot colored by status.
    Status(BadgeStatus),
    /// Text content such as a status abbreviation.
    Text(&'a str),
    /// An Ant Design icon rendered in the badge color.
    Icon(crate::OfficialIcon),
}

/// Configure numeric counts and indicator colors.
#[derive(Clone, Copy, Debug)]
pub struct BadgeOptions<'a> {
    /// Maximum count shown without a plus.
    pub overflow_count: usize,
    /// Show counts equal to zero.
    pub show_zero: bool,
    /// Small or standard count size.
    pub size: Size,
    /// Optional accent override for the indicator.
    pub color: Option<Color32>,
    /// Named Ant Design color. An explicit `color` takes precedence.
    pub preset: Option<PresetColor>,
    /// Optional hover tooltip.
    pub title: Option<&'a str>,
    /// Offset of an attached indicator from the top-right corner of its anchor.
    pub offset: egui::Vec2,
    /// Color override while the linked anchor is hovered.
    pub link_hover_color: Option<Color32>,
    /// Override the indicator's text size.
    pub font_size: Option<f32>,
}

impl Default for BadgeOptions<'_> {
    /// Start with the standard overflow of 99 and a hidden zero count.
    fn default() -> Self {
        Self {
            overflow_count: 99,
            show_zero: false,
            size: Size::Middle,
            color: None,
            preset: None,
            title: None,
            offset: egui::Vec2::ZERO,
            link_hover_color: None,
            font_size: None,
        }
    }
}

/// Keep a count distinct from the item it annotates. Example: `badge(ui, "Inbox", 12)`.
pub fn badge(ui: &mut Ui, label: &str, count: usize) -> Response {
    badge_with(
        ui,
        label,
        BadgeContent::Count(count),
        BadgeOptions::default(),
    )
}

/// Draw a numeric, dot, or status badge. Example: show zero activity with `show_zero: true`.
pub fn badge_with(
    ui: &mut Ui,
    label: &str,
    content: BadgeContent<'_>,
    options: BadgeOptions<'_>,
) -> Response {
    let theme = Theme::current(ui);
    let color = badge_color(theme, content, options);
    let response = ui
        .horizontal(|ui| {
            let mut draw_label = true;
            if let BadgeContent::Icon(icon) = content {
                if !label.is_empty() {
                    typography(ui, TextKind::Body, label);
                }
                icon.show_colored(
                    ui,
                    16.0,
                    crate::IconColors {
                        primary: color,
                        secondary: theme.surface,
                    },
                );
                draw_label = false;
            } else if matches!(content, BadgeContent::Count(_) | BadgeContent::Text(_)) {
                if !label.is_empty() {
                    typography(ui, TextKind::Body, label);
                }
                draw_label = false;
                let numeric = if let BadgeContent::Count(count) = content {
                    badge_number_frame(ui, ui.unique_id().with("number"), count, options)
                } else {
                    None
                };
                if let Some(text) = numeric
                    .map(|frame| badge_count(frame.count, options.overflow_count).into())
                    .or_else(|| badge_text(content, options))
                {
                    let height = if options.size == Size::Small {
                        14.0
                    } else {
                        20.0
                    };
                    let galley = ui.painter().layout_no_wrap(
                        text.as_ref().to_owned(),
                        badge_font(ui, options.font_size),
                        theme.on_accent,
                    );
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(
                            (galley.size().x + badge_text_padding(&text)).max(height),
                            height,
                        ),
                        egui::Sense::hover(),
                    );
                    paint_badge_number(ui, rect, galley, numeric, color, false);
                    if numeric.is_none_or(|frame| !frame.leaving) {
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Label, true, text.as_ref())
                        });
                    }
                }
            } else {
                let (rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.0, color);
                if matches!(content, BadgeContent::Status(BadgeStatus::Processing))
                    && ui.is_rect_visible(rect)
                {
                    let phase = ui.input(|input| input.time).rem_euclid(1.2) as f32 / 1.2;
                    ui.painter().circle_stroke(
                        rect.center(),
                        3.0 + 3.0 * phase,
                        egui::Stroke::new(1.0, color.gamma_multiply(1.0 - phase)),
                    );
                    ui.ctx().request_repaint();
                }
            }
            if draw_label && !label.is_empty() {
                typography(ui, TextKind::Body, label);
            }
        })
        .response;
    if let Some(title) = options.title {
        crate::tooltip(response, title)
    } else {
        response
    }
}

/// Attach a count or dot to the top-right corner without changing the anchor layout.
pub fn badge_on(
    ui: &Ui,
    anchor: &Response,
    content: BadgeContent<'_>,
    options: BadgeOptions<'_>,
) -> Option<Response> {
    let theme = Theme::current(ui);
    let color = options
        .link_hover_color
        .filter(|_| anchor.hovered())
        .unwrap_or_else(|| badge_color(theme, content, options));
    let center = anchor.rect.right_top() + options.offset;
    let id = anchor.id.with("badge");
    let numeric = if let BadgeContent::Count(count) = content {
        badge_number_frame(ui, id, count, options)
    } else {
        None
    };
    if let BadgeContent::Icon(icon) = content {
        return badge_anchored_node(
            ui,
            anchor,
            options.title.unwrap_or(icon.name()),
            vec2(16.0, 16.0),
            options,
            |ui, rect| {
                icon.paint(
                    ui,
                    rect,
                    crate::IconColors {
                        primary: color,
                        secondary: theme.surface,
                    },
                );
            },
        );
    }
    let label = numeric
        .map(|frame| badge_count(frame.count, options.overflow_count).into())
        .or_else(|| badge_text(content, options));
    let (rect, text) = if let Some(label) = label {
        let height = if options.size == Size::Small {
            14.0
        } else {
            20.0
        };
        let galley = ui.painter().layout_no_wrap(
            label.as_ref().to_owned(),
            badge_font(ui, options.font_size),
            theme.on_accent,
        );
        let width = (galley.size().x + badge_text_padding(&label)).max(height);
        (
            egui::Rect::from_center_size(center, vec2(width, height)),
            Some((label, galley)),
        )
    } else if matches!(content, BadgeContent::Count(_) | BadgeContent::Text(_)) {
        return None;
    } else {
        (egui::Rect::from_center_size(center, vec2(6.0, 6.0)), None)
    };
    if numeric.is_some_and(|frame| frame.leaving) {
        if let Some((_, galley)) = text {
            paint_badge_number(ui, rect, galley, numeric, color, true);
        }
        return None;
    }
    let result = ui.interact(rect, id, egui::Sense::hover());
    if let Some((label, galley)) = text {
        paint_badge_number(ui, rect, galley, numeric, color, true);
        result.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label.as_ref()));
    } else {
        ui.painter().rect(
            rect,
            rect.height() / 2.0,
            color,
            egui::Stroke::new(1.0, theme.surface),
            egui::StrokeKind::Outside,
        );
    }
    Some(if let Some(title) = options.title {
        crate::tooltip(result, title)
    } else {
        result
    })
}

/// Attach custom count artwork to an anchor. Example: a 16-point clock sits over the anchor's top-right corner.
/// The caller supplies an accessible name and the artwork's size in points. `options.offset` and `options.title` set its position and tooltip.
pub fn badge_node_on(
    ui: &Ui,
    anchor: &Response,
    label: &str,
    size: egui::Vec2,
    options: BadgeOptions<'_>,
    paint_content: impl FnOnce(&egui::Painter, egui::Rect),
) -> Option<Response> {
    badge_anchored_node(ui, anchor, label, size, options, |ui, rect| {
        // A custom badge may overlap the anchor. Clip its drawing to the declared badge bounds.
        let painter = ui.painter().with_clip_rect(rect);
        paint_content(&painter, rect);
    })
}

/// Register an anchored graphic and tooltip. Example: an invalid size yields no response.
fn badge_anchored_node(
    ui: &Ui,
    anchor: &Response,
    label: &str,
    size: egui::Vec2,
    options: BadgeOptions<'_>,
    paint: impl FnOnce(&Ui, egui::Rect),
) -> Option<Response> {
    let center = anchor.rect.right_top() + options.offset;
    if !center.is_finite() || !size.is_finite() || size.min_elem() <= 0.0 {
        return None;
    }
    let rect = egui::Rect::from_center_size(center, size);
    let response = ui.interact(rect, anchor.id.with("badge"), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, ui.is_enabled(), label));
    if ui.is_rect_visible(rect) {
        paint(ui, rect);
    }
    Some(if let Some(title) = options.title {
        crate::tooltip(response, title)
    } else {
        response
    })
}

/// Cached count inputs and the zoom state used during a visibility transition.
#[derive(Clone, Copy)]
struct BadgeNumberMotion {
    /// Last frame in which this badge was rendered.
    frame: u64,
    /// Previous count before the digit roll began.
    previous: Option<usize>,
    /// Current visible count or None when hidden.
    target: Option<usize>,
    /// Count last displayed, retained while the indicator leaves.
    visible: usize,
    /// Clock time when the digit roll began.
    roll_start: f64,
    /// Clock time when the presence changed.
    zoom_start: f64,
    /// Scale at the start of the current visibility transition.
    zoom_from: f32,
}

/// One frame of the count display.
#[derive(Clone, Copy)]
struct BadgeNumberFrame {
    /// Visible count at this frame, including the value retained during leave.
    count: usize,
    /// Previous count eligible for a digit transition.
    roll: Option<(usize, f32)>,
    /// Current badge scale and opacity.
    zoom: f32,
    /// Remove accessibility and hit testing while a hidden count finishes leaving.
    leaving: bool,
}

/// Sample the Ant 300 ms count and visibility motion. Example: a hidden zero retains the previous count as it shrinks.
fn badge_number_frame(
    ui: &Ui,
    id: Id,
    count: usize,
    options: BadgeOptions<'_>,
) -> Option<BadgeNumberFrame> {
    let target = (count > 0 || options.show_zero).then_some(count);
    let id = id.with("badge count motion");
    if !ThemeMetrics::current(ui).motion {
        ui.data_mut(|data| data.remove::<BadgeNumberMotion>(id));
        return target.map(|count| BadgeNumberFrame {
            count,
            roll: None,
            zoom: 1.0,
            leaving: false,
        });
    }
    let now = ui.input(|input| input.time);
    let frame = ui.ctx().cumulative_frame_nr();
    let initial = BadgeNumberMotion {
        frame,
        previous: None,
        target,
        visible: count,
        roll_start: now,
        zoom_start: now,
        zoom_from: if target.is_some() { 1.0 } else { 0.0 },
    };
    let motion = ui.data_mut(|data| {
        let motion = data.get_temp_mut_or(id, initial);
        if frame.saturating_sub(motion.frame) > 1 {
            *motion = initial;
        }
        motion.frame = frame;
        if target.is_some() != motion.target.is_some() {
            motion.zoom_from = badge_zoom(*motion, now);
            motion.zoom_start = now;
        }
        if target != motion.target {
            motion.previous = motion.target;
            motion.target = target;
            motion.roll_start = now;
            if let Some(count) = target {
                motion.visible = count;
            }
        }
        *motion
    });
    let zoom = badge_zoom(motion, now);
    let elapsed = ((now - motion.roll_start) / 0.3) as f32;
    let roll = motion.previous.zip(target).and_then(|(previous, count)| {
        (elapsed < 1.0 && previous <= options.overflow_count && count <= options.overflow_count)
            .then(|| (previous, badge_ease(elapsed)))
    });
    if target.is_none() && zoom <= 0.0 {
        return None;
    }
    if roll.is_some() || zoom != if target.is_some() { 1.0 } else { 0.0 } {
        ui.ctx().request_repaint();
    }
    Some(BadgeNumberFrame {
        count: motion.visible,
        roll,
        zoom,
        leaving: target.is_none(),
    })
}

/// Interpolate scale using the current visibility target. Example: a settled visible badge has scale one.
fn badge_zoom(motion: BadgeNumberMotion, now: f64) -> f32 {
    let target = if motion.target.is_some() { 1.0 } else { 0.0 };
    if motion.zoom_from == target {
        return target;
    }
    let progress = badge_ease(((now - motion.zoom_start) / 0.3) as f32);
    (motion.zoom_from + (target - motion.zoom_from) * progress).max(0.0)
}

/// Resolve Ant's cubic-bezier(0.12, 0.4, 0.29, 1.46). Example: progress zero returns zero.
fn badge_ease(progress: f32) -> f32 {
    if progress <= 0.0 || progress >= 1.0 {
        return progress.clamp(0.0, 1.0);
    }
    let cubic = |time: f32, one: f32, two: f32| {
        let rest = 1.0 - time;
        3.0 * rest * rest * time * one + 3.0 * rest * time * time * two + time * time * time
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..12 {
        let middle = (low + high) * 0.5;
        if cubic(middle, 0.12, 0.29) < progress {
            low = middle;
        } else {
            high = middle;
        }
    }
    cubic((low + high) * 0.5, 0.4, 1.46)
}

/// Paint a Badge capsule. Example: only columns whose digits change move through the clipped badge window.
fn paint_badge_number(
    ui: &Ui,
    rect: egui::Rect,
    galley: std::sync::Arc<egui::Galley>,
    frame: Option<BadgeNumberFrame>,
    fill: Color32,
    anchored: bool,
) {
    let theme = Theme::current(ui);
    let zoom = frame.map_or(1.0, |frame| frame.zoom);
    let capsule = rect.scale_from_center(zoom);
    if !capsule.is_positive() {
        return;
    }
    let mut painter = ui.painter().clone();
    painter.multiply_opacity(zoom.min(1.0));
    painter.rect(
        capsule,
        capsule.height() * 0.5,
        fill,
        if anchored {
            egui::Stroke::new(1.0, theme.surface)
        } else {
            egui::Stroke::NONE
        },
        egui::StrokeKind::Outside,
    );
    let painter = painter.with_clip_rect(capsule);
    let top = capsule.center().y - galley.size().y * 0.5;
    let left = capsule.center().x - galley.size().x * 0.5;
    // Rolling digits reuse the capsule label's font.
    let digit_font = galley.job.sections.first().map_or_else(
        || ThemeMetrics::current(ui).small_font(),
        |section| section.format.font_id.clone(),
    );
    let paint_glyph = |position, glyph| {
        if zoom == 1.0 {
            painter.galley(position, glyph, theme.on_accent);
        } else {
            // Scale around the capsule center so the digits and fill enter together.
            let mut shape = egui::Shape::galley(position, glyph, theme.on_accent);
            shape.transform(egui::emath::TSTransform::new(
                capsule.center().to_vec2() * (1.0 - zoom),
                zoom,
            ));
            painter.add(shape);
        }
    };
    if let Some((frame, (previous, progress))) =
        frame.and_then(|frame| frame.roll.map(|roll| (frame, roll)))
    {
        let digits = frame.count.to_string();
        let previous_digits = previous.to_string();
        let mut x = left;
        let direction = if previous < frame.count { 1 } else { -1 };
        for (index, digit) in digits.bytes().enumerate() {
            let glyph = painter.layout_no_wrap(
                char::from(digit).to_string(),
                digit_font.clone(),
                theme.on_accent,
            );
            let place = digits.len() - index;
            if let Some(old) = previous_digits
                .len()
                .checked_sub(place)
                .map(|index| previous_digits.as_bytes()[index])
                && old != digit
            {
                let old = i32::from(old - b'0');
                let delta = (i32::from(digit - b'0') - old) * direction;
                let steps = delta.rem_euclid(10);
                let position = progress * steps as f32;
                let base = position.floor() as i32;
                for step in [base, base + 1] {
                    let value = (old + step * direction).rem_euclid(10);
                    let y = top + direction as f32 * (step as f32 - position) * rect.height();
                    let changing = painter.layout_no_wrap(
                        value.to_string(),
                        digit_font.clone(),
                        theme.on_accent,
                    );
                    paint_glyph(
                        egui::pos2(x + (glyph.size().x - changing.size().x) * 0.5, y),
                        changing,
                    );
                }
            } else {
                paint_glyph(egui::pos2(x, top), glyph.clone());
            }
            x += glyph.size().x;
        }
    } else {
        paint_glyph(egui::pos2(left, top), galley);
    }
}

/// Resolve a Badge indicator color. Example: an explicit RGB value overrides the preset.
fn badge_color(theme: Theme, content: BadgeContent<'_>, options: BadgeOptions<'_>) -> Color32 {
    if let Some(color) = options.color {
        return color;
    }
    if let Some(preset) = options.preset {
        return preset.shades(theme)[2];
    }
    match content {
        BadgeContent::Status(BadgeStatus::Success) => theme.success.normal,
        BadgeContent::Status(BadgeStatus::Processing) => theme.info.normal,
        BadgeContent::Status(BadgeStatus::Default) => theme.muted,
        BadgeContent::Status(BadgeStatus::Warning) => theme.warning.normal,
        _ => theme.error.normal,
    }
}

/// Resolve visible count and text badges. Example: a hidden count of zero returns None.
fn badge_text<'a>(
    content: BadgeContent<'a>,
    options: BadgeOptions<'_>,
) -> Option<std::borrow::Cow<'a, str>> {
    match content {
        BadgeContent::Count(count) if count != 0 || options.show_zero => {
            Some(badge_count(count, options.overflow_count).into())
        }
        BadgeContent::Text(text) if !text.is_empty() => Some(std::borrow::Cow::Borrowed(text)),
        _ => None,
    }
}

/// Resolve the badge label font: an explicit size, else Ant's `fontSizeSM`.
/// Example: `None` under default metrics -> 12 points, under compact -> 10 points.
fn badge_font(ui: &Ui, font_size: Option<f32>) -> egui::FontId {
    font_size.map_or_else(
        || ThemeMetrics::current(ui).small_font(),
        egui::FontId::proportional,
    )
}

/// Add Ant's 8-point inline padding to a multi-character badge.
fn badge_text_padding(text: &str) -> f32 {
    if text.chars().nth(1).is_some() {
        16.0
    } else {
        0.0
    }
}

/// Format a badge count, appending a plus when it exceeds the limit.
fn badge_count(count: usize, limit: usize) -> String {
    if count > limit {
        format!("{limit}+")
    } else {
        count.to_string()
    }
}

/// Side of a Badge Ribbon within its content.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RibbonPlacement {
    /// Anchor to the start edge.
    Start,
    /// Anchor to the end edge.
    #[default]
    End,
}

/// Overlay a ribbon on a card. Example: `badge_ribbon(ui, "New", None, RibbonPlacement::End, |ui| card(ui, "", |_| {}))`.
pub fn badge_ribbon<R>(
    ui: &mut Ui,
    label: &str,
    color: Option<Color32>,
    placement: RibbonPlacement,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    badge_ribbon_styled(ui, label, color, placement, RibbonStyle::default(), content)
}

/// Overlay a ribbon using an official named color. Example: a Gold ribbon follows the active theme.
pub fn badge_ribbon_preset<R>(
    ui: &mut Ui,
    label: &str,
    preset: PresetColor,
    placement: RibbonPlacement,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let fill = preset.shades(Theme::current(ui))[2];
    badge_ribbon(ui, label, Some(fill), placement, content)
}

/// Optional typography and shadow applied to the ribbon indicator.
#[derive(Clone, Copy, Debug, Default)]
pub struct RibbonStyle {
    /// Weight for variable fonts. Example: 700 makes the ribbon label bold.
    pub weight: Option<f32>,
    /// Indicator shadow drawn behind the ribbon.
    pub shadow: egui::epaint::Shadow,
}

/// Paint a ribbon with customized text and shadow. Example: place a bold ribbon over a Card.
pub fn badge_ribbon_styled<R>(
    ui: &mut Ui,
    label: &str,
    color: Option<Color32>,
    placement: RibbonPlacement,
    style: RibbonStyle,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let surface = ui.scope(content);
    let bounds = surface.response.rect;
    let theme = Theme::current(ui);
    let fill = color.unwrap_or(theme.primary.normal);
    let mut format = egui::text::TextFormat::simple(
        ThemeMetrics::current(ui).font(Size::Middle),
        theme.on_accent,
    );
    if let Some(weight) = style.weight {
        format.coords.push("wght", weight);
    }
    let galley = ui
        .painter()
        .layout_job(egui::text::LayoutJob::single_section(
            label.to_owned(),
            format,
        ));
    let width = galley.size().x + 16.0;
    let start = placement == RibbonPlacement::Start;
    let x = if start {
        bounds.left() - 8.0
    } else {
        bounds.right() + 8.0 - width
    };
    let ribbon = egui::Rect::from_min_size(egui::pos2(x, bounds.top() + 8.0), vec2(width, 22.0));
    let mut corners = egui::CornerRadius::same(4);
    if start {
        corners.sw = 0;
    } else {
        corners.se = 0;
    }
    if style.shadow != egui::epaint::Shadow::NONE {
        ui.painter().add(style.shadow.as_shape(ribbon, corners));
    }
    ui.painter().rect_filled(ribbon, corners, fill);
    ui.painter().galley(
        ribbon.center() - galley.size() * 0.5,
        galley,
        theme.on_accent,
    );
    let outside = if start { ribbon.left() } else { ribbon.right() };
    let inside = if start { outside + 8.0 } else { outside - 8.0 };
    let y = ribbon.bottom();
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(outside, y),
            egui::pos2(inside, y),
            egui::pos2(inside, y + 6.0),
        ],
        fill.blend(Color32::from_black_alpha(64)),
        egui::Stroke::NONE,
    ));
    ui.interact(
        ribbon,
        surface.response.id.with("ribbon"),
        egui::Sense::hover(),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), label));
    surface
}

/// Surface form of a tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TagVariant {
    /// Subtle tinted surface.
    Filled,
    /// High contrast solid fill.
    Solid,
    /// Outline around a muted surface.
    #[default]
    Outlined,
}

/// Configure appearance and optional removal of a tag.
#[derive(Clone, Copy, Debug, Default)]
pub struct TagOptions<'a> {
    /// Surface form.
    pub variant: TagVariant,
    /// Optional accent palette.
    pub accent: Option<&'a crate::Accent>,
    /// Accessible label for the close control. Omit it to hide close.
    pub close_label: Option<&'a str>,
    /// Disable tag actions.
    pub disabled: bool,
}

/// Draw a closable tag. Example: `tag(ui, "Draft", accent, true)` reports removal.
pub fn tag(ui: &mut Ui, label: &str, accent: Option<&crate::Accent>, closable: bool) -> bool {
    let close_label = closable.then(|| format!("Remove {label}"));
    tag_with(
        ui,
        label,
        TagOptions {
            variant: TagVariant::Outlined,
            accent,
            close_label: close_label.as_deref(),
            disabled: false,
        },
    )
}

/// Draw a named tag. Example: a solid primary tag with an optional close icon.
pub fn tag_with(ui: &mut Ui, label: &str, options: TagOptions<'_>) -> bool {
    tag_presented(ui, label, options, TagPresentation::default())
}

/// Additional content and link behavior of an Ant Design Tag.
#[derive(Clone, Copy, Debug, Default)]
pub struct TagPresentation<'a> {
    /// Custom accent color for the tag, taking precedence over its accent palette.
    pub color: Option<Color32>,
    /// Named Ant Design color. An explicit `color` takes precedence.
    pub preset: Option<PresetColor>,
    /// Official glyph shown before the label.
    pub icon: Option<crate::OfficialIcon>,
    /// Official glyph used by the optional close control.
    pub close_icon: Option<crate::OfficialIcon>,
    /// The URL opened when activating the tag body.
    pub href: Option<&'a str>,
    /// Open the link in a new browser tab when hosted on the web.
    pub new_tab: bool,
    /// Fill used for this tag's surface.
    pub background: Option<Color32>,
    /// Foreground of the label.
    pub text_color: Option<Color32>,
    /// Foreground of the leading icon.
    pub icon_color: Option<Color32>,
    /// Spin the leading icon when motion is enabled.
    pub spin_icon: bool,
}

/// Draw a tag with an icon or a link. Example: a linked tag's close control only dismisses the tag.
pub fn tag_presented(
    ui: &mut Ui,
    label: &str,
    options: TagOptions<'_>,
    presentation: TagPresentation<'_>,
) -> bool {
    let theme = Theme::current(ui);
    let (mut fill, mut text, mut border) = options
        .accent
        .map_or((theme.disabled_fill, theme.text, theme.border), |accent| {
            (accent.background, accent.active, accent.background_active)
        });
    match options.variant {
        TagVariant::Solid => {
            fill = options.accent.map_or(theme.text, |accent| accent.normal);
            text = theme.on_accent;
            border = Color32::TRANSPARENT;
        }
        TagVariant::Filled => border = Color32::TRANSPARENT,
        TagVariant::Outlined => {}
    }
    if let Some(accent) = presentation.color {
        match options.variant {
            TagVariant::Solid => {
                let [r, g, b, _] = accent.to_array();
                let luminance = f32::from(r) * 0.299 + f32::from(g) * 0.587 + f32::from(b) * 0.114;
                fill = accent;
                text = if luminance > 128.0 {
                    Color32::BLACK
                } else {
                    Color32::WHITE
                };
            }
            TagVariant::Filled | TagVariant::Outlined => {
                text = accent;
                fill = theme.surface.blend(accent.gamma_multiply(0.1));
                if options.variant == TagVariant::Outlined {
                    border = theme.surface.blend(accent.gamma_multiply(0.35));
                }
            }
        }
    } else if let Some(preset) = presentation.preset {
        let [tint, outline, solid, ink] = preset.shades(theme);
        (fill, text, border) = match options.variant {
            TagVariant::Outlined => (tint, ink, outline),
            TagVariant::Filled => (tint, ink, Color32::TRANSPARENT),
            TagVariant::Solid => (solid, Color32::WHITE, solid),
        };
    }
    let enabled = ui.is_enabled() && !options.disabled;
    fill = presentation.background.unwrap_or(fill);
    text = presentation.text_color.unwrap_or(text);
    if !enabled {
        fill = theme.disabled_fill;
        text = theme.muted;
        if options.variant == TagVariant::Outlined {
            border = theme.border;
        }
    }
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        ThemeMetrics::current(ui).small_font(),
        text,
    );
    let close_width = if options.close_label.is_some() {
        13.0
    } else {
        0.0
    };
    let (rect, response) = ui.allocate_exact_size(
        vec2(
            galley.size().x
                + 16.0
                + close_width
                + if presentation.icon.is_some() {
                    19.0
                } else {
                    0.0
                },
            22.0,
        ),
        egui::Sense::hover(),
    );
    ui.painter().rect(
        rect,
        4,
        fill,
        egui::Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    let mut left = rect.left() + 8.0;
    if let Some(icon) = presentation.icon {
        let angle = if presentation.spin_icon
            && ThemeMetrics::current(ui).motion
            && ui.is_rect_visible(rect)
        {
            ui.ctx().request_repaint();
            ui.input(|input| input.time.rem_euclid(1.0) as f32 * std::f32::consts::TAU)
        } else {
            0.0
        };
        icon.paint_rotated(
            ui,
            egui::Rect::from_center_size(egui::pos2(left + 6.0, rect.center().y), vec2(12.0, 12.0)),
            crate::IconColors {
                primary: if enabled {
                    presentation.icon_color.unwrap_or(text)
                } else {
                    text
                },
                secondary: fill,
            },
            angle,
        );
        left += 19.0;
    }
    let label_rect = egui::Rect::from_min_size(
        egui::pos2(left, rect.center().y - galley.size().y * 0.5),
        galley.size(),
    );
    ui.painter().galley(label_rect.min, galley, text);
    if let Some(url) = presentation.href {
        let link_rect = egui::Rect::from_min_max(
            rect.min,
            egui::pos2(
                if close_width > 0.0 {
                    label_rect.right() + 3.0
                } else {
                    rect.right()
                },
                rect.bottom(),
            ),
        );
        let link = ui.interact(
            link_rect,
            response.id.with("link"),
            if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        link.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, enabled, label));
        if enabled {
            if link.clicked() {
                ui.ctx().open_url(egui::OpenUrl {
                    url: url.to_owned(),
                    new_tab: presentation.new_tab,
                });
            }
            if link.has_focus() && ThemeMetrics::current(ui).focus_outline {
                ui.painter().rect_stroke(
                    link_rect,
                    4,
                    egui::Stroke::new(2.0, theme.primary.border_hover),
                    egui::StrokeKind::Outside,
                );
            }
            link.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    } else {
        ui.interact(label_rect, response.id.with("label"), egui::Sense::hover())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, enabled, label));
    }
    options.close_label.is_some_and(|name| {
        let bounds = egui::Rect::from_min_max(
            egui::pos2(label_rect.right() + 3.0, rect.top()),
            rect.right_bottom(),
        );
        tag_close(
            ui,
            response.id.with("close"),
            bounds,
            name,
            enabled,
            presentation.close_icon,
        )
    })
}

/// Toggle a controlled tag filter. Example: click a tag labeled "Color" to select it.
pub fn checkable_tag(ui: &mut Ui, label: &str, checked: &mut bool) -> Response {
    let id = ui.next_auto_id();
    paint_checkable_tag(ui, id, label, checked, CheckableTagStyle::default())
}

/// One CheckableTagGroup option with a stable value.
pub struct CheckableTagOption<'a, T> {
    /// Unique value stored by the caller when selected.
    pub value: T,
    /// Visible and accessible tag label.
    pub label: &'a str,
}

/// Caller-owned selection for a CheckableTagGroup.
pub enum CheckableTagSelection<'a, T> {
    /// At most one value. Clicking the current value clears it.
    Single(&'a mut Option<T>),
    /// Multiple values in selection order.
    Multiple(&'a mut Vec<T>),
}

/// Appearance of one item inside a CheckableTagGroup.
#[derive(Clone, Copy, Debug, Default)]
pub struct CheckableTagStyle {
    /// Surface color shared by interactive states.
    pub background: Option<Color32>,
    /// Text color shared by interactive states.
    pub text_color: Option<Color32>,
    /// Outline following the tag perimeter.
    pub border: Option<Stroke>,
    /// Variable-font weight used by the item label.
    pub font_weight: Option<f32>,
}

/// Appearance of a CheckableTagGroup and its items.
#[derive(Clone, Copy, Debug, Default)]
pub struct CheckableTagGroupStyle {
    /// Background behind the group.
    pub background: Option<Color32>,
    /// Corner radius of the group surface.
    pub radius: u8,
    /// Inset between the group and its tags.
    pub padding: egui::Margin,
    /// Override horizontal spacing between tags.
    pub gap: Option<f32>,
    /// Apply the same item appearance throughout the group.
    pub item: CheckableTagStyle,
}

/// Render a group of toggle tags. Example: selecting Music in single mode replaces Books.
pub fn checkable_tag_group<T: Copy + Eq + egui::AsIdSalt>(
    ui: &mut Ui,
    id: Id,
    options: &[CheckableTagOption<'_, T>],
    selection: CheckableTagSelection<'_, T>,
    disabled: bool,
) -> Response {
    checkable_tag_group_styled(
        ui,
        id,
        options,
        selection,
        disabled,
        CheckableTagGroupStyle::default(),
    )
}

/// Draw a group with semantic colors. Example: set a green background and matching item borders.
pub fn checkable_tag_group_styled<T: Copy + Eq + egui::AsIdSalt>(
    ui: &mut Ui,
    id: Id,
    options: &[CheckableTagOption<'_, T>],
    mut selection: CheckableTagSelection<'_, T>,
    disabled: bool,
    style: CheckableTagGroupStyle,
) -> Response {
    let mut group = ui.push_id(id, |ui| {
        if disabled {
            let opacity = ui.opacity();
            ui.disable();
            // Ant uses explicit disabled colors. Keep egui's additional fade out of that palette.
            ui.set_opacity(opacity);
        }
        ui.spacing_mut().interact_size.y = 22.0;
        Frame::new()
            .fill(style.background.unwrap_or(Color32::TRANSPARENT))
            .corner_radius(style.radius)
            .inner_margin(style.padding)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(style.gap.unwrap_or(8.0), 8.0);
                    let mut changed = false;
                    for option in options {
                        let mut checked = match &selection {
                            CheckableTagSelection::Single(value) => **value == Some(option.value),
                            CheckableTagSelection::Multiple(values) => {
                                values.contains(&option.value)
                            }
                        };
                        let response = paint_checkable_tag(
                            ui,
                            id.with(option.value),
                            option.label,
                            &mut checked,
                            style.item,
                        );
                        if response.changed() {
                            changed = true;
                            match &mut selection {
                                CheckableTagSelection::Single(value) => {
                                    **value = checked.then_some(option.value);
                                }
                                CheckableTagSelection::Multiple(values) => {
                                    if checked {
                                        values.push(option.value);
                                    } else {
                                        values.retain(|value| *value != option.value);
                                    }
                                }
                            }
                        }
                    }
                    changed
                })
                .inner
            })
            .inner
    });
    if group.inner {
        // The former single selection may have painted before the newly checked tag.
        ui.ctx().request_repaint();
        group.response.mark_changed();
    }
    group.response
}

/// Render one toggle with a stable identity. Example: pointer or keyboard activation flips its value.
fn paint_checkable_tag(
    ui: &mut Ui,
    id: Id,
    label: &str,
    checked: &mut bool,
    style: CheckableTagStyle,
) -> Response {
    let theme = Theme::current(ui);
    let mut format =
        egui::TextFormat::simple(ThemeMetrics::current(ui).small_font(), Color32::PLACEHOLDER);
    if let Some(weight) = style.font_weight.filter(|weight| weight.is_finite()) {
        format.coords.push("wght", weight.clamp(1.0, 1000.0));
    }
    let galley = ui
        .painter()
        .layout_job(egui::text::LayoutJob::single_section(
            label.to_owned(),
            format,
        ));
    let (_, rect) = ui.allocate_space(vec2(galley.size().x + 16.0, 22.0));
    let enabled = ui.is_enabled();
    let mut response = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_cursor(if enabled {
            egui::CursorIcon::PointingHand
        } else {
            egui::CursorIcon::NotAllowed
        });
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
        response.request_focus();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *checked, label)
    });
    let (fill, text) = if !enabled {
        (
            if *checked {
                theme.surface.blend(if theme.is_dark() {
                    Color32::from_white_alpha(20)
                } else {
                    Color32::from_black_alpha(10)
                })
            } else {
                Color32::TRANSPARENT
            },
            theme.muted,
        )
    } else if response.is_pointer_button_down_on() {
        (theme.primary.active, theme.on_accent)
    } else if *checked {
        (
            if response.hovered() {
                theme.primary.hover
            } else {
                theme.primary.normal
            },
            theme.on_accent,
        )
    } else if response.hovered() {
        (theme.hover_fill, theme.primary.normal)
    } else {
        (Color32::TRANSPARENT, theme.text)
    };
    let (fill, text, border) = if enabled {
        (
            style.background.unwrap_or(fill),
            style.text_color.unwrap_or(text),
            style.border.unwrap_or(Stroke::NONE),
        )
    } else {
        (fill, text, Stroke::NONE)
    };
    let painter = ui.painter();
    painter.rect(rect, 4, fill, border, egui::StrokeKind::Inside);
    if response.has_focus() && crate::ThemeMetrics::current(ui).focus_outline {
        painter.rect_stroke(
            rect.expand(1.0),
            4,
            egui::Stroke::new(2.0, theme.primary.outline),
            egui::StrokeKind::Outside,
        );
    }
    painter.galley(rect.center() - galley.size() * 0.5, galley, text);
    response
}

/// Draw the small close glyph. Example: label "Remove Draft" stays accessible.
fn tag_close(
    ui: &Ui,
    id: Id,
    rect: egui::Rect,
    label: &str,
    enabled: bool,
    icon: Option<crate::OfficialIcon>,
) -> bool {
    let theme = Theme::current(ui);
    let response = ui
        .interact(
            rect,
            id,
            if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        )
        .on_hover_cursor(if enabled {
            egui::CursorIcon::PointingHand
        } else {
            egui::CursorIcon::NotAllowed
        });
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let outline = if enabled && response.has_focus() && ThemeMetrics::current(ui).focus_outline {
        theme.primary.border_hover
    } else {
        Color32::TRANSPARENT
    };
    if let Some(icon) =
        icon.or_else(|| crate::OfficialIcon::find("close", crate::IconStyle::Outlined))
    {
        icon.paint(
            ui,
            egui::Rect::from_center_size(
                egui::pos2(rect.left() + 5.0, rect.center().y),
                vec2(10.0, 10.0),
            ),
            crate::IconColors {
                primary: if !enabled {
                    theme.muted
                } else if response.hovered() {
                    theme.text
                } else {
                    theme.secondary_text()
                },
                secondary: Color32::TRANSPARENT,
            },
        );
    }
    ui.painter().rect_stroke(
        rect.shrink(1.0),
        4,
        egui::Stroke::new(1.0, outline),
        egui::StrokeKind::Inside,
    );
    enabled && response.clicked()
}

/// Display properties for an Ant Design Card.
#[derive(Clone, Copy, Debug, Default)]
pub struct CardOptions {
    /// Override the provider size. Small uses a 38-point header, Middle and Large use a 56-point header.
    pub size: Option<Size>,
    /// Use the 38-point header and 12-point body padding of a small card.
    pub small: bool,
    /// Use Ant's shaded header and compact vertical padding for nested cards.
    pub inner: bool,
    /// Replace the perimeter border with a shallow shadow.
    pub borderless: bool,
    /// Highlight the card elevation on mouse hover.
    pub hoverable: bool,
    /// Optional outer width. An unset width follows the title and body.
    pub width: Option<f32>,
}

impl CardOptions {
    /// Resolve density at the call site. Example: a small scoped card can explicitly request Large.
    fn is_small(self, ui: &Ui) -> bool {
        self.size
            .or(self.small.then_some(Size::Small))
            .or_else(|| crate::ComponentDefaults::current(ui).size)
            == Some(Size::Small)
    }
}

/// Draw a title and content on a bordered card. Example: `card(ui, "Project", |ui| typography(ui, TextKind::Body, "Details"))`.
pub fn card<R>(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    card_with(ui, title, CardOptions::default(), content)
}

/// Draw a standard, compact, or borderless card. Example: supply width 300 for a standalone card.
pub fn card_with<R>(
    ui: &mut Ui,
    title: &str,
    options: CardOptions,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let result = card_presented(ui, title, options, CardPresentation::default(), content);
    InnerResponse::new(
        result.inner.expect("ordinary card always renders its body"),
        result.response,
    )
}

/// A loaded texture used as the full-width cover of a Card.
#[derive(Clone, Copy, Debug)]
pub struct CardCover<'a> {
    /// Texture supplied by the host.
    pub texture: egui::TextureId,
    /// Accessible description of the cover.
    pub label: &'a str,
    /// Height of the cover in points.
    pub height: f32,
}

/// An accessible action in the right side of the header or the bottom action rail.
#[derive(Clone, Copy, Debug)]
pub struct CardAction<'a> {
    /// Visible text or accessible name when displaying an icon.
    pub label: &'a str,
    /// Show an official icon instead of text in the bottom action rail.
    pub icon: Option<crate::OfficialIcon>,
    /// Whether the action can be activated.
    pub enabled: bool,
}

/// Additional Card areas and controlled loading state.
#[derive(Clone, Copy, Debug, Default)]
pub struct CardPresentation<'a> {
    /// Optional action on the right of the title.
    pub extra: Option<CardAction<'a>>,
    /// Optional full-width cover shown before the body.
    pub cover: Option<CardCover<'a>>,
    /// Actions shown in equal-width sections below the body.
    pub actions: &'a [CardAction<'a>],
    /// Replace the body with the official four-row loading skeleton.
    pub loading: bool,
    /// Optional paints and spacing for this card.
    pub style: CardStyle<'a>,
}

/// Visual overrides for the card frame, title, body and actions.
#[derive(Clone, Copy, Debug, Default)]
pub struct CardStyle<'a> {
    /// Replace the default outline with this color.
    pub border_color: Option<Color32>,
    /// Replace the default idle and hover shadows.
    pub shadow: Option<egui::epaint::Shadow>,
    /// Title ink when provided.
    pub title_color: Option<Color32>,
    /// Variable-font weight for the title.
    pub title_weight: Option<f32>,
    /// Hide the line below the header.
    pub hide_header_rule: bool,
    /// Override the top padding of the body.
    pub body_top: Option<i8>,
    /// Header action ink.
    pub extra_color: Option<Color32>,
    /// Per-action ink overrides in rail order.
    pub action_colors: &'a [Color32],
}

/// Identify the Card action activated by the user.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CardActivation {
    /// The extra action in the header.
    Extra,
    /// The zero-based index in the bottom action rail.
    Action(usize),
}

/// Result of drawing a Card with optional content and actions.
pub struct CardResult<R> {
    /// Body result, present when the card is loaded.
    pub inner: Option<R>,
    /// The frame response, marked changed when an action is activated.
    pub response: Response,
    /// Action chosen in the current frame.
    pub activation: Option<CardActivation>,
}

/// Render the extra, cover, body, and action rail of a Card. Example: loading replaces only the body.
pub fn card_presented<R>(
    ui: &mut Ui,
    title: &str,
    options: CardOptions,
    presentation: CardPresentation<'_>,
    content: impl FnOnce(&mut Ui) -> R,
) -> CardResult<R> {
    paint_card(
        ui,
        title,
        options,
        presentation,
        false,
        None::<fn(&mut Ui)>,
        content,
    )
}

/// Controlled tabs in a Card's header.
pub struct CardTabs<'a, 'items, 'b> {
    /// Stable ID for the tab bar and its panel.
    pub id: Id,
    /// Tab labels and keys, kept by the caller.
    pub items: &'items [crate::TabItem<'a>],
    /// Current key. Use None to display the first enabled tab.
    pub active_key: Option<&'b str>,
    /// Override the size inherited from the Card.
    pub size: Option<Size>,
    /// Optional controls before or after the tab labels.
    pub extras: crate::TabBarExtras<'b>,
}

/// Draw controlled Card tabs. Example: accept the returned Select event to show a new keyed panel.
pub fn card_with_tabs<'a, R>(
    ui: &mut Ui,
    title: &str,
    options: CardOptions,
    presentation: CardPresentation<'_>,
    tabs: CardTabs<'a, '_, '_>,
    panel: impl FnOnce(&mut Ui, &'a str) -> R,
) -> (CardResult<Option<R>>, Option<crate::TabEvent<'a>>) {
    let mut event = None;
    let active = tabs.active_key.map_or_else(
        || tabs.items.iter().find(|item| !item.disabled),
        |key| tabs.items.iter().find(|item| item.key == key),
    );
    let small = options.is_small(ui);
    let size = tabs
        .size
        .unwrap_or(if small { Size::Small } else { Size::Large });
    let padding = if small { 12 } else { 24 };
    let options = CardOptions {
        width: options.width.or_else(|| Some(ui.available_width())),
        ..options
    };
    let mut result = paint_card(
        ui,
        title,
        options,
        presentation,
        false,
        (!tabs.items.is_empty()).then_some(|ui: &mut Ui| {
            Frame::new()
                .inner_margin(egui::Margin::symmetric(padding, 0))
                .show(ui, |ui| {
                    event = ui
                        .push_id(tabs.id, |ui| {
                            crate::navigation::keyed_tabs_bar(
                                ui,
                                tabs.items,
                                active.map(|item| item.key),
                                crate::TabsOptions {
                                    size: Some(size),
                                    ..Default::default()
                                },
                                tabs.extras,
                            )
                        })
                        .inner;
                });
        }),
        |ui| {
            active.map(|item| {
                ui.push_id(tabs.id.with(item.key), |ui| {
                    ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                        node.set_role(egui::Role::TabPanel);
                        node.set_label(item.label);
                    });
                    panel(ui, item.key)
                })
                .inner
            })
        },
    );
    if event.is_some() {
        result.response.mark_changed();
    }
    (result, event)
}

/// Draw a Card with a flush grid body or ordinary body padding. Example: a small Card uses 12 points of padding.
fn paint_card<R>(
    ui: &mut Ui,
    title: &str,
    options: CardOptions,
    presentation: CardPresentation<'_>,
    grid: bool,
    head_tabs: Option<impl FnOnce(&mut Ui)>,
    content: impl FnOnce(&mut Ui) -> R,
) -> CardResult<R> {
    let theme = Theme::current(ui);
    let border = Color32::from_gray(if theme.is_dark() { 48 } else { 240 });
    let root_border = presentation.style.border_color.unwrap_or(border);
    let small = options.is_small(ui);
    let padding = if small { 12 } else { 24 };
    let min_header_height: f32 = if small { 38.0 } else { 56.0 };
    let motion_id = ui.auto_id_with("card elevation");
    let shadow = ui.painter().add(egui::Shape::Noop);
    let surface = ui.painter().add(egui::Shape::Noop);
    let mut card = Frame::new()
        .fill(theme.surface)
        .corner_radius(if grid {
            let header = if title.is_empty() { 0 } else { 8 };
            egui::CornerRadius {
                nw: header,
                ne: header,
                sw: 0,
                se: 0,
            }
        } else {
            egui::CornerRadius::same(8)
        })
        .stroke(egui::Stroke::new(
            if options.borderless && presentation.style.border_color.is_none() {
                0.0
            } else {
                1.0
            },
            root_border,
        ))
        .begin(ui);
    card.content_ui.spacing_mut().item_spacing.y = 0.0;
    // A card's sections are stacked even when the parent places multiple cards side by side.
    let mut body_ui = card
        .content_ui
        .new_child(egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min)));
    let width = options
        .width
        .filter(|width| width.is_finite())
        .map(|width| (width.min(ui.available_width()) - 2.0 * card.frame.stroke.width).max(1.0));
    let width = width.or_else(|| {
        (presentation.cover.is_some() || presentation.loading)
            .then(|| 300.0_f32.min(body_ui.available_width()))
    });
    if let Some(width) = width {
        body_ui.set_width(width);
    }
    let mut activation = None;
    let header = if title.is_empty() && presentation.extra.is_none() {
        None
    } else {
        let metrics = ThemeMetrics::current(ui);
        let font = metrics.font(if small || options.inner {
            Size::Middle
        } else {
            Size::Large
        });
        let mut format = egui::text::TextFormat::simple(
            font,
            presentation.style.title_color.unwrap_or(theme.text),
        );
        format
            .coords
            .push("wght", presentation.style.title_weight.unwrap_or(600.0));
        format.line_height = Some(if small || options.inner { 22.0 } else { 24.0 });
        let mut job = egui::text::LayoutJob::default();
        let extra_width = presentation.extra.map_or(0.0, |extra| {
            ui.painter()
                .layout_no_wrap(
                    extra.label.to_owned(),
                    ThemeMetrics::current(ui).font(Size::Middle),
                    theme.text,
                )
                .size()
                .x
                + 16.0
                + if extra.icon.is_some() { 20.0 } else { 0.0 }
        });
        if let Some(width) = width {
            job.wrap = egui::text::TextWrapping::truncate_at_width(
                (width - f32::from(padding) * 2.0 - extra_width).max(1.0),
            );
        }
        job.append(title, 0.0, format);
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let height = if head_tabs.is_some() {
            galley.size().y + 16.0
        } else {
            min_header_height.max(galley.size().y + if small { 16.0 } else { 32.0 })
        };
        let (rect, response) = body_ui.allocate_exact_size(
            vec2(
                width.unwrap_or(galley.size().x + f32::from(padding) * 2.0 + extra_width),
                height,
            ),
            egui::Sense::hover(),
        );
        if options.inner {
            let ink = if theme.is_dark() {
                Color32::from_white_alpha(10)
            } else {
                Color32::from_black_alpha(5)
            };
            let corners = egui::CornerRadius {
                nw: 7,
                ne: 7,
                sw: 0,
                se: 0,
            };
            body_ui.painter().rect_filled(rect, corners, ink);
        }
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), title));
        let text_position = egui::pos2(
            rect.left() + f32::from(padding),
            if head_tabs.is_some() {
                rect.top() + 16.0
            } else {
                rect.center().y - galley.size().y / 2.0
            },
        );
        body_ui.painter().galley(text_position, galley, theme.text);
        if let Some(extra) = presentation.extra {
            let bounds = egui::Rect::from_min_max(
                egui::pos2(
                    (rect.right() - f32::from(padding) - extra_width).max(rect.left()),
                    rect.top(),
                ),
                egui::pos2(
                    (rect.right() - f32::from(padding)).max(rect.left()),
                    rect.bottom(),
                ),
            );
            if paint_card_action(
                &body_ui,
                bounds,
                response.id.with("extra"),
                extra,
                true,
                presentation.style.extra_color,
            ) {
                activation = Some(CardActivation::Extra);
            }
        }
        // Ant's header overlaps its own divider by one point before the body.
        body_ui.add_space(-1.0);
        Some(rect.bottom() - 0.5)
    };
    let tabs_present = head_tabs.is_some();
    let tabs_divider = body_ui.painter().add(egui::Shape::Noop);
    if let Some(head_tabs) = head_tabs {
        head_tabs(&mut body_ui);
    }
    let tabs_bottom = body_ui.next_widget_position().y;
    if let Some(cover) = presentation.cover
        && cover.height.is_finite()
        && cover.height > 0.0
    {
        let mut corners = egui::CornerRadius::ZERO;
        if header.is_none() && !tabs_present {
            corners = egui::CornerRadius {
                nw: 7,
                ne: 7,
                ..corners
            };
        }
        let (rect, response) = body_ui.allocate_exact_size(
            vec2(body_ui.available_width(), cover.height),
            egui::Sense::hover(),
        );
        if body_ui.is_rect_visible(rect) {
            let shape = egui::epaint::RectShape::filled(rect, corners, Color32::WHITE)
                .with_texture(
                    cover.texture,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                );
            body_ui.painter().add(shape);
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, cover.label));
    }
    let mut body_margin = if grid {
        egui::Margin::ZERO
    } else if options.inner {
        egui::Margin::symmetric(padding, 16)
    } else {
        egui::Margin::same(padding)
    };
    if !grid && let Some(top) = presentation.style.body_top {
        body_margin.top = top;
    }
    let body = Frame::new()
        .inner_margin(body_margin)
        .show(&mut body_ui, |ui| {
            crate::skeleton_loading(
                ui,
                presentation.loading,
                crate::SkeletonOptions {
                    active: true,
                    title: false,
                    rows: Some(4),
                    ..Default::default()
                },
                content,
            )
        })
        .inner;
    if !presentation.actions.is_empty() {
        let width = body_ui.min_rect().width().max(1.0);
        let height = 47.0;
        let (rail, response) =
            body_ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
        let rule = egui::Stroke::new(1.0, border);
        body_ui
            .painter()
            .hline(rail.x_range(), rail.top() + 0.5, rule);
        let step = rail.width() / presentation.actions.len() as f32;
        for (index, action) in presentation.actions.iter().copied().enumerate() {
            let bounds = egui::Rect::from_min_size(
                rail.min + vec2(index as f32 * step, 12.0),
                vec2(step, 22.0),
            );
            if index > 0 {
                body_ui
                    .painter()
                    .vline(bounds.left(), bounds.y_range(), rule);
            }
            if paint_card_action(
                &body_ui,
                bounds,
                response.id.with(index),
                action,
                false,
                presentation.style.action_colors.get(index).copied(),
            ) {
                activation = Some(CardActivation::Action(index));
            }
        }
    }
    if tabs_present {
        let y = tabs_bottom - 0.5;
        let bounds = body_ui.min_rect();
        body_ui.painter().set(
            tabs_divider,
            egui::Shape::line_segment(
                [egui::pos2(bounds.left(), y), egui::pos2(bounds.right(), y)],
                egui::Stroke::new(1.0, border),
            ),
        );
    } else if let Some(y) = header
        && !presentation.style.hide_header_rule
    {
        body_ui.painter().hline(
            body_ui.min_rect().x_range(),
            y,
            egui::Stroke::new(1.0, border),
        );
    }
    card.content_ui.expand_to_include_rect(body_ui.min_rect());
    let bounds = card.frame.widget_rect(card.content_ui.min_rect());
    let hovered = options.hoverable && ui.rect_contains_pointer(bounds);
    let elevation = if options.hoverable {
        card_elevation(ui, motion_id, hovered)
    } else {
        0.0
    };
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if elevation > 0.0 {
        card.frame.stroke.color = root_border.gamma_multiply(1.0 - elevation);
        // Epaint insets the card fill under a visible stroke. Supply the CSS
        // border-box background so the shadow cannot show through the fading edge.
        ui.painter().set(
            surface,
            egui::Shape::rect_filled(bounds, card.frame.corner_radius, theme.surface),
        );
    }
    if let Some(custom) = presentation.style.shadow {
        ui.painter()
            .set(shadow, custom.as_shape(bounds, card.frame.corner_radius));
    } else if elevation > 0.0 || options.borderless {
        ui.painter().set(
            shadow,
            crate::surface::surface_shadow(
                bounds,
                card.frame.corner_radius,
                theme,
                card_shadow_layers(elevation, options.borderless),
            ),
        );
    }
    let mut response = card.end(ui);
    if activation.is_some() {
        response.mark_changed();
    }
    CardResult {
        inner: body,
        response,
        activation,
    }
}

/// Paint Card.Meta with an optional avatar and a muted description. Example: a long title uses an ellipsis.
pub fn card_meta(
    ui: &mut Ui,
    title: &str,
    description: &str,
    avatar: Option<AvatarItem<'_>>,
) -> Response {
    card_meta_styled(ui, title, description, avatar, CardMetaStyle::default())
}

/// Optional colors for the two text regions of Card.Meta.
#[derive(Clone, Copy, Debug, Default)]
pub struct CardMetaStyle {
    /// Title ink override.
    pub title_color: Option<Color32>,
    /// Description ink override.
    pub description_color: Option<Color32>,
}

/// Draw Card.Meta with explicit title and description colors.
pub fn card_meta_styled(
    ui: &mut Ui,
    title: &str,
    description: &str,
    avatar: Option<AvatarItem<'_>>,
    style: CardMetaStyle,
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    Frame::new()
        .outer_margin(egui::Margin::symmetric(0, -4))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                if let Some(avatar) = avatar {
                    avatar_with(ui, avatar, AvatarOptions::default());
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    if !title.is_empty() {
                        let mut format = egui::text::TextFormat::simple(
                            metrics.font(Size::Large),
                            style.title_color.unwrap_or(theme.text),
                        );
                        format.coords.push("wght", 600.0);
                        format.line_height = Some(24.0);
                        let mut job = egui::text::LayoutJob {
                            wrap: egui::text::TextWrapping::truncate_at_width(
                                ui.available_width().max(1.0),
                            ),
                            break_on_newline: false,
                            ..Default::default()
                        };
                        job.append(title, 0.0, format);
                        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                        let (rect, response) =
                            ui.allocate_exact_size(galley.size(), egui::Sense::hover());
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), title)
                        });
                        ui.painter().galley(rect.min, galley, theme.text);
                    }
                    if !description.is_empty() {
                        let ink = if theme.is_dark() {
                            Color32::from_white_alpha(115)
                        } else {
                            Color32::from_black_alpha(115)
                        };
                        paint_text(
                            ui,
                            description,
                            metrics.font(Size::Middle),
                            style
                                .description_color
                                .unwrap_or_else(|| theme.surface.blend(ink)),
                        );
                    }
                });
            });
        })
        .response
}

/// Settings for one Card.Grid cell.
#[derive(Clone, Copy)]
pub struct CardGridCell {
    /// Apply the Card shadow when hovering over this cell.
    pub hoverable: bool,
}

impl Default for CardGridCell {
    /// Enable hover elevation. Example: hovering a default cell raises it.
    fn default() -> Self {
        Self { hoverable: true }
    }
}

/// Draw a Card.Grid with equal-width columns and custom cell content.
/// Example: six cells across four columns wrap two into the second row.
pub fn card_grid(
    ui: &mut Ui,
    title: &str,
    options: CardOptions,
    columns: usize,
    cells: &[CardGridCell],
    mut content: impl FnMut(&mut Ui, usize),
) -> Response {
    let small = options.is_small(ui);
    let padding: f32 = if small { 12.0 } else { 24.0 };
    let options = CardOptions {
        width: options.width.or_else(|| Some(ui.available_width())),
        ..options
    };
    paint_card(
        ui,
        title,
        options,
        CardPresentation::default(),
        true,
        None::<fn(&mut Ui)>,
        |ui| {
            let theme = Theme::current(ui);
            let rule = egui::Stroke::new(
                1.0,
                Color32::from_gray(if theme.is_dark() { 48 } else { 240 }),
            );
            let columns = columns.max(1);
            let cell_width = ui.available_width() / columns as f32;
            let horizontal_padding = padding.min((cell_width - 1.0).max(0.0) * 0.5);
            let mut elevated = Vec::new();
            for (row_index, row) in cells.chunks(columns).enumerate() {
                let origin = ui.next_widget_position();
                let mut height: f32 = 0.0;
                for (column_index, _) in row.iter().enumerate() {
                    let index = row_index * columns + column_index;
                    let offset = vec2(
                        column_index as f32 * cell_width + horizontal_padding,
                        padding,
                    );
                    let bounds = egui::Rect::from_min_size(
                        origin + offset,
                        vec2((cell_width - 2.0 * horizontal_padding).max(0.0), 0.0),
                    );
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt(index)
                            .max_rect(bounds)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    // Keep long content from overlapping neighboring cells when a card is narrow.
                    child.set_clip_rect(ui.clip_rect().intersect(egui::Rect::from_min_max(
                        bounds.min,
                        egui::pos2(bounds.right(), ui.clip_rect().bottom()),
                    )));
                    content(&mut child, index);
                    height = height.max(child.min_rect().height());
                }
                height += 2.0 * padding;
                for (index, cell) in row.iter().enumerate() {
                    let bounds = egui::Rect::from_min_size(
                        origin + vec2(index as f32 * cell_width, 0.0),
                        vec2(cell_width, height),
                    );
                    let hovered = cell.hoverable && ui.rect_contains_pointer(bounds);
                    let elevation = if cell.hoverable {
                        let key = row_index * columns + index;
                        card_elevation(
                            ui,
                            ui.unique_id().with(("card grid elevation", key)),
                            hovered,
                        )
                    } else {
                        0.0
                    };
                    if elevation < 1.0 {
                        // Adjacent cells share a one-point rule that fades as the shadow comes in.
                        let stroke = egui::Stroke::new(
                            rule.width,
                            rule.color.gamma_multiply(1.0 - elevation),
                        );
                        ui.painter()
                            .vline(bounds.right() - 0.5, bounds.y_range(), stroke);
                        ui.painter()
                            .hline(bounds.x_range(), bounds.bottom() - 0.5, stroke);
                    }
                    if elevation > 0.0 {
                        elevated.push((bounds, elevation, hovered));
                    }
                }
                ui.advance_cursor_after_rect(egui::Rect::from_min_size(
                    origin,
                    vec2(ui.available_width(), height),
                ));
            }
            // CSS lifts the currently hovered cell over every row, even while a neighboring shadow fades out.
            for active in [false, true] {
                for &(bounds, elevation, _) in
                    elevated.iter().filter(|(_, _, hovered)| *hovered == active)
                {
                    paint_card_grid_shadow(ui, bounds, theme, elevation);
                }
            }
        },
    )
    .response
}

/// Paint an action text or official icon and give it a keyboard-focusable hit region.
fn paint_card_action(
    ui: &Ui,
    bounds: egui::Rect,
    id: Id,
    action: CardAction<'_>,
    header: bool,
    color: Option<Color32>,
) -> bool {
    let theme = Theme::current(ui);
    let enabled = action.enabled && ui.is_enabled();
    let response = ui.interact(
        bounds,
        id,
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, action.label));
    let color = if !enabled {
        theme.muted
    } else if response.hovered() {
        theme.primary.normal
    } else {
        color.unwrap_or_else(|| {
            if header {
                theme.text
            } else {
                theme.secondary_text()
            }
        })
    };
    let painter = ui
        .painter()
        .with_clip_rect(bounds.intersect(ui.clip_rect()));
    if let Some(icon) = action.icon {
        icon.paint(
            ui,
            egui::Rect::from_center_size(bounds.center(), vec2(14.0, 14.0)),
            crate::IconColors {
                primary: color,
                secondary: theme.surface,
            },
        );
    } else {
        painter.text(
            if header {
                bounds.right_center()
            } else {
                bounds.center()
            },
            if header {
                egui::Align2::RIGHT_CENTER
            } else {
                egui::Align2::CENTER_CENTER
            },
            action.label,
            ThemeMetrics::current(ui).font(Size::Middle),
            color,
        );
    }
    if enabled && response.has_focus() && ThemeMetrics::current(ui).focus_outline {
        painter.rect_stroke(
            bounds.shrink(1.0),
            4,
            egui::Stroke::new(2.0, theme.primary.border_hover),
            egui::StrokeKind::Inside,
        );
    }
    enabled
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
}

/// Sample Card and Card.Grid hover with Ant's 200 ms CSS ease.
/// Example: at 100 ms, a newly hovered card has about 80% elevation.
fn card_elevation(ui: &Ui, id: Id, hovered: bool) -> f32 {
    let now = ui.input(|input| input.time);
    let target = f32::from(hovered);
    let motion = ThemeMetrics::current(ui).motion;
    let sample = |from: f32, to: f32, started: f64, duration: f32| {
        if duration <= 0.0 {
            return to;
        }
        let time = (((now - started) as f32) / duration).clamp(0.0, 1.0);
        egui::lerp(
            from..=to,
            crate::overlays::css_bezier(time, 0.25, 0.1, 0.25, 1.0),
        )
    };
    let value = ui.data_mut(|data| {
        let state = data.get_temp_mut_or(id, (target, target, now, 0.0));
        let (from, to, started, duration) = *state;
        if !motion {
            *state = (target, target, now, 0.0);
            return target;
        }
        let current = sample(from, to, started, duration);
        if target != to {
            // A reversal keeps the current color and uses only the distance already traveled.
            *state = (current, target, now, 0.2 * (target - current).abs());
        }
        current
    });
    if value != target {
        ui.ctx().request_repaint();
    }
    value
}

/// Resolve Ant's three shadow layers at a Card animation sample.
/// Example: elevation zero on a borderless card keeps all three tertiary layers.
fn card_shadow_layers(elevation: f32, borderless: bool) -> [([i8; 2], u8, f32, u8); 3] {
    let raised: [([i8; 2], u8, f32, u8); 3] = [
        ([0, 5], 12, 4.0, 23),
        ([0, 3], 6, 0.0, 31),
        ([0, 1], 2, -2.0, 41),
    ];
    let base = if borderless {
        crate::surface::MESSAGE_PLACEHOLDER_SHADOW
    } else {
        [([0, 0], 0, 0.0, 0); 3]
    };
    std::array::from_fn(|index| {
        let (offset, blur, spread, alpha) = base[index];
        let (raised_offset, raised_blur, raised_spread, raised_alpha) = raised[index];
        let tween = |from, to| egui::lerp(from..=to, elevation);
        (
            [
                0,
                tween(f32::from(offset[1]), f32::from(raised_offset[1])).round() as i8,
            ],
            tween(f32::from(blur), f32::from(raised_blur)).round() as u8,
            tween(spread, raised_spread),
            tween(f32::from(alpha), f32::from(raised_alpha)).round() as u8,
        )
    })
}

/// Draw the outer Grid shadow while retaining the current cell's painted content.
/// Example: the first cell's right shadow overlaps the neighboring rule.
fn paint_card_grid_shadow(ui: &Ui, bounds: egui::Rect, theme: Theme, elevation: f32) {
    use egui::{Rect, pos2};

    let shape = crate::surface::surface_shadow(
        bounds,
        egui::CornerRadius::ZERO,
        theme,
        card_shadow_layers(elevation, false),
    );
    let outer = ui.clip_rect();
    // Use disjoint clips so a corner receives each shadow layer once.
    for clip in [
        Rect::from_min_max(outer.min, pos2(bounds.left(), outer.bottom())),
        Rect::from_min_max(pos2(bounds.right(), outer.top()), outer.max),
        Rect::from_x_y_ranges(bounds.x_range(), outer.top()..=bounds.top()),
        Rect::from_x_y_ranges(bounds.x_range(), bounds.bottom()..=outer.bottom()),
    ] {
        if clip.is_positive() {
            ui.painter().with_clip_rect(clip).add(shape.clone());
        }
    }
}

/// Number of adjacent description columns used by one entry.
#[derive(Clone, Copy, Debug, Default)]
pub enum DescriptionSpan<'a> {
    /// Occupy one logical column.
    #[default]
    One,
    /// Occupy up to the requested number of columns.
    Columns(usize),
    /// Occupy the rest of the current row.
    Fill,
    /// Override the span at matching viewport widths. Use one column below the first breakpoint.
    Responsive(&'a [(f32, usize)]),
}

/// Label and value displayed in a Descriptions grid.
pub struct DescriptionItem<'a> {
    /// Caption for the entry.
    pub label: &'a str,
    /// Value displayed beside or beneath the caption.
    pub value: &'a str,
    /// Number of logical columns occupied by the entry.
    pub span: DescriptionSpan<'a>,
}

impl<'a> DescriptionItem<'a> {
    /// Create a single-column entry. Example: `DescriptionItem::new("Owner", "Ada")`.
    pub const fn new(label: &'a str, value: &'a str) -> Self {
        Self {
            label,
            value,
            span: DescriptionSpan::One,
        }
    }
}

/// Layout and appearance of an Ant Design Descriptions grid.
pub struct DescriptionsOptions<'a> {
    /// Heading above the entries.
    pub title: Option<&'a str>,
    /// Render controls at the end of the header.
    pub extra: Option<&'a dyn Fn(&mut Ui)>,
    /// Number of entries in a row before accounting for spans.
    pub columns: usize,
    /// Viewport breakpoints overriding the number of columns.
    pub responsive_columns: &'a [(f32, usize)],
    /// Supply labels above their corresponding values.
    pub vertical: bool,
    /// Separate cells with a border and shade the label cells.
    pub bordered: bool,
    /// Show a colon after unbordered labels.
    pub colon: bool,
    /// Cell padding density.
    pub size: Size,
    /// Optional text color for all item labels.
    pub label_color: Option<Color32>,
}

impl Default for DescriptionsOptions<'_> {
    /// Start with three columns and inline labels.
    fn default() -> Self {
        Self {
            title: None,
            extra: None,
            columns: 3,
            responsive_columns: &[],
            vertical: false,
            bordered: false,
            colon: true,
            size: Size::Large,
            label_color: None,
        }
    }
}

/// Lay out labels and values in rows. Example: `descriptions(ui, id, &[("Owner", "Ada")])`.
pub fn descriptions(ui: &mut Ui, id: Id, fields: &[(&str, &str)]) {
    let items = fields
        .iter()
        .map(|(label, value)| DescriptionItem::new(label, value))
        .collect::<Vec<_>>();
    descriptions_with(
        ui,
        id,
        &items,
        DescriptionsOptions {
            columns: 1,
            ..Default::default()
        },
    );
}

/// Draw a Descriptions grid. Example: use `DescriptionSpan::Fill` for a full-width note.
pub fn descriptions_with(
    ui: &mut Ui,
    id: Id,
    items: &[DescriptionItem<'_>],
    options: DescriptionsOptions<'_>,
) -> Response {
    descriptions_with_nodes(ui, id, items, options, &mut [])
}

/// Replace the label or value of one Descriptions item with a native egui layout callback.
pub struct DescriptionNode<'a> {
    /// Zero-based index into the entries passed to Descriptions.
    pub item: usize,
    /// Replace the label when true or the value when false.
    pub label: bool,
    /// Preferred dimensions before padding, used to reserve the cell's layout.
    pub size: egui::Vec2,
    /// Render the cell once per frame in its allocated area.
    pub render: &'a mut dyn FnMut(&mut Ui),
}

/// Render a Descriptions grid with interactive cells. Example: replace an item's value with an Ant Button.
pub fn descriptions_with_nodes(
    ui: &mut Ui,
    id: Id,
    items: &[DescriptionItem<'_>],
    options: DescriptionsOptions<'_>,
    nodes: &mut [DescriptionNode<'_>],
) -> Response {
    ui.push_id(id, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let theme = Theme::current(ui);
        let metrics = ThemeMetrics::current(ui);
        let width = ui.available_width().max(1.0);
        paint_descriptions_header(ui, options.title, options.extra, width);
        let viewport_width = ui.ctx().content_rect().width();
        let columns = avatar_breakpoint(options.responsive_columns, viewport_width)
            .unwrap_or(options.columns)
            .clamp(1, (width / 2.0).floor().max(1.0) as usize);
        let rows = description_rows(items, columns, viewport_width);
        let (pad_x, pad_y) = match (options.bordered, options.size) {
            (true, Size::Small) => (16.0, 8.0),
            (true, Size::Middle) => (24.0, 12.0),
            (true, _) => (24.0, 16.0),
            (false, Size::Small) => (0.0, 8.0),
            (false, Size::Middle) => (0.0, 12.0),
            (false, _) => (0.0, 16.0),
        };
        let font = metrics.font(Size::Middle);
        let label_fill = theme.surface.blend(if theme.is_dark() {
            Color32::from_white_alpha(10)
        } else {
            Color32::from_black_alpha(5)
        });
        let split = theme.surface.blend(if theme.is_dark() {
            Color32::from_white_alpha(15)
        } else {
            Color32::from_black_alpha(15)
        });
        let label_color = options.label_color.unwrap_or_else(|| {
            theme.surface.blend(if theme.is_dark() {
                Color32::from_white_alpha(if options.bordered { 166 } else { 115 })
            } else {
                Color32::from_black_alpha(if options.bordered { 166 } else { 115 })
            })
        });
        let grid_width = (width - if options.bordered { 2.0 } else { 0.0 }).max(1.0);
        let colon = (!options.bordered && options.colon).then(|| {
            ui.painter()
                .layout_no_wrap(":".into(), font.clone(), label_color)
        });
        let colon_width = if options.bordered {
            0.0
        } else {
            10.0 + colon.as_ref().map_or(0.0, |glyph| glyph.size().x)
        };
        let widths: Vec<_> = items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                [
                    description_intrinsics(ui, &font, item.label, nodes, index, true, colon_width),
                    description_intrinsics(ui, &font, item.value, nodes, index, false, 0.0),
                ]
            })
            .collect();
        let tracks =
            description_tracks(&rows, columns, grid_width, pad_x, &font, &options, &widths);
        paint_descriptions_grid(
            ui,
            items,
            &options,
            rows,
            &tracks,
            &widths,
            colon,
            colon_width,
            pad_x,
            pad_y,
            font,
            label_fill,
            split,
            label_color,
            theme.text,
            nodes,
        );
    })
    .response
}

/// Draw a Descriptions header. Example: center the title alongside a trailing Edit button.
fn paint_descriptions_header(
    ui: &mut Ui,
    title: Option<&str>,
    extra: Option<&dyn Fn(&mut Ui)>,
    width: f32,
) {
    if title.is_none() && extra.is_none() {
        return;
    }
    let origin = ui.next_widget_position();
    let mut title_width = width;
    let mut height = if title.is_some() { 24.0_f32 } else { 0.0 };
    if let Some(extra) = extra {
        // Render the extra once. Its occupied width determines where the title must truncate.
        let bounds = egui::Rect::from_min_size(origin, vec2(width, height));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("extra")
                .max_rect(bounds)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        child.set_clip_rect(ui.clip_rect().intersect(egui::Rect::from_x_y_ranges(
            bounds.x_range(),
            bounds.top()..=ui.clip_rect().bottom().max(bounds.top()),
        )));
        extra(&mut child);
        title_width = (child.min_rect().left() - origin.x - 8.0).max(0.0);
        height = height.max(child.min_rect().bottom() - origin.y);
    }
    if let Some(title) = title.filter(|_| title_width > 0.0) {
        let theme = Theme::current(ui);
        let mut format =
            egui::text::TextFormat::simple(ThemeMetrics::current(ui).font(Size::Large), theme.text);
        format.coords.push("wght", 600.0);
        format.line_height = Some(24.0);
        let mut job = egui::text::LayoutJob {
            wrap: egui::text::TextWrapping::truncate_at_width(title_width),
            break_on_newline: false,
            ..Default::default()
        };
        job.append(title, 0.0, format);
        let label = ui.fonts_mut(|fonts| fonts.layout_job(job));
        height = height.max(label.size().y);
        let position = origin + vec2(0.0, (height - label.size().y) / 2.0);
        let bounds = egui::Rect::from_min_size(position, label.size());
        ui.interact(bounds, ui.unique_id().with("title"), egui::Sense::hover())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), title));
        ui.painter().galley(position, label, theme.text);
    }
    ui.advance_cursor_after_rect(egui::Rect::from_min_size(origin, vec2(width, height)));
    ui.add_space(20.0);
}

/// Read a custom cell's sizing hint. Example: a custom value reserves its requested height.
fn description_node_size(
    nodes: &[DescriptionNode<'_>],
    item: usize,
    label: bool,
) -> Option<(usize, egui::Vec2)> {
    nodes
        .iter()
        .enumerate()
        .find(|(_, node)| node.item == item && node.label == label)
        .map(|(index, node)| {
            let size = node.size;
            (
                index,
                if size.is_finite() {
                    size.max(egui::Vec2::ZERO)
                } else {
                    egui::Vec2::ZERO
                },
            )
        })
}

/// Pack entries in viewport order. Example: a span of three uses two slots if only two remain.
fn description_rows(
    items: &[DescriptionItem<'_>],
    columns: usize,
    viewport_width: f32,
) -> Vec<Vec<(usize, usize)>> {
    let mut rows = Vec::new();
    let mut remaining = columns;
    let mut row = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let span = match item.span {
            DescriptionSpan::One => 1,
            DescriptionSpan::Columns(count) => count.clamp(1, remaining),
            DescriptionSpan::Fill => remaining,
            DescriptionSpan::Responsive(spans) => avatar_breakpoint(spans, viewport_width)
                .unwrap_or(1)
                .clamp(1, remaining),
        };
        remaining -= span;
        row.push((index, span));
        if remaining == 0 {
            rows.push(std::mem::take(&mut row));
            remaining = columns;
        }
    }
    if let Some(last) = row.last_mut() {
        last.1 += remaining;
        rows.push(row);
    }
    rows
}

/// Measure the width before and after wrapping. Example: the minimum value width for “Ant Design” is one glyph.
fn description_intrinsics(
    ui: &Ui,
    font: &egui::FontId,
    text: &str,
    nodes: &[DescriptionNode<'_>],
    index: usize,
    label: bool,
    colon: f32,
) -> [f32; 2] {
    if let Some((_, size)) = description_node_size(nodes, index, label) {
        return [size.x + colon; 2];
    }
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let mut minimum = 0.0_f32;
    for row in &galley.rows {
        let mut start = None;
        for glyph in &row.glyphs {
            match (label, glyph.chr) {
                (false, _) => minimum = minimum.max(glyph.advance_width),
                (true, ch) if ch.is_whitespace() && ch != '\u{a0}' => start = None,
                (true, ch) if matches!(ch, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}') =>
                {
                    minimum = minimum.max(glyph.advance_width);
                    start = None;
                }
                (true, ch) => {
                    let left = *start.get_or_insert(glyph.pos.x);
                    minimum = minimum.max(glyph.max_x() - left);
                    if ch == '-' {
                        start = None;
                    }
                }
            }
        }
    }
    [minimum + colon, galley.size().x + colon]
}

/// Distribute available width between the minimum and preferred widths. Example: `[40, 80]` gets 60 at half the available growth.
fn description_distribute(tracks: &[Option<[f32; 2]>], width: f32) -> Vec<f32> {
    let (minimum, preferred, active) = tracks
        .iter()
        .flatten()
        .fold((0.0, 0.0, 0), |(minimum, preferred, active), size| {
            (minimum + size[0], preferred + size[1], active + 1)
        });
    tracks
        .iter()
        .map(|track| {
            let Some([min, max]) = *track else {
                return 0.0;
            };
            if width <= minimum && minimum > 0.0 {
                min * (width / minimum)
            } else if width < preferred {
                min + (max - min) * ((width - minimum) / (preferred - minimum))
            } else if preferred > 0.0 {
                max * (width / preferred)
            } else {
                width / active as f32
            }
        })
        .collect()
}

/// Find shared column edges from the cells' intrinsic widths. Example: a full-span cell adds width to the columns it occupies.
fn description_tracks(
    rows: &[Vec<(usize, usize)>],
    columns: usize,
    width: f32,
    padding: f32,
    font: &egui::FontId,
    options: &DescriptionsOptions<'_>,
    widths: &[[[f32; 2]; 2]],
) -> Vec<f32> {
    let multiplier = if options.bordered && !options.vertical {
        2
    } else {
        1
    };
    let track_count = columns * multiplier;
    let mut tracks = vec![None; track_count];
    let mut spans = Vec::new();
    for row in rows {
        let mut column = 0;
        for &(index, span) in row {
            let next = column + span * multiplier;
            let [label, value] = widths[index];
            let mut add_cell = |start: usize, end: usize, size: [f32; 2]| {
                let padding = if options.bordered {
                    padding * 2.0 + f32::from(start > 0) * 0.5 + f32::from(end < track_count) * 0.5
                } else {
                    1.0 + f32::from(end < track_count) * 16.0
                };
                let size = size.map(|part| part + padding);
                let track = tracks[start].get_or_insert([0.0_f32; 2]);
                if end == start + 1 {
                    *track = [track[0].max(size[0]), track[1].max(size[1])];
                } else {
                    spans.push((start..end, size));
                }
            };
            if options.vertical {
                add_cell(
                    column,
                    next,
                    [label[0].max(value[0]), label[1].max(value[1])],
                );
            } else if options.bordered {
                add_cell(column, column + 1, label);
                add_cell(column + 1, next, value);
            } else {
                // The inline value's flex minimum is one em, even for a short value.
                let minimum = label[0] + font.size.max(value[0]);
                add_cell(column, next, [minimum, minimum.max(label[1] + value[1])]);
            }
            column = next;
        }
    }
    // Resolve shorter spans first. Columns only covered by a span share its first track.
    spans.sort_by_key(|(range, _)| (range.len(), range.start));
    for (range, [minimum, preferred]) in spans {
        let selected = &mut tracks[range];
        let minimums = description_distribute(selected, minimum);
        for (track, assigned) in selected.iter_mut().zip(minimums) {
            if let Some([min, max]) = track {
                *min = min.max(assigned);
                *max = max.max(*min);
            }
        }
        let preferreds = description_distribute(selected, preferred);
        for (track, assigned) in selected.iter_mut().zip(preferreds) {
            if let Some([_, max]) = track {
                *max = max.max(assigned);
            }
        }
    }
    let mut edge = 0.0;
    let mut edges = vec![edge];
    for track in description_distribute(&tracks, width) {
        edge += track;
        edges.push(edge);
    }
    *edges.last_mut().expect("at least one track") = width;
    edges
}

/// Wrap values at line boundaries. Example: a space between two split words does not form a row.
fn description_value_galley(
    ui: &mut Ui,
    mut job: egui::text::LayoutJob,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    job.wrap.max_width = width.max(1.0);
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job.clone()));
    let is_wrapped_space = |row: &egui::epaint::text::PlacedRow| {
        !row.ends_with_newline
            && !row.glyphs.is_empty()
            && row.glyphs.iter().all(|glyph| glyph.chr == ' ')
    };
    if !galley.rows.iter().any(is_wrapped_space) {
        return galley;
    }
    // egui preserves wrapped whitespace for editor cursor mapping. Descriptions
    // draws static text, so discard blank soft lines and keep authored newlines.
    let text = galley
        .rows
        .iter()
        .filter(|row| !is_wrapped_space(row))
        .map(|row| row.text())
        .collect::<Vec<_>>()
        .join("\n");
    let job = egui::text::LayoutJob::simple_format(text, job.sections[0].format.clone());
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

/// Lay out a complete grid and paint its cells inside a shared outer border.
#[allow(clippy::too_many_arguments)]
fn paint_descriptions_grid(
    ui: &mut Ui,
    items: &[DescriptionItem<'_>],
    options: &DescriptionsOptions<'_>,
    rows: Vec<Vec<(usize, usize)>>,
    tracks: &[f32],
    widths: &[[[f32; 2]; 2]],
    colon: Option<std::sync::Arc<egui::Galley>>,
    colon_width: f32,
    pad_x: f32,
    pad_y: f32,
    font: egui::FontId,
    label_fill: Color32,
    split: Color32,
    label_color: Color32,
    text: Color32,
    nodes: &mut [DescriptionNode<'_>],
) {
    if rows.is_empty() {
        return;
    }
    let border = if options.bordered {
        egui::Stroke::new(1.0, split)
    } else {
        egui::Stroke::NONE
    };
    Frame::new().stroke(border).corner_radius(8).show(ui, |ui| {
        for (row_index, row) in rows.iter().enumerate() {
            let mut column = 0;
            let mut cells = Vec::with_capacity(row.len() * 2);
            let mut label_height = 22.0_f32;
            let mut value_height = 22.0_f32;
            for &(index, span) in row {
                let item = &items[index];
                let next = column
                    + span
                        * if options.vertical || !options.bordered {
                            1
                        } else {
                            2
                        };
                let width = tracks[next] - tracks[column];
                let label_node = description_node_size(nodes, index, true);
                let value_node = description_node_size(nodes, index, false);
                let has_next_item = next + 1 < tracks.len();
                let internal_edge = f32::from(has_next_item) * 0.5;
                let plain_end = f32::from(has_next_item) * 16.0;
                let label_width = if options.vertical {
                    width
                } else if options.bordered {
                    tracks[column + 1] - tracks[column]
                } else {
                    let [_, desired] = widths[index][0];
                    (desired.min((width - font.size - plain_end - 1.0).max(0.0)) + 1.0).min(width)
                };
                let mut label_format = egui::text::TextFormat::simple(font.clone(), label_color);
                label_format.line_height = Some(22.0);
                let mut value_format = egui::text::TextFormat::simple(font.clone(), text);
                value_format.line_height = Some(22.0);
                let value_width = if options.vertical {
                    width
                } else {
                    width - label_width
                };
                let label_job =
                    egui::text::LayoutJob::simple_format(item.label.to_owned(), label_format);
                let value_job =
                    egui::text::LayoutJob::simple_format(item.value.to_owned(), value_format);
                let (label_start, label_end, value_start, value_end) = if options.bordered {
                    (
                        pad_x + f32::from(column > 0) * 0.5,
                        pad_x + if options.vertical { internal_edge } else { 0.5 },
                        pad_x + f32::from(!options.vertical || column > 0) * 0.5,
                        pad_x + internal_edge,
                    )
                } else if options.vertical {
                    (1.0, plain_end, 1.0, plain_end)
                } else {
                    (1.0, 0.0, 0.0, plain_end)
                };
                let label = ui.fonts_mut(|fonts| {
                    let mut job = label_job;
                    let width = label_width - label_start - label_end - colon_width;
                    job.wrap.max_width = width.max(widths[index][0][0] - colon_width).max(1.0);
                    fonts.layout_job(job)
                });
                let value =
                    description_value_galley(ui, value_job, value_width - value_start - value_end);
                label_height =
                    label_height.max(label_node.map_or(label.size().y, |(_, size)| size.y));
                value_height =
                    value_height.max(value_node.map_or(value.size().y, |(_, size)| size.y));
                cells.push((
                    index,
                    tracks[column],
                    label_width,
                    value_width,
                    label,
                    value,
                    label_node,
                    value_node,
                    [label_start, label_end],
                    [value_start, value_end],
                ));
                column = next;
            }
            let heights = if options.vertical {
                [label_height, value_height]
            } else {
                [label_height.max(value_height); 2]
            };
            let row_padding = if options.bordered { 2.0 * pad_y } else { 1.0 };
            let label_row_padding = if options.bordered { 1.0 } else { pad_y };
            let height = if options.vertical {
                heights[0] + heights[1] + 2.0 * row_padding + label_row_padding
            } else {
                heights[0] + row_padding
            };
            let (row_rect, _) =
                ui.allocate_exact_size(vec2(tracks[column], height), egui::Sense::hover());
            let split_y = row_rect.top() + heights[0] + row_padding + label_row_padding;
            let mut rules = Vec::new();
            for (
                index,
                start,
                label_width,
                value_width,
                label,
                value,
                label_node,
                value_node,
                label_padding,
                value_padding,
            ) in cells
            {
                let x = row_rect.left() + start;
                let (label_rect, value_rect) = if options.vertical {
                    (
                        egui::Rect::from_min_max(
                            egui::pos2(x, row_rect.top()),
                            egui::pos2(x + label_width, split_y),
                        ),
                        egui::Rect::from_min_max(
                            egui::pos2(x, split_y),
                            egui::pos2(x + value_width, row_rect.bottom()),
                        ),
                    )
                } else {
                    (
                        egui::Rect::from_min_size(
                            egui::pos2(x, row_rect.top()),
                            vec2(label_width, height),
                        ),
                        egui::Rect::from_min_size(
                            egui::pos2(x + label_width, row_rect.top()),
                            vec2(value_width, height),
                        ),
                    )
                };
                if options.bordered {
                    let mut corners = egui::CornerRadius::ZERO;
                    if label_rect.left() <= row_rect.left() + 0.01 {
                        if row_index == 0 {
                            corners.nw = 7;
                        }
                        if row_index + 1 == rows.len() && !options.vertical {
                            corners.sw = 7;
                        }
                    }
                    if label_rect.right() >= row_rect.right() - 0.01 && row_index == 0 {
                        corners.ne = 7;
                    }
                    ui.painter().rect_filled(label_rect, corners, label_fill);
                    if label_rect.right() < row_rect.right() - 0.01 {
                        rules.push(label_rect);
                    }
                    if value_rect.right() < row_rect.right() - 0.01 {
                        rules.push(value_rect);
                    }
                }
                for (label, rect, galley, node, [left, right]) in [
                    (true, label_rect, label, label_node, label_padding),
                    (false, value_rect, value, value_node, value_padding),
                ] {
                    let item_height = node.map_or(galley.size().y, |(_, size)| size.y);
                    let pad_top = if options.bordered {
                        let divider = f32::from(options.vertical && label);
                        ((rect.height() - divider - item_height) / 2.0).max(0.0)
                    } else {
                        1.0
                    };
                    let position = rect.min + vec2(left, pad_top);
                    let cell_id = ui.make_persistent_id((index, label));
                    let horizontal_padding = left + right + if label { colon_width } else { 0.0 };
                    let content = egui::Rect::from_min_size(
                        position,
                        vec2((rect.width() - horizontal_padding).max(0.0), item_height),
                    );
                    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
                    if label && let Some(colon) = &colon {
                        let x = (widths[index][0][1] - colon_width).min(content.width());
                        painter.galley(position + vec2(x + 2.0, -0.5), colon.clone(), label_color);
                    }
                    if let Some((node, _)) = node {
                        if content.is_positive() && ui.is_rect_visible(content) {
                            let mut child = ui.new_child(
                                egui::UiBuilder::new()
                                    // A viewport resize can move this item to another row.
                                    .scope_id(cell_id)
                                    .max_rect(content)
                                    .layout(egui::Layout::top_down(egui::Align::Min)),
                            );
                            child.set_clip_rect(content.intersect(ui.clip_rect()));
                            (nodes[node].render)(&mut child);
                        }
                        continue;
                    }
                    painter.galley(position, galley, Color32::PLACEHOLDER);
                    ui.interact(rect, cell_id, egui::Sense::hover())
                        .widget_info(|| {
                            let item = &items[index];
                            egui::WidgetInfo::labeled(
                                egui::Role::Label,
                                ui.is_enabled(),
                                if label { item.label } else { item.value },
                            )
                        });
                }
            }
            for rect in rules {
                ui.painter()
                    .vline(rect.right().round() - 0.5, rect.y_range(), border);
            }
            if options.vertical && options.bordered {
                ui.painter()
                    .hline(row_rect.x_range(), split_y - 0.5, border);
            }
            if row_index + 1 < rows.len() {
                if options.bordered {
                    ui.painter()
                        .hline(row_rect.x_range(), row_rect.bottom() + 0.5, border);
                    ui.add_space(1.0);
                } else {
                    ui.add_space(pad_y);
                }
            }
        }
    });
}

/// Display a sequence of rows. Example: `list(ui, &["Apples", "Oranges"])`.
pub fn list(ui: &mut Ui, items: &[&str]) {
    list_with(ui, items, ListOptions::default());
}

/// Configure the frame and spacing of an Ant Design List.
pub struct ListOptions<'a> {
    /// Header text above the rows.
    pub header: Option<&'a str>,
    /// Footer text below the rows.
    pub footer: Option<&'a str>,
    /// Draw an outer border and add horizontal row padding.
    pub bordered: bool,
    /// Paint a divider between adjacent rows.
    pub split: bool,
    /// Row density.
    pub size: Size,
    /// Empty description when there are no items.
    pub empty_text: &'a str,
}

impl Default for ListOptions<'_> {
    /// Render a standard-density split list. Example: pass an empty slice to show No data.
    fn default() -> Self {
        Self {
            header: None,
            footer: None,
            bordered: false,
            split: true,
            size: Size::Middle,
            empty_text: "No data",
        }
    }
}

/// Render a List with optional header and footer. Example: set `bordered` for a framed list.
pub fn list_with(ui: &mut Ui, items: &[&str], options: ListOptions<'_>) -> Response {
    let theme = Theme::current(ui);
    let split = theme.surface.blend(if theme.is_dark() {
        Color32::from_white_alpha(23)
    } else {
        Color32::from_black_alpha(15)
    });
    let stroke = if options.bordered {
        egui::Stroke::new(1.0, split)
    } else {
        egui::Stroke::NONE
    };
    let vertical = match options.size {
        Size::Small => 8,
        Size::Large => 16,
        _ => 12,
    };
    let horizontal = if options.bordered {
        if options.size == Size::Small { 16 } else { 24 }
    } else {
        0
    };
    let frame = Frame::new().stroke(stroke).corner_radius(8);
    frame
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            let rows = options
                .header
                .into_iter()
                .chain(items.iter().copied())
                .chain(options.footer);
            let count = items.len()
                + usize::from(options.header.is_some())
                + usize::from(options.footer.is_some());
            for (index, row) in rows.enumerate() {
                if options.header.is_some() && items.is_empty() && index == 1 {
                    crate::empty(ui, options.empty_text);
                }
                Frame::new()
                    .inner_margin(egui::Margin::symmetric(horizontal, vertical))
                    .show(ui, |ui| {
                        typography(ui, TextKind::Body, row);
                    });
                if index + 1 < count && options.split {
                    let (rule, _) = ui
                        .allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
                    ui.painter().rect_filled(rule, 0, split);
                }
            }
            if items.is_empty() && (options.header.is_none() || options.footer.is_none()) {
                crate::empty(ui, options.empty_text);
            }
        })
        .response
}

/// A List item's title, description, optional avatar, and actions.
#[derive(Default)]
pub struct ListItem<'a> {
    /// Stable identity within the list.
    pub key: &'a str,
    /// Main label shown above the description.
    pub title: &'a str,
    /// Muted supporting text.
    pub description: &'a str,
    /// Avatar shown at the start of the item.
    pub avatar: Option<AvatarItem<'a>>,
    /// Actions available for this item.
    pub actions: &'a [ListAction<'a>],
    /// Custom renderers for metadata and secondary content.
    pub presentation: ListItemPresentation<'a>,
}

/// Custom UI for an Ant List item.
#[derive(Clone, Copy, Default)]
pub struct ListItemPresentation<'a> {
    /// Render a replacement for the built-in avatar.
    pub avatar: Option<&'a dyn Fn(&mut Ui)>,
    /// Render a replacement for the plain title.
    pub title: Option<&'a dyn Fn(&mut Ui)>,
    /// Render a replacement for the plain description.
    pub description: Option<&'a dyn Fn(&mut Ui)>,
    /// Draw additional row content below the item's metadata.
    pub content: Option<&'a dyn Fn(&mut Ui)>,
    /// Draw the extra area, placed alongside the main item when space permits.
    pub extra: Option<ListExtra<'a>>,
}

/// Custom content paired with the width it needs in a List item.
#[derive(Clone, Copy)]
pub struct ListExtra<'a> {
    /// Desired width in points, limited by the List viewport.
    pub width: f32,
    /// Render within the assigned width. Keep output within the supplied UI.
    pub render: &'a dyn Fn(&mut Ui),
}

/// One button in an Ant List item action rail.
pub struct ListAction<'a> {
    /// Visible and accessible action name.
    pub label: &'a str,
    /// Optional leading Ant icon.
    pub icon: Option<crate::OfficialIcon>,
    /// Whether the action accepts activation.
    pub enabled: bool,
}

/// Optional grid configuration for rendering List items side by side.
pub struct ListGrid<'a> {
    /// Column count before responsive overrides.
    pub columns: usize,
    /// Horizontal and vertical spacing between items.
    pub gutter: f32,
    /// Pairs of minimum viewport width and column count.
    pub responsive_columns: &'a [(f32, usize)],
}

/// Location of a List's pagination controls.
#[derive(Clone, Copy, Default)]
pub enum ListPaginationPosition {
    /// Show controls above the items.
    Top,
    /// Show controls below the items.
    #[default]
    Bottom,
    /// Draw controls above and below the items.
    Both,
}

/// Caller-owned List pagination and its control layout.
pub struct ListPagination<'a> {
    /// Selected page and page size.
    pub state: &'a mut crate::PaginationState,
    /// Position of the pagination controls.
    pub position: ListPaginationPosition,
    /// Horizontal alignment of the pagination controls.
    pub align: egui::Align,
    /// Options passed to the Ant Pagination component.
    pub options: crate::PaginationOptions<'a>,
}

/// Configuration for the metadata and actions of an Ant List.
#[derive(Default)]
pub struct RichListOptions<'a> {
    /// List frame, header, footer, and density.
    pub frame: ListOptions<'a>,
    /// Position actions below each item's text.
    pub vertical: bool,
    /// Optional grid layout.
    pub grid: Option<ListGrid<'a>>,
    /// Optional pagination of the supplied items.
    pub pagination: Option<ListPagination<'a>>,
    /// Optional Ant Spin that masks the items while loading.
    pub loading: Option<crate::SpinOptions<'a>>,
    /// Replace the compact Empty illustration and description when there are no items.
    pub empty: Option<&'a dyn Fn(&mut Ui)>,
}

/// Result of rendering an Ant List with metadata and actions.
pub struct ListResult<'a> {
    /// Overall response including frame and pagination.
    pub response: Response,
    /// Stable key and index of the activated action.
    pub action: Option<(&'a str, usize)>,
    /// Whether pagination was changed by the user.
    pub page_changed: bool,
}

/// Render controlled List items. Example: a page size of two shows items 3–4 on page two.
pub fn list_items<'a>(
    ui: &mut Ui,
    id: Id,
    items: &[ListItem<'a>],
    mut options: RichListOptions<'_>,
) -> ListResult<'a> {
    let theme = Theme::current(ui);
    let border = if options.frame.bordered {
        egui::Stroke::new(1.0, theme.border)
    } else {
        egui::Stroke::NONE
    };
    let mut result = ui.push_id(id, |ui| {
        Frame::new()
            .stroke(border)
            .corner_radius(8)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                let total = items.len();
                let mut page_changed = false;
                if let Some(page) = options.pagination.as_mut()
                    && matches!(
                        page.position,
                        ListPaginationPosition::Top | ListPaginationPosition::Both
                    )
                {
                    page_changed |= paint_list_pager(
                        ui,
                        id.with("top"),
                        total,
                        page,
                        options.frame.bordered,
                        true,
                    );
                }
                let visible = if let Some(page) = options.pagination.as_ref() {
                    let size = page.state.page_size.max(1);
                    let number = page.state.current.clamp(1, total.div_ceil(size).max(1));
                    let start = (number - 1).saturating_mul(size).min(total);
                    &items[start..start.saturating_add(size).min(total)]
                } else {
                    items
                };
                let action = paint_list_items(ui, id, visible, &options);
                if let Some(page) = options.pagination.as_mut()
                    && matches!(
                        page.position,
                        ListPaginationPosition::Bottom | ListPaginationPosition::Both
                    )
                {
                    page_changed |= paint_list_pager(
                        ui,
                        id.with("bottom"),
                        total,
                        page,
                        options.frame.bordered,
                        false,
                    );
                }
                (action, page_changed)
            })
            .inner
    });
    let (action, page_changed) = result.inner;
    if page_changed {
        // The bottom pager runs after the rows and needs a frame to show the new slice.
        ui.ctx().request_repaint();
    }
    if action.is_some() || page_changed {
        result.response.mark_changed();
    }
    ListResult {
        response: result.response,
        action,
        page_changed,
    }
}

/// Paint the pager within the List. Example: end alignment keeps Next page at the right.
fn paint_list_pager(
    ui: &mut Ui,
    id: Id,
    total: usize,
    page: &mut ListPagination<'_>,
    bordered: bool,
    top: bool,
) -> bool {
    if page.options.hide_on_single_page && total <= page.state.page_size.max(1) {
        return false;
    }
    let horizontal = if bordered { 24 } else { 0 };
    let vertical = if bordered { 16 } else { 24 };
    Frame::new()
        .inner_margin(egui::Margin {
            left: horizontal,
            right: horizontal,
            top: vertical,
            bottom: if bordered || top { vertical } else { 0 },
        })
        .show(ui, |ui| {
            let bounds = ui.available_rect_before_wrap();
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut rect = bounds;
            if page.align != egui::Align::Min {
                // Top-down right alignment reverses nested horizontal layouts in egui.
                // Measure an inert copy so the visible pager always runs left to right.
                let measure_id = id.with("measure");
                let mut measure = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(measure_id)
                        .max_rect(bounds)
                        .layout(layout)
                        .sizing_pass()
                        .invisible(),
                );
                let mut measured_page = *page.state;
                crate::pagination_with(
                    &mut measure,
                    measure_id,
                    total,
                    &mut measured_page,
                    page.options,
                );
                let spare = (bounds.width() - measure.min_rect().width()).max(0.0);
                rect.min.x += if page.align == egui::Align::Center {
                    spare * 0.5
                } else {
                    spare
                };
            }
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(layout), |ui| {
                crate::pagination_with(ui, id, total, page.state, page.options)
            })
            .inner
        })
        .inner
}

/// Draw the List contents. Example: a two-column grid lays out adjacent entries side by side.
fn paint_list_items<'a>(
    ui: &mut Ui,
    id: Id,
    items: &[ListItem<'a>],
    options: &RichListOptions<'_>,
) -> Option<(&'a str, usize)> {
    let theme = Theme::current(ui);
    let split = theme.surface.blend(if theme.is_dark() {
        Color32::from_white_alpha(23)
    } else {
        Color32::from_black_alpha(15)
    });
    let margin = egui::Margin::symmetric(
        if options.frame.bordered {
            if options.frame.size == Size::Small {
                16
            } else {
                24
            }
        } else {
            0
        },
        match options.frame.size {
            Size::Small => 8,
            Size::Middle => 12,
            _ => 16,
        },
    );
    ui.scope(|ui| {
        ui.set_min_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        if let Some(header) = options.frame.header {
            Frame::new().inner_margin(margin).show(ui, |ui| {
                typography(ui, TextKind::Body, header);
            });
            if options.frame.split {
                paint_list_rule(ui, split);
            }
        }
        let loading = options.loading.unwrap_or(crate::SpinOptions {
            spinning: false,
            ..Default::default()
        });
        let action = crate::spin_nested(ui, id.with("list-loading"), loading, |ui| {
            ui.set_min_width(ui.available_width());
            paint_list_body(ui, items, options, margin, split, loading.spinning)
        })
        .inner;
        if let Some(footer) = options.frame.footer {
            if options.frame.split
                && options.frame.bordered
                && items.is_empty()
                && !loading.spinning
            {
                paint_list_rule(ui, split);
            }
            Frame::new().inner_margin(margin).show(ui, |ui| {
                typography(ui, TextKind::Body, footer);
            });
        }
        action
    })
    .inner
}

/// Draw the area covered by Spin. Example: an empty loading list reserves 53 points.
fn paint_list_body<'a>(
    ui: &mut Ui,
    items: &[ListItem<'a>],
    options: &RichListOptions<'_>,
    margin: egui::Margin,
    split: Color32,
    loading: bool,
) -> Option<(&'a str, usize)> {
    let mut action = None;
    if items.is_empty() {
        if loading {
            ui.set_min_height(53.0);
        } else {
            Frame::new().inner_margin(16).show(ui, |ui| {
                if let Some(empty) = options.empty {
                    ui.vertical_centered(empty);
                } else {
                    crate::empty(ui, options.frame.empty_text);
                }
            });
        }
    } else if let Some(grid) = options.grid.as_ref() {
        let columns = avatar_breakpoint(grid.responsive_columns, ui.ctx().content_rect().width())
            .unwrap_or(grid.columns)
            .max(1);
        let gutter = if grid.gutter.is_finite() {
            grid.gutter.max(0.0)
        } else {
            16.0
        };
        let gap = if columns > 1 {
            gutter.min(ui.available_width() / (columns - 1) as f32)
        } else {
            0.0
        };
        let width = ((ui.available_width() - gap * (columns - 1) as f32) / columns as f32).max(1.0);
        for row in items.chunks(columns) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for item in row {
                    ui.allocate_ui_with_layout(
                        vec2(width, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(width);
                            let edit = Frame::new()
                                .inner_margin(egui::Margin::symmetric(margin.left, 0))
                                .show(ui, |ui| {
                                    Frame::new()
                                        .corner_radius(8)
                                        .stroke(egui::Stroke::new(1.0, split))
                                        .inner_margin(24)
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            paint_list_item(ui, item, true, false, split)
                                        })
                                        .inner
                                })
                                .inner;
                            if edit.is_some() {
                                action = edit;
                            }
                        },
                    );
                }
            });
            ui.add_space(gutter);
        }
    } else {
        for (index, item) in items.iter().enumerate() {
            let edit = Frame::new()
                .inner_margin(margin)
                .show(ui, |ui| {
                    paint_list_item(ui, item, options.vertical, options.vertical, split)
                })
                .inner;
            if edit.is_some() {
                action = edit;
            }
            if options.frame.split && index + 1 < items.len() {
                paint_list_rule(ui, split);
            }
        }
    }
    action
}

/// Render one item. Example: one enabled action returns the item key and index zero.
fn paint_list_item<'a>(
    ui: &mut Ui,
    item: &ListItem<'a>,
    stack_actions: bool,
    large_title: bool,
    split: Color32,
) -> Option<(&'a str, usize)> {
    let action = ui
        .push_id(item.key, |ui| {
            let Some(extra) = item.presentation.extra else {
                return paint_list_item_main(ui, item, stack_actions, large_title, split);
            };
            let width = ui.available_width();
            let extra_width = if extra.width.is_finite() {
                extra.width.clamp(0.0, width)
            } else {
                width
            };
            let gap = 24.0;
            let content_floor = if stack_actions { 220.0 } else { 64.0 };
            if width < extra_width + gap + content_floor {
                if stack_actions {
                    // The narrow Ant vertical layout wraps its extra above the main content.
                    ui.vertical_centered(|ui| paint_list_extra(ui, extra, extra_width));
                    ui.add_space(16.0);
                    return paint_list_item_main(ui, item, stack_actions, large_title, split);
                }
                let action = paint_list_item_main(ui, item, stack_actions, large_title, split);
                ui.add_space(16.0);
                paint_list_extra(ui, extra, extra_width);
                return action;
            }
            let main_width = (width - extra_width - gap).max(1.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let main = ui.allocate_ui_with_layout(
                    vec2(main_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(main_width);
                        paint_list_item_main(ui, item, stack_actions, large_title, split)
                    },
                );
                paint_list_extra(ui, extra, extra_width.min(ui.available_width()));
                main.inner
            })
            .inner
        })
        .inner;
    action.map(|index| (item.key, index))
}

/// Draw a bounded item extra. Example: a 272-point illustration occupies the aside.
fn paint_list_extra(ui: &mut Ui, extra: ListExtra<'_>, width: f32) {
    ui.allocate_ui_with_layout(
        vec2(width, 0.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            (extra.render)(ui);
        },
    );
}

/// Draw metadata and actions. Example: a long description wraps inside the main column.
fn paint_list_item_main(
    ui: &mut Ui,
    item: &ListItem<'_>,
    stack_actions: bool,
    large_title: bool,
    split: Color32,
) -> Option<usize> {
    let metrics = ThemeMetrics::current(ui);
    let theme = Theme::current(ui);
    let font = metrics.font(Size::Middle);
    let description_color = theme.surface.blend(if theme.is_dark() {
        Color32::from_white_alpha(115)
    } else {
        Color32::from_black_alpha(115)
    });
    let presentation = item.presentation;
    let meta = |ui: &mut Ui| {
        if item.avatar.is_some()
            || presentation.avatar.is_some()
            || !item.title.is_empty()
            || presentation.title.is_some()
            || !item.description.is_empty()
            || presentation.description.is_some()
        {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                if let Some(render) = presentation.avatar {
                    render(ui);
                } else if let Some(avatar) = item.avatar {
                    avatar_with(ui, avatar, AvatarOptions::default());
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = if large_title { 12.0 } else { 4.0 };
                    if let Some(render) = presentation.title {
                        render(ui);
                    } else if !item.title.is_empty() {
                        let mut title = egui::text::TextFormat::simple(
                            metrics.font(if large_title {
                                Size::Large
                            } else {
                                Size::Middle
                            }),
                            theme.text,
                        );
                        title.coords.push("wght", 700.0);
                        title.line_height = Some(if large_title { 24.0 } else { 22.0 });
                        paint_text_format(ui, item.title, title);
                    }
                    if let Some(render) = presentation.description {
                        render(ui);
                    } else if !item.description.is_empty() {
                        paint_text(ui, item.description, font.clone(), description_color);
                    }
                });
            });
            if presentation.content.is_some() && large_title {
                ui.add_space(16.0);
            }
        }
        if let Some(render) = presentation.content {
            render(ui);
        }
    };
    if item.actions.is_empty() {
        meta(ui);
        None
    } else if stack_actions {
        meta(ui);
        ui.add_space(16.0);
        paint_list_actions(ui, item.actions, split)
    } else {
        let rail_width = item
            .actions
            .iter()
            .map(|action| {
                ui.painter()
                    .layout_no_wrap(action.label.to_owned(), font.clone(), theme.text)
                    .size()
                    .x
                    + if action.icon.is_some() { 22.0 } else { 0.0 }
            })
            .sum::<f32>()
            + 17.0 * item.actions.len().saturating_sub(1) as f32
            + 8.0;
        let gap = if ui.ctx().content_rect().width() <= 768.0 {
            24.0
        } else {
            48.0
        };
        let width = ui.available_width();
        if width < rail_width + gap + 64.0 {
            meta(ui);
            ui.add_space(12.0);
            paint_list_actions(ui, item.actions, split)
        } else {
            let meta_width = width - rail_width - gap;
            // Measure from the top so the row never centers against the entire viewport.
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let meta = ui.allocate_ui_with_layout(
                    vec2(meta_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_width(meta_width);
                        meta(ui);
                    },
                );
                let mut rail = ui.available_rect_before_wrap();
                rail.min.y = meta.response.rect.top()
                    + ((meta.response.rect.height() - 22.0) * 0.5).max(0.0);
                rail.max.y = rail.min.y + 22.0;
                ui.scope_builder(egui::UiBuilder::new().max_rect(rail), |ui| {
                    ui.spacing_mut().interact_size.y = 22.0;
                    paint_list_actions(ui, item.actions, split)
                })
                .inner
            })
            .inner
        }
    }
}

/// Draw Ant List actions with short dividers. Example: click the second action to return index one.
fn paint_list_actions(ui: &mut Ui, actions: &[ListAction<'_>], split: Color32) -> Option<usize> {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let theme = Theme::current(ui);
        let font = ThemeMetrics::current(ui).font(Size::Middle);
        let mut active = None;
        for (index, action) in actions.iter().enumerate() {
            if index > 0 {
                let (line, _) = ui.allocate_exact_size(vec2(1.0, 14.0), egui::Sense::hover());
                ui.painter().rect_filled(line, 0, split);
            }
            let galley = ui.painter().layout_no_wrap(
                action.label.to_owned(),
                font.clone(),
                Color32::PLACEHOLDER,
            );
            let icon_width = if action.icon.is_some() { 22.0 } else { 0.0 };
            let enabled = action.enabled && ui.is_enabled();
            let (rect, response) = ui.allocate_exact_size(
                vec2(galley.size().x + icon_width, 22.0),
                if enabled {
                    egui::Sense::click()
                } else {
                    egui::Sense::hover()
                },
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, enabled, action.label)
            });
            let color = if !enabled {
                theme.muted
            } else if response.hovered() {
                theme.primary.hover
            } else {
                theme.primary.normal
            };
            if let Some(icon) = action.icon {
                icon.paint(
                    ui,
                    egui::Rect::from_center_size(
                        rect.left_center() + vec2(7.0, 0.0),
                        egui::Vec2::splat(14.0),
                    ),
                    crate::IconColors {
                        primary: color,
                        secondary: theme.surface,
                    },
                );
            }
            ui.painter().galley(
                rect.left_center() + vec2(icon_width, -galley.size().y * 0.5),
                galley,
                color,
            );
            if response.has_focus() && ThemeMetrics::current(ui).focus_outline {
                ui.painter().rect_stroke(
                    rect.expand(2.0),
                    4,
                    egui::Stroke::new(2.0, theme.primary.border_hover),
                    egui::StrokeKind::Outside,
                );
            }
            if enabled
                && response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
            {
                active = Some(index);
            }
        }
        active
    })
    .inner
}

/// Paint a single full-width split line without changing parent spacing.
fn paint_list_rule(ui: &mut Ui, color: Color32) {
    let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rule, 0, color);
}

/// Fixed-height virtual Listy viewport configuration.
pub struct ListyOptions {
    /// Maximum viewport height in points.
    pub viewport_height: f32,
    /// Fixed height of each item.
    pub row_height: f32,
    /// Apply the Ant Design row hover fill.
    pub row_hoverable: bool,
    /// Vertical offset to apply during this frame.
    pub scroll_to: Option<f32>,
}

impl Default for ListyOptions {
    /// Render 46-point rows within a 260-point viewport.
    fn default() -> Self {
        Self {
            viewport_height: 260.0,
            row_height: 46.0,
            row_hoverable: false,
            scroll_to: None,
        }
    }
}

/// Render only visible rows of a fixed-height list. Example: `listy(ui, id, 10_000, 24.0, render_row)`.
pub fn listy(ui: &mut Ui, id: Id, len: usize, height: f32, row: impl FnMut(&mut Ui, usize)) {
    listy_with(
        ui,
        id,
        len,
        ListyOptions {
            row_height: height,
            ..Default::default()
        },
        row,
    );
}

/// Render a virtual Listy viewport and return the current scroll offset.
pub fn listy_with(
    ui: &mut Ui,
    id: Id,
    len: usize,
    options: ListyOptions,
    row: impl FnMut(&mut Ui, usize),
) -> f32 {
    listy_grouped(ui, id, len, options, &[], false, row)
}

/// Heading for a contiguous section of Listy rows.
pub struct ListyGroup<'a> {
    /// Zero-based index of the first item in the group, excluding headings.
    pub first_row: usize,
    /// Text shown in the heading.
    pub title: &'a str,
}

/// Alignment of a Listy item or group heading inside the viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListyScrollAlign {
    /// Place the item against the start edge, below any sticky group heading.
    Top,
    /// Place the item's bottom edge against the end of the viewport.
    Bottom,
    /// Move only if the target lies above or below the viewport.
    #[default]
    Auto,
}

/// A one-frame request to set Listy's scroll position.
#[derive(Clone, Copy, Debug)]
pub enum ListyScrollTo {
    /// Set the given axes to absolute offsets in points.
    Position {
        /// Horizontal offset. An omitted axis keeps its current position.
        left: Option<f32>,
        /// Vertical offset. An omitted axis keeps its current position.
        top: Option<f32>,
    },
    /// Align an item at the given zero-based row index.
    Item {
        /// Position in the list, excluding group headers.
        index: usize,
        /// Desired alignment inside the viewport.
        align: ListyScrollAlign,
        /// Inset from the edge used for alignment.
        offset: f32,
    },
    /// Align the heading at the given zero-based group index.
    Group {
        /// Position in the supplied Listy groups slice.
        index: usize,
        /// Desired alignment inside the viewport.
        align: ListyScrollAlign,
        /// Inset from the edge used for alignment.
        offset: f32,
    },
}

impl ListyScrollTo {
    /// Find a row by key once. Example: `item("report", index_of, Top, 0.0)` jumps if the key exists.
    pub fn item<Key>(
        key: Key,
        index_of: impl FnOnce(Key) -> Option<usize>,
        align: ListyScrollAlign,
        offset: f32,
    ) -> Option<Self> {
        index_of(key).map(|index| Self::Item {
            index,
            align,
            offset,
        })
    }

    /// Find a heading by key once. Example: `group("B", index_of, Top, 0.0)` jumps to the B heading.
    pub fn group<Key>(
        key: Key,
        index_of: impl FnOnce(Key) -> Option<usize>,
        align: ListyScrollAlign,
        offset: f32,
    ) -> Option<Self> {
        index_of(key).map(|index| Self::Group {
            index,
            align,
            offset,
        })
    }
}

/// Horizontal extent, grouping, and imperative navigation for a virtual Listy.
#[derive(Default)]
pub struct ListyViewport<'a> {
    /// Full scrollable width, including row padding. Omit it to follow the viewport width.
    pub scroll_width: Option<f32>,
    /// Group starts sorted by row index.
    pub groups: &'a [ListyGroup<'a>],
    /// Pin the current group's heading above the visible rows.
    pub sticky: bool,
    /// Optional scroll request for this pass.
    pub scroll_to: Option<ListyScrollTo>,
    /// Override group heading colors, including for a sticky heading.
    pub heading_style: ListyHeadingStyle,
}

/// Colors for Listy group headings.
#[derive(Clone, Copy, Debug, Default)]
pub struct ListyHeadingStyle {
    /// Heading ink from the theme when unset.
    pub color: Option<Color32>,
    /// Heading background from the theme when unset.
    pub fill: Option<Color32>,
}

/// Draw virtual groups with optional sticky headings. Example: a group starting at row 20
/// inserts a heading before item 20. Pass group starts in strictly increasing order below `len`.
pub fn listy_grouped(
    ui: &mut Ui,
    id: Id,
    len: usize,
    options: ListyOptions,
    groups: &[ListyGroup<'_>],
    sticky: bool,
    row: impl FnMut(&mut Ui, usize),
) -> f32 {
    listy_viewport(
        ui,
        id,
        len,
        options,
        ListyViewport {
            groups,
            sticky,
            ..Default::default()
        },
        row,
    )
    .y
}

const LISTY_HEADER_HEIGHT: f32 = 38.0;

/// Cumulative offsets for virtual rows whose content needs different heights.
#[derive(Clone, Debug)]
pub struct ListyRowHeights {
    /// Row boundaries including the final content height.
    offsets: Vec<f32>,
}

impl ListyRowHeights {
    /// Build offsets once after data or width changes. Example: `[40., 60.] -> [0., 40., 100.]`.
    pub fn new(heights: impl IntoIterator<Item = f32>) -> Self {
        let mut offsets = vec![0.0_f32];
        for height in heights {
            let top = *offsets.last().expect("initial offset");
            let height = if height.is_finite() {
                height.max(1.0)
            } else {
                46.0
            };
            offsets.push((top + height).min(f32::MAX));
        }
        Self { offsets }
    }
}

/// Row boundary lookup shared by fixed-height and individually sized lists.
#[derive(Clone, Copy)]
enum ListyRows<'a> {
    /// Constant row height for the allocation-free path.
    Fixed(f32),
    /// Cumulative boundaries for binary search by scroll position.
    Variable(&'a ListyRowHeights),
}

impl ListyRows<'_> {
    /// Return a boundary in points. Example: the third boundary of 40-point rows is at 80.
    fn top(self, index: usize) -> f32 {
        match self {
            Self::Fixed(height) => index as f32 * height,
            Self::Variable(heights) => heights.offsets[index],
        }
    }

    /// Return an item's height. Example: boundaries at 40 and 100 give a height of 60.
    fn height(self, index: usize) -> f32 {
        match self {
            Self::Fixed(height) => height,
            Self::Variable(heights) => heights.offsets[index + 1] - heights.offsets[index],
        }
    }

    /// Find rows that intersect the viewport. Example: 40-point rows within 30..50 yield 0..2.
    fn visible(self, first: usize, next: usize, top: f32, bottom: f32) -> std::ops::Range<usize> {
        match self {
            Self::Fixed(height) => {
                let start = ((top - self.top(first)) / height).floor() as usize;
                let end = ((bottom - self.top(first)) / height).ceil() as usize;
                first.saturating_add(start).min(next)..first.saturating_add(end).min(next)
            }
            Self::Variable(heights) => {
                let offsets = &heights.offsets[first..=next];
                let start = offsets
                    .partition_point(|offset| *offset <= top)
                    .saturating_sub(1);
                let end = offsets
                    .partition_point(|offset| *offset < bottom)
                    .min(next - first);
                first + start..first + end
            }
        }
    }
}

/// Render visible rows within a two-axis virtual Listy. Example: 1,000-point rows pan in a 600-point viewport.
pub fn listy_viewport(
    ui: &mut Ui,
    id: Id,
    len: usize,
    options: ListyOptions,
    viewport: ListyViewport<'_>,
    row: impl FnMut(&mut Ui, usize),
) -> egui::Vec2 {
    let height = if options.row_height.is_finite() {
        options.row_height.max(1.0)
    } else {
        46.0
    };
    paint_listy_viewport(
        ui,
        id,
        len,
        options,
        viewport,
        ListyRows::Fixed(height),
        row,
    )
}

/// Render a virtual Listy using each row's measured height. Example: two wrapped lines can occupy a taller row.
pub fn listy_viewport_with_row_heights(
    ui: &mut Ui,
    id: Id,
    heights: &ListyRowHeights,
    options: ListyOptions,
    viewport: ListyViewport<'_>,
    row: impl FnMut(&mut Ui, usize),
) -> egui::Vec2 {
    paint_listy_viewport(
        ui,
        id,
        heights.offsets.len() - 1,
        options,
        viewport,
        ListyRows::Variable(heights),
        row,
    )
}

/// Lay out grouping and scrollbars over row boundaries. Example: a heading can pin over variable rows.
fn paint_listy_viewport(
    ui: &mut Ui,
    id: Id,
    len: usize,
    options: ListyOptions,
    viewport: ListyViewport<'_>,
    rows: ListyRows<'_>,
    mut row: impl FnMut(&mut Ui, usize),
) -> egui::Vec2 {
    let theme = Theme::current(ui);
    let split = theme.surface.blend(if theme.is_dark() {
        Color32::from_white_alpha(23)
    } else {
        Color32::from_black_alpha(15)
    });
    let viewport_height = if options.viewport_height.is_finite() {
        options.viewport_height.max(1.0)
    } else {
        260.0
    };
    let groups = &viewport.groups[..viewport
        .groups
        .partition_point(|group| group.first_row < len)];
    let height = rows.top(len) + LISTY_HEADER_HEIGHT * groups.len() as f32;
    let sticky = viewport.sticky;
    let heading_style = viewport.heading_style;
    let scroll_width = viewport
        .scroll_width
        .filter(|width| width.is_finite() && *width > 0.0);
    ui.scope(|ui| {
        // Framework fade paints over the first and last visible rows during scrolling.
        ui.spacing_mut().scroll.fade.strength = 0.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        let available = ui.available_rect_before_wrap().size().max(vec2(1.0, 1.0));
        let content_width = scroll_width.unwrap_or(available.x).max(available.x);
        let view_height = viewport_height.min(available.y);
        let mut scroll = egui::ScrollArea::new([scroll_width.is_some(), true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .id_salt(id)
            .min_scrolled_width(0.0)
            .min_scrolled_height(0.0)
            .max_height(view_height)
            .auto_shrink([false, true]);
        let offset_id = ui.make_persistent_id((id, "Listy scroll offset"));
        let drag_id = offset_id.with("drag");
        let last_offset =
            ui.data(|data| data.get_temp::<egui::Vec2>(offset_id).unwrap_or_default());
        let dragged_x = ui.data_mut(|data| data.remove_temp::<f32>(drag_id.with(0)));
        let dragged_y = ui.data_mut(|data| data.remove_temp::<f32>(drag_id.with(1)));
        let (left, top) = listy_requested_offset(
            viewport.scroll_to,
            groups,
            len,
            rows,
            sticky,
            view_height,
            last_offset.y,
        );
        if let Some(left) = left
            .filter(|value| value.is_finite())
            .or(dragged_x)
            .or((last_offset.x > content_width - available.x).then_some(last_offset.x))
        {
            scroll = scroll.horizontal_scroll_offset(left.clamp(0.0, content_width - available.x));
        }
        if let Some(top) = top
            .filter(|value| value.is_finite())
            .or(options.scroll_to.filter(|value| value.is_finite()))
            .or(dragged_y)
        {
            scroll = scroll.vertical_scroll_offset(top.clamp(0.0, (height - view_height).max(0.0)));
        }
        let output = scroll.show_viewport(ui, |ui, viewport| {
            if scroll_width.is_some() {
                ui.set_width(content_width);
            }
            ui.set_height(height);
            let origin = ui.max_rect().min;
            let heading_top = |index: usize| listy_heading_top(groups, index, rows);
            let offset = viewport.top().max(0.0);
            let mut low = 0;
            let mut high = groups.len();
            // Locate the active heading without traversing offscreen groups.
            while low < high {
                let middle = low + (high - low) / 2;
                if heading_top(middle) <= offset {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            let started = low;
            let pinned = if sticky {
                started.checked_sub(1).map(|index| {
                    let next = if started < groups.len() {
                        heading_top(started)
                    } else {
                        height
                    };
                    (index, offset.min(next - LISTY_HEADER_HEIGHT))
                })
            } else {
                None
            };
            let mut rows_clip = ui.clip_rect();
            if let Some((_, top)) = pinned {
                rows_clip.min.y = rows_clip.min.y.max(origin.y + top + LISTY_HEADER_HEIGHT);
            }
            for section in started..=groups.len() {
                let first = match section.checked_sub(1) {
                    Some(index) => {
                        let top = heading_top(index);
                        if top >= viewport.bottom() {
                            break;
                        }
                        if top + LISTY_HEADER_HEIGHT > offset
                            && pinned.map(|(index, _)| index) != Some(index)
                        {
                            paint_listy_heading(
                                ui,
                                groups[index].title,
                                listy_bounds(ui, origin, top, LISTY_HEADER_HEIGHT),
                                heading_style,
                            );
                        }
                        groups[index].first_row
                    }
                    None => 0,
                };
                let next = groups.get(section).map_or(len, |group| group.first_row);
                let heading_height = section as f32 * LISTY_HEADER_HEIGHT;
                for index in rows.visible(
                    first,
                    next,
                    offset - heading_height,
                    viewport.bottom() - heading_height,
                ) {
                    let top = rows.top(index);
                    let bounds = listy_bounds(ui, origin, top + heading_height, rows.height(index));
                    if bounds.intersects(rows_clip) {
                        paint_listy_row(
                            ui,
                            bounds,
                            rows_clip,
                            index,
                            options.row_hoverable,
                            split,
                            &mut row,
                        );
                    }
                }
            }
            if let Some((index, top)) = pinned {
                paint_listy_heading(
                    ui,
                    groups[index].title,
                    listy_bounds(ui, origin, top, LISTY_HEADER_HEIGHT),
                    heading_style,
                );
            }
        });
        let offset = output.state.clamped_offset();
        ui.data_mut(|data| data.insert_temp(offset_id, offset));
        if scroll_width.is_some() {
            paint_listy_scrollbar(
                ui,
                drag_id.with(0),
                output.inner_rect,
                output.content_size.x,
                offset.x,
                0,
            );
        }
        paint_listy_scrollbar(
            ui,
            drag_id.with(1),
            output.inner_rect,
            output.content_size.y,
            offset.y,
            1,
        );
        offset
    })
    .inner
}

/// Resolve the top of a group heading. Example: the second heading at row 10 follows one heading and ten rows.
fn listy_heading_top(groups: &[ListyGroup<'_>], index: usize, rows: ListyRows<'_>) -> f32 {
    rows.top(groups[index].first_row) + index as f32 * LISTY_HEADER_HEIGHT
}

/// Resolve a scroll command. Example: an item under a sticky heading leaves room for its title when top-aligned.
fn listy_requested_offset(
    command: Option<ListyScrollTo>,
    groups: &[ListyGroup<'_>],
    len: usize,
    rows: ListyRows<'_>,
    sticky: bool,
    view_height: f32,
    current: f32,
) -> (Option<f32>, Option<f32>) {
    let (top, height, header, align, inset) = match command {
        Some(ListyScrollTo::Position { left, top }) => return (left, top),
        Some(ListyScrollTo::Item {
            index,
            align,
            offset,
        }) if index < len => {
            let headings = groups.partition_point(|group| group.first_row <= index);
            let row_top = rows.top(index);
            let top = row_top + headings as f32 * LISTY_HEADER_HEIGHT;
            let header = if sticky && headings > 0 {
                LISTY_HEADER_HEIGHT
            } else {
                0.0
            };
            (top, rows.height(index), header, align, offset)
        }
        Some(ListyScrollTo::Group {
            index,
            align,
            offset,
        }) if index < groups.len() => (
            listy_heading_top(groups, index, rows),
            LISTY_HEADER_HEIGHT,
            0.0,
            align,
            offset,
        ),
        _ => return (None, None),
    };
    let bottom = top + height;
    let inset = if inset.is_finite() { inset } else { 0.0 };
    let target = match align {
        ListyScrollAlign::Top => Some(top - header - inset),
        ListyScrollAlign::Bottom => Some(bottom - view_height + inset),
        ListyScrollAlign::Auto if top < current => Some(top - header - inset),
        ListyScrollAlign::Auto if bottom > current + view_height => {
            Some(bottom - view_height + inset)
        }
        ListyScrollAlign::Auto => None,
    };
    (None, target)
}

/// Paint an Ant-style thumb on one axis. Example: dragging the bottom thumb pans wide rows.
fn paint_listy_scrollbar(
    ui: &Ui,
    id: Id,
    viewport: egui::Rect,
    content_extent: f32,
    offset: f32,
    axis: usize,
) {
    let extent = viewport.size()[axis];
    let overflow = content_extent - extent;
    if overflow <= 0.0 || !overflow.is_finite() || extent <= 0.0 {
        return;
    }
    let length = (extent.powi(2) / content_extent)
        .floor()
        .max(20.0)
        .min(extent);
    let travel = extent - length;
    if travel <= 0.0 {
        return;
    }
    let cross_axis = 1 - axis;
    let mut origin = viewport.min;
    origin[cross_axis] = viewport.max[cross_axis] - 8.0;
    origin[axis] += offset / overflow * travel;
    let mut size = vec2(8.0, 8.0);
    size[axis] = length;
    let thumb = egui::Rect::from_min_size(origin, size);
    let mut track = viewport;
    track.min[cross_axis] = origin[cross_axis];
    let track = track.intersect(ui.clip_rect());
    if !track.is_positive() {
        return;
    }
    let track_response = ui
        .interact(track, id.with("track"), egui::Sense::CLICK)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = ui
        .interact(thumb.intersect(track), id, egui::Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let target = if response.dragged() {
        // Apply the drag on the next layout pass so the visible rows and thumb share an offset.
        Some(offset + response.drag_delta()[axis] * overflow / travel)
    } else if track_response.clicked() {
        track_response.interact_pointer_pos().and_then(|pointer| {
            // A track click moves its center to the pointer. The thumb owns
            // clicks on itself, which must keep the current offset.
            (!thumb.contains(pointer))
                .then(|| (pointer[axis] - viewport.min[axis] - length * 0.5) * overflow / travel)
        })
    } else {
        None
    };
    if let Some(target) = target.map(|target| target.clamp(0.0, overflow))
        && target != offset
    {
        ui.data_mut(|data| data.insert_temp(id, target));
        ui.ctx().request_repaint();
    }
    if ui.rect_contains_pointer(viewport) || response.dragged() {
        let theme = Theme::current(ui);
        let ink = if theme.is_dark() {
            Color32::from_white_alpha(23)
        } else {
            Color32::from_rgba_unmultiplied(5, 5, 5, 15)
        };
        ui.painter()
            .with_clip_rect(viewport)
            .rect_filled(thumb, 4, ink);
    }
}

/// Resolve a virtual row position. Example: top 38 begins underneath a heading.
fn listy_bounds(ui: &Ui, origin: egui::Pos2, top: f32, height: f32) -> egui::Rect {
    egui::Rect::from_min_size(origin + vec2(0.0, top), vec2(ui.available_width(), height))
}

/// Paint an Ant Listy group heading. Example: contacts starting with B share a B heading.
fn paint_listy_heading(ui: &mut Ui, title: &str, bounds: egui::Rect, style: ListyHeadingStyle) {
    let theme = Theme::current(ui);
    let ink = |alpha| {
        if theme.is_dark() {
            Color32::from_white_alpha(alpha)
        } else {
            Color32::from_black_alpha(alpha)
        }
    };
    ui.painter().rect_filled(
        bounds,
        0,
        style.fill.unwrap_or_else(|| {
            theme
                .surface
                .blend(ink(if theme.is_dark() { 10 } else { 5 }))
        }),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("heading", title))
            .max_rect(bounds.shrink2(vec2(16.0, 8.0)))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(bounds.intersect(ui.clip_rect()));
    let mut format = egui::text::TextFormat::simple(
        ThemeMetrics::current(ui).font(Size::Middle),
        style.color.unwrap_or_else(|| theme.surface.blend(ink(115))),
    );
    format.coords.push("wght", 600.0);
    format.line_height = Some(22.0);
    paint_text_format(&mut child, title, format);
}

/// Paint one row and clip interactions to its visible area. Example: a pinned heading covers a clipped row.
fn paint_listy_row(
    ui: &mut Ui,
    bounds: egui::Rect,
    clip: egui::Rect,
    index: usize,
    hoverable: bool,
    split: Color32,
    row: &mut impl FnMut(&mut Ui, usize),
) {
    let visible = bounds.intersect(clip);
    let painter = ui.painter().with_clip_rect(visible);
    if hoverable && ui.rect_contains_pointer(visible) {
        painter.rect_filled(bounds, 0, Theme::current(ui).hover_fill);
    }
    painter.hline(
        bounds.x_range(),
        bounds.bottom() - 0.5,
        egui::Stroke::new(1.0, split),
    );
    let inset = if bounds.height() >= 46.0 { 12.0 } else { 0.0 };
    let content = bounds.shrink2(vec2(16.0, inset));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(index)
            .max_rect(content)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(visible);
    row(&mut child, index);
}

/// Formatting and appearance of an Ant Design Statistic value.
pub struct StatisticOptions<'a> {
    /// Optional text before the value.
    pub prefix: &'a str,
    /// Optional text after the value.
    pub suffix: &'a str,
    /// Fraction digits, with truncation or zero padding.
    pub precision: Option<usize>,
    /// Separator between groups of three integer digits.
    pub group_separator: &'a str,
    /// Separator between integer and fractional digits.
    pub decimal_separator: &'a str,
    /// Override the default numeric formatter.
    pub formatter: Option<&'a dyn Fn(&str) -> String>,
    /// Override the color of the displayed value and affixes.
    pub value_color: Option<Color32>,
    /// Replace the value with an active placeholder.
    pub loading: bool,
    /// Custom inline content in the title, prefix, value, and suffix areas.
    pub presentation: StatisticPresentation<'a>,
}

/// Custom nodes for one Statistic. Missing callbacks use the default text.
#[derive(Clone, Copy, Default)]
pub struct StatisticPresentation<'a> {
    /// Replace the title.
    pub title: Option<&'a dyn Fn(&mut Ui)>,
    /// Replace the prefix.
    pub prefix: Option<&'a dyn Fn(&mut Ui, &StatisticValue<'_>)>,
    /// Replace or wrap the formatted value.
    pub value: Option<&'a dyn Fn(&mut Ui, &StatisticValue<'_>)>,
    /// Replace the suffix.
    pub suffix: Option<&'a dyn Fn(&mut Ui, &StatisticValue<'_>)>,
}

/// Text and appearance resolved for the main value and its affixes.
pub struct StatisticValue<'a> {
    /// Input supplied to the Statistic before numeric formatting.
    pub raw: &'a str,
    /// Value after default formatting or the custom formatter.
    pub formatted: &'a str,
    /// Font size, line height, and color used for the default value.
    pub format: egui::text::TextFormat,
}

impl StatisticValue<'_> {
    /// Draw the formatted value. Example: render the default 1,000 alongside a custom badge.
    pub fn paint(&self, ui: &mut Ui) -> Response {
        paint_text_format(ui, self.formatted, self.format.clone())
    }
}

impl Default for StatisticOptions<'_> {
    /// Format a value using common English separators. Example: `1000.5` becomes `1,000.5`.
    fn default() -> Self {
        Self {
            prefix: "",
            suffix: "",
            precision: None,
            group_separator: ",",
            decimal_separator: ".",
            formatter: None,
            value_color: None,
            loading: false,
            presentation: StatisticPresentation::default(),
        }
    }
}

/// Show a named metric. Example: `statistic(ui, "Active users", "1,326")`.
pub fn statistic(ui: &mut Ui, title: &str, value: &str) {
    statistic_with(ui, title, value, StatisticOptions::default());
}

/// Render a value, optional affixes, and loading state. Example: format `1326.7` as `$ 1,326.70`.
pub fn statistic_with(
    ui: &mut Ui,
    title: &str,
    value: &str,
    options: StatisticOptions<'_>,
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if let Some(render) = options.presentation.title {
            render(ui);
            ui.add_space(4.0);
        } else if !title.is_empty() {
            let title_color = theme.surface.blend(if theme.is_dark() {
                Color32::from_white_alpha(115)
            } else {
                Color32::from_black_alpha(115)
            });
            paint_text(ui, title, metrics.font(Size::Middle), title_color);
            ui.add_space(4.0);
        }
        if options.loading {
            // The active Ant placeholder includes both the control inset and its title margins.
            ui.add_space(28.0);
            crate::skeleton_with(
                ui,
                crate::SkeletonOptions {
                    active: true,
                    paragraph: false,
                    ..Default::default()
                },
            );
            ui.add_space(16.0);
            return;
        }
        let formatted = options
            .formatter
            .map_or_else(|| format_statistic(value, &options), |format| format(value));
        let color = options.value_color.unwrap_or(theme.text);
        // Ant's statistic value uses fontSizeHeading3.
        let mut font = metrics.font(Size::Middle);
        font.size = metrics.heading_size(3);
        let mut format = egui::text::TextFormat::simple(font, color);
        format.line_height = Some(format.font_id.size * (38.0 / 24.0));
        let rendered = StatisticValue {
            raw: value,
            formatted: &formatted,
            format,
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if let Some(render) = options.presentation.prefix {
                render(ui, &rendered);
            } else if !options.prefix.is_empty() {
                paint_text_format(ui, options.prefix, rendered.format.clone());
            }
            if let Some(render) = options.presentation.value {
                render(ui, &rendered);
            } else if !rendered.formatted.is_empty() {
                rendered.paint(ui);
            }
            if let Some(render) = options.presentation.suffix {
                render(ui, &rendered);
            } else if !options.suffix.is_empty() {
                paint_text_format(ui, options.suffix, rendered.format.clone());
            }
        });
    })
    .response
}

/// Format a decimal string. Example: a precision of two truncates `-12.345` to `-12.34`.
fn format_statistic(value: &str, options: &StatisticOptions<'_>) -> String {
    let (sign, unsigned) = value
        .strip_prefix('-')
        .map_or(("", value), |unsigned| ("-", unsigned));
    let (integer, fraction) = unsigned
        .split_once('.')
        .map_or((unsigned, ""), |parts| parts);
    if unsigned.is_empty()
        || !integer
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte.is_ascii_digit())
        || (unsigned.contains('.') && fraction.is_empty())
    {
        return value.to_owned();
    }
    let integer = if integer.is_empty() { "0" } else { integer };
    let precision = options.precision.unwrap_or(fraction.len());
    let mut formatted = sign.to_owned();
    for (index, digit) in integer.bytes().enumerate() {
        if index != 0 && (integer.len() - index).is_multiple_of(3) {
            formatted.push_str(options.group_separator);
        }
        formatted.push(char::from(digit));
    }
    if precision > 0 {
        formatted.push_str(options.decimal_separator);
        formatted.extend(
            fraction
                .bytes()
                .map(char::from)
                .chain(std::iter::repeat('0'))
                .take(precision),
        );
    }
    formatted
}

/// Direction of an Ant Design Statistic timer.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StatisticTimerMode {
    /// Count down to the target time and report completion once.
    #[default]
    Countdown,
    /// Show elapsed time from the target time.
    Countup,
}

/// Timer presentation shared by countdown and countup.
pub struct StatisticTimerOptions<'a> {
    /// Whether to show remaining or elapsed time.
    pub mode: StatisticTimerMode,
    /// Format such as `HH:mm:ss`, with square brackets around literal text.
    pub format: &'a str,
    /// Statistic appearance, title affixes and customizable formatter.
    pub statistic: StatisticOptions<'a>,
}

impl Default for StatisticTimerOptions<'_> {
    /// Use a countdown with hours, minutes, and seconds.
    fn default() -> Self {
        Self {
            mode: StatisticTimerMode::Countdown,
            format: "HH:mm:ss",
            statistic: StatisticOptions::default(),
        }
    }
}

/// Caller-owned state for detecting timer transitions.
#[derive(Clone, Default)]
pub struct StatisticTimerState {
    /// Last controlled timestamp and direction.
    source: Option<(u64, StatisticTimerMode)>,
    /// Change value sampled while the timer was rendering.
    last_value: Option<u64>,
    /// Whether the current deadline already emitted a completion event.
    finished: bool,
}

/// A render result with live timer changes and a one-time completion event.
pub struct StatisticTimerResult {
    /// Statistic surface response.
    pub response: Response,
    /// Remaining or elapsed milliseconds, updated with the caller's clock.
    pub milliseconds: u64,
    /// Whether the displayed duration changed since the previous render.
    pub changed: bool,
    /// True on the first render at or after a countdown deadline.
    pub finished: bool,
}

/// Draw a timer with caller-supplied timestamps. Example: 2,500 − 1,000 displays 1.5 seconds.
pub fn statistic_timer(
    ui: &mut Ui,
    state: &mut StatisticTimerState,
    title: &str,
    target_ms: u64,
    now_ms: u64,
    options: StatisticTimerOptions<'_>,
) -> StatisticTimerResult {
    let source = (target_ms, options.mode);
    if state.source != Some(source) {
        state.source = Some(source);
        state.last_value = None;
        state.finished = false;
    }
    let milliseconds = match options.mode {
        StatisticTimerMode::Countdown => target_ms.saturating_sub(now_ms),
        StatisticTimerMode::Countup => now_ms.saturating_sub(target_ms),
    };
    let previous = state.last_value.replace(milliseconds);
    let changed = previous != Some(milliseconds);
    let finished =
        options.mode == StatisticTimerMode::Countdown && milliseconds == 0 && !state.finished;
    // A corrected system clock may move back before the same deadline.
    state.finished |= finished;
    let formatted = format_timer(milliseconds, options.format);
    let mut appearance = options.statistic;
    // Pass the formatted time through unchanged unless the caller supplied a formatter.
    let preserve = str::to_owned;
    if appearance.formatter.is_none() {
        appearance.formatter = Some(&preserve);
    }
    let mut response = statistic_with(ui, title, &formatted, appearance);
    if changed {
        response.mark_changed();
    }
    if options.mode == StatisticTimerMode::Countup || milliseconds > 0 {
        ui.ctx().request_repaint_after_secs(1.0 / 60.0);
    }
    StatisticTimerResult {
        response,
        milliseconds,
        changed,
        finished,
    }
}

/// Format duration using the Ant Timer token order. Example: 65,042 ms formats as 01:05.042.
fn format_timer(milliseconds: u64, pattern: &str) -> String {
    const UNITS: [(char, u64); 7] = [
        ('Y', 31_536_000_000),
        ('M', 2_592_000_000),
        ('D', 86_400_000),
        ('H', 3_600_000),
        ('m', 60_000),
        ('s', 1_000),
        ('S', 1),
    ];
    let mut remaining = milliseconds;
    let mut values = [0; UNITS.len()];
    for (index, (symbol, unit)) in UNITS.iter().copied().enumerate() {
        let mut source = pattern;
        let mut shown = false;
        while !source.is_empty() {
            let (part, next, literal) = timer_run(source);
            shown |= !literal && part.starts_with(symbol);
            source = next;
        }
        if shown {
            values[index] = remaining / unit;
            remaining %= unit;
        }
    }
    let mut source = pattern;
    let mut output = String::new();
    while !source.is_empty() {
        let (part, next, literal) = timer_run(source);
        if !literal
            && let Some(index) = UNITS
                .iter()
                .position(|(symbol, _)| part.starts_with(*symbol))
        {
            use std::fmt::Write;
            let _ = write!(output, "{:0width$}", values[index], width = part.len());
        } else {
            output.push_str(part);
        }
        source = next;
    }
    output
}

/// Read a format run. Example: `[秒]SSS` returns the literal `秒` and the rest `SSS`.
fn timer_run(source: &str) -> (&str, &str, bool) {
    if let Some(rest) = source.strip_prefix('[')
        && let Some((literal, rest)) = rest.split_once(']')
    {
        return (literal, rest, true);
    }
    let mut chars = source.char_indices();
    let (_, first) = chars.next().expect("timer_run requires nonempty input");
    let end = chars
        .find(|(_, next)| *next != first)
        .map_or(source.len(), |(index, _)| index);
    (&source[..end], &source[end..], false)
}

/// Render chronological events. Example: `timeline(ui, &[("09:30", "Created"), ("10:00", "Published")])`.
pub fn timeline(ui: &mut Ui, events: &[(&str, &str)]) {
    let items: Vec<_> = events
        .iter()
        .map(|(title, content)| TimelineItem {
            title,
            content,
            ..Default::default()
        })
        .collect();
    timeline_with(ui, &items, TimelineOptions::default());
}

/// Per-entry content and marker in an Ant Design Timeline.
#[derive(Clone, Copy, Debug, Default)]
pub struct TimelineItem<'a> {
    /// Optional title rendered opposite the content in a split layout.
    pub title: &'a str,
    /// Description for this event.
    pub content: &'a str,
    /// Optional marker color.
    pub color: Option<Color32>,
    /// Optional Ant Design glyph.
    pub icon: Option<crate::OfficialIcon>,
    /// Point size of a custom marker icon.
    pub icon_size: Option<f32>,
    /// Use the loading icon and a dotted rail leading to this event.
    pub loading: bool,
    /// Override the side chosen by the timeline mode.
    pub placement: Option<TimelinePlacement>,
    /// Optional minimum row height in a vertical timeline.
    pub min_height: Option<f32>,
    /// Draw the outgoing rail with dashes.
    pub dashed_rail: bool,
    /// Optional opacity multiplier applied only to the content text.
    pub content_opacity: Option<f32>,
}

/// Default content placement for a Timeline.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TimelineMode {
    /// Put the content after the marker.
    #[default]
    Start,
    /// Put the content before the marker.
    End,
    /// Switch between the start and end placements in item order.
    Alternate,
}

/// Placement of an individual Timeline item.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelinePlacement {
    /// Put the content after the marker.
    Start,
    /// Put the content before the marker.
    End,
}

/// Width reserved for the title side of a vertical Timeline.
#[derive(Clone, Copy, Debug)]
pub enum TimelineTitleSpan {
    /// Number of columns in Ant's 24-column scale. Twelve columns take half the width.
    Columns(u8),
    /// Width in egui points. A value of 100 places the rail 100 points from the title edge.
    Points(f32),
    /// Percentage of the available width. A value of 25 reserves one quarter.
    Percent(f32),
}

/// Direction of a Timeline.
#[derive(Clone, Copy, Debug, Default)]
pub struct TimelineOptions {
    /// Place events across one horizontal rail above the extra-small breakpoint.
    pub horizontal: bool,
    /// Begin with the last supplied event.
    pub reverse: bool,
    /// Fill the round markers.
    pub filled: bool,
    /// Default placement of the event content.
    pub mode: TimelineMode,
    /// Title-side width for Start and End modes. Alternate uses half the available width.
    pub title_span: Option<TimelineTitleSpan>,
}

/// Render Ant Timeline markers, optional titles, and rails. Example: reverse lists newest events first.
pub fn timeline_with(
    ui: &mut Ui,
    items: &[TimelineItem<'_>],
    options: TimelineOptions,
) -> Response {
    let theme = Theme::current(ui);
    let line = theme.surface.blend(if theme.is_dark() {
        Color32::from_white_alpha(23)
    } else {
        Color32::from_black_alpha(15)
    });
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width().max(1.0);
        let ordered = (0..items.len()).map(|index| {
            if options.reverse {
                items.len() - index - 1
            } else {
                index
            }
        });
        if items.is_empty() {
            return;
        }
        // Ant's underlying Steps switches to a vertical rail at the xs viewport breakpoint.
        if options.horizontal && ui.ctx().content_rect().width() > 575.0 {
            let mut previous: Option<(egui::Pos2, TimelineItem<'_>)> = None;
            let alternate = options.mode == TimelineMode::Alternate;
            let has_end = items.iter().enumerate().any(|(index, item)| {
                timeline_placement(*item, options.mode, index) == TimelinePlacement::End
            });
            let step = width / items.len() as f32;
            let has_title = items.iter().any(|item| !item.title.is_empty());
            let label_height = if has_title { 62.0 } else { 40.0 };
            let height = if alternate { 70.0 } else { label_height };
            let (area, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
            for (index, item_index) in ordered.enumerate() {
                let item = items[item_index];
                let end =
                    timeline_placement(item, options.mode, item_index) == TimelinePlacement::End;
                let y = if alternate {
                    35.0
                } else if end {
                    height - 5.0
                } else {
                    5.0
                };
                let center = area.left_top() + vec2((index as f32 + 0.5) * step, y);
                if let Some((last, previous_item)) = previous {
                    let rail_y = last.y
                        - if has_end && !alternate && last.y > area.top() + 5.0 {
                            0.0
                        } else {
                            1.0
                        };
                    let endpoint = egui::pos2(center.x, rail_y);
                    paint_timeline_rail(
                        ui,
                        egui::pos2(last.x, rail_y),
                        endpoint,
                        timeline_rail_variant(previous_item, item, options.reverse),
                        line,
                    );
                }
                paint_timeline_marker(ui, center, item, options.filled);
                let x = center.x - step / 2.0;
                if alternate {
                    let (title_y, body_y) = if end {
                        (y + 13.0, 0.0)
                    } else {
                        (0.0, y + 13.0)
                    };
                    paint_timeline_text(
                        ui,
                        item.title,
                        true,
                        item_index,
                        egui::pos2(x, area.top() + title_y),
                        step,
                        egui::Align::Center,
                        None,
                    );
                    paint_timeline_text(
                        ui,
                        item.content,
                        false,
                        item_index,
                        egui::pos2(x, area.top() + body_y),
                        step,
                        egui::Align::Center,
                        item.content_opacity,
                    );
                } else {
                    let text_y = area.top() + if end { 0.0 } else { 18.0 };
                    let position = egui::pos2(x, text_y);
                    let title_height = paint_timeline_text(
                        ui,
                        item.title,
                        true,
                        item_index,
                        position,
                        step,
                        egui::Align::Center,
                        None,
                    );
                    paint_timeline_text(
                        ui,
                        item.content,
                        false,
                        item_index,
                        position + vec2(0.0, title_height),
                        step,
                        egui::Align::Center,
                        item.content_opacity,
                    );
                }
                previous = Some((center, item));
            }
        } else {
            paint_timeline_vertical(ui, items, options, ordered, width, line);
        }
    })
    .response
}

/// Resolve placement by original item index. Example: reversing retains each item's side.
fn timeline_placement(
    item: TimelineItem<'_>,
    mode: TimelineMode,
    index: usize,
) -> TimelinePlacement {
    item.placement.unwrap_or(match mode {
        TimelineMode::End => TimelinePlacement::End,
        TimelineMode::Alternate if index % 2 == 1 => TimelinePlacement::End,
        TimelineMode::Start | TimelineMode::Alternate => TimelinePlacement::Start,
    })
}

/// Paint vertical sides and reserve the tallest text column per item. Example: a title straddles the center rail with its content.
fn paint_timeline_vertical(
    ui: &mut Ui,
    items: &[TimelineItem<'_>],
    options: TimelineOptions,
    ordered: impl Iterator<Item = usize>,
    width: f32,
    line: Color32,
) {
    let split = !options.horizontal
        && (options.mode == TimelineMode::Alternate
            || items.iter().any(|item| !item.title.is_empty()));
    let split_offset = timeline_title_width(width, options);
    let gap = if split { 20.0 } else { 21.0 };
    let mut previous: Option<(egui::Pos2, TimelineItem<'_>)> = None;
    for (order, index) in ordered.enumerate() {
        let item = items[index];
        let end = timeline_placement(item, options.mode, index) == TimelinePlacement::End;
        let origin = ui.next_widget_position();
        let marker_x = if split {
            if end {
                width - split_offset
            } else {
                split_offset
            }
        } else if end {
            (width - 5.0).max(0.0)
        } else {
            5.0_f32.min(width / 2.0)
        };
        let center = origin + vec2(marker_x, 12.0);
        let left_width = (marker_x - gap).max(0.0);
        let right_start = (marker_x + gap).min(width);
        let left = (origin, left_width, egui::Align::Max);
        let right = (
            origin + vec2(right_start, 0.0),
            width - right_start,
            egui::Align::Min,
        );
        let (mut title_column, body_column) = if end { (right, left) } else { (left, right) };
        if options.horizontal {
            // In the xs layout Steps stacks both texts beside the marker.
            title_column = body_column;
        }
        let title_height = paint_timeline_text(
            ui,
            item.title,
            true,
            index,
            title_column.0,
            title_column.1,
            title_column.2,
            None,
        );
        let body_height = paint_timeline_text(
            ui,
            item.content,
            false,
            index,
            body_column.0
                + vec2(
                    0.0,
                    if options.horizontal {
                        title_height + 1.0
                    } else if split {
                        0.0
                    } else {
                        1.0
                    },
                ),
            body_column.1,
            body_column.2,
            item.content_opacity,
        );
        let row_height = if options.horizontal {
            title_height + body_height
        } else {
            title_height.max(body_height)
        }
        .max(24.0);
        let height = if split {
            row_height + 20.0
        } else if order + 1 == items.len() {
            row_height.max(48.0)
        } else {
            (row_height + 12.0).max(48.0)
        }
        .max(
            item.min_height
                .filter(|height| height.is_finite())
                .unwrap_or_default(),
        );
        ui.advance_cursor_after_rect(egui::Rect::from_min_size(origin, vec2(width, height)));
        if let Some((last_center, previous_item)) = previous {
            // Inline rails stay on the previous item's side even when the next item overrides placement.
            paint_timeline_rail(
                ui,
                last_center,
                egui::pos2(last_center.x, center.y),
                timeline_rail_variant(previous_item, item, options.reverse),
                line,
            );
        }
        paint_timeline_marker(ui, center, item, options.filled);
        previous = Some((center, item));
    }
}

/// Resolve the distance from the title-side edge. Example: eighteen columns of 400 points take 300.
fn timeline_title_width(width: f32, options: TimelineOptions) -> f32 {
    let span = if options.mode == TimelineMode::Alternate {
        None
    } else {
        options.title_span
    };
    let points = match span {
        Some(TimelineTitleSpan::Columns(columns)) => width * f32::from(columns) / 24.0,
        Some(TimelineTitleSpan::Points(points)) => points,
        Some(TimelineTitleSpan::Percent(percent)) => width * percent / 100.0,
        None => width / 2.0,
    };
    if points.is_finite() {
        points.clamp(0.0, width)
    } else {
        width / 2.0
    }
}

/// Resolve the physical segment's appearance. Example: reversing retains each item's outgoing dashes.
fn timeline_rail_variant(
    previous: TimelineItem<'_>,
    current: TimelineItem<'_>,
    reverse: bool,
) -> DividerVariant {
    let (source, target) = if reverse {
        (current, previous)
    } else {
        (previous, current)
    };
    match (target.loading, source.dashed_rail) {
        (true, _) => DividerVariant::Dotted,
        (false, true) => DividerVariant::Dashed,
        (false, false) => DividerVariant::Solid,
    }
}

/// Draw the tail between markers. Example: pending work adds a dotted tail.
fn paint_timeline_rail(
    ui: &Ui,
    previous: egui::Pos2,
    center: egui::Pos2,
    variant: DividerVariant,
    color: Color32,
) {
    let delta = center - previous;
    let length = delta.length();
    if length <= 10.0 {
        return;
    }
    let direction = delta.normalized();
    let start = previous + direction * 5.0;
    let end = center - direction * 5.0;
    match variant {
        DividerVariant::Dotted => {
            for step in (1..(length - 10.0) as usize).step_by(4) {
                ui.painter()
                    .circle_filled(start + direction * step as f32, 1.0, color);
            }
        }
        DividerVariant::Dashed => ui.painter().extend(egui::Shape::dashed_line(
            &[start, end],
            egui::Stroke::new(2.0, color),
            4.0,
            3.0,
        )),
        DividerVariant::Solid => {
            ui.painter()
                .line_segment([start, end], egui::Stroke::new(2.0, color));
        }
    }
}

/// Paint a marker. Example: a loading item without a custom icon uses a 12-point spinning glyph.
fn paint_timeline_marker(ui: &Ui, center: egui::Pos2, item: TimelineItem<'_>, filled: bool) {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let color = item.color.unwrap_or(theme.primary.normal);
    let spinner = item.loading && item.icon.is_none();
    let icon = item.icon.or_else(|| {
        spinner
            .then(|| crate::OfficialIcon::find("loading", crate::IconStyle::Outlined))
            .flatten()
    });
    if let Some(icon) = icon {
        let size = if item.loading {
            (metrics.font(Size::Middle).size - 2.0).max(1.0)
        } else {
            item.icon_size
                .filter(|size| size.is_finite() && *size > 0.0)
                .unwrap_or(14.0)
        };
        let bounds = egui::Rect::from_center_size(center, egui::Vec2::splat(size));
        let angle = if spinner && metrics.motion && ui.is_rect_visible(bounds) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
            ui.input(|input| input.time.fract() as f32) * std::f32::consts::TAU
        } else {
            0.0
        };
        // Filled Steps keeps the solid primary dot behind a loading glyph.
        if filled && item.loading {
            ui.painter()
                .circle_filled(center, 5.0, theme.primary.normal);
        }
        icon.paint_rotated(
            ui,
            bounds,
            crate::IconColors {
                primary: color,
                secondary: theme.surface,
            },
            angle,
        );
    } else {
        ui.painter().circle_filled(center, 5.0, color);
        if !filled {
            ui.painter().circle_filled(center, 3.0, theme.surface);
        }
    }
}

/// Draw wrapped text in one Timeline column. Example: an end placement right-aligns its content.
fn paint_timeline_text(
    ui: &mut Ui,
    text: &str,
    title: bool,
    index: usize,
    origin: egui::Pos2,
    width: f32,
    align: egui::Align,
    opacity: Option<f32>,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mut layout = typography_format(ui, TextKind::Body);
    if let Some(opacity) = opacity.filter(|opacity| opacity.is_finite()) {
        layout.color = layout.color.gamma_multiply(opacity.clamp(0.0, 1.0));
    }
    let mut job = egui::text::LayoutJob {
        halign: align,
        ..Default::default()
    };
    job.wrap.max_width = width.max(1.0);
    job.append(text, 0.0, layout);
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let position = origin + vec2(width * align.to_factor(), 0.0);
    let bounds = galley.rect.translate(position.to_vec2());
    ui.interact(
        bounds,
        ui.unique_id().with((index, title)),
        egui::Sense::hover(),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), text));
    let height = galley.size().y;
    ui.painter()
        .galley(position, galley, Theme::current(ui).text);
    height
}
