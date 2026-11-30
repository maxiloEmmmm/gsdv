use std::sync::OnceLock;

use egui::{
    Color32, FontId, Rect, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use egui_antd::{
    Button, ButtonColor, ButtonVariant, CustomIcon, IconOptions, IconStyle, Input, OfficialIcon,
    Size, TextKind, Theme, TwoToneColor, switch, typography,
};

/// Search and selection for the official icon gallery.
#[derive(Clone, Default)]
struct GalleryState {
    /// Variant selected in the style chooser.
    style: IconStyle,
    /// Search terms matched against hyphenated icon names.
    search: String,
    /// Last official icon name copied from a tile.
    copied: Option<&'static str>,
    /// Animate the arrow in the icon options example.
    spin: bool,
    /// Use pink in the local two-tone example.
    custom_tone: bool,
}

/// Browse, search and copy official icons. Example: searching "heart" lists Heart variants in the active style.
pub fn show(ui: &mut Ui) {
    let id = ui.scope_id().with("official icons");
    let mut state = ui
        .data(|data| data.get_temp::<GalleryState>(id))
        .unwrap_or_default();
    let previous_style = state.style;
    ui.horizontal(|ui| {
        for style in IconStyle::ALL {
            let choice =
                Button::new(style.label())
                    .size(Size::Small)
                    .variant(if style == state.style {
                        ButtonVariant::Filled
                    } else {
                        ButtonVariant::Text
                    });
            let choice = if style == state.style {
                choice.color(ButtonColor::Primary)
            } else {
                choice
            };
            if ui.add(choice).clicked() {
                state.style = style;
            }
        }
    });
    official_row(ui, false);
    official_row(ui, true);
    icon_options_example(ui, &mut state);
    custom_icon_example(ui);

    let search = typography(ui, TextKind::Body, "Search icons");
    let search_changed = ui
        .add(
            Input::new(&mut state.search)
                .labelled_by(search.id)
                .placeholder("Search by name")
                .allow_clear("Clear icon search")
                .width(340.0),
        )
        .changed();
    let query = state.search.trim().to_ascii_lowercase().replace(' ', "-");
    let icons: Vec<_> = OfficialIcon::all(state.style)
        .iter()
        .copied()
        .filter(|icon| icon.name().contains(&query))
        .collect();

    let reset_scroll = previous_style != state.style || search_changed;
    if reset_scroll {
        state.copied = None;
    }

    ui.horizontal(|ui| {
        let noun = if icons.len() == 1 { "icon" } else { "icons" };
        typography(ui, TextKind::Secondary, format!("{} {noun}", icons.len()));
        if let Some(name) = state.copied {
            typography(ui, TextKind::Body, format!("Copied {name}"));
        }
    });

    if icons.is_empty() {
        typography(ui, TextKind::Secondary, "No icons match this search");
    } else {
        icon_grid(ui, &icons, &mut state, reset_scroll);
    }
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Show the custom Icon example from Ant Design 6.7.2. The parsed heart and panda stay alive across frames.
pub(super) fn custom_icon_example(ui: &mut Ui) {
    static ICONS: OnceLock<(CustomIcon, CustomIcon)> = OnceLock::new();
    let (heart, panda) = ICONS.get_or_init(|| {
        (
            CustomIcon::from_svg(
                include_str!("../assets/custom-icons/heart.svg"),
                Color32::from_rgb(255, 105, 180),
            )
            .expect("parse Ant Design's heart SVG"),
            CustomIcon::from_svg(
                include_str!("../assets/custom-icons/panda.svg"),
                Color32::BLACK,
            )
            .expect("parse Ant Design's panda SVG"),
        )
    });
    ui.horizontal(|ui| {
        heart.show(ui, 14.0, "Pink heart");
        panda.show(ui, 32.0, "Panda");
        if let Some(home) = OfficialIcon::find("home", IconStyle::Outlined) {
            home.show(ui, 14.0);
            home.show(ui, 14.0);
        }
    });
}

/// Render the visible rows of an adaptive grid. Example: six columns fit within a 740-point viewport.
fn icon_grid(ui: &mut Ui, icons: &[OfficialIcon], state: &mut GalleryState, reset_scroll: bool) {
    let gap = ui.spacing().item_spacing.x;
    let columns = ((ui.available_width() + gap) / (102.0 + gap))
        .floor()
        .max(1.0) as usize;
    let cell_width =
        ((ui.available_width() - (columns - 1) as f32 * gap) / columns as f32).max(1.0);
    let mut scroll = egui::ScrollArea::vertical()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .id_salt("official icon grid")
        .max_height(ui.available_height().min(418.0).max(124.0));
    if reset_scroll {
        scroll = scroll.vertical_scroll_offset(0.0);
    }
    scroll.show_rows(ui, 70.0, icons.len().div_ceil(columns), |ui, rows| {
        for row in rows {
            ui.horizontal(|ui| {
                for icon in &icons[row * columns..((row + 1) * columns).min(icons.len())] {
                    if icon_tile(ui, *icon, cell_width).clicked() {
                        ui.ctx().copy_text(icon.name().into());
                        state.copied = Some(icon.name());
                    }
                }
            });
        }
    });
}

/// Show rotation and local two-tone settings. Example: toggle Spin to animate the angled arrow.
fn icon_options_example(ui: &mut Ui, state: &mut GalleryState) {
    ui.horizontal(|ui| {
        switch(ui, "Spin", &mut state.spin);
        if let Some(arrow) = OfficialIcon::find("arrow-right", IconStyle::Outlined) {
            arrow.show_with(
                ui,
                24.0,
                IconOptions {
                    spin: state.spin,
                    rotate: 45.0,
                    ..Default::default()
                },
            );
        }
        switch(ui, "Custom two-tone color", &mut state.custom_tone);
        if let Some(heart) = OfficialIcon::find("heart", IconStyle::TwoTone) {
            heart.show_with(
                ui,
                24.0,
                IconOptions {
                    two_tone_color: state
                        .custom_tone
                        .then_some(TwoToneColor::Primary(Color32::from_rgb(235, 47, 150))),
                    ..Default::default()
                },
            );
        }
    });
}

/// Draw a tile with visible and accessible names. Example: click "heart" to copy its filename stem.
fn icon_tile(ui: &mut Ui, icon: OfficialIcon, width: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 70.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), icon.name()));
    if response.clicked() {
        response.request_focus();
    }
    let theme = Theme::current(ui);
    let hovered = response.hovered() || response.has_focus();
    ui.painter().rect(
        rect,
        6,
        if hovered {
            theme.primary.background
        } else {
            theme.surface
        },
        Stroke::new(
            1.0,
            if hovered {
                theme.primary.border_hover
            } else {
                theme.border
            },
        ),
        StrokeKind::Inside,
    );

    let glyph = Rect::from_center_size(pos2(rect.center().x, rect.top() + 22.0), Vec2::splat(24.0));
    icon.paint_with(ui, glyph, IconOptions::default(), response.id);

    let name = ui.painter().layout(
        icon.name().into(),
        FontId::proportional(12.0),
        theme.text,
        (width - 10.0).max(1.0),
    );
    let position = pos2(rect.center().x - name.size().x * 0.5, rect.top() + 40.0);
    ui.painter()
        .with_clip_rect(rect.shrink(3.0))
        .galley(position, name, theme.text);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Render the official mixed-style or two-tone Space at its documented 14-point size.
pub(crate) fn official_row(ui: &mut Ui, two_tone: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if two_tone {
            for (name, color) in [
                ("smile", None),
                ("heart", Some(Color32::from_rgb(235, 47, 150))),
                ("check-circle", Some(Color32::from_rgb(82, 196, 26))),
            ] {
                OfficialIcon::find(name, IconStyle::TwoTone)
                    .unwrap()
                    .show_with(
                        ui,
                        14.0,
                        IconOptions {
                            two_tone_color: color.map(TwoToneColor::Primary),
                            ..Default::default()
                        },
                    );
            }
        } else {
            for (name, style, spin, rotate) in [
                ("home", IconStyle::Outlined, false, 0.0),
                ("setting", IconStyle::Filled, false, 0.0),
                ("smile", IconStyle::Outlined, false, 0.0),
                ("sync", IconStyle::Outlined, true, 0.0),
                ("smile", IconStyle::Outlined, false, 180.0),
                ("loading", IconStyle::Outlined, false, 0.0),
            ] {
                OfficialIcon::find(name, style).unwrap().show_with(
                    ui,
                    14.0,
                    IconOptions {
                        spin,
                        rotate,
                        ..Default::default()
                    },
                );
            }
        }
    });
}
