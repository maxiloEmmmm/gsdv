use super::*;

/// Presentation of one controlled Tree row, e.g. a file in a virtualized directory listing.
#[derive(Clone, Copy, Default)]
pub struct TreeItemOptions<'a> {
    /// Number of ancestor indentation slots.
    pub depth: usize,
    /// Optional indent in points, e.g. a file navigator uses a half-height slot per ancestor.
    pub indent: Option<f32>,
    /// Controlled selection highlight.
    pub selected: bool,
    /// Branch expansion state, or None for a leaf.
    pub expanded: Option<bool>,
    /// Optional leading file or status icon.
    pub icon: Option<OfficialIcon>,
    /// Optional semantic foreground for the title and its icon.
    pub color: Option<Color32>,
    /// Color of the icon alone, e.g. a process state; None: the title's.
    pub icon_color: Option<Color32>,
    /// Short secondary annotation aligned to the far edge.
    pub trailing: Option<&'a str>,
    /// A part of `trailing` in a color of its own, e.g. ("Developing", blue) of "7 Developing".
    pub trailing_color: Option<(&'a str, Color32)>,
    /// What stands behind `trailing`, in columns of its own.
    pub end: Option<TreeItemEnd<'a>>,
}

/// The far edge of a row: a short text behind an icon. Example: {text: ">_", icon: a green dot}.
#[derive(Clone, Copy, Debug)]
pub struct TreeItemEnd<'a> {
    /// The text, the same on every row so that it stands in one column.
    pub text: &'a str,
    /// The icon and its color; None leaves its column empty.
    pub icon: Option<(OfficialIcon, Color32)>,
}

impl TreeItemEnd<'_> {
    /// Its width with the icon's column, e.g. for the caller's hit test. Example: ">_" -> 40 points.
    pub fn width(&self, ui: &Ui) -> f32 {
        let metrics = ThemeMetrics::current(ui);
        let font = metrics.font(Size::Small);
        let text = ui
            .painter()
            .layout_no_wrap(self.text.to_owned(), font, Color32::PLACEHOLDER);
        text.rect.width() + metrics.height(Size::Small)
    }
}

/// Points of a title that `trailing` leaves on a row with an [`TreeItemEnd`], about 8 letters.
const TITLE_KEEP: f32 = 64.0;

/// Render one externally managed Tree row. Example: a click on a folder toggles the caller's bool.
pub fn tree_item(ui: &mut Ui, label: &str, options: TreeItemOptions<'_>) -> Response {
    tree_item_with_title(ui, label, options, |_| {})
}

/// Style the laid-out title before painting, e.g. apply per-glyph colors while retaining the Tree hit target.
pub fn tree_item_with_title(
    ui: &mut Ui,
    label: &str,
    options: TreeItemOptions<'_>,
    style_title: impl Fn(&mut std::sync::Arc<egui::Galley>),
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let height = metrics.height(Size::Small);
    let indent = options.indent.unwrap_or(height).max(0.0);
    let size = vec2(ui.available_width().max(1.0), height);
    let color = if ui.is_enabled() {
        options.color.unwrap_or(theme.text)
    } else {
        theme.muted
    };
    let enabled = ui.is_enabled();
    let caret = options.expanded.and_then(|expanded| {
        OfficialIcon::find(
            if expanded {
                "caret-down"
            } else {
                "caret-right"
            },
            IconStyle::Filled,
        )
    });
    // The caret takes the icon's place.
    let icon = options.icon.filter(|_| caret.is_none());
    let slots = usize::from(caret.is_some() || icon.is_some());
    let end_width = options.end.map_or(0.0, |end| end.width(ui));
    let truncated = std::cell::Cell::new(false);
    let render = |painter: &egui::Painter, rect: Rect| {
        // A caller can walk a deeply expanded tree. Skip label layout for rows outside the viewport.
        if !painter.clip_rect().is_positive() {
            return;
        }
        let mut left = rect.left() + options.depth as f32 * indent;
        let mut right = rect.right();
        left += slots as f32 * height;
        let font = metrics.font(Size::Middle);
        let mut title = painter.layout_no_wrap(label.to_owned(), font.clone(), color);
        let mut room = f32::INFINITY;
        if let Some(end) = &options.end {
            painter.text(
                pos2(right, rect.center().y),
                Align2::RIGHT_CENTER,
                end.text,
                metrics.font(Size::Small),
                theme.secondary_text(),
            );
            right -= end_width;
            room = right - left - title.size().x.min(TITLE_KEEP) - 4.0;
        }
        // Shortened to what the title leaves; nothing at all rather than a letter or two.
        if let Some(trailing) = options.trailing.filter(|_| room > 24.0) {
            let quiet = theme.secondary_text();
            let (part, color) = options.trailing_color.unwrap_or(("", quiet));
            let (before, after) = match trailing.split_once(part) {
                Some((before, after)) if !part.is_empty() => (before, after),
                _ => (trailing, ""),
            };
            let mut job = egui::text::LayoutJob::default();
            let colored = &trailing[before.len()..trailing.len() - after.len()];
            for (text, color) in [(before, quiet), (colored, color), (after, quiet)] {
                let format = egui::TextFormat::simple(metrics.font(Size::Small), color);
                job.append(text, 0.0, format);
            }
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            let text = painter.layout_job(job);
            let at = Align2::RIGHT_CENTER.anchor_size(pos2(right, rect.center().y), text.size());
            painter.galley(at.min, text, theme.secondary_text());
            right = at.left() - 4.0;
        }
        if right > left {
            let bounds = Rect::from_min_max(pos2(left, rect.top()), pos2(right, rect.bottom()));
            truncated.set(title.size().x > right - left);
            if truncated.get() {
                let mut job =
                    egui::text::LayoutJob::simple_singleline(label.to_owned(), font, color);
                job.wrap = egui::text::TextWrapping::truncate_at_width(right - left);
                title = painter.layout_job(job);
            }
            let text_bounds =
                Align2::LEFT_CENTER.anchor_size(pos2(left, rect.center().y), title.size());
            if enabled {
                style_title(&mut title);
            }
            painter
                .with_clip_rect(bounds)
                .galley(text_bounds.min, title, color);
        } else {
            truncated.set(!label.is_empty());
        }
    };
    let response = paint_picker_option(
        ui,
        PickerOption {
            label,
            text: None,
            selected: options.selected,
            active: false,
            enabled,
            size,
            padding: 4.0,
            role: Role::TreeItem,
            suffix: None,
        },
        false,
        None,
        None,
        false,
        Some(&render),
    );
    let icon_color = options
        .icon_color
        .filter(|_| ui.is_enabled())
        .unwrap_or(color);
    let small = metrics.font(Size::Middle).size;
    let lead = response.rect.left() + 4.0 + options.depth as f32 * indent + 0.5 * height;
    let tail = response.rect.right() - 4.0 - end_width + 0.5 * height;
    let end = options.end.and_then(|end| end.icon);
    let marks = [
        (caret.map(|icon| (icon, color)), lead, 10.0),
        (icon.map(|icon| (icon, icon_color)), lead, small),
        (end, tail, small),
    ];
    for (icon, x, extent) in marks {
        let Some((icon, color)) = icon else {
            continue;
        };
        let bounds = Rect::from_center_size(pos2(x, response.rect.center().y), Vec2::splat(extent));
        if response.rect.contains_rect(bounds) && ui.is_rect_visible(bounds) {
            icon.paint(ui, bounds, IconColors::solid(color));
        }
    }
    if let Some(expanded) = options.expanded {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_expanded(expanded));
    }
    if truncated.get() {
        crate::tooltip(response, label)
    } else {
        response
    }
}
