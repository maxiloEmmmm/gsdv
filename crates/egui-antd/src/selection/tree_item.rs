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
    /// Keep a slot for the caret before the icon, so a branch shows both and leaves line up.
    pub caret_slot: bool,
    /// Short secondary annotation aligned to the far edge.
    pub trailing: Option<&'a str>,
}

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
    // Without a slot of its own the caret takes the icon's place.
    let icon = options
        .icon
        .filter(|_| options.caret_slot || caret.is_none());
    let icon_slot = usize::from(options.caret_slot);
    let slots = if options.caret_slot {
        2
    } else {
        usize::from(caret.is_some() || icon.is_some())
    };
    let truncated = std::cell::Cell::new(false);
    let render = |painter: &egui::Painter, rect: Rect| {
        // A caller can walk a deeply expanded tree. Skip label layout for rows outside the viewport.
        if !painter.clip_rect().is_positive() {
            return;
        }
        let mut left = rect.left() + options.depth as f32 * indent;
        let mut right = rect.right();
        left += slots as f32 * height;
        if let Some(trailing) = options.trailing {
            let bounds = painter.text(
                pos2(right, rect.center().y),
                Align2::RIGHT_CENTER,
                trailing,
                metrics.font(Size::Small),
                theme.secondary_text(),
            );
            right = bounds.left() - 4.0;
        }
        if right > left {
            let bounds = Rect::from_min_max(pos2(left, rect.top()), pos2(right, rect.bottom()));
            let mut title =
                painter.layout_no_wrap(label.to_owned(), metrics.font(Size::Middle), color);
            let text_bounds =
                Align2::LEFT_CENTER.anchor_size(pos2(left, rect.center().y), title.size());
            if enabled {
                style_title(&mut title);
            }
            painter
                .with_clip_rect(bounds)
                .galley(text_bounds.min, title, color);
            truncated.set(text_bounds.right() > right);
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
    let marks = [
        (caret, 0, 10.0, color),
        (icon, icon_slot, metrics.font(Size::Middle).size, icon_color),
    ];
    for (icon, slot, extent, color) in marks {
        let Some(icon) = icon else {
            continue;
        };
        let start = response.rect.left() + 4.0 + options.depth as f32 * indent;
        let x = start + (slot as f32 + 0.5) * height;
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
