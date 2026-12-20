//! The NMK view's cross-repository document tree on the desktop (repository > project > task >
//! step, `↗` rows under coordination nodes), above the reply area. Its rows come from
//! [`gsdv_core::nmk_tree::rows`], rebuilt only when the projection, the ledger revision or the
//! language changes, never per frame; this module owns what is the desktop's: folds, the jump
//! scroll and the one-line 「改」 input. The selected row is the node the workspace navigates
//! to (`DesktopView::navigation`), so the tree and the center never disagree.
use super::*;
use gsdv_core::nmk_tree::{Level, Row, StatusKind};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Indent per tree level, in points (8 px rhythm).
const INDENT: f32 = 16.0;

/// Width of the fold marker / `↗` slot, in points.
const MARKER: f32 = 16.0;

/// Fewest points a title keeps before its status, e.g. "Delete…".
const MIN_TITLE: f32 = 64.0;

/// The tree's view state for one workspace, kept in egui temp memory between frames (taken out
/// while drawn, so it is never copied). Example: svc-b folded, the 「改」 input open on t001.
#[derive(Clone, Default)]
struct Tree {
    /// Projection the rows were built from; a new one rebuilds them.
    nodes: Arc<[Node]>,
    /// Ledger revision and language the rows were built at, e.g. Some((42, Chinese)).
    built: Option<(u64, AppLanguage)>,
    /// Rows in preorder.
    rows: Vec<Row>,
    /// The user's folds this session by node ID, e.g. {"n-root-r001-p001": false}.
    folds: BTreeMap<String, bool>,
    /// Rows shown, in order.
    visible: Vec<usize>,
    /// Row to scroll into view on the next frame, after a `↗` jump.
    follow: Option<usize>,
    /// The open 「改」 input; None when it is closed.
    edit: Option<Edit>,
}

/// The open 「改」 input: which node it speaks about and what is typed so far.
/// Example: Edit { node: "n-root-r001-p001-t001", name: "orbitws#t001 Fav", text: "先做后端" }.
#[derive(Clone)]
struct Edit {
    /// The node the words are about, e.g. "n-root-r001-p001-t001".
    node: String,
    /// Its ID and title for the prompt, e.g. "orbitws#t001 Fav".
    name: String,
    /// The typed text, e.g. "先做后端".
    text: String,
    /// The input still has to take the keyboard (once, right after it opened).
    focus: bool,
}

/// What a row asks for after it was drawn.
enum RowClick {
    /// Fold or unfold the row.
    Toggle,
    /// Open the row's document (a `↗` row jumps to its node first).
    Open,
    /// Open the N that owns the row's node.
    Owner,
    /// Open the 「改」 input for the row.
    Change,
    /// A command from the row's context menu, e.g. a step's start.
    Menu(NmkCanvasAction),
}

impl Tree {
    /// Rebuild the rows after a new projection, a ledger change (`rev`) or a language switch;
    /// a frame with none of them rebuilds nothing. Example: c4 lands (rev 41 -> 42) -> rebuilt.
    fn sync(&mut self, graph: &Graph, view: &DesktopView<'_>) {
        let key = (view.ledger_rev, view.language);
        if Arc::ptr_eq(&graph.nodes, &self.nodes) && self.built == Some(key) {
            return;
        }
        let now = gsdv_core::file_sink::now_ms();
        self.rows = gsdv_core::nmk_tree::rows(
            graph,
            view.state,
            view.requirements,
            view.facts,
            view.language,
            now,
        );
        self.nodes = Arc::clone(&graph.nodes);
        self.built = Some(key);
        self.follow = None;
        self.relist();
    }

    /// Whether the row shows the rows under it: the user's fold, else open for a repository and
    /// for a node with in-flight work under it. Example: a task with a developing step -> true.
    fn open(&self, at: usize) -> bool {
        let row = &self.rows[at];
        if !row.branch || row.reference {
            return false;
        }
        self.folds
            .get(&row.node)
            .copied()
            .unwrap_or(row.depth == 0 || row.in_flight > 0)
    }

    /// Recompute the shown rows after a fold or rebuild. Example: folding a task hides its
    /// steps and its `↗` rows.
    fn relist(&mut self) {
        self.visible.clear();
        let mut hidden_below: Option<usize> = None;
        for at in 0..self.rows.len() {
            let depth = self.rows[at].depth;
            if let Some(limit) = hidden_below {
                if depth > limit {
                    continue;
                }
                hidden_below = None;
            }
            self.visible.push(at);
            if self.rows[at].branch && !self.open(at) {
                hidden_below = Some(depth);
            }
        }
    }

    /// Fold or unfold a row, remembered for the session. Example: ▸ on a project opens it.
    fn toggle(&mut self, at: usize) {
        let open = self.open(at);
        self.folds.insert(self.rows[at].node.clone(), !open);
        self.relist();
    }

    /// Unfold every row above the target of `↗` row `at` and scroll it into view on the next
    /// frame; returns the target row. Example: `↗ svc-b#bbbbbb` -> svc-b, its project and task
    /// open, Some(row of bbbbbb).
    fn jump(&mut self, at: usize) -> Option<usize> {
        let target = self.rows[at].target?;
        let mut above = self.rows[target].parent;
        while let Some(row) = above {
            self.folds.insert(self.rows[row].node.clone(), true);
            above = self.rows[row].parent;
        }
        self.relist();
        self.follow = Some(target);
        Some(target)
    }

    /// The right-aligned text of a row and its ink: the in-flight count of a folded row, then
    /// the status (a step's and an in-flight node's always, a folded row's first in flight
    /// below). Example: a folded task with three steps in flight -> ("(3) K1 Developing", Moving).
    fn right(
        &self,
        at: usize,
        language: AppLanguage,
        now: u64,
    ) -> Option<(String, Option<StatusKind>)> {
        let row = &self.rows[at];
        let folded = row.reference || (row.branch && !self.open(at));
        let status = if folded {
            row.folded_status()
        } else if row.level == Level::Step || row.in_flight_own {
            row.status.as_ref()
        } else {
            None
        };
        let count = (folded && row.level != Level::Step && row.in_flight > 0)
            .then(|| format!("({})", row.in_flight));
        let line = status.map(|status| (status.line(language, now), status.kind));
        match (count, line) {
            (Some(count), Some((text, kind))) => Some((format!("{count} {text}"), Some(kind))),
            (Some(count), None) => Some((count, None)),
            (None, Some((text, kind))) => Some((text, Some(kind))),
            (None, None) => None,
        }
    }
}

/// Draw the workspace row, the tree and the open 「改」 input in the navigation area; returns
/// at most one command. Example: a click on "t001 Fav" -> PreviewStep(t001); 「改」, "先做后端",
/// Enter -> Tell { node: t001, text: "先做后端" }.
pub(super) fn show<'s>(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    graph: &Graph,
    activity: &impl Fn(&str) -> NodeActivity<'s>,
    node_menu: &mut impl FnMut(&mut Ui, &str),
) -> Option<NmkCanvasAction> {
    let mut action = graph
        .workspace
        .and_then(|index| super::workspace::row(ui, view, graph, index, activity, node_menu));
    let id = egui::Id::unique(("nmk-tree", view.workspace));
    let mut tree = ui
        .data_mut(|data| data.remove_temp::<Tree>(id))
        .unwrap_or_default();
    tree.sync(graph, view);
    let metrics = ant::ThemeMetrics::current(ui);
    let height = metrics.height(ant::Size::Small);
    // The open input takes two rows (prompt, field) under the tree.
    let input = if tree.edit.is_some() {
        2.0 * height + 8.0
    } else {
        0.0
    };
    let room = (ui.available_height() - input).max(height);
    let selected = view.navigation.and_then(|node| {
        tree.rows
            .iter()
            .position(|row| !row.reference && row.node == node)
    });
    let mut scroll = ant::AntScrollArea::vertical()
        .id_salt(("nmk-tree-rows", view.workspace))
        .max_height(room)
        .auto_shrink([false, false]);
    if let Some(target) = tree.follow.take()
        && let Some(line) = tree.visible.iter().position(|&at| at == target)
    {
        // Center the jump target in the viewport.
        scroll = scroll.vertical_scroll_offset((line as f32 * height - room / 2.0).max(0.0));
    }
    let now = gsdv_core::file_sink::now_ms();
    let mut clicked = None;
    scroll.show_rows(ui, height, tree.visible.len(), |ui, range| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for line in range {
            let at = tree.visible[line];
            if let Some(click) = row_ui(
                ui,
                view,
                &tree,
                at,
                selected == Some(at),
                activity,
                node_menu,
                now,
            ) {
                clicked = Some((at, click));
            }
        }
    });
    if let Some((at, click)) = clicked {
        let node = tree.rows[at].node.clone();
        action = match click {
            RowClick::Toggle => {
                tree.toggle(at);
                None
            }
            RowClick::Open => {
                let shown = if tree.rows[at].reference {
                    tree.jump(at).unwrap_or(at)
                } else {
                    at
                };
                Some(NmkCanvasAction::PreviewStep(Some(
                    tree.rows[shown].node.clone(),
                )))
            }
            RowClick::Owner => Some(NmkCanvasAction::Select(node)),
            RowClick::Change => {
                let row = &tree.rows[at];
                tree.edit = Some(Edit {
                    node,
                    name: format!("{} {}", row.id, row.title).trim().to_owned(),
                    text: String::new(),
                    focus: true,
                });
                None
            }
            RowClick::Menu(command) => Some(command),
        }
        .or(action);
    }
    if let Some(tell) = input_ui(ui, view, &mut tree) {
        action = Some(tell);
    }
    ui.data_mut(|data| data.insert_temp(id, tree));
    action
}

/// Draw one row: indent, fold marker (or `↗`), ID and title (shimmering while its N is in a
/// turn), a question mark, the right-aligned status, `>_` and, on the selected row, 「改」.
/// The whole row opens its document; the hover has the full text when something was cut.
/// Example: "▾ t001 Fav            (1) K1 Developing  >_ 改".
#[allow(clippy::too_many_arguments)]
fn row_ui<'s>(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    tree: &Tree,
    at: usize,
    selected: bool,
    activity: &impl Fn(&str) -> NodeActivity<'s>,
    node_menu: &mut impl FnMut(&mut Ui, &str),
    now: u64,
) -> Option<RowClick> {
    let row = &tree.rows[at];
    let theme = ant::Theme::current(ui);
    let metrics = ant::ThemeMetrics::current(ui);
    let height = metrics.height(ant::Size::Small);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let id_text = if row.reference {
        row.id.as_str()
    } else {
        row.short.as_str()
    };
    let name = format!("{id_text} {}", row.title).trim().to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &name));
    // Selected: the primary's light fill; hovered: the neutral hover fill.
    let fill = if selected {
        theme.primary.background
    } else if ui.rect_contains_pointer(rect) {
        theme.hover_fill
    } else {
        egui::Color32::TRANSPARENT
    };
    let radius = metrics.radius(ant::Size::Small);
    ui.painter().rect_filled(rect, radius, fill);
    let mut click = None;
    // Buttons from the right edge: 「改」 (selected row only), then `>_`.
    let mut buttons = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(4.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    buttons.spacing_mut().item_spacing.x = 2.0;
    if selected {
        let change = buttons.add(
            ant::Button::new(gsdv_core::i18n::text(view.language, "Change"))
                .size(ant::Size::Small)
                .color(ant::ButtonColor::Primary)
                .variant(ant::ButtonVariant::Text),
        );
        if change.clicked() {
            click = Some(RowClick::Change);
        }
    }
    let hint = gsdv_core::i18n::text(view.language, "Open Agent");
    let icon = ant::OfficialIcon::find("code", ant::IconStyle::Outlined).expect("bundled icon");
    let owner = buttons.add(
        ant::Button::icon_only(hint, icon)
            .size(ant::Size::Small)
            .color(ant::ButtonColor::Primary)
            .variant(ant::ButtonVariant::Text),
    );
    if ant::tooltip(owner, hint).clicked() {
        click = Some(RowClick::Owner);
    }
    let right_edge = buttons.available_rect_before_wrap().right() - 8.0;
    // Left part: indent, then the marker slot.
    let mut x = rect.left() + 8.0 + row.depth as f32 * INDENT;
    let marker = Rect::from_min_size(pos2(x, rect.top()), vec2(MARKER, height));
    let open = tree.open(at);
    if row.reference {
        let arrow = ui.painter().layout_no_wrap(
            "↗".to_owned(),
            metrics.font(ant::Size::Small),
            theme.primary.normal,
        );
        let at = marker.center() - arrow.size() / 2.0;
        ui.painter().galley(at, arrow, theme.primary.normal);
    } else if row.branch {
        let caret = if open { "caret-down" } else { "caret-right" };
        let icon = ant::OfficialIcon::find(caret, ant::IconStyle::Filled).expect("bundled icon");
        icon.paint_centered(ui, marker.center(), 10.0, theme.muted);
        let fold = ui.interact(marker, response.id.with("fold"), Sense::click());
        fold.widget_info(|| {
            let mark = if open { "▾" } else { "▸" };
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{mark} {name}"))
        });
        if fold.clicked() {
            click = Some(RowClick::Toggle);
        }
    }
    x += MARKER + 4.0;
    let small = metrics.font(ant::Size::Small);
    let body = metrics.font(ant::Size::Middle);
    let painter = ui.painter_at(rect);
    let center = rect.center().y;
    if !id_text.is_empty() {
        let id = painter.layout_no_wrap(id_text.to_owned(), small.clone(), theme.muted);
        painter.galley(pos2(x, center - id.size().y / 2.0), id.clone(), theme.muted);
        x += id.size().x + 6.0;
    }
    // A question from the node (or, folded, from below it) is a warning mark after the title.
    let asks = row.questions > 0 || (!open && row.questions_below > 0);
    let mark =
        asks.then(|| painter.layout_no_wrap(" !".to_owned(), body.clone(), theme.warning.normal));
    let mark_width = mark.as_ref().map_or(0.0, |mark| mark.size().x);
    let right = tree.right(at, view.language, now);
    let status = right.as_ref().map(|(text, kind)| {
        let ink = match kind {
            Some(StatusKind::Moving) => theme.primary.normal,
            Some(StatusKind::Waiting) => theme.warning.normal,
            Some(StatusKind::Landed) | None => theme.muted,
        };
        (
            painter.layout_no_wrap(text.clone(), small.clone(), ink),
            ink,
        )
    });
    // The status shows while the title keeps at least MIN_TITLE (or all of a shorter one).
    let title_full = painter
        .layout_no_wrap(row.title.clone(), body.clone(), theme.text)
        .size()
        .x;
    let room = right_edge - x - mark_width;
    let status =
        status.filter(|(galley, _)| room - galley.size().x - 8.0 >= title_full.min(MIN_TITLE));
    let title_room = match &status {
        Some((galley, _)) => room - galley.size().x - 8.0,
        None => room,
    };
    let mut job = egui::text::LayoutJob::simple_singleline(row.title.clone(), body, theme.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(title_room.max(1.0));
    let mut title = painter.layout_job(job);
    let cut = title.elided || status.is_none() && right.is_some();
    if view.active_titles.contains(row.node.as_str()) && !row.reference {
        let shimmer = egui::Id::unique(("nmk-title-activity-tree", &row.node));
        title_activity::paint(ui.ctx(), shimmer, &mut title, theme.is_dark());
    }
    let title_width = title.size().x;
    painter.galley(pos2(x, center - title.size().y / 2.0), title, theme.text);
    if let Some(mark) = mark {
        let y = center - mark.size().y / 2.0;
        painter.galley(pos2(x + title_width, y), mark, theme.warning.normal);
    }
    if let Some((galley, ink)) = status {
        let at = pos2(right_edge - galley.size().x, center - galley.size().y / 2.0);
        painter.galley(at, galley, ink);
    }
    // A provider retry, a wait or an undelivered turn is a warning dot, named on hover.
    let state = if row.reference {
        NodeActivity::Idle
    } else {
        activity(&row.node)
    };
    let mut response = match state.retry() {
        Some(status) => {
            paint_activity(ui, pos2(rect.left() + 4.0, center), state, &theme);
            ant::tooltip(response, status)
        }
        None => response,
    };
    if cut {
        let mut tip = name.clone();
        if let Some((text, _)) = &right {
            tip = format!("{tip}  {text}");
        }
        response = response.on_hover_text(tip);
    }
    ant::context_menu(ui, &response, |ui| {
        let commands = view
            .requirements
            .iter()
            .find(|requirement| requirement.id == row.node)
            .map(|requirement| gsdv_core::nmk_canvas::step_menu(requirement, view.language))
            .unwrap_or_default();
        for (label, command) in &commands {
            if ant::menu_action(ui, label).clicked() {
                click = Some(RowClick::Menu(command.clone()));
                ui.close();
            }
        }
        if !commands.is_empty() {
            ant::divider(ui, None);
        }
        node_menu(ui, &row.node);
    });
    if click.is_none() && response.clicked() {
        click = Some(RowClick::Open);
    }
    click
}

/// Draw the open 「改」 input under the tree: 「对 <ID 标题> 说：」 over a one-line field. Enter
/// sends a non-empty text to the node's owner N and closes it, Esc closes it. Example:
/// "先做后端", Enter -> Some(Tell { node: t001, text: "先做后端" }).
fn input_ui(ui: &mut Ui, view: &DesktopView<'_>, tree: &mut Tree) -> Option<NmkCanvasAction> {
    let edit = tree.edit.as_mut()?;
    ui.add_space(8.0);
    let prompt =
        gsdv_core::i18n::text_with_arg(view.language, "Tell {node}: ", "{node}", &edit.name);
    let label = ui.add(
        egui::Label::new(egui::RichText::new(prompt).color(ant::Theme::current(ui).muted))
            .truncate(),
    );
    let field = ui.add(
        ant::Input::new(&mut edit.text)
            .size(ant::Size::Small)
            .labelled_by(label.id)
            .width(ui.available_width()),
    );
    // Take the keyboard once when the input opens; never per frame (it breaks the input method).
    if std::mem::take(&mut edit.focus) {
        field.request_focus();
    }
    let ended = field.lost_focus() || field.has_focus();
    let (enter, escape) = ui.input(|input| {
        (
            input.key_pressed(egui::Key::Enter),
            input.key_pressed(egui::Key::Escape),
        )
    });
    if ended && escape {
        tree.edit = None;
        return None;
    }
    if !(ended && enter) {
        return None;
    }
    let edit = tree.edit.take()?;
    let text = edit.text.trim();
    (!text.is_empty()).then(|| NmkCanvasAction::Tell {
        node: edit.node,
        text: text.to_owned(),
    })
}
