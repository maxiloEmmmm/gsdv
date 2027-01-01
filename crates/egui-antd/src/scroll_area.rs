//! Scrollable content with the Ant overlay scrollbar shared by virtual tables.

use std::ops::Range;

use egui::{AsIdSalt, IdSalt, ScrollArea, Ui, Vec2b, scroll_area::ScrollAreaOutput};

use crate::scrollbar::{ScrollAxis, overlay_scrollbar_paint, scrollbar_input};

/// A clipped viewport with wheel, touch, keyboard, and Ant scrollbar navigation.
pub struct AntScrollArea {
    /// Layout and scroll physics provided by egui with its native painting disabled.
    area: ScrollArea,
    /// Stable salt for storing a thumb drag until the content is next laid out.
    salt: IdSalt,
    /// Directions that can display an overlay scrollbar.
    axes: Vec2b,
    /// Whether to draw interactive bars over the viewport.
    show_bars: bool,
}

impl AntScrollArea {
    /// Scroll vertically, for example through settings.
    pub fn vertical() -> Self {
        Self::new(Vec2b::new(false, true))
    }

    /// Scroll horizontally, for example through a tab strip.
    pub fn horizontal() -> Self {
        Self::new(Vec2b::new(true, false))
    }

    /// Scroll in both directions, for example through a wide outline tree.
    pub fn both() -> Self {
        Self::new(Vec2b::TRUE)
    }

    /// Create the underlying viewport, for example vertical only.
    fn new(axes: Vec2b) -> Self {
        Self {
            area: ScrollArea::new(axes)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden),
            salt: IdSalt::new("scroll_area"),
            axes,
            show_bars: true,
        }
    }

    /// Keep each pane's scroll position independent, for example by document ID.
    pub fn id_salt(mut self, salt: impl AsIdSalt) -> Self {
        self.salt = IdSalt::new(&salt);
        self.area = self.area.id_salt(salt);
        self
    }

    /// Limit the visible height, for example to 240 points in a popup.
    pub fn max_height(mut self, height: f32) -> Self {
        self.area = self.area.max_height(height);
        self
    }

    /// Show content taller than the space at hand at up to `height` before it scrolls. Example: a
    /// menu that got one entry more -> it grows instead of scrolling by a row.
    pub fn min_scrolled_height(mut self, height: f32) -> Self {
        self.area = self.area.min_scrolled_height(height);
        self
    }

    /// Limit the visible width, for example to the hosting side panel.
    pub fn max_width(mut self, width: f32) -> Self {
        self.area = self.area.max_width(width);
        self
    }

    /// Jump to a prepared line, for example the next diff block.
    pub fn vertical_scroll_offset(mut self, offset: f32) -> Self {
        self.area = self.area.vertical_scroll_offset(offset);
        self
    }

    /// Allow either dimension to fit small content, for example a short list.
    pub fn auto_shrink(mut self, shrink: impl Into<Vec2b>) -> Self {
        self.area = self.area.auto_shrink(shrink);
        self
    }

    /// Follow appended content while at the bottom, for example a notification log.
    pub fn stick_to_bottom(mut self, stick: bool) -> Self {
        self.area = self.area.stick_to_bottom(stick);
        self
    }

    /// Choose what scrolls, for example the wheel and the bar but no drag of the content.
    pub fn scroll_source(mut self, source: egui::scroll_area::ScrollSource) -> Self {
        self.area = self.area.scroll_source(source);
        self
    }

    /// Hide both overlays on compact surfaces, for example horizontally scrolling tabs.
    pub fn show_scrollbars(mut self, show: bool) -> Self {
        self.show_bars = show;
        self
    }

    /// Lay out scrollable content, for example a group of form controls.
    pub fn show<R>(self, ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> ScrollAreaOutput<R> {
        self.show_with(ui, |area, ui| area.show(ui, contents))
    }

    /// Lay out content that knows which part of it shows, for example a long document that skips the
    /// blocks outside.
    pub fn show_viewport<R>(
        self,
        ui: &mut Ui,
        contents: impl FnOnce(&mut Ui, egui::Rect) -> R,
    ) -> ScrollAreaOutput<R> {
        self.show_with(ui, |area, ui| area.show_viewport(ui, contents))
    }

    /// Lay out only visible fixed-height rows, for example a long font list.
    pub fn show_rows<R>(
        self,
        ui: &mut Ui,
        row_height: f32,
        count: usize,
        rows: impl FnOnce(&mut Ui, Range<usize>) -> R,
    ) -> ScrollAreaOutput<R> {
        self.show_with(ui, |area, ui| area.show_rows(ui, row_height, count, rows))
    }

    /// Lay out clipped content before registering the overlay, so a full-width row beneath
    /// the track cannot intercept a thumb drag. Example: dragging beside a button scrolls it.
    fn show_with<R>(
        self,
        ui: &mut Ui,
        show: impl FnOnce(ScrollArea, &mut Ui) -> ScrollAreaOutput<R>,
    ) -> ScrollAreaOutput<R> {
        let id = ui.make_persistent_id(self.salt);
        let mut area = self.area;
        let axes = [
            (ScrollAxis::Horizontal, "Scroll horizontally"),
            (ScrollAxis::Vertical, "Scroll vertically"),
        ];
        for (index, (_, label)) in axes.iter().enumerate() {
            if self.show_bars
                && self.axes[index]
                && let Some(offset) =
                    ui.data_mut(|data| data.remove_temp::<f32>(id.with((label, "next"))))
            {
                area = if index == 0 {
                    area.horizontal_scroll_offset(offset)
                } else {
                    area.stick_to_bottom(false).vertical_scroll_offset(offset)
                };
            }
        }
        let fade = ui.spacing().scroll.fade.strength;
        if fade != 0.0 {
            ui.spacing_mut().scroll.fade.strength = 0.0;
        }
        let output = show(area, ui);
        if fade != 0.0 {
            ui.spacing_mut().scroll.fade.strength = fade;
        }
        for (index, (axis, label)) in axes.iter().enumerate() {
            if !self.show_bars || !self.axes[index] {
                continue;
            }
            let track_id = id.with(label);
            let offset = output.state.clamped_offset()[index];
            overlay_scrollbar_paint(
                ui,
                track_id,
                output.inner_rect,
                output.content_size[index],
                offset,
                *axis,
            );
            if let Some(next) = scrollbar_input(ui, track_id, *axis, label)
                && (next - offset).abs() > 0.01
            {
                ui.data_mut(|data| data.insert_temp(id.with((label, "next")), next));
                ui.ctx().request_repaint();
            }
        }
        output
    }
}
