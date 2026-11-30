#![cfg(feature = "gallery")]

use std::{cell::Cell, collections::BTreeSet, env, fs, path::PathBuf, time::Instant};

use egui::{Context, Event, Id, Key, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};
use egui_antd::{
    Branch, TreeCheckConfig, TreeCheckedStrategy, TreeNodeCheckState, TreeSelectCheckOptions, tree,
    tree_select_checkable, tree_select_checkable_with,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

/// Controlled fixture for updating a large tree through the same public widget on successive frames.
struct LiveTree<'a> {
    /// Current root branches.
    branches: Vec<Branch<'a>>,
    /// Caller-owned values.
    checked: BTreeSet<Vec<usize>>,
    /// The caller's current checkbox filter for the last leaf.
    last_disabled: bool,
    /// Number of evaluated node flags.
    visits: Cell<usize>,
}

/// A 10k-row viewport can navigate to the last row and pick up caller updates on the following frame.
#[test]
fn tree_select_virtualizes_and_reflects_live_inputs() {
    use egui::accesskit::Toggled;

    let labels: Vec<_> = (0..10_000)
        .map(|index| format!("Node {index:06}"))
        .collect();
    let leaves: Vec<_> = labels
        .iter()
        .map(|label| Branch {
            label,
            children: &[],
        })
        .collect();
    let mut changed_leaves = leaves.clone();
    changed_leaves[9_999].label = "Updated leaf";
    let state = LiveTree {
        branches: vec![Branch {
            label: "Root",
            children: &leaves,
        }],
        checked: BTreeSet::new(),
        last_disabled: false,
        visits: Cell::default(),
    };
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state: &mut LiveTree<'_>| {
                let surface = ui.ctx().content_rect();
                ui.painter()
                    .with_clip_rect(surface)
                    .rect_filled(surface, 0, egui::Color32::WHITE);
                let disabled = state.last_disabled;
                let visits = &state.visits;
                let flags = |path: &[usize]| {
                    visits.set(visits.get() + 1);
                    if disabled && path == [0, 9_999] {
                        TreeNodeCheckState::CheckboxDisabled
                    } else {
                        TreeNodeCheckState::Enabled
                    }
                };
                tree_select_checkable_with(
                    ui,
                    Id::unique("live-tree"),
                    "Items",
                    &state.branches,
                    &mut state.checked,
                    TreeSelectCheckOptions::default(),
                    TreeCheckConfig {
                        node_state: Some(&flags),
                        ..Default::default()
                    },
                );
            },
            state,
        );
    app.run_steps(3);
    assert_eq!(app.state().visits.get(), 0);
    app.get_by_label("Items").click();
    app.run_steps(3);
    assert!(app.state().visits.get() < 10);
    app.get_by_label("Expand Root").click();
    app.run_steps(3);
    app.get_by_label("Check Node 000000");
    assert!(app.query_by_label("Check Node 009999").is_none());
    app.key_press(Key::ArrowUp);
    app.run_steps(3);
    app.get_by_label("Check Node 009999");
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let path = PathBuf::from(directory).join("tree-select");
        fs::create_dir_all(&path).expect("create TreeSelect screenshot directory");
        app.render()
            .expect("render keyboard navigation near the last row")
            .save(path.join("95-keyboard-scroll-10000.png"))
            .expect("capture TreeSelect viewport");
    }
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state().checked, BTreeSet::from([vec![0, 9_999]]));

    app.state_mut().branches[0].children = &changed_leaves;
    app.state_mut().last_disabled = true;
    app.step();
    let last = app.get_by_label("Check Updated leaf");
    assert!(last.accesskit_node().is_disabled());
    assert_eq!(last.accesskit_node().toggled(), Some(Toggled::True));
    app.state_mut().checked.clear();
    app.step();
    assert_eq!(
        app.get_by_label("Check Updated leaf")
            .accesskit_node()
            .toggled(),
        Some(Toggled::False)
    );

    app.get_by_label("Search Items").type_text("Updated leaf");
    app.run_steps(3);
    assert!(app.query_by_label("Check Node 009998").is_none());
    app.state_mut().last_disabled = false;
    app.step();
    assert!(
        !app.get_by_label("Check Updated leaf")
            .accesskit_node()
            .is_disabled()
    );
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state().checked, BTreeSet::from([vec![0, 9_999]]));
}

/// A complete nested branch contributes one full child to its parent. Example: removing Alpha B
/// leaves Alpha and Root mixed while Beta stays checked.
#[test]
fn tree_select_derives_nested_checks_from_live_leaf_paths() {
    use egui::accesskit::Toggled;

    let alpha = [
        Branch {
            label: "Alpha A",
            children: &[],
        },
        Branch {
            label: "Alpha B",
            children: &[],
        },
    ];
    let beta = [Branch {
        label: "Beta A",
        children: &[],
    }];
    let groups = [
        Branch {
            label: "Alpha",
            children: &alpha,
        },
        Branch {
            label: "Beta",
            children: &beta,
        },
    ];
    let roots = [Branch {
        label: "Root",
        children: &groups,
    }];
    let mut app = Harness::builder().build_ui_state(
        |ui, checked| {
            tree_select_checkable(
                ui,
                Id::unique("nested-tree"),
                "Items",
                &roots,
                checked,
                TreeSelectCheckOptions::default(),
            );
        },
        BTreeSet::from([vec![0, 0, 0], vec![0, 0, 1], vec![0, 1, 0]]),
    );
    app.get_by_label("Items").click();
    app.run_steps(3);
    for label in ["Check Root", "Check Alpha", "Check Beta"] {
        assert_eq!(
            app.get_by_label(label).accesskit_node().toggled(),
            Some(Toggled::True)
        );
    }
    app.state_mut().remove(&vec![0, 0, 1]);
    // Invalid caller paths must not count as checked children after a topology change.
    app.state_mut().insert(vec![0, 0, 9]);
    app.step();
    for label in ["Check Root", "Check Alpha"] {
        assert_eq!(
            app.get_by_label(label).accesskit_node().toggled(),
            Some(Toggled::Mixed)
        );
    }
    assert_eq!(
        app.get_by_label("Check Beta").accesskit_node().toggled(),
        Some(Toggled::True)
    );
}

/// Summary strategies only visit the selected paths and the children required for conduction.
/// Example: removing a full branch keeps its disabled child's explicit check.
#[test]
fn tree_select_checks_large_partial_branches_without_scanning_unrelated_nodes() {
    let a = [
        Branch {
            label: "Selected",
            children: &[],
        },
        Branch {
            label: "Protected",
            children: &[],
        },
    ];
    let b = [Branch {
        label: "Below barrier",
        children: &[],
    }];
    let mut leaves = vec![
        Branch {
            label: "Unrelated",
            children: &[]
        };
        100_000
    ];
    leaves[0] = Branch {
        label: "Complete branch",
        children: &a,
    };
    leaves[1] = Branch {
        label: "Barrier",
        children: &b,
    };
    let roots = [Branch {
        label: "Wide root",
        children: &leaves,
    }];
    let visits = Cell::new(0);
    let flags = |path: &[usize]| {
        visits.set(visits.get() + 1);
        match path {
            [0, 0, 1] => TreeNodeCheckState::CheckboxDisabled,
            [0, 1] => TreeNodeCheckState::Disabled,
            _ => TreeNodeCheckState::Enabled,
        }
    };
    for strategy in [
        TreeCheckedStrategy::ShowAll,
        TreeCheckedStrategy::ShowParent,
    ] {
        let mut app = Harness::builder().build_ui_state(
            |ui, checked| {
                tree_select_checkable_with(
                    ui,
                    Id::unique("wide-summary"),
                    "Items",
                    &roots,
                    checked,
                    TreeSelectCheckOptions {
                        strategy,
                        ..Default::default()
                    },
                    TreeCheckConfig {
                        node_state: Some(&flags),
                        ..Default::default()
                    },
                );
            },
            BTreeSet::from([vec![0, 0, 0], vec![0, 0, 1], vec![0, 1, 0]]),
        );
        visits.set(0);
        app.step();
        assert!(visits.get() < 24);
        app.get_by_label("Remove Complete branch");
        app.get_by_label("Remove Protected");
        app.get_by_label("Remove Below barrier");
        assert_eq!(
            app.query_by_label("Remove Selected").is_some(),
            strategy == TreeCheckedStrategy::ShowAll,
        );
        assert!(app.query_by_label("Remove Wide root").is_none());

        app.get_by_label("Items").click();
        app.run_steps(3);
        use egui::accesskit::Toggled;
        assert_eq!(
            app.get_by_label("Check Wide root")
                .accesskit_node()
                .toggled(),
            Some(Toggled::Mixed),
        );
        visits.set(0);
        app.step();
        assert!(visits.get() < 64);

        app.get_by_label("Remove Complete branch").click();
        app.run_steps(3);
        assert_eq!(app.state(), &BTreeSet::from([vec![0, 0, 1], vec![0, 1, 0]]));
    }
}

/// Measure CPU time through egui input, layout and paint-list generation at 1k–100k nodes.
#[test]
#[ignore = "manual CPU timings"]
fn tree_scale_cpu() {
    for count in [1_000, 10_000, 100_000] {
        let labels: Vec<_> = (0..count).map(|index| format!("Node {index:06}")).collect();
        let rows: Vec<_> = labels
            .iter()
            .map(|label| Branch {
                label,
                children: &[],
            })
            .collect();
        let branches = [Branch {
            label: "Root",
            children: &rows,
        }];
        benchmark(count, &branches, false);
        benchmark(count, &branches, true);
    }
}

/// Measure one native component and drive its initial pointer actions. Example: clicking Root expands it.
fn benchmark(count: usize, branches: &[Branch<'_>], checkable: bool) {
    let ctx = Context::default();
    let viewport = Rect::from_min_size(pos2(0.0, 0.0), vec2(740.0, 610.0));
    let id = Id::unique("scale");
    let mut checked = BTreeSet::new();
    let mut path = Vec::new();
    let mut time = 0.0;
    let mut trigger = pos2(0.0, 0.0);
    let mut run = |events: Vec<Event>| {
        time += 1.0 / 60.0;
        let start = Instant::now();
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(viewport),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                if checkable {
                    trigger = tree_select_checkable(
                        ui,
                        id,
                        "Items",
                        branches,
                        &mut checked,
                        TreeSelectCheckOptions::default(),
                    )
                    .rect
                    .center();
                } else {
                    tree(ui, id, branches, &mut path);
                }
            },
        );
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        output.textures_delta.clear();
        (elapsed, trigger, output.shapes.len())
    };
    run(Vec::new());
    let mut last = run(Vec::new());
    println!(
        "{count},{},{},p50,p95,shapes",
        if checkable { "TreeSelect" } else { "Tree" },
        "scenario"
    );
    time_frames(
        count,
        if checkable { "closed" } else { "collapsed" },
        last.2,
        &mut run,
    );
    if checkable {
        let _ = run(click_events(last.1));
        run(Vec::new());
        last = run(Vec::new());
        time_frames(count, "open", last.2, &mut run);
        let toggle =
            ctx.read_response(id.with("popup")).expect("popup").rect.min + vec2(16.0, 20.0);
        run(click_events(toggle));
    } else {
        let toggle = ctx
            .read_response(id.with(0_usize).with("switcher"))
            .expect("tree switcher")
            .rect
            .center();
        run(click_events(toggle));
    }
    last = run(Vec::new());
    time_frames(count, "expanded", last.2, &mut run);
    if checkable {
        ctx.memory_mut(|memory| memory.request_focus(id.with("filter")));
        run(Vec::new());
        run(key_events(Key::ArrowUp));
        last = run(Vec::new());
        time_frames(count, "expanded-keyboard-active", last.2, &mut run);
        let search = Event::Text(format!("Node {:06}", count - 1));
        let first = run(vec![search]);
        last = run(Vec::new());
        println!(
            "{count},search-first,{:.3},{:.3},{}",
            first.0, first.0, first.2
        );
        time_frames(count, "search-settled", last.2, &mut run);
        let check = run(key_events(Key::Enter));
        println!("{count},check,{:.3},{:.3},{}", check.0, check.0, check.2);
        last = run(Vec::new());
        time_frames(count, "expanded-after-check", last.2, &mut run);
        assert!(checked.contains(&vec![0, count - 1]));
    }
}

/// Send a complete keyboard press. Example: ArrowUp moves the active row or wraps to the end.
fn key_events(key: Key) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .into()
}

/// Record p50 and p95 between repeated idle UI passes. Example: 21 timings yield the median at index 10.
fn time_frames(
    nodes: usize,
    scenario: &str,
    shapes: usize,
    run: &mut impl FnMut(Vec<Event>) -> (f64, egui::Pos2, usize),
) {
    let mut samples = (0..21).map(|_| run(Vec::new()).0).collect::<Vec<_>>();
    samples.sort_unstable_by(f64::total_cmp);
    println!(
        "{nodes},{scenario},{:.3},{:.3},{shapes}",
        samples[10], samples[19]
    );
}

/// Produce a complete primary click at a screen point.
fn click_events(position: egui::Pos2) -> Vec<Event> {
    [
        Event::PointerMoved(position),
        Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ]
    .into()
}
