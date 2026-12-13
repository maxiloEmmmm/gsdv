use crate::{AffixOptions, AffixOutput, Size, Theme, ThemeMetrics, affix_in_scroll};
use egui::{Color32, Id, Pos2, Rect, Response, Role, Sense, Stroke, Ui, Vec2, WidgetInfo, vec2};

use super::move_navigation_focus;

/// An Anchor link and its nested directory entries.
#[derive(Clone, Copy, Debug)]
pub struct AnchorItem<'a> {
    /// Stable identity of the link in this directory.
    pub key: &'a str,
    /// Link target supplied to the caller on activation.
    pub href: &'a str,
    /// Visible and accessible link label.
    pub title: &'a str,
    /// Scroll offset that overrides the directory offset for this target.
    pub target_offset: Option<f32>,
    /// Links presented beneath this title.
    pub children: &'a [AnchorItem<'a>],
}

impl<'a> AnchorItem<'a> {
    /// Create a leaf. Example: `AnchorItem::new("install", "#install", "Installation")`.
    pub const fn new(key: &'a str, href: &'a str, title: &'a str) -> Self {
        Self {
            key,
            href,
            title,
            target_offset: None,
            children: &[],
        }
    }
}

/// Position of a vertical Anchor in a scroll container.
#[derive(Clone, Copy, Debug, Default)]
pub struct AnchorAffixOptions {
    /// Follow the normal document position instead of sticking to the scroll viewport.
    pub inline: bool,
    /// Scroll container bounds in screen points. An omitted target uses the root viewport.
    pub target: Option<Rect>,
    /// Distance from the top of the target viewport to the pinned directory.
    pub offset_top: f32,
    /// Optional document scroll offset independent of the pinned directory position.
    pub target_offset: Option<f32>,
}

impl AnchorAffixOptions {
    /// Resolve a link's scroll offset. Example: a link can override the shared offset with 22 points.
    pub fn scroll_offset(self, item: AnchorItem<'_>) -> f32 {
        item.target_offset
            .or(self.target_offset)
            .unwrap_or(self.offset_top)
    }
}

/// Place a vertical directory in a scrollable layout, preserving its place when pinned.
/// Example: pass the bounds of an inner ScrollArea and an 18-point top offset.
pub fn anchor_items_in_scroll<'a>(
    ui: &mut Ui,
    id: Id,
    items: &[AnchorItem<'a>],
    active: Option<&str>,
    options: AnchorAffixOptions,
) -> AffixOutput<Option<AnchorItem<'a>>> {
    if options.inline || items.is_empty() {
        let changed = ui.data_mut(|data| {
            data.remove_temp::<bool>(id.with("affix status"))
                .unwrap_or(false)
        });
        return AffixOutput {
            inner: anchor_items(ui, id, items, active),
            affixed: false,
            changed,
        };
    }
    let size = anchor_items_size(ui, items, 0);
    affix_in_scroll(
        ui,
        id,
        size,
        AffixOptions {
            target: options.target,
            offset_top: Some(options.offset_top),
            offset_bottom: None,
        },
        |ui| anchor_items(ui, id, items, active),
    )
}

/// Measure the natural Anchor slot before deciding whether it should be pinned.
/// Example: two top-level links occupy 60 vertical points with the default typography.
fn anchor_items_size(ui: &Ui, items: &[AnchorItem<'_>], depth: usize) -> Vec2 {
    let font = ThemeMetrics::current(ui).font(Size::Middle);
    let layout = anchor_row_metrics(font.size, depth);
    let mut size = Vec2::ZERO;
    for item in items {
        let width = ui
            .painter()
            .layout_no_wrap(item.title.to_owned(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .x;
        size.x = size.x.max(layout.inset + width);
        size.y += layout.line_height + layout.padding * 2.0;
        if !item.children.is_empty() {
            let children = anchor_items_size(ui, item.children, depth + 1);
            size.x = size.x.max(children.x);
            size.y += layout.child_gap + children.y;
        }
    }
    size.x = size.x.min(ui.available_width().max(0.0));
    size
}

/// Geometry shared by measurement and rendering of one nested Anchor row.
struct AnchorRowMetrics {
    /// Height of the clickable title.
    line_height: f32,
    /// Vertical space before and after the row and its descendants.
    padding: f32,
    /// Horizontal distance from the leading rail to this title.
    inset: f32,
    /// Space between a title and its first child.
    child_gap: f32,
}

/// Resolve spacing at a depth. Example: the first child's title is inset 34 points.
fn anchor_row_metrics(font_size: f32, depth: usize) -> AnchorRowMetrics {
    AnchorRowMetrics {
        line_height: ThemeMetrics::line_height(font_size),
        padding: if depth == 0 { 4.0 } else { 2.0 },
        inset: 18.0 + depth as f32 * 16.0,
        child_gap: font_size * (3.0 / 14.0),
    }
}

/// A measured heading position in scrollable content coordinates.
#[derive(Clone, Copy, Debug)]
pub struct AnchorHeading<'a> {
    /// Link target matching the corresponding directory item.
    pub href: &'a str,
    /// Y position relative to the beginning of the document.
    pub top: f32,
}

/// Choose the lowest eligible heading after applying its own scroll threshold.
/// Example: a child with a 20-point offset can activate before it touches the viewport top.
pub fn active_anchor_item<'a>(
    items: &'a [AnchorItem<'a>],
    headings: &[AnchorHeading<'_>],
    scroll_top: f32,
    target_offset: f32,
    bounds: f32,
) -> Option<&'a str> {
    let by_href: std::collections::HashMap<_, _> = headings
        .iter()
        .map(|heading| (heading.href, heading.top))
        .collect();
    let mut pending = vec![items.iter()];
    let mut active = None;
    while let Some(level) = pending.last_mut() {
        let Some(item) = level.next() else {
            pending.pop();
            continue;
        };
        let threshold = scroll_top + item.target_offset.unwrap_or(target_offset) + bounds;
        if let Some(&top) = by_href.get(item.href)
            && top <= threshold
            && active.is_none_or(|(_, previous)| top > previous)
        {
            active = Some((item.href, top));
        }
        if !item.children.is_empty() {
            pending.push(item.children.iter());
        }
    }
    active.map(|(href, _)| href)
}

/// Render a vertical Anchor tree and return the activated link.
/// Example: clicking Installation returns its own href and offset.
pub fn anchor_items<'a>(
    ui: &mut Ui,
    id: Id,
    items: &[AnchorItem<'a>],
    active: Option<&str>,
) -> Option<AnchorItem<'a>> {
    if items.is_empty() {
        return None;
    }
    let theme = Theme::current(ui);
    let line_height =
        anchor_row_metrics(ThemeMetrics::current(ui).font(Size::Middle).size, 0).line_height;
    let mut selected = None;
    let mut clicked = None;
    let mut links = Vec::new();
    let surface = ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.ctx()
            .accesskit_node_builder(ui.unique_id(), |node| node.set_role(Role::Navigation));
        let rail = ui.painter().add(egui::Shape::Noop);
        draw_anchor_items(
            ui,
            id,
            items,
            active,
            0,
            &mut |item: AnchorItem<'a>, response: Response| {
                if Some(item.href) == active {
                    selected = Some(response.rect.center().y);
                }
                if response.clicked() {
                    clicked = Some(item);
                }
                links.push(response);
            },
        );
        rail
    });
    let rect = surface.response.rect;
    let rail_x = rect.left() + 1.0;
    ui.painter().set(
        surface.inner,
        egui::Shape::line_segment(
            [
                egui::pos2(rail_x, rect.top()),
                egui::pos2(rail_x, rect.bottom()),
            ],
            Stroke::new(2.0, theme.hover_fill),
        ),
    );
    if let Some(center) = selected {
        ui.painter().vline(
            rail_x,
            (center - line_height * 0.5)..=(center + line_height * 0.5),
            Stroke::new(2.0, theme.primary.normal),
        );
    }
    move_navigation_focus(ui, &links, true);
    clicked
}

/// Render one level and its children. Example: a parent has title spacing above its first child.
fn draw_anchor_items<'a>(
    ui: &mut Ui,
    id: Id,
    items: &[AnchorItem<'a>],
    active: Option<&str>,
    depth: usize,
    visit: &mut impl FnMut(AnchorItem<'a>, Response),
) {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let font = metrics.font(Size::Middle);
    let layout = anchor_row_metrics(font.size, depth);
    for &item in items {
        ui.add_space(layout.padding);
        let link_id = id.with(item.key);
        let title =
            ui.painter()
                .layout_no_wrap(item.title.to_owned(), font.clone(), Color32::PLACEHOLDER);
        let (_, row) = ui.allocate_space(vec2(
            (layout.inset + title.size().x).min(ui.available_width()),
            layout.line_height,
        ));
        let title_rect = Rect::from_min_max(
            Pos2::new((row.left() + layout.inset).min(row.right()), row.top()),
            row.max,
        );
        let response = ui.interact(title_rect, link_id, Sense::click());
        let enabled = ui.is_enabled();
        let selected = Some(item.href) == active;
        let color = if !enabled {
            theme.muted
        } else if selected {
            theme.primary.normal
        } else {
            theme.text
        };
        ui.painter().with_clip_rect(title_rect).galley(
            Pos2::new(
                title_rect.left(),
                title_rect.center().y - title.size().y * 0.5,
            ),
            title,
            color,
        );
        response.widget_info(|| WidgetInfo::labeled(Role::Link, enabled, item.title));
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_selected(selected));
        // Pointer clicks focus links for subsequent keyboard navigation. Keep
        // the visual focus ring reserved for keyboard or accessibility focus.
        let pointer_focus_id = link_id.with("pointer-focus");
        let pointer_activated = response.clicked_by(egui::PointerButton::Primary)
            || response.is_pointer_button_down_on();
        let lost_focus = response.lost_focus();
        let pointer_focus = ui.data_mut(|data| {
            if pointer_activated {
                data.insert_temp(pointer_focus_id, true);
                true
            } else if lost_focus {
                data.remove::<bool>(pointer_focus_id);
                false
            } else {
                data.get_temp::<bool>(pointer_focus_id).unwrap_or(false)
            }
        });
        if enabled && response.has_focus() && !pointer_focus {
            crate::theme::focus_ring(ui, title_rect, metrics.radius(Size::Small));
        }
        visit(
            item,
            response.on_hover_cursor(egui::CursorIcon::PointingHand),
        );
        if !item.children.is_empty() {
            ui.add_space(layout.child_gap);
            draw_anchor_items(ui, link_id, item.children, active, depth + 1, visit);
        }
        ui.add_space(layout.padding);
    }
}

/// Choose which section has entered its activation area. Example: a 20-point offset activates a heading at 120 when the scroll top is 100.
pub fn active_anchor_with_offsets(
    heading_positions: &[f32],
    scroll_top: f32,
    target_offset: f32,
    link_offsets: &[Option<f32>],
    bounds: f32,
) -> Option<usize> {
    let mut active = None::<(usize, f32)>;
    for (index, &top) in heading_positions.iter().enumerate() {
        let offset = link_offsets
            .get(index)
            .copied()
            .flatten()
            .unwrap_or(target_offset);
        if top <= scroll_top + offset + bounds && active.is_none_or(|(_, previous)| top > previous)
        {
            active = Some((index, top));
        }
    }
    active.map(|(index, _)| index)
}

/// Scroll a heading below the top viewport edge. Example: an offset of 20 leaves room for a 20-point toolbar.
pub fn scroll_to_anchor_with_offset(ui: &Ui, target: &egui::Response, offset: f32) {
    // Scroll directly from the rendered heading to the viewport edge. This
    // avoids the inter-item margin that egui adds to aligned scroll targets.
    ui.scroll_with_delta(vec2(0.0, ui.clip_rect().top() + offset - target.rect.top()));
}

/// Render horizontal anchor links with a caller-owned active index.
/// Example: `anchor_horizontal(ui, &["Overview", "Usage"], Some(0))`.
pub fn anchor_horizontal(ui: &mut Ui, sections: &[&str], active: Option<usize>) -> Option<usize> {
    if sections.is_empty() {
        return None;
    }
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let font = metrics.font(Size::Middle);
    let height = ThemeMetrics::line_height(font.size) + 8.0;
    let active_id = ui.next_auto_id().with("active horizontal anchor");
    let prior = ui.data(|data| data.get_temp::<usize>(active_id));
    let layout = ui.scope(|ui| {
        ui.spacing_mut().scroll.fade.strength = 0.0;
        ui.ctx()
            .accesskit_node_builder(ui.unique_id(), |node| node.set_role(Role::Navigation));
        let line = ui.painter().add(egui::Shape::Noop);
        let strip = egui::ScrollArea::horizontal()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .animated(metrics.motion)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let mut links = Vec::with_capacity(sections.len());
                    for (index, label) in sections.iter().enumerate() {
                        let selected = Some(index) == active;
                        let padding = if index == 0 { 2.0 } else { 16.0 };
                        let text = ui.painter().layout_no_wrap(
                            (*label).to_owned(),
                            font.clone(),
                            theme.text,
                        );
                        let (rect, response) = ui.allocate_exact_size(
                            vec2(text.size().x + padding, height),
                            Sense::click(),
                        );
                        let label_pos =
                            Pos2::new(rect.left() + padding, rect.center().y - text.size().y * 0.5);
                        let enabled = ui.is_enabled();
                        let color = if !enabled {
                            theme.muted
                        } else if selected || response.hovered() {
                            theme.primary.normal
                        } else {
                            theme.text
                        };
                        ui.painter()
                            .galley_with_override_text_color(label_pos, text, color);
                        response.widget_info(|| WidgetInfo::labeled(Role::Link, enabled, *label));
                        ui.ctx().accesskit_node_builder(response.id, |node| {
                            node.set_selected(selected)
                        });
                        if enabled && response.has_focus() {
                            crate::theme::focus_ring(
                                ui,
                                Rect::from_min_max(
                                    Pos2::new(label_pos.x, rect.top() + 4.0),
                                    rect.right_bottom() - vec2(0.0, 4.0),
                                ),
                                ThemeMetrics::current(ui).radius(Size::Small),
                            );
                        }
                        if selected {
                            ui.painter().hline(
                                rect.x_range(),
                                rect.bottom() - 1.0,
                                Stroke::new(2.0, theme.primary.normal),
                            );
                            // A changed highlight can point to a link outside the viewport. Reveal it once so user scrolling remains available.
                            if prior != active {
                                response.scroll_to_me(None);
                            }
                        }
                        links.push(response.on_hover_cursor(egui::CursorIcon::PointingHand));
                    }
                    move_navigation_focus(ui, &links, false);
                    links.iter().position(|response| response.clicked())
                })
                .inner
            });
        ui.painter().set(
            line,
            egui::Shape::line_segment(
                [
                    strip.inner_rect.left_bottom() - vec2(0.0, 0.5),
                    strip.inner_rect.right_bottom() - vec2(0.0, 0.5),
                ],
                Stroke::new(1.0, theme.hover_fill),
            ),
        );
        strip.inner
    });
    ui.data_mut(|data| {
        if let Some(active) = active {
            data.insert_temp(active_id, active);
        } else {
            data.remove::<usize>(active_id);
        }
    });
    layout.inner
}
