//! Standalone terminal workspace and command-line integrations.
use gsdv_core::cli::{Invocation, dispatch};

/// Dispatch hooks and CLI commands before acquiring the terminal, e.g. tui --fps 4.
fn main() -> anyhow::Result<()> {
    // Before any subcommand: only real entrypoints may use ~/.gsdv/store (tests never do).
    gsdv_core::data::enable_home_store();
    let fps = match dispatch() {
        Invocation::Exit(status) => std::process::exit(status),
        Invocation::Tui(fps) => fps,
        Invocation::Gui => 4,
    };
    gsdv_core::file_log::install();
    gsdv_core::install::install_self()?;
    gsdv_tui::run_tui(fps)
}
