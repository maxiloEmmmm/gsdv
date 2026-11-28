use std::{collections::BTreeSet, env, fs, path::PathBuf};

use egui::{Color32, Event, Id, Key, Modifiers, PointerButton, Role, pos2};
use egui_antd::{Branch, DirectoryExpandAction, DirectoryTreeOptions, Theme, directory_tree_with};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use image::RgbaImage;

const FILES: &[Branch<'static>] = &[
    Branch {
        label: "Documents",
        children: &[
            Branch {
                label: "Draft.md",
                children: &[],
            },
            Branch {
                label: "Locked.pdf",
                children: &[],
            },
            Branch {
                label: "Notes",
                children: &[Branch {
                    label: "Meeting.md",
                    children: &[],
                }],
            },
            Branch {
                label: "Readme.md",
                children: &[],
            },
        ],
    },
    Branch {
        label: "Media",
        children: &[Branch {
            label: "Photo.png",
            children: &[],
        }],
    },
    Branch {
        label: "License.txt",
        children: &[],
    },
];

/// Caller-owned selected and expanded paths for the directory fixture.
#[derive(Default)]
struct Directory {
    /// Selected paths in event order.
    selected: Vec<Vec<usize>>,
    /// Expanded directories.
    expanded: BTreeSet<Vec<usize>>,
}

/// Exercise Ctrl/Cmd toggles and repeatable Shift ranges using the native pointer.
#[test]
fn directory_tree_selects_visible_ranges_and_reserves_modified_clicks_for_selection() {
    let mut harness = fixture(DirectoryExpandAction::Click);
    let open = capture(&mut harness, "open");
    click(&mut harness, "Draft.md", Modifiers::NONE);
    assert_eq!(harness.state().selected, [vec![0, 0]]);
    click(&mut harness, "License.txt", Modifiers::CTRL);
    assert_eq!(harness.state().selected, [vec![0, 0], vec![2]]);
    click(&mut harness, "License.txt", Modifiers::MAC_CMD);
    assert_eq!(harness.state().selected, [vec![0, 0]]);
    click(&mut harness, "Draft.md", Modifiers::NONE);
    click(&mut harness, "Readme.md", Modifiers::SHIFT);
    assert_eq!(
        harness.state().selected,
        [vec![0, 0], vec![0, 2], vec![0, 3]]
    );
    assert!(harness.query_by_label("Meeting.md").is_none());
    assert!(
        harness
            .get_by_label("Locked.pdf")
            .accesskit_node()
            .is_disabled()
    );
    let range = capture(&mut harness, "range");
    let draft = harness.get_by_label("Draft.md").rect();
    for x in [16, 340] {
        let point = (x, draft.center().y as u32);
        assert_eq!(
            open.get_pixel(point.0, point.1).0,
            Color32::WHITE.to_array()
        );
        assert_eq!(
            range.get_pixel(point.0, point.1).0,
            Theme::LIGHT.primary.normal.to_array()
        );
    }
    click(&mut harness, "Notes", Modifiers::SHIFT);
    assert_eq!(harness.state().selected, [vec![0, 0], vec![0, 2]]);
    click(&mut harness, "Media", Modifiers::CTRL);
    assert!(harness.query_by_label("Photo.png").is_none());
    click(&mut harness, "Documents", Modifiers::MAC_CMD);
    assert!(harness.state().expanded.contains(&vec![0]));
    click(&mut harness, "Media", Modifiers::NONE);
    assert_eq!(harness.state().selected, [vec![1]]);
    harness.get_by_label("Photo.png");
    capture(&mut harness, "click-expansion");
}

/// Verify title expansion gestures and the independent switcher.
#[test]
fn directory_tree_uses_double_click_or_only_the_switcher() {
    let mut double = fixture(DirectoryExpandAction::DoubleClick);
    click(&mut double, "Media", Modifiers::NONE);
    assert_eq!(double.state().selected, [vec![1]]);
    assert!(double.query_by_label("Photo.png").is_none());
    click(&mut double, "Media", Modifiers::NONE);
    assert!(double.state().expanded.contains(&vec![1]));
    capture(&mut double, "double-expansion");

    let mut switcher = fixture(DirectoryExpandAction::Switcher);
    click(&mut switcher, "Media", Modifiers::NONE);
    click(&mut switcher, "Media", Modifiers::NONE);
    assert!(switcher.query_by_label("Photo.png").is_none());
    click(&mut switcher, "Expand Media", Modifiers::NONE);
    assert_eq!(switcher.state().selected, [vec![1]]);
    switcher.get_by_label("Photo.png");
    capture(&mut switcher, "switcher");
}

/// Keep thousands of logical rows navigable through the underlying clipped painter.
#[test]
fn directory_tree_selects_the_unmounted_end_through_virtual_navigation() {
    let labels = (0..3_000)
        .map(|index| format!("File {index:04}"))
        .collect::<Vec<_>>();
    let branches = labels
        .iter()
        .map(|label| Branch {
            label,
            children: &[],
        })
        .collect::<Vec<_>>();
    let mut harness = Harness::builder().with_size([366.0, 240.0]).build_ui_state(
        |ui, selected| {
            egui::ScrollArea::vertical()
                .max_height(150.0)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.spacing_mut().scroll.fade.strength = 0.0;
                    directory_tree_with(
                        ui,
                        Id::unique("large directory fixture"),
                        &branches,
                        selected,
                        None,
                        DirectoryTreeOptions::default(),
                    );
                });
        },
        Vec::new(),
    );
    assert!(harness.query_by_label("File 2999").is_none());
    harness.get_by_role(Role::Tree).focus();
    harness.run_steps(3);
    harness.key_press(Key::End);
    harness.run_steps(3);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert_eq!(harness.state(), &[vec![2_999]]);
    harness.get_by_label("File 2999");
    assert!(harness.query_by_label("File 0000").is_none());
}

/// Construct the same viewport and labels as the browser example.
fn fixture(action: DirectoryExpandAction) -> Harness<'static, Directory> {
    Harness::builder()
        .with_size([366.0, 260.0])
        .with_theme(egui::Theme::Light)
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .with_render_cursor(false)
        .build_ui_state(
            move |ui, state: &mut Directory| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                directory_tree_with(
                    ui,
                    Id::unique("directory tree fixture"),
                    FILES,
                    &mut state.selected,
                    Some(&mut state.expanded),
                    DirectoryTreeOptions {
                        multiple: true,
                        node_enabled: Some(&|path| path != [0, 1]),
                        expand_action: action,
                        ..Default::default()
                    },
                );
            },
            Directory {
                expanded: BTreeSet::from([vec![0]]),
                ..Default::default()
            },
        )
}

/// Inject a primary pointer click with its keyboard modifiers held for the release frame.
fn click(harness: &mut Harness<'_, Directory>, label: &str, modifiers: Modifiers) {
    let rect = harness.get_by_label(label).rect();
    let pos = if rect.width() > 30.0 {
        pos2(rect.right() - 12.0, rect.center().y)
    } else {
        rect.center()
    };
    harness.hover_at(pos);
    harness.event(Event::ModifiersChanged(modifiers));
    harness.step();
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        });
        harness.step();
    }
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run_steps(2);
}

/// Save a rendered frame alongside its official browser reference.
fn capture(harness: &mut Harness<'_, Directory>, name: &str) -> RgbaImage {
    let rendered = harness.render().expect("render directory tree");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(root).join("tree");
        fs::create_dir_all(&directory).expect("create Tree capture directory");
        let output = directory.join(format!("native-directory-{name}.png"));
        let temporary = output.with_extension("png.part");
        rendered
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("save Tree frame");
        fs::rename(temporary, output).expect("publish Tree frame");
    }
    rendered
}
