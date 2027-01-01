//! Text selected with the plain left button, inside the pane it began in. The terminal's own selection
//! (Shift) knows no panes and takes whole lines of the screen, so gsdv selects by itself wherever a
//! drag has no other meaning. From the press on the picture stands still; a press released on its
//! cell is the click it always was, a release elsewhere copies.
use super::*;
use termframe::style::Style;

/// Selected text: white on the primary blue, readable over every theme's colors.
const SELECTED: Style = Style {
    fg: Some(termframe::style::Rgb(255, 255, 255)),
    bg: Some(termframe::style::Rgb(37, 99, 235)),
    attrs: 0,
};

/// A press in a pane's text that is still held.
#[derive(Debug)]
struct Held {
    /// The pane's text; the selection never leaves it.
    area: TuiRect,
    /// The press, given on if it turns out to be a click.
    press: MouseEvent,
    /// The cell under the pointer now, once it left the pressed one.
    head: Option<(u16, u16)>,
    /// The screen when the button went down.
    screen: Vec<RenderLine>,
}

/// What a mouse event did to the selection.
#[derive(Debug, PartialEq)]
enum Step {
    /// It is none of its business.
    Pass,
    /// Taken; nothing else may act on it.
    Taken,
    /// The press was a click: it and the release go to what is under them.
    Click(MouseEvent),
    /// Released with this text selected.
    Copy(String),
}

/// The one selection of the screen; empty while no button is held in a text.
#[derive(Debug, Default)]
pub(super) struct PaneSelection {
    /// The press it began with.
    held: Option<Held>,
}

impl Held {
    /// The selected columns of each row, from the first to the last in reading order. Example: from
    /// (12, 3) to (20, 4) in an area of columns 10..50 -> [(3, 12, 38), (4, 10, 11)].
    fn spans(&self) -> Vec<(u16, u16, u16)> {
        let Some(head) = self.head else {
            return Vec::new();
        };
        let from = (self.press.row, self.press.column);
        let to = (head.1, head.0);
        let (from, to) = (from.min(to), from.max(to));
        (from.0..=to.0)
            .map(|y| {
                let left = if y == from.0 { from.1 } else { self.area.x };
                let right = if y == to.0 {
                    to.1 + 1
                } else {
                    self.area.right()
                };
                (y, left, right - left)
            })
            .collect()
    }

    /// The selected text, without the blanks at the ends of its lines. Example: two rows of a
    /// pane -> "cargo test\nok".
    fn text(&self) -> String {
        let line = |(y, x, width): (u16, u16, u16)| {
            let line = self.screen.get(usize::from(y));
            line.map_or(String::new(), |line| line.plain_columns(x, width))
                .trim_end()
                .to_owned()
        };
        let lines: Vec<String> = self.spans().into_iter().map(line).collect();
        lines.join("\n")
    }
}

impl PaneSelection {
    /// Whether a button is held without a selection yet: nothing is drawn meanwhile.
    pub(super) fn waits(&self) -> bool {
        self.held.as_ref().is_some_and(|held| held.head.is_none())
    }

    /// The screen with the selected text marked; None without a selection or after a resize.
    /// Example: two words selected -> the picture of the press, the words white on blue.
    pub(super) fn picture(&self, size: (u16, u16)) -> Option<termframe::Frame> {
        let held = self.held.as_ref().filter(|held| held.head.is_some())?;
        let mut frame = termframe::Frame::new(size);
        for (to, from) in frame.iter_mut().zip(&held.screen) {
            to.clone_from(from);
        }
        for (y, x, width) in held.spans() {
            if let Some(line) = frame.get_mut(usize::from(y)) {
                let text = line.plain_columns(x, width);
                line.push_styled(x, &text, SELECTED);
            }
        }
        Some(frame)
    }

    /// Drop it. Returns whether there was one. Example: a key while the button is held -> true.
    fn cancel(&mut self) -> bool {
        self.held.take().is_some()
    }

    /// Follow the pointer. Example: pressed on (12, 3), moved to (20, 4), released -> Taken, Taken,
    /// Copy; pressed and released on one cell -> Taken, Click.
    fn follow(&mut self, event: &MouseEvent) -> Step {
        let Some(held) = self.held.as_mut() else {
            return Step::Pass;
        };
        match event.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                let area = held.area;
                let at = (
                    event.column.clamp(area.x, area.right() - 1),
                    event.row.clamp(area.y, area.bottom() - 1),
                );
                if held.head.is_some() || at != (held.press.column, held.press.row) {
                    held.head = Some(at);
                }
                Step::Taken
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let held = self.held.take().expect("checked above");
                match held.head {
                    None => Step::Click(held.press),
                    Some(_) => Step::Copy(held.text()),
                }
            }
            // The release got lost, e.g. outside the window.
            MouseEventKind::Moved | MouseEventKind::Down(_) => {
                self.held = None;
                Step::Pass
            }
            _ => Step::Taken,
        }
    }
}

impl TuiState {
    /// Give the selection its share of an event; true when nothing else may act on it. Example: a
    /// press on an agent's text -> true, nothing happens until it moves or is released.
    pub(super) fn select_in_pane(&mut self, event: &TerminalEvent, app: &mut WorkspaceApp) -> bool {
        let event = match event {
            TerminalEvent::Mouse(event) => event,
            TerminalEvent::Key(key) if key.kind == KeyEventKind::Press => {
                let ended = self.pane_selection.cancel();
                self.dirty |= ended;
                return ended;
            }
            TerminalEvent::Resize(..) => {
                self.pane_selection.cancel();
                return false;
            }
            _ => return false,
        };
        let held = self.pane_selection.held.is_some();
        let step = self.pane_selection.follow(event);
        self.dirty |= held;
        match step {
            Step::Pass => {}
            Step::Taken => return true,
            Step::Click(press) => {
                self.route_mouse(press, app);
                self.route_mouse(*event, app);
                return true;
            }
            Step::Copy(text) => {
                if !text.trim().is_empty() {
                    self.copy_text(text, "Selection copied", app);
                }
                return true;
            }
        }
        if event.kind != MouseEventKind::Down(MouseButton::Left) || !event.modifiers.is_empty() {
            return false;
        }
        let Some(area) = self.text_area_at(event.column, event.row, app) else {
            return false;
        };
        self.pane_selection.held = Some(Held {
            area,
            press: *event,
            head: None,
            screen: self.renderer.previous().to_vec(),
        });
        true
    }

    /// The text a drag from this cell selects in; None where a drag means something else (a figure,
    /// a dividing line, a program with the mouse) or nothing is text. Example: in a shell -> its pane.
    fn text_area_at(&self, x: u16, y: u16, app: &WorkspaceApp) -> Option<TuiRect> {
        let layer = app.ctl.top_input_layer().map(|(_, kind)| kind);
        if !matches!(layer, None | Some(LayerKind::LivePanel))
            || chart_region_at(&self.hit_regions, x, y).is_some()
        {
            return None;
        }
        match self.panel_view.text_at(x, y) {
            PanelSpot::Text(area) => return Some(area),
            PanelSpot::Other => return None,
            PanelSpot::Outside if layer.is_some() => return None,
            PanelSpot::Outside => {}
        }
        // A document: in its preview and its editor alike.
        let document = self.hit_regions.iter().rev().find(|region| {
            region.rect.contains(x, y)
                && matches!(region.left, Some(HitAction::MarkdownPlaceCursor { .. }))
        });
        if let Some(region) = document {
            return Some(region.rect);
        }
        if app.tui_nmk_active() {
            return self.nmk.text_area_at(x, y);
        }
        if let Some(which) = PageTerminal::of(app.tui_page()) {
            let (width, height) = self.size;
            let area = TuiRect::new(0, 0, width, height.saturating_sub(1));
            return (which != PageTerminal::Helix && area.contains(x, y)).then_some(area);
        }
        let mut panes = self.visible_panes.iter().map(pane_body_rect);
        panes.find(|area| area.contains(x, y))
    }

    /// Put `text` on the clipboard of the terminal the user sits at and say so with `notice`. tmux
    /// as it comes throws away what a program inside asks for (OSC 52) but hands on what its own
    /// command loads. Example: a session ID, gsdv in tmux over ssh -> pasted on the user's side.
    pub(super) fn copy_text(&mut self, text: String, notice: &'static str, app: &mut WorkspaceApp) {
        let language = app.ctl.app_language;
        if std::env::var_os("TMUX").is_none_or(|socket| socket.is_empty()) {
            self.pending_clipboard_text = Some(text);
            self.dirty = true;
            app.ctl
                .push_toast(i18n::text(language, notice), ToastLevel::Success);
            return;
        }
        let events = app.ctl.events.clone();
        let copied = async move {
            let (notice, level) = match load_into_tmux(text).await {
                Ok(()) => (notice, ToastLevel::Success),
                Err(_) => ("Could not copy through tmux", ToastLevel::Error),
            };
            let toast = shared::AppEvent::ShowToast(i18n::text(language, notice).to_owned(), level);
            let _ = events.send(toast);
        };
        app.ctl.workspace.background_runtime.spawn(copied);
    }
}

/// Hand `text` to the tmux gsdv runs in, which passes it to the clipboard of its terminal.
/// Example: "abc" -> `tmux load-buffer -w -` reads it; a tmux older than 3.2 -> an error.
async fn load_into_tmux(text: String) -> Result<()> {
    use tokio::io::AsyncWriteExt as _;
    let mut command = tokio::process::Command::new("tmux");
    command
        .args(["load-buffer", "-w", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let mut child = gsdv_core::own_session::own_session(&mut command).spawn()?;
    let mut input = child.stdin.take().context("tmux takes no input")?;
    input.write_all(text.as_bytes()).await?;
    drop(input);
    let status = child.wait().await?;
    anyhow::ensure!(status.success(), "tmux load-buffer: {status}");
    Ok(())
}
