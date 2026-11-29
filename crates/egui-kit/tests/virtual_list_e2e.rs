//! Exercise the rendered viewport and real pointer input with 100,000 variable-height rows.
#![cfg(feature = "virtual-list")]

use std::{ops::Range, path::Path, time::Instant};

use egui::{Event, MouseWheelSource, MouseWheelUnit, ScrollArea, TouchPhase, Ui, vec2};
use egui_kit::helper::virtual_list::VirtualList;
use egui_kittest::{Harness, kittest::Queryable};

/// State owned by this scrolling view, for example the visible keys before a prepend.
struct View {
    /// Virtual geometry for messages keyed by immutable message number.
    list: VirtualList<i32>,
    /// Display indices actually painted this frame.
    mounted: Range<usize>,
    /// First row's actual screen top, including the partly clipped portion.
    first_y: f32,
    /// Last row activated by a real pointer event.
    selected: Option<i32>,
    /// Largest number of mounted rows seen in a single frame.
    peak_mounts: usize,
    /// Optional one-frame navigation target.
    jump: Option<i32>,
}

impl View {
    /// Open messages 0 through 99,999, allowing prepend and direct navigation.
    fn new() -> Self {
        let mut list = VirtualList::new(36.0);
        list.replace_keys(0..100_000);
        Self {
            list,
            mounted: 0..0,
            first_y: 0.0,
            selected: None,
            peak_mounts: 0,
            jump: None,
        }
    }

    /// Render and measure natural text wrapping, for example the longer text on odd rows.
    fn draw(ui: &mut Ui, state: &mut Self) {
        ui.horizontal(|ui| {
            if ui.button("Jump").clicked() {
                state.jump = Some(90_000);
            }
            if ui.button("Prepend").clicked() {
                state.list.replace_keys(-500..100_000);
            }
        });
        let mut count = 0;
        let output = state.list.show(ui, ScrollArea::vertical().id_salt("messages"), state.jump.take().as_ref(), |row, _, key| {
            if count == 0 { state.first_y = row.max_rect().top(); }
            count += 1;
            if row.button(format!("Message {key}")).clicked() { state.selected = Some(*key); }
            let text = if key % 2 == 0 {
                "A short message."
            } else {
                "A longer message that wraps to a changing number of lines as the width of the viewport changes."
            };
            row.label(text);
            row.add_space(4.0);
        });
        state.mounted = output.inner;
        assert_eq!(state.mounted.len(), count);
        state.peak_mounts = state.peak_mounts.max(count);
    }

    /// Read the first displayed key and its screen coordinate, for example before resizing.
    fn anchor(&self) -> (i32, f32) {
        (*self.list.key_at(self.mounted.start).unwrap(), self.first_y)
    }
}

/// Save an actual GPU-rendered viewport outside tracked source, for example the narrower wrapped list.
fn save(harness: &mut Harness<'_, View>, name: &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/egui-kit/screenshots/virtual-list");
    std::fs::create_dir_all(&dir).unwrap();
    let image = harness.render().unwrap();
    assert!(image.pixels().any(|p| p != image.get_pixel(0, 0)));
    image.save(dir.join(name)).unwrap();
}

/// Compare the top row and screen position, allowing device-pixel rounding during deep scrolling.
fn assert_anchor(expected: (i32, f32), actual: (i32, f32)) {
    assert_eq!(actual.0, expected.0);
    assert!(
        (actual.1 - expected.1).abs() <= 1.0,
        "expected {expected:?}, saw {actual:?}"
    );
}

/// Jump, activate, wheel, prepend, resize and revisit a real 100,000-row viewport.
#[test]
fn distant_variable_rows_keep_their_screen_position() {
    let mut harness = Harness::builder()
        .with_size(vec2(420.0, 310.0))
        .wgpu()
        .build_ui_state(View::draw, View::new());
    harness.run();
    assert_eq!(harness.state().anchor().0, 0);

    harness.get_by_label("Jump").click();
    harness.run();
    assert_eq!(harness.state().anchor().0, 90_000);
    harness.get_by_label("Message 90001").click();
    harness.run();
    assert_eq!(harness.state().selected, Some(90_001));

    harness.get_by_label("Message 90001").hover();
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -109.0),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Default::default(),
    });
    harness.run();
    let anchor = harness.state().anchor();
    assert!(anchor.0 > 90_000 && anchor.0 < 90_020, "{anchor:?}");
    save(&mut harness, "scrolled.png");

    harness.get_by_label("Prepend").click();
    harness.run();
    assert_anchor(anchor, harness.state().anchor());
    save(&mut harness, "prepended.png");

    harness.set_size(vec2(210.0, 310.0));
    harness.run();
    assert_anchor(anchor, harness.state().anchor());
    save(&mut harness, "resized.png");
    assert!(harness.state().peak_mounts < 20);

    harness.state_mut().jump = Some(99_999);
    harness.run();
    harness.get_by_label("Message 99999").click();
    harness.run();
    assert_eq!(harness.state().selected, Some(99_999));

    let mut samples = Vec::new();
    for index in 0..128 {
        harness.state_mut().jump = Some((index * 3137) % 99_980);
        let start = Instant::now();
        harness.step();
        samples.push(start.elapsed());
        assert_eq!(harness.state().anchor().0, (index * 3137) % 99_980);
        assert!(harness.state().mounted.len() < 20);
    }
    samples.sort_unstable();
    eprintln!(
        "100,500 variable rows, {} jumps, peak mounted {}, frame p50 {:?}, p95 {:?}",
        samples.len(),
        harness.state().peak_mounts,
        samples[64],
        samples[121]
    );
}
