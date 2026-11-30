//! Official avatar size and shape examples.
use egui::Ui;
use egui_antd::{
    AvatarItem, AvatarOptions, AvatarShape, AvatarSize, IconStyle, OfficialIcon, Size, avatar_with,
};

/// Draw the ten icon avatars from the basic example. Example: each row ends with a 14-point icon avatar.
pub(crate) fn basic(ui: &mut Ui) {
    let sizes = [
        AvatarSize::Exact(64.0),
        AvatarSize::Standard(Size::Large),
        AvatarSize::Standard(Size::Middle),
        AvatarSize::Standard(Size::Small),
        AvatarSize::Exact(14.0),
    ];
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::splat(16.0);
        for shape in [AvatarShape::Circle, AvatarShape::Square] {
            ui.horizontal_wrapped(|ui| {
                for size in sizes {
                    avatar_with(
                        ui,
                        AvatarItem {
                            label: "User",
                            icon: OfficialIcon::find("user", IconStyle::Outlined),
                            ..Default::default()
                        },
                        AvatarOptions {
                            size,
                            shape,
                            ..Default::default()
                        },
                    );
                }
            });
        }
    });
}

/// Scale the logo at the six viewport breakpoints. Example: at 1200 points the avatar is 80 points wide.
pub(crate) fn responsive(ui: &mut Ui) {
    avatar_with(
        ui,
        AvatarItem {
            label: "Ant Design",
            icon: OfficialIcon::find("ant-design", IconStyle::Outlined),
            ..Default::default()
        },
        AvatarOptions {
            size: AvatarSize::Responsive(&[
                (0.0, 24.0),
                (576.0, 32.0),
                (768.0, 40.0),
                (992.0, 64.0),
                (1200.0, 80.0),
                (1600.0, 100.0),
            ]),
            ..Default::default()
        },
    );
}
