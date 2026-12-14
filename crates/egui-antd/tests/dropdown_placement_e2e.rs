use std::{env, fs, path::PathBuf};

use egui::{Align, Color32, Rect, RectAlign, Ui, UiBuilder, pos2, vec2};
use egui_antd::{Button, DropdownItem, DropdownOptions, DropdownSelection, dropdown_on};
use egui_kittest::{Harness, kittest::Queryable};

/// Twelve placements offered by the official Dropdown demo.
const PLACEMENTS: [(&str, RectAlign); 12] = [
    ("bottomLeft", RectAlign::BOTTOM_START),
    ("bottom", RectAlign::BOTTOM),
    ("bottomRight", RectAlign::BOTTOM_END),
    ("topLeft", RectAlign::TOP_START),
    ("top", RectAlign::TOP),
    ("topRight", RectAlign::TOP_END),
    ("leftTop", RectAlign::LEFT_START),
    ("left", RectAlign::LEFT),
    ("leftBottom", RectAlign::LEFT_END),
    ("rightTop", RectAlign::RIGHT_START),
    ("right", RectAlign::RIGHT),
    ("rightBottom", RectAlign::RIGHT_END),
];

/// Lay out the official buttons with blank space on all sides for the popup.
fn scene(ui: &mut Ui, arrow: Option<bool>) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let items = ["1st menu item", "2nd menu item", "3rd menu item"].map(DropdownItem::new);
    let rect = Rect::from_min_size(pos2(230.0, 190.0), vec2(440.0, 175.0));
    let mut triggers = ui.new_child(UiBuilder::new().max_rect(rect));
    for row in PLACEMENTS[..if arrow.is_some() { 6 } else { 12 }].chunks_exact(3) {
        triggers.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for &(label, placement) in row {
                let response = ui.add(Button::new(label));
                dropdown_on(
                    ui,
                    &response,
                    &items,
                    DropdownOptions {
                        placement,
                        arrow: arrow.is_some(),
                        arrow_point_at_center: arrow == Some(true),
                        ..Default::default()
                    },
                    None,
                    DropdownSelection::None,
                    None,
                )
                .item;
            }
        });
    }
}

/// Save the rendered placement for comparison with the browser.
fn capture(harness: &mut Harness<'_>, name: &str) {
    let frame = harness.render().expect("render Dropdown");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let path = PathBuf::from(root)
            .join("dropdown")
            .join(format!("official-{name}.png"));
        fs::create_dir_all(path.parent().unwrap()).expect("create Dropdown directory");
        let pending = path.with_extension("png.part");
        frame
            .save_with_format(&pending, image::ImageFormat::Png)
            .expect("save Dropdown");
        fs::rename(pending, path).expect("publish Dropdown");
    }
}

/// Verify the normal trigger chooses all twelve placements and six arrow alignments.
#[test]
fn dropdown_official_placements_and_arrows() {
    for (arrow, demo, count) in [
        (None, "placement", 12),
        (Some(false), "arrow", 6),
        (Some(true), "arrow-center", 6),
    ] {
        let mut harness = Harness::builder()
            .with_size([740.0, 550.0])
            .with_theme(egui::Theme::Light)
            .with_step_dt(0.025)
            .with_render_cursor(false)
            .build_ui(move |ui| scene(ui, arrow));
        harness.run_steps(4);
        for &(label, placement) in &PLACEMENTS[..count] {
            let trigger = harness.get_by_label(label).rect();
            harness.get_by_label(label).hover();
            harness.run_steps(25);
            let first = harness.get_by_label("1st menu item").rect();
            let last = harness.get_by_label("3rd menu item").rect();
            let menu = first.union(last).expand(4.0);
            let outward = placement.gap_vector();
            let horizontal_side = outward.x != 0.0;
            let axis = usize::from(!horizontal_side);
            let gap = if outward[axis] < 0.0 {
                trigger.min[axis] - menu.max[axis]
            } else {
                menu.min[axis] - trigger.max[axis]
            };
            let expected = if arrow.is_some() { 12.0 } else { 4.0 };
            assert!((gap - expected).abs() < 1.1, "{demo} {label}: {gap}");
            let (anchor, align) = if horizontal_side {
                (placement.parent().y(), placement.child().y())
            } else {
                (placement.parent().x(), placement.child().x())
            };
            let cross = 1 - axis;
            let point = |rect: Rect, axis: usize, align: Align| {
                egui::lerp(rect.min[axis]..=rect.max[axis], align.to_factor())
            };
            if arrow != Some(true) || align == Align::Center {
                assert!(
                    (point(trigger, cross, anchor) - point(menu, cross, align)).abs() < 1.1,
                    "{demo} {label}: {trigger:?} {menu:?}"
                );
            } else {
                let inset = if align == Align::Min { 20.0 } else { -20.0 };
                assert!(
                    (trigger.center()[cross] - point(menu, cross, align) - inset).abs() < 1.1,
                    "{demo} {label}"
                );
            }
            capture(&mut harness, &format!("{demo}-{label}"));
            harness.remove_cursor();
            harness.run_steps(25);
        }
    }
}
