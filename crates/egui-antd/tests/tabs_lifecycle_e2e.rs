use std::{
    cell::RefCell,
    env, fs,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

use egui::{Color32, Role};
use egui_antd::{
    Button, TabBar, TabBarExtras, TabEvent, TabItem, TabNode, TabPlacement, TabReorder,
    TabScrollDirection, TabsOptions, TabsPanelState, TextKind, tabs_with, tabs_with_panel_state,
    typography,
};
use egui_kittest::{Harness, kittest::Queryable};

/// Wrap the default bar and headings, then drop Tab 1 after Tab 3 without changing selection.
#[test]
fn tab_bar_wrappers_reorder_by_key() {
    let mut harness = Harness::builder()
        .with_size([500.0, 240.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, (items, active, replace): &mut ([TabItem<'static>; 3], &'static str, bool)| {
                ui.ctx()
                    .layer_painter(egui::LayerId::background())
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let destination = RefCell::new(None);
                let reorder = |movement: TabReorder<'_>| {
                    let from = items
                        .iter()
                        .position(|item| item.key == movement.key)
                        .unwrap();
                    let to = items
                        .iter()
                        .position(|item| item.key == movement.over)
                        .unwrap();
                    destination.replace(Some((from, to)));
                };
                let bar = |ui: &mut egui::Ui, bar: &mut TabBar<'_, '_>| {
                    if *replace {
                        let labels: Vec<_> = bar.items().filter(|item| !item.disabled).collect();
                        for item in labels {
                            if ui
                                .add(Button::new(format!("Open {}", item.label)))
                                .clicked()
                            {
                                bar.select(item.key);
                            }
                        }
                    } else {
                        bar.default_bar(ui);
                        bar.default_bar(ui);
                    }
                };
                let node = |ui: &mut egui::Ui,
                            tab: TabNode<'_>,
                            default: &mut dyn FnMut(&mut egui::Ui)| {
                    if tab.dragging {
                        ui.painter()
                            .rect_filled(tab.rect, 0, Color32::from_rgb(230, 244, 255));
                    }
                    default(ui);
                };
                let (_, event) = tabs_with(
                    ui,
                    items,
                    Some(active),
                    TabsOptions {
                        render_tab_bar: Some(&bar),
                        render_tab_node: Some(&node),
                        on_tab_reorder: Some(&reorder),
                        ..Default::default()
                    },
                    TabBarExtras::default(),
                    |ui, key| typography(ui, TextKind::Body, format!("Content of Tab Pane {key}")),
                );
                if let Some((from, to)) = destination.into_inner() {
                    if from < to {
                        items[from..=to].rotate_left(1);
                    } else {
                        items[to..=from].rotate_right(1);
                    }
                }
                if let Some(TabEvent::Select(key)) = event {
                    *active = key;
                }
            },
            (
                [
                    TabItem::new("1", "Tab 1"),
                    TabItem::new("2", "Tab 2"),
                    TabItem::new("3", "Tab 3"),
                ],
                "1",
                false,
            ),
        );
    harness.run_steps(4);
    let first = harness
        .get_by_role_and_label(Role::Tab, "Tab 1")
        .rect()
        .center();
    let third = harness
        .get_by_role_and_label(Role::Tab, "Tab 3")
        .rect()
        .center();
    harness.hover_at(first);
    harness.drag_at(first);
    harness.step();
    harness.hover_at(third);
    harness.run_steps(4);
    capture_tabs(&mut harness, "dragging-default-node");
    harness.drop_at(third);
    harness.run_steps(5);
    assert_eq!(harness.state().0.map(|item| item.key), ["2", "3", "1"]);
    assert_eq!(harness.state().1, "1");
    harness.get_by_role_and_label(Role::TabPanel, "Tab 1");
    capture_tabs(&mut harness, "reordered-default-node");
    harness.state_mut().2 = true;
    harness.run_steps(3);
    assert!(harness.query_by_role(Role::Tab).is_none());
    harness.get_by_label("Open Tab 2").click();
    harness.run_steps(4);
    harness.get_by_role_and_label(Role::TabPanel, "Tab 2");
}

/// A regular wheel scroll reports the primary axis of either tab placement.
#[test]
fn tab_scroll_reports_actual_direction() {
    let directions = Rc::new(RefCell::new(Vec::new()));
    for (placement, expected) in [
        (
            TabPlacement::Top,
            [TabScrollDirection::Right, TabScrollDirection::Left],
        ),
        (
            TabPlacement::Start,
            [TabScrollDirection::Bottom, TabScrollDirection::Top],
        ),
    ] {
        let observed = Rc::clone(&directions);
        let mut harness = Harness::builder()
            .with_size([300.0, 180.0])
            .with_theme(egui::Theme::Light)
            .build_ui(move |ui| {
                let items = [
                    TabItem::new("1", "Project overview"),
                    TabItem::new("2", "Team activity"),
                    TabItem::new("3", "Project settings"),
                    TabItem::new("4", "Customer feedback"),
                    TabItem::new("5", "Usage reports"),
                ];
                tabs_with(
                    ui,
                    &items,
                    Some("1"),
                    TabsOptions {
                        placement,
                        on_tab_scroll: Some(&|direction| observed.borrow_mut().push(direction)),
                        ..Default::default()
                    },
                    TabBarExtras::default(),
                    |ui, _| typography(ui, TextKind::Body, "Overview"),
                );
            });
        harness.run_steps(4);
        directions.borrow_mut().clear();
        let pointer = harness
            .get_by_role_and_label(Role::Tab, "Project overview")
            .rect()
            .center();
        harness.hover_at(pointer);
        for (delta, direction) in [(-1000.0, expected[0]), (1000.0, expected[1])] {
            harness.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, delta),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            });
            harness.run_steps(35);
            assert!(!directions.borrow().is_empty());
            assert!(directions.borrow().iter().all(|seen| *seen == direction));
            directions.borrow_mut().clear();
            if delta < 0.0 {
                capture_tabs(
                    &mut harness,
                    match placement {
                        TabPlacement::Top => "scroll-right",
                        _ => "scroll-bottom",
                    },
                );
            }
        }
    }
}

/// Mount and release events observed outside the pane being drawn.
type Events = Rc<RefCell<Vec<(&'static str, String)>>>;

/// A panel-local counter with an externally observable lifetime.
struct Panel {
    /// Stable tab key.
    key: String,
    /// Changes made through the panel's own controls.
    count: usize,
    /// Records mounts and releases for assertion.
    events: Events,
}

impl Drop for Panel {
    /// Observe release of the value. Example: closing key `a` records ("drop", "a").
    fn drop(&mut self) {
        self.events.borrow_mut().push(("drop", self.key.clone()));
    }
}

/// Caller-owned fixture state used by the UI.
struct Fixture {
    /// Panels initialized by Tabs.
    panels: TabsPanelState<Panel>,
    /// The tab chosen by the caller after consuming TabEvent.
    active: &'static str,
    /// Whether the tab strip overrides the item's destruction policy.
    root_destroy: Option<bool>,
    /// Whether a panel fade runs when the active key changes.
    animated: bool,
    /// Whether the list omits Alpha on this frame.
    remove_alpha: bool,
    /// Whether to reverse the list without changing keys.
    reverse: bool,
}

/// Exercise lazy, preset and destroyed panels using the public API.
/// Example: replacing Alpha's key on removal releases its value immediately.
#[test]
fn tabs_lifecycle_retains_forced_panels_and_respects_the_container_override() {
    let events = Events::default();
    let mut harness = harness(&events, Some(false), false);
    assert_eq!(
        *events.borrow(),
        [("mount", "a".into()), ("mount", "b".into())]
    );
    assert!(
        harness
            .query_by_role_and_label(Role::TabPanel, "Bravo")
            .is_none()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::TabPanel, "Charlie")
            .is_none()
    );

    harness.get_by_label("Increment a").click();
    harness.run_steps(4);
    select(&mut harness, "Charlie");
    assert_eq!(events.borrow().last(), Some(&("mount", "c".into())));
    select(&mut harness, "Bravo");
    harness.get_by_label("Increment b").click();
    harness.run_steps(4);
    harness.state_mut().reverse = true;
    harness.run_steps(4);
    select(&mut harness, "Alpha");
    harness.get_by_value("a count 1");
    select(&mut harness, "Bravo");
    harness.get_by_value("b count 1");
    assert_eq!(events.borrow().len(), 3);

    harness.state_mut().root_destroy = Some(true);
    harness.run_steps(4);
    assert!(events.borrow().contains(&("drop", "a".into())));
    assert!(events.borrow().contains(&("drop", "c".into())));
    select(&mut harness, "Alpha");
    harness.get_by_value("a count 0");
    repeat_capture(&mut harness, "panel-lifecycle-remounted");
    select(&mut harness, "Bravo");
    harness.get_by_value("b count 1");
    assert_eq!(
        events
            .borrow()
            .iter()
            .filter(|entry| **entry == ("mount", "b".into()))
            .count(),
        1
    );
    assert!(!events.borrow().contains(&("drop", "b".into())));
    select(&mut harness, "Alpha");
    harness.state_mut().remove_alpha = true;
    harness.run_steps(3);
    assert_eq!(events.borrow().last(), Some(&("drop", "a".into())));
    assert!(harness.query_by_label("Increment a").is_none());
}

/// Exercise deferred release, shortcut reversal and final remount.
/// Example: returning to Alpha during its 300 ms exit keeps its counter.
#[test]
fn tabs_lifecycle_releases_after_fade_and_cancels_a_pending_release() {
    let events = Events::default();
    let mut harness = harness(&events, None, true);
    harness.get_by_label("Increment a").click();
    harness.run_steps(4);
    select(&mut harness, "Bravo");
    harness.run_steps(8);
    assert!(harness.query_by_label("Increment a").is_none());
    assert!(!events.borrow().contains(&("drop", "a".into())));
    select(&mut harness, "Alpha");
    harness.get_by_value("a count 1");
    harness.run_steps(40);
    assert!(!events.borrow().contains(&("drop", "a".into())));

    select(&mut harness, "Bravo");
    harness.run_steps(40);
    assert!(events.borrow().contains(&("drop", "a".into())));
    select(&mut harness, "Alpha");
    harness.get_by_value("a count 0");
    repeat_capture(&mut harness, "panel-lifecycle-returned");
}

/// Compare reordered states at two sizes. Example: 8,192 force-rendered panels retain their values.
#[test]
fn tabs_lifecycle_reorders_large_mounts_without_quadratic_work() {
    let smaller = reorder_cost(1024);
    let larger = reorder_cost(8192);
    eprintln!("Tabs reorder p50: 1024={smaller:?}, 8192={larger:?}");
    assert!(
        larger < smaller * 32,
        "reorder cost {smaller:?} to {larger:?}"
    );
}

/// Time several steady-state frames after initialization and check the keyed value survives.
fn reorder_cost(size: usize) -> Duration {
    let keys: Vec<_> = (0..size).map(|key| key.to_string()).collect();
    let items: Vec<_> = keys
        .iter()
        .map(|key| TabItem {
            force_render: true,
            ..TabItem::new(key, "Tab")
        })
        .collect();
    let reversed: Vec<_> = items.iter().rev().copied().collect();
    let initialized = std::cell::Cell::new(0);
    let mut harness = Harness::builder().with_size([500.0, 270.0]).build_ui_state(
        |ui, (state, reverse, observed)| {
            let (value, _) = tabs_with_panel_state(
                ui,
                if *reverse { &reversed } else { &items },
                Some(keys[0].as_str()),
                TabsOptions::default(),
                TabBarExtras::default(),
                state,
                |key| {
                    initialized.set(initialized.get() + 1);
                    key.parse::<usize>().expect("numeric key")
                },
                |_, _, panel| {
                    *panel += 1;
                    *panel
                },
            );
            *observed = value;
        },
        (TabsPanelState::default(), false, None),
    );
    harness.run_steps(3);
    let mut samples = [Duration::ZERO; 9];
    for elapsed in &mut samples {
        let expected = harness.state().2.unwrap() + 1;
        let reverse = &mut harness.state_mut().1;
        *reverse = !*reverse;
        let began = Instant::now();
        harness.step();
        *elapsed = began.elapsed();
        assert_eq!(harness.state().2, Some(expected));
    }
    assert_eq!(initialized.get(), size);
    samples.sort_unstable();
    samples[samples.len() / 2]
}

/// Open the same fixture in immediate or animated mode.
/// Example: an independently mounted Bravo keeps its count even with a destroy rule.
fn harness(
    events: &Events,
    root_destroy: Option<bool>,
    animated: bool,
) -> Harness<'static, Fixture> {
    let events = Rc::clone(events);
    Harness::builder()
        .with_size([500.0, 270.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 120.0)
        .build_ui_state(
            move |ui, fixture| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let mut items = vec![
                    TabItem {
                        destroy_on_hidden: Some(true),
                        ..TabItem::new("a", "Alpha")
                    },
                    TabItem {
                        force_render: true,
                        destroy_on_hidden: Some(true),
                        ..TabItem::new("b", "Bravo")
                    },
                    TabItem::new("c", "Charlie"),
                ];
                if fixture.remove_alpha {
                    items.remove(0);
                }
                if fixture.reverse {
                    items.reverse();
                }
                let (_, event) = tabs_with_panel_state(
                    ui,
                    &items,
                    Some(fixture.active),
                    TabsOptions {
                        animate_panel: fixture.animated,
                        destroy_on_hidden: fixture.root_destroy,
                        ..Default::default()
                    },
                    TabBarExtras::default(),
                    &mut fixture.panels,
                    |key| {
                        events.borrow_mut().push(("mount", key.to_owned()));
                        Panel {
                            key: key.to_owned(),
                            count: 0,
                            events: Rc::clone(&events),
                        }
                    },
                    |ui, key, panel| {
                        typography(ui, TextKind::Body, format!("{key} count {}", panel.count));
                        if ui.add(Button::new(format!("Increment {key}"))).clicked() {
                            panel.count += 1;
                            ui.ctx().request_repaint();
                        }
                    },
                );
                if let Some(TabEvent::Select(key)) = event {
                    fixture.active = key;
                    ui.ctx().request_repaint();
                }
            },
            Fixture {
                panels: TabsPanelState::default(),
                active: "a",
                root_destroy,
                animated,
                remove_alpha: false,
                reverse: false,
            },
        )
}

/// Change an active key using the painted tab heading.
/// Example: `select(&mut harness, "Bravo")` activates b.
fn select(harness: &mut Harness<'_, Fixture>, label: &str) {
    harness.get_by_role_and_label(Role::Tab, label).click();
    harness.run_steps(4);
}

/// Capture the completed animation at its final opacity.
/// Example: panel-lifecycle-returned.png shows a newly initialized Alpha.
fn repeat_capture(harness: &mut Harness<'_, Fixture>, name: &str) {
    harness.run_steps(40);
    capture_tabs(harness, name);
}

/// Save the rendered frame. Example: save the heading while it is dragged over another tab.
fn capture_tabs<State>(harness: &mut Harness<'_, State>, name: &str) {
    let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") else {
        return;
    };
    let output = Path::new(&directory).join("tabs");
    fs::create_dir_all(&output).expect("create screenshot directory");
    harness
        .render()
        .expect("render Tabs")
        .save(output.join(format!("{name}.png")))
        .expect("save Tabs screenshot");
}
