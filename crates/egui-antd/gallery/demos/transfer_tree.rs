use std::collections::BTreeSet;

use egui::Ui;
use egui_antd::{
    Branch, Transfer, TransferItem, TransferListBody, TransferPresentation, TransferRendering,
    TransferState, TreeCheckConfig, TreeCheckPresentation, TreeNodeCheckState,
    tree_checkable_presented,
};

/// Draw Tree Transfer with independent parent and child selection.
/// Example: moving 0-1-0 leaves a checked, disabled source node.
pub fn show(ui: &mut Ui, state: &mut TransferState<&'static str>) {
    const CHILDREN: &[Branch<'_>] = &[
        Branch {
            label: "0-1-0",
            children: &[],
        },
        Branch {
            label: "0-1-1",
            children: &[],
        },
    ];
    const ROOTS: &[Branch<'_>] = &[
        Branch {
            label: "0-0",
            children: &[],
        },
        Branch {
            label: "0-1",
            children: CHILDREN,
        },
        Branch {
            label: "0-2",
            children: &[],
        },
        Branch {
            label: "0-3",
            children: &[],
        },
        Branch {
            label: "0-4",
            children: &[],
        },
    ];
    const NODES: &[(&str, &[usize])] = &[
        ("0-0", &[0]),
        ("0-1", &[1]),
        ("0-1-0", &[1, 0]),
        ("0-1-1", &[1, 1]),
        ("0-2", &[2]),
        ("0-3", &[3]),
        ("0-4", &[4]),
    ];
    let items: Vec<_> = NODES
        .iter()
        .map(|&(key, _)| TransferItem {
            key,
            label: key,
            description: "",
            disabled: false,
        })
        .collect();
    let target = state.target_keys().clone();
    let id = ui.make_persistent_id("tree transfer");
    let mut draw = |ui: &mut Ui, body: &mut TransferListBody<'_, '_, &'static str>| {
        let mut checked: BTreeSet<_> = NODES
            .iter()
            .filter_map(|&(key, path)| {
                (target.contains(key) || body.selected_keys().contains(key)).then(|| path.to_vec())
            })
            .collect();
        let node_state = |path: &[usize]| {
            if body.disabled
                || NODES
                    .iter()
                    .any(|&(key, node)| node == path && target.contains(key))
            {
                TreeNodeCheckState::Disabled
            } else {
                TreeNodeCheckState::Enabled
            }
        };
        let changed = egui::Frame::new()
            .inner_margin(8)
            .show(ui, |ui| {
                tree_checkable_presented(
                    ui,
                    id.with("source tree"),
                    ROOTS,
                    &mut checked,
                    TreeCheckConfig {
                        check_strictly: true,
                        node_state: Some(&node_state),
                    },
                    TreeCheckPresentation {
                        expand_all: true,
                        check_on_title: true,
                        ..Default::default()
                    },
                )
            })
            .inner;
        if changed {
            for (index, item) in body.items.iter().enumerate() {
                if let Some((_, path)) = NODES.iter().find(|(key, _)| *key == item.key) {
                    body.select(index, checked.contains(*path));
                }
            }
        }
    };
    Transfer {
        id,
        items: &items,
        source_title: "Source",
        target_title: "Target",
        searchable: false,
        show_select_all: false,
        filter_option: None,
        one_way: false,
        page_size: None,
    }
    .show_with(
        ui,
        state,
        TransferPresentation::default(),
        TransferRendering {
            section_size: Some(egui::vec2(180.0, 300.0)),
            ..Default::default()
        },
        None,
        [Some(&mut draw), None],
    );
}
