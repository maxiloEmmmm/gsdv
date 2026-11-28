#![cfg(feature = "gallery")]

use egui_antd::gallery as ui;

use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use image::RgbaImage;
use ui::Gallery;

/// Drive invalid and valid submissions and confirm their rendered result.
#[test]
fn form_validates_and_resets() {
    let mut harness = gallery("form");
    let initial = screenshot(&mut harness, "form/01-empty");
    harness.get_by_label("Submit").click();
    harness.run_steps(2);
    harness.get_by_label("Enter your name");
    harness.get_by_label("Enter a valid email address");
    let invalid = screenshot(&mut harness, "form/02-validation");
    assert_ne!(initial, invalid, "validation changes the form");

    input(&mut harness, "Name", "Avery");
    input(&mut harness, "Email", "avery@example.com");
    harness.get_by_label("Submit").click();
    harness.run_steps(2);
    harness.get_by_label("Profile saved");
    assert_ne!(screenshot(&mut harness, "form/03-saved"), invalid);

    harness.get_by_label("Reset").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Profile saved").is_none());
    assert!(harness.query_by_label("Enter your name").is_none());
}

/// Verify host-filled values, blur validation, dependency rechecks and keyboard submission.
#[test]
fn form_revalidates_dependent_fields_and_accepts_external_values() {
    let mut harness = gallery("form");
    click(&mut harness, "Require confirmation");
    click(&mut harness, "Fill example");
    click(&mut harness, "Submit");
    harness.get_by_label("Profile saved");

    click(&mut harness, "Email");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Email").type_text("incomplete");
    harness.run_steps(2);
    harness.get_by_label("Email addresses must match");
    assert!(
        harness
            .query_by_label("Enter a valid email address")
            .is_none()
    );
    click(&mut harness, "Name");
    harness.get_by_label("Enter a valid email address");
    screenshot(&mut harness, "form/04-controlled-dependencies");

    click(&mut harness, "Fill example");
    assert!(
        harness
            .query_by_label("Email addresses must match")
            .is_none()
    );
    assert!(
        harness
            .query_by_label("Enter a valid email address")
            .is_none()
    );
    click(&mut harness, "Confirm email");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    harness.get_by_label("Profile saved");
    screenshot(&mut harness, "form/05-controlled-submit");

    click(&mut harness, "Change email");
    harness.get_by_label("Email addresses must match");
    screenshot(&mut harness, "form/26-host-updated-dependency");
    click(&mut harness, "Require confirmation");
    assert!(
        harness
            .query_by_label("Email addresses must match")
            .is_none()
    );
    click(&mut harness, "Fill example");
    click(&mut harness, "Require confirmation");
    assert!(
        harness
            .query_by_label("Email addresses must match")
            .is_none()
    );
    assert_eq!(
        harness.get_by_label("Confirm email").value().as_deref(),
        Some("avery@example.com"),
    );
}

/// Sort records, keep selected row keys, and navigate pages. Example: page two starts with Mary.
#[test]
fn table_sorts_selects_and_paginates() {
    let mut harness = gallery("table");
    harness.get_by_label("Grace Hopper");
    assert!(harness.query_by_label("Hedy Lamarr").is_none());
    let initial = screenshot(&mut harness, "table/01-first-page");

    harness.get_by_label("Reviews").click();
    harness.run_steps(2);
    harness.get_by_label("Reviews ↑");
    harness.get_by_label("Hedy Lamarr");
    assert!(harness.query_by_label("Grace Hopper").is_none());
    assert_ne!(
        screenshot(&mut harness, "table/02-sorted-ascending"),
        initial
    );

    harness.get_by_label("Select page").click();
    harness.run_steps(2);
    harness.get_by_label("3 rows selected");
    screenshot(&mut harness, "table/03-page-selected");

    harness.get_by_label("Next page").click();
    harness.run_steps(2);
    assert_page_selected(&harness, "2");
    harness.get_by_label("Mary Jackson");
    harness.get_by_label("3 rows selected");
    screenshot(&mut harness, "table/04-next-page");
}

/// Reload completed rows and clear their keys. Example: choosing Grace enables Reload until it finishes.
#[test]
fn table_reload_operation_clears_selected_rows_after_loading() {
    let mut harness = gallery("table");
    assert!(
        harness
            .get_by_label("Reload")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut harness, "Select Grace Hopper");
    harness.get_by_label("1 rows selected");
    screenshot(&mut harness, "table/121-row-selection-operation");
    harness.get_by_label("Reload").click();
    harness.run_steps(2);
    assert!(
        harness
            .get_by_label("Reload")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("1 rows selected");
    screenshot(&mut harness, "table/123-row-selection-operation-loading");
    harness.run_steps(140);
    harness.get_by_label("0 rows selected");
    assert!(
        harness
            .get_by_label("Reload")
            .accesskit_node()
            .is_disabled()
    );
}

/// Skip locked records and select one key. Example: Space replaces Ada with Katherine.
#[test]
fn table_selects_rows_exclusively_and_skips_disabled_records() {
    use egui::{Role, accesskit::Toggled};

    let mut harness = gallery("table");
    click(&mut harness, "Disable archived rows");
    let archived = harness.get_by_role_and_label(Role::CheckBox, "Select Grace Hopper");
    assert!(archived.accesskit_node().is_disabled());
    archived.click();
    harness.run_steps(2);
    harness.get_by_label("0 rows selected");

    click(&mut harness, "Select page");
    harness.get_by_label("2 rows selected");
    assert_eq!(
        harness
            .get_by_role_and_label(Role::CheckBox, "Select Grace Hopper")
            .accesskit_node()
            .toggled(),
        Some(Toggled::False),
    );
    assert_eq!(
        harness
            .get_by_role_and_label(Role::CheckBox, "Select Katherine Johnson")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True),
    );
    screenshot(&mut harness, "table/14-disabled-checkbox-selection");

    click(&mut harness, "Single row selection");
    harness.get_by_label("1 rows selected");
    assert!(harness.query_by_label("Select page").is_none());
    assert!(
        harness
            .get_by_role_and_label(Role::RadioButton, "Select Grace Hopper")
            .accesskit_node()
            .is_disabled()
    );
    harness
        .get_by_role_and_label(Role::RadioButton, "Select Katherine Johnson")
        .focus();
    harness.run_steps(2);
    harness.key_press(egui::Key::Space);
    harness.run_steps(2);
    let katherine = harness.get_by_role_and_label(Role::RadioButton, "Select Katherine Johnson");
    assert_eq!(katherine.accesskit_node().toggled(), Some(Toggled::True));
    assert_eq!(
        harness
            .get_by_role_and_label(Role::RadioButton, "Select Ada Lovelace")
            .accesskit_node()
            .toggled(),
        Some(Toggled::False),
    );
    katherine.click();
    harness.run_steps(2);
    harness.get_by_label("1 rows selected");
    screenshot(&mut harness, "table/15-radio-selection");

    click(&mut harness, "Virtual table");
    assert!(harness.query_by_label("Select page").is_none());
    assert!(
        harness
            .get_by_role_and_label(Role::RadioButton, "Select Project 0001")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut harness, "Select Project 0002");
    click(&mut harness, "Scroll to row 1000");
    click(&mut harness, "Select Project 1000");
    harness.get_by_label("1 selected");
    assert_eq!(
        harness
            .get_by_role_and_label(Role::RadioButton, "Select Project 1000")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True),
    );
    screenshot(&mut harness, "table/16-virtual-radio-selection");
}

/// Combine filters while retaining sorting and row keys. Example: clearing filters keeps descending Reviews.
#[test]
fn table_applies_controlled_filters_and_resets() {
    let mut harness = gallery("table");
    click(&mut harness, "Select Grace Hopper");
    click(&mut harness, "Next page");
    click(&mut harness, "Sort reviews");
    assert_page_selected(&harness, "2");
    harness.get_by_label("Reviews ↓");
    harness.get_by_label("1 rows selected");

    click(&mut harness, "Filter Team");
    input(&mut harness, "Search Team filters", "rese");
    assert!(
        harness
            .query_by_role_and_label(egui::Role::CheckBox, "Design")
            .is_none()
    );
    screenshot(&mut harness, "table/05-filter-menu");
    harness
        .get_by_role_and_label(egui::Role::CheckBox, "Research")
        .click();
    harness.run_steps(2);
    assert_page_selected(&harness, "2");
    click(&mut harness, "OK");

    harness.get_by_label("Katherine Johnson");
    harness.get_by_label("Mary Jackson");
    assert!(harness.query_by_label("Next page").is_none());
    assert!(harness.query_by_label("Grace Hopper").is_none());
    click(&mut harness, "Filter Name");
    input(&mut harness, "Search Name filters", "mar");
    assert!(harness.query_by_label("Grace").is_none());
    screenshot(&mut harness, "table/128-filter-menu-search");
    click(&mut harness, "Mary");
    click(&mut harness, "Search Name filters");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.key_press(egui::Key::Backspace);
    harness.run_steps(3);
    click(&mut harness, "Grace");
    click(&mut harness, "OK");
    harness.get_by_label("Mary Jackson");
    assert!(harness.query_by_label("Katherine Johnson").is_none());
    assert!(harness.query_by_label("Grace Hopper").is_none());
    screenshot(&mut harness, "table/06-filters-applied");

    click(&mut harness, "Clear filters");
    harness.get_by_label("Reviews ↓");
    harness.get_by_label("Grace Hopper");
    harness.get_by_label("1 rows selected");
    screenshot(&mut harness, "table/07-filters-cleared");

    click(&mut harness, "Clear filters and sorters");
    harness.get_by_label("Reviews");
    assert!(harness.query_by_label("Reviews ↓").is_none());
    harness.get_by_label("1 rows selected");

    click(&mut harness, "Filter Name");
    click(&mut harness, "Mary");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(harness.query_by_label("OK").is_none());
    harness.get_by_label("Grace Hopper");

    click(&mut harness, "Filter Name");
    click(&mut harness, "Mary");
    harness.hover_at(egui::pos2(650.0, 450.0));
    harness.run_steps(2);
    harness.drag_at(egui::pos2(650.0, 450.0));
    harness.drop_at(egui::pos2(650.0, 450.0));
    harness.run_steps(2);
    assert!(harness.query_by_label("OK").is_none());
    harness.get_by_label("Mary Jackson");
    assert!(harness.query_by_label("Grace Hopper").is_none());

    click(&mut harness, "Filter Name");
    click(&mut harness, "Reset");
    harness.get_by_role_and_label(egui::Role::Label, "Mary Jackson");
    click(&mut harness, "OK");
    harness.get_by_label("Grace Hopper");
}

/// Keep prioritized sorts active together, and commit either nested or custom filter values.
#[test]
fn table_combines_prioritized_sorts_and_filter_panels() {
    let mut harness = gallery("table");
    click(&mut harness, "Team");
    click(&mut harness, "Reviews");
    harness.get_by_label("Team ↑");
    harness.get_by_label("Reviews ↑");
    let ada = harness.get_by_label("Ada Lovelace").rect();
    let margaret = harness.get_by_label("Margaret Hamilton").rect();
    let radia = harness.get_by_label("Radia Perlman").rect();
    assert!(ada.top() < margaret.top() && margaret.top() < radia.top());
    screenshot(&mut harness, "table/08-prioritized-sorters");

    click(&mut harness, "Filter Team");
    screenshot(&mut harness, "table/09-tree-filter");
    click(&mut harness, "Toggle Product teams");
    assert!(
        harness
            .query_by_role_and_label(egui::Role::CheckBox, "Design")
            .is_none()
    );
    click(&mut harness, "Toggle Product teams");
    click(&mut harness, "Select all Product teams");
    screenshot(&mut harness, "table/09-tree-filter");
    click(&mut harness, "OK");
    click(&mut harness, "Next page");
    harness.get_by_label("Grace Hopper");
    assert!(harness.query_by_label("Mary Jackson").is_none());

    click(&mut harness, "Filter Reviews");
    input(&mut harness, "Minimum reviews", "15");
    click(&mut harness, "Filter");
    harness.get_by_label("Ada Lovelace");
    assert!(harness.query_by_label("Grace Hopper").is_none());
    harness.get_by_label("Minimum reviews");
    screenshot(&mut harness, "table/10-custom-filter");
    click(&mut harness, "Reset");
    harness.get_by_label("Margaret Hamilton");
    click(&mut harness, "Close");
    assert!(harness.query_by_label("Minimum reviews").is_none());
}

/// Scroll a thousand-row table while keeping pinned cells and overlapping spans visible.
#[test]
fn table_virtualizes_rows_with_pinned_and_merged_cells() {
    let mut harness = gallery("table");
    click(&mut harness, "Virtual table");
    harness.get_by_label("No.");
    harness.get_by_label("Rows 1–5 of 1000");
    harness.get_by_label("1");
    harness.get_by_label("Program 1");
    harness.get_by_label("Owner 1");
    assert!(harness.query_by_label("Region 1").is_none());
    assert!(harness.query_by_label("Project 0100").is_none());
    let first_x = harness.get_by_label("Project 0001").rect().left();
    let last_x = harness.get_by_label("Ready 1").rect().right();
    click(&mut harness, "Select Project 0001");
    harness.get_by_label("1 selected");
    screenshot(&mut harness, "table/11-virtual-merged-rows");

    let viewport = harness.get_by_label("Owner 1").rect().center();
    wheel(&mut harness, viewport, -305.0, 0.0);
    assert_eq!(harness.get_by_label("Project 0001").rect().left(), first_x);
    assert_eq!(harness.get_by_label("Ready 1").rect().right(), last_x);
    harness.get_by_label("Budget 150");
    screenshot(&mut harness, "table/12-fixed-columns");

    wheel(&mut harness, viewport, 400.0, -110.0);
    assert!(harness.query_by_label("Project 0001").is_none());
    harness.get_by_label("Project 0003");
    harness.get_by_label("Program 1");
    harness.get_by_label("1 selected");

    click(&mut harness, "Scroll to row 1000");
    harness.get_by_label("Rows 996–1000 of 1000");
    harness.get_by_label("Project 1000");
    harness.get_by_label("1000");
    harness.get_by_label("Ready 1000");
    assert!(harness.query_by_label("Project 0100").is_none());
    screenshot(&mut harness, "table/13-virtual-last-row");
}

/// Filter and move a record in both directions. Example: assigning Figma increments the count.
#[test]
fn transfer_filters_and_moves_records() {
    let mut harness = gallery("transfer");
    harness.get_by_label("0 tools assigned");
    harness.get_by_label("Archive").click();
    harness.run_steps(2);
    harness.get_by_label("Add to target").click();
    harness.run_steps(2);
    harness.get_by_label("0 tools assigned");

    input(&mut harness, "Search Available", "fig");
    assert!(harness.query_by_label("Linear").is_none());
    let filtered = screenshot(&mut harness, "transfer/01-filtered");

    harness.get_by_label("Figma").click();
    harness.run_steps(2);
    harness.get_by_label("Add to target").click();
    harness.run_steps(2);
    harness.get_by_label("1 tools assigned");
    assert_ne!(screenshot(&mut harness, "transfer/02-assigned"), filtered);

    harness.get_by_label("Figma").click();
    harness.run_steps(2);
    harness.get_by_label("Return to source").click();
    harness.run_steps(2);
    harness.get_by_label("0 tools assigned");
}

/// Bulk-select matching enabled records and filter both lists independently.
#[test]
fn transfer_selects_enabled_matches_by_description() {
    let mut harness = gallery("transfer");
    input(&mut harness, "Search Available", "issue");
    assert!(harness.query_by_label("Figma").is_none());
    harness.get_by_label("Archive");
    click(&mut harness, "Select all Available");
    click(&mut harness, "Add to target");
    harness.get_by_label("2 tools assigned");

    input(&mut harness, "Search Assigned", "source");
    assert!(harness.query_by_label("Linear").is_none());
    harness.get_by_label("GitHub");
    screenshot(&mut harness, "transfer/03-independent-search");
    click(&mut harness, "Select all Assigned");
    click(&mut harness, "Return to source");
    harness.get_by_label("1 tools assigned");

    click(&mut harness, "Clear Available search");
    harness.get_by_label("Figma");
    screenshot(&mut harness, "transfer/04-search-cleared");
}

/// Paginate the two panes, limit bulk selection to the page and remove one-way results individually.
#[test]
fn transfer_paginates_and_removes_one_way_items() {
    let mut harness = gallery("transfer");
    click(&mut harness, "Paginate lists");
    harness.get_by_label("Available page 1 of 2");
    assert!(harness.query_by_label("GitHub").is_none());
    assert!(harness.query_by_label("Select all Available").is_none());
    click(&mut harness, "Available selection options");
    click(&mut harness, "Select current page");
    click(&mut harness, "Add to target");
    harness.get_by_label("2 tools assigned");
    assert!(harness.query_by_label("Available page 1 of 2").is_none());
    click(&mut harness, "GitHub");
    click(&mut harness, "Add to target");
    click(&mut harness, "One way");
    harness.get_by_label("Assigned page 1 of 2");
    assert!(harness.query_by_label("Return to source").is_none());
    let github = harness.get_by_label("Remove GitHub").rect();
    let figma = harness.get_by_label("Remove Figma").rect();
    assert!(github.top() < figma.top());
    assert!(harness.query_by_label("Remove Linear").is_none());
    click(&mut harness, "Next Assigned page");
    harness.get_by_label("Assigned page 2 of 2");
    assert!(harness.query_by_label("Remove GitHub").is_none());
    screenshot(&mut harness, "transfer/05-one-way-page-two");
    click(&mut harness, "Remove Linear");
    harness.get_by_label("2 tools assigned");
    harness.get_by_role_and_label(egui::Role::CheckBox, "Linear");
    harness.get_by_label("Remove GitHub");
    assert!(harness.query_by_label("Assigned page 2 of 2").is_none());
    screenshot(&mut harness, "transfer/06-one-way-removed");
}

/// Apply filtered bulk actions across pages and remove one-way targets in groups.
#[test]
fn transfer_bulk_menu_separates_pages_from_all_matches() {
    let mut harness = gallery("transfer");
    click(&mut harness, "Paginate lists");
    click(&mut harness, "Available selection options");
    screenshot(&mut harness, "transfer/07-bulk-selection-menu");
    click(&mut harness, "Select current page");
    click(&mut harness, "Available selection options");
    click(&mut harness, "Invert current page");
    click(&mut harness, "Add to target");
    harness.get_by_label("0 tools assigned");

    click(&mut harness, "Available selection options");
    click(&mut harness, "Select all");
    click(&mut harness, "Add to target");
    harness.get_by_label("3 tools assigned");
    click(&mut harness, "One way");
    click(&mut harness, "Assigned selection options");
    screenshot(&mut harness, "transfer/08-bulk-removal-menu");
    click(&mut harness, "Remove current page");
    harness.get_by_label("1 tools assigned");
    harness.get_by_label("Remove GitHub");
    click(&mut harness, "Assigned selection options");
    click(&mut harness, "Remove all");
    harness.get_by_label("0 tools assigned");
}

/// Exercise the browse action, native drop event and removal using visible controls.
#[test]
fn upload_adds_dropped_and_chosen_files_and_removes_rows() {
    let mut harness = gallery("upload");
    let initial = screenshot(&mut harness, "upload/01-upload-list");
    harness.get_by_label("Choose files").click();
    harness.run_steps(2);
    harness.get_by_label("Attach changelog.md").click();
    harness.run_steps(2);
    harness.get_by_label("changelog.md");

    harness.get_by_label("Choose files").hover();
    harness.run_steps(2);
    harness.input_mut().dropped_files.push(Arc::new(TestDrop {
        path: PathBuf::from("review-notes.txt"),
    }));
    harness.run_steps(2);
    harness.get_by_label("review-notes.txt");
    assert_ne!(screenshot(&mut harness, "upload/02-files-added"), initial);

    harness.get_by_label("Remove archive.zip").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("archive.zip").is_none());
    screenshot(&mut harness, "upload/03-file-removed");
}

/// Exercise file-format rejection, the single-file rule, queue limits, and replacement.
#[test]
fn upload_enforces_selection_parameters() {
    let mut harness = gallery("upload");
    click(&mut harness, "Allow multiple files");
    click(&mut harness, "Choose files");
    click(&mut harness, "Attach sample batch");
    harness.get_by_label("summary.txt");
    harness.get_by_label("changelog.md — only one file can be selected");
    harness.get_by_label("photo.png — unsupported type");
    screenshot(&mut harness, "upload/04-single-file-and-type-rules");

    click(&mut harness, "Allow multiple files");
    drop_files(&mut harness, &["notes.TXT", "extra.md", "blocked.exe"]);
    harness.get_by_label("notes.TXT");
    harness.get_by_label("extra.md — file limit reached");
    harness.get_by_label("blocked.exe — unsupported type");
    screenshot(&mut harness, "upload/05-queue-limit");

    click(&mut harness, "Replace existing file");
    drop_files(&mut harness, &["first.txt", "latest.md"]);
    harness.get_by_label("latest.md");
    harness.get_by_label("first.txt — file limit reached");
    assert!(harness.query_by_label("notes.TXT").is_none());
    assert!(harness.query_by_label("release-notes.pdf").is_none());
    screenshot(&mut harness, "upload/06-replaced-file");
}

/// In-memory file handle for a native drop event.
#[derive(Debug)]
struct TestDrop {
    /// Name presented to the gallery.
    path: PathBuf,
}

impl egui::DroppedFile for TestDrop {
    /// Return the synthetic dropped path. Example: `review-notes.txt`.
    fn path(&self) -> &Path {
        &self.path
    }

    /// Return the synthetic file contents. Example: a single UTF-8 line.
    fn bytes(&self) -> Result<Vec<u8>, String> {
        Ok(b"Review notes".to_vec())
    }
}

/// Initialize an isolated eframe demo. Example: `gallery("transfer")`.
fn gallery(slug: &str) -> Harness<'static, Gallery> {
    let gallery = Gallery::for_component(slug);
    Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(|ctx| {
            ctx.add_font_provider(Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        })
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            gallery
        })
}

/// Focus a named field and enter text. Example: `input(&mut harness, "Name", "Avery")`.
fn input(harness: &mut Harness<'_, Gallery>, label: &str, text: &str) {
    harness.get_by_label(label).click();
    harness.run_steps(2);
    let field = harness.get_by_label(label);
    assert!(field.is_focused(), "{label} receives keyboard focus");
    field.type_text(text);
    harness.run_steps(2);
}

/// Click a named control and stabilize the next layout. Example: `click(&mut harness, "OK")`.
#[track_caller]
fn click(harness: &mut Harness<'_, Gallery>, label: &str) {
    harness.get_by_label(label).click();
    harness.run_steps(2);
}

/// Deliver a wheel event inside the table body. Example: negative vertical delta scrolls down.
fn wheel(harness: &mut Harness<'_, Gallery>, viewport: egui::Pos2, x: f32, y: f32) {
    harness.hover_at(viewport);
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(x, y),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(12);
}

/// Check which page is active in the accessibility tree. Example: the next page selects "2".
fn assert_page_selected(harness: &Harness<'_, Gallery>, label: &str) {
    assert_eq!(
        harness
            .get_by_role_and_label(egui::Role::Button, label)
            .accesskit_node()
            .toggled(),
        Some(egui::accesskit::Toggled::True),
    );
}

/// Deliver a batch of native files to the drop target. Example: `drop_files(&mut harness, &["review.txt"])`.
fn drop_files(harness: &mut Harness<'_, Gallery>, names: &[&str]) {
    harness.get_by_label("Choose files").hover();
    harness.run_steps(2);
    harness
        .input_mut()
        .dropped_files
        .extend(names.iter().map(|name| {
            let file: egui::DroppedFileHandle = Arc::new(TestDrop {
                path: PathBuf::from(name),
            });
            file
        }));
    harness.run_steps(2);
}

/// Render the scene and publish a PNG atomically when a screenshot path is configured.
fn screenshot(harness: &mut Harness<'_, Gallery>, name: &str) -> RgbaImage {
    let image = harness.render().expect("wgpu data-entry render");
    assert_eq!(image.dimensions(), (740, 610));
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let path = Path::new(&directory).join(format!("{name}.png"));
        fs::create_dir_all(path.parent().expect("screenshot parent")).expect("capture directory");
        let temporary = path.with_extension("png.part");
        image
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("save screenshot");
        fs::rename(temporary, path).expect("publish screenshot");
    }
    image
}
