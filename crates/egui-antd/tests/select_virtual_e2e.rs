use std::{env, fs, path::PathBuf, time::Instant};

use egui::{Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, Role, TouchPhase, vec2};
use egui_antd::{OptionItem, SelectMode, SelectOptions, select_with};
use egui_kittest::{Harness, kittest::Queryable};

/// Construct a searchable list with the official large-list example's initial selection.
/// Example: 100,000 options include the disabled, preselected `a10`.
fn fixture(labels: &[String]) -> Harness<'_, Vec<usize>> {
    let choices: Vec<_> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| OptionItem {
            label,
            enabled: index != 10,
        })
        .collect();
    Harness::builder().with_size([740.0, 610.0]).build_ui_state(
        move |ui, selected| {
            select_with(
                ui,
                ui.make_persistent_id("large-select"),
                "Options",
                &choices,
                SelectMode::Multiple(selected),
                SelectOptions {
                    show_search: true,
                    ..Default::default()
                },
            );
        },
        vec![10, 12],
    )
}

/// Check that the last of 100,000 options can be reached with a bounded widget tree.
/// Example: Up opens at the last enabled option and Enter selects it.
#[test]
fn select_virtualizes_large_lists_and_reveals_keyboard_target() {
    let labels = large_labels(100_000);
    let mut app = fixture(&labels);
    app.get_by_role_and_label(Role::ComboBox, "Options").click();
    app.run_steps(3);
    let first = app
        .get_by_role_and_label(Role::ListBoxOption, "Option 000000")
        .rect()
        .center();
    app.hover_at(first);
    app.step();
    app.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -1_024.0),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    app.run_steps(12);
    assert!(app.query_by_label("Option 000000").is_none());
    assert!(app.query_all_by_role(Role::ListBoxOption).count() <= 12);
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(root).join("select");
        fs::create_dir_all(&directory).expect("create Select capture directory");
        app.render()
            .expect("render the scrolled options")
            .save(directory.join("80-100000-wheel.png"))
            .expect("save Select capture");
    }
    app.key_press(Key::Escape);
    app.run_steps(3);
    app.get_by_role_and_label(Role::ComboBox, "Options").focus();
    app.run_steps(2);
    app.key_press(Key::ArrowUp);
    app.run_steps(5);
    app.get_by_role_and_label(Role::ListBoxOption, "Option 099999");
    assert!(app.query_all_by_role(Role::ListBoxOption).count() <= 12);
    assert!(app.query_by_label("Option 000000").is_none());
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), &[10, 12, 99_999]);
    app.event(Event::Text("Option 084500".into()));
    app.run_steps(3);
    app.get_by_role_and_label(Role::ListBoxOption, "Option 084500")
        .click();
    app.run_steps(3);
    assert_eq!(app.state(), &[10, 12, 99_999, 84_500]);
    assert!(app.query_all_by_role(Role::ListBoxOption).count() <= 12);
}

/// Create unique large-list labels. Example: item ten retains the official label `a10`.
fn large_labels(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| match index {
            10 => "a10".to_owned(),
            12 => "c12".to_owned(),
            _ => format!("Option {index:06}"),
        })
        .collect()
}

/// Measure completed CPU frames. Example: `100000 open p50=350us p95=510us`.
#[test]
#[ignore = "reports machine-dependent frame durations on request"]
fn select_large_list_frame_times() {
    for count in [1_000, 10_000, 100_000] {
        let labels = large_labels(count);
        let mut app = fixture(&labels);
        measure(&mut app, count, "closed");
        app.get_by_role_and_label(Role::ComboBox, "Options").click();
        app.run_steps(3);
        measure(&mut app, count, "open");
        app.get_by_label("Search Options").type_text("Option 000");
        app.run_steps(3);
        measure(&mut app, count, "filtered");
    }
}

/// Report median and p95 over 20 steady-state frames. Example: a fast frame takes 105 µs.
fn measure(app: &mut Harness<'_, Vec<usize>>, count: usize, phase: &str) {
    let mut samples = [0; 20];
    for sample in &mut samples {
        let start = Instant::now();
        app.step();
        *sample = start.elapsed().as_micros();
    }
    samples.sort_unstable();
    println!(
        "{count:6} {phase:8} p50={:8}us p95={:8}us",
        samples[9], samples[18]
    );
}
