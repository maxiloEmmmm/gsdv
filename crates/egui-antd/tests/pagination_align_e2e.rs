use std::{cell::RefCell, env, fs, path::Path};

use egui::{Align, Color32, Id, Key, Rect, Role};
use egui_antd::{
    PaginationItemKind, PaginationItemRender, PaginationMode, PaginationOptions, PaginationState,
    pagination_with,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

/// Check the three offsets in every pager mode and click each mode's next action.
/// Example: the end-aligned pager's next arrow touches the right edge.
#[test]
fn pagination_aligns_and_navigates_in_every_mode() {
    let mut gallery = Harness::builder()
        .with_size([680.0, 484.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (pages, bounds)| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                for (row, state) in pages.iter_mut().enumerate() {
                    let mode = [
                        PaginationMode::Normal,
                        PaginationMode::Simple,
                        PaginationMode::SimpleReadOnly,
                    ][row / 3];
                    let align = [Align::Min, Align::Center, Align::Max][row % 3];
                    let available = ui.available_rect_before_wrap();
                    *bounds = available.x_range();
                    pagination_with(
                        ui,
                        Id::unique(("pagination-alignment", row)),
                        50,
                        state,
                        PaginationOptions {
                            mode,
                            align,
                            show_size_changer: Some(false),
                            ..Default::default()
                        },
                    );
                    ui.add_space(52.0 - (ui.cursor().top() - available.top()));
                }
            },
            (
                [PaginationState {
                    current: 2,
                    page_size: 10,
                }; 9],
                egui::Rangef::point(0.0),
            ),
        );
    gallery.run_steps(5);
    let bounds = gallery.state().1;
    let previous = gallery.get_all_by_role_and_label(Role::Button, "Previous page");
    let next = gallery.get_all_by_role_and_label(Role::Button, "Next page");
    for (row, (previous, next)) in previous.zip(next).enumerate() {
        let previous = previous.rect();
        let next = next.rect();
        assert_eq!(previous.center().y, next.center().y);
        let pager = Rect::from_two_pos(previous.min, next.max);
        let error = match row % 3 {
            0 => pager.left() - bounds.min,
            1 => pager.center().x - bounds.center(),
            _ => pager.right() - bounds.max,
        };
        assert!(error.abs() <= 1.0, "row {row}, offset {error}");
    }
    capture(&mut gallery, "70-alignment");
    for row in [1, 4, 8] {
        gallery
            .get_all_by_role_and_label(Role::Button, "Next page")
            .nth(row)
            .unwrap()
            .click();
        gallery.run_steps(4);
    }
    for (index, page) in gallery.state().0.iter().enumerate() {
        assert_eq!(page.current, if [1, 4, 8].contains(&index) { 3 } else { 2 });
    }
    gallery.remove_cursor();
    gallery.run_steps(3);
    capture(&mut gallery, "72-alignment-navigated");
}

/// Exercise the Ant Design custom Previous and Next labels in normal and simple modes.
/// Example: the disabled Previous text at page one cannot change the page.
#[test]
fn pagination_item_render_replaces_arrows_and_keeps_activation() {
    let mut gallery = Harness::builder()
        .with_size([680.0, 140.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, pages| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                for (index, state) in pages.iter_mut().enumerate() {
                    let top = ui.cursor().top();
                    let mode = [PaginationMode::Normal, PaginationMode::Simple][index];
                    pagination_with(
                        ui,
                        Id::unique(("pagination-item-render", index)),
                        500,
                        state,
                        PaginationOptions {
                            mode,
                            align: Align::Center,
                            show_size_changer: Some(false),
                            item_render: Some(&|item| match item.kind {
                                PaginationItemKind::Previous => {
                                    PaginationItemRender::Text("Previous")
                                }
                                PaginationItemKind::Next => PaginationItemRender::Text("Next"),
                                _ => PaginationItemRender::Default,
                            }),
                            ..Default::default()
                        },
                    );
                    ui.add_space(56.0 - (ui.cursor().top() - top));
                }
            },
            [PaginationState::default(); 2],
        );
    let previous = gallery
        .get_all_by_role_and_label(Role::Button, "Previous page")
        .next()
        .unwrap();
    assert!(previous.rect().width() > 45.0);
    assert!(previous.accesskit_node().is_disabled());
    previous.click();
    gallery.run_steps(3);
    assert_eq!(gallery.state()[0].current, 1);
    gallery.remove_cursor();
    gallery.run_steps(3);
    capture(&mut gallery, "74-item-render");
    gallery
        .get_all_by_role_and_label(Role::Button, "Next page")
        .next()
        .unwrap()
        .click();
    gallery.run_steps(3);
    gallery
        .get_all_by_role_and_label(Role::Button, "Next page")
        .nth(1)
        .unwrap()
        .focus();
    gallery.run_steps(2);
    gallery.key_press(Key::Enter);
    gallery.run_steps(3);
    assert_eq!(gallery.state().map(|page| page.current), [2, 2]);
    gallery.remove_cursor();
    gallery.run_steps(2);
    capture(&mut gallery, "76-item-render-navigated");
}

/// Verify callback target metadata, self-painted items and hidden actions.
/// Example: a custom five-page jumper receives target 11 and keeps its click target.
#[test]
fn pagination_item_render_supports_custom_paint_and_hidden_targets() {
    let observed = RefCell::new(Vec::new());
    let mut gallery = Harness::builder()
        .with_size([680.0, 140.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                pagination_with(
                    ui,
                    Id::unique("custom-pagination-jump"),
                    500,
                    state,
                    PaginationOptions {
                        align: Align::Max,
                        show_size_changer: Some(false),
                        item_render: Some(&|item| {
                            observed.borrow_mut().push((
                                item.kind,
                                item.page,
                                item.enabled,
                                item.selected,
                            ));
                            match item.kind {
                                PaginationItemKind::JumpPrevious => PaginationItemRender::Hidden,
                                PaginationItemKind::JumpNext => PaginationItemRender::Paint {
                                    width: 46.0,
                                    painter: &|painter, rect, _| {
                                        painter.circle_filled(
                                            rect.center(),
                                            6.0,
                                            Color32::from_rgb(128, 39, 236),
                                        );
                                    },
                                },
                                _ => PaginationItemRender::Default,
                            }
                        }),
                        ..Default::default()
                    },
                );
            },
            PaginationState {
                current: 6,
                page_size: 10,
            },
        );
    gallery.run_steps(3);
    let observed = observed.borrow();
    assert!(observed.contains(&(PaginationItemKind::Previous, 5, true, false)));
    assert!(observed.contains(&(PaginationItemKind::Next, 7, true, false)));
    assert!(observed.contains(&(PaginationItemKind::Page, 6, true, true)));
    assert!(observed.contains(&(PaginationItemKind::JumpPrevious, 1, true, false)));
    assert!(observed.contains(&(PaginationItemKind::JumpNext, 11, true, false)));
    drop(observed);
    assert!(gallery.query_by_label("Previous 5 pages").is_none());
    let jump = gallery
        .get_by_role_and_label(Role::Button, "Next 5 pages")
        .rect();
    assert_eq!(jump.width(), 46.0);
    let image = capture(&mut gallery, "78-item-render-painted-jump");
    let center = jump.center();
    assert_eq!(
        image.get_pixel(center.x as u32, center.y as u32).0,
        [128, 39, 236, 255]
    );
    gallery.get_by_label("Next 5 pages").click();
    gallery.run_steps(3);
    assert_eq!(gallery.state().current, 11);
}

/// Save the rendered pagination area. Example: 70-alignment.png contains all nine cases.
fn capture<T>(gallery: &mut Harness<'_, T>, name: &str) -> image::RgbaImage {
    let image = gallery.render().expect("render pagination");
    if let Some(path) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let output = Path::new(&path).join("pagination");
        fs::create_dir_all(&output).expect("create pagination screenshot directory");
        image
            .save(output.join(format!("{name}.png")))
            .expect("save pagination screenshot");
    }
    image
}
