//! Three-column, two-row glyphs for actions shown in the quick panel.

use super::*;

/// A terminal icon drawn from two rows, e.g. a square over a baseline for Stop.
pub(in crate::workspace::app::tui_runtime) type Icon = [&'static str; 2];

pub(in crate::workspace::app::tui_runtime) const BACK: Icon = ["  │", "←─┘"];
pub(in crate::workspace::app::tui_runtime) const CLOSE: Icon = ["╲ ╱", " ╳ "];
pub(in crate::workspace::app::tui_runtime) const SIDEBAR: Icon = ["▌┌┐", "▌└┘"];
pub(in crate::workspace::app::tui_runtime) const FOCUS: Icon = ["⌜·⌝", "⌞ ⌟"];
pub(in crate::workspace::app::tui_runtime) const NMK: Icon = [" ● ", "●┴●"];
pub(in crate::workspace::app::tui_runtime) const DIRECTORY: Icon = ["┌┐ ", "└─┘"];
pub(in crate::workspace::app::tui_runtime) const WORKFLOW: Icon = ["●─┐", "  ●"];
pub(in crate::workspace::app::tui_runtime) const TERMINAL: Icon = ["╭─╮", "›_ "];
pub(in crate::workspace::app::tui_runtime) const HELIX: Icon = ["╲─╱", "╱─╲"];
pub(in crate::workspace::app::tui_runtime) const ADD_WORKSPACE: Icon = ["┌┐+", "└─┘"];
pub(in crate::workspace::app::tui_runtime) const SETTINGS: Icon = ["╶●─", "─●╴"];
pub(in crate::workspace::app::tui_runtime) const TIMER: Icon = [" ┬ ", "(◷)"];
/// Quick replies: a speech line over Enter.
pub(in crate::workspace::app::tui_runtime) const QUICK_REPLY: Icon = ["╭─╮", "╰↵╯"];

pub(in crate::workspace::app::tui_runtime) const STAR: Icon = [" ★ ", "─┴─"];
pub(in crate::workspace::app::tui_runtime) const RESTART: Icon = [" ↻ ", " ─ "];
pub(in crate::workspace::app::tui_runtime) const REFRESH: Icon = ["╭─↓", "╰─╯"];
pub(in crate::workspace::app::tui_runtime) const OVERVIEW: Icon = ["●─●", "▁▃▅"];
pub(in crate::workspace::app::tui_runtime) const PROVIDER: Icon = [" ○ ", "●─●"];
pub(in crate::workspace::app::tui_runtime) const EFFORT: Icon = ["  ▄", "▂▄▆"];
pub(in crate::workspace::app::tui_runtime) const FAST: Icon = ["»» ", " »»"];
pub(in crate::workspace::app::tui_runtime) const SWITCH: Icon = [" → ", " ← "];
pub(in crate::workspace::app::tui_runtime) const LAYOUT: Icon = ["┌┬┐", "├┴┤"];
pub(in crate::workspace::app::tui_runtime) const MOVE: Icon = [" ↑ ", "←·→"];
pub(in crate::workspace::app::tui_runtime) const COPY: Icon = ["┌┬┐", "└┴┘"];

const START: Icon = [" ▶ ", " ─ "];
const STOP: Icon = [" ■ ", " ─ "];
const ADD_TAB: Icon = ["┌+┐", "└─┘"];
const EDIT: Icon = [" ╱ ", "╱──"];
const COMMAND: Icon = [" · ", " ─ "];

/// Resolve a menu tile by its action, e.g. Set model uses a chip regardless of UI language.
pub(super) fn for_menu(action: &MenuAction) -> Icon {
    match action {
        MenuAction::Submenu { icon, .. } | MenuAction::Unavailable { icon } => *icon,
        MenuAction::CopyText { .. } => COPY,
        MenuAction::Form(form) => match &form.submit {
            FormSubmit::AgentText { kind, .. } | FormSubmit::NmkText { kind, .. } => match kind {
                AgentTextField::Model => ["┤M├", " ╵ "],
                AgentTextField::ModelProvider => PROVIDER,
                AgentTextField::WorkDir => DIRECTORY,
                AgentTextField::HelixWorkDir => ["┌┐ ", "└#┘"],
                AgentTextField::Name => EDIT,
            },
            FormSubmit::AddAgent { placement, .. } => match placement {
                AddAgentPlacement::NewRow(_) => ["┌─┐", "└+┘"],
                AddAgentPlacement::NewColumn(_) => ["┌┬+", "└┴┘"],
                _ => ADD_TAB,
            },
            FormSubmit::CreateDirectoryEntry { kind, .. } => match kind {
                directory_picker::EntryKind::Folder => ADD_WORKSPACE,
                directory_picker::EntryKind::Markdown => ["┌M┐", "└+┘"],
            },
            FormSubmit::AddQuickReply => ADD_TAB,
            _ => EDIT,
        },
        MenuAction::Queue(action) | MenuAction::Confirm { action, .. } => for_action(action),
        MenuAction::NmkGraph(_, action) => {
            use crate::workspace::nmk_canvas::NmkCanvasAction as Canvas;
            match action {
                Canvas::Models => SETTINGS,
                Canvas::ResumeEnvironment(_) | Canvas::StartSteps(..) => START,
                Canvas::PauseWorkspace => [" ▌▌", " ─ "],
                Canvas::StopDoneSteps(..) => STOP,
                Canvas::SubmitStep(..) => [" ↑ ", "─┴─"],
                _ => COMMAND,
            }
        }
        _ => COMMAND,
    }
}

/// Distinguish related controls, e.g. restart with an existing session uses a history arrow.
fn for_action(action: &TuiAppAction) -> Icon {
    match action {
        TuiAppAction::StartAgent { .. } | TuiAppAction::ManageNmk(_, _, NmkAgentAction::Start) => {
            START
        }
        TuiAppAction::StopAgent { .. } | TuiAppAction::ManageNmk(_, _, NmkAgentAction::Stop) => {
            STOP
        }
        TuiAppAction::RestartAgent { resume: true, .. }
        | TuiAppAction::ManageNmk(_, _, NmkAgentAction::Restart { resume: true }) => [" ↶ ", " ─ "],
        TuiAppAction::RestartAgent { resume: false, .. }
        | TuiAppAction::ManageNmk(_, _, NmkAgentAction::Restart { resume: false }) => ADD_TAB,
        TuiAppAction::SwitchAgentKind { .. }
        | TuiAppAction::ManageNmk(_, _, NmkAgentAction::Switch(_)) => SWITCH,
        TuiAppAction::SetAgentModelProvider { .. }
        | TuiAppAction::ManageNmk(_, _, NmkAgentAction::ModelProvider(_)) => PROVIDER,
        TuiAppAction::SetAgentEffort { .. } => EFFORT,
        TuiAppAction::SetAgentFastMode { value, .. } => match value {
            Some(true) => FAST,
            Some(false) => STOP,
            None => COMMAND,
        },
        TuiAppAction::SetSpotlight { level, .. } => match level {
            Some(1) => [" ★ ", " 1 "],
            Some(2) => [" ★ ", " 2 "],
            Some(3) => [" ★ ", " 3 "],
            _ => [" ☆ ", " − "],
        },
        TuiAppAction::MoveSubagentLeft { .. } => ["   ", "←· "],
        TuiAppAction::MoveSubagentRight { .. } => ["   ", " ·→"],
        TuiAppAction::MoveSubagentToHead { .. } => ["   ", "│←·"],
        TuiAppAction::MoveSubagentToTail { .. } => ["   ", "·→│"],
        TuiAppAction::MoveSubagentToAdjacentColumn { .. } => ["│ │", "←·→"],
        TuiAppAction::MoveSubagentToAdjacentRow { .. } => [" ↑ ", " ↓ "],
        TuiAppAction::MoveSubagentToWorkspace { .. } => MOVE,
        TuiAppAction::SetColumnCollapsed { .. } => ["│←│", "╵ ╵"],
        TuiAppAction::CollapseOtherColumns { .. } => ["→│←", " ╵ "],
        TuiAppAction::SetRowCollapsed { .. } => ["───", " ↑ "],
        TuiAppAction::CollapseOtherRows { .. } => [" ↓ ", "─↑─"],
        TuiAppAction::EqualizeColumns { .. } => ["│=│", "╵ ╵"],
        TuiAppAction::EqualizeRows { .. } => ["───", "───"],
        TuiAppAction::RemoveSubagent { .. }
        | TuiAppAction::DestroyWorkflowAgent { .. }
        | TuiAppAction::RemoveRow { .. }
        | TuiAppAction::RemoveColumn { .. }
        | TuiAppAction::RemoveQuickReply(_) => CLOSE,
        _ => COMMAND,
    }
}
