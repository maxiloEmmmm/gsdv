//! The switch between a workspace's two views at the left end of the bottom line:
//! `▌Agents▐  N:M:K ◐ ?2`. It stands in the same cells in both, so clicking one spot goes back and
//! forth; F1 does the same from anywhere, also while an agent's terminal has the keyboard. The view
//! not shown says what goes on there: its busiest agent and, for N:M:K, what waits for the user.
use super::*;
use crate::workspace::nmk_model::WorkspaceMode;

/// Whether a key switches the view: F1, or F8 as before. Neither CLI uses them. Example: F1 ->
/// true; Shift+F1 -> false.
pub(super) fn is_switch_key(key: &KeyEvent) -> bool {
    matches!(key.code, KeyCode::F(1) | KeyCode::F(8)) && key.modifiers.is_empty()
}

/// Paint the switch into row `y` and return its two parts with what a click does. Example: N:M:K
/// shown, an agent of the list at work -> " Agents ◐ ", "▌N:M:K▐".
pub(super) fn draw(
    frame: &mut [RenderLine],
    y: u16,
    width: u16,
    app: &WorkspaceApp,
    spinner: usize,
) -> Vec<(TuiRect, HitAction)> {
    let index = app.ctl.active_workspace();
    let Some(ws) = app.ctl.current_workspace() else {
        return Vec::new();
    };
    let nmk = ws.nmk_settings.mode.is_nmk();
    let agents = super::app_chrome::workspace_effective_activity(ws);
    let (there, asked) = app.ctl.workspace.nmk_brief(index);
    let mut parts = Vec::new();
    let mut x = 0;
    for (name, mode, shown, activity, asked) in [
        ("Agents", WorkspaceMode::Agents, !nmk, agents, 0),
        ("N:M:K", WorkspaceMode::Nmk, nmk, there, asked),
    ] {
        let mut text = format!(" {name} ");
        if !shown {
            // `?2` already says that the user is waited for.
            let told = asked > 0 && activity == WorkspaceActivity::Waiting;
            if !told
                && matches!(
                    activity,
                    WorkspaceActivity::Waiting | WorkspaceActivity::Busy | WorkspaceActivity::Error
                )
            {
                text.push_str(&format!("{} ", status_marker(activity, false, spinner)));
            }
            if asked > 0 {
                text.push_str(&format!("?{asked} "));
            }
        }
        let span = display_width(&text) as u16;
        if x + span > width {
            break;
        }
        let (fg, bg) = match (shown, asked > 0) {
            (true, _) => ((255, 255, 255), (37, 99, 235)),
            (false, true) => ((250, 204, 21), (15, 23, 42)),
            (false, false) => ((148, 163, 184), (15, 23, 42)),
        };
        styled_overlay_text(frame, y, x, &text, fg, bg, shown || asked > 0);
        let action = HitAction::SetNmkMode(ws.path.clone(), mode);
        parts.push((TuiRect::new(x, y, span, 1), action));
        x += span + 1;
    }
    parts
}
