use egui::{
    Align2, Area, Color32, Context, CornerRadius, Id, Key, Order, Pos2, Rect, Response, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, vec2,
};

use crate::{
    BadgeContent, BadgeOptions, IconColors, IconStyle, OfficialIcon, PopupOptions, Size, Theme,
    ThemeMetrics, badge_on, tooltip_with,
};

/// Outline of a floating button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FloatButtonShape {
    /// Round control.
    #[default]
    Circle,
    /// Rounded square control.
    Square,
}

/// Paint and accessibility settings for a floating control.
#[derive(Clone, Copy, Default)]
pub struct FloatButtonOptions<'a> {
    /// Visible content below the icon.
    pub content: Option<&'a str>,
    /// Artwork displayed in the center.
    pub icon: Option<OfficialIcon>,
    /// Help shown on pointer hover.
    pub tooltip: Option<&'a str>,
    /// Tooltip background. Defaults to Ant Design's dark tooltip fill.
    pub tooltip_color: Option<Color32>,
    /// Tooltip alignment. Defaults to above the control.
    pub tooltip_placement: Option<egui::RectAlign>,
    /// Accent fill.
    pub primary: bool,
    /// Outline of the button.
    pub shape: FloatButtonShape,
    /// Suppress pointer and keyboard activation.
    pub disabled: bool,
    /// Badge displayed on the top-right corner.
    pub badge: Option<BadgeContent<'a>>,
    /// Count overflow, color and other badge presentation options.
    pub badge_options: BadgeOptions<'a>,
    /// Lower-right anchor in viewport coordinates.
    pub anchor: Option<Pos2>,
    /// Override the resting surface color.
    pub fill: Option<Color32>,
    /// Override the icon and text color.
    pub ink: Option<Color32>,
    /// Override the outside corner radii.
    pub radius: Option<CornerRadius>,
    /// Optional visible outline.
    pub border: Stroke,
    /// Override the individual button shadow.
    pub shadow: Option<egui::epaint::Shadow>,
}

/// Draw a viewport action at the Ant Design bottom and right insets.
/// Example: a primary round action can use an outlined question mark.
pub fn float_button_with(
    ctx: &Context,
    id: Id,
    name: &str,
    options: FloatButtonOptions<'_>,
) -> Response {
    let anchor = options.anchor.unwrap_or_else(|| viewport_anchor(ctx));
    floating_area(ctx, id, anchor, Align2::RIGHT_BOTTOM, |ui| {
        paint_float_button(ui, id, name, options, None, true, false)
    })
}

/// Drag a viewport action, preserving its displacement. Example: a 20-point left drag subtracts 20 from `offset.x`.
pub fn float_button_draggable(
    ctx: &Context,
    id: Id,
    name: &str,
    options: FloatButtonOptions<'_>,
    offset: &mut Vec2,
) -> Response {
    let anchor = options.anchor.unwrap_or_else(|| viewport_anchor(ctx));
    let press_id = id.with("drag origin");
    let pointer = ctx.input(|input| input.pointer.interact_pos());
    let motion = ctx.data(|data| data.get_temp::<(Pos2, Vec2)>(press_id));
    if let (Some((start, original)), Some(pointer)) = (motion, pointer) {
        let delta = pointer - start;
        if delta.length() >= 10.0 || *offset != original {
            *offset = original + delta;
        }
    }
    let response = floating_area(ctx, id, anchor + *offset, Align2::RIGHT_BOTTOM, |ui| {
        paint_float_button(ui, id, name, options, None, true, true)
    });
    if response.is_pointer_button_down_on()
        && motion.is_none()
        && let Some(pointer) = pointer
    {
        ctx.data_mut(|data| data.insert_temp(press_id, (pointer, *offset)));
    }
    if !ctx.input(|input| input.pointer.primary_down()) {
        ctx.data_mut(|data| data.remove::<(Pos2, Vec2)>(press_id));
    }
    response
}

/// Draw an always-visible floating group. Example: a circular help button and a BackTop action.
pub fn float_button_stack(
    ctx: &Context,
    id: Id,
    items: &[FloatGroupItem<'_>],
    shape: FloatButtonShape,
    anchor: Option<Pos2>,
) -> Option<usize> {
    let theme = Theme::current_context(ctx);
    let anchor = anchor.unwrap_or_else(|| viewport_anchor(ctx));
    floating_area(ctx, id, anchor, Align2::RIGHT_BOTTOM, |ui| {
        let square = shape == FloatButtonShape::Square;
        let background = ui.painter().add(Shape::Noop);
        ui.spacing_mut().item_spacing.y = if square { 0.0 } else { 16.0 };
        let mut activated = None;
        let group = ui
            .vertical(|ui| {
                for (index, item) in items.iter().enumerate() {
                    let mut button = item.button;
                    button.shape = shape;
                    if square && button.radius.is_none() {
                        let radius = ThemeMetrics::current(ui).radius(Size::Middle);
                        button.radius = Some(CornerRadius {
                            nw: if index == 0 { radius.nw } else { 0 },
                            ne: if index == 0 { radius.ne } else { 0 },
                            sw: if index + 1 == items.len() {
                                radius.sw
                            } else {
                                0
                            },
                            se: if index + 1 == items.len() {
                                radius.se
                            } else {
                                0
                            },
                        });
                    }
                    if paint_float_button(
                        ui,
                        id.with(index),
                        item.name,
                        button,
                        None,
                        !square,
                        false,
                    )
                    .clicked()
                    {
                        activated = Some(index);
                    }
                }
            })
            .response;
        if square && !items.is_empty() {
            let corner = CornerRadius::same(8);
            ui.painter().set(
                background,
                Shape::Vec(vec![
                    Shape::Rect(float_shadow().as_shape(group.rect, corner)),
                    Shape::rect_filled(group.rect, corner, theme.surface),
                ]),
            );
        }
        (group, activated)
    })
    .1
}

/// Decide how a floating group opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FloatGroupTrigger {
    /// Open when the trigger activates.
    #[default]
    Click,
    /// Open while the group is hovered.
    Hover,
}

/// Position a floating group relative to the trigger.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FloatGroupPlacement {
    /// Actions extend upwards.
    #[default]
    Top,
    /// Actions extend leftwards.
    Left,
    /// Actions extend rightwards.
    Right,
    /// Actions extend downwards.
    Bottom,
}

/// Options for a floating action group.
#[derive(Clone, Copy, Default)]
pub struct FloatGroupOptions<'a> {
    /// Styling and default icon for the trigger.
    pub trigger: FloatButtonOptions<'a>,
    /// Trigger event.
    pub open_on: FloatGroupTrigger,
    /// Direction in which actions extend.
    pub placement: FloatGroupPlacement,
    /// Replace the default close glyph.
    pub close_icon: Option<OfficialIcon>,
    /// Optional lower-right point of the trigger, in viewport coordinates.
    pub anchor: Option<Pos2>,
    /// Keep visibility controlled by the caller, such as a separate switch.
    pub external_open: bool,
}

/// One action inside a floating group.
#[derive(Clone, Copy)]
pub struct FloatGroupItem<'a> {
    /// Accessible name of the action.
    pub name: &'a str,
    /// Per-action content and style.
    pub button: FloatButtonOptions<'a>,
}

/// Draw a controlled action group and return the activated item index.
/// Example: toggling the trigger opens a group of two controls above it.
pub fn float_button_group(
    ctx: &Context,
    id: Id,
    name: &str,
    open: &mut bool,
    items: &[FloatGroupItem<'_>],
    options: FloatGroupOptions<'_>,
) -> Option<usize> {
    let square = options.trigger.shape == FloatButtonShape::Square;
    let anchor = options.anchor.unwrap_or_else(|| viewport_anchor(ctx));
    let direction = match options.placement {
        FloatGroupPlacement::Top => vec2(0.0, -1.0),
        FloatGroupPlacement::Bottom => vec2(0.0, 1.0),
        FloatGroupPlacement::Left => vec2(-1.0, 0.0),
        FloatGroupPlacement::Right => vec2(1.0, 0.0),
    };
    let mut button = options.trigger;
    if *open {
        button.icon = options
            .close_icon
            .or_else(|| OfficialIcon::find("close", IconStyle::Outlined));
    } else if button.icon.is_none() {
        button.icon = OfficialIcon::find("file-text", IconStyle::Outlined);
    }
    let trigger = floating_area(ctx, id, anchor, Align2::RIGHT_BOTTOM, |ui| {
        paint_float_button(ui, id, name, button, None, true, false)
    });
    ctx.accesskit_node_builder(trigger.id, |node| node.set_expanded(*open));
    let mut region = trigger.rect;
    let mut activated = None;
    if *open {
        let stride = if square { 40.0 } else { 56.0 };
        let offset = 56.0;
        let list_count = items.len().saturating_sub(1) as f32;
        if square && !items.is_empty() {
            let first = Rect::from_min_size(
                anchor + direction * offset - vec2(40.0, 40.0),
                vec2(40.0, 40.0),
            );
            let last = first.translate(direction * stride * list_count);
            let rect = first.union(last);
            let layer = egui::LayerId::new(Order::Foreground, id.with("float list surface"));
            crate::stacking::register(ctx, layer, None, crate::stacking::PopupType::FloatButton);
            let painter = ctx.layer_painter(layer);
            painter.add(float_shadow().as_shape(rect, CornerRadius::same(8)));
            painter.rect_filled(rect, 8, Theme::current_context(ctx).surface);
        }
        for (index, item) in items.iter().enumerate() {
            let item_id = id.with(("float item", index));
            let position = match options.placement {
                FloatGroupPlacement::Top | FloatGroupPlacement::Left => items.len() - index - 1,
                FloatGroupPlacement::Bottom | FloatGroupPlacement::Right => index,
            };
            let anchor = anchor + direction * (offset + position as f32 * stride);
            let mut button = item.button;
            button.shape = options.trigger.shape;
            button.disabled |= options.trigger.disabled;
            let response = floating_area(ctx, item_id, anchor, Align2::RIGHT_BOTTOM, |ui| {
                paint_float_button(ui, item_id, item.name, button, None, !square, false)
            });
            region = region.union(response.rect);
            if response.clicked() {
                activated = Some(index);
            }
        }
    }
    let next = if options.external_open || options.trigger.disabled {
        *open
    } else if ctx.input(|input| input.key_pressed(Key::Escape)) {
        false
    } else if options.open_on == FloatGroupTrigger::Hover {
        ctx.pointer_hover_pos()
            .is_some_and(|pointer| region.contains(pointer))
    } else if trigger.clicked() {
        !*open
    } else if *open
        && ctx.input(|input| {
            input.pointer.any_click()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|pointer| !region.contains(pointer))
        })
    {
        false
    } else {
        *open
    };
    if next != *open {
        *open = next;
        ctx.request_repaint();
    }
    activated
}

/// Configure a BackTop control for a vertical scroll area.
#[derive(Clone, Copy)]
pub struct BackTopOptions<'a> {
    /// Height at which the floating action appears.
    pub visibility_height: f32,
    /// Full animation duration in seconds.
    pub duration: f64,
    /// Draw the current scroll fraction around the button edge.
    pub show_progress: bool,
    /// Shape, accent, icon and accessibility options.
    pub button: FloatButtonOptions<'a>,
}

impl Default for BackTopOptions<'_> {
    /// Use the Ant defaults. Example: BackTop appears at 400 points.
    fn default() -> Self {
        Self {
            visibility_height: 400.0,
            duration: 0.45,
            show_progress: false,
            button: FloatButtonOptions::default(),
        }
    }
}

/// Draw BackTop for a scroll area and return whether the button was clicked.
/// Example: pass this frame's ScrollArea offset and total scroll distance.
pub fn back_top(
    ui: &Ui,
    id: Id,
    name: &str,
    offset: f32,
    maximum_offset: f32,
    options: BackTopOptions<'_>,
) -> Option<Response> {
    if offset < options.visibility_height.max(0.0) {
        return None;
    }
    let mut button = options.button;
    button.icon = button
        .icon
        .or_else(|| OfficialIcon::find("vertical-align-top", IconStyle::Outlined));
    let progress = options.show_progress.then(|| {
        if maximum_offset > 0.0 {
            (offset / maximum_offset).clamp(0.0, 1.0)
        } else {
            0.0
        }
    });
    let ctx = ui.ctx();
    let anchor = button.anchor.unwrap_or_else(|| viewport_anchor(ctx));
    let response = floating_area(ctx, id, anchor, Align2::RIGHT_BOTTOM, |ui| {
        paint_float_button(ui, id, name, button, progress, true, false)
    });
    if response.clicked() {
        let time = ui.input(|input| input.time);
        let animated = ThemeMetrics::current(ui).motion && options.duration.is_finite();
        let duration = if animated {
            options.duration.max(0.0)
        } else {
            0.0
        };
        ui.data_mut(|data| {
            data.insert_temp(
                id.with("back to top"),
                BackTopMotion {
                    time,
                    offset,
                    duration,
                },
            )
        });
        ui.request_repaint();
    }
    Some(response)
}

/// Return the offset to apply to a scroll area while BackTop is active.
/// Example: set ScrollArea::vertical_scroll_offset with this result when it is Some.
pub fn back_top_scroll_offset(ui: &Ui, id: Id) -> Option<f32> {
    let key = id.with("back to top");
    let motion = ui.data(|data| data.get_temp::<BackTopMotion>(key))?;
    let time = ui.input(|input| input.time);
    let elapsed = time - motion.time;
    if elapsed >= motion.duration {
        ui.data_mut(|data| data.remove::<BackTopMotion>(key));
        return Some(0.0);
    }
    let time = (elapsed / motion.duration).max(0.0) as f32;
    let ease = if time < 0.5 {
        4.0 * time.powi(3)
    } else {
        1.0 - (-2.0 * time + 2.0).powi(3) / 2.0
    };
    ui.request_repaint();
    Some(motion.offset * (1.0 - ease))
}

/// BackTop's active scroll animation.
#[derive(Clone, Copy)]
struct BackTopMotion {
    /// Timestamp at activation.
    time: f64,
    /// Starting scroll offset.
    offset: f32,
    /// Time to reach the top.
    duration: f64,
}

/// Place a floating element without default background or spacing.
fn floating_area<T>(
    ctx: &Context,
    id: Id,
    position: Pos2,
    pivot: Align2,
    draw: impl FnOnce(&mut Ui) -> T,
) -> T {
    let area = Area::new(id)
        .order(Order::Foreground)
        .movable(false)
        .fixed_pos(position)
        .pivot(pivot)
        .fade_in(false);
    let layer = area.layer();
    crate::stacking::register(ctx, layer, None, crate::stacking::PopupType::FloatButton);
    area.show(ctx, |ui| {
        crate::stacking::scoped_parent(ctx, layer, || draw(ui))
    })
    .inner
}

/// Draw the Ant shell, icon, text and optional progress ring.
/// Example: a round icon-only control has a 40-point hit region.
fn paint_float_button(
    ui: &mut Ui,
    id: Id,
    name: &str,
    options: FloatButtonOptions<'_>,
    progress: Option<f32>,
    shadow: bool,
    draggable: bool,
) -> Response {
    let theme = Theme::current(ui);
    let size = ThemeMetrics::current(ui).height(Size::Large);
    let enabled = ui.is_enabled() && !options.disabled;
    let icon = options.icon.or_else(|| {
        options
            .content
            .is_none()
            .then(|| OfficialIcon::find("file-text", IconStyle::Outlined))
            .flatten()
    });
    let description = options.content.map(|content| {
        let mut job = egui::text::LayoutJob::simple(
            content.to_owned(),
            ThemeMetrics::current(ui).small_font(),
            Color32::PLACEHOLDER,
            size,
        );
        job.halign = egui::Align::Center;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    });
    let icon_size = if description.is_some() { 14.0 } else { 18.0 };
    let gap = if icon.is_some() && description.is_some() {
        2.0
    } else {
        0.0
    };
    let content_height = icon.map_or(0.0, |_| icon_size)
        + gap
        + description.as_ref().map_or(0.0, |text| text.size().y);
    let (rect, _) =
        ui.allocate_exact_size(vec2(size, size.max(content_height + 8.0)), Sense::hover());
    let response = ui
        .interact(
            rect,
            id.with("float control"),
            if enabled && draggable {
                Sense::click_and_drag()
            } else if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        )
        .on_hover_cursor(if enabled && draggable {
            if ui.input(|input| input.pointer.primary_down()) {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            }
        } else if enabled {
            egui::CursorIcon::PointingHand
        } else {
            egui::CursorIcon::NotAllowed
        });
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, name));
    let corner = options.radius.unwrap_or_else(|| match options.shape {
        FloatButtonShape::Circle => CornerRadius::same((size / 2.0).round() as u8),
        FloatButtonShape::Square => ThemeMetrics::current(ui).radius(Size::Middle),
    });
    let fill = if !enabled {
        theme.disabled_fill
    } else if options.primary {
        if response.is_pointer_button_down_on() {
            theme.primary.active
        } else if response.hovered() {
            theme.primary.hover
        } else {
            options.fill.unwrap_or(theme.primary.normal)
        }
    } else if response.is_pointer_button_down_on() {
        theme.active_fill
    } else if response.hovered() {
        theme.disabled_fill
    } else {
        options.fill.unwrap_or(theme.surface)
    };
    let ink = if !enabled {
        theme.muted
    } else if options.primary {
        options.ink.unwrap_or(theme.on_accent)
    } else {
        options.ink.unwrap_or(theme.text)
    };
    let painter = ui.painter();
    if shadow {
        painter.add(
            options
                .shadow
                .unwrap_or_else(float_shadow)
                .as_shape(rect, corner),
        );
    }
    painter.rect(rect, corner, fill, options.border, StrokeKind::Inside);
    if let Some(progress) = progress {
        paint_float_progress(ui, rect, corner, progress);
    }
    let content_top = rect.center().y - content_height * 0.5;
    if let Some(icon) = icon {
        let center = egui::pos2(rect.center().x, content_top + icon_size * 0.5);
        icon.paint(
            ui,
            Rect::from_center_size(center, Vec2::splat(icon_size)),
            IconColors {
                primary: ink,
                secondary: fill,
            },
        );
    }
    if let Some(description) = description {
        let top = content_top + icon.map_or(0.0, |_| icon_size) + gap;
        painter
            .with_clip_rect(rect)
            .galley(egui::pos2(rect.center().x, top), description, ink);
    }
    if response.has_focus() && ThemeMetrics::current(ui).focus_outline {
        painter.rect_stroke(
            rect.expand(2.0),
            corner + 2,
            Stroke::new(2.0, theme.primary.border_hover),
            StrokeKind::Outside,
        );
    }
    if let Some(content) = options.badge {
        let offset = if options.shape == FloatButtonShape::Circle {
            vec2(-5.0, 5.0)
        } else {
            vec2(0.0, 0.0)
        };
        badge_on(
            ui,
            &response,
            content,
            BadgeOptions {
                offset: offset + options.badge_options.offset,
                ..options.badge_options
            },
        );
    }
    if let Some(text) = options.tooltip {
        tooltip_with(
            response,
            text,
            options
                .tooltip_color
                .unwrap_or_else(|| Color32::from_gray(46)),
            PopupOptions {
                placement: options.tooltip_placement.unwrap_or(egui::RectAlign::TOP),
                ..Default::default()
            },
        )
    } else {
        response
    }
}

/// Get the standard right/bottom insets. Example: the bottom is 48 points from the viewport edge.
fn viewport_anchor(ctx: &Context) -> Pos2 {
    ctx.content_rect().right_bottom() - vec2(24.0, 48.0)
}

/// Paint the elevation for a floating control or group. Example: square actions share one elevation.
fn float_shadow() -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: [0, 4],
        blur: 10,
        spread: 1,
        color: Color32::from_black_alpha(35),
    }
}

/// Paint clockwise progress from twelve o'clock. Example: one quarter fills the top-right arc.
fn paint_float_progress(ui: &Ui, rect: Rect, corner: CornerRadius, progress: f32) {
    let theme = Theme::current(ui);
    let rect = rect.shrink(1.0);
    let painter = ui.painter();
    painter.rect_stroke(
        rect,
        corner - 1,
        Stroke::new(2.0, theme.border),
        StrokeKind::Middle,
    );
    let steps = (64.0 * progress).ceil() as usize;
    if steps == 0 {
        return;
    }
    let points = (0..=steps)
        .map(|index| {
            let angle = -std::f32::consts::FRAC_PI_2
                + std::f32::consts::TAU * progress * index as f32 / steps as f32;
            let vector = vec2(angle.cos(), angle.sin());
            let scale = if i16::from(corner.nw) * 2 >= rect.width().ceil() as i16 {
                rect.width() * 0.5
            } else {
                rect.width() * 0.5 / vector.x.abs().max(vector.y.abs())
            };
            rect.center() + vector * scale
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(2.0, theme.primary.normal)));
}
