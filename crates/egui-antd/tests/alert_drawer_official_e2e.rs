use std::{env, fs, path::PathBuf};

use egui::{Color32, Id, Role, Ui};
use egui_antd::{
    AlertOptions, AlertVariant, Button, ButtonColor, ButtonVariant, ConfigProvider, DialogAction,
    DialogClosePlacement, DialogOptions, DrawerPlacement, DrawerPresentation, DrawerResizeOptions,
    ListyViewport, SelectMode, Size, Status, TextKind, Theme, alert_controlled, alert_loop_banner,
    alert_with, drawer_loading, drawer_resizable, drawer_with, select_with, switch, typography,
};
use egui_kittest::{Harness, kittest::Queryable};

/// Show a failed operation as an Alert on the next frame. Example: a failed command replaces its trigger.
#[test]
fn alert_official_error_fallback() {
    let mut harness = canvas(
        |ui, operation: &mut Result<(), &'static str>| match operation {
            Ok(()) => {
                if ui
                    .add(Button::new("Click to throw an error").color(ButtonColor::Danger))
                    .clicked()
                {
                    *operation = Err("Error: An Uncaught Error");
                }
            }
            Err(error) => {
                alert_with(
                    ui,
                    error,
                    Some("    at operation\n    at command\n    at app"),
                    AlertOptions {
                        status: Status::Error,
                        ..Default::default()
                    },
                    |_| (),
                );
            }
        },
        Ok(()),
    );
    capture(&mut harness, "alert", "error-boundary");
    harness.get_by_label("Click to throw an error").click();
    harness.run_steps(4);
    assert!(harness.state().is_err());
    assert!(harness.query_by_label("Click to throw an error").is_none());
    harness.get_by_label("Error: An Uncaught Error");
    capture(&mut harness, "alert", "error-boundary-fallback");
}

/// Input state retained when the official account Drawer closes.
#[derive(Default)]
struct DrawerAccount {
    /// Controlled visibility of the Drawer.
    open: bool,
    /// Typed account name.
    name: String,
    /// Typed domain segment between two fixed add-ons.
    url: String,
    /// Fourth row textarea.
    description: String,
    /// Owner, Type and Approver choices in form order.
    choices: [Option<usize>; 3],
    /// Start and end dates for DateTime.
    dates: [Option<egui_antd::Date>; 2],
    /// Whether the header's Submit button ran.
    submitted: bool,
}

/// Exercise the Drawer with independently interactive inputs, popup Select and header actions.
#[test]
fn drawer_official_account_form() {
    use egui_antd::{IconPlacement, IconStyle, OfficialIcon};

    let mut harness = canvas(
        |ui, account: &mut DrawerAccount| {
            let plus = OfficialIcon::find("plus", IconStyle::Outlined).unwrap();
            account.open |= ui
                .add(Button::primary("New account").icon(plus, IconPlacement::Start))
                .clicked();
            if let Some(result) = drawer_with(
                ui.ctx(),
                Id::unique("account Drawer"),
                &mut account.open,
                "Create a new account",
                DrawerPlacement::Right,
                DialogOptions {
                    size: 720.0,
                    extra: Some(account_actions),
                    ..Default::default()
                },
                DrawerPresentation::default(),
                |ui| {
                    account_fields(
                        ui,
                        &mut account.name,
                        &mut account.url,
                        &mut account.description,
                        &mut account.choices,
                        &mut account.dates,
                    )
                },
            ) {
                account.submitted |= result.action == Some(DialogAction::Confirm);
            }
        },
        DrawerAccount::default(),
    );
    harness.get_by_label("New account").click();
    harness.run_steps(8);
    capture(&mut harness, "drawer", "form-in-drawer");
    for (label, value) in [("Name", "Lily"), ("Url", "antdesign")] {
        let field = harness.get_by_role_and_label(Role::TextInput, label);
        field.click();
        field.type_text(value);
        harness.run_steps(4);
    }
    harness
        .get_by_role_and_label(Role::ComboBox, "Owner")
        .click();
    harness.run_steps(6);
    capture(&mut harness, "drawer", "form-in-drawer-owner");
    harness.get_by_label("Xiaoxiao Fu").click();
    harness.run_steps(4);
    let description = harness.get_by_role_and_label(Role::MultilineTextInput, "Description");
    description.click();
    description.type_text("Ant Design account");
    harness.run_steps(4);
    capture(&mut harness, "drawer", "form-in-drawer-filled");
    harness.get_by_label("Submit").click();
    harness.run_steps(8);
    let account = harness.state();
    assert!(!account.open && account.submitted);
    assert_eq!(account.name, "Lily");
    assert_eq!(account.url, "antdesign");
    assert_eq!(account.choices[0], Some(0));
    assert_eq!(account.description, "Ant Design account");
}

/// Draw Cancel and Submit at the header's trailing edge. Example: Submit returns Confirm.
fn account_actions(ui: &mut Ui) -> Option<DialogAction> {
    let submit = ui.add(Button::primary("Submit")).clicked();
    let cancel = ui.add(Button::new("Cancel")).clicked();
    submit
        .then_some(DialogAction::Confirm)
        .or(cancel.then_some(DialogAction::Cancel))
}

/// Lay out the official account form. Example: URL is drawn as a joined three-part control.
fn account_fields(
    ui: &mut Ui,
    name: &mut String,
    url: &mut String,
    description: &mut String,
    choices: &mut [Option<usize>; 3],
    dates: &mut [Option<egui_antd::Date>; 2],
) {
    use egui_antd::{
        Date, DatePickerOptions, FormLayoutOptions, FormRequiredMark, Input, SpaceCompactOptions,
        TemporalFieldOptions, date_range_picker, form_field_with, form_with_layout, grid,
        space_addon, space_compact,
    };

    let options = FormLayoutOptions {
        required_mark: FormRequiredMark::Hidden,
        ..Default::default()
    };
    form_with_layout(ui, Id::unique("drawer account fields"), options, |ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        grid(ui, 2, |columns| {
            form_field_with(
                &mut columns[0],
                "Name",
                true,
                &[],
                options,
                None,
                |ui, id, status| {
                    ui.add(
                        Input::new(name)
                            .placeholder("Please enter user name")
                            .labelled_by(id)
                            .status(status)
                            .width(ui.available_width()),
                    );
                },
            );
            form_field_with(
                &mut columns[1],
                "Url",
                true,
                &[],
                options,
                None,
                |ui, id, status| {
                    let width = (ui.available_width() - 151.0).max(60.0);
                    space_compact(
                        ui,
                        3,
                        SpaceCompactOptions::default(),
                        |index, ui| match index {
                            0 => {
                                space_addon(ui, "http://", Default::default());
                            }
                            1 => {
                                ui.add(
                                    Input::new(url)
                                        .placeholder("Please enter url")
                                        .labelled_by(id)
                                        .status(status)
                                        .width(width),
                                );
                            }
                            _ => {
                                space_addon(ui, ".com", Default::default());
                            }
                        },
                    );
                },
            );
        });
        grid(ui, 2, |columns| {
            account_select(
                &mut columns[0],
                "Owner",
                "Please select an owner",
                ["Xiaoxiao Fu", "Maomao Zhou"],
                &mut choices[0],
                options,
            );
            account_select(
                &mut columns[1],
                "Type",
                "Please choose the type",
                ["private", "public"],
                &mut choices[1],
                options,
            );
        });
        grid(ui, 2, |columns| {
            account_select(
                &mut columns[0],
                "Approver",
                "Please choose the approver",
                ["Jack Ma", "Tom Liu"],
                &mut choices[2],
                options,
            );
            form_field_with(
                &mut columns[1],
                "DateTime",
                true,
                &[],
                options,
                None,
                |ui, id, status| {
                    date_range_picker(
                        ui,
                        id,
                        ["Start date", "End date"],
                        Date::from_ymd_opt(2026, 11, 1).unwrap(),
                        dates,
                        DatePickerOptions {
                            field: TemporalFieldOptions {
                                width: Some(ui.available_width()),
                                status,
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    );
                },
            );
        });
        form_field_with(
            ui,
            "Description",
            true,
            &[],
            options,
            None,
            |ui, id, status| {
                ui.add(
                    Input::new(description)
                        .placeholder("please enter url description")
                        .labelled_by(id)
                        .status(status)
                        .width(ui.available_width())
                        .multiline(4),
                );
            },
        );
    });
}

/// Draw an account Select inside its Form.Item. Example: owner 0 selects Xiaoxiao Fu.
fn account_select(
    ui: &mut Ui,
    label: &str,
    placeholder: &str,
    items: [&str; 2],
    selected: &mut Option<usize>,
    options: egui_antd::FormLayoutOptions,
) {
    use egui_antd::{OptionItem, SelectOptions, SelectPresentation, form_field_with};

    form_field_with(ui, label, true, &[], options, None, |ui, id, status| {
        let items = items.map(|label| OptionItem {
            label,
            enabled: true,
        });
        select_with(
            ui,
            id,
            label,
            &items,
            SelectMode::Single(selected),
            SelectOptions {
                show_label: false,
                presentation: SelectPresentation {
                    field_width: Some(ui.available_width()),
                    status,
                    ..Default::default()
                },
                placeholder,
                ..Default::default()
            },
        );
    });
}

/// Open a titleless Drawer from a virtual list and read a profile across its scrollable sections.
#[test]
fn drawer_official_profile() {
    use egui_antd::{
        AvatarItem, AvatarOptions, ListyOptions, avatar_with, listy_with, typography_link,
    };

    let mut harness = canvas(
        |ui, state: &mut (bool, Option<egui::TextureHandle>)| {
            let (open, stored_avatar) = state;
            if stored_avatar.is_none() {
                *stored_avatar = drawer_profile_avatar(ui.ctx());
            }
            let profile = AvatarItem {
                label: "L",
                image: stored_avatar.as_ref().map(egui::TextureHandle::id),
                ..Default::default()
            };
            egui::Frame::new()
                .stroke(egui::Stroke::new(1.0, Color32::from_gray(217)))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(16, 0))
                .show(ui, |ui| {
                    listy_with(
                        ui,
                        Id::unique("Profiles"),
                        2,
                        ListyOptions {
                            viewport_height: 136.0,
                            row_height: 68.0,
                            ..Default::default()
                        },
                        ListyViewport::default(),
                        |ui, _| {
                            ui.horizontal_centered(|ui| {
                                avatar_with(ui, profile, AvatarOptions::default());
                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    typography_link(
                                        ui,
                                        "Lily",
                                        "https://ant.design/index-cn",
                                        false,
                                    );
                                    typography(ui, TextKind::Secondary, "Progresser XTech");
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        *open |= ui
                                            .add(
                                                Button::new("View Profile")
                                                    .variant(ButtonVariant::Link),
                                            )
                                            .clicked();
                                    },
                                );
                            });
                        },
                    )
                    .y;
                });
            drawer_with(
                ui.ctx(),
                Id::unique("Profile drawer"),
                open,
                "",
                DrawerPlacement::Right,
                DialogOptions {
                    size: 640.0,
                    close_label: None,
                    ..Default::default()
                },
                DrawerPresentation::default(),
                |ui| {
                    ui.add_space(12.0);
                    typography(ui, TextKind::Body, "User Profile");
                    ui.add_space(22.0);
                    typography(ui, TextKind::Body, "Personal");
                    ui.add_space(24.0);
                    profile_row(
                        ui,
                        [("Full Name", "Lily"), ("Account", "AntDesign@example.com")],
                    );
                    profile_row(ui, [("City", "HangZhou"), ("Country", "China🇨🇳")]);
                    profile_row(ui, [("Birthday", "February 2,1900"), ("Website", "-")]);
                    profile_field(
                        ui,
                        "Message",
                        "Make things as simple as possible but no simpler.",
                    );
                    egui_antd::divider(ui, None);
                    typography(ui, TextKind::Body, "Company");
                    ui.add_space(24.0);
                    profile_row(
                        ui,
                        [("Position", "Programmer"), ("Responsibilities", "Coding")],
                    );
                    profile_row(ui, [("Department", "XTech"), ("Supervisor", "Lin")]);
                    profile_field(
                        ui,
                        "Skills",
                        "C / C + +, data structures, software engineering, operating systems, computer networks, databases, compiler theory, computer architecture, Microcomputer Principle and Interface Technology, Computer English, Java, ASP, etc.",
                    );
                    egui_antd::divider(ui, None);
                    typography(ui, TextKind::Body, "Contacts");
                    ui.add_space(24.0);
                    profile_row(
                        ui,
                        [
                            ("Email", "AntDesign@example.com"),
                            ("Phone Number", "+86 181 0000 0000"),
                        ],
                    );
                    typography_link(
                        ui,
                        "github.com/ant-design/ant-design",
                        "https://github.com/ant-design/ant-design",
                        true,
                    );
                },
            );
        },
        (false, None),
    );
    harness
        .query_all_by_label("View Profile")
        .next()
        .unwrap()
        .click();
    harness.run_steps(8);
    assert!(harness.state().0);
    harness.get_by_label("User Profile");
    harness.get_by_label("Company");
    capture(&mut harness, "drawer", "user-profile");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(8);
    assert!(!harness.state().0);
}

/// Read the public profile avatar used by the local browser fixture when available.
fn drawer_profile_avatar(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/egui-antd/reference/antd-6.7.2/official-profile-avatar.png");
    let bytes = fs::read(file).ok()?;
    let rgba = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    );
    Some(ctx.load_texture(
        "Official Drawer profile avatar",
        image,
        egui::TextureOptions::LINEAR,
    ))
}

/// Draw two profile entries in a half-width row. Example: City and Country share a line.
fn profile_row(ui: &mut Ui, fields: [(&str, &str); 2]) {
    egui_antd::grid(ui, 2, |columns| {
        for (column, (label, value)) in columns.iter_mut().zip(fields) {
            profile_field(column, label, value);
        }
    });
    ui.add_space(28.0);
}

/// Draw a label followed by its profile value. Example: City: HangZhou.
fn profile_field(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        typography(ui, TextKind::Body, format!("{label}:"));
        typography(ui, TextKind::Secondary, value);
    });
}

/// Apply per-section appearance, invoke a styled footer action and verify the resulting stack.
#[test]
fn drawer_official_semantic_styles() {
    use egui_antd::{DrawerPresentation, DrawerStyle, drawer_with};

    let mut harness = canvas(
        |ui, open: &mut (bool, bool)| {
            ui.horizontal(|ui| {
                open.0 |= ui.add(Button::new("Open Style Drawer")).clicked();
                open.1 |= ui.add(Button::primary("Open Function Drawer")).clicked();
            });
            if let Some(result) = drawer_with(
                ui.ctx(),
                Id::unique("function drawer"),
                &mut open.1,
                "Custom Function drawer",
                DrawerPlacement::Right,
                DialogOptions {
                    size: 500.0,
                    mask_blur: true,
                    footer_render: Some(style_drawer_actions),
                    defer_confirm_close: true,
                    ..Default::default()
                },
                DrawerPresentation {
                    style: DrawerStyle {
                        header_padding: Some(egui::Margin::same(16)),
                        body_padding: Some(egui::Margin::same(16)),
                        footer_padding: Some(egui::Margin::symmetric(10, 16)),
                        footer_background: Some(Color32::from_gray(250)),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                style_drawer_content,
            ) {
                open.0 |= result.action == Some(DialogAction::Confirm);
            }
            drawer_with(
                ui.ctx(),
                Id::unique("gradient drawer"),
                &mut open.0,
                "Custom Style Drawer",
                DrawerPlacement::Right,
                DialogOptions {
                    size: 500.0,
                    ..Default::default()
                },
                DrawerPresentation {
                    style: DrawerStyle {
                        mask_gradient: Some([
                            Color32::from_rgba_unmultiplied(21, 21, 22, 51),
                            Color32::from_rgb(24, 24, 27),
                        ]),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                style_drawer_content,
            );
        },
        (false, false),
    );
    harness.get_by_label("Open Style Drawer").click();
    harness.run_steps(8);
    let gradient = capture(&mut harness, "drawer", "style-class");
    assert!(gradient.get_pixel(100, 200).0[0] > gradient.get_pixel(100, 620).0[0]);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(8);
    harness.get_by_label("Open Function Drawer").click();
    harness.run_steps(8);
    let function = capture(&mut harness, "drawer", "style-class-function");
    assert_eq!(function.get_pixel(550, 625).0, [250, 250, 250, 255]);
    assert_eq!(function.get_pixel(550, 500).0, [255; 4]);
    assert!(harness.get_by_label("Submit").rect().center().y > 600.0);
    assert!(
        harness
            .get_by_label("🎨 Powerful theme customization in every detail.")
            .rect()
            .top()
            < 350.0
    );
    harness.get_by_label("Submit").click();
    harness.run_steps(8);
    assert_eq!(*harness.state(), (true, true));
    capture(&mut harness, "drawer", "style-class-stacked");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(8);
    assert_eq!(*harness.state(), (false, true));
    harness.get_by_label("Cancel").click();
    harness.run_steps(8);
    assert_eq!(*harness.state(), (false, false));
}

/// Draw the customized footer. Example: Submit opens the other Drawer while retaining this one.
fn style_drawer_actions(ui: &mut Ui) -> Option<DialogAction> {
    use egui_antd::ButtonStyle;

    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let submit = ui
            .add(Button::primary("Submit").style(ButtonStyle {
                fill: Some(Color32::from_gray(23)),
                ..Default::default()
            }))
            .clicked();
        let cancel = ui
            .add(Button::new("Cancel").style(ButtonStyle {
                border: Some(Color32::from_gray(204)),
                text: Some(Color32::from_gray(23)),
                ..Default::default()
            }))
            .clicked();
        submit
            .then_some(DialogAction::Confirm)
            .or(cancel.then_some(DialogAction::Cancel))
    })
    .inner
}

/// Paint the same demonstration copy at a 28-point line height in both styled drawers.
fn style_drawer_content(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
    for text in [
        "Following the Ant Design specification, we developed a React UI library antd that contains a set of high quality components and demos for building rich, interactive user interfaces.",
        "🌈 Enterprise-class UI designed for web applications.",
        "📦 A set of high-quality React components out of the box.",
        "🛡 Written in TypeScript with predictable static types.",
        "⚙️ Whole package of design resources and development tools.",
        "🌍 Internationalization support for dozens of languages.",
        "🎨 Powerful theme customization in every detail.",
    ] {
        let height = typography(ui, TextKind::Body, text).rect.height();
        ui.add_space((height / 22.0).round() * 6.0);
    }
}

/// Exercise a nested Drawer, its parent's 180-point displacement, and Escape routing.
#[test]
fn drawer_official_nested_push_and_restore() {
    use egui_antd::{DrawerPresentation, drawer_with};

    let mut harness = canvas(
        |ui, state: &mut (bool, bool)| {
            state.0 |= ui.add(Button::primary("Open drawer")).clicked();
            drawer_with(
                ui.ctx(),
                Id::unique("parent drawer"),
                &mut state.0,
                "Multi-level drawer",
                DrawerPlacement::Right,
                DialogOptions {
                    size: 520.0,
                    close_label: None,
                    ..Default::default()
                },
                DrawerPresentation {
                    child_open: state.1,
                    ..Default::default()
                },
                |ui| {
                    state.1 |= ui.add(Button::primary("Two-level drawer")).clicked();
                    drawer_with(
                        ui.ctx(),
                        Id::unique("child drawer"),
                        &mut state.1,
                        "Two-level Drawer",
                        DrawerPlacement::Right,
                        DialogOptions {
                            size: 320.0,
                            close_label: None,
                            ..Default::default()
                        },
                        DrawerPresentation::default(),
                        |ui| {
                            typography(ui, TextKind::Body, "This is two-level drawer");
                        },
                    );
                },
            );
        },
        (false, false),
    );
    harness.get_by_label("Open drawer").click();
    harness.run_steps(8);
    let start = harness.get_by_label("Multi-level drawer").rect().left();
    capture(&mut harness, "drawer", "multi-level-drawer");
    harness.get_by_label("Two-level drawer").click();
    harness.run_steps(9);
    let moved = harness.get_by_label("Multi-level drawer").rect().left();
    assert!((start - moved - 180.0).abs() <= 1.0, "{start} -> {moved}");
    harness.get_by_label("This is two-level drawer");
    capture(&mut harness, "drawer", "multi-level-drawer-child");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(9);
    assert_eq!(*harness.state(), (true, false));
    assert_eq!(
        harness.get_by_label("Multi-level drawer").rect().left(),
        start
    );
}

/// Verify an inline Drawer clips to its container and still lets outside UI receive clicks.
#[test]
fn drawer_official_inline_container() {
    use egui_antd::{DrawerPresentation, drawer_with};

    let mut harness = canvas(
        |ui, state: &mut (bool, usize)| {
            let (container, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), 200.0),
                egui::Sense::hover(),
            );
            ui.painter()
                .rect_filled(container, 8, Color32::from_gray(250));
            ui.painter().rect_stroke(
                container,
                8,
                egui::Stroke::new(1.0, Color32::from_gray(240)),
                egui::StrokeKind::Inside,
            );
            let mut host = ui.new_child(egui::UiBuilder::new().max_rect(container.shrink(48.0)));
            typography(&mut host, TextKind::Body, "Render in this");
            host.add_space(16.0);
            state.0 |= host.add(Button::primary("Open")).clicked();
            drawer_with(
                ui.ctx(),
                Id::unique("inline drawer"),
                &mut state.0,
                "Basic Drawer",
                DrawerPlacement::Right,
                DialogOptions {
                    size: 378.0,
                    close_label: None,
                    ..Default::default()
                },
                DrawerPresentation {
                    container: Some(container),
                    ..Default::default()
                },
                |ui| {
                    typography(ui, TextKind::Body, "Some contents...");
                },
            );
            if ui.add(Button::new("Outside")).clicked() {
                state.1 += 1;
            }
        },
        (false, 0),
    );
    harness.get_by_label("Open").click();
    harness.run_steps(8);
    let frame = harness.render().unwrap();
    assert_eq!(frame.get_pixel(700, 150).0, [255; 4]);
    assert_eq!(frame.get_pixel(700, 240).0, [255; 4]);
    assert_ne!(frame.get_pixel(250, 150).0, [255; 4]);
    harness.get_by_label("Outside").click();
    harness.run_steps(6);
    assert_eq!(*harness.state(), (true, 1));
    capture(&mut harness, "drawer", "render-in-current");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(8);
    assert!(!harness.state().0);
    harness.get_by_label("Open").click();
    harness.run_steps(8);
    assert!(harness.state().0);
    let mask = egui::pos2(250.0, 150.0);
    harness.drag_at(mask);
    harness.step();
    harness.drop_at(mask);
    harness.run_steps(8);
    assert!(!harness.state().0);
}

/// Keep a multiline Alert's controls at the first row and preserve clicks in a narrow frame.
#[test]
fn alert_official_multiline_title_alignment() {
    const TITLE: &str =
        "Long alert title wraps to multiple lines when the alert container is narrow enough.";
    let mut harness = canvas(
        |ui, state: &mut ([bool; 2], usize)| {
            ui.set_width(360.0);
            for (index, status) in [Status::Info, Status::Success].into_iter().enumerate() {
                if !state.0[index] {
                    continue;
                }
                let result = alert_with(
                    ui,
                    TITLE,
                    None,
                    AlertOptions {
                        status,
                        show_icon: true,
                        dismiss_label: Some(if index == 0 {
                            "Close info"
                        } else {
                            "Close success"
                        }),
                        ..Default::default()
                    },
                    |ui| {
                        index == 1
                            && ui
                                .add(
                                    Button::new("Action")
                                        .variant(ButtonVariant::Text)
                                        .size(Size::Small),
                                )
                                .clicked()
                    },
                );
                state.0[index] = !result.dismissed;
                state.1 += usize::from(result.inner);
                ui.add_space(8.0);
            }
        },
        ([true, true], 0),
    );
    let rows: Vec<_> = harness
        .query_all_by_label(TITLE)
        .map(|label| label.rect())
        .collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].height(), 44.0);
    assert_eq!(rows[1].height(), 66.0);
    let close = harness.get_by_label("Close success").rect();
    let action = harness.get_by_label("Action").rect();
    assert!((close.center().y - rows[1].top() - 11.0).abs() < 1.0);
    assert!((action.center().y - close.center().y).abs() < 1.0);
    assert!(rows[1].right() < action.left() && action.right() < close.left());
    capture(&mut harness, "alert", "custom-title-alignment");
    harness.get_by_label("Action").click();
    harness.run_steps(4);
    assert_eq!(harness.state().1, 1);
    harness.get_by_label("Close info").click();
    harness.run_steps(5);
    assert_eq!(harness.state().0, [false, true]);
    capture(&mut harness, "alert", "custom-title-alignment-closed");
}

/// Render local border, fill and icon properties using the real Alert.
#[test]
fn alert_official_instance_styles() {
    let mut harness = canvas(
        |ui, clicks: &mut usize| {
            for (index, status) in [Status::Info, Status::Success].into_iter().enumerate() {
                let result = alert_with(
                    ui,
                    ["Object styles", "Function styles"][index],
                    None,
                    AlertOptions {
                        status,
                        show_icon: true,
                        tokens: egui_antd::AlertTokens {
                            default_padding: Some(egui::Margin::same(12)),
                            ..Default::default()
                        },
                        style: egui_antd::AlertStyle {
                            background: (index == 1)
                                .then_some(Color32::from_rgba_unmultiplied(82, 196, 26, 26)),
                            border: Some(egui::Stroke::new(
                                2.0,
                                if index == 1 {
                                    Color32::from_rgb(183, 235, 143)
                                } else {
                                    Color32::from_gray(204)
                                },
                            )),
                            dashed: true,
                            icon_size: (index == 0).then_some(18.0),
                            title_weight: (index == 0).then_some(500.0),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    |ui| index == 0 && ui.add(Button::new("Action").size(Size::Small)).clicked(),
                );
                *clicks += usize::from(result.inner);
                ui.add_space(8.0);
            }
        },
        0,
    );
    let frame = capture(&mut harness, "alert", "style-class");
    for color in [
        [204, 204, 204, 255],
        [183, 235, 143, 255],
        [82, 196, 26, 255],
    ] {
        assert!(frame.pixels().any(|p| p.0 == color), "{color:?}");
    }
    harness.get_by_label("Action").click();
    harness.run_steps(4);
    assert_eq!(*harness.state(), 1);
}
/// Exercise six widths with native units resolved from the active viewport.
#[test]
fn drawer_official_size_variants() {
    let mut harness = canvas(
        |ui, state: &mut (usize, bool)| {
            ui.horizontal(|ui| {
                egui_antd::radio(
                    ui,
                    &[
                        "Large Size (736px)",
                        "Default Size (378px)",
                        "256",
                        "500px",
                        "50%",
                        "20vw",
                    ],
                    &mut state.0,
                );
            });
            ui.add_space(16.0);
            state.1 |= ui.add(Button::primary("Open Drawer")).clicked();
            let viewport = ui.ctx().content_rect().width();
            let size = [736.0, 378.0, 256.0, 500.0, viewport * 0.5, viewport * 0.2][state.0];
            drawer_with(
                ui.ctx(),
                Id::unique("sized drawer"),
                &mut state.1,
                [
                    "large Drawer",
                    "default Drawer",
                    "256 Drawer",
                    "500px Drawer",
                    "50% Drawer",
                    "20vw Drawer",
                ][state.0],
                DrawerPlacement::Right,
                DialogOptions {
                    size,
                    extra: Some(drawer_actions),
                    ..Default::default()
                },
                DrawerPresentation::default(),
                |ui| {
                    for _ in 0..3 {
                        typography(ui, TextKind::Body, "Some contents...");
                        ui.add_space(12.0);
                    }
                },
            );
        },
        (1, false),
    );
    let cases = [
        ("Large Size (736px)", "large Drawer", 736.0),
        ("Default Size (378px)", "default Drawer", 378.0),
        ("256", "256 Drawer", 256.0),
        ("500px", "500px Drawer", 500.0),
        ("50%", "50% Drawer", 450.0),
        ("20vw", "20vw Drawer", 180.0),
    ];
    for (index, (label, title, width)) in cases.into_iter().enumerate() {
        harness.get_by_label(label).click();
        harness.run_steps(4);
        harness.get_by_label("Open Drawer").click();
        harness.run_steps(8);
        harness.get_by_label(title);
        let frame = capture(&mut harness, "drawer", &format!("size-{}", index + 1));
        let edge = (900.0 - width) as u32;
        assert_eq!(frame.get_pixel(edge + 3, 640).0, [255; 4], "{title}");
        assert_ne!(frame.get_pixel(edge - 3, 640).0, [255; 4], "{title}");
        harness.get_by_label("OK").click();
        harness.run_steps(8);
        assert!(!harness.state().1);
    }
}

/// Verify visible and absent masks preserve the expected keyboard and pointer behavior.
#[test]
fn drawer_official_masks_and_dismissal() {
    let mut harness = canvas(
        |ui, state: &mut Option<usize>| {
            ui.horizontal(|ui| {
                for (index, label) in ["blur", "Dimmed mask", "No mask"].into_iter().enumerate() {
                    if ui.add(Button::new(label)).clicked() {
                        *state = Some(index);
                    }
                }
            });
            for (index, title) in ["blur", "Dimmed mask", "No mask"].into_iter().enumerate() {
                let mut open = *state == Some(index);
                drawer_with(
                    ui.ctx(),
                    Id::unique(("official mask", index)),
                    &mut open,
                    title,
                    DrawerPlacement::Right,
                    DialogOptions {
                        size: 378.0,
                        mask: index < 2,
                        mask_blur: index == 0,
                        mask_closable: index < 2,
                        ..Default::default()
                    },
                    DrawerPresentation::default(),
                    |ui| {
                        for _ in 0..3 {
                            typography(ui, TextKind::Body, "Some contents...");
                            ui.add_space(12.0);
                        }
                    },
                );
                if *state == Some(index) && !open {
                    *state = None;
                }
            }
        },
        None,
    );
    for (index, label) in ["blur", "Dimmed mask", "No mask"].into_iter().enumerate() {
        harness.get_by_label(label).click();
        harness.run_steps(8);
        let frame = capture(&mut harness, "drawer", &format!("mask-{}", index + 1));
        let page = frame.get_pixel(100, 360).0;
        assert_eq!(page == [255; 4], index == 2, "{label}: {page:?}");
        let outside = egui::pos2(100.0, 360.0);
        harness.drag_at(outside);
        harness.step();
        harness.drop_at(outside);
        harness.run_steps(8);
        assert_eq!(*harness.state(), (index == 2).then_some(index));
        if index == 2 {
            harness.get_by_label("Close").click();
            harness.run_steps(8);
            assert!(harness.state().is_none());
        }
    }
}

/// Verify the no-mask example leaves the background interactive and closes by keyboard.
#[test]
fn drawer_official_no_mask_is_click_through() {
    let mut harness = canvas(
        |ui, state: &mut (bool, u32)| {
            if ui.add(Button::primary("Open")).clicked() {
                state.0 = true;
                state.1 += 1;
            }
            drawer_with(
                ui.ctx(),
                Id::unique("no mask Drawer"),
                &mut state.0,
                "Drawer without mask",
                DrawerPlacement::Right,
                DialogOptions {
                    size: 378.0,
                    mask: false,
                    ..Default::default()
                },
                DrawerPresentation::default(),
                |ui| {
                    for _ in 0..3 {
                        typography(ui, TextKind::Body, "Some contents...");
                        ui.add_space(12.0);
                    }
                },
            );
        },
        (false, 0),
    );
    harness.get_by_label("Open").click();
    harness.run_steps(8);
    let frame = capture(&mut harness, "drawer", "no-mask");
    assert_eq!(frame.get_pixel(220, 420).0, [255; 4]);
    harness.get_by_label("Open").click();
    harness.run_steps(4);
    assert_eq!(*harness.state(), (true, 2));
    harness.key_press(egui::Key::Escape);
    harness.run_steps(8);
    assert!(!harness.state().0);
}

/// Render four semantic Alert states, with their compact, described and icon variants.
#[test]
fn alert_official_static_variants() {
    for demo in ["basic", "style", "description", "filled", "icon", "banner"] {
        let mut harness = canvas(
            move |ui, open: &mut [bool; 8]| {
                let states = [
                    Status::Success,
                    Status::Info,
                    Status::Warning,
                    Status::Error,
                ];
                let labels = ["Success", "Info", "Warning", "Error"];
                let rows = match demo {
                    "basic" | "filled" => 1,
                    "icon" => 8,
                    _ => 4,
                };
                for index in 0..rows {
                    let label = labels[index % 4];
                    let mut status = states[index % 4];
                    let mut title = format!("{label} Text");
                    let mut detail = None;
                    let mut show_icon = demo == "icon";
                    let mut closable = demo == "icon" && index % 4 == 2;
                    match demo {
                        "filled" => {
                            status = Status::Info;
                            title = "Info Text".into();
                        }
                        "description" => {
                            detail = Some(
                                format!("{label} Description ")
                                    .repeat(4)
                                    .trim_end()
                                    .to_owned(),
                            )
                        }
                        "icon" => {
                            title = ["Success Tips", "Informational Notes", "Warning", "Error"]
                                [index % 4]
                                .into();
                            if index >= 4 {
                                detail = Some([
                                    "Detailed description and advice about successful copywriting.",
                                    "Additional description and information about copywriting.",
                                    "This is a warning notice about copywriting.",
                                    "This is an error message about copywriting.",
                                ][index % 4].into());
                            }
                        }
                        "banner" => {
                            status = if index == 3 {
                                Status::Error
                            } else {
                                Status::Warning
                            };
                            title = [
                                "Warning text",
                                "Very long warning text warning text text text text text text text",
                                "Warning text without icon",
                                "Error text",
                            ][index]
                                .into();
                            show_icon = index != 2;
                            closable = index == 1;
                        }
                        _ => {}
                    }
                    alert_controlled(
                        ui,
                        Id::unique(("official alert", index)),
                        &mut open[index],
                        &title,
                        detail.as_deref(),
                        AlertOptions {
                            status,
                            show_icon,
                            banner: demo == "banner",
                            dismiss_label: closable.then_some("Close alert"),
                            variant: if demo == "filled" {
                                AlertVariant::Filled
                            } else {
                                AlertVariant::Outlined
                            },
                            ..Default::default()
                        },
                        |_| (),
                    );
                    ui.add_space(14.0);
                }
            },
            [true; 8],
        );
        let frame = capture(&mut harness, "alert", demo);
        assert!(frame.pixels().any(|pixel| pixel.0 == [246, 255, 237, 255]
            || pixel.0 == [230, 244, 255, 255]
            || pixel.0 == [255, 251, 230, 255]));
        if matches!(demo, "icon" | "banner") {
            harness
                .query_all_by_label("Close alert")
                .next()
                .unwrap()
                .click();
            harness.run_steps(8);
            assert_eq!(harness.state().iter().filter(|open| !**open).count(), 1);
            capture(&mut harness, "alert", &format!("{demo}-closed"));
        }
    }
}

/// Verify that each status can close independently, and that the restore switch waits for exit.
#[test]
fn alert_official_close_and_restore() {
    let mut harness = canvas(
        |ui, open: &mut [bool; 4]| {
            for (index, (title, status)) in [
                ("Warning Title", Status::Warning),
                ("Success Title", Status::Success),
                ("Info Title", Status::Info),
                ("Error Title", Status::Error),
            ]
            .into_iter()
            .enumerate()
            {
                alert_controlled(
                    ui,
                    Id::unique(index),
                    &mut open[index],
                    title,
                    None,
                    AlertOptions {
                        status,
                        dismiss_label: Some("close"),
                        ..Default::default()
                    },
                    |_| (),
                );
                ui.add_space(14.0);
            }
        },
        [true; 4],
    );
    capture(&mut harness, "alert", "closable");
    harness.query_all_by_label("close").next().unwrap().click();
    harness.run_steps(8);
    assert_eq!(*harness.state(), [false, true, true, true]);
    capture(&mut harness, "alert", "closable-closed");

    let mut harness = canvas(
        |ui, state: &mut (bool, bool)| {
            let closed = alert_controlled(
                ui,
                Id::unique("smooth"),
                &mut state.0,
                "Alert Message Text",
                None,
                AlertOptions {
                    status: Status::Success,
                    dismiss_label: Some("Close"),
                    ..Default::default()
                },
                |_| (),
            );
            if closed.after_close {
                state.1 = false;
            }
            typography(
                ui,
                TextKind::Body,
                "click the close button to see the effect",
            );
            if ui
                .add_enabled_ui(!state.1, |ui| switch(ui, "Alert visibility", &mut state.1))
                .inner
                .changed()
            {
                state.0 = state.1;
            }
        },
        (true, true),
    );
    capture(&mut harness, "alert", "smooth-closed");
    harness.get_by_label("Close").click();
    harness.run_steps(8);
    assert_eq!(*harness.state(), (false, false));
    capture(&mut harness, "alert", "smooth-closed-closed");
    harness.get_by_label("Alert visibility").click();
    harness.run_steps(5);
    assert_eq!(*harness.state(), (true, true));
    capture(&mut harness, "alert", "smooth-closed-restored");
}

/// Verify the warning marquee changes while playing and retains pixels on hover.
#[test]
fn alert_official_loop_pauses_on_hover() {
    let mut harness = canvas(
        |ui, _| {
            alert_loop_banner(
                ui,
                Id::unique("marquee"),
                "I can be a React component, multiple React components, or just some text.",
                Default::default(),
            );
        },
        (),
    );
    let playing = capture(&mut harness, "alert", "loop-banner");
    harness.run_steps(8);
    assert_ne!(playing, harness.render().unwrap());
    harness.hover_at(egui::pos2(300.0, 26.0));
    harness.run_steps(2);
    let paused = capture(&mut harness, "alert", "loop-banner-paused");
    harness.run_steps(8);
    assert_eq!(paused, harness.render().unwrap());
}

/// Match opening, custom accessible close, end placement and extra actions on right Drawers.
#[test]
fn drawer_official_basic_close_placement_and_extra() {
    for (demo, title, close) in [
        ("basic-right", "Basic Drawer", "Close Button"),
        ("closable-placement", "Drawer Closable Placement", "Close"),
    ] {
        let mut harness = canvas(
            move |ui, open: &mut bool| {
                let trigger = ui.add(Button::primary("Open"));
                *open |= trigger.clicked();
                drawer_with(
                    ui.ctx(),
                    Id::unique(demo),
                    open,
                    title,
                    DrawerPlacement::Right,
                    DialogOptions {
                        size: 378.0,
                        close_label: Some(close),
                        close_placement: (demo == "closable-placement")
                            .then_some(DialogClosePlacement::End),
                        ..Default::default()
                    },
                    DrawerPresentation::default(),
                    |ui| {
                        for text in [
                            "Some contents...",
                            "Some contents...",
                            if demo == "closable-placement" {
                                "Take a look at the top-right corner..."
                            } else {
                                "Some contents..."
                            },
                        ] {
                            typography(ui, TextKind::Body, text);
                            ui.add_space(12.0);
                        }
                    },
                );
            },
            false,
        );
        harness.get_by_label("Open").click();
        harness.run_steps(8);
        let close_control = harness.get_by_label(close);
        let heading = harness.get_by_label(title).rect();
        if demo == "closable-placement" {
            assert!(close_control.rect().left() > heading.right());
        } else {
            assert!(close_control.rect().left() < heading.left());
        }
        capture(&mut harness, "drawer", demo);
        harness.get_by_label(close).click();
        harness.run_steps(8);
        assert!(!*harness.state());
    }
}

/// Verify four-way placement and the extra header actions through the real Drawer.
#[test]
fn drawer_official_four_way_placement_and_extra() {
    for extra in [false, true] {
        let mut harness = canvas(
            move |ui, state: &mut (usize, bool)| {
                ui.horizontal(|ui| {
                    egui_antd::radio(ui, &DRAWER_SIDES, &mut state.0);
                    state.1 |= ui.add(Button::primary("Open")).clicked();
                });
                drawer_with(
                    ui.ctx(),
                    Id::unique(("four sides", state.0)),
                    &mut state.1,
                    if extra {
                        "Drawer with extra actions"
                    } else {
                        "Basic Drawer"
                    },
                    DRAWER_PLACEMENTS[state.0],
                    DialogOptions {
                        size: if extra { 500.0 } else { 378.0 },
                        close_label: extra.then_some("Close"),
                        extra: extra.then_some(drawer_actions),
                        ..Default::default()
                    },
                    DrawerPresentation::default(),
                    |ui| {
                        for _ in 0..3 {
                            typography(ui, TextKind::Body, "Some contents...");
                            ui.add_space(12.0);
                        }
                    },
                );
            },
            (if extra { 1 } else { 3 }, false),
        );
        for (index, side) in DRAWER_SIDES.into_iter().enumerate() {
            harness.get_by_label(side).click();
            harness.run_steps(4);
            harness.get_by_label("Open").click();
            harness.run_steps(8);
            let demo = if extra { "extra" } else { "placement" };
            let stem = if extra && side == "right" {
                "extra".to_owned()
            } else {
                format!("{demo}-{side}")
            };
            let frame = capture(&mut harness, "drawer", &stem);
            assert_drawer_edge(&frame, index, if extra { 500 } else { 378 });
            if extra {
                harness
                    .get_by_label(if index % 2 == 0 { "Cancel" } else { "OK" })
                    .click();
            } else {
                harness.key_press(egui::Key::Escape);
            }
            harness.run_steps(8);
            assert!(!harness.state().1, "{side}");
        }
    }
}

/// Example order used by the official Radio options.
const DRAWER_SIDES: [&str; 4] = ["top", "right", "bottom", "left"];
/// Capitalized enum values for the positions in `DRAWER_SIDES`.
const DRAWER_PLACEMENTS: [DrawerPlacement; 4] = [
    DrawerPlacement::Top,
    DrawerPlacement::Right,
    DrawerPlacement::Bottom,
    DrawerPlacement::Left,
];

/// Sample both sides of the moving edge. Example: right 256 splits at x=644.
fn assert_drawer_edge(frame: &image::RgbaImage, side: usize, size: u32) {
    let (inside, outside) = match DRAWER_PLACEMENTS[side] {
        DrawerPlacement::Top => ((880, size - 3), (880, size + 3)),
        DrawerPlacement::Right => ((900 - size + 3, 640), (900 - size - 3, 640)),
        DrawerPlacement::Bottom => ((880, 660 - size + 3), (880, 660 - size - 3)),
        DrawerPlacement::Left => ((size - 3, 640), (size + 3, 640)),
    };
    assert_eq!(frame.get_pixel(inside.0, inside.1).0, [255; 4], "{side}");
    assert_ne!(frame.get_pixel(outside.0, outside.1).0, [255; 4], "{side}");
}

/// Paint the two header actions in the order used by Ant. Example: OK returns Confirm.
fn drawer_actions(ui: &mut Ui) -> Option<DialogAction> {
    if ui.add(Button::primary("OK")).clicked() {
        Some(DialogAction::Confirm)
    } else if ui.add(Button::new("Cancel")).clicked() {
        Some(DialogAction::Cancel)
    } else {
        None
    }
}

/// Show a skeleton, replace it with content and trigger Reload through the rendered button.
#[test]
fn drawer_official_loading_restarts() {
    let mut harness = canvas(
        |ui, state: &mut (bool, f64)| {
            let now = ui.input(|input| input.time);
            if ui.add(Button::primary("Open Drawer")).clicked() {
                *state = (true, now + 2.0);
            }
            if let Some(result) = drawer_loading(
                ui.ctx(),
                Id::unique("loading"),
                &mut state.0,
                "Loading Drawer",
                DrawerPlacement::Right,
                DialogOptions {
                    size: 378.0,
                    ..Default::default()
                },
                now < state.1,
                |ui| {
                    let reload = ui.add(Button::primary("Reload")).clicked();
                    ui.add_space(16.0);
                    for _ in 0..3 {
                        typography(ui, TextKind::Body, "Some contents...");
                        ui.add_space(12.0);
                    }
                    reload
                },
            ) && result.inner == Some(true)
            {
                state.1 = now + 2.0;
            }
        },
        (false, 0.0),
    );
    harness.get_by_label("Open Drawer").click();
    harness.run_steps(7);
    assert!(harness.query_by_label("Reload").is_none());
    capture(&mut harness, "drawer", "loading");
    harness.run_steps(20);
    harness.get_by_label("Reload");
    capture(&mut harness, "drawer", "loading-ready");
    harness.get_by_label("Reload").click();
    harness.run_steps(5);
    assert!(harness.query_by_label("Reload").is_none());
}

/// Drag each placement and read its settled integer size both inside and outside the panel.
#[test]
fn drawer_official_drag_updates_size() {
    let mut harness = canvas(
        |ui, state: &mut (bool, f32, usize)| {
            ui.horizontal(|ui| {
                if egui_antd::radio(ui, &DRAWER_SIDES, &mut state.2).changed() {
                    state.1 = 256.0;
                }
                state.0 |= ui.add(Button::primary("Open Drawer")).clicked();
            });
            ui.add_space(16.0);
            typography(
                ui,
                TextKind::Body,
                format!("Current size: {:.0}px", state.1),
            );
            let before = state.1;
            drawer_resizable(
                ui.ctx(),
                Id::unique(("Resizable Drawer", state.2)),
                &mut state.0,
                "Resizable Drawer",
                DRAWER_PLACEMENTS[state.2],
                &mut state.1,
                DialogOptions::default(),
                DrawerResizeOptions::default(),
                |ui| {
                    typography(ui, TextKind::Body, "Drag the edge to resize the drawer");
                    typography(ui, TextKind::Body, format!("Current size: {before:.0}px"));
                },
            );
        },
        (false, 256.0, 1),
    );
    for (index, side) in DRAWER_SIDES.into_iter().enumerate() {
        harness.get_by_label(side).click();
        harness.run_steps(4);
        harness.get_by_label("Open Drawer").click();
        harness.run_steps(8);
        let stem = if side == "right" {
            "resizable".to_owned()
        } else {
            format!("resizable-{side}")
        };
        let frame = capture(&mut harness, "drawer", &stem);
        assert_drawer_edge(&frame, index, 256);
        let (edge, direction) = match DRAWER_PLACEMENTS[index] {
            DrawerPlacement::Top => (egui::pos2(450.0, 255.0), egui::Vec2::Y),
            DrawerPlacement::Right => (egui::pos2(644.0, 330.0), -egui::Vec2::X),
            DrawerPlacement::Bottom => (egui::pos2(450.0, 404.0), -egui::Vec2::Y),
            DrawerPlacement::Left => (egui::pos2(255.0, 330.0), egui::Vec2::X),
        };
        let end = edge + direction * 75.0;
        harness.hover_at(edge);
        harness.drag_at(edge);
        harness.run_steps(2);
        harness.hover_at(end);
        harness.run_steps(3);
        harness.drop_at(end);
        harness.run_steps(6);
        assert!(
            (harness.state().1 - 331.0).abs() <= 1.0,
            "{side}: {:?}",
            harness.state()
        );
        let frame = capture(&mut harness, "drawer", &format!("{stem}-dragged"));
        assert_drawer_edge(&frame, index, 331);
        harness.get_by_label("Close").click();
        harness.run_steps(8);
        assert!(!harness.state().0, "{side}");
    }
}

/// Compare the Alert's text and actual action controls seen in the running example.
#[test]
fn alert_official_action_buttons_are_reachable() {
    let mut harness = canvas(
        |ui, state: &mut usize| {
            for (index, (title, status, body)) in [
                ("Success Tips", Status::Success, None),
                (
                    "Error Text",
                    Status::Error,
                    Some("Error Description Error Description Error Description Error Description"),
                ),
                ("Warning Text", Status::Warning, None),
                (
                    "Info Text",
                    Status::Info,
                    Some("Info Description Info Description Info Description Info Description"),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let result = alert_with(
                    ui,
                    title,
                    body,
                    AlertOptions {
                        status,
                        show_icon: index < 2,
                        dismiss_label: (index != 1).then_some("Close alert"),
                        ..Default::default()
                    },
                    |ui| match index {
                        0 => ui
                            .add(
                                Button::new("UNDO")
                                    .variant(ButtonVariant::Text)
                                    .size(Size::Small),
                            )
                            .clicked(),
                        1 => ui
                            .add(
                                Button::new("Detail")
                                    .color(ButtonColor::Danger)
                                    .size(Size::Small),
                            )
                            .clicked(),
                        2 => ui
                            .add(
                                Button::new("Done")
                                    .variant(ButtonVariant::Text)
                                    .size(Size::Small),
                            )
                            .clicked(),
                        _ => {
                            ui.vertical(|ui| {
                                let accept = ui
                                    .add(Button::primary("Accept").size(Size::Small))
                                    .clicked();
                                let decline = ui
                                    .add(
                                        Button::new("Decline")
                                            .color(ButtonColor::Danger)
                                            .size(Size::Small),
                                    )
                                    .clicked();
                                accept || decline
                            })
                            .inner
                        }
                    },
                );
                if result.inner {
                    *state += 1;
                }
                ui.add_space(14.0);
            }
        },
        0,
    );
    capture(&mut harness, "alert", "action");
    for label in ["UNDO", "Detail", "Done", "Accept", "Decline"] {
        harness.get_by_role_and_label(Role::Button, label).click();
        harness.run_steps(4);
    }
    assert_eq!(*harness.state(), 5);
}

/// Paint a real egui viewport at the official example size. Example: six steps settle a Drawer.
fn canvas<State: 'static>(
    mut draw: impl FnMut(&mut Ui, &mut State) + 'static,
    state: State,
) -> Harness<'static, State> {
    let mut harness = Harness::builder()
        .with_size([900.0, 660.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(|ctx| {
            ctx.add_font_provider(std::sync::Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        })
        .with_step_dt(0.1)
        .build_ui_state(
            move |ui, state| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.add_space(8.0);
                ConfigProvider::new(Theme::LIGHT).show(ui, |ui| draw(ui, state));
            },
            state,
        );
    harness.run_steps(4);
    harness
}

/// Render to the shared preview. Example: official-basic-right.png is the native Drawer.
fn capture<State>(
    harness: &mut Harness<'_, State>,
    component: &str,
    name: &str,
) -> image::RgbaImage {
    let frame = harness.render().expect("render component");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join(component);
        fs::create_dir_all(&folder).expect("create capture directory");
        frame
            .save(folder.join(format!("official-{name}.png")))
            .expect("write native capture");
    }
    frame
}
