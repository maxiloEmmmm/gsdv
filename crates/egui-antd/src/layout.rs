use crate::{IconColors, IconStyle, OfficialIcon, Theme, ThemeMetrics, overlays::css_bezier};
use egui::{
    Align, Align2, Area, Context, Id, InnerResponse, Layout, Rect, Response, Sense, Stroke, Ui,
    UiBuilder, vec2,
};

mod compact;
mod flex_items;
mod floating;
mod grid_rows;
mod masonry_options;
mod space_style;
mod splitter_events;
mod splitter_sizes;
pub(crate) use compact::CompactItem;
pub use compact::{
    SpaceAddonOptions, SpaceCompactOptions, space_addon, space_addon_with, space_compact,
};
pub use flex_items::*;
pub use floating::*;
pub use grid_rows::*;
pub use masonry_options::*;
pub use space_style::{SpacePartStyle, SpaceStyles};
use splitter_events::extent_sizes;
pub use splitter_events::*;
pub use splitter_sizes::*;

/// Pin content to a viewport corner. Example: `affix(ctx, id, Align2::RIGHT_BOTTOM, |ui| typography(ui, TextKind::Body, "Help"))`.
pub fn affix<R>(
    ctx: &Context,
    id: Id,
    corner: Align2,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let x = if corner.x() == Align::Max {
        -16.0
    } else {
        16.0
    };
    let y = if corner.y() == Align::Max {
        -16.0
    } else {
        16.0
    };
    let area = Area::new(id)
        .order(egui::Order::Foreground)
        .movable(false)
        .anchor(corner, vec2(x, y));
    let layer = area.layer();
    crate::stacking::register(ctx, layer, None, crate::stacking::PopupType::Affix);
    area.show(ctx, |ui| {
        crate::stacking::scoped_parent(ctx, layer, || content(ui))
    })
}

/// Threshold and viewport for an Affix inside a scroll container.
#[derive(Clone, Copy, Debug)]
pub struct AffixOptions {
    /// Visible region of the scroll target. Uses the viewport when omitted.
    pub target: Option<Rect>,
    /// Distance from the top at which the control becomes fixed.
    pub offset_top: Option<f32>,
    /// Distance from the bottom at which the control becomes fixed.
    pub offset_bottom: Option<f32>,
}

impl Default for AffixOptions {
    /// Stick at the top of the viewport. Example: the resting offset is zero.
    fn default() -> Self {
        Self {
            target: None,
            offset_top: Some(0.0),
            offset_bottom: None,
        }
    }
}

/// Result of drawing a sticky control in a scroll container.
pub struct AffixOutput<R> {
    /// Result from the same content closure whether the control is sticky or inline.
    pub inner: R,
    /// Whether the control currently sticks to the target.
    pub affixed: bool,
    /// Whether the sticky state changed in this frame.
    pub changed: bool,
}

/// Place content in layout, then pin it when the scroll threshold is reached.
/// Example: a 32-point button becomes sticky below a 12-point top inset.
pub fn affix_in_scroll<R>(
    ui: &mut Ui,
    id: Id,
    size: egui::Vec2,
    options: AffixOptions,
    content: impl FnOnce(&mut Ui) -> R,
) -> AffixOutput<R> {
    let (_, slot) = ui.allocate_space(size.max(egui::Vec2::ZERO));
    let target = options.target.unwrap_or_else(|| ui.ctx().content_rect());
    let top = options
        .offset_top
        .filter(|offset| offset.is_finite())
        .map(|offset| target.top() + offset);
    let bottom = options
        .offset_bottom
        .filter(|offset| offset.is_finite())
        .map(|offset| target.bottom() - offset);
    let sticky_top = top.filter(|top| slot.top() < *top).or_else(|| {
        bottom
            .filter(|bottom| slot.bottom() > *bottom)
            .map(|bottom| bottom - slot.height())
    });
    let affixed = sticky_top.is_some();
    let key = id.with("affix status");
    let changed = ui.data_mut(|data| {
        let previous = data.get_temp::<bool>(key).unwrap_or(false);
        data.insert_temp(key, affixed);
        previous != affixed
    });
    let inner = if let Some(y) = sticky_top {
        let ctx = ui.ctx();
        let area = Area::new(id.with("affix overlay"))
            .order(egui::Order::Foreground)
            .movable(false)
            .fade_in(false)
            .constrain(false)
            .default_size(slot.size())
            .fixed_pos(egui::pos2(slot.left(), y));
        let layer = area.layer();
        crate::stacking::register(
            ctx,
            layer,
            Some(ui.layer_id()),
            crate::stacking::PopupType::Affix,
        );
        area.show(ctx, |ui| {
            crate::stacking::scoped_parent(ctx, layer, || {
                ui.set_clip_rect(ui.clip_rect().intersect(target));
                let rect = Rect::from_min_size(ui.max_rect().min, slot.size());
                let mut child = ui.new_child(UiBuilder::new().scope_id(id).max_rect(rect));
                child.set_clip_rect(child.clip_rect().intersect(rect));
                content(&mut child)
            })
        })
        .inner
    } else {
        let mut child = ui.new_child(UiBuilder::new().scope_id(id).max_rect(slot));
        child.set_clip_rect(child.clip_rect().intersect(slot));
        content(&mut child)
    };
    AffixOutput {
        inner,
        affixed,
        changed,
    }
}

/// Draw a viewport-anchored action. Example: `float_button(ctx, id, "Help").clicked()`.
pub fn float_button(ctx: &Context, id: Id, label: &str) -> Response {
    float_button_with(
        ctx,
        id,
        label,
        FloatButtonOptions {
            icon: OfficialIcon::find("file-text", IconStyle::Outlined),
            tooltip: Some(label),
            primary: true,
            ..Default::default()
        },
    )
}

/// Draw a horizontal rule with an optional centered title. Example: `divider(ui, Some("Details"))`.
pub fn divider(ui: &mut Ui, label: Option<&str>) {
    if let Some(label) = label {
        let theme = Theme::current(ui);
        let height = 24.0;
        let galley = ui.painter().layout_no_wrap(
            label.to_owned(),
            ThemeMetrics::current(ui).font(crate::Size::Middle),
            theme.text,
        );
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let center = rect.center();
        let gap = galley.size().x * 0.5 + 12.0;
        let stroke = Stroke::new(1.0, theme.border);
        if gap < rect.width() * 0.5 {
            ui.painter()
                .hline(rect.left()..=(center.x - gap), center.y, stroke);
            ui.painter()
                .hline((center.x + gap)..=rect.right(), center.y, stroke);
        }
        ui.painter()
            .galley(center - galley.size() * 0.5, galley, theme.text);
    } else {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().hline(
            rect.x_range(),
            rect.center().y,
            Stroke::new(1.0, Theme::current(ui).border),
        );
    }
}

/// Draw an Ant Design divider with configurable line style and title position.
/// Example: `divider_with(ui, DividerOptions { title: Some("Details"), ..Default::default() })`.
pub fn divider_with(ui: &mut Ui, options: DividerOptions<'_>) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    if options.vertical {
        let height = metrics.font(crate::Size::Middle).size * 0.9;
        let (rect, response) = ui.allocate_exact_size(vec2(17.0, height), Sense::hover());
        divider_rail(
            ui,
            rect.center_top(),
            rect.center_bottom(),
            options
                .rail_color
                .unwrap_or_else(|| divider_ink(theme))
                .gamma_multiply(options.rail_opacity.clamp(0.0, 1.0)),
            options.variant,
            options.rail_width,
        );
        return response;
    }
    let title = options.title.filter(|title| !title.is_empty());
    let galley = title.map(|title| {
        let mut job = egui::text::LayoutJob::default();
        let mut format = crate::display::typography_format(ui, crate::TextKind::Body);
        if !options.plain {
            format.font_id.size = metrics.font(crate::Size::Large).size;
            format.line_height = Some(format.font_id.size * 1.5);
            format.coords.push("wght", 500.0);
        }
        format.italics = options.title_italic;
        job.append(title, 0.0, format);
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    });
    let (response, title_rect) =
        divider_horizontal(ui, options, galley.as_ref().map(|text| text.size()));
    if let (Some(galley), Some(title_rect)) = (galley, title_rect) {
        ui.painter()
            .with_clip_rect(title_rect)
            .galley(title_rect.min, galley, theme.text);
        if let Some(title) = title {
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), title)
            });
        }
    }
    response
}

/// Draw any title within its supplied content size. Example: give a small button its width and 24-point height.
/// The horizontal rails add their own padding. A vertical divider returns no title output.
pub fn divider_with_title<R>(
    ui: &mut Ui,
    options: DividerOptions<'_>,
    title_size: egui::Vec2,
    draw: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<Option<R>> {
    if options.vertical {
        return InnerResponse::new(None, divider_with(ui, options));
    }
    let (response, title_rect) = divider_horizontal(ui, options, Some(title_size));
    let inner = title_rect.map(|rect| {
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(response.id.with("title"))
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(child.clip_rect().intersect(rect));
        draw(&mut child)
    });
    InnerResponse::new(inner, response)
}

/// Paint the divider rails and place the title. Example: a start offset replaces the start rail.
fn divider_horizontal(
    ui: &mut Ui,
    options: DividerOptions<'_>,
    title_size: Option<egui::Vec2>,
) -> (Response, Option<Rect>) {
    let ink = options
        .rail_color
        .unwrap_or_else(|| divider_ink(Theme::current(ui)))
        .gamma_multiply(options.rail_opacity.clamp(0.0, 1.0));
    let finite = |size: f32| if size.is_finite() { size.max(0.0) } else { 0.0 };
    let available = ui.available_width().max(0.0);
    let title_size = title_size.map(|size| vec2(finite(size.x), finite(size.y)));
    let edge = match options.size {
        crate::Size::Small => 8.0,
        crate::Size::Middle => 16.0,
        crate::Size::Large if title_size.is_some() => 16.0,
        crate::Size::Large => 24.0,
    };
    let height = title_size.map_or(1.0, |size| size.y);
    let (rect, response) =
        ui.allocate_exact_size(vec2(available, height + edge * 2.0), Sense::hover());
    let y = rect.center().y;
    let left = rect.left_center();
    let right = rect.right_center();
    let title_rect = if let Some(title_size) = title_size {
        let width = title_size.x.min(rect.width());
        let font = if options.plain {
            crate::Size::Middle
        } else {
            crate::Size::Large
        };
        let padding = ThemeMetrics::current(ui).font(font).size;
        let rail = (rect.width() - width - padding * 2.0).max(0.0);
        let margin = options.edge_margin.filter(|margin| margin.is_finite());
        let start = match (options.placement, margin) {
            (Align::Min, Some(margin)) => rect.left() + margin.max(0.0),
            (Align::Max, Some(margin)) => rect.right() - margin.max(0.0) - width,
            (Align::Min, None) => rect.left() + rail * 0.05 + padding,
            (Align::Center, _) => rect.center().x - width * 0.5,
            (Align::Max, None) => rect.right() - rail * 0.05 - padding - width,
        }
        .clamp(rect.left(), (rect.right() - width).max(rect.left()));
        if options.placement != Align::Min || margin.is_none() {
            divider_rail(
                ui,
                left,
                egui::pos2(start - padding, y),
                ink,
                options.variant,
                options.rail_width,
            );
        }
        if options.placement != Align::Max || margin.is_none() {
            divider_rail(
                ui,
                egui::pos2(start + width + padding, y),
                right,
                ink,
                options.variant,
                options.rail_width,
            );
        }
        Some(Rect::from_min_size(
            egui::pos2(start, y - height * 0.5),
            vec2(width, title_size.y),
        ))
    } else {
        divider_rail(ui, left, right, ink, options.variant, options.rail_width);
        None
    };
    (response, title_rect)
}

/// Resolve the translucent split color. Example: black at six percent opacity on a light surface.
fn divider_ink(theme: Theme) -> egui::Color32 {
    if theme.is_dark() {
        egui::Color32::from_white_alpha(23)
    } else {
        egui::Color32::from_black_alpha(15)
    }
}

/// Select an Ant Design Divider stroke pattern.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DividerVariant {
    /// Continuous border.
    #[default]
    Solid,
    /// Repeating short dashes.
    Dashed,
    /// Alternating points and gaps.
    Dotted,
}

/// Presentation options for a Divider.
#[derive(Clone, Copy, Debug)]
pub struct DividerOptions<'a> {
    /// Title placed between the horizontal rails.
    pub title: Option<&'a str>,
    /// Whether the divider separates content on one line.
    pub vertical: bool,
    /// Title placement along the line.
    pub placement: Align,
    /// Custom title offset for edge alignment. Removes the nearest rail.
    pub edge_margin: Option<f32>,
    /// Render the title at normal body font size and weight.
    pub plain: bool,
    /// Spacing outside a horizontal divider.
    pub size: crate::Size,
    /// Border pattern.
    pub variant: DividerVariant,
    /// Override the width of the two painted rails.
    pub rail_width: f32,
    /// Optional ink shared by the horizontal and vertical stroke.
    pub rail_color: Option<egui::Color32>,
    /// Opacity multiplier for the painted rails.
    pub rail_opacity: f32,
    /// Render the title with italic glyphs.
    pub title_italic: bool,
}

impl Default for DividerOptions<'_> {
    /// Use an untitled horizontal solid divider. Example: `DividerOptions::default()`.
    fn default() -> Self {
        Self {
            title: None,
            vertical: false,
            placement: Align::Center,
            edge_margin: None,
            plain: false,
            size: crate::Size::Large,
            variant: DividerVariant::Solid,
            rail_width: 1.0,
            rail_color: None,
            rail_opacity: 1.0,
            title_italic: false,
        }
    }
}

/// Paint a rail between two ordered points. Example: dashed rails leave a three-point gap.
fn divider_rail(
    ui: &Ui,
    start: egui::Pos2,
    end: egui::Pos2,
    color: egui::Color32,
    variant: DividerVariant,
    width: f32,
) {
    let distance = (end.x - start.x) + (end.y - start.y);
    if distance <= 0.0 {
        return;
    }
    let painter = ui.painter();
    let stroke = Stroke::new(width, color);
    let direction = (end - start) / distance;
    let (length, skip) = match variant {
        DividerVariant::Solid => {
            painter.line_segment([start, end], stroke);
            return;
        }
        DividerVariant::Dashed => (3.0, 3.0),
        DividerVariant::Dotted => {
            // At 1× scale the line tessellator can feather a one-point segment away entirely.
            // Draw the dots as filled disks so they stay visible with both axes and at HiDPI.
            let mut offset = width * 0.5;
            while offset < distance {
                painter.circle_filled(start + direction * offset, width * 0.5, color);
                offset += (width * 3.0).max(3.0);
            }
            return;
        }
    };
    let mut offset = 0.0;
    while offset < distance {
        painter.line_segment(
            [
                start + direction * offset,
                start + direction * (offset + length).min(distance),
            ],
            stroke,
        );
        offset += length + skip;
    }
}

/// Place content in a horizontal or vertical flex layout. Example: `flex(ui, true, false, |ui| typography(ui, TextKind::Body, "Start"))`.
pub fn flex<R>(
    ui: &mut Ui,
    horizontal: bool,
    wrap: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let layout = if horizontal {
        Layout::left_to_right(Align::Center).with_main_wrap(wrap)
    } else {
        Layout::top_down(Align::Min)
    };
    ui.with_layout(layout, content)
}

/// Main axis, wrapping and gaps for a Flex or Space container.
#[derive(Clone, Copy, Debug)]
pub struct FlexOptions {
    /// Stack items vertically.
    pub vertical: bool,
    /// Wrap items at the end of the main axis.
    pub wrap: bool,
    /// Align each item across the main axis.
    pub align: Align,
    /// Stretch items across the available cross axis.
    pub stretch: bool,
    /// Anchor the flow past its end and lay items from that edge.
    pub reverse: bool,
    /// Horizontal and vertical gaps in points.
    pub gap: egui::Vec2,
}

impl Default for FlexOptions {
    /// Use the default horizontal flow. Example: children start at the top left.
    fn default() -> Self {
        Self {
            vertical: false,
            wrap: false,
            align: Align::Min,
            stretch: false,
            reverse: false,
            gap: egui::Vec2::ZERO,
        }
    }
}

/// Lay out children with explicit axis and gaps. Example: a vertical flex uses the Y gap.
pub fn flex_with<R>(
    ui: &mut Ui,
    options: FlexOptions,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let direction = match (options.vertical, options.reverse) {
        (false, false) => egui::Direction::LeftToRight,
        (false, true) => egui::Direction::RightToLeft,
        (true, false) => egui::Direction::TopDown,
        (true, true) => egui::Direction::BottomUp,
    };
    let layout = Layout::from_main_dir_and_cross_align(direction, options.align)
        .with_main_wrap(options.wrap)
        .with_cross_justify(options.stretch);
    ui.with_layout(layout, |ui| {
        ui.spacing_mut().item_spacing = options.gap.max(egui::Vec2::ZERO);
        content(ui)
    })
}

/// Draw a Space with an optional separator between each pair of children.
/// Example: three controls invoke the separator closure twice.
pub fn space_with(
    ui: &mut Ui,
    count: usize,
    mut options: FlexOptions,
    mut separator: Option<&mut dyn FnMut(&mut Ui)>,
    mut item: impl FnMut(usize, &mut Ui),
) -> Response {
    options.wrap &= !options.vertical;
    let mut draw = |ui: &mut Ui| {
        for index in 0..count {
            if index > 0
                && let Some(separator) = separator.as_deref_mut()
            {
                separator(ui);
            }
            item(index, ui);
        }
    };
    if options.vertical {
        return flex_with(ui, options, draw).response;
    }
    let direction = if options.reverse {
        egui::Direction::RightToLeft
    } else {
        egui::Direction::LeftToRight
    };
    let layout = Layout::from_main_dir_and_cross_align(direction, options.align)
        .with_main_wrap(options.wrap)
        .with_cross_justify(options.stretch);
    // Seed a horizontal line at control height so a fresh wrapped row does
    // not inherit the whole viewport as its cross-axis extent.
    let extent = vec2(
        ui.available_width(),
        ThemeMetrics::current(ui).height(crate::Size::Middle),
    );
    ui.allocate_ui_with_layout(extent, layout, |ui| {
        ui.spacing_mut().item_spacing = options.gap.max(egui::Vec2::ZERO);
        draw(ui);
    })
    .response
}

/// Lay out evenly sized columns. Example: `grid(ui, 3, |columns| typography(&mut columns[0], TextKind::Body, "First"))`.
pub fn grid<R>(ui: &mut Ui, columns: usize, content: impl FnOnce(&mut [Ui]) -> R) -> R {
    ui.columns(columns.max(1), content)
}

/// Ant Design's viewport breakpoints, from narrowest to widest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GridBreakpoint {
    /// Width below 576 points.
    Xs,
    /// Width at least 576 points.
    Sm,
    /// Width at least 768 points.
    Md,
    /// Width at least 992 points.
    Lg,
    /// Width at least 1200 points.
    Xl,
    /// Width at least 1600 points.
    Xxl,
    /// Width at least 1920 points.
    Xxxl,
}

impl GridBreakpoint {
    /// Resolve an Ant breakpoint. Example: a 740-point viewport uses Sm.
    pub fn at_width(width: f32) -> Self {
        match width {
            width if width >= 1920.0 => Self::Xxxl,
            width if width >= 1600.0 => Self::Xxl,
            width if width >= 1200.0 => Self::Xl,
            width if width >= 992.0 => Self::Lg,
            width if width >= 768.0 => Self::Md,
            width if width >= 576.0 => Self::Sm,
            _ => Self::Xs,
        }
    }
}

/// Placement of one column in an Ant Design 24-column row.
#[derive(Clone, Copy, Debug)]
pub struct GridColumn {
    /// Number of slots occupied. A span of zero hides the column.
    pub span: u8,
    /// Empty slots preceding this column.
    pub offset: u8,
    /// Move left after layout, measured in slots.
    pub pull: u8,
    /// Move right after layout, measured in slots.
    pub push: u8,
    /// Visual ordering within the row.
    pub order: i16,
}

impl Default for GridColumn {
    /// Use the full row. Example: a column with `span: 8` occupies one third.
    fn default() -> Self {
        Self {
            span: 24,
            offset: 0,
            pull: 0,
            push: 0,
            order: 0,
        }
    }
}

/// Horizontal alignment of the columns within one Grid row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GridJustify {
    /// Align columns to the start.
    #[default]
    Start,
    /// Align columns to the end.
    End,
    /// Center the columns.
    Center,
    /// Equal gaps with flush outer edges.
    SpaceBetween,
    /// Equal gaps with half gaps at the outer edges.
    SpaceAround,
    /// Equal inner and outer gaps.
    SpaceEvenly,
}

/// Ant Grid Row geometry.
#[derive(Clone, Copy, Debug)]
pub struct GridRowOptions {
    /// Horizontal and vertical gutters in points.
    pub gutter: egui::Vec2,
    /// Horizontal alignment.
    pub justify: GridJustify,
    /// Wrap columns that exceed 24 slots.
    pub wrap: bool,
    /// Fixed height of each row. Content can align within the resulting cell.
    pub row_height: f32,
}

impl Default for GridRowOptions {
    /// Start an Ant Row with wrapping and zero gutters. Example: two span-16 cells use two rows.
    fn default() -> Self {
        Self {
            gutter: egui::Vec2::ZERO,
            justify: GridJustify::Start,
            wrap: true,
            row_height: 32.0,
        }
    }
}

/// Draw a 24-column Grid. Example: pass breakpoint-dependent columns using `GridBreakpoint::at_width`.
/// Width is allocated to each column before applying half the gutter to its content edges.
pub fn grid_row(
    ui: &mut Ui,
    columns: &[GridColumn],
    options: GridRowOptions,
    mut content: impl FnMut(usize, &mut Ui),
) -> Response {
    let mut order: Vec<_> = (0..columns.len())
        .filter(|&index| columns[index].span > 0)
        .collect();
    order.sort_by_key(|&index| columns[index].order);
    let mut rows = Vec::new();
    let mut start = 0;
    let mut slots = 0_u16;
    let occupied =
        |column: GridColumn| u16::from(column.span.min(24)) + u16::from(column.offset.min(24));
    for (position, &index) in order.iter().enumerate() {
        let width = occupied(columns[index]);
        if options.wrap && slots > 0 && slots.saturating_add(width) > 24 {
            rows.push((start..position, slots));
            start = position;
            slots = 0;
        }
        slots = slots.saturating_add(width);
    }
    if !order.is_empty() {
        rows.push((start..order.len(), slots));
    }
    let width = ui.available_width().max(0.0);
    let gutter = options.gutter.max(egui::Vec2::ZERO);
    let row_height = options.row_height.max(0.0);
    let row_stride = row_height + gutter.y;
    let height = (rows.len() as f32 * row_stride - gutter.y).max(0.0);
    let (id, rect) = ui.allocate_space(vec2(width, height));
    let unit = (width + gutter.x) / 24.0;
    for (row_index, (indices, slots)) in rows.into_iter().enumerate() {
        let spare = unit * f32::from(24_u16.saturating_sub(slots));
        let (offset, gap) = grid_justification(options.justify, spare, indices.len());
        let mut x = rect.left() + offset;
        let y = rect.top() + row_index as f32 * row_stride;
        for &index in &order[indices] {
            let column = columns[index];
            x += f32::from(column.offset.min(24)) * unit;
            let span = f32::from(column.span.min(24)) * unit;
            let shift =
                f32::from(i16::from(column.push.min(24)) - i16::from(column.pull.min(24))) * unit;
            let cell = Rect::from_min_size(
                egui::pos2(x + shift, y),
                vec2((span - gutter.x).max(0.0), row_height),
            );
            split_panel(ui, id.with(index), cell, |ui| content(index, ui));
            x += span + gap;
        }
    }
    ui.interact(rect, id, Sense::hover())
}

/// Distribute leftover row space. Example: two centered columns share the outside space.
fn grid_justification(justify: GridJustify, free: f32, columns: usize) -> (f32, f32) {
    let count = columns.max(1) as f32;
    match justify {
        GridJustify::Start => (0.0, 0.0),
        GridJustify::End => (free, 0.0),
        GridJustify::Center => (free * 0.5, 0.0),
        GridJustify::SpaceBetween => (
            0.0,
            if columns > 1 {
                free / (count - 1.0)
            } else {
                0.0
            },
        ),
        GridJustify::SpaceAround => (free / (count * 2.0), free / count),
        GridJustify::SpaceEvenly => {
            let gap = free / (count + 1.0);
            (gap, gap)
        }
    }
}

/// Draw an app header, body and footer in document order. Example: `layout(ui, |ui| typography(ui, TextKind::Body, "Header"), body, footer)`.
pub fn layout<R>(
    ui: &mut Ui,
    header: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui) -> R,
    footer: impl FnOnce(&mut Ui),
) -> R {
    crate::surface::surface(ui, header);
    let result = body(ui);
    crate::surface::surface(ui, footer);
    result
}

/// Dimensions and responsive behavior of an Ant Design Layout.Sider.
#[derive(Clone, Copy, Debug)]
pub struct LayoutSiderOptions {
    /// Width while open.
    pub width: f32,
    /// Width while collapsed. Zero displays the trigger outside the sider.
    pub collapsed_width: f32,
    /// Render an interactive collapse trigger.
    pub collapsible: bool,
    /// Place the sider at the end of the content.
    pub end: bool,
    /// Use the dark sider palette.
    pub dark: bool,
    /// Collapse when the viewport becomes narrower than this width.
    pub breakpoint: Option<f32>,
}

impl Default for LayoutSiderOptions {
    /// Use Ant's 200-point wide dark sider with an 80-point collapsed width.
    fn default() -> Self {
        Self {
            width: 200.0,
            collapsed_width: 80.0,
            collapsible: false,
            end: false,
            dark: true,
            breakpoint: None,
        }
    }
}

/// Result of arranging a Layout.Sider and its associated content.
pub struct LayoutSiderOutput {
    /// Region allocated to the two elements.
    pub response: Response,
    /// Responsive state of the viewport.
    pub broken: bool,
    /// Whether a previously registered breakpoint changed sides.
    pub breakpoint_changed: bool,
    /// Responsive notification on registration, reconfiguration or crossing.
    pub breakpoint_change: Option<bool>,
    /// The current rendered collapse state.
    pub collapsed: bool,
    /// Collapse requested this pass by a trigger or a breakpoint.
    pub collapse: Option<SiderCollapseChange>,
}

/// Why the Sider requested a new collapsed state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SiderCollapseSource {
    /// The user activated a collapse trigger.
    ClickTrigger,
    /// The configured viewport breakpoint became active or inactive.
    Responsive,
}

/// Collapse state proposed to the caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SiderCollapseChange {
    /// Whether the panel should be collapsed.
    pub collapsed: bool,
    /// The interaction that requested the state.
    pub source: SiderCollapseSource,
}

/// Geometry and paint overrides for the detached zero-width trigger.
#[derive(Clone, Copy, Debug, Default)]
pub struct SiderZeroWidthTriggerStyle {
    /// Size of the hit target in points. Example: `vec2(52.0, 32.0)`.
    pub size: Option<egui::Vec2>,
    /// Vertical offset from the top of the Sider. Defaults to the header height.
    pub top: Option<f32>,
    /// Background color before hover.
    pub background: Option<egui::Color32>,
    /// Color of the standard trigger icon.
    pub foreground: Option<egui::Color32>,
    /// Border radius of the trigger, including the corners adjacent to the panel.
    pub radius: Option<egui::CornerRadius>,
}

/// Configure Sider behavior and the trigger independently of dimensions and theme.
#[derive(Default)]
pub struct LayoutSiderBehavior<'a> {
    /// Render the supplied state and emit requests for the host to accept.
    pub collapsed: Option<bool>,
    /// Named Ant Sider breakpoint, overriding the numeric threshold in `LayoutSiderOptions`.
    pub breakpoint: Option<GridBreakpoint>,
    /// Place the Sider above the content and keep the content at the full available width.
    pub overlay: bool,
    /// Reverse the arrows and the side of the detached trigger. Defaults to the trigger's direction.
    pub reverse_arrow: Option<bool>,
    /// Standard, hidden or caller-painted trigger.
    pub trigger: SiderTrigger<'a>,
    /// Overrides applied to the zero-width trigger in both collapsed and expanded states.
    pub zero_width_trigger: SiderZeroWidthTriggerStyle,
}

/// The last width transition, measured in layout points and seconds.
#[derive(Clone, Copy)]
struct SiderTransition {
    /// Width displayed when a new target was accepted.
    from: f32,
    /// Current requested width.
    to: f32,
    /// Time of this width change.
    start: f64,
    /// Duration, shortened on reversal as in a CSS transition.
    duration: f32,
    /// Previous target to identify a reversal.
    reverse: f32,
}

impl SiderTransition {
    /// Evaluate the CSS ease timing curve. Example: a resting width returns 1.
    fn progress(self, now: f64) -> f32 {
        if self.duration <= 0.0 {
            return 1.0;
        }
        let time = ((now - self.start) as f32 / self.duration).clamp(0.0, 1.0);
        css_bezier(time, 0.25, 0.1, 0.25, 1.0)
    }
}

/// Sample the width used by both the sidebar and its trigger. Example: 200 → 80 over 200 ms.
fn sider_width(ui: &Ui, id: Id, target: f32, motion: bool) -> f32 {
    let now = ui.input(|input| input.time);
    let (width, moving) = ui.data_mut(|data| {
        let rest = SiderTransition {
            from: target,
            to: target,
            start: now,
            duration: 0.0,
            reverse: target,
        };
        let transition = data.get_temp_mut_or(id.with("sider width"), rest);
        if !motion {
            *transition = rest;
        } else if target != transition.to {
            let progress = transition.progress(now);
            let from = egui::lerp(transition.from..=transition.to, progress);
            // Reversing halfway starts from the visible seam and covers only the distance already traveled.
            let duration = if target == transition.reverse {
                0.2 - transition.duration * (1.0 - progress)
            } else {
                0.2
            };
            *transition = SiderTransition {
                from,
                to: target,
                start: now,
                duration,
                reverse: transition.to,
            };
        }
        let progress = transition.progress(now);
        (
            egui::lerp(transition.from..=transition.to, progress),
            progress < 1.0,
        )
    });
    if moving {
        ui.ctx().request_repaint();
    }
    width
}

/// Draw a controlled Sider beside content. Example: a zero-width sider uses an external expand affordance.
pub fn layout_sider(
    ui: &mut Ui,
    collapsed: &mut bool,
    height: f32,
    options: LayoutSiderOptions,
    sider: impl FnOnce(&mut Ui),
    content: impl FnOnce(&mut Ui),
) -> LayoutSiderOutput {
    layout_sider_with(
        ui,
        collapsed,
        height,
        options,
        SiderTrigger::default(),
        sider,
        content,
    )
}

/// Presentation of the collapse and expand control.
pub enum SiderTrigger<'a> {
    /// Draw the standard arrow or the menu icon for a zero-width Sider.
    Default {
        /// Reverse the standard arrows relative to the side on which the Sider is placed.
        reverse_arrow: bool,
    },
    /// Give the full panel height to the content and hide the trigger.
    Hidden,
    /// Draw custom content in the trigger's Ant Design surface.
    Custom {
        /// Accessible names for the expanded and collapsed states, in that order.
        names: [&'a str; 2],
        /// Draw the trigger content. The boolean indicates the current collapsed state.
        draw: &'a mut dyn FnMut(&mut Ui, bool),
    },
}

impl Default for SiderTrigger<'_> {
    /// Use the standard arrow direction. Example: an open left Sider points left.
    fn default() -> Self {
        Self::Default {
            reverse_arrow: false,
        }
    }
}

/// Draw a controlled Sider with a configurable trigger.
/// Example: `SiderTrigger::Hidden` leaves collapse under the caller's control.
pub fn layout_sider_with(
    ui: &mut Ui,
    collapsed: &mut bool,
    height: f32,
    options: LayoutSiderOptions,
    trigger_style: SiderTrigger<'_>,
    sider: impl FnOnce(&mut Ui),
    content: impl FnOnce(&mut Ui),
) -> LayoutSiderOutput {
    let reverse_arrow = options.end
        ^ matches!(
            &trigger_style,
            SiderTrigger::Default {
                reverse_arrow: true
            }
        );
    layout_sider_configured(
        ui,
        collapsed,
        height,
        options,
        LayoutSiderBehavior {
            reverse_arrow: Some(reverse_arrow),
            trigger: trigger_style,
            ..Default::default()
        },
        sider,
        content,
    )
}

/// Arrange a Sider with caller-owned or local collapse state.
/// Example: initialize the local state to `true` for a default-collapsed Sider.
pub fn layout_sider_configured(
    ui: &mut Ui,
    local_collapsed: &mut bool,
    height: f32,
    options: LayoutSiderOptions,
    behavior: LayoutSiderBehavior<'_>,
    sider: impl FnOnce(&mut Ui),
    content: impl FnOnce(&mut Ui),
) -> LayoutSiderOutput {
    let (id, rect) = ui.allocate_space(vec2(ui.available_width().max(0.0), height.max(0.0)));
    let mut response = ui.interact(rect, id, Sense::hover());
    let match_max = behavior.breakpoint.map(sider_breakpoint_max);
    let threshold = match_max
        .or(options.breakpoint)
        .filter(|point| point.is_finite());
    let viewport_width = ui.ctx().viewport_rect().width();
    let broken = threshold.is_some_and(|point| {
        if match_max.is_some() {
            viewport_width <= point
        } else {
            viewport_width < point
        }
    });
    let key = id.with("sider breakpoint");
    let subscription = threshold.map(|point| (point, match_max.is_some(), broken));
    let previous = ui.data_mut(|data| {
        let previous = data.get_temp::<(f32, bool, bool)>(key);
        if !ui.is_sizing_pass() {
            if let Some(subscription) = subscription {
                data.insert_temp(key, subscription);
            } else {
                data.remove::<(f32, bool, bool)>(key);
            }
        }
        previous
    });
    let breakpoint_change =
        (subscription.is_some() && previous != subscription && !ui.is_sizing_pass())
            .then_some(broken);
    let breakpoint_changed =
        breakpoint_change.is_some() && previous.is_some_and(|(_, _, old)| old != broken);
    let mut collapsed = behavior.collapsed.unwrap_or(*local_collapsed);
    let mut collapse = breakpoint_change
        .filter(|&broken| collapsed != broken)
        .map(|collapsed| SiderCollapseChange {
            collapsed,
            source: SiderCollapseSource::Responsive,
        });
    if let Some(change) = collapse {
        response.mark_changed();
        if behavior.collapsed.is_none() {
            *local_collapsed = change.collapsed;
            collapsed = change.collapsed;
        }
    }
    let target_width = if collapsed {
        options.collapsed_width
    } else {
        options.width
    }
    .clamp(0.0, rect.width());
    let metrics = ThemeMetrics::current(ui);
    let width = sider_width(ui, id, target_width, metrics.motion).clamp(0.0, rect.width());
    let seam = if options.end {
        rect.right() - width
    } else {
        rect.left() + width
    };
    let (start, end) = (
        Rect::from_min_max(rect.min, egui::pos2(seam, rect.bottom())),
        Rect::from_min_max(egui::pos2(seam, rect.top()), rect.max),
    );
    let (mut sider_rect, body_rect) = if options.end {
        (end, start)
    } else {
        (start, end)
    };
    let theme = Theme::current(ui);
    let edge_size = metrics.height(crate::Size::Large);
    let fill = if options.dark {
        egui::Color32::from_rgb(0, 21, 41)
    } else {
        theme.surface
    };
    let body_rect = if behavior.overlay { rect } else { body_rect };
    split_panel(ui, id.with("content"), body_rect, content);
    if behavior.overlay && sider_rect.is_positive() {
        // The overlapping surface must absorb pointer input in its empty areas.
        // Register it before the Sider children so their controls win inside it.
        ui.interact(
            sider_rect,
            id.with("overlay surface"),
            Sense::CLICK | Sense::DRAG,
        );
    }
    ui.painter().rect_filled(sider_rect, 0, fill);
    let was_collapsed = collapsed;
    let trigger_style = behavior.trigger;
    let trigger_on_left = behavior.reverse_arrow.unwrap_or(matches!(
        &trigger_style,
        SiderTrigger::Default {
            reverse_arrow: true
        }
    ));
    let zero_style = behavior.zero_width_trigger;
    // Ant uses the edge trigger whenever the configured collapsed width is zero,
    // even while the sidebar is open. Its contents therefore keep the full height.
    let zero_trigger = options.collapsed_width == 0.0;
    let trigger = if !matches!(trigger_style, SiderTrigger::Hidden)
        && (options.collapsible || broken && zero_trigger)
    {
        let trigger_rect = if zero_trigger {
            let size = zero_style
                .size
                .unwrap_or(vec2(edge_size, edge_size))
                .max(egui::Vec2::ZERO);
            let left = if trigger_on_left {
                sider_rect.left() - size.x
            } else {
                sider_rect.right()
            };
            Rect::from_min_size(
                egui::pos2(
                    left,
                    rect.top()
                        + zero_style
                            .top
                            .unwrap_or(metrics.height(crate::Size::Middle) * 2.0),
                ),
                size,
            )
        } else {
            let trigger_height = edge_size + metrics.spacing;
            let top = (sider_rect.bottom() - trigger_height).max(sider_rect.top());
            let trigger_rect =
                Rect::from_min_max(egui::pos2(sider_rect.left(), top), sider_rect.max);
            sider_rect.max.y = top;
            trigger_rect
        };
        let toggle = ui
            .interact(trigger_rect, id.with("trigger"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let label = match &trigger_style {
            SiderTrigger::Custom { names, .. } => names[usize::from(was_collapsed)],
            _ if was_collapsed => "Expand sider",
            _ => "Collapse sider",
        };
        toggle
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        ui.ctx()
            .accesskit_node_builder(toggle.id, |node| node.set_expanded(!was_collapsed));
        if toggle.clicked() {
            if !toggle.has_focus() {
                toggle.request_focus();
            }
            collapse = Some(SiderCollapseChange {
                collapsed: !was_collapsed,
                source: SiderCollapseSource::ClickTrigger,
            });
            if behavior.collapsed.is_none() {
                *local_collapsed = !was_collapsed;
            }
            response.mark_changed();
            ui.ctx().request_repaint();
        }
        Some(toggle)
    } else {
        None
    };
    split_panel(ui, id.with("sider"), sider_rect, sider);
    if let Some(toggle) = trigger {
        let mut color = if options.dark {
            egui::Color32::WHITE
        } else {
            theme.text
        };
        let mut trigger_fill = if zero_trigger && options.dark {
            fill
        } else if options.dark {
            egui::Color32::from_rgb(0, 33, 64)
        } else {
            theme.surface
        };
        let radius = if zero_trigger {
            trigger_fill = zero_style.background.unwrap_or(trigger_fill);
            color = zero_style.foreground.unwrap_or(color);
            if toggle.hovered() {
                trigger_fill = trigger_fill.blend(egui::Color32::from_white_alpha(51));
            }
            let corner = metrics.radius(crate::Size::Large).nw;
            zero_style.radius.unwrap_or_else(|| {
                if trigger_on_left {
                    egui::CornerRadius {
                        nw: corner,
                        sw: corner,
                        ..Default::default()
                    }
                } else {
                    egui::CornerRadius {
                        ne: corner,
                        se: corner,
                        ..Default::default()
                    }
                }
            })
        } else {
            egui::CornerRadius::ZERO
        };
        ui.painter().rect_filled(toggle.rect, radius, trigger_fill);
        match trigger_style {
            SiderTrigger::Custom { draw, .. } => {
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .id_salt(id.with("trigger content"))
                        .max_rect(toggle.rect)
                        .layout(Layout::centered_and_justified(egui::Direction::TopDown)),
                );
                child.set_clip_rect(child.clip_rect().intersect(toggle.rect));
                draw(&mut child, was_collapsed);
            }
            SiderTrigger::Default { .. } => {
                let (name, size) = if zero_trigger {
                    let size = metrics.font_size * 0.4_f32.exp();
                    ("bars", (size * 0.5).floor() * 2.0)
                } else if was_collapsed ^ trigger_on_left {
                    ("right", metrics.font_size)
                } else {
                    ("left", metrics.font_size)
                };
                if let Some(icon) = OfficialIcon::find(name, IconStyle::Outlined) {
                    icon.paint(
                        ui,
                        Rect::from_center_size(toggle.rect.center(), vec2(size, size)),
                        IconColors {
                            primary: color,
                            secondary: trigger_fill,
                        },
                    );
                }
            }
            SiderTrigger::Hidden => {}
        }
        // Keep the keyboard outline separate from focus obtained by clicking the trigger.
        let focus_id = toggle.id.with("keyboard_focus");
        let pressed = toggle.is_pointer_button_down_on();
        let keyboard_focus = if toggle.has_focus() && (toggle.gained_focus() || pressed) {
            let keyboard = !pressed && !toggle.clicked_by(egui::PointerButton::Primary);
            ui.data_mut(|data| data.insert_temp(focus_id, keyboard));
            keyboard
        } else {
            toggle.has_focus() && ui.data(|data| data.get_temp(focus_id).unwrap_or(false))
        };
        if keyboard_focus && metrics.focus_outline {
            ui.painter().rect_stroke(
                toggle.rect,
                radius,
                Stroke::new(2.0, theme.primary.border_hover),
                egui::StrokeKind::Inside,
            );
        }
    }
    LayoutSiderOutput {
        response,
        broken,
        breakpoint_changed,
        breakpoint_change,
        collapsed,
        collapse,
    }
}

/// Convert an Ant 6.7.2 Sider breakpoint into an inclusive media-query maximum.
/// Example: a 575-point viewport is below Sm, whose maximum is 575.98.
fn sider_breakpoint_max(breakpoint: GridBreakpoint) -> f32 {
    match breakpoint {
        GridBreakpoint::Xs => 479.98,
        GridBreakpoint::Sm => 575.98,
        GridBreakpoint::Md => 767.98,
        GridBreakpoint::Lg => 991.98,
        GridBreakpoint::Xl => 1199.98,
        GridBreakpoint::Xxl => 1599.98,
        GridBreakpoint::Xxxl => 1839.98,
    }
}

/// Arrange cards in shortest-column order. Example: `masonry(ui, 3, &[90.0, 120.0], draw_card)`.
pub fn masonry(
    ui: &mut Ui,
    columns: usize,
    heights: &[f32],
    mut draw_card: impl FnMut(&mut Ui, usize),
) {
    let gap = ui.spacing().item_spacing;
    let items: Vec<_> = heights
        .iter()
        .map(|&height| MasonryItem {
            height,
            column: None,
        })
        .collect();
    masonry_with(ui, columns, gap, &items, |ui, index| draw_card(ui, index));
}

/// Geometry of a Masonry child.
#[derive(Clone, Copy, Debug)]
pub struct MasonryItem {
    /// Item height in points, including its padding.
    pub height: f32,
    /// Fixed zero-based column. Values above the last column use the last column.
    pub column: Option<usize>,
}

/// Draw measured Masonry items and report each column in input order.
/// Example: an item with `column: Some(2)` goes to the third column when present.
pub fn masonry_with(
    ui: &mut Ui,
    columns: usize,
    gap: egui::Vec2,
    items: &[MasonryItem],
    mut draw_card: impl FnMut(&mut Ui, usize),
) -> Vec<usize> {
    let layout = masonry_geometry(ui.available_width(), columns, gap, items);
    let (id, rect) = ui.allocate_space(layout.size);
    for (index, &(_, cell)) in layout.cells.iter().enumerate() {
        let cell = cell.translate(rect.min.to_vec2());
        let mut child = ui.new_child(UiBuilder::new().id_salt(id.with(index)).max_rect(cell));
        child.set_clip_rect(child.clip_rect().intersect(cell));
        draw_card(&mut child, index);
    }
    layout.cells.into_iter().map(|(column, _)| column).collect()
}

/// Masonry rectangles relative to the container's origin.
struct MasonryGeometry {
    /// Reserved outer width and height.
    size: egui::Vec2,
    /// Resolved column and bounds per item.
    cells: Vec<(usize, Rect)>,
}

/// Find positions row by row. Example: a second card in a column starts after the first and its gap.
fn masonry_geometry(
    available: f32,
    columns: usize,
    gap: egui::Vec2,
    items: &[MasonryItem],
) -> MasonryGeometry {
    let columns = columns.max(1);
    let gap = vec2(nonnegative(gap.x), nonnegative(gap.y));
    let width = masonry_column_width(available, columns, gap.x);
    // A sparse grid still uses the configured width. With n items only the
    // first n columns can win automatic placement, unless a column is forced.
    let mut bottoms = vec![0.0_f32; columns.min(items.len())];
    let mut fixed_bottoms = std::collections::HashMap::new();
    let mut height = 0.0_f32;
    let mut placements = Vec::with_capacity(items.len());
    for item in items {
        let column = item
            .column
            .map(|column| column.min(columns - 1))
            .unwrap_or_else(|| {
                bottoms
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| a.total_cmp(b))
                    .unwrap()
                    .0
            });
        let bottom = if let Some(bottom) = bottoms.get_mut(column) {
            bottom
        } else {
            fixed_bottoms.entry(column).or_default()
        };
        let top = *bottom;
        let item_height = nonnegative(item.height);
        *bottom += item_height + gap.y;
        height = height.max(top + item_height);
        let min = egui::pos2(column as f32 * (width + gap.x), top);
        placements.push((column, Rect::from_min_size(min, vec2(width, item_height))));
    }
    MasonryGeometry {
        size: vec2(available, height),
        cells: placements,
    }
}

/// Compute an equal column width. Example: 112 points with two columns and a 12-point gap yields 50.
fn masonry_column_width(width: f32, columns: usize, horizontal_gap: f32) -> f32 {
    let columns = columns.max(1);
    ((width - horizontal_gap * (columns - 1) as f32) / columns as f32).max(1.0)
}

/// Normalize a layout value. Example: a negative gap contributes zero.
fn nonnegative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

/// Lay out related controls with a shared gap. Example: `space(ui, 12.0, |ui| typography(ui, TextKind::Body, "Left"))`.
pub fn space<R>(ui: &mut Ui, gap: f32, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = gap.max(0.0);
        content(ui)
    })
}

/// Orientation of a Splitter. Example: Vertical stacks panels above one another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SplitterOrientation {
    /// Position panels side by side.
    #[default]
    Horizontal,
    /// Stack the first panel above the second.
    Vertical,
}

/// Interaction and bounds for a two-panel Splitter.
#[derive(Clone, Copy, Debug)]
pub struct SplitterOptions {
    /// Position panels horizontally or vertically.
    pub orientation: SplitterOrientation,
    /// Minimum fraction of the available space for each panel.
    pub minimum: [f32; 2],
    /// Whether the separator can be dragged or moved by keyboard.
    pub resizable: bool,
    /// Show a preview while dragging and commit the split on release.
    pub lazy: bool,
    /// Allow each panel to collapse into the adjacent panel.
    pub collapsible: [bool; 2],
    /// Keep the collapse arrows visible away from the separator.
    pub always_show_collapse: bool,
}

impl Default for SplitterOptions {
    /// Use the original horizontal Splitter defaults. Example: drag between 10% and 90%.
    fn default() -> Self {
        Self {
            orientation: SplitterOrientation::Horizontal,
            minimum: [0.1, 0.1],
            resizable: true,
            lazy: false,
            collapsible: [false; 2],
            always_show_collapse: false,
        }
    }
}

/// Show resizable side-by-side regions. Example: `splitter(ui, &mut fraction, 180.0, left, right)`.
pub fn splitter(
    ui: &mut Ui,
    fraction: &mut f32,
    height: f32,
    left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui),
) -> Response {
    splitter_with(
        ui,
        fraction,
        height,
        SplitterOptions::default(),
        left,
        right,
    )
}

/// Show two panels with independent bounds. Example: a lazy vertical split changes on release.
pub fn splitter_with(
    ui: &mut Ui,
    fraction: &mut f32,
    height: f32,
    options: SplitterOptions,
    first: impl FnOnce(&mut Ui),
    second: impl FnOnce(&mut Ui),
) -> Response {
    splitter_presented(
        ui,
        fraction,
        height,
        options,
        SplitterPresentation::default(),
        first,
        second,
    )
}

/// Draw two resizable panels with host events and a custom grip.
/// Example: a double-click event can ask the host to restore a saved size.
pub fn splitter_presented(
    ui: &mut Ui,
    fraction: &mut f32,
    height: f32,
    options: SplitterOptions,
    mut presentation: SplitterPresentation<'_>,
    first: impl FnOnce(&mut Ui),
    second: impl FnOnce(&mut Ui),
) -> Response {
    let before = *fraction;
    let (id, rect) = ui.allocate_space(vec2(ui.available_width().max(1.0), height.max(1.0)));
    let vertical = options.orientation == SplitterOrientation::Vertical;
    let size = if vertical {
        rect.height()
    } else {
        rect.width()
    };
    let [min, max] = split_bounds(options.minimum);
    let motion = presentation
        .collapse_motion
        .unwrap_or_else(|| ThemeMetrics::current(ui).motion);
    *fraction = if !fraction.is_finite() {
        0.5_f32.clamp(min, max)
    } else if (*fraction == 0.0 && options.collapsible[0])
        || (*fraction == 1.0 && options.collapsible[1])
    {
        *fraction
    } else {
        fraction.clamp(min, max)
    };
    let enabled = ui.is_enabled()
        && options.resizable
        && min < max
        && (*fraction > 0.0 || min == 0.0)
        && (*fraction < 1.0 || max == 1.0);
    let displayed = split_position(ui, id, *fraction, motion);
    let mut response = split_separator(
        ui,
        id,
        split_line(rect, displayed, vertical),
        enabled,
        vertical,
        presentation.on_event.is_some(),
    );
    let (begin, end, block_drag) = splitter_events::pointer_events(ui, &response, enabled);
    if begin {
        presentation.emit(
            SplitterEventKind::ResizeStart,
            0,
            extent_sizes(*fraction, size),
        );
    }
    let before_resize = *fraction;
    let preview = update_split(
        ui,
        &response,
        fraction,
        [min, max],
        size,
        vertical,
        enabled && !block_drag,
        options.lazy,
    );
    if *fraction != before_resize && !(options.lazy && end) {
        presentation.emit(SplitterEventKind::Resize, 0, extent_sizes(*fraction, size));
    }
    if end {
        presentation.emit(
            SplitterEventKind::ResizeEnd,
            0,
            extent_sizes(*fraction, size),
        );
    }
    if response.double_clicked() {
        presentation.emit(
            SplitterEventKind::DraggerDoubleClick,
            0,
            extent_sizes(*fraction, size),
        );
    }

    // A collapsed panel temporarily leaves the normal drag bounds. Save its previous
    // fraction so restoring it also restores the user's most recent split.
    let collapse_origin = split_position(ui, id, *fraction, motion);
    let mut collapse_buttons = [None, None];
    if ui.is_enabled() {
        let restore_id = id.with("before-collapse");
        let collapsed = [*fraction == 0.0, *fraction == 1.0];
        for direction in 0..2 {
            let opposing = 1 - direction;
            let restores = collapsed[opposing] && options.collapsible[opposing];
            let collapses = !collapsed[0] && !collapsed[1] && options.collapsible[direction];
            if restores || collapses {
                let button = split_collapse_button(
                    ui,
                    id.with(direction),
                    split_line(rect, collapse_origin, vertical),
                    vertical,
                    direction,
                    match (restores, direction) {
                        (false, 0) => "Collapse first panel",
                        (false, _) => "Collapse second panel",
                        (true, 0) => "Restore second panel",
                        (true, _) => "Restore first panel",
                    },
                    restores,
                    presentation.collapse_icons[direction],
                );
                if button.response.clicked() {
                    if restores {
                        *fraction = ui
                            .data(|data| data.get_temp::<f32>(restore_id))
                            .unwrap_or(0.5)
                            .clamp(min, max);
                    } else {
                        ui.data_mut(|data| data.insert_temp(restore_id, *fraction));
                        *fraction = direction as f32;
                        ui.memory_mut(|memory| memory.request_focus(id.with(opposing)));
                    }
                    start_split_motion(ui, id, collapse_origin, *fraction, motion);
                    for event in [
                        SplitterEventKind::Resize,
                        SplitterEventKind::ResizeEnd,
                        SplitterEventKind::Collapse,
                    ] {
                        presentation.emit(event, 0, extent_sizes(*fraction, size));
                    }
                    ui.ctx().request_repaint();
                    break;
                }
                collapse_buttons[direction] = Some(button);
            }
        }
    }
    split_semantics(
        ui,
        &response,
        "Resize panels",
        enabled,
        vertical,
        *fraction,
        [min, max],
    );
    if *fraction != before {
        response.mark_changed();
    }

    let displayed = split_position(ui, id, *fraction, motion);
    let line = split_line(rect, displayed, vertical);
    let mut first_rect = rect;
    let mut second_rect = rect;
    if vertical {
        first_rect.max.y = line.center().y;
        second_rect.min.y = line.center().y;
    } else {
        first_rect.max.x = line.center().x;
        second_rect.min.x = line.center().x;
    }
    let first_id = presentation.panel_id(ui, id.with("first"), 0, *fraction == 0.0);
    let second_id = presentation.panel_id(ui, id.with("second"), 1, *fraction == 1.0);
    split_presented_panel(ui, first_id, first_rect, first);
    split_presented_panel(ui, second_id, second_rect, second);

    paint_separator(
        ui,
        rect,
        displayed,
        preview,
        &response,
        vertical,
        enabled,
        response.dragged() && !block_drag,
        presentation.dragger,
        0,
    );
    let show_collapse = options.always_show_collapse
        || response.hovered()
        || response.has_focus()
        || collapse_buttons
            .iter()
            .flatten()
            .any(|button| button.response.hovered() || button.response.has_focus());
    if show_collapse {
        for button in collapse_buttons.iter().flatten() {
            paint_collapse_button(ui, button);
        }
    }
    response
}

/// Configure one controlled panel in a multi-panel Splitter.
#[derive(Clone, Copy, Debug)]
pub struct SplitterPanel {
    /// Fraction of the full extent currently assigned to this panel.
    pub fraction: f32,
    /// Minimum permitted fraction of the full extent.
    pub minimum: f32,
    /// Maximum permitted fraction of the full extent.
    pub maximum: f32,
    /// Whether either adjacent separator can resize this panel.
    pub resizable: bool,
}

impl Default for SplitterPanel {
    /// Start with an unconstrained panel. Example: set `fraction: 0.25` to start with one quarter.
    fn default() -> Self {
        Self {
            fraction: 0.0,
            minimum: 0.0,
            maximum: 1.0,
            resizable: true,
        }
    }
}

/// Options shared by the separators of a multi-panel Splitter.
#[derive(Clone, Copy, Debug, Default)]
pub struct MultiSplitterOptions {
    /// Direction in which the panels are laid out.
    pub orientation: SplitterOrientation,
    /// Defer the changed sizes until the pointer is released.
    pub lazy: bool,
}

/// Draw a controlled group of panels. Example: three equal fractions create two independent separators.
///
/// Uses the minimum and maximum fractions supplied for each panel. When one set of limits
/// cannot span the container, its limits are adjusted proportionally to fill the container.
pub fn splitter_panels(
    ui: &mut Ui,
    panels: &mut [SplitterPanel],
    height: f32,
    options: MultiSplitterOptions,
    contents: impl FnMut(usize, &mut Ui),
) -> Response {
    splitter_panels_with_collapse(ui, panels, height, options, &[], contents)
}

/// Control when a panel's collapse and restore arrows are visible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SplitterCollapseVisibility {
    /// Show arrows on pointer hover or keyboard focus.
    #[default]
    Auto,
    /// Keep arrows visible while their action is available.
    Always,
    /// Hide both arrows for this panel.
    Hidden,
}

/// Side from which a panel can be folded and restored.
#[derive(Clone, Copy, Debug, Default)]
pub struct SplitterPanelCollapse {
    /// Allow the previous panel to take this panel's space.
    pub start: bool,
    /// Allow the next panel to take this panel's space.
    pub end: bool,
    /// When to show arrows for this panel.
    pub visibility: SplitterCollapseVisibility,
}

/// Draw a Splitter with per-panel collapse controls. Example: `start: true` folds through the preceding separator.
///
/// The options slice follows panel order. Panels beyond its length have folding disabled.
/// A folded panel reports a zero fraction, and restoration uses the previous size when possible.
pub fn splitter_panels_with_collapse(
    ui: &mut Ui,
    panels: &mut [SplitterPanel],
    height: f32,
    options: MultiSplitterOptions,
    collapse: &[SplitterPanelCollapse],
    contents: impl FnMut(usize, &mut Ui),
) -> Response {
    splitter_panels_presented(
        ui,
        panels,
        height,
        options,
        collapse,
        SplitterPresentation::default(),
        contents,
    )
}

/// Draw a multi-panel Splitter with custom grips and events. Example: inspect the second separator's resize.
pub fn splitter_panels_presented(
    ui: &mut Ui,
    panels: &mut [SplitterPanel],
    height: f32,
    options: MultiSplitterOptions,
    collapse: &[SplitterPanelCollapse],
    presentation: SplitterPresentation<'_>,
    contents: impl FnMut(usize, &mut Ui),
) -> Response {
    let (id, rect) = ui.allocate_space(vec2(ui.available_width().max(1.0), height.max(1.0)));
    draw_splitter_panels(
        ui,
        id,
        rect,
        panels,
        options,
        collapse,
        presentation,
        true,
        false,
        contents,
    )
}

/// Draw the resolved panel fractions. Example: mixed size inputs are resolved before drawing.
fn draw_splitter_panels(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    panels: &mut [SplitterPanel],
    options: MultiSplitterOptions,
    collapse: &[SplitterPanelCollapse],
    mut presentation: SplitterPresentation<'_>,
    normalize: bool,
    controlled: bool,
    mut contents: impl FnMut(usize, &mut Ui),
) -> Response {
    let mut group = ui.interact(rect, id, Sense::hover());
    if panels.is_empty() {
        return group;
    }
    let normal_limits = panel_limits(panels);
    let mut limits = normal_limits.clone();
    // A folded panel can be smaller than its minimum and its neighbor can temporarily
    // exceed its maximum. Preserve both caller-owned fractions until an explicit resize.
    if panels
        .iter()
        .any(|panel| panel.fraction.is_finite() && panel.fraction > 0.0)
    {
        for (index, panel) in panels.iter().enumerate() {
            let Some(config) = collapse.get(index) else {
                break;
            };
            if panel.fraction != 0.0 || !(config.start || config.end) {
                continue;
            }
            limits[index] = [0.0, 0.0];
            if config.start && index > 0 && panels[index - 1].fraction.is_finite() {
                limits[index - 1][1] = limits[index - 1][1].max(panels[index - 1].fraction);
            }
            if config.end && index + 1 < panels.len() && panels[index + 1].fraction.is_finite() {
                limits[index + 1][1] = limits[index + 1][1].max(panels[index + 1].fraction);
            }
        }
    }
    if normalize && normalize_panels(panels, &limits) {
        group.mark_changed();
    }
    let vertical = options.orientation == SplitterOrientation::Vertical;
    let motion = presentation
        .collapse_motion
        .unwrap_or_else(|| ThemeMetrics::current(ui).motion);
    let extent = if vertical {
        rect.height()
    } else {
        rect.width()
    };
    let mut start = 0.0;
    let mut displayed_start = 0.0;
    let mut separators = Vec::with_capacity(panels.len().saturating_sub(1));
    for index in 0..panels.len() - 1 {
        let first = panels[index];
        let second = panels[index + 1];
        let total = first.fraction + second.fraction;
        let position = start + first.fraction;
        let [first_min, first_max] = if first.fraction == 0.0 {
            normal_limits[index]
        } else {
            limits[index]
        };
        let [second_min, second_max] = if second.fraction == 0.0 {
            normal_limits[index + 1]
        } else {
            limits[index + 1]
        };
        // Keep the current split within bounds when float rounding moves it by one ULP.
        let min_first = first_min.max(total - second_max).min(first.fraction);
        let max_first = first_max.min(total - second_min).max(first.fraction);
        let bounds = [start + min_first, start + max_first];
        let enabled = ui.is_enabled()
            && first.resizable
            && second.resizable
            && (first.fraction > 0.0 || first_min == 0.0)
            && (second.fraction > 0.0 || second_min == 0.0)
            && bounds[0] < bounds[1];
        let separator_id = id.with(("separator", index));
        if controlled {
            let proposal = ui.data_mut(|data| {
                data.remove_temp::<(f32, f32)>(separator_id.with("proposed collapse"))
            });
            if let Some((origin, target)) = proposal
                && (target - position).abs() <= f32::EPSILON
            {
                start_split_motion(ui, separator_id, origin, position, motion);
            }
        }
        let displayed =
            split_position(ui, separator_id, position, motion).clamp(displayed_start, 1.0);
        let response = split_separator(
            ui,
            separator_id,
            split_line(rect, displayed, vertical),
            enabled,
            vertical,
            presentation.on_event.is_some(),
        );
        let (begin, end, block_drag) = splitter_events::pointer_events(ui, &response, enabled);
        if begin {
            presentation.emit(
                SplitterEventKind::ResizeStart,
                index,
                panels.iter().map(|panel| panel.fraction * extent),
            );
        }
        let mut next = position;
        let preview = update_split(
            ui,
            &response,
            &mut next,
            bounds,
            extent,
            vertical,
            enabled && !block_drag,
            options.lazy,
        );
        if next != position {
            panels[index].fraction = (next - start).clamp(0.0, total);
            panels[index + 1].fraction = total - panels[index].fraction;
            group.mark_changed();
            if !(options.lazy && end) {
                presentation.emit(
                    SplitterEventKind::Resize,
                    index,
                    panels.iter().map(|panel| panel.fraction * extent),
                );
            }
        }
        if end {
            presentation.emit(
                SplitterEventKind::ResizeEnd,
                index,
                panels.iter().enumerate().map(|(panel_index, panel)| {
                    let fraction = if controlled && !options.lazy && panel_index == index {
                        first.fraction
                    } else if controlled && !options.lazy && panel_index == index + 1 {
                        second.fraction
                    } else {
                        panel.fraction
                    };
                    fraction * extent
                }),
            );
        }
        if response.double_clicked() {
            presentation.emit(
                SplitterEventKind::DraggerDoubleClick,
                index,
                panels.iter().map(|panel| panel.fraction * extent),
            );
        }
        let collapse_origin =
            split_position(ui, separator_id, next, motion).clamp(displayed_start, 1.0);
        let collapse_buttons = if ui.is_enabled() {
            let previous = collapse.get(index).copied().unwrap_or_default();
            let following = collapse.get(index + 1).copied().unwrap_or_default();
            let edge_options = [
                previous.end.then_some(previous.visibility),
                following.start.then_some(following.visibility),
            ];
            let (updated, buttons) = split_pair_collapse(
                ui,
                separator_id,
                split_line(rect, collapse_origin, vertical),
                vertical,
                index,
                &mut panels[index..index + 2],
                [normal_limits[index], normal_limits[index + 1]],
                edge_options,
                presentation.collapse_icons,
            );
            if updated {
                next = start + panels[index].fraction;
                if controlled && motion {
                    // Only animate a proposal once the caller commits the new size.
                    ui.data_mut(|data| {
                        data.insert_temp(
                            separator_id.with("proposed collapse"),
                            (collapse_origin, next),
                        )
                    });
                } else {
                    start_split_motion(ui, separator_id, collapse_origin, next, motion);
                }
                group.mark_changed();
                for event in [
                    SplitterEventKind::Resize,
                    SplitterEventKind::ResizeEnd,
                    SplitterEventKind::Collapse,
                ] {
                    presentation.emit(
                        event,
                        index,
                        panels.iter().map(|panel| panel.fraction * extent),
                    );
                }
            }
            buttons
        } else {
            [None, None]
        };
        if controlled {
            panels[index] = first;
            panels[index + 1] = second;
            next = position;
        }
        let label = format!("Resize panels {} and {}", index + 1, index + 2);
        split_semantics(ui, &response, &label, enabled, vertical, next, bounds);
        displayed_start =
            split_position(ui, separator_id, next, motion).clamp(displayed_start, 1.0);
        let dragging = response.dragged() && !block_drag;
        separators.push((
            response,
            enabled,
            dragging,
            preview,
            collapse_buttons,
            displayed_start,
        ));
        start += panels[index].fraction;
    }
    let mut start = 0.0;
    for index in 0..panels.len() {
        let end = if let Some((_, _, _, _, _, displayed)) = separators.get(index) {
            *displayed
        } else if !normalize {
            panels
                .iter()
                .map(|pane| pane.fraction)
                .sum::<f32>()
                .max(start)
        } else {
            1.0
        };
        let low = rect.min
            + if vertical {
                vec2(0.0, extent * start)
            } else {
                vec2(extent * start, 0.0)
            };
        let high = if vertical {
            egui::pos2(rect.right(), rect.top() + extent * end)
        } else {
            egui::pos2(rect.left() + extent * end, rect.bottom())
        };
        let pane_id = presentation.panel_id(
            ui,
            id.with(("panel", index)),
            index,
            panels[index].fraction == 0.0,
        );
        split_presented_panel(ui, pane_id, Rect::from_min_max(low, high), |ui| {
            contents(index, ui)
        });
        start = end;
    }
    // Draw after panel contents, which can fill up to both edges of the separator.
    for (index, (response, enabled, dragging, preview, buttons, displayed)) in
        separators.iter().enumerate()
    {
        paint_separator(
            ui,
            rect,
            *displayed,
            *preview,
            response,
            vertical,
            *enabled,
            *dragging,
            presentation.dragger,
            index,
        );
        let reveal = response.hovered()
            || response.has_focus()
            || buttons
                .iter()
                .flatten()
                .any(|(button, _)| button.response.hovered() || button.response.has_focus());
        for (button, visibility) in buttons.iter().flatten() {
            if reveal || *visibility == SplitterCollapseVisibility::Always {
                paint_collapse_button(ui, button);
            }
        }
    }
    group
}

/// Handle collapse actions next to one separator. Example: folding the second pane shifts its space left.
#[allow(clippy::too_many_arguments)]
fn split_pair_collapse<'a>(
    ui: &Ui,
    id: Id,
    line: Rect,
    vertical: bool,
    index: usize,
    pair: &mut [SplitterPanel],
    limits: [[f32; 2]; 2],
    edges: [Option<SplitterCollapseVisibility>; 2],
    icons: [Option<SplitterCollapseIcon<'a>>; 2],
) -> (
    bool,
    [Option<(SplitterCollapseButton<'a>, SplitterCollapseVisibility)>; 2],
) {
    let mut buttons = [None, None];
    let folded = [pair[0].fraction == 0.0, pair[1].fraction == 0.0];
    for direction in 0..2 {
        let opposing = 1 - direction;
        if folded[direction] {
            continue;
        }
        let restores = folded[opposing];
        let target = if restores { opposing } else { direction };
        let Some(visibility) = edges[target] else {
            continue;
        };
        if visibility == SplitterCollapseVisibility::Hidden {
            continue;
        }
        let name = if restores { "Restore" } else { "Collapse" };
        let label = format!("{name} panel {}", index + target + 1);
        // The same panel keeps keyboard focus when its arrow moves across the separator.
        let button_id = id.with(("collapse", target));
        let button = split_collapse_button(
            ui,
            button_id,
            line,
            vertical,
            direction,
            &label,
            restores,
            icons[direction],
        );
        if button.response.clicked() {
            let neighbor = 1 - target;
            let available = pair[target].fraction + pair[neighbor].fraction;
            let previous = id.with(("previous fraction", target));
            if restores {
                let [min, max] = limits[target];
                let [neighbor_min, neighbor_max] = limits[neighbor];
                let low = min.max(available - neighbor_max).min(available);
                let high = max.min(available - neighbor_min).max(0.0);
                let remembered = ui.data(|data| data.get_temp::<f32>(previous));
                let next =
                    remembered.unwrap_or_else(|| if min > 0.0 { min } else { available * 0.5 });
                pair[target].fraction = next.clamp(low.min(high), high.max(low));
            } else {
                ui.data_mut(|data| data.insert_temp(previous, pair[target].fraction));
                pair[target].fraction = 0.0;
            }
            pair[neighbor].fraction = available - pair[target].fraction;
            if !button.response.has_focus() {
                button.response.request_focus();
            }
            ui.ctx().request_repaint();
            return (true, [None, None]);
        }
        buttons[direction] = Some((button, visibility));
    }
    (false, buttons)
}

/// Resolve feasible bounds for this frame. Example: two 60% minima become 50% each.
fn panel_limits(panels: &[SplitterPanel]) -> Vec<[f32; 2]> {
    let mut limits = Vec::with_capacity(panels.len());
    for panel in panels {
        let minimum = if panel.minimum.is_finite() {
            panel.minimum.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let maximum = if panel.maximum.is_finite() {
            panel.maximum.clamp(minimum, 1.0)
        } else {
            1.0
        };
        limits.push([minimum, maximum]);
    }
    let lower: f64 = limits.iter().map(|&[min, _]| f64::from(min)).sum();
    let upper: f64 = limits.iter().map(|&[_, max]| f64::from(max)).sum();
    if lower > 1.0 + f64::from(f32::EPSILON) {
        for [min, _] in &mut limits {
            *min = (f64::from(*min) / lower) as f32;
        }
    } else if upper < 1.0 - f64::from(f32::EPSILON) {
        let deficit = (1.0 - upper) / (panels.len() as f64 - upper);
        for [_, max] in &mut limits {
            let value = f64::from(*max);
            *max = (value + (1.0 - value) * deficit) as f32;
        }
    }
    limits
}

/// Fit externally supplied fractions into the container. Example: three zero fractions grow equally.
fn normalize_panels(panels: &mut [SplitterPanel], limits: &[[f32; 2]]) -> bool {
    let mut changed = false;
    for (panel, &[min, max]) in panels.iter_mut().zip(limits) {
        let fraction = if panel.fraction.is_finite() {
            panel.fraction.clamp(min, max)
        } else {
            min
        };
        changed |= fraction != panel.fraction;
        panel.fraction = fraction;
    }
    let current: f64 = panels.iter().map(|panel| f64::from(panel.fraction)).sum();
    if (current - 1.0).abs() <= f64::from(f32::EPSILON) {
        return changed;
    }
    let expansion = current < 1.0;
    let capacity: f64 = panels
        .iter()
        .zip(limits)
        .map(|(panel, &[min, max])| {
            f64::from(if expansion {
                max - panel.fraction
            } else {
                panel.fraction - min
            })
        })
        .sum();
    if capacity <= 0.0 {
        return changed;
    }
    let share = ((1.0 - current).abs() / capacity).min(1.0) as f32;
    for (panel, &[min, max]) in panels.iter_mut().zip(limits) {
        let bound = if expansion { max } else { min };
        panel.fraction = (panel.fraction + (bound - panel.fraction) * share).clamp(min, max);
    }
    true
}

/// Register a six-point separator hit area. Example: a vertical stack uses a row-resize cursor.
fn split_separator(
    ui: &Ui,
    id: Id,
    line: Rect,
    enabled: bool,
    vertical: bool,
    observes_double_click: bool,
) -> Response {
    let extra = if vertical {
        vec2(0.0, 2.0)
    } else {
        vec2(2.0, 0.0)
    };
    let mut response = ui.interact(
        line.expand2(extra),
        id,
        if enabled {
            Sense::click_and_drag()
        } else if observes_double_click {
            Sense::CLICK
        } else {
            Sense::hover()
        },
    );
    if enabled {
        response = response.on_hover_and_drag_cursor(if vertical {
            egui::CursorIcon::ResizeVertical
        } else {
            egui::CursorIcon::ResizeHorizontal
        });
        if (response.clicked() || response.drag_started()) && !response.has_focus() {
            response.request_focus();
        }
    }
    response
}

/// Update a divider using the pointer or keyboard. Example: lazy pointer movement draws a preview.
#[allow(clippy::too_many_arguments)]
fn update_split(
    ui: &mut Ui,
    response: &Response,
    fraction: &mut f32,
    [min, max]: [f32; 2],
    extent: f32,
    vertical: bool,
    enabled: bool,
    lazy: bool,
) -> Option<f32> {
    if !enabled {
        return None;
    }
    let id = response.id;
    let drag_id = id.with("drag-origin");
    let preview_id = id.with("drag-preview");
    // Match Ant's drag origin in controlled mode. During a collapse transition
    // the target fraction is already committed by the time the pointer presses.
    let origin = ui.data(|data| data.get_temp::<f32>(drag_id));
    if response.is_pointer_button_down_on() && origin.is_none() {
        ui.data_mut(|data| {
            data.insert_temp(drag_id, *fraction);
            data.remove::<f32>(preview_id);
        });
    }
    if response.drag_started() && !lazy {
        clear_split_motion(ui, id);
    }
    if let Some(delta) = response.total_drag_delta() {
        let origin = origin.unwrap_or(*fraction);
        let offset = if vertical { delta.y } else { delta.x };
        let next = (origin + offset / extent).clamp(min, max);
        if lazy {
            ui.data_mut(|data| data.insert_temp(preview_id, next));
            return Some(next);
        }
        *fraction = next;
    } else if !response.is_pointer_button_down_on() {
        let next = ui.data_mut(|data| {
            data.remove::<f32>(drag_id);
            data.remove_temp::<f32>(preview_id)
        });
        if let Some(next) = next.filter(|_| lazy) {
            clear_split_motion(ui, id);
            *fraction = next.clamp(min, max);
        }
    }
    if response.has_focus() && !response.dragged() {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    horizontal_arrows: !vertical,
                    vertical_arrows: vertical,
                    ..Default::default()
                },
            )
        });
        if let Some(next) = split_keyboard(ui, *fraction, [min, max], vertical) {
            clear_split_motion(ui, id);
            *fraction = next;
        }
    }
    None
}

/// Geometry of a running collapse transition.
#[derive(Clone, Copy)]
struct SplitterMotion {
    /// Starting divider fraction.
    from: f32,
    /// Requested divider fraction.
    to: f32,
    /// Timestamp at which the transition began.
    started: f64,
    /// Fraction of the full 300 ms duration.
    duration_factor: f32,
    /// Previous target for CSS-style reversing transitions.
    reversing_start: f32,
}

impl SplitterMotion {
    /// Evaluate the eased progress. Example: a full transition completes at 300 ms.
    fn progress(self, now: f64) -> f32 {
        let time = ((now - self.started) / (0.3 * f64::from(self.duration_factor))) as f32;
        css_bezier(time.clamp(0.0, 1.0), 0.645, 0.045, 0.355, 1.0)
    }
}

/// Begin from the displayed split. Example: reversing halfway keeps the divider under the pointer.
fn start_split_motion(ui: &Ui, id: Id, displayed: f32, target: f32, enabled: bool) {
    if displayed == target || !enabled {
        clear_split_motion(ui, id);
        return;
    }
    let started = ui.input(|input| input.time);
    let id = id.with("collapse transition");
    let previous = ui.data(|data| data.get_temp::<SplitterMotion>(id));
    // CSS shortens a reversing transition according to how far the old easing curve traveled.
    let (duration_factor, reversing_start) = match previous {
        Some(motion) if motion.reversing_start == target => (
            (1.0 - motion.duration_factor + motion.duration_factor * motion.progress(started))
                .clamp(0.001, 1.0),
            motion.to,
        ),
        _ => (1.0, displayed),
    };
    ui.data_mut(|data| {
        data.insert_temp(
            id,
            SplitterMotion {
                from: displayed,
                to: target,
                started,
                duration_factor,
                reversing_start,
            },
        )
    });
}

/// Sample displayed geometry while keeping the logical split unchanged. Example: a zero target can still be shrinking.
fn split_position(ui: &Ui, id: Id, target: f32, enabled: bool) -> f32 {
    let key = id.with("collapse transition");
    let Some(motion) = ui.data(|data| data.get_temp::<SplitterMotion>(key)) else {
        return target;
    };
    let progress = motion.progress(ui.input(|input| input.time));
    if (motion.to - target).abs() > f32::EPSILON || progress == 1.0 || !enabled {
        clear_split_motion(ui, id);
        return target;
    }
    ui.ctx().request_repaint();
    egui::lerp(motion.from..=motion.to, progress)
}

/// End the transition when a direct resize takes over. Example: dragging commits live widths.
fn clear_split_motion(ui: &Ui, id: Id) {
    ui.data_mut(|data| data.remove::<SplitterMotion>(id.with("collapse transition")));
}

/// Describe a divider to assistive technology. Example: a 0.5 fraction reports 50 percent.
fn split_semantics(
    ui: &Ui,
    response: &Response,
    label: &str,
    enabled: bool,
    vertical: bool,
    fraction: f32,
    [min, max]: [f32; 2],
) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Splitter, enabled, label));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_orientation(if vertical {
            egui::accesskit::Orientation::Horizontal
        } else {
            egui::accesskit::Orientation::Vertical
        });
        node.set_numeric_value(f64::from(fraction) * 100.0);
        node.set_min_numeric_value(f64::from(min) * 100.0);
        node.set_max_numeric_value(f64::from(max) * 100.0);
    });
}

/// Paint a two-point separator and optional drag preview. Example: a resting bar has a darker centered grip.
fn paint_separator(
    ui: &Ui,
    rect: Rect,
    fraction: f32,
    preview: Option<f32>,
    response: &Response,
    vertical: bool,
    enabled: bool,
    dragging: bool,
    dragger: Option<&dyn Fn(&egui::Painter, SplitterDragger)>,
    separator: usize,
) {
    let line = split_line(rect, fraction, vertical);
    let theme = Theme::current(ui);
    let (ink, resting_opacity, grip_opacity) = if theme.is_dark() {
        (egui::Color32::WHITE, 0.08, 0.18)
    } else {
        (egui::Color32::BLACK, 0.04, 0.15)
    };
    let fill = if dragging {
        theme.primary.background_hover
    } else if enabled && (response.hovered() || response.has_focus()) {
        theme.primary.background
    } else {
        ink.gamma_multiply(resting_opacity)
    };
    let painter = ui.painter();
    painter.rect_filled(line, 0, fill);
    if enabled && let Some(draw) = dragger {
        draw(
            painter,
            SplitterDragger {
                separator,
                center: line.center(),
                vertical,
                active: dragging,
                color: if dragging {
                    theme.primary.normal
                } else {
                    ink.gamma_multiply(grip_opacity)
                },
            },
        );
    } else if enabled {
        let grip = if vertical {
            vec2(20.0, 2.0)
        } else {
            vec2(2.0, 20.0)
        };
        painter.rect_filled(
            Rect::from_center_size(line.center(), grip),
            0,
            ink.gamma_multiply(grip_opacity),
        );
    }
    if let Some(next) = preview {
        painter.rect_filled(
            split_line(rect, next, vertical),
            0,
            theme.primary.normal.gamma_multiply(0.2),
        );
    }
}

/// Turn the minimum panel fractions into ordered divider bounds. Example: [0.2, 0.3] yields [0.2, 0.7].
fn split_bounds(minimum: [f32; 2]) -> [f32; 2] {
    let [first, second] = minimum.map(|value| {
        if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        }
    });
    let total = first + second;
    if total > 1.0 {
        let fixed = first / total;
        [fixed, fixed]
    } else {
        [first, 1.0 - second]
    }
}

/// Resolve the divider's keyboard controls. Example: Right moves a horizontal split by 2.5%.
fn split_keyboard(ui: &mut Ui, fraction: f32, [min, max]: [f32; 2], vertical: bool) -> Option<f32> {
    let (prev, next) = if vertical {
        (egui::Key::ArrowUp, egui::Key::ArrowDown)
    } else {
        (egui::Key::ArrowLeft, egui::Key::ArrowRight)
    };
    ui.input_mut(|input| {
        let modifier = egui::Modifiers::NONE;
        if input.consume_key(modifier, egui::Key::Home) {
            return Some(min);
        }
        if input.consume_key(modifier, egui::Key::End) {
            return Some(max);
        }
        let backwards = input.consume_key(modifier, prev);
        let forwards = input.consume_key(modifier, next);
        let change = i8::from(forwards) - i8::from(backwards);
        (change != 0).then(|| (fraction + 0.025 * f32::from(change)).clamp(min, max))
    })
}

/// Allocate one clipped panel. Example: a collapsed panel has no visible or accessible descendants.
fn split_panel(ui: &mut Ui, id: Id, rect: Rect, content: impl FnOnce(&mut Ui)) {
    if rect.is_positive() {
        let mut pane = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
        pane.set_clip_rect(pane.clip_rect().intersect(rect));
        content(&mut pane);
    }
}

/// Render the mounted content while its visible geometry has room. Example: collapsed content retains its IDs.
fn split_presented_panel(ui: &mut Ui, id: Option<Id>, rect: Rect, content: impl FnOnce(&mut Ui)) {
    if let Some(id) = id {
        let mut builder = UiBuilder::new().id_salt(id).max_rect(rect);
        // Keep immediate-mode state alive without adding hit targets at zero size.
        if !rect.is_positive() {
            builder = builder.invisible();
        }
        let mut pane = ui.new_child(builder);
        pane.set_clip_rect(pane.clip_rect().intersect(rect));
        content(&mut pane);
    }
}

/// Registered hit area and visual content for one collapse arrow.
struct SplitterCollapseButton<'a> {
    /// Interaction and focus information for the control.
    response: Response,
    /// Built-in icon corresponding to the physical direction.
    icon: &'static str,
    /// Optional caller-rendered replacement.
    custom: Option<SplitterCollapseIcon<'a>>,
    /// Whether this button restores a collapsed panel.
    restoring: bool,
}

/// Place the collapse or restore hit area. Example: the left arrow collapses the first pane.
fn split_collapse_button<'a>(
    ui: &Ui,
    id: Id,
    line: Rect,
    vertical: bool,
    direction: usize,
    name: &str,
    restoring: bool,
    custom: Option<SplitterCollapseIcon<'a>>,
) -> SplitterCollapseButton<'a> {
    let offset = if direction == 0 { -9.0 } else { 9.0 };
    let (size, offset, icon) = if vertical {
        (
            vec2(24.0, 12.0),
            vec2(0.0, offset),
            ["up", "down"][direction],
        )
    } else {
        (
            vec2(12.0, 24.0),
            vec2(offset, 0.0),
            ["left", "right"][direction],
        )
    };
    let rect = Rect::from_center_size(line.center() + offset, size);
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let label = custom
        .and_then(|icon| icon.label)
        .filter(|label| !label.is_empty())
        .unwrap_or(name);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    SplitterCollapseButton {
        response,
        icon,
        custom,
        restoring,
    }
}

/// Paint the arrow above panel content. Example: a focused restore control retains its outline.
fn paint_collapse_button(ui: &Ui, button: &SplitterCollapseButton<'_>) {
    let response = &button.response;
    let theme = Theme::current(ui);
    let rect = response.rect;
    if let Some(custom) = button.custom {
        (custom.paint)(
            ui.painter(),
            SplitterCollapseArrow {
                rect,
                hovered: response.hovered(),
                pressed: response.is_pointer_button_down_on(),
                restoring: button.restoring,
                color: theme.text,
            },
        );
    } else {
        let fill = if response.is_pointer_button_down_on() {
            theme.primary.background_hover
        } else if response.hovered() {
            theme.primary.background
        } else {
            theme.disabled_fill
        };
        ui.painter().rect_filled(rect, 2, fill);
        if let Some(icon) = OfficialIcon::find(button.icon, IconStyle::Outlined) {
            icon.paint(
                ui,
                Rect::from_center_size(rect.center(), vec2(10.0, 10.0)),
                IconColors {
                    primary: theme.text,
                    secondary: theme.surface,
                },
            );
        }
    }
    if response.has_focus() && ThemeMetrics::current(ui).focus_outline {
        ui.painter().rect_stroke(
            rect,
            2,
            Stroke::new(2.0, theme.primary.border_hover),
            egui::StrokeKind::Outside,
        );
    }
}

/// Locate the two-point separator, which overlays the two panels. Example: 0.5 centers the separator.
fn split_line(rect: Rect, fraction: f32, vertical: bool) -> Rect {
    if vertical {
        let y = rect.top() + rect.height() * fraction;
        Rect::from_center_size(egui::pos2(rect.center().x, y), vec2(rect.width(), 2.0))
    } else {
        let x = rect.left() + rect.width() * fraction;
        Rect::from_center_size(egui::pos2(x, rect.center().y), vec2(2.0, rect.height()))
    }
}
