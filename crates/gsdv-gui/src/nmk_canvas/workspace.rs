//! Desktop controls of the workspace node (multi-repo 2.8): its row above the Repo level and
//! the aggregate shown in the work pane when it is opened.
use super::*;
use gsdv_core::i18n::text as tr;

/// Draw the workspace row: `◆ 工作区 <name>` previews the aggregate, `>_` opens the workspace
/// N, then one tab per intent's N opens it. Example: "◆ 工作区 orbit  >_  N · dark-mode".
pub(super) fn row<'s>(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    graph: &Graph,
    index: usize,
    activity: &impl Fn(&str) -> NodeActivity<'s>,
    node_menu: &mut impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    let node = &graph.nodes[index];
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let theme = ant::Theme::current(ui);
        let selected = view.selected == Some(node.id.as_str());
        let caption = format!(
            "◆ {}",
            gsdv_core::nmk_canvas::workspace_title(view.language, &node.label)
        );
        let title = ui.add(
            ant::Button::new(caption.as_str())
                .size(ant::Size::Small)
                .variant(if selected {
                    ant::ButtonVariant::Filled
                } else {
                    ant::ButtonVariant::Text
                }),
        );
        if title.clicked() {
            action = Some(NmkCanvasAction::PreviewStep(Some(node.id.clone())));
        }
        let open = ui.add(
            ant::Button::new(">_")
                .size(ant::Size::Small)
                .variant(ant::ButtonVariant::Text),
        );
        if ant::tooltip(open.clone(), tr(view.language, "Open Agent terminal")).clicked() {
            action = Some(NmkCanvasAction::Select(node.id.clone()));
        }
        let state = activity(&node.id);
        if state != NodeActivity::Idle {
            paint_activity(
                ui,
                pos2(title.rect.left() + 3.0, title.rect.center().y),
                state,
                &theme,
            );
        }
        // A provider retry of the workspace N is named on hover, like the M tab.
        let title = match state.retry() {
            Some(status) => ant::tooltip(title, status),
            None => title,
        };
        if node.questions > 0 {
            ant::typography(ui, ant::TextKind::Warning, tr(view.language, "Question"));
        }
        ant::context_menu(ui, &title, |ui| node_menu(ui, &node.id));
        ant::context_menu(ui, &open, |ui| node_menu(ui, &node.id));
        if let Some(next) = intent_tabs(ui, view, graph, activity, node_menu) {
            action = Some(next);
        }
    });
    action
}

/// One tab per intent's N after the workspace N, e.g. "N · dark-mode" (filled while it is the
/// open conversation); a click opens that N, a question shows a warning dot.
fn intent_tabs<'s>(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    graph: &Graph,
    activity: &impl Fn(&str) -> NodeActivity<'s>,
    node_menu: &mut impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    let theme = ant::Theme::current(ui);
    let mut action = None;
    for node in &graph.nodes[graph.intents.clone()] {
        let selected = view.selected == Some(node.id.as_str());
        let tab = ui.add(
            ant::Button::new(node.label.as_str())
                .size(ant::Size::Small)
                .variant(if selected {
                    ant::ButtonVariant::Filled
                } else {
                    ant::ButtonVariant::Text
                }),
        );
        let dot = pos2(tab.rect.left() + 3.0, tab.rect.center().y);
        let state = activity(&node.id);
        if node.questions > 0 {
            ui.painter().circle_filled(dot, 2.5, theme.warning.normal);
        } else if state != NodeActivity::Idle {
            paint_activity(ui, dot, state, &theme);
        }
        let tab = match state.retry() {
            Some(status) => ant::tooltip(tab, status),
            None => ant::tooltip(tab, tr(view.language, "Open Agent terminal")),
        };
        if tab.clicked() {
            action = Some(NmkCanvasAction::Select(node.id.clone()));
        }
        ant::context_menu(ui, &tab, |ui| node_menu(ui, &node.id));
    }
    action
}

/// Draw the workspace aggregate: per-repository steps, open changes and blocks, coordination
/// nodes, unresolved references and name collisions. Example: one grid row per repository.
pub fn summary(ui: &mut Ui, graph: &Graph, language: AppLanguage) {
    let summary = &graph.summary;
    ant::AntScrollArea::vertical()
        .id_salt("nmk-workspace-summary")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // 8 px rhythm: the aggregate sits off the pane edge.
            egui::Frame::new()
                .inner_margin(8.0)
                .show(ui, |ui| summary_body(ui, summary, language));
        });
}

/// The aggregate's rows inside the padded frame. Example: header line, repo grid, coord list.
fn summary_body(
    ui: &mut Ui,
    summary: &gsdv_core::workspace::nmk::coord::WorkspaceSummary,
    language: AppLanguage,
) {
    ui.spacing_mut().item_spacing.y = 8.0;
    ant::typography(
        ui,
        ant::TextKind::Secondary,
        format!(
            "{} {} · {} {} · {} {}",
            tr(language, "Repository"),
            summary.repos.len(),
            tr(language, "Unresolved references"),
            summary.unresolved,
            tr(language, "Handoff"),
            summary.handoffs
        ),
    );
    egui::Grid::new("nmk-workspace-repos")
        .striped(true)
        .spacing(vec2(16.0, 4.0))
        .show(ui, |ui| {
            for header in [
                tr(language, "Repository"),
                tr(language, "Default branch"),
                "Step",
                tr(language, "In flight"),
                tr(language, "Blocked parts"),
            ] {
                ui.strong(header);
            }
            ui.end_row();
            for repo in &summary.repos {
                let name = if repo.collision {
                    format!("{}  ({})", repo.name, tr(language, "Name collision"))
                } else {
                    repo.name.clone()
                };
                ui.label(name).on_hover_text(repo.rel.display().to_string());
                match &repo.default_branch {
                    Some(branch) => {
                        ui.label(branch);
                    }
                    None => {
                        let kind = if repo.spec {
                            ant::TextKind::Warning
                        } else {
                            ant::TextKind::Secondary
                        };
                        ant::typography(ui, kind, tr(language, "No default branch"));
                    }
                }
                if repo.spec {
                    ui.label(format!("{}/{}", repo.steps.0, repo.steps.1));
                } else {
                    ant::typography(ui, ant::TextKind::Secondary, tr(language, "No spec"));
                }
                ui.label(repo.changes.to_string());
                if repo.blocks > 0 {
                    ant::typography(ui, ant::TextKind::Warning, repo.blocks.to_string());
                } else {
                    ui.label("0");
                }
                ui.end_row();
            }
        });
    // How to fix a repository without a default branch: nothing can be written there before.
    let unknown: Vec<&str> = summary
        .repos
        .iter()
        .filter(|repo| repo.spec && repo.default_branch.is_none())
        .map(|repo| repo.name.as_str())
        .collect();
    if !unknown.is_empty() {
        ant::typography(
            ui,
            ant::TextKind::Warning,
            gsdv_core::i18n::text_with_arg(
                language,
                "No default branch: {repos}. Set it in gsdv: ask an N to run `gsdv nmk branch <repo> <branch>`.",
                "{repos}",
                unknown.join(", "),
            ),
        );
    }
    if !summary.coord.is_empty() {
        ui.strong(tr(language, "Coordination nodes"));
        for item in &summary.coord {
            ui.horizontal(|ui| {
                let label = gsdv_core::nmk_canvas::coord_label(item.coord, language);
                if item.coord.blocked > 0 {
                    ant::typography(ui, ant::TextKind::Warning, label);
                } else {
                    ui.label(label);
                }
                ant::typography(ui, ant::TextKind::Secondary, &item.path);
            });
        }
    }
    for (name, paths) in &summary.collisions {
        let paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        ant::typography(
            ui,
            ant::TextKind::Warning,
            format!(
                "{}: {name} -> {}",
                tr(language, "Name collision"),
                paths.join(", ")
            ),
        );
    }
}
