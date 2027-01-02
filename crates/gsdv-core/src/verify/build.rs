//! What tests need is built before they get a machine, in a process of its own like a run of tests
//! ([`super::runner`]): the workspace's `verify-prepare` puts it into a folder, `verify-run` takes it from there.
//! So a machine is not held while something is compiled.
use super::scene::Scene;
use super::{Ask, Line, prepare, runner};

/// Build for `machines` until it is done or gsdv wants it to end: (that was so, the machines it is built for or why it
/// is not). Example: it compiles -> (false, Ok([lab1, lab2])); it exits 2 -> (false, Err("exit status: 2：…")).
pub(super) async fn run(
    scene: &Scene,
    ask: &Ask,
    machines: &[String],
) -> (bool, Result<Vec<String>, String>) {
    for dir in ask.prepared.iter().chain([&ask.out]) {
        if let Err(error) = tokio::fs::create_dir_all(dir).await {
            return (false, Err(format!("{}: {error}", dir.display())));
        }
    }
    scene.say("");
    let (keep, mut kept) = tokio::sync::watch::channel(());
    let mut heard = |line: &Line| {
        if let Line::Stage { stage } = line {
            scene.say(stage);
        }
    };
    let build = prepare(ask, machines, &mut heard, &mut kept);
    tokio::pin!(build);
    let mut keep = Some(keep);
    loop {
        tokio::select! {
            built = &mut build => return (keep.is_none(), built),
            _ = tokio::time::sleep(runner::EVERY) => {}
        }
        if keep.is_some() && scene.stop_asked().is_some() {
            // What it started is ended and gets time to clean up; it returns after that.
            keep = None;
        }
    }
}
