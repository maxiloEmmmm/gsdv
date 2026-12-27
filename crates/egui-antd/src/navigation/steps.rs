use std::sync::Arc;

use crate::{IconStyle, OfficialIcon, Size, Theme, ThemeMetrics};
use egui::{
    Align2, Color32, Galley, Pos2, Rect, Response, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2,
};

use super::move_navigation_focus;

/// Rendering state of an individual step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepStatus {
    /// Upcoming step.
    Wait,
    /// Step in progress.
    #[default]
    Process,
    /// Completed step.
    Finish,
    /// Step that failed.
    Error,
}

/// Placement of the sequence of steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepsOrientation {
    /// Lay out the steps in one row.
    #[default]
    Horizontal,
    /// Stack the steps in a column.
    Vertical,
}

/// Position the title relative to its step marker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepsTitlePlacement {
    /// Draw the title to the right of the marker.
    #[default]
    Horizontal,
    /// Center the title below the marker in a horizontal sequence.
    Vertical,
}

/// Border and fill appearance of the step marker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepsVariant {
    /// Use status-colored surfaces.
    #[default]
    Filled,
    /// Use a status-colored border and an unfilled resting surface.
    Outlined,
}

/// Presentation of the step sequence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepsType {
    /// Use a numbered icon or a status glyph.
    #[default]
    Default,
    /// Use a compact dot as the progress indicator.
    Dot,
    /// Use small dots and show descriptions in tooltips.
    Inline,
    /// Center each item between chevrons with an active indicator.
    Navigation,
    /// Join status-colored panels into a horizontal sequence.
    Panel,
}

/// Heading, detail and state overrides for a step.
#[derive(Clone, Copy)]
pub struct StepItem<'a> {
    /// Primary step title.
    pub title: &'a str,
    /// Additional small text immediately after the title.
    pub subtitle: Option<&'a str>,
    /// Description below the title.
    pub content: Option<&'a str>,
    /// Optional glyph instead of the default number or result icon.
    pub icon: Option<OfficialIcon>,
    /// Explicit visual state, overriding the position relative to the current step.
    pub status: Option<StepStatus>,
    /// Prevent activation of this step.
    pub disabled: bool,
}

impl<'a> StepItem<'a> {
    /// Make a title-only step. Example: `StepItem::new("Review")`.
    pub const fn new(title: &'a str) -> Self {
        Self {
            title,
            subtitle: None,
            content: None,
            icon: None,
            status: None,
            disabled: false,
        }
    }

    /// Resolve state by absolute index. Example: step zero is finished when the current step is one.
    fn status(self, index: usize, current: usize, active: StepStatus) -> StepStatus {
        self.status.unwrap_or(match index.cmp(&current) {
            std::cmp::Ordering::Less => StepStatus::Finish,
            std::cmp::Ordering::Equal => active,
            std::cmp::Ordering::Greater => StepStatus::Wait,
        })
    }
}

/// Layout and interaction for a controlled sequence of steps.
#[derive(Clone, Copy, Debug)]
pub struct StepsOptions {
    /// Selected arrangement on a wide viewport.
    pub orientation: StepsOrientation,
    /// Position of titles in the horizontal default layout.
    pub title_placement: StepsTitlePlacement,
    /// Stack a horizontal sequence on a sufficiently narrow viewport or container.
    pub responsive: bool,
    /// Show the small icon and title sizing when set to Small.
    pub size: Size,
    /// Status of the current item, unless overridden by that item.
    pub status: StepStatus,
    /// Zero-based offset added to each list index.
    pub initial: usize,
    /// Whether enabled steps can be activated.
    pub clickable: bool,
    /// Marker and label presentation.
    pub kind: StepsType,
    /// Leading flex weight in horizontal Inline mode. Example: two gives the empty area twice the weight of a step.
    pub offset: f32,
    /// Filled or outlined marker appearance.
    pub variant: StepsVariant,
    /// Progress ring value between zero and one hundred.
    pub percent: Option<f32>,
    /// Number of real steps to keep when collapsing runs. Values under three are ignored.
    pub max_count: Option<usize>,
    /// Corner radius as a fraction of the diameter of a numbered marker. Example: 0.3 rounds 30%.
    pub marker_radius_ratio: Option<f32>,
    /// Render each description in italic.
    pub content_italic: bool,
}

impl Default for StepsOptions {
    /// Render a medium horizontal status display that stacks when narrow.
    fn default() -> Self {
        Self {
            orientation: StepsOrientation::Horizontal,
            title_placement: StepsTitlePlacement::Horizontal,
            responsive: true,
            size: Size::Middle,
            status: StepStatus::Process,
            initial: 0,
            clickable: false,
            kind: StepsType::Default,
            offset: 0.0,
            variant: StepsVariant::Filled,
            percent: None,
            max_count: None,
            marker_radius_ratio: None,
            content_italic: false,
        }
    }
}

/// Item data and hit regions available when rendering a step marker.
pub struct StepIconRenderInfo<'a> {
    /// Zero-based index including the initial offset. Hidden runs use their display index.
    pub index: usize,
    /// Whether this is the current step.
    pub active: bool,
    /// Item data with the resolved visual status.
    pub item: StepItem<'a>,
    /// Effective step status after applying the current index and item overrides.
    pub status: StepStatus,
    /// Sequence presentation, such as dots or navigation.
    pub kind: StepsType,
    /// Marker region and its hover response. Use its rect for custom paint or a tooltip.
    pub marker: &'a Response,
    /// Parent step response. The step retains its original activation behavior.
    pub step: &'a Response,
}

/// Paint a marker. Call the supplied function to retain the built-in drawing.
pub type StepIconRenderer<'a> = dyn FnMut(&Ui, &dyn Fn(), StepIconRenderInfo<'_>) + 'a;

/// Draw a controlled sequence and return the requested next index.
/// Example: clicking the second step with initial at 4 requests index 5.
///
/// `icon_render` paints each step icon; call the supplied default painter to keep the standard
/// glyph. Example: `Some(&mut |ui, draw_default, info| draw_default())`.
pub fn steps_with(
    ui: &mut Ui,
    items: &[StepItem<'_>],
    current: usize,
    options: StepsOptions,
    icon_render: Option<&mut StepIconRenderer<'_>>,
) -> Option<usize> {
    let mut icon_render = icon_render;
    steps_impl(ui, items, current, options, &mut icon_render)
}

/// Resolve any collapsed runs before dispatching to a step layout.
fn steps_impl(
    ui: &mut Ui,
    items: &[StepItem<'_>],
    current: usize,
    options: StepsOptions,
    icon_render: &mut Option<&mut StepIconRenderer<'_>>,
) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    if let Some(limit) = options
        .max_count
        .filter(|limit| *limit >= 3 && *limit < items.len())
    {
        let current_index = current.checked_sub(options.initial);
        let visible = collapsed_steps(items, current_index, limit, options.status);
        let mapped_current = current_index
            .and_then(|current| {
                visible
                    .iter()
                    .position(|step| step.original == Some(current))
            })
            .unwrap_or(usize::MAX);
        let visible_items: Vec<_> = visible.iter().map(|step| step.item).collect();
        let indexes: Vec<_> = visible.iter().map(|step| step.original).collect();
        return show_steps(
            ui,
            &visible_items,
            mapped_current,
            StepsOptions {
                initial: 0,
                ..options
            },
            Some((&indexes, options.initial)),
            icon_render,
        )
        .and_then(|index| indexes[index])
        .map(|index| options.initial.saturating_add(index));
    }
    show_steps(ui, items, current, options, None, icon_render)
}

/// One visible step or disabled marker in a collapsed sequence.
struct DisplayStep<'a> {
    /// Data passed to the renderer.
    item: StepItem<'a>,
    /// Original zero-based index for a real step.
    original: Option<usize>,
}

/// Preserve endpoints and give nearby steps priority. Example: 7 steps at index 3 with a limit of 5 show 0, …, 2, 3, 4, …, 6.
fn collapsed_steps<'a>(
    items: &[StepItem<'a>],
    current: Option<usize>,
    limit: usize,
    active: StepStatus,
) -> Vec<DisplayStep<'a>> {
    let last = items.len() - 1;
    let center = current.unwrap_or(0).min(last);
    let mut keep = std::collections::BTreeSet::from([0, center, last]);
    for distance in 1..items.len() {
        for index in [
            center.checked_sub(distance),
            center.checked_add(distance).filter(|index| *index <= last),
            Some(distance),
            last.checked_sub(distance),
        ]
        .into_iter()
        .flatten()
        {
            if keep.len() == limit {
                break;
            }
            keep.insert(index);
        }
        if keep.len() == limit {
            break;
        }
    }
    let mut steps = Vec::with_capacity(keep.len() * 2 - 1);
    let mut previous = 0;
    for index in keep {
        if index > previous + 1 {
            let hidden = &items[previous + 1..index];
            let status = if hidden
                .iter()
                .any(|item| item.status == Some(StepStatus::Error))
            {
                StepStatus::Error
            } else if current.is_some_and(|current| index <= current) {
                StepStatus::Finish
            } else {
                StepStatus::Wait
            };
            steps.push(DisplayStep {
                item: StepItem {
                    disabled: true,
                    icon: OfficialIcon::find("ellipsis", IconStyle::Outlined),
                    status: Some(status),
                    ..StepItem::new("")
                },
                original: None,
            });
        }
        let mut item = items[index];
        item.status = Some(match current {
            Some(current) => item.status(index, current, active),
            None => item.status.unwrap_or(StepStatus::Wait),
        });
        steps.push(DisplayStep {
            item,
            original: Some(index),
        });
        previous = index;
    }
    steps
}

/// Preserve original numbering for a compacted strip. Example: display position two still reads Step 3.
fn step_number(
    mapped: Option<(&[Option<usize>], usize)>,
    index: usize,
    absolute: usize,
) -> Option<usize> {
    match mapped {
        Some((indexes, initial)) => {
            indexes[index].map(|index| initial.saturating_add(index).saturating_add(1))
        }
        None => Some(absolute.saturating_add(1)),
    }
}

/// Keep keyboard focus on the same item when a collapse changes its display position.
fn step_id(id: egui::Id, mapped: Option<(&[Option<usize>], usize)>, index: usize) -> egui::Id {
    match mapped {
        Some((indexes, _)) => {
            indexes[index].map_or_else(|| id.with(("gap", index)), |original| id.with(original))
        }
        None => id.with(index),
    }
}

/// Paint a full or compacted sequence while reporting display positions.
fn show_steps(
    ui: &mut Ui,
    items: &[StepItem<'_>],
    current: usize,
    options: StepsOptions,
    mapped: Option<(&[Option<usize>], usize)>,
    icon_render: &mut Option<&mut StepIconRenderer<'_>>,
) -> Option<usize> {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    match options.kind {
        StepsType::Dot | StepsType::Inline => {
            return dot_steps(ui, items, current, options, mapped, icon_render);
        }
        StepsType::Navigation | StepsType::Panel => {
            return panel_steps(ui, items, current, options, mapped, icon_render);
        }
        StepsType::Default => {}
    }
    if options.title_placement == StepsTitlePlacement::Vertical
        && options.orientation == StepsOrientation::Horizontal
        && (!options.responsive || ui.ctx().content_rect().width() >= 532.0)
    {
        return dot_steps(ui, items, current, options, mapped, icon_render);
    }
    let percent = options
        .percent
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0.0, 100.0));
    let ring_padding = if percent.is_some() { 4.0 } else { 0.0 };
    let small = options.size == Size::Small;
    let diameter = if small {
        24.0
    } else {
        metrics.height(Size::Middle)
    };
    let title_font = metrics.font(if small { Size::Middle } else { Size::Large });
    let detail_font = metrics.font(Size::Middle);
    let mut headings: Vec<_> = items
        .iter()
        .map(|item| {
            let title =
                ui.painter()
                    .layout_no_wrap(item.title.to_owned(), title_font.clone(), theme.text);
            let subtitle = item.subtitle.map(|text| {
                ui.painter().layout_no_wrap(
                    text.to_owned(),
                    detail_font.clone(),
                    theme.secondary_text(),
                )
            });
            let content = item.content.filter(|text| !text.is_empty()).map(|text| {
                step_content(
                    ui,
                    text,
                    detail_font.clone(),
                    theme.secondary_text(),
                    f32::INFINITY,
                    options.content_italic,
                )
            });
            StepHeading {
                title,
                subtitle,
                content,
                budget: 0.0,
            }
        })
        .collect();
    let horizontal_gap = if small { 12.0 } else { 16.0 };
    let rail_margin = if small { 8.0 } else { 16.0 };
    let horizontal_title_gap = 8.0;
    let gap_width = (items.len() - 1) as f32 * (horizontal_gap + rail_margin);
    let natural_width = headings
        .iter()
        .map(|heading| heading.width() + diameter + horizontal_title_gap)
        .sum::<f32>()
        + gap_width;
    let room = if ui.available_width().is_finite() {
        ui.available_width().max(1.0)
    } else {
        natural_width.max(1.0)
    };
    let vertical = options.orientation == StepsOrientation::Vertical
        || options.responsive && (ui.ctx().content_rect().width() < 532.0 || room < natural_width);
    let title_gap = if vertical { 16.0 } else { horizontal_title_gap };
    let natural_text =
        (natural_width - gap_width - (diameter + horizontal_title_gap) * items.len() as f32)
            .max(1.0);
    let available_text = room - gap_width - (diameter + title_gap) * items.len() as f32;
    let shrink = (available_text / natural_text).clamp(0.0, 1.0);
    for (item, heading) in items.iter().zip(&mut headings) {
        // Shrink in proportion to each heading so a short item does not
        // consume the same space as a step with a long title or description.
        let budget = if vertical {
            room - diameter - title_gap
        } else {
            heading.width() * shrink
        };
        let content_width = budget.max(1.0);
        heading.budget = content_width;
        if vertical && item.subtitle.is_none() && heading.title.size().x > content_width {
            heading.title = ui.painter().layout(
                item.title.to_owned(),
                title_font.clone(),
                theme.text,
                content_width,
            );
        }
        if let Some(content) = item.content.filter(|text| !text.is_empty())
            && heading
                .content
                .as_ref()
                .is_some_and(|galley| galley.size().x > content_width)
            && (vertical || room < natural_width)
        {
            heading.content = Some(step_content(
                ui,
                content,
                detail_font.clone(),
                theme.secondary_text(),
                content_width,
                options.content_italic,
            ));
        }
    }
    let rail_width = if vertical || items.len() == 1 {
        0.0
    } else {
        ((room - natural_width) / (items.len() - 1) as f32).max(0.0)
    };
    let size = if vertical {
        let height = headings
            .iter()
            .enumerate()
            .map(|(index, heading)| {
                let body = diameter + heading.content_height();
                if index + 1 == headings.len() {
                    body + ring_padding
                } else {
                    (body + 12.0).max(48.0) + ring_padding
                }
            })
            .sum();
        vec2(room, height)
    } else {
        let height = headings
            .iter()
            .map(|heading| diameter + heading.content_height())
            .fold(diameter, f32::max);
        vec2(
            room.min(if items.len() == 1 {
                natural_width
            } else {
                room
            }),
            height + ring_padding,
        )
    };
    let (id, rect) = ui.allocate_space(size);
    let painter = ui.painter().with_clip_rect(rect);
    let mut at = rect.min;
    let mut response_rows = Vec::new();
    let mut choice = None;
    for (index, (item, heading)) in items.iter().zip(&headings).enumerate() {
        let index_value = options.initial.saturating_add(index);
        let number = step_number(mapped, index, index_value);
        let status = item.status(index_value, current, options.status);
        let active = index_value == current;
        let can_click = options.clickable && !item.disabled && ui.is_enabled();
        let width = (diameter + title_gap + heading.width().min(heading.budget)).min(if vertical {
            room
        } else {
            (rect.right() - at.x).max(1.0)
        });
        let body_height = diameter + heading.content_height();
        let item_rect = Rect::from_min_size(at, vec2(width, body_height + ring_padding));
        let response = ui.interact(
            item_rect,
            step_id(id, mapped, index),
            if can_click {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let response = if can_click && !active {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            response
        };
        let hovering = can_click && !active && response.hovered();
        let center = pos2(at.x + diameter * 0.5, at.y + diameter * 0.5 + ring_padding);
        let colors = StepColors::new(theme, status, active, hovering, options.variant);
        let marker = StepMarker {
            center,
            diameter,
            status,
            item: *item,
            number,
            display_index: index,
            active,
            kind: options.kind,
        };
        render_step_marker(ui, &response, marker, icon_render, || {
            draw_numbered_marker(
                ui,
                &response,
                marker,
                colors,
                percent,
                options.marker_radius_ratio,
            )
        });
        let text_left = at.x + diameter + title_gap;
        let item_painter = painter.with_clip_rect(item_rect);
        item_painter.galley_with_override_text_color(
            pos2(
                text_left,
                center.y - (heading.title.size().y - heading.more_lines()) * 0.5,
            ),
            heading.title.clone(),
            colors.title,
        );
        if let Some(subtitle) = &heading.subtitle {
            item_painter.galley_with_override_text_color(
                pos2(
                    text_left + heading.title.size().x + 8.0,
                    center.y - subtitle.size().y * 0.5,
                ),
                subtitle.clone(),
                colors.subtitle,
            );
        }
        if let Some(content) = &heading.content {
            item_painter.galley_with_override_text_color(
                pos2(
                    text_left,
                    at.y + diameter + ring_padding + heading.more_lines(),
                ),
                content.clone(),
                colors.content,
            );
        }
        let advance_y = (body_height + 12.0).max(48.0) + ring_padding;
        if let Some(next) = items.get(index + 1) {
            let next_status = next.status(index_value.saturating_add(1), current, options.status);
            let stroke = Stroke::new(
                1.0,
                match next_status {
                    StepStatus::Wait => theme.muted,
                    StepStatus::Error => theme.error.normal,
                    _ => theme.primary.normal,
                },
            );
            if vertical {
                painter.vline(
                    center.x,
                    (at.y + diameter + ring_padding + 6.0)..=(at.y + advance_y - 6.0),
                    stroke,
                );
            } else if rail_width > 0.0 {
                let start = item_rect.right() + rail_margin;
                painter.hline(start..=start + rail_width, center.y, stroke);
            }
        }
        describe_step(ui, &response, *item, number, active, can_click);
        if can_click {
            if response.has_focus() {
                crate::theme::focus_ring(ui, item_rect, metrics.radius(Size::Small));
            }
            if response.clicked() && !active {
                choice = Some(index_value);
            }
            response_rows.push(response);
        }
        if vertical {
            at.y += advance_y;
        } else {
            at.x += width + rail_margin + rail_width + horizontal_gap;
        }
    }
    move_navigation_focus(ui, &response_rows, vertical);
    choice
}

/// Draw an announced percentage outside the step marker. Example: 25 fills its upper-right quarter.
fn draw_progress_ring(ui: &Ui, id: egui::Id, center: Pos2, diameter: f32, percent: f32) {
    let theme = Theme::current(ui);
    let radius = diameter * 0.5 + 3.0;
    let rect = Rect::from_center_size(center, vec2(diameter + 8.0, diameter + 8.0));
    let response = ui.interact(rect, id, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, "Step progress"));
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(100.0);
        node.set_numeric_value(f64::from(percent));
    });
    let painter = ui.painter();
    painter.circle_stroke(center, radius, Stroke::new(2.0, theme.hover_fill));
    let value = if ThemeMetrics::current(ui).motion {
        ui.ctx().animate_value_with_time(id, percent, 0.3)
    } else {
        percent
    };
    if value >= 100.0 {
        painter.circle_stroke(center, radius, Stroke::new(2.0, theme.primary.normal));
    } else if value > 0.0 {
        let sweep = std::f32::consts::TAU * value / 100.0;
        let segments = ((sweep * radius / 2.0).ceil() as usize).max(2);
        let points = (0..=segments)
            .map(|index| {
                let angle = sweep * index as f32 / segments as f32;
                center + vec2(angle.sin(), -angle.cos()) * radius
            })
            .collect();
        painter.add(egui::Shape::line(
            points,
            Stroke::new(2.0, theme.primary.normal),
        ));
    }
}

/// Draw dot and inline layouts. Example: an inline description appears on hover.
fn dot_steps(
    ui: &mut Ui,
    items: &[StepItem<'_>],
    current: usize,
    options: StepsOptions,
    mapped: Option<(&[Option<usize>], usize)>,
    icon_render: &mut Option<&mut StepIconRenderer<'_>>,
) -> Option<usize> {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let inline = options.kind == StepsType::Inline;
    let numbered = options.kind == StepsType::Default;
    let diameter = if options.size == Size::Small {
        24.0
    } else {
        metrics.height(Size::Middle)
    };
    let progress = options
        .percent
        .filter(|value| numbered && value.is_finite())
        .map(|value| value.clamp(0.0, 100.0));
    let marker_top = if progress.is_some() { 4.0 } else { 0.0 };
    let text_offset = if numbered {
        diameter
            + marker_top
            + if options.size == Size::Small {
                8.0
            } else {
                12.0
            }
    } else if inline {
        25.0
    } else {
        22.0
    };
    let breakpoint = if inline { 576.0 } else { 532.0 };
    let vertical = options.orientation == StepsOrientation::Vertical
        || options.responsive && ui.ctx().content_rect().width() < breakpoint;
    let mut title_font = metrics.font(if inline || options.size == Size::Small {
        Size::Middle
    } else {
        Size::Large
    });
    if inline {
        title_font.size = (title_font.size - 2.0).max(1.0);
    }
    let titles: Vec<_> = items
        .iter()
        .map(|item| {
            ui.painter()
                .layout_no_wrap(item.title.to_owned(), title_font.clone(), theme.text)
        })
        .collect();
    let detail_font = if inline {
        title_font.clone()
    } else {
        metrics.font(Size::Middle)
    };
    let subtitles: Vec<_> = items
        .iter()
        .map(|item| {
            item.subtitle.map(|text| {
                ui.painter().layout_no_wrap(
                    text.to_owned(),
                    detail_font.clone(),
                    theme.secondary_text(),
                )
            })
        })
        .collect();
    let natural = titles
        .iter()
        .zip(&subtitles)
        .map(|(title, subtitle)| {
            let subtitle = subtitle.as_ref().map_or(0.0, |text| text.size().x);
            if inline && vertical {
                title.size().x + if subtitle > 0.0 { 8.0 + subtitle } else { 0.0 } + 30.0
            } else if inline {
                title.size().x.max(subtitle) + 12.0
            } else {
                title.size().x + 12.0
            }
        })
        .fold(32.0, f32::max);
    let count = items.len() as f32;
    let room = ui.available_width();
    let room = if room.is_finite() {
        room.max(1.0)
    } else {
        natural * count
    };
    let (width, cell, leading) = if inline && !vertical {
        // Like CSS inline-flex, the spacer divides the intrinsic strip width
        // with the steps. Each real cell keeps the icon and wrapper's 32-point minimum.
        let width = room.min(natural * count).max(32.0 * count);
        let weight = if options.offset.is_finite() {
            options.offset.max(0.0)
        } else {
            0.0
        };
        let cell = (width / (count + weight)).max(32.0);
        (width, cell, (width - cell * count).max(0.0))
    } else if vertical {
        let width = if inline { room.min(natural) } else { room };
        (width, width, 0.0)
    } else {
        (room, room / count, 0.0)
    };
    let subtitles: Vec<_> = if inline && !vertical {
        let subtitle_width = (cell - 12.0).max(1.0);
        items
            .iter()
            .map(|item| {
                item.subtitle.map(|label| {
                    let mut job = egui::text::LayoutJob::simple(
                        label.to_owned(),
                        detail_font.clone(),
                        theme.muted,
                        subtitle_width,
                    );
                    job.halign = egui::Align::Center;
                    job.sections[0].format.line_height = Some(20.0);
                    ui.fonts_mut(|fonts| fonts.layout_job(job))
                })
            })
            .collect()
    } else {
        subtitles
    };
    let descriptions: Vec<_> = items
        .iter()
        .map(|item| {
            (!inline)
                .then_some(item.content)
                .flatten()
                .filter(|text| !text.is_empty())
                .map(|text| {
                    step_content(
                        ui,
                        text,
                        detail_font.clone(),
                        theme.secondary_text(),
                        (cell - if vertical { 26.0 } else { 8.0 }).max(1.0),
                        options.content_italic,
                    )
                })
        })
        .collect();
    let row = |index: usize| {
        let description = descriptions[index].as_ref().map_or(0.0, |text| {
            (22.0 * text.rows.len() as f32).max(text.size().y)
        });
        let subtitle = subtitles[index].as_ref().map_or(0.0, |text| text.size().y);
        if inline && vertical {
            48.0
        } else if inline {
            45.0 + subtitles[index]
                .as_ref()
                .map_or(0.0, |text| 20.0 * text.rows.len() as f32)
        } else if vertical {
            (titles[index].size().y.max(subtitle) + description + 12.0).max(48.0)
        } else {
            text_offset + titles[index].size().y + subtitle + description
        }
    };
    let height = if vertical {
        (0..items.len()).map(row).sum()
    } else {
        (0..items.len()).map(row).fold(0.0, f32::max)
    };
    let (id, rect) = ui.allocate_space(vec2(width, height));
    let painter = ui.painter().with_clip_rect(rect);
    let mut origin = rect.min + vec2(leading, 0.0);
    let mut responses = Vec::new();
    let mut next = None;
    for (index, (item, title)) in items.iter().zip(&titles).enumerate() {
        let absolute = options.initial.saturating_add(index);
        let number = step_number(mapped, index, absolute);
        let status = item.status(absolute, current, options.status);
        let active = absolute == current;
        let enabled = options.clickable && !item.disabled && ui.is_enabled();
        let height = if vertical { row(index) } else { height };
        let item_rect = Rect::from_min_size(origin, vec2(cell, height));
        let mut response = ui.interact(
            item_rect,
            step_id(id, mapped, index),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let hovered = response.hovered();
        if inline && enabled && hovered {
            let hover_height = if vertical { 33.0 } else { height };
            painter.rect_filled(
                Rect::from_min_size(item_rect.min, vec2(cell, hover_height))
                    .shrink2(vec2(2.0, 0.0)),
                metrics.radius(Size::Small),
                theme.hover_fill,
            );
        }
        let center = if inline && vertical {
            origin + vec2(11.0, 21.0)
        } else if vertical {
            origin + vec2(5.0, title.size().y * 0.5)
        } else {
            pos2(
                item_rect.center().x,
                item_rect.top()
                    + if numbered {
                        diameter * 0.5 + marker_top
                    } else if inline {
                        14.0
                    } else {
                        5.0
                    },
            )
        };
        let radius: f32 = if inline {
            3.0
        } else if active {
            5.0
        } else {
            4.0
        };
        let dot = step_rail_color(theme, status);
        if let Some(next_item) = items.get(index + 1) {
            let next_status = next_item.status(absolute.saturating_add(1), current, options.status);
            let stroke = Stroke::new(
                if inline || numbered { 1.0 } else { 2.0 },
                step_rail_color(theme, next_status),
            );
            if inline && vertical {
                painter.vline(
                    origin.x + 5.5,
                    (origin.y + 30.0)..=(origin.y + 51.0),
                    stroke,
                );
            } else if vertical {
                let bottom = item_rect.bottom() + titles[index + 1].size().y * 0.5 - 8.0;
                painter.vline(center.x, (center.y + 8.0)..=bottom, stroke);
            } else {
                let gap = if numbered {
                    diameter * 0.5 + 4.0
                } else if inline {
                    3.0
                } else {
                    9.0
                };
                let start = center.x + gap;
                let end = center.x + cell - gap;
                if end > start {
                    painter.hline(start..=end, center.y, stroke);
                }
            }
        }
        let colors = StepColors::new(
            theme,
            status,
            active,
            enabled && !active && hovered,
            options.variant,
        );
        let marker = StepMarker {
            center,
            diameter: if numbered { diameter } else { radius * 2.0 },
            status,
            item: *item,
            number,
            display_index: index,
            active,
            kind: options.kind,
        };
        render_step_marker(ui, &response, marker, icon_render, || {
            if numbered {
                draw_numbered_marker(
                    ui,
                    &response,
                    marker,
                    colors,
                    progress,
                    options.marker_radius_ratio,
                );
                return;
            }
            if options.variant == StepsVariant::Outlined {
                painter.circle_stroke(center, (radius - 1.0).max(1.0_f32), Stroke::new(2.0, dot));
            } else {
                painter.circle_filled(center, radius, dot);
            }
            if let Some(icon) = item.icon {
                icon.paint_centered(ui, center, 12.0, dot);
            }
        });
        let text_left = if inline && vertical {
            origin.x + 30.0
        } else if vertical {
            origin.x + 26.0
        } else {
            item_rect.center().x - title.size().x * 0.5
        };
        let text_top = if inline {
            origin.y
                + if vertical { 11.0 } else { text_offset }
                + ((20.0 - title.size().y) * 0.5).max(0.0)
        } else if vertical {
            origin.y
        } else {
            origin.y + text_offset
        };
        let item_painter = painter.with_clip_rect(item_rect);
        item_painter.galley_with_override_text_color(
            pos2(text_left, text_top),
            title.clone(),
            if inline && !hovered {
                theme.secondary_text()
            } else {
                colors.title
            },
        );
        let mut detail_top = text_top + title.size().y;
        if let Some(subtitle) = &subtitles[index] {
            let (x, top) = if inline && !vertical {
                (item_rect.center().x, origin.y + text_offset + 20.0)
            } else if vertical {
                (text_left + title.size().x + 8.0, text_top)
            } else {
                (item_rect.center().x - subtitle.size().x * 0.5, detail_top)
            };
            item_painter.galley_with_override_text_color(
                pos2(x, top),
                subtitle.clone(),
                if inline { theme.muted } else { colors.subtitle },
            );
            detail_top = detail_top.max(top + subtitle.size().y);
        }
        if let Some(description) = &descriptions[index] {
            let x = if vertical {
                text_left
            } else {
                item_rect.center().x - description.size().x * 0.5
            };
            item_painter.galley_with_override_text_color(
                pos2(x, detail_top),
                description.clone(),
                colors.content,
            );
        }
        describe_step(ui, &response, *item, number, active, enabled);
        if inline && let Some(content) = item.content.filter(|text| !text.is_empty()) {
            response = crate::tooltip(response, content);
        }
        if enabled {
            if !active {
                response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            if (!inline || inline_step_keyboard_focus(ui, &response)) && response.has_focus() {
                crate::theme::focus_ring(ui, item_rect.shrink(2.0), metrics.radius(Size::Small));
            }
            if response.clicked() && !active {
                next = Some(absolute);
            }
            responses.push(response);
        }
        if vertical {
            origin.y += height;
        } else {
            origin.x += cell;
        }
    }
    move_navigation_focus(ui, &responses, vertical);
    next
}

/// Distinguish keyboard and pointer focus. Example: a pointer click has no focus outline.
fn inline_step_keyboard_focus(ui: &Ui, response: &Response) -> bool {
    let id = response.id.with("step-keyboard-focus");
    let down = response.is_pointer_button_down_on();
    let clicked = response.clicked_by(egui::PointerButton::Primary);
    let gained = response.gained_focus();
    ui.data_mut(|data| {
        if gained || clicked || down {
            let keyboard = !clicked && !down;
            data.insert_temp(id, keyboard);
            keyboard
        } else {
            data.get_temp::<bool>(id).unwrap_or_default()
        }
    })
}

/// Draw equal-width panel or navigation steps. Example: the active navigation cell has a blue underline.
fn panel_steps(
    ui: &mut Ui,
    items: &[StepItem<'_>],
    current: usize,
    options: StepsOptions,
    mapped: Option<(&[Option<usize>], usize)>,
    icon_render: &mut Option<&mut StepIconRenderer<'_>>,
) -> Option<usize> {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let panel = options.kind == StepsType::Panel;
    let vertical = !panel
        && (options.orientation == StepsOrientation::Vertical
            || options.responsive && ui.ctx().content_rect().width() < 532.0);
    let small = options.size == Size::Small;
    let padding = if panel && small { 8.0 } else { 12.0 };
    let diameter = if small {
        24.0
    } else {
        metrics.height(Size::Middle)
    };
    let title_font = metrics.font(if small { Size::Middle } else { Size::Large });
    let detail_font = metrics.font(Size::Middle);
    let title_height = if panel {
        title_font.size * (24.0 / 16.0)
    } else {
        diameter
    };
    let width = ui
        .available_width()
        .min(ui.ctx().content_rect().width())
        .max(1.0);
    let cell_width = if vertical {
        width
    } else {
        width / items.len() as f32
    };
    let arrow_width = ((2.0 * padding + diameter + title_height) * std::f32::consts::FRAC_1_SQRT_2)
        .min(cell_width * 0.45);
    // CSS flex distributes the remaining width equally after accounting for
    // the padding applied to every panel after the first.
    let panel_base_width = cell_width - arrow_width * (1.0 - 1.0 / items.len() as f32);
    let item_width = |index: usize| {
        if panel {
            panel_base_width + if index == 0 { 0.0 } else { arrow_width }
        } else {
            cell_width
        }
    };
    let progress = options
        .percent
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0.0, 100.0));
    let headings: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let edge = if panel && index > 0 { arrow_width } else { 0.0 };
            let icon = if panel && icon_render.is_none() {
                0.0
            } else {
                diameter + 8.0
            };
            let budget = (item_width(index) - edge - icon - 2.0 * padding).max(1.0);
            let title =
                ui.painter()
                    .layout_no_wrap(item.title.to_owned(), title_font.clone(), theme.text);
            let subtitle = item.subtitle.map(|text| {
                ui.painter().layout_no_wrap(
                    text.to_owned(),
                    detail_font.clone(),
                    theme.secondary_text(),
                )
            });
            let content = item.content.filter(|text| !text.is_empty()).map(|text| {
                step_content(
                    ui,
                    text,
                    detail_font.clone(),
                    theme.secondary_text(),
                    budget,
                    options.content_italic,
                )
            });
            StepHeading {
                title,
                subtitle,
                content,
                budget,
            }
        })
        .collect();
    let row_height =
        |index: usize| (2.0 * padding + title_height + headings[index].content_height()).max(1.0);
    let height = if vertical {
        (0..items.len()).map(row_height).sum()
    } else {
        (0..items.len()).map(row_height).fold(0.0, f32::max)
    };
    let (id, group) = ui.allocate_space(vec2(width, height));
    let painter = ui.painter().with_clip_rect(group);
    let mut panel_arrows = Vec::new();
    let mut origin = group.min;
    let mut responses = Vec::new();
    let mut next = None;
    for (index, (item, heading)) in items.iter().zip(&headings).enumerate() {
        let absolute = options.initial.saturating_add(index);
        let number = step_number(mapped, index, absolute);
        let last = index + 1 == items.len();
        let status = item.status(absolute, current, options.status);
        let active = absolute == current;
        let enabled = options.clickable && !item.disabled && ui.is_enabled();
        let bounds = Rect::from_min_size(
            origin,
            vec2(
                item_width(index),
                if vertical { row_height(index) } else { height },
            ),
        );
        let response = ui.interact(
            bounds,
            step_id(id, mapped, index),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let colors = StepColors::new(
            theme,
            status,
            panel && active,
            enabled && response.hovered() && !active,
            options.variant,
        );
        let mut text_left = origin.x + padding;
        if panel {
            let chevron = if last { 0.0 } else { arrow_width };
            // Later panels own the back of their cell; reserve space for the
            // previous panel's arrow to keep it clear of the following title.
            let left_inset = if index == 0 { 0.0 } else { arrow_width + 2.0 };
            let corners = egui::CornerRadius {
                nw: if index == 0 {
                    metrics.radius(Size::Middle).nw
                } else {
                    0
                },
                sw: if index == 0 {
                    metrics.radius(Size::Middle).sw
                } else {
                    0
                },
                ne: if last {
                    metrics.radius(Size::Middle).ne
                } else {
                    0
                },
                se: if last {
                    metrics.radius(Size::Middle).se
                } else {
                    0
                },
            };
            painter.rect(
                bounds,
                corners,
                colors.fill,
                Stroke::NONE,
                egui::StrokeKind::Inside,
            );
            paint_panel_border(&painter, bounds, corners, colors.border);
            if !last {
                let arrow = vec![
                    bounds.right_top(),
                    bounds.right_center() + vec2(chevron, 0.0),
                    bounds.right_bottom(),
                ];
                panel_arrows.push((arrow, colors.fill, colors.border));
            }
            text_left += left_inset;
            if icon_render.is_some() {
                let marker = StepMarker {
                    center: pos2(
                        text_left + diameter * 0.5,
                        origin.y + padding + title_height * 0.5,
                    ),
                    diameter,
                    status,
                    item: *item,
                    number,
                    display_index: index,
                    active,
                    kind: options.kind,
                };
                render_step_marker(ui, &response, marker, icon_render, || {});
                text_left += diameter + 8.0;
            }
        } else {
            let content_width = heading.width().min(heading.budget);
            let row_left =
                origin.x + ((cell_width - (diameter + 8.0 + content_width)) * 0.5).max(0.0);
            let center = pos2(
                row_left + diameter * 0.5,
                origin.y + padding + diameter * 0.5,
            );
            let marker = StepMarker {
                center,
                diameter,
                status,
                item: *item,
                number,
                display_index: index,
                active,
                kind: options.kind,
            };
            render_step_marker(ui, &response, marker, icon_render, || {
                draw_numbered_marker(
                    ui,
                    &response,
                    marker,
                    colors,
                    progress,
                    options.marker_radius_ratio,
                )
            });
            text_left = row_left + diameter + 8.0;
            if active && vertical {
                painter.vline(
                    bounds.right() - 1.0,
                    bounds.y_range(),
                    Stroke::new(2.0, theme.primary.normal),
                );
            } else if active {
                painter.hline(
                    bounds.x_range(),
                    bounds.bottom() - 1.0,
                    Stroke::new(2.0, theme.primary.normal),
                );
            }
            if !last
                && let Some(chevron) =
                    OfficialIcon::find(if vertical { "down" } else { "right" }, IconStyle::Outlined)
            {
                let center = if vertical {
                    bounds.center_bottom()
                } else {
                    bounds.right_center()
                };
                chevron.paint_centered(ui, center, 14.0, theme.muted);
            }
        }
        let title_center = origin.y + padding + title_height * 0.5;
        let text = painter.with_clip_rect(bounds);
        // Filled active panels set all text to the marker's contrasting color.
        let main = if panel && active {
            colors.glyph
        } else {
            colors.title
        };
        let detail = if panel && active {
            colors.glyph
        } else {
            colors.content
        };
        text.galley_with_override_text_color(
            pos2(text_left, title_center - heading.title.size().y * 0.5),
            heading.title.clone(),
            main,
        );
        if let Some(subtitle) = &heading.subtitle {
            text.galley_with_override_text_color(
                pos2(
                    text_left + heading.title.size().x + 8.0,
                    title_center - subtitle.size().y * 0.5,
                ),
                subtitle.clone(),
                if panel && active {
                    colors.glyph
                } else {
                    colors.subtitle
                },
            );
        }
        if let Some(content) = &heading.content {
            text.galley_with_override_text_color(
                pos2(text_left, origin.y + padding + title_height),
                content.clone(),
                detail,
            );
        }
        describe_step(ui, &response, *item, number, active, enabled);
        if enabled {
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.has_focus() {
                crate::theme::focus_ring(ui, bounds.shrink(2.0), metrics.radius(Size::Small));
            }
            if response.clicked() && !active {
                next = Some(absolute);
            }
            responses.push(response);
        }
        if vertical {
            origin.y += bounds.height();
        } else {
            origin.x += bounds.width();
        }
    }
    // A panel's arrow occupies space in the following cell. Paint it after
    // that cell's background so it stays visible and keeps its own color.
    for (arrow, fill, border) in panel_arrows {
        painter.add(egui::Shape::convex_polygon(
            arrow.clone(),
            fill,
            Stroke::NONE,
        ));
        if border != Color32::TRANSPARENT {
            painter.add(egui::Shape::line(arrow, Stroke::new(2.0, border)));
        }
    }
    move_navigation_focus(ui, &responses, vertical);
    next
}

/// Stroke the top, bottom and rounded outer edges of a contiguous panel. Interior joins are painted by the arrow.
fn paint_panel_border(
    painter: &egui::Painter,
    rect: Rect,
    corners: egui::CornerRadius,
    color: Color32,
) {
    if color == Color32::TRANSPARENT {
        return;
    }
    let rect = rect.shrink2(vec2(0.0, 1.0));
    let stroke = Stroke::new(2.0, color);
    let left = f32::from(corners.nw);
    let right = f32::from(corners.ne);
    painter.hline(
        (rect.left() + left)..=(rect.right() - right),
        rect.top(),
        stroke,
    );
    painter.hline(
        (rect.left() + left)..=(rect.right() - right),
        rect.bottom(),
        stroke,
    );
    for (x, radius, direction) in [
        (rect.left() + 1.0, left, 1.0),
        (rect.right() - 1.0, right, -1.0),
    ] {
        if radius <= 0.0 {
            continue;
        }
        let radius = radius.min(rect.height() * 0.5).min(rect.width() * 0.5);
        let mut edge = Vec::with_capacity(10);
        for index in 0..5 {
            let angle = std::f32::consts::FRAC_PI_2 * index as f32 / 4.0;
            edge.push(pos2(
                x + direction * radius * (1.0 - angle.sin()),
                rect.top() + radius * (1.0 - angle.cos()),
            ));
        }
        for index in (0..5).rev() {
            let angle = std::f32::consts::FRAC_PI_2 * index as f32 / 4.0;
            edge.push(pos2(
                x + direction * radius * (1.0 - angle.sin()),
                rect.bottom() - radius * (1.0 - angle.cos()),
            ));
        }
        painter.add(egui::Shape::line(edge, stroke));
    }
}

/// Use the next dot's status for its incoming rail. Example: a waiting dot follows a neutral rail.
fn step_rail_color(theme: Theme, status: StepStatus) -> Color32 {
    match status {
        StepStatus::Wait => theme.muted,
        StepStatus::Error => theme.error.normal,
        StepStatus::Finish | StepStatus::Process => theme.primary.normal,
    }
}

/// A measured title and optional detail lines.
struct StepHeading {
    /// Main title galley.
    title: Arc<Galley>,
    /// Optional heading suffix galley.
    subtitle: Option<Arc<Galley>>,
    /// Measured description, possibly wrapped.
    content: Option<Arc<Galley>>,
    /// Available width after accounting for the other horizontal items.
    budget: f32,
}

impl StepHeading {
    /// Measure the widest text row. Example: a subtitle adds an eight-point gutter to the title.
    fn width(&self) -> f32 {
        let title = self.title.size().x
            + self
                .subtitle
                .as_ref()
                .map_or(0.0, |text| text.size().x + 8.0);
        title.max(self.content.as_ref().map_or(0.0, |text| text.size().x))
    }

    /// Height of the title's wrapped lines after the first, which stands beside the marker. Example:
    /// one line -> 0; two -> one line height.
    fn more_lines(&self) -> f32 {
        let first = self.title.rows.first().map_or(0.0, |row| row.size.y);
        self.title.size().y - first
    }

    /// Measure what stands below the title's first line, a description with Ant Design line spacing.
    /// Example: one line of description occupies 22 points.
    fn content_height(&self) -> f32 {
        let content = self.content.as_ref().map_or(0.0, |content| {
            (content.rows.len() as f32 * 22.0).max(content.size().y)
        });
        content + self.more_lines()
    }
}

/// Colors of the icon, title and description for the displayed status.
#[derive(Clone, Copy)]
struct StepColors {
    /// Filled circle background.
    fill: Color32,
    /// Border for the outlined marker.
    border: Color32,
    /// Default icon or number foreground.
    glyph: Color32,
    /// Foreground for a supplied icon.
    custom_icon: Color32,
    /// Main heading color.
    title: Color32,
    /// Supplemental heading color.
    subtitle: Color32,
    /// Detail line color.
    content: Color32,
}

impl StepColors {
    /// Resolve status colors from the theme. Example: Error uses the error accent for title and content.
    fn new(
        theme: Theme,
        status: StepStatus,
        active: bool,
        hovering: bool,
        variant: StepsVariant,
    ) -> Self {
        let accent = if status == StepStatus::Error {
            theme.error
        } else {
            theme.primary
        };
        let described = theme.secondary_text();
        let waiting = status == StepStatus::Wait;
        let error = status == StepStatus::Error;
        let mut colors = Self {
            fill: if active {
                accent.normal
            } else if hovering {
                accent.background_hover
            } else if waiting {
                theme.hover_fill
            } else {
                accent.background
            },
            border: Color32::TRANSPARENT,
            glyph: if active {
                theme.on_accent
            } else if waiting && !hovering {
                theme.text.gamma_multiply(0.73)
            } else {
                accent.normal
            },
            custom_icon: if waiting { theme.muted } else { accent.normal },
            title: if hovering {
                accent.hover
            } else if error {
                accent.normal
            } else if waiting {
                described
            } else {
                theme.text
            },
            subtitle: if error { accent.normal } else { described },
            content: if hovering {
                accent.hover
            } else if error {
                accent.normal
            } else if active {
                theme.text
            } else {
                described
            },
        };
        if variant == StepsVariant::Outlined {
            let color = if hovering {
                accent.hover
            } else if waiting {
                theme.muted
            } else {
                accent.normal
            };
            colors.border = color;
            colors.glyph = color;
            colors.fill = if active && waiting {
                theme.disabled_fill
            } else if active {
                accent.background
            } else {
                theme.surface
            };
        }
        colors
    }
}

/// Geometry and item data shared by each rendered marker.
#[derive(Clone, Copy)]
struct StepMarker<'a> {
    /// Center of the visible glyph or dot.
    center: Pos2,
    /// Side length of the default marker's bounds.
    diameter: f32,
    /// Effective visual state.
    status: StepStatus,
    /// Data for the displayed step.
    item: StepItem<'a>,
    /// One-based original numbering. Hidden runs have no number.
    number: Option<usize>,
    /// Position in the visible sequence.
    display_index: usize,
    /// Whether this is the current step.
    active: bool,
    /// Presentation of the sequence.
    kind: StepsType,
}

/// Paint a custom or default marker. Example: a callback can keep the dot and add a halo.
fn render_step_marker(
    ui: &Ui,
    step: &Response,
    marker: StepMarker<'_>,
    render: &mut Option<&mut StepIconRenderer<'_>>,
    default: impl Fn(),
) {
    if let Some(render) = render {
        let rect = Rect::from_center_size(marker.center, egui::Vec2::splat(marker.diameter));
        // The marker exposes hover without competing with the item's click target.
        let response = ui.interact(rect, step.id.with("icon render"), Sense::hover());
        render(
            ui,
            &default,
            StepIconRenderInfo {
                index: marker
                    .number
                    .map_or(marker.display_index, |number| number - 1),
                active: marker.active,
                item: StepItem {
                    status: Some(marker.status),
                    ..marker.item
                },
                status: marker.status,
                kind: marker.kind,
                marker: &response,
                step,
            },
        );
    } else {
        default();
    }
}

/// Paint the default numbered marker and its optional progress ring. Example: a working step shows 65%.
fn draw_numbered_marker(
    ui: &Ui,
    step: &Response,
    marker: StepMarker<'_>,
    colors: StepColors,
    progress: Option<f32>,
    radius_ratio: Option<f32>,
) {
    if marker.status == StepStatus::Process
        && marker.item.icon.is_none()
        && let Some(percent) = progress
    {
        draw_progress_ring(
            ui,
            step.id.with("progress"),
            marker.center,
            marker.diameter,
            percent,
        );
    }
    draw_icon(
        ui,
        marker.center,
        marker.diameter,
        marker.number.unwrap_or(0),
        marker.item,
        marker.status,
        colors,
        radius_ratio,
    );
}

/// Draw a number, check, close or custom glyph. Example: a completed step uses a checkmark.
fn draw_icon(
    ui: &Ui,
    center: Pos2,
    diameter: f32,
    number: usize,
    item: StepItem<'_>,
    status: StepStatus,
    colors: StepColors,
    radius_ratio: Option<f32>,
) {
    if let Some(icon) = item.icon {
        icon.paint_centered(ui, center, 24.0, colors.custom_icon);
        return;
    }
    if let Some(ratio) = radius_ratio.filter(|value| value.is_finite()) {
        ui.painter().rect(
            Rect::from_center_size(center, vec2(diameter, diameter)),
            (diameter * ratio.clamp(0.0, 0.5)).round() as u8,
            colors.fill,
            Stroke::new(1.0, colors.border),
            egui::StrokeKind::Inside,
        );
    } else {
        ui.painter()
            .circle_filled(center, diameter * 0.5, colors.fill);
        if colors.border != Color32::TRANSPARENT {
            ui.painter().circle_stroke(
                center,
                diameter * 0.5 - 0.5,
                Stroke::new(1.0, colors.border),
            );
        }
    }
    let name = match status {
        StepStatus::Finish => Some("check"),
        StepStatus::Error => Some("close"),
        _ => None,
    };
    if let Some(icon) = name.and_then(|name| OfficialIcon::find(name, IconStyle::Outlined)) {
        icon.paint_centered(ui, center, 14.0, colors.glyph);
    } else {
        ui.painter().text(
            center,
            Align2::CENTER_CENTER,
            number,
            ThemeMetrics::current(ui).font(Size::Middle),
            colors.glyph,
        );
    }
}

/// Shape a description and apply the wrapping width. Example: italic text uses the step's normal detail font.
fn step_content(
    ui: &mut Ui,
    text: &str,
    font: egui::FontId,
    color: Color32,
    width: f32,
    italic: bool,
) -> Arc<Galley> {
    if !italic {
        return if width.is_infinite() {
            ui.painter().layout_no_wrap(text.to_owned(), font, color)
        } else {
            ui.painter().layout(text.to_owned(), font, color, width)
        };
    }
    let mut format = egui::text::TextFormat::simple(font, color);
    format.italics = true;
    let mut job = egui::text::LayoutJob::simple_format(text.to_owned(), format);
    job.wrap.max_width = width;
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

/// Expose the visible title, current step and description to accessibility clients.
fn describe_step(
    ui: &Ui,
    response: &Response,
    item: StepItem<'_>,
    number: Option<usize>,
    active: bool,
    clickable: bool,
) {
    let role = if clickable || item.disabled {
        Role::Button
    } else {
        Role::ListItem
    };
    response.widget_info(|| {
        WidgetInfo::labeled(
            role,
            ui.is_enabled() && !item.disabled,
            number.map_or_else(
                || "Hidden steps".to_owned(),
                |number| format!("{number}. {}", item.title),
            ),
        )
    });
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_selected(active);
        if let Some(content) = item.content {
            node.set_description(content);
        }
    });
}
