use egui::{Align, Rect, Sense, Stroke, Ui, UiBuilder, vec2};
use egui_antd::{
    Button, CheckboxStyle, Size, TextKind, Theme, TransferListBody, TransferSide, checkbox,
    checkbox_with, typography,
};

/// Draw the Transfer table with a pane-specific second heading. Example: target rows show Assignment.
pub fn draw<Key: Copy + Ord>(ui: &mut Ui, body: &mut TransferListBody<'_, '_, Key>) -> usize {
    let heading = match body.side {
        TransferSide::Source => "Status",
        TransferSide::Target => "Assignment",
    };
    draw_with_columns(ui, body, heading)
}

/// Render the supplied headings and a virtual window of data rows.
fn draw_with_columns<Key: Copy + Ord>(
    ui: &mut Ui,
    body: &mut TransferListBody<'_, '_, Key>,
    second_heading: &str,
) -> usize {
    let width = ui.available_width();
    let theme = Theme::current(ui);
    let selectable = !body.one_way_target;
    ui.spacing_mut().item_spacing.y = 0.0;
    let header = ui.allocate_exact_size(vec2(width, 39.0), Sense::hover()).0;
    ui.painter().rect_filled(
        header,
        0,
        theme.hover_fill.lerp_to_gamma(theme.surface, 0.5),
    );
    if selectable {
        let mut all = body.counts.selectable > 0 && body.counts.selected == body.counts.selectable;
        let mixed = body.counts.selected > 0 && !all;
        let mut cell = slot(ui, header, 12.0, 24.0);
        let change = cell
            .add_enabled_ui(body.counts.selectable > 0, |ui| {
                checkbox_with(ui, "", &mut all, mixed, CheckboxStyle::default())
                    .accessible_name(format!("Select all table rows {:?}", body.side))
            })
            .inner;
        if change.changed() {
            body.select_all(0..body.items.len(), all);
        }
    }
    let split = rounded_split(width);
    for (offset, end, title) in [(48.0, split, "Name"), (split, width - 8.0, second_heading)] {
        typography(
            &mut slot(ui, header, offset, end - offset),
            TextKind::Strong,
            title,
        );
    }
    ui.spacing_mut().scroll.fade.strength = 0.0;
    if body.items.is_empty() {
        ui.add_space(((ui.available_height() - 70.0) * 0.5).max(0.0));
        egui_antd::empty(ui, "No data");
        return 0;
    }
    let mut painted = 0;
    egui::ScrollArea::vertical()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .max_height(ui.available_height())
        .show_rows(ui, 39.0, body.items.len(), |ui, visible| {
            for index in visible {
                painted += 1;
                draw_row(ui, body, index, width, split, theme);
            }
        });
    painted
}

/// Render one virtual row. Example: clicking a name outside its checkbox toggles the same record.
fn draw_row<Key: Copy + Ord>(
    ui: &mut Ui,
    body: &mut TransferListBody<'_, '_, Key>,
    index: usize,
    width: f32,
    split: f32,
    theme: Theme,
) {
    let item = body.items[index];
    let mut checked = body.selected_keys().contains(&item.key);
    let enabled = !item.disabled && !body.disabled;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 39.0), Sense::hover());
    let content = Rect::from_min_max(rect.min + vec2(42.0, 0.0), rect.max);
    let activation = ui.interact(
        content,
        ui.make_persistent_id(("table row", index)),
        if enabled && !body.one_way_target {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if checked || (enabled && activation.hovered()) {
        let fill = if checked {
            theme.primary.background
        } else {
            theme.disabled_fill
        };
        ui.painter().rect_filled(rect, 0, fill);
    }
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, theme.hover_fill),
    );
    let mut indicator = slot(ui, rect, 12.0, 28.0);
    if !enabled {
        indicator.disable();
    }
    if body.one_way_target {
        if indicator
            .add(Button::new("×").size(Size::Small))
            .accessible_name(format!("Remove {}", item.label))
            .clicked()
        {
            body.remove(index);
        }
    } else if checkbox(&mut indicator, "", &mut checked)
        .accessible_name(format!("Select {}", item.label))
        .changed()
    {
        body.select(index, checked);
    } else if activation.clicked() {
        body.select(index, !checked);
    }
    for (offset, end, value) in [
        (48.0, split, item.label),
        (split, width - 8.0, item.description),
    ] {
        let color = if enabled { theme.text } else { theme.muted };
        egui_antd::paint_text(
            &mut slot(ui, rect, offset, end - offset),
            value,
            egui::FontId::proportional(14.0),
            color,
        );
    }
}

/// Divide the data columns. Example: the status starts around 65% across the pane.
fn rounded_split(width: f32) -> f32 {
    (width * 0.65).round()
}

/// Place and clip a cell inside the row. Example: a narrow status cell cannot overlap its neighbor.
fn slot(ui: &mut Ui, row: Rect, offset: f32, width: f32) -> Ui {
    let rect = Rect::from_min_size(
        row.min + vec2(offset, 0.0),
        vec2(width.max(0.0), row.height()),
    );
    let mut cell = ui.new_child(
        UiBuilder::new()
            .id_salt(("table cell", offset.to_bits()))
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    cell.set_clip_rect(ui.clip_rect().intersect(rect));
    cell
}
