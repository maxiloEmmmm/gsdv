use std::{env, fs, path::Path};

use egui::{Color32, Event, Id, Key, Modifiers, PointerButton, Pos2, Role, Ui};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

#[path = "../gallery/demos/table_dynamic.rs"]
mod dynamic;
#[path = "../gallery/demos/table_interactions.rs"]
mod examples;
#[path = "../gallery/demos/table_layouts.rs"]
mod layouts;
#[path = "../gallery/demos/table_options.rs"]
mod options;
#[path = "../gallery/demos/table_virtual_examples.rs"]
mod virtual_examples;
#[path = "../gallery/demos/table_wrapping.rs"]
mod wrapping;

/// Render 100,000 variable-height rows, resize the notes column, and retain the top key on prepend.
#[test]
fn variable_rows_wrap_and_preserve_the_scrolled_record() {
    let demo = std::cell::RefCell::new(wrapping::WrappingTable::default());
    let mut gui = harness_with_size([740.0, 540.0], move |ui| demo.borrow_mut().show(ui));
    gui.get_by_label("Jump to #50000").click();
    gui.run_steps(4);
    let note = "Confirm the translated labels with the design team.";
    let first = |gui: &Harness<'_>| {
        gui.get_all_by_value(note)
            .next()
            .expect("top row note")
            .rect()
    };
    let wide = first(&gui);
    let following = gui.get_by_value("#50001").rect().center().y;
    capture(&mut gui, "variable-wide");
    gui.get_by_label("Narrow notes").click();
    gui.run_steps(4);
    let narrow = first(&gui);
    assert!(
        narrow.height() > wide.height(),
        "actual glyph bounds must wrap"
    );
    assert!(gui.get_by_value("#50001").rect().center().y > following);
    assert!(
        (narrow.top() - wide.top()).abs() < 1.0,
        "top row drift after width change"
    );
    capture(&mut gui, "variable-narrow");
    gui.get_by_label("Prepend row").click();
    gui.run_steps(4);
    assert!((first(&gui).top() - narrow.top()).abs() < 1.0);
    assert!(gui.query_by_value("#49999").is_none());
    gui.get_by_value("#50000");
}

/// Toggle title, heading, selection and pager placement together while keeping record data.
#[test]
fn table_dynamic_settings_compose_with_loading_and_pagination() {
    let mut gui = harness_with_size([1050.0, 700.0], |ui| {
        dynamic::dynamic(ui, Id::unique("table settings"))
    });
    gui.get_by_role_and_label(Role::Switch, "Title").click();
    gui.get_by_role_and_label(Role::Switch, "Column Header")
        .click();
    gui.get_by_role_and_label(Role::Switch, "Checkbox").click();
    gui.get_by_role_and_label(Role::Switch, "Fixed Header")
        .click();
    gui.get_by_role_and_label(Role::Switch, "Bordered").click();
    gui.get_by_label("Small").click();
    gui.run_steps(6);
    gui.get_by_label("TopCenter").click();
    gui.run_steps(12);
    gui.get_by_value("Here is title");
    gui.get_by_value("Here is footer");
    assert!(gui.get_all_by_value("John Brown").count() > 1);
    assert!(
        gui.query_by_role_and_label(Role::ColumnHeader, "Name")
            .is_none()
    );
    assert!(gui.query_by_label("Select John Brown 0").is_none());
    capture(&mut gui, "208-table-dynamic-settings");
    assert_eq!(gui.get_all_by_label("Next page").count(), 2);
    gui.get_by_role_and_label(Role::Switch, "loading").click();
    gui.run_steps(12);
    assert!(
        gui.get_by_label("Expand John Brown 0")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut gui, "210-table-dynamic-settings-loading");
}

/// Expand one production table and open a More menu inside its first child row.
#[test]
fn table_nested_production_exposes_each_child_menu() {
    let mut gui = harness_with_size([1000.0, 1500.0], |ui| {
        examples::nested_production(ui, Id::unique("production"))
    });
    assert_eq!(gui.get_all_by_value("Finished").count(), 9);
    let more = gui
        .get_all_by_label("More actions for row 0")
        .next()
        .unwrap()
        .rect()
        .center();
    gui.hover_at(more);
    gui.run_steps(24);
    gui.get_by_label("Action 1");
    gui.get_by_label("Action 2");
    capture(&mut gui, "204-table-production-child-menu");
    gui.remove_cursor();
    gui.run_steps(20);
    gui.get_all_by_label("Collapse Screen 0")
        .next()
        .unwrap()
        .click();
    gui.run_steps(7);
    assert_eq!(gui.get_all_by_value("Finished").count(), 6);
}

/// Keep the row heading available and render a single cell over both telephone heading tracks.
#[test]
fn table_merges_body_rows_and_columns_with_one_shared_heading() {
    let mut gui = harness(|ui| options::merged_contacts(ui, Id::unique("merged contacts")));
    gui.get_by_role_and_label(Role::RowHeader, "1");
    gui.get_by_role_and_label(Role::RowHeader, "5");
    gui.get_by_role_and_label(Role::ColumnHeader, "Home phone");
    assert!(
        gui.query_by_role_and_label(Role::ColumnHeader, "Phone")
            .is_none()
    );
    assert!(gui.query_by_value("0571-22098333").is_none());
    assert_eq!(gui.get_all_by_value("0575-22098909").count(), 2);
    gui.get_by_label("Jim Green");
    gui.get_by_value("Dublin No. 2 Lake Park");
    capture(&mut gui, "202-table-merged-contacts");
}

/// Place both controls among data cells and keep selection independent of disclosure.
#[test]
fn table_selection_and_expansion_follow_explicit_column_order() {
    let mut gui = harness(|ui| options::ordered_utilities(ui, Id::unique("ordered utilities")));
    let columns = [
        "Name",
        "Expand John Brown",
        "Age",
        "Select John Brown",
        "Address",
    ]
    .map(|label| gui.get_by_label(label).rect().center().x);
    assert!(
        columns.windows(2).all(|pair| pair[0] < pair[1]),
        "{columns:?}"
    );
    gui.get_by_label("Expand John Brown").click();
    gui.run_steps(8);
    gui.get_by_label("Select John Brown").click();
    gui.run_steps(8);
    gui.get_by_value(
        "My name is John Brown, I am 32 years old, living in New York No. 1 Lake Park.",
    );
    assert_eq!(
        gui.get_by_label("Select John Brown")
            .accesskit_node()
            .toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    capture(&mut gui, "200-table-utility-column-order");
}

/// Drive the 10,000-row viewport, switch to a short data set and expand an eligible record.
#[test]
fn table_virtual_list_switches_options_and_jumps_to_index() {
    let mut gui = harness_with_height(620.0, |ui| {
        virtual_examples::virtual_list(ui, Id::unique("virtual table official"))
    });
    gui.get_by_label("Scroll To index 999").click();
    gui.run_steps(10);
    gui.get_by_value("First_3e7");
    assert!(gui.query_by_value("First_0").is_none());
    capture(&mut gui, "196-table-virtual-list-index");
    gui.get_by_label("Less").click();
    gui.run_steps(8);
    gui.get_by_value("First_0");
    assert!(gui.query_by_label("Scroll To index 999").is_none());
    gui.get_by_label("Expandable").click();
    gui.run_steps(8);
    assert!(gui.query_by_label("Expand 1").is_none());
    gui.get_by_label("Expand 0").click();
    gui.run_steps(8);
    gui.get_by_value("Expanded New York No. 0 Lake Park");
    capture(&mut gui, "198-table-virtual-list-expanded");
    gui.get_by_label("Empty").click();
    gui.run_steps(8);
    assert!(gui.query_by_value("First_0").is_none());
    gui.get_by_value("No data");
}

/// Keep the Name group above its two headings while preserving each record's values and actions.
#[test]
fn table_grouped_names_and_actions_keep_their_leaf_columns() {
    let mut gui = harness(|ui| options::grouped_names(ui, Id::unique("grouped names")));
    let group = gui.get_by_role_and_label(Role::ColumnHeader, "Name").rect();
    let first = gui
        .get_by_role_and_label(Role::ColumnHeader, "First Name")
        .rect();
    let last = gui
        .get_by_role_and_label(Role::ColumnHeader, "Last Name")
        .rect();
    assert!(first.center().x < group.center().x && group.center().x < last.center().x);
    assert!(group.top() < first.top());
    gui.get_by_value("Brown");
    gui.get_by_label("Invite Brown");
    capture(&mut gui, "178-table-grouped-names");
}

/// Retain complete accessible addresses in each of the four abbreviated columns.
#[test]
fn table_ellipsis_clips_each_repeated_address() {
    let mut gui = harness(|ui| options::ellipsis(ui, Id::unique("ellipsis")));
    let address = "New York No. 1 Lake Park, New York No. 1 Lake Park";
    let cells = gui
        .get_all_by_label(address)
        .map(|node| node.rect())
        .collect::<Vec<_>>();
    assert_eq!(cells.len(), 4);
    for pair in cells.windows(2) {
        assert!(pair[0].right() <= pair[1].left());
    }
    assert!(cells.iter().all(|cell| cell.width() < 120.0));
    capture(&mut gui, "180-table-ellipsis");
    gui.hover_at(cells[0].center());
    gui.run_steps(55);
    assert!(gui.get_all_by_label(address).count() > 4);
}

/// Select all descendants, switch to independent checks and deselect the root.
#[test]
fn table_tree_selection_can_switch_between_linked_and_independent() {
    let mut gui = harness_with_height(650.0, |ui| {
        options::family_tree(ui, Id::unique("family tree"))
    });
    gui.get_by_label("Expand John Brown sr.").click();
    gui.run_steps(6);
    gui.get_by_label("Expand John Brown jr.").click();
    gui.run_steps(6);
    gui.get_by_label("Select John Brown sr.").click();
    gui.run_steps(6);
    let checked = |gui: &Harness<'_>, label| gui.get_by_label(label).accesskit_node().toggled();
    assert_eq!(
        checked(&gui, "Select Jimmy Brown"),
        Some(egui::accesskit::Toggled::True)
    );
    capture(&mut gui, "182-table-tree-linked");
    gui.get_by_label("CheckStrictly").click();
    gui.run_steps(6);
    gui.get_by_label("Select John Brown sr.").click();
    gui.run_steps(6);
    assert_eq!(
        checked(&gui, "Select John Brown sr."),
        Some(egui::accesskit::Toggled::False)
    );
    assert_eq!(
        checked(&gui, "Select Jimmy Brown"),
        Some(egui::accesskit::Toggled::True)
    );
    capture(&mut gui, "184-table-tree-strict");
}

/// Scroll the first page under a stationary header and verify a page change resets the offset.
#[test]
fn table_fixed_header_preserves_position_and_resets_on_page_change() {
    let mut gui = harness(|ui| layouts::fixed_header(ui, Id::unique("fixed header")));
    let header = gui.get_by_role_and_label(Role::ColumnHeader, "Name").rect();
    gui.get_by_value("Edward King 0");
    wheel(&mut gui, egui::pos2(360.0, 200.0), egui::vec2(0.0, -475.0));
    assert!(gui.query_by_value("Edward King 0").is_none());
    assert_eq!(
        gui.get_by_role_and_label(Role::ColumnHeader, "Name").rect(),
        header
    );
    capture(&mut gui, "186-table-fixed-header-scrolled");
    gui.get_by_label("Next page").click();
    gui.run_steps(15);
    gui.get_by_value("Edward King 50");
    capture(&mut gui, "188-table-fixed-header-page-two");
    gui.get_by_label("Page size").click();
    gui.run_steps(8);
    capture(&mut gui, "206-table-fixed-header-page-size");
    gui.get_by_role_and_label(Role::ListBoxOption, "20 / page")
        .click();
    gui.run_steps(8);
    gui.get_by_value("Edward King 50");
}

/// Horizontal scrolling moves the center tracks while start and end columns stay put.
#[test]
fn table_fixed_columns_keep_both_edges() {
    let mut gui = harness(|ui| layouts::fixed_columns(ui, Id::unique("fixed columns"), false));
    let headers = |gui: &Harness<'_>| {
        ["Full Name", "Action"]
            .map(|label| gui.get_by_role_and_label(Role::ColumnHeader, label).rect())
    };
    let edges = headers(&gui);
    wheel(&mut gui, egui::pos2(380.0, 100.0), egui::vec2(-890.0, 0.0));
    assert_eq!(headers(&gui), edges);
    assert!(
        gui.query_by_role_and_label(Role::ColumnHeader, "Column 1")
            .is_none()
    );
    capture(&mut gui, "190-table-fixed-columns-scrolled");
}

/// Scroll both axes of the paginated viewport and retain all pinned header positions.
#[test]
fn table_fixed_header_and_columns_pin_both_axes() {
    let mut gui =
        harness(|ui| layouts::fixed_columns(ui, Id::unique("fixed header and columns"), true));
    let headers = |gui: &Harness<'_>| {
        ["Full Name", "Action"]
            .map(|label| gui.get_by_role_and_label(Role::ColumnHeader, label).rect())
    };
    let edges = headers(&gui);
    wheel(
        &mut gui,
        egui::pos2(380.0, 155.0),
        egui::vec2(-820.0, -200.0),
    );
    assert_eq!(headers(&gui), edges);
    assert!(gui.query_by_value("Edward King 0").is_none());
    assert!(
        gui.query_by_role_and_label(Role::ColumnHeader, "Column 1")
            .is_none()
    );
    capture(&mut gui, "192-table-fixed-columns-header-scrolled");
}

/// Keep computed totals and a spanned balance visible with an independent fixed summary below.
#[test]
fn table_summary_shows_page_totals_and_pins_the_footer() {
    let mut gui = harness_with_height(1050.0, |ui| layouts::summary(ui, Id::unique("summary")));
    for label in ["Total", "195", "88", "Balance", "107"] {
        gui.get_by_value(label);
    }
    let footer = gui.get_by_value("Summary").rect();
    wheel(&mut gui, egui::pos2(350.0, 565.0), egui::vec2(0.0, -350.0));
    assert_eq!(gui.get_by_value("Summary").rect(), footer);
    capture(&mut gui, "194-table-summary-fixed-footer");
}

/// Move both pager groups and hide either placement using the gallery's radios.
#[test]
fn table_pager_placement_moves_and_hides_each_edge() {
    let mut gui = harness(|ui| options::pagers(ui, Id::unique("pager placement")));
    let rects = |gui: &Harness<'_>| {
        gui.get_all_by_label("Next page")
            .map(|node| node.rect())
            .collect::<Vec<_>>()
    };
    let initial = rects(&gui);
    assert_eq!(initial.len(), 2);
    capture(&mut gui, "166-table-pager-start-end");
    gui.get_by_label("topEnd").click();
    gui.run_steps(8);
    gui.get_by_label("bottomStart").click();
    gui.run_steps(8);
    let reversed = rects(&gui);
    assert!(reversed[0].left() > initial[0].left() + 100.0);
    assert!(reversed[1].left() < initial[1].left() - 100.0);
    capture(&mut gui, "168-table-pager-end-start");
    gui.get_all_by_label("none").next().unwrap().click();
    gui.run_steps(8);
    assert_eq!(rects(&gui).len(), 1);
}

/// Hide independent columns, restore one and keep a body row visible.
#[test]
fn table_hidden_columns_follow_the_checkbox_group() {
    let mut gui = harness(|ui| options::hidden(ui, Id::unique("hidden columns")));
    for label in ["Column 2", "Column 3", "Column 4", "Column 5"] {
        gui.get_by_role_and_label(Role::CheckBox, label).click();
        gui.run_steps(5);
        assert!(
            gui.query_by_role_and_label(Role::ColumnHeader, label)
                .is_none()
        );
    }
    assert!((gui.get_all_by_value("New York Park").count()) >= 1);
    gui.get_by_role_and_label(Role::CheckBox, "Column 4")
        .click();
    gui.run_steps(5);
    gui.get_by_role_and_label(Role::ColumnHeader, "Column 4");
    capture(&mut gui, "170-table-hidden-columns");
}

/// Lay out separate title and footer strips and right-align Cash Assets.
#[test]
fn table_bordered_captions_and_cash_column() {
    let mut gui = harness(|ui| options::bordered(ui, Id::unique("bordered captions")));
    let head = gui.get_by_value("Header").rect();
    let footer = gui.get_by_value("Footer").rect();
    let cash = gui.get_by_value("¥300,000.00").rect();
    assert!(head.top() < cash.top() && cash.top() < footer.top());
    capture(&mut gui, "172-table-bordered-captions");
}

/// Open and close every expandable row while leaving the disabled record unchanged.
#[test]
fn table_expand_all_keeps_ineligible_records_closed() {
    let mut gui = harness(|ui| options::expand_all(ui, Id::unique("expand all detail")));
    gui.get_by_label("Expand current page").click();
    gui.run_steps(10);
    gui.get_by_value("My name is John Brown, I am 32 years old, living in New York.");
    gui.get_by_value("My name is Joe Black, I am 32 years old, living in Sydney.");
    assert!(gui.query_by_value("This row is not expandable.").is_none());
    capture(&mut gui, "174-table-expand-all-details");
    gui.get_by_label("Collapse current page").click();
    gui.run_steps(8);
    assert!(
        gui.query_by_value("My name is John Brown, I am 32 years old, living in New York.")
            .is_none()
    );
}

/// Type a literal search, commit it with the popup open, then clear it.
#[test]
fn table_substring_filter_stays_open_and_resets() {
    let mut gui = harness(|ui| options::text_filter(ui, Id::unique("substring filter")));
    gui.get_by_label("Filter Name").click();
    gui.run_steps(10);
    let field = gui.get_by_role(Role::TextInput);
    field.click();
    gui.run_steps(3);
    gui.event(Event::Text("Jim".into()));
    gui.run_steps(4);
    gui.get_by_label("Filter").click();
    gui.run_steps(10);
    assert!(gui.query_by_value("John Brown").is_none());
    gui.get_by_value("Jim Green");
    gui.get_by_role(Role::TextInput);
    capture(&mut gui, "176-table-substring-filter");
    gui.get_by_label("Reset").click();
    gui.run_steps(8);
    assert!(gui.query_by_value("John Brown").is_none());
    gui.get_by_label("Filter").click();
    gui.run_steps(8);
    gui.get_by_value("John Brown");
    gui.get_by_label("close").click();
    gui.run_steps(8);
    assert!(gui.query_by_role(Role::TextInput).is_none());
}

/// Drag Name after Age and verify its data follows. Example: John Brown moves right of 32.
#[test]
fn table_header_drag_moves_its_cells_and_cancels_with_escape() {
    let mut gui = harness(|ui| layouts::draggable_columns(ui, Id::unique("drag columns")));
    let header =
        |gui: &Harness<'_>, label| gui.get_by_role_and_label(Role::ColumnHeader, label).rect();
    let john = header(&gui, "Name").center();
    let age = header(&gui, "Age").center();
    pointer(&mut gui, john, true);
    gui.hover_at(age);
    gui.run_steps(5);
    gui.key_press(Key::Escape);
    gui.run_steps(3);
    pointer(&mut gui, age, false);
    assert!(header(&gui, "Name").left() < header(&gui, "Age").left());
    pointer(&mut gui, john, true);
    gui.hover_at(age);
    gui.run_steps(6);
    capture(&mut gui, "146-table-column-dragging");
    pointer(&mut gui, age, false);
    assert!(header(&gui, "Name").left() > header(&gui, "Age").left());
    assert!(
        gui.get_by_value("John Brown").rect().left()
            > gui.get_all_by_value("32").next().unwrap().rect().left()
    );
    capture(&mut gui, "148-table-column-committed");
}

/// Keep the short table in its parent and scroll the long table underneath its header.
#[test]
fn table_auto_height_reflows_short_data_and_keeps_the_long_header() {
    let mut gui = harness(|ui| layouts::auto_height(ui, Id::unique("auto height")));
    let header = gui.get_by_role_and_label(Role::ColumnHeader, "Name").rect();
    capture(&mut gui, "150-table-auto-height-more");
    wheel(&mut gui, Pos2::new(240.0, 175.0), egui::vec2(0.0, -280.0));
    gui.get_by_value("Edward King 9");
    assert_eq!(
        gui.get_by_role_and_label(Role::ColumnHeader, "Name").rect(),
        header
    );
    gui.get_by_label("More Data").click();
    gui.run_steps(6);
    gui.get_by_value("Edward King 1");
    assert!(gui.query_by_value("Edward King 2").is_none());
    gui.get_by_label("Next page").click();
    gui.run_steps(5);
    gui.get_by_value("Edward King 0");
    assert_eq!(
        gui.get_by_role_and_label(Role::ColumnHeader, "Name").rect(),
        header
    );
    capture(&mut gui, "152-table-auto-height-less");
}

/// Keep each pinned column at its own sticky threshold. Example: the second left pin moves 50 points before sticking.
#[test]
fn table_fixed_gaps_scroll_before_hitting_sticky_edges() {
    let mut gui = harness(|ui| layouts::gapped_pins(ui, Id::unique("gapped pins")));
    let left = |gui: &Harness<'_>, label| {
        gui.get_by_role_and_label(Role::ColumnHeader, label)
            .rect()
            .left()
    };
    let name = left(&gui, "Full Name");
    let age = left(&gui, "Age");
    let column = left(&gui, "Column 1");
    let action = left(&gui, "Action 3");
    assert!(name < age && age < column);
    capture(&mut gui, "154-table-fixed-gaps-start");
    wheel(&mut gui, Pos2::new(300.0, 100.0), egui::vec2(-50.0, 0.0));
    assert!((left(&gui, "Column 1") - (column - 50.0)).abs() < 2.0);
    wheel(&mut gui, Pos2::new(300.0, 100.0), egui::vec2(-230.0, 0.0));
    assert!((left(&gui, "Column 1") - (name + 100.0)).abs() < 2.0);
    assert_eq!(left(&gui, "Action 3"), action);
    capture(&mut gui, "156-table-fixed-gaps-scrolled");
}

/// Test the remote lifecycle. Example: selecting Female returns odd-numbered records.
#[test]
fn table_ajax_reloads_page_sort_and_gender_controls() {
    let mut gui = harness_with_height(680.0, |ui| layouts::ajax(ui, Id::unique("ajax")));
    gui.run_steps(32);
    gui.get_by_value("Person 00");
    gui.get_by_label("Next page").click();
    gui.run_steps(4);
    gui.get_by_value("Person 00");
    capture(&mut gui, "158-table-ajax-loading");
    gui.run_steps(32);
    gui.get_by_value("Person 10");
    assert!(gui.query_by_value("Person 00").is_none());
    gui.get_by_label("Name").click();
    gui.run_steps(34);
    gui.get_by_label("Name ↑").click();
    gui.run_steps(34);
    gui.get_by_value("Person 89");
    gui.get_by_label("Filter Gender").click();
    gui.run_steps(6);
    gui.get_by_label("Female").click();
    gui.run_steps(4);
    gui.get_by_label("OK").click();
    gui.run_steps(34);
    gui.get_by_value("Person 99");
    assert!(gui.query_by_value("Person 98").is_none());
    capture(&mut gui, "160-table-ajax-filtered");
}

/// Page each style independently. Example: using the first pager leaves the second table on page one.
#[test]
fn table_semantic_styles_keep_both_pagers_independent() {
    let mut gui = harness_with_height(920.0, |ui| {
        layouts::semantic_styles(ui, Id::unique("semantic styles"))
    });
    assert_eq!(gui.get_all_by_value("John Brown").count(), 2);
    capture(&mut gui, "162-table-semantic-styles");
    gui.get_all_by_label("Next page").next().unwrap().click();
    gui.run_steps(6);
    gui.get_by_value("Disabled User");
    gui.get_by_value("John Brown");
    capture(&mut gui, "164-table-semantic-styles-page");
}

/// Deliver a realistic wheel delta to the active viewport. Example: negative X moves right.
fn wheel(gui: &mut Harness<'_>, position: Pos2, delta: egui::Vec2) {
    gui.hover_at(position);
    gui.run_steps(2);
    gui.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    gui.run_steps(18);
}

/// Edit and validate a cell through pointer and keyboard input. Example: empty text keeps the editor open.
#[test]
fn editing_cells_validates_and_applies_to_the_same_record() {
    let mut gui = harness(|ui| examples::editable(ui, Id::unique("editable table")));
    gui.get_by_label("Edit 0").click();
    gui.run_steps(4);
    let field = gui.get_by_role_and_label(Role::TextInput, "Edit 0");
    assert!(field.is_focused());
    gui.key_press_modifiers(Modifiers::COMMAND, Key::A);
    gui.key_press(Key::Backspace);
    gui.key_press(Key::Enter);
    gui.run_steps(5);
    gui.get_by_value("name is required.");
    capture(&mut gui, "101-edit-cell-required");
    gui.get_by_role_and_label(Role::TextInput, "Edit 0")
        .type_text("Edward Lee");
    gui.key_press(Key::Enter);
    gui.run_steps(5);
    assert!(
        gui.query_by_role_and_label(Role::TextInput, "Edit 0")
            .is_none()
    );
    gui.get_by_label("Edit 1").click();
    gui.run_steps(4);
    gui.key_press_modifiers(Modifiers::COMMAND, Key::A);
    gui.get_by_role_and_label(Role::TextInput, "Edit 1")
        .type_text("Edward Lin");
    gui.get_by_label("Add a row").click();
    gui.run_steps(5);
    assert!(
        gui.query_by_role_and_label(Role::TextInput, "Edit 1")
            .is_none()
    );
    capture(&mut gui, "103-edit-cell-committed");
    let editor = gui.get_by_label("Edit 1");
    editor.click();
    gui.run_steps(4);
    assert_eq!(
        gui.get_by_role_and_label(Role::TextInput, "Edit 1")
            .value()
            .as_deref(),
        Some("Edward Lin")
    );
    gui.key_press(Key::Escape);
    gui.run_steps(4);
    gui.get_by_label("Delete 2").click();
    gui.run_steps(8);
    gui.get_by_label("OK").click();
    gui.run_steps(6);
    assert!(gui.query_by_label("Edit 2").is_none());
}

/// Drag a variable-height row and cancel or drop it. Example: moving John over Joe puts John last.
#[test]
fn drag_reorders_rows_by_stable_key_and_escape_cancels() {
    let mut gui = harness(|ui| examples::sortable(ui, Id::unique("sortable table")));
    let name = |gui: &Harness<'_, ()>, label| gui.get_by_role_and_label(Role::Row, label).rect();
    let john = name(&gui, "John Brown").center();
    let jim = name(&gui, "Jim Green").center();
    let joe = name(&gui, "Joe Black").center();
    assert!(john.y < jim.y && jim.y < joe.y);
    let age = gui.get_by_value("42").rect();
    assert!((age.center().y - jim.y).abs() <= 0.5, "{age:?}");
    pointer(&mut gui, john, true);
    gui.hover_at(john + egui::vec2(0.0, 12.0));
    gui.run_steps(3);
    gui.hover_at(joe);
    gui.run_steps(6);
    capture(&mut gui, "105-table-row-dragging");
    gui.key_press(Key::Escape);
    gui.run_steps(3);
    pointer(&mut gui, joe, false);
    assert!(name(&gui, "John Brown").top() < name(&gui, "Jim Green").top());
    pointer(&mut gui, john, true);
    gui.hover_at(john + egui::vec2(0.0, 12.0));
    gui.run_steps(3);
    gui.hover_at(joe);
    gui.run_steps(6);
    pointer(&mut gui, joe, false);
    let sorted = ["Jim Green", "Joe Black", "John Brown"].map(|label| name(&gui, label).top());
    assert!(sorted[0] < sorted[1] && sorted[1] < sorted[2], "{sorted:?}");
    let age = gui
        .get_all_by_value("32")
        .last()
        .expect("John's age")
        .rect();
    let john = name(&gui, "John Brown");
    assert!((age.center().y - john.center().y).abs() <= 0.5, "{age:?}");
    gui.remove_cursor();
    gui.run_steps(3);
    capture(&mut gui, "107-table-row-reordered");
}

/// Expand a child table and sort it independently. Example: Project 1 sorts Upgrade 1.2 before 1.1.
#[test]
fn nested_tables_sort_independently_inside_expanded_rows() {
    let mut gui = harness(|ui| examples::nested(ui, Id::unique("nested table")));
    let initial = gui.get_by_value("Upgrade 0.1").rect().top();
    assert!(gui.query_by_value("Upgrade 1.1").is_none());
    gui.get_by_label("Expand Project 1").click();
    gui.run_steps(8);
    gui.get_all_by_label("Upgrade")
        .nth(1)
        .expect("second child table")
        .click();
    gui.run_steps(4);
    gui.get_by_label("Upgrade ↑").click();
    gui.run_steps(4);
    assert!(
        gui.get_by_value("Upgrade 1.2").rect().top() < gui.get_by_value("Upgrade 1.1").rect().top()
    );
    assert_eq!(gui.get_by_value("Upgrade 0.1").rect().top(), initial);
    capture(&mut gui, "126-nested-table-expanded");
    gui.get_by_label("Collapse Project 1").click();
    gui.run_steps(5);
    assert!(gui.query_by_value("Upgrade 1.1").is_none());
    gui.get_by_value("Upgrade 0.1");
}

/// Compare both density tokens. Example: the medium body row is eight points taller.
#[test]
fn table_density_uses_official_row_padding() {
    let mut gui = harness(|ui| examples::density(ui, Id::unique("table density")));
    let positions = ["Edward King 0", "Edward King 1"].map(|name| {
        gui.get_all_by_value(name)
            .map(|node| node.rect().top())
            .collect::<Vec<_>>()
    });
    assert_eq!(positions[1][0] - positions[0][0], 47.0);
    assert_eq!(positions[1][1] - positions[0][1], 39.0);
    capture(&mut gui, "130-table-density");
}

/// Toggle data and examine both customized empty states. Example: the footer restores Edward King 0.
#[test]
fn table_empty_body_and_filter_keep_their_actions() {
    let mut gui = harness(|ui| examples::custom_empty(ui, Id::unique("table empty")));
    gui.get_by_label("Toggle Data").click();
    gui.run_steps(6);
    gui.get_by_value("No Data");
    capture(&mut gui, "132-table-custom-empty");
    gui.get_by_label("Filter Age").click();
    gui.run_steps(8);
    gui.get_by_value("No Filter(Custom)");
    capture(&mut gui, "134-table-empty-filter");
    gui.key_press(Key::Escape);
    gui.run_steps(4);
    gui.get_by_label("Toggle Data").click();
    gui.run_steps(6);
    gui.get_by_value("Edward King 0");
}

/// Verify shared truncation with an individually aligned column, then hover its long address.
#[test]
fn table_shared_column_settings_keep_the_address_override() {
    let mut gui = harness(|ui| examples::shared_columns(ui, Id::unique("column defaults")));
    let address = "No. 1 Lake Park Road, Hangzhou, Zhejiang, China";
    gui.get_by_label(address).hover();
    gui.run_steps(50);
    assert!(gui.query_all_by_label(address).count() >= 2);
    capture(&mut gui, "136-table-shared-columns");
}

/// Move a row only from its handle. Example: dragging its name leaves it in place.
#[test]
fn table_drag_handle_is_the_only_row_activation_target() {
    let mut gui = harness(|ui| examples::sortable_handle(ui, Id::unique("drag handle")));
    let john = gui.get_by_value("John Brown").rect().center();
    let joe = gui.get_by_value("Joe Black").rect().center();
    pointer(&mut gui, john, true);
    pointer(&mut gui, joe, false);
    assert!(
        gui.get_by_value("John Brown").rect().top() < gui.get_by_value("Joe Black").rect().top()
    );
    let from = gui.get_by_label("Move John Brown").rect().center();
    let to = gui.get_by_label("Move Joe Black").rect().center();
    pointer(&mut gui, from, true);
    gui.hover_at(to);
    gui.run_steps(6);
    capture(&mut gui, "138-table-drag-handle-moving");
    pointer(&mut gui, to, false);
    assert!(
        gui.get_by_value("John Brown").rect().top() > gui.get_by_value("Joe Black").rect().top()
    );
    capture(&mut gui, "140-table-drag-handle-committed");
}

/// Save three draft fields together after checking a required name, and cancel a later edit.
#[test]
fn table_edit_row_saves_and_cancels_the_complete_draft() {
    let mut gui = harness(|ui| examples::editable_rows(ui, Id::unique("edit row")));
    gui.get_by_label("Edit row 0").click();
    gui.run_steps(6);
    gui.get_by_role_and_label(Role::TextInput, "name").click();
    gui.run_steps(3);
    gui.key_press_modifiers(Modifiers::COMMAND, Key::A);
    gui.key_press(Key::Backspace);
    gui.run_steps(3);
    gui.get_by_label("Save").click();
    gui.run_steps(5);
    gui.get_by_value("Please Input name!");
    capture(&mut gui, "142-table-edit-row-required");
    gui.get_by_role_and_label(Role::TextInput, "name").click();
    gui.run_steps(3);
    gui.event(Event::Text("Edward Lee".into()));
    gui.run_steps(3);
    gui.get_by_label("Save").click();
    gui.run_steps(6);
    gui.get_by_value("Edward Lee");
    capture(&mut gui, "144-table-edit-row-committed");
    gui.get_by_label("Edit row 0").click();
    gui.run_steps(5);
    gui.get_by_label("Cancel").click();
    gui.run_steps(8);
    gui.get_by_label("OK").click();
    gui.run_steps(5);
    gui.get_by_value("Edward Lee");
}

/// Start a real render surface using the demo's normal implementation. Example: `harness(examples::editable)` supplies a component route.
fn harness(draw: impl Fn(&mut Ui) + 'static) -> Harness<'static> {
    harness_with_height(520.0, draw)
}

/// Set the available vertical room for an example. Example: 680 points fits ten Ajax records.
fn harness_with_height(height: f32, draw: impl Fn(&mut Ui) + 'static) -> Harness<'static> {
    harness_with_size([740.0, height], draw)
}

/// Configure fixture dimensions. Example: nested menus fit on a 1,000-point surface.
fn harness_with_size(size: [f32; 2], draw: impl Fn(&mut Ui) + 'static) -> Harness<'static> {
    let mut gui = Harness::builder()
        .with_size(size)
        .with_step_dt(1.0 / 60.0)
        .with_theme(egui::Theme::Light)
        .with_context_setup(reference_font)
        .with_render_cursor(false)
        .build_ui(move |ui| {
            ui.painter()
                .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
            draw(ui);
        });
    gui.run_steps(8);
    gui
}

/// Use the Chrome fixture's macOS system font when available. Example: body text uses SF at 14 points.
fn reference_font(ctx: &egui::Context) {
    if cfg!(target_os = "macos")
        && let Ok(bytes) = fs::read("/System/Library/Fonts/SFNS.ttf")
    {
        let mut fonts = egui::FontDefinitions::default();
        let name = "Ant Design platform UI".to_owned();
        let font = egui::FontData::from_owned(bytes).tweak(egui::FontTweak {
            coords: egui::epaint::text::VariationCoords::new([(b"opsz", 17.0)]),
            ..Default::default()
        });
        fonts
            .font_data
            .insert(name.clone(), std::sync::Arc::new(font));
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name);
        ctx.set_fonts(fonts);
    }
}

/// Press or release the primary pointer button and let the next frames process it.
fn pointer(gui: &mut Harness<'_>, position: Pos2, pressed: bool) {
    gui.hover_at(position);
    gui.run_steps(2);
    gui.event(Event::PointerButton {
        pos: position,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    gui.run_steps(4);
}

/// Save actual WGPU output. Example: `105-table-row-dragging` appears under Table.
fn capture(gui: &mut Harness<'_>, name: &str) {
    let frame = gui.render().expect("render table interactions");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = Path::new(&root).join("table");
        fs::create_dir_all(&directory).expect("create Table screenshot directory");
        frame
            .save(directory.join(format!("{name}.png")))
            .expect("save Table screenshot");
    }
}
