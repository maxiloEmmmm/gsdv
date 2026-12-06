#[allow(dead_code, unused_imports, unused_variables)]
#[path = "../common/mod.rs"]
mod common;
#[allow(dead_code, unused_imports, unused_variables)]
#[path = "../internal.rs"]
mod internal;

#[cfg(feature = "pprof-run")]
#[global_allocator]
static GLOBAL_ALLOCATOR: pprof_alloc::PprofAlloc = pprof_alloc::PprofAlloc::new()
    .with_pprof_sample_rate_from_env(pprof_alloc::DEFAULT_PPROF_SAMPLE_RATE)
    .with_stats();

#[allow(dead_code)]
pub(crate) fn debug_log(_args: std::fmt::Arguments<'_>) {}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    use gsdv_core::cli::{Invocation, dispatch};
    let invocation = dispatch();
    if let Invocation::Exit(status) = invocation {
        std::process::exit(status);
    }
    gsdv_core::file_log::install();
    if let Err(error) = gsdv_core::install::install_self() {
        eprintln!("failed to install gsdv integration: {error:#}");
        std::process::exit(1);
    }
    internal::spawn_internal_server();
    if let Invocation::Tui(fps) = invocation {
        if let Err(error) = gsdv_tui::run_tui(fps) {
            eprintln!("gsdv tui failed: {error:#}");
            std::process::exit(1);
        }
        Ok(())
    } else {
        gsdv_gui::run()?;
        Ok(())
    }
}
