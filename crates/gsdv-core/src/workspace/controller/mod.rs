//! Shared workspace state transitions and native integration points.
use crate::i18n;
use crate::panel::{
    host::PanelAppEvent,
    model::{PanelWork, WorkspacePanels},
};
use crate::workspace::{
    agent_slots::*,
    extra_tools::*,
    local_image,
    markdown_outline::*,
    model::*,
    nmk::{Presentation, RuntimeEvent, WorkspaceRuntime},
    remote::{self, *},
    terminal_host::*,
    terminal_sessions::*,
};
use crate::{
    agent::AgentKind,
    data::{self, *},
    hook,
    session_stream::*,
    workflow::*,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

pub mod document_state;
pub use document_state::*;
pub mod slot;
pub use slot::*;
pub mod events;
pub use events::*;
pub mod state;
pub use state::*;
pub mod route;
pub use route::*;
pub mod clock;
pub use clock::*;
pub mod layers;
pub use layers::*;
pub mod context;
pub use context::*;
pub mod effect;
pub use effect::*;
pub mod workflow;
pub use workflow::*;
pub mod filesystem;
pub mod overlay;
pub use filesystem::*;
pub mod commands;
pub use commands::*;
pub mod extra_tools;
pub mod images;
pub mod spotlight;
pub mod store;
pub use spotlight::*;
pub mod tasks;
pub use tasks::*;
pub mod document;
pub mod pomodoro;
pub use pomodoro::*;
pub mod navigation;
pub use navigation::Nav;
pub mod panel_actions;
pub mod remote_nmk;
pub mod remote_server;
pub use panel_actions::*;
pub mod overview;
pub use overview::*;
pub mod reply_panel;
pub use reply_panel::{ReplyItem, ReplyPanelEvent};
pub mod workspaces;
pub use workspaces::*;
pub mod notifications;
pub mod terminal_ui;
pub use notifications::*;
pub mod lifecycle;
pub use lifecycle::*;
pub mod dialogs;
pub use dialogs::*;
pub mod agent;
pub use agent::*;
pub mod dispatch;
pub use dispatch::*;
