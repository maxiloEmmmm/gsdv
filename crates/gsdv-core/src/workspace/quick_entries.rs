//! What the quick actions panel offers in every frontend: which shared entries show where, in
//! which order and under which label. The frontend puts what is under the pointer in front, draws
//! the icons and carries the entries out.
use super::controller::route::Page;

/// A shared entry of the panel, e.g. Terminal opens the workspace terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickEntry {
    /// Leaves the page shown, the NMK view for the Agent list.
    Back,
    /// Turns the spotlight on or off.
    Focus,
    /// Closes the open NMK terminal; its agent keeps running.
    Close,
    /// Shows the NMK view.
    Nmk,
    /// Reads the workspace's files again.
    Refresh,
    /// Folds or unfolds the sidebar.
    Sidebar,
    /// Opens the directory page.
    Directory,
    /// Opens the workflow page.
    Workflow,
    /// Opens the workspace terminal.
    Terminal,
    /// Opens Helix.
    Helix,
    /// Adds a workspace.
    NewWorkspace,
    /// Opens the settings.
    Settings,
    /// Opens the list of quick replies.
    QuickReplies,
    /// Opens the pomodoro clock.
    Pomodoro,
}

/// Where the panel opens, e.g. {page: Agents, nmk: true, terminal: true, sidebar: Some(false), …}.
#[derive(Debug, Clone, Copy)]
pub struct QuickPlace {
    /// A dialog is open below: the panel offers only the way back to it and the window's entries.
    pub covered: bool,
    /// The page shown.
    pub page: Page,
    /// A workspace is open.
    pub workspace: bool,
    /// The workspace shows its NMK view.
    pub nmk: bool,
    /// An agent's terminal is open in the NMK view.
    pub terminal: bool,
    /// Whether the sidebar is folded; None: there is none.
    pub sidebar: Option<bool>,
}

impl QuickPlace {
    /// The entries above and below the line. Example: the Agent list -> [[Focus, Nmk, Refresh],
    /// [Sidebar, Directory, Workflow, Terminal, Helix, NewWorkspace, Settings, QuickReplies,
    /// Pomodoro]].
    pub fn entries(&self) -> [Vec<QuickEntry>; 2] {
        use QuickEntry as E;
        let agents = self.page == Page::Agents;
        let open = !self.covered;
        let page = |page| open && self.page != page;
        let pick = |all: &[(bool, QuickEntry)]| {
            let shown = all.iter().filter(|(shown, _)| *shown);
            shown.map(|(_, entry)| *entry).collect()
        };
        [
            pick(&[
                (self.covered || !agents || self.nmk, E::Back),
                (open && agents, E::Focus),
                (open && self.terminal, E::Close),
                (open && self.workspace && !self.nmk, E::Nmk),
                (open && self.workspace, E::Refresh),
            ]),
            pick(&[
                (open && agents && self.sidebar.is_some(), E::Sidebar),
                (page(Page::Directory), E::Directory),
                (page(Page::Workflow), E::Workflow),
                (page(Page::Terminal), E::Terminal),
                (page(Page::Helix), E::Helix),
                (true, E::NewWorkspace),
                (true, E::Settings),
                (true, E::QuickReplies),
                (true, E::Pomodoro),
            ]),
        ]
    }

    /// The i18n key of an entry's label. Example: Sidebar while folded -> "Expand sidebar".
    pub fn label(&self, entry: QuickEntry) -> &'static str {
        match entry {
            QuickEntry::Back => "Back",
            QuickEntry::Focus => "Focus",
            QuickEntry::Close => "Close",
            QuickEntry::Nmk => "N:M:K",
            QuickEntry::Refresh => "Refresh",
            QuickEntry::Sidebar if self.sidebar == Some(true) => "Expand sidebar",
            QuickEntry::Sidebar => "Collapse sidebar",
            QuickEntry::Directory => "Dir",
            QuickEntry::Workflow => "Workflow",
            QuickEntry::Terminal => "Terminal",
            QuickEntry::Helix => "Helix",
            QuickEntry::NewWorkspace => "New workspace",
            QuickEntry::Settings => "Settings",
            QuickEntry::QuickReplies => "Quick replies",
            QuickEntry::Pomodoro => "Pomodoro",
        }
    }
}
