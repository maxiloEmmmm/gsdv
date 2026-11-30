use egui::{Align, Color32, Id, Rect, Ui};
use egui_antd::{
    Button, ButtonColor, ButtonGradient, ButtonShape, ButtonStyle, ButtonVariant, DividerOptions,
    DropdownItem, DropdownSplitOptions, IconPlacement, IconStyle, OfficialIcon, RadioButtonItem,
    Size, Theme, divider_with, dropdown_split, radio_buttons, tooltip,
};

/// A gradient example's actionable button.
pub const GRADIENT_LABEL: &str = "Gradient Button";

/// Draw the official gradient on a large primary button beside a neutral button.
pub fn gradient(ui: &mut Ui) -> egui::Response {
    ui.horizontal(|ui| {
        let mut button =
            Button::primary(GRADIENT_LABEL)
                .size(Size::Large)
                .gradient(ButtonGradient {
                    start: Color32::from_rgb(98, 83, 225),
                    end: Color32::from_rgb(4, 190, 254),
                    angle: 135.0,
                });
        if let Some(icon) = OfficialIcon::find("ant-design", IconStyle::Outlined) {
            button = button.icon(icon, IconPlacement::Start);
        }
        let response = ui.add(button);
        ui.add(Button::new("Button").size(Size::Large));
        response
    })
    .inner
}

/// Draw independently actionable buttons and a joined dropdown. Example: select `2nd item` from Actions.
pub fn multiple(ui: &mut Ui) -> Option<usize> {
    ui.add(Button::primary("primary"));
    ui.add(Button::new("secondary"));
    let items = ["1st item", "2nd item", "3rd item"].map(DropdownItem::new);
    dropdown_split(ui, "Actions", &items, DropdownSplitOptions::default()).1
}

/// Draw the documented white and charcoal semantic appearance and return their bounds.
pub fn styles(ui: &mut Ui) -> [Rect; 2] {
    let theme = Theme::current(ui);
    let style = ButtonStyle {
        radius: Some(6),
        border: Some(theme.border),
        padding_x: Some(17.0),
        padding_y: Some(9.0),
        ..Default::default()
    };
    ui.horizontal(|ui| {
        let object = ui.add(Button::new("Object").style(ButtonStyle {
            shadow: Some(egui::epaint::Shadow {
                offset: [0, 1],
                blur: 2,
                spread: 0,
                color: Color32::from_black_alpha(13),
            }),
            ..style
        }));
        let function = ui.add(Button::primary("Function").style(ButtonStyle {
            fill: Some(Color32::from_gray(23)),
            text: Some(Color32::WHITE),
            ..style
        }));
        [object.rect, function.rect]
    })
    .inner
}

/// Change the icon side for a set of Ant Design search actions.
pub fn icon_placement(ui: &mut Ui, selected: &mut usize) {
    let id = Id::new("button icon placement");
    let choices = ["start", "end"].map(RadioButtonItem::new);
    radio_buttons(
        ui,
        id,
        "Icon placement",
        &choices,
        selected,
        Default::default(),
    );
    preview_divider(ui);
    let search = OfficialIcon::find("search", IconStyle::Outlined).expect("official search icon");
    let placement = if *selected == 0 {
        IconPlacement::Start
    } else {
        IconPlacement::End
    };
    for (row, variants) in [
        [
            (ButtonColor::Primary, ButtonVariant::Solid),
            (ButtonColor::Default, ButtonVariant::Outlined),
        ],
        [
            (ButtonColor::Default, ButtonVariant::Text),
            (ButtonColor::Default, ButtonVariant::Dashed),
        ],
    ]
    .into_iter()
    .enumerate()
    {
        ui.horizontal_wrapped(|ui| {
            for (index, (color, variant)) in variants.into_iter().enumerate() {
                let outline = if row == 1 && index == 0 {
                    ButtonVariant::Outlined
                } else {
                    variant
                };
                let name = format!("Search icon {} {}", row + 1, index + 1);
                let action = ui.add(
                    Button::icon_only(name, search)
                        .color(color)
                        .variant(outline)
                        .shape(ButtonShape::Circle),
                );
                tooltip(action, "search");
                if row == 0 && index == 0 {
                    ui.add(Button::primary("A").shape(ButtonShape::Circle));
                }
                ui.add(
                    Button::new("Search")
                        .color(color)
                        .variant(variant)
                        .icon(search, placement),
                );
            }
            if row == 1 {
                if ui
                    .add(Button::icon_only("Search website", search))
                    .clicked()
                {
                    ui.ctx()
                        .open_url(egui::OpenUrl::new_tab("https://www.google.com"));
                }
                ui.add(
                    Button::primary("Loading")
                        .loading(true)
                        .icon_placement(placement),
                );
            }
        });
    }
}

/// Switch the same primary, outlined, dashed, link and download controls between three sizes.
pub fn sizes(ui: &mut Ui, selected: &mut usize) {
    let choices = ["Large", "Medium", "Small"].map(RadioButtonItem::new);
    radio_buttons(
        ui,
        Id::new("button sizes"),
        "Button size",
        &choices,
        selected,
        Default::default(),
    );
    preview_divider(ui);
    let size = [Size::Large, Size::Middle, Size::Small][*selected];
    ui.horizontal_wrapped(|ui| {
        ui.add(Button::primary("Primary").size(size));
        ui.add(Button::new("Default").size(size));
        ui.add(
            Button::new("Dashed")
                .variant(ButtonVariant::Dashed)
                .size(size),
        );
    });
    ui.add(Button::new("Link").variant(ButtonVariant::Link).size(size));
    let download =
        OfficialIcon::find("download", IconStyle::Outlined).expect("official download icon");
    ui.horizontal_wrapped(|ui| {
        for (name, shape) in [
            ("Square download", ButtonShape::Default),
            ("Circle download", ButtonShape::Circle),
            ("Round download", ButtonShape::Round),
        ] {
            ui.add(
                Button::icon_only(name, download)
                    .color(ButtonColor::Primary)
                    .variant(ButtonVariant::Solid)
                    .size(size)
                    .shape(shape),
            );
        }
        ui.add(
            Button::primary("Download")
                .size(size)
                .shape(ButtonShape::Round)
                .icon(download, IconPlacement::Start),
        );
        ui.add(
            Button::primary("Download")
                .size(size)
                .icon(download, IconPlacement::Start),
        );
    });
}

/// Render all four documented Ghost treatments against the example background.
pub fn ghost(ui: &mut Ui) {
    egui::Frame::new()
        .fill(Color32::from_rgb(190, 200, 200))
        .inner_margin(16)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(Button::primary("Primary").ghost(true));
                ui.add(Button::new("Default").ghost(true));
                ui.add(
                    Button::new("Dashed")
                        .variant(ButtonVariant::Dashed)
                        .ghost(true),
                );
                ui.add(
                    Button::primary("Danger")
                        .color(ButtonColor::Danger)
                        .ghost(true),
                );
            });
        });
}

/// Draw the official left-aligned plain Preview divider beside its caption.
fn preview_divider(ui: &mut Ui) {
    divider_with(
        ui,
        DividerOptions {
            title: Some("Preview"),
            placement: Align::Min,
            plain: true,
            ..Default::default()
        },
    );
}

/// Draw gradient, compact actions and style examples in the gallery.
pub fn show(ui: &mut Ui) {
    gradient(ui);
    ui.add_space(8.0);
    multiple(ui);
    let _ = styles(ui);
    let size_id = ui.id().with("official button size");
    let icon_id = ui.id().with("official button icon side");
    let mut size = ui.data(|data| data.get_temp::<usize>(size_id)).unwrap_or(0);
    let mut side = ui.data(|data| data.get_temp::<usize>(icon_id)).unwrap_or(1);
    sizes(ui, &mut size);
    icon_placement(ui, &mut side);
    ghost(ui);
    ui.data_mut(|data| {
        data.insert_temp(size_id, size);
        data.insert_temp(icon_id, side);
    });
}
