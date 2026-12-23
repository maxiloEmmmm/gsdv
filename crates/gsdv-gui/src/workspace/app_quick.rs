//! The quick actions panel: large tiles in the middle of the window, first what is under the
//! pointer and the way back, below a line the pages and settings every place shares
//! ([`QuickPlace`]). A right click opens it wherever no menu of its own is; its tiles come from
//! [`app_quick_tiles`](super::app_quick_tiles). It lies on the app's overlay stack: a submenu is
//! another panel on top, Esc and a click outside close one.
use super::app_quick_tiles::{Act, Tile};
use super::*;
use egui::{Align2, CornerRadius, FontId, Key, Modifiers, vec2};
use egui_antd::{IconColors, IconStyle, OfficialIcon};
use gsdv_core::workspace::controller::route::Page;
use gsdv_core::workspace::quick_entries::{QuickEntry, QuickPlace};

/// Size of a tile in points.
const TILE: Vec2 = Vec2::new(116.0, 88.0);
/// Space between two tiles.
const GAP: f32 = 8.0;
/// Space the line between the groups takes.
const LINE: f32 = 17.0;
/// Tiles in a row at most.
const COLUMNS: usize = 5;
/// Side of a tile's icon.
const ICON: f32 = 26.0;
/// Title and margins of the dialog around the tiles, as [`app_overlay::AppModal`] counts them.
const CHROME: f32 = 80.0;

/// What the last right click of the frame was on, for the panel it opens.
#[derive(Default)]
pub(super) enum Under {
    /// Nothing with entries of its own.
    #[default]
    Nothing,
    /// Something with entries, which come first, e.g. m1's row -> [Restart, New session…, Stop].
    Tiles(Vec<Tile>),
    /// A program that takes the mouse: the click is its own and no panel opens.
    Program,
}

/// One open panel, e.g. {title: "Quick actions", tiles: […], footer: 4, selected: 0}.
pub(super) struct QuickPanel {
    /// Its title, e.g. "Effort" for a submenu.
    title: String,
    /// The tiles of both groups.
    tiles: Vec<Tile>,
    /// Number of the first tile below the line; the tile count without a second group.
    footer: usize,
    /// The tile Enter takes.
    selected: usize,
}

impl QuickPanel {
    /// A panel with one group. Example: ("Effort", [low, high]) -> two tiles, no line.
    pub(super) fn submenu(title: String, tiles: Vec<Tile>) -> Self {
        Self {
            title,
            footer: tiles.len(),
            tiles,
            selected: 0,
        }
    }

    /// Whether it has both groups, with the line between. Example: a submenu -> false.
    fn divided(&self) -> bool {
        self.footer > 0 && self.footer < self.tiles.len()
    }

    /// Row and column of tile `at` in a grid of `columns`; the group below the line starts a new
    /// row. Example: 6 tiles above, 5 columns: tile 6 -> (2, 0).
    fn place(&self, at: usize, columns: usize) -> (usize, usize) {
        match at.checked_sub(self.footer) {
            None => (at / columns, at % columns),
            Some(at) => (self.footer.div_ceil(columns) + at / columns, at % columns),
        }
    }

    /// Move the selection. Example: Down on tile 1 of 5 columns -> tile 6; Right on the last -> the
    /// first.
    fn step(&mut self, key: Key, columns: usize) {
        let count = self.tiles.len();
        match key {
            Key::ArrowRight | Key::Tab => self.selected = (self.selected + 1) % count,
            Key::ArrowLeft => self.selected = (self.selected + count - 1) % count,
            _ => {
                let (row, column) = self.place(self.selected, columns);
                let next = (0..count)
                    .map(|at| (at, self.place(at, columns)))
                    .filter(|(_, (to, _))| match key {
                        Key::ArrowUp => *to < row,
                        _ => *to > row,
                    })
                    .min_by_key(|(_, (y, x))| (row.abs_diff(*y), column.abs_diff(*x)));
                if let Some((at, _)) = next {
                    self.selected = at;
                }
            }
        }
    }

    /// Paint the tiles and return the one a click or Enter took; without `active` the panel only
    /// shows. Example: Enter on "Terminal" -> Some(its number).
    fn show(&mut self, ui: &mut Ui, columns: usize, active: bool) -> Option<usize> {
        let mut taken = None;
        if active {
            for key in [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::Tab,
            ] {
                if ui.input_mut(|input| input.consume_key(Modifiers::NONE, key)) {
                    self.step(key, columns);
                }
            }
            let enter = |key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
            if enter(Key::Enter) || enter(Key::Space) {
                taken = Some(self.selected);
            }
        }
        let rows = self.place(self.tiles.len() - 1, columns).0 + 1;
        let line = self.divided();
        let width = columns as f32 * (TILE.x + GAP) - GAP;
        let height = rows as f32 * (TILE.y + GAP) - GAP + if line { LINE } else { 0.0 };
        egui_antd::AntScrollArea::vertical()
            .id_salt("quick-tiles")
            .max_height(ui.available_height())
            .show(ui, |ui| {
                let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                if line {
                    let row = self.footer.div_ceil(columns) as f32;
                    let y = area.top() + row * (TILE.y + GAP) - GAP / 2.0 + LINE / 2.0;
                    let stroke = Stroke::new(1.0, theme::border());
                    ui.painter().hline(area.x_range(), y.round(), stroke);
                }
                let moved = ui.input(|input| input.pointer.delta() != Vec2::ZERO);
                for at in 0..self.tiles.len() {
                    let (row, column) = self.place(at, columns);
                    let below = if line && at >= self.footer { LINE } else { 0.0 };
                    let offset = vec2(column as f32, row as f32) * (TILE + Vec2::splat(GAP));
                    let rect = Rect::from_min_size(area.min + offset + vec2(0.0, below), TILE);
                    let tile = &self.tiles[at];
                    let shown = at == self.selected;
                    let response = paint_tile(ui, rect, tile, at, shown, at < self.footer);
                    if shown && taken.is_none() && !ui.is_rect_visible(rect) {
                        response.scroll_to_me(None);
                    }
                    if active && response.hovered() && moved {
                        self.selected = at;
                    }
                    if active && response.clicked() {
                        taken = Some(at);
                    }
                }
            });
        taken
    }
}

/// One tile: the icon over its label, a check in the corner of a present choice. Example: the
/// selected "Terminal" -> a tinted card with a primary border.
fn paint_tile(
    ui: &Ui,
    rect: Rect,
    tile: &Tile,
    at: usize,
    selected: bool,
    context: bool,
) -> egui::Response {
    let off = matches!(tile.act, Act::Off);
    // Clickable without taking the focus: the panel walks its tiles itself.
    let response = ui.interact(rect, ui.scope_id().with(("quick-tile", at)), Sense::CLICK);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !off, &tile.label));
    let (fill, border) = if selected {
        (theme::primary_soft(), theme::primary_border())
    } else {
        (theme::surface(), theme::border())
    };
    let corners = CornerRadius::same(8);
    ui.painter().rect_filled(rect, corners, fill);
    let stroke = Stroke::new(1.0, border);
    ui.painter()
        .rect_stroke(rect, corners, stroke, egui::StrokeKind::Inside);
    let (ink, text) = if off {
        (
            theme::muted().gamma_multiply(0.6),
            theme::muted().gamma_multiply(0.6),
        )
    } else if context {
        (theme::primary(), theme::text())
    } else {
        (theme::muted(), theme::text())
    };
    let icon = |name, center, size, ink| {
        if let Some(icon) = OfficialIcon::find(name, IconStyle::Outlined) {
            let place = Rect::from_center_size(center, Vec2::splat(size));
            icon.paint(ui, place, IconColors::solid(ink));
        }
    };
    icon(tile.icon, rect.center_top() + vec2(0.0, 30.0), ICON, ink);
    if tile.chosen {
        let corner = rect.right_top() + vec2(-14.0, 14.0);
        icon("check", corner, 12.0, theme::primary());
    }
    // Up to two lines, centered under the icon.
    let mut job = egui::text::LayoutJob::simple(
        tile.label.clone(),
        FontId::proportional(13.0),
        text,
        TILE.x - 12.0,
    );
    job.halign = Align::Center;
    job.wrap.max_rows = 2;
    let label = ui.painter().layout_job(job);
    let middle = rect.center_top() + vec2(0.0, 65.0);
    let place = Align2::CENTER_CENTER.anchor_size(middle, vec2(0.0, label.size().y));
    ui.painter().galley(place.min, label, text);
    if off {
        response
    } else {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

impl GsdvGuiApp {
    /// The place shown, as the shared entries depend on it. Example: the terminal drawer over the
    /// Agent view -> {page: Terminal, …}.
    pub(super) fn quick_place(&self) -> QuickPlace {
        let index = self.ctl.active_workspace();
        let slot = self.ctl.workspace.slots.get(index);
        let route = self.ctl.router.current();
        let nmk = slot.is_some_and(|slot| slot.data.nmk_settings.mode.is_nmk()) && !route.spotlight;
        let page = match (self.ctl.top_input_layer(), slot) {
            (Some((_, LayerKind::Terminal)), _) => Page::Terminal,
            (Some((_, LayerKind::Helix)), _) => Page::Helix,
            (_, Some(slot)) if !nmk && !route.spotlight => match route.center_mode() {
                _ if slot.outline_tab == OutlinePanelTab::Workflow => Page::Workflow,
                CenterMode::Editor | CenterMode::Preview => Page::Directory,
                CenterMode::Agent | CenterMode::Terminal => Page::Agents,
            },
            _ => Page::Agents,
        };
        let open = nmk
            && slot
                .and_then(|slot| self.ctl.workspace.nmk_view(&slot.data.path))
                .is_some_and(|view| view.center.agent().is_some());
        QuickPlace {
            covered: false,
            page,
            workspace: slot.is_some(),
            nmk,
            terminal: open,
            sidebar: if route.spotlight {
                Some(self.spotlight_sidebar_collapsed)
            } else {
                (!self.app_fullscreen).then_some(self.ctl.rail_collapsed)
            },
        }
    }

    /// Open the panel when this frame's right click was on nothing with a menu of its own; after
    /// everything is painted. Example: a right click on the empty rail -> the shared entries.
    pub(super) fn quick_open_on_click(&mut self, ctx: &egui::Context) {
        let under = std::mem::take(&mut self.quick_under);
        if !ctx.input(|input| input.pointer.secondary_clicked()) || egui::Popup::is_any_open(ctx) {
            return;
        }
        // A dialog is its own place; the terminal drawers are pages.
        let layer = self.ctl.top_input_layer().map(|(_, kind)| kind);
        if !matches!(layer, None | Some(LayerKind::Terminal | LayerKind::Helix)) {
            return;
        }
        let tiles = match under {
            Under::Nothing => Vec::new(),
            Under::Tiles(tiles) => tiles,
            Under::Program => return,
        };
        self.queue_frontend_event(AppEvent::QuickOpen(tiles));
    }

    /// Put the panel on the stack, `first` in front of the shared entries. Example: [Restart, Stop]
    /// in the NMK view -> "Restart", "Stop", "Back", "Focus", …, ─, "Collapse sidebar", ….
    pub(super) fn quick_open(&mut self, first: Vec<Tile>) {
        // The click may come through two passes of one frame.
        if matches!(self.ctl.top_input_layer(), Some((_, LayerKind::Native))) {
            return;
        }
        let place = self.quick_place();
        let [context, footer] = place.entries();
        let mut tiles = first;
        tiles.extend(
            context
                .into_iter()
                .map(|entry| self.quick_tile(&place, entry)),
        );
        let start = tiles.len();
        tiles.extend(
            footer
                .into_iter()
                .map(|entry| self.quick_tile(&place, entry)),
        );
        self.quick_push(QuickPanel {
            title: i18n::text(self.ctl.app_language, "Quick actions").to_owned(),
            footer: start,
            tiles,
            selected: 0,
        });
    }

    /// Lay `panel` on top of the stack, for the workspace shown.
    fn quick_push(&mut self, panel: QuickPanel) {
        let owner = self.ctl.current_workspace().map(|ws| ws.path.clone());
        self.ctl.overlays.push(ScopedLayer {
            owner,
            layer: AppLayer::Native(Box::new(panel)),
        });
        self.ctl.request_app_repaint();
    }

    /// Paint panel `id` of the stack; a taken tile goes through the queue. Example: a click on
    /// "Settings" -> QuickPick(id, its number).
    pub(super) fn quick_panel(&mut self, ctx: &egui::Context, id: uiloop::OverlayId) {
        let active = self.ctl.top_input_layer().is_some_and(|(top, _)| top == id);
        let modal = self.ant_modal(id);
        let Some(AppLayer::Native(layer)) = self.ctl.overlays.get_mut(id).map(|top| &mut top.layer)
        else {
            return;
        };
        let Some(panel) = layer.downcast_mut::<QuickPanel>() else {
            return;
        };
        if panel.tiles.is_empty() {
            return;
        }
        let screen = ctx.content_rect();
        let fits = ((screen.width() - 80.0 + GAP) / (TILE.x + GAP)) as usize;
        let columns = (panel.footer.max(panel.tiles.len() - panel.footer)).clamp(1, COLUMNS);
        let columns = columns.min(fits.max(1));
        let rows = panel.place(panel.tiles.len() - 1, columns).0 + 1;
        let line = if panel.divided() { LINE } else { 0.0 };
        let size = vec2(
            (columns as f32 * (TILE.x + GAP) - GAP + 48.0).max(260.0),
            rows as f32 * (TILE.y + GAP) - GAP + line + CHROME + 4.0,
        );
        let title = panel.title.clone();
        let mut taken = None;
        let options = egui_antd::DialogOptions {
            close_label: None,
            ..Default::default()
        };
        let open = modal.show(ctx, &title, size, options, |ui| {
            taken = panel.show(ui, columns, active);
        });
        if let Some(at) = taken {
            self.queue_frontend_event(AppEvent::QuickPick(id, at));
        } else if !open {
            self.queue_frontend_event(AppEvent::QuickClose(id));
        }
    }

    /// Take tile `at` of panel `id`: a submenu opens on top, anything else closes the panels and is
    /// done. Example: "Effort" -> its levels; "Stop agent" -> no panel, the agent stops.
    pub(super) fn quick_pick(&mut self, ctx: &egui::Context, id: uiloop::OverlayId, at: usize) {
        // A stale event: another panel is on top by now.
        if self.ctl.top_input_layer().is_none_or(|(top, _)| top != id) {
            return;
        }
        let Some(tile) = self
            .ctl
            .overlays
            .get_mut(id)
            .and_then(|top| match &top.layer {
                AppLayer::Native(layer) => layer.downcast_ref::<QuickPanel>(),
                _ => None,
            })
            .and_then(|panel| panel.tiles.get(at).cloned())
        else {
            return;
        };
        match tile.act {
            Act::Off => {}
            Act::Sub(tiles) => self.quick_push(QuickPanel::submenu(tile.label, tiles)),
            act => {
                self.ctl.clear_layer_kind(LayerKind::Native);
                self.quick_act(ctx, act);
            }
        }
    }

    /// Leave the page shown. Example: the NMK view -> the Agent list; the Helix drawer -> closed;
    /// the Workflow or Markdown page -> the Agent list.
    fn quick_back(&mut self, place: &QuickPlace) {
        match place.page {
            Page::Terminal | Page::Helix => {
                if let Some((id, _)) = self.ctl.top_input_layer() {
                    self.ctl.close_overlay(id);
                }
            }
            Page::Workflow => self.set_outline_panel_tab(OutlinePanelTab::Outline),
            Page::Directory => self.set_center_mode(CenterMode::Agent),
            Page::Agents => self.quick_nmk_mode(),
        }
    }

    /// Switch the workspace between its NMK view and its Agent list.
    fn quick_nmk_mode(&mut self) {
        if let Some(ws) = self.ctl.current_workspace() {
            let mode = RuntimeEvent::Mode(ws.path.clone(), ws.nmk_settings.mode.toggled());
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(mode)));
        }
    }

    /// Carry out a shared entry. Example: Terminal in the Helix drawer -> the terminal drawer in its
    /// place; Directory in the NMK view -> the Markdown page of the workspace.
    pub(super) fn quick_shared(&mut self, ctx: &egui::Context, entry: QuickEntry) {
        let place = self.quick_place();
        match entry {
            QuickEntry::Back => self.quick_back(&place),
            QuickEntry::Focus => {
                let on = !self.ctl.router.current().spotlight;
                let event = WorkspaceEvent::SetSpotlight(on);
                self.queue_frontend_event(AppEvent::Workspace(event));
            }
            QuickEntry::Close => self.nmk_hit(super::app_nmk_side::Hit::CloseCenter),
            QuickEntry::Nmk => {
                self.quick_leave(&place);
                let ws = self.ctl.current_workspace();
                if ws.is_some_and(|ws| !ws.nmk_settings.mode.is_nmk()) {
                    self.quick_nmk_mode();
                }
            }
            QuickEntry::Refresh => self.queue_force_file_check(),
            QuickEntry::Sidebar if self.ctl.router.current().spotlight => {
                self.spotlight_sidebar_collapsed = !self.spotlight_sidebar_collapsed;
            }
            QuickEntry::Sidebar => {
                self.ctl.rail_collapsed = !self.ctl.rail_collapsed;
                self.ctl.persist_workspaces();
            }
            QuickEntry::Directory => {
                self.quick_leave(&place);
                if place.nmk {
                    self.quick_nmk_mode();
                }
                self.set_outline_panel_tab(OutlinePanelTab::Outline);
                self.set_center_mode(CenterMode::Editor);
            }
            // The NMK view has no Workflow column: its tree opens as a dialog there.
            QuickEntry::Workflow if place.nmk => {
                self.quick_leave(&place);
                self.toggle_workflow_quick_modal();
            }
            QuickEntry::Workflow => {
                self.quick_leave(&place);
                self.set_outline_panel_tab(OutlinePanelTab::Workflow);
            }
            QuickEntry::Terminal => {
                self.dispatch_ui_command(ctx, UiCommand::ToggleWorkspaceTerminal);
            }
            QuickEntry::Helix => self.dispatch_ui_command(ctx, UiCommand::ToggleHelix),
            QuickEntry::NewWorkspace => self.add_workspace_from_dialog(),
            QuickEntry::Settings | QuickEntry::QuickReplies | QuickEntry::Pomodoro => {
                self.ctl.set_active_app_dialog(Some(AppDialog::Settings));
            }
        }
        self.ctl.request_app_repaint();
    }

    /// Close the drawer or the spotlight before another page shows.
    fn quick_leave(&mut self, place: &QuickPlace) {
        if self.ctl.router.current().spotlight {
            self.ctl.exit_spotlight_mode();
        }
        if matches!(place.page, Page::Terminal | Page::Helix) {
            self.quick_back(place);
        }
    }
}
