//! Compact NMK hierarchy controls above the manager/reply area.
use super::*;

/// Build one segment of a joined scope button, e.g. the menu has two square edges.
fn scope_segment<'a>(
    content: impl egui::IntoAtoms<'a>,
    height: f32,
    left: u8,
    right: u8,
) -> egui::Button<'a> {
    egui::Button::new(content)
        .small()
        .min_size(Vec2::splat(height))
        .corner_radius(egui::CornerRadius {
            nw: left,
            sw: left,
            ne: right,
            se: right,
        })
}

/// Draw the document and Agent targets for one scope, e.g. reader / ▾ / >_.
fn scope_control(
    ui: &mut Ui,
    graph: &Graph,
    index: usize,
    choices: &[usize],
    root: bool,
    active: bool,
) -> Option<NmkCanvasAction> {
    let node = &graph.nodes[index];
    let mut action = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let caption = if root { "▤" } else { &node.label };
        let theme = ant::Theme::current(ui);
        let metrics = ant::ThemeMetrics::current(ui);
        let height = metrics.height(ant::Size::Small);
        let radius = metrics.radius(ant::Size::Small).nw;
        let picker = !root || choices.len() > 1;
        let mut job = egui::text::LayoutJob::simple_singleline(
            caption.to_owned(),
            metrics.font(ant::Size::Small),
            theme.text,
        );
        // Reserve space for the arrow and terminal even with a long project name.
        let controls = if picker { 2.0 } else { 1.0 };
        let padding = 2.0 * ui.spacing().button_padding.x;
        job.wrap = egui::text::TextWrapping::truncate_at_width(
            (ui.available_width() - controls * height - padding).max(1.0),
        );
        let mut title = ui.painter().layout_job(job);
        if active {
            let id = egui::Id::unique(("nmk-title-activity-scope", &node.id));
            title_activity::paint(ui.ctx(), id, &mut title, theme.is_dark());
        }
        if ui
            .add(scope_segment(title, height, radius, 0))
            .on_hover_text(&node.label)
            .clicked()
        {
            action = Some(NmkCanvasAction::PreviewStep(Some(node.id.clone())));
        }
        if picker {
            let arrow = ui.add(scope_segment("▾", height, 0, 0));
            egui::Popup::menu(&arrow).show(|ui| {
                for &choice in choices {
                    let option = &graph.nodes[choice];
                    if ui
                        .selectable_label(choice == index, &option.label)
                        .clicked()
                    {
                        action = Some(NmkCanvasAction::PreviewStep(Some(option.id.clone())));
                        ui.close();
                    }
                }
            });
        }
        if ui
            .add(scope_segment(">_", height, 0, radius))
            .on_hover_text(&node.label)
            .clicked()
        {
            action = Some(NmkCanvasAction::Select(node.id.clone()));
        }
    });
    action
}

/// Show the selected project and task's children, e.g. task name opens MD and switches the Step column.
pub(super) fn show<'s>(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    graph: &Graph,
    activity: &impl Fn(&str) -> NodeActivity<'s>,
    node_menu: &mut impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    let mut path = [None; 3];
    let mut cursor = graph
        .demands
        .clone()
        .find(|&i| Some(graph.nodes[i].id.as_str()) == view.navigation);
    while let Some(index) = cursor {
        let node = &graph.nodes[index];
        if let Some(slot) = path.get_mut(node.depth) {
            *slot = Some(index);
        }
        cursor = node.parent;
    }
    let children = |parent| {
        graph
            .demands
            .clone()
            .filter(|&index| graph.nodes[index].parent == parent)
            .collect::<Vec<_>>()
    };
    let mut action = graph
        .workspace
        .and_then(|index| super::workspace::row(ui, view, graph, index, activity, node_menu));
    let roots = children(None);
    let Some(root) = path[0].or_else(|| roots.first().copied()) else {
        return action;
    };
    let projects = children(Some(root));
    let project = path[1].or_else(|| projects.first().copied());
    ui.horizontal(|ui| {
        action = scope_control(
            ui,
            graph,
            root,
            &roots,
            true,
            view.active_titles.contains(graph.nodes[root].id.as_str()),
        )
        .or(action.take());
        if let Some(project) = project {
            action = scope_control(
                ui,
                graph,
                project,
                &projects,
                false,
                view.active_titles
                    .contains(graph.nodes[project].id.as_str()),
            )
            .or(action.take());
        }
    });
    let Some(project) = project else {
        return action;
    };
    let tasks = children(Some(project));
    let task = path[2].or_else(|| tasks.first().copied());
    let steps: Vec<_> = task
        .map(|i| {
            graph
                .demands
                .clone()
                .skip_while(|&n| n <= i)
                .take_while(|&n| graph.nodes[n].depth > 2)
                .collect()
        })
        .unwrap_or_default();
    ui.columns(2, |columns| {
        for (ui, (key, rows)) in columns.iter_mut().zip([("Task", tasks), ("Step", steps)]) {
            ui.weak(gsdv_core::i18n::text(view.language, key));
            ant::AntScrollArea::vertical()
                .id_salt(("nmk-workflow-rows", key))
                .auto_shrink([false, false])
                .show_rows(
                    ui,
                    ant::ThemeMetrics::current(ui).height(ant::Size::Small),
                    rows.len(),
                    |ui, range| {
                        for i in range {
                            let node = &graph.nodes[rows[i]];
                            if let Some(next) = tree_row(
                                ui,
                                view,
                                node,
                                activity,
                                view.active_titles.contains(node.id.as_str()),
                                node_menu,
                            ) {
                                action = Some(next);
                            }
                        }
                    },
                );
        }
    });
    action
}
