use std::{cell::RefCell, env, fs, path::Path};

use egui::{Color32, Id, Role};
use egui_antd::{
    PaginationChangeInfo, PaginationMode, PaginationOptions, PaginationState, pagination_with,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

/// Verify final, empty and changing inclusive ranges plus hover titles.
/// Example: the tenth page of 96 records displays Records 91 to 96 of 96.
#[test]
fn pagination_formats_total_and_toggles_title() {
    let mut gallery = Harness::builder()
        .with_size([760.0, 352.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, pages| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                for (row, (state, total)) in
                    pages.iter_mut().zip([120, 96, 0, 24, 24, 24]).enumerate()
                {
                    let top = ui.cursor().top();
                    pagination_with(
                        ui,
                        Id::unique(("pagination-total", row)),
                        total,
                        state,
                        PaginationOptions {
                            mode: if matches!(row, 3 | 4) {
                                PaginationMode::Simple
                            } else {
                                PaginationMode::Normal
                            },
                            show_size_changer: Some(row == 0),
                            hide_title: row >= 4,
                            format_total: Some(&|total, [start, end]| {
                                format!("Records {start} to {end} of {total}")
                            }),
                            ..Default::default()
                        },
                    );
                    ui.add_space(54.0 - (ui.cursor().top() - top));
                }
            },
            [9, 10, 1, 2, 2, 2].map(|current| PaginationState {
                current,
                page_size: 10,
            }),
        );
    gallery.run_steps(6);
    gallery.get_by_value("Records 81 to 90 of 120");
    gallery.get_by_value("Records 91 to 96 of 96");
    gallery.get_by_value("Records 0 to 0 of 0");
    let page = gallery
        .get_all_by_role_and_label(Role::Button, "9")
        .next()
        .unwrap();
    assert_eq!(page.accesskit_node().description().as_deref(), Some("9"));
    let hidden_title_page = gallery.get_by_role_and_label(Role::Button, "2");
    assert_eq!(hidden_title_page.accesskit_node().description(), None);
    capture(&mut gallery, "80-formatted-total");

    gallery
        .get_all_by_label("Current page")
        .next()
        .unwrap()
        .hover();
    gallery.run_steps(36);
    gallery.get_by_value("2/3");
    capture(&mut gallery, "84-simple-title-visible");
    gallery
        .get_all_by_label("Current page")
        .nth(1)
        .unwrap()
        .hover();
    gallery.run_steps(36);
    assert!(gallery.query_by_value("2/3").is_none());

    gallery
        .get_by_role_and_label(Role::ComboBox, "Page size")
        .click();
    gallery.run_steps(5);
    gallery
        .get_by_role_and_label(Role::ListBoxOption, "20 / page")
        .click();
    gallery.run_steps(6);
    assert_eq!(
        gallery.state()[0],
        PaginationState {
            current: 6,
            page_size: 20
        }
    );
    gallery.get_by_value("Records 101 to 120 of 120");
    gallery.remove_cursor();
    gallery.run_steps(2);
    capture(&mut gallery, "82-page-size-change");
}

/// Events emitted from one pager in their observed order.
#[derive(Debug, PartialEq, Eq)]
enum Change {
    /// Former page and next page size.
    Size(usize, usize),
    /// Committed page, page size and optional preservation recommendation.
    Page(usize, usize, Option<PaginationChangeInfo>),
}

/// Verify callbacks run only for actual actions and follow Ant's size-then-page ordering.
/// Example: 9 at 10 per page becomes 6 at 20 per page with recommendation 5.
#[test]
fn pagination_reports_changed_size_then_committed_page() {
    let events = RefCell::new(Vec::new());
    let mut gallery = Harness::builder().with_size([760.0, 180.0]).build_ui_state(
        |ui, state| {
            pagination_with(
                ui,
                Id::unique("pagination-change-order"),
                120,
                state,
                PaginationOptions {
                    align: egui::Align::Center,
                    on_show_size_change: Some(&|before, size| {
                        events.borrow_mut().push(Change::Size(before, size));
                    }),
                    on_change: Some(&|page, size, info| {
                        events.borrow_mut().push(Change::Page(page, size, info));
                    }),
                    ..Default::default()
                },
            );
        },
        PaginationState {
            current: 9,
            page_size: 10,
        },
    );
    gallery.run_steps(4);
    assert!(events.borrow().is_empty());
    gallery.get_by_label("9").click();
    gallery.run_steps(3);
    assert!(events.borrow().is_empty());
    gallery.get_by_label("Page size").click();
    gallery.run_steps(4);
    gallery
        .get_by_role_and_label(Role::ListBoxOption, "20 / page")
        .click();
    gallery.run_steps(4);
    assert_eq!(
        *gallery.state(),
        PaginationState {
            current: 6,
            page_size: 20
        }
    );
    assert_eq!(
        events.take(),
        [
            Change::Size(9, 20),
            Change::Page(6, 20, Some(PaginationChangeInfo { recommend_page: 5 })),
        ],
    );
    gallery.get_by_label("Page size").click();
    gallery.run_steps(4);
    gallery
        .get_by_role_and_label(Role::ListBoxOption, "20 / page")
        .click();
    gallery.run_steps(4);
    assert!(events.borrow().is_empty());
    gallery.get_by_label("5").focus();
    gallery.run_steps(2);
    gallery.key_press(egui::Key::Enter);
    gallery.run_steps(3);
    assert_eq!(events.take(), [Change::Page(5, 20, None)]);
    *gallery.state_mut() = PaginationState {
        current: 100,
        page_size: 50,
    };
    gallery.run_steps(3);
    assert!(events.borrow().is_empty());
    gallery.get_by_label("3").click();
    gallery.run_steps(3);
    assert!(events.borrow().is_empty());
}

/// Write actual renderer output under pagination when capture is enabled.
/// Example: 80-formatted-total.png shows all formatter and title cases together.
fn capture<T>(gallery: &mut Harness<'_, T>, name: &str) {
    let image = gallery.render().expect("render pagination");
    if let Some(path) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let output = Path::new(&path).join("pagination");
        fs::create_dir_all(&output).expect("create pagination screenshot directory");
        image
            .save(output.join(format!("{name}.png")))
            .expect("save pagination screenshot");
    }
}
