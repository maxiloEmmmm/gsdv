#[cfg(feature = "pprof-run")]
#[allow(dead_code, unused_imports, unused_variables)]
#[path = "../common/mod.rs"]
mod common;
#[cfg(feature = "pprof-run")]
#[allow(dead_code, unused_imports, unused_variables)]
#[path = "../internal.rs"]
mod internal;

#[cfg(feature = "pprof-run")]
#[global_allocator]
static GLOBAL_ALLOCATOR: pprof_alloc::PprofAlloc = pprof_alloc::PprofAlloc::new()
    .with_pprof_sample_rate_from_env(pprof_alloc::DEFAULT_PPROF_SAMPLE_RATE)
    .with_stats();

fn main() -> Result<(), Box<dyn std::error::Error>> {
    use gsdv_core::cli::{Invocation, dispatch};
    // Before any subcommand: only real entrypoints may use ~/.gsdv/store (tests never do).
    gsdv_core::data::enable_home_store();
    // The executable path is read now, before a rebuild could replace the file.
    let _ = gsdv_core::self_exe::path();
    let invocation = dispatch();
    if let Invocation::Exit(status) = invocation {
        std::process::exit(status);
    }
    gsdv_core::file_log::install();
    if let Err(error) = gsdv_core::install::install_self() {
        eprintln!("failed to install gsdv integration: {error:#}");
        std::process::exit(1);
    }
    #[cfg(feature = "pprof-run")]
    internal::spawn_internal_server();
    if let Invocation::Tui(fps) = invocation {
        if let Err(error) = gsdv_tui::run_tui(fps) {
            eprintln!("gsdv tui failed: {error:#}");
            std::process::exit(1);
        }
        Ok(())
    } else {
        run_gui()
    }
}

/// Run the desktop GUI, e.g. plain `gsdv` -> the egui window.
#[cfg(feature = "gui")]
fn run_gui() -> Result<(), Box<dyn std::error::Error>> {
    gsdv_gui::run()?;
    Ok(())
}

/// A build without the GUI feature (`make run-tui`) has no window to open,
/// e.g. plain `gsdv` -> a hint to run `gsdv tui`, exit 2.
#[cfg(not(feature = "gui"))]
fn run_gui() -> Result<(), Box<dyn std::error::Error>> {
    eprintln!("this gsdv was built without the GUI; run `gsdv tui`");
    std::process::exit(2);
}
