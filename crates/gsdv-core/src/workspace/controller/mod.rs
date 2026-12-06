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
    palette::{self as theme, Color32},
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
use notify::{
    RecursiveMode, Watcher,
    event::{CreateKind, EventKind, ModifyKind, RemoveKind},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::oneshot;

pub mod document_state;
pub use document_state::*;
pub mod events;
pub use events::*;
pub mod host;
pub use host::*;
pub mod route;
pub use route::*;
pub mod clock;
pub use clock::*;
pub mod layers;
pub use layers::*;
pub mod context;
pub use context::*;
pub mod workflow;
pub use workflow::*;
pub mod overlay;
pub use overlay::*;
pub mod filesystem;
pub use filesystem::*;
pub mod commands;
pub use commands::*;
pub mod images;
pub use images::*;
pub mod store;
pub use store::*;
pub mod extra_tools;
pub use extra_tools::*;
pub mod spotlight;
pub use spotlight::*;
pub mod tasks;
pub use tasks::*;
pub mod document;
pub use document::*;
pub mod pomodoro;
pub use pomodoro::*;
pub mod navigation;
pub use navigation::*;
pub mod remote_server;
pub use remote_server::*;
pub mod panel_actions;
pub use panel_actions::*;
pub mod workspaces;
pub use workspaces::*;
pub mod terminal_ui;
pub use terminal_ui::*;
pub mod notifications;
pub use notifications::*;
pub mod lifecycle;
pub use lifecycle::*;
pub mod dialogs;
pub use dialogs::*;
pub mod agent;
pub use agent::*;
pub mod dispatch;
pub use dispatch::*;
