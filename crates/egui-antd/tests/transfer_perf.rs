use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers, PointerButton};
use egui_antd::{Transfer, TransferItem, TransferSide, TransferState};
use egui_kittest::{Harness, kittest::Queryable};

/// Measure UI CPU frames for the same records. Example: 10k idle frames omit GPU presentation.
#[test]
#[ignore = "release Transfer CPU timing"]
fn transfer_frame_timing() {
    for size in [1_000, 10_000, 100_000] {
        for mode in ["idle", "filter", "pagination", "ordered"] {
            let labels: Vec<_> = (0..size)
                .map(|index| format!("Project {index:06}"))
                .collect();
            let items: Vec<_> = labels
                .iter()
                .enumerate()
                .map(|(key, label)| TransferItem {
                    key,
                    label,
                    description: "Shared design asset",
                    disabled: key % 41 == 0,
                })
                .collect();
            let mut state = TransferState::default();
            if mode == "ordered" {
                state.set_target_keys((0..size).step_by(5).rev());
            } else {
                state.target_keys.extend((0..size).step_by(5));
            }
            let mut harness = Harness::builder()
                .with_size([740.0, 610.0])
                .with_theme(egui::Theme::Light)
                .with_accessibility_check(false)
                .build_ui_state(
                    |ui, (state, passes)| {
                        *passes += 1;
                        Transfer {
                            id: ui.make_persistent_id("timed Transfer"),
                            items: &items,
                            source_title: "Source",
                            target_title: "Target",
                            searchable: true,
                            show_select_all: true,
                            filter_option: None,
                            one_way: false,
                            page_size: (mode == "pagination").then_some(25),
                        }
                        .show(ui, state);
                    },
                    (state, 0),
                );
            harness.run_steps(6);
            if mode == "filter" || mode == "ordered" {
                harness.get_by_label("Search Source").click();
                harness.run_steps(3);
            }
            let mut input_frames = Vec::new();
            let mut result_frames = Vec::new();
            for index in 0..30 {
                let prefix = index % (size / 1000).min(12);
                let query = format!("Project {prefix:03}");
                let next = index % 2 == 0;
                match mode {
                    "filter" | "ordered" => {
                        harness.input_mut().events.extend([
                            Event::Key {
                                key: Key::A,
                                physical_key: None,
                                pressed: true,
                                repeat: false,
                                modifiers: Modifiers::COMMAND,
                            },
                            Event::Key {
                                key: Key::A,
                                physical_key: None,
                                pressed: false,
                                repeat: false,
                                modifiers: Modifiers::COMMAND,
                            },
                            Event::Text(query.clone()),
                        ]);
                    }
                    "pagination" => {
                        let label = if next {
                            "Next Source page"
                        } else {
                            "Previous Source page"
                        };
                        let pos = harness.get_by_label(label).rect().center();
                        harness.input_mut().events.extend([
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed: true,
                                modifiers: Modifiers::NONE,
                            },
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed: false,
                                modifiers: Modifiers::NONE,
                            },
                        ]);
                    }
                    _ => {}
                }
                input_frames.push(time_frame(&mut harness));
                if mode == "filter" || mode == "ordered" {
                    assert_eq!(harness.state().0.query(TransferSide::Source), query);
                } else if mode == "pagination" {
                    assert_eq!(
                        harness.state().0.page(TransferSide::Source),
                        usize::from(next)
                    );
                }
                result_frames.push(time_frame(&mut harness));
                if mode == "filter" || mode == "ordered" {
                    let first_match = format!("Project {:06}", prefix * 1000 + 1);
                    harness.get_by_label(&first_match);
                }
            }
            for (phase, mut elapsed) in [("input", input_frames), ("result", result_frames)] {
                elapsed.sort_unstable();
                println!(
                    "{size:>6} {mode:<10} {phase:<6} p50 {:>8.3} ms p95 {:>8.3} ms",
                    millis(elapsed[elapsed.len() / 2]),
                    millis(elapsed[elapsed.len() * 95 / 100]),
                );
            }
        }
    }
}

/// Time one complete CPU frame. Example: three raw input events are consumed by one pass.
fn time_frame(harness: &mut Harness<'_, (TransferState<usize>, usize)>) -> Duration {
    harness.state_mut().1 = 0;
    // Harness::step runs one frame per queued kit event. RawInput batches events into one frame.
    let start = Instant::now();
    harness.step();
    let elapsed = start.elapsed();
    assert_eq!(harness.state().1, 1);
    elapsed
}

/// Convert a duration to milliseconds. Example: 3000 μs → 3 ms.
fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}
