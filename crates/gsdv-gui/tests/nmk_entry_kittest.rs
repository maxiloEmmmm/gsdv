//! GUI E2E: the desktop NMK entry. A too-old Git turns the N:M:K click into an `NMK` modal that
//! names the version and keeps the Agents view; with a supported Git the canvas opens and its
//! `NMK Settings` button opens the model settings dialog.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::Key;
use serde_json::json;
use std::path::PathBuf;

/// Old Git -> modal naming 2.39.5, nothing persisted; Escape closes it; real Git -> canvas ->
/// NMK Settings -> the models dialog.
///
/// Example: `git version 2.39.5` on PATH, click `N:M:K` -> modal `NMK` with `2.39.5`.
#[test]
fn nmk_entry_reports_old_git_then_opens_canvas_and_model_settings() {
    let sandbox = Sandbox::new("entry");
    let workspace = sandbox.dir("entryws");
    std::fs::create_dir_all(workspace.join("gsdv-spec")).unwrap();
    std::fs::write(
        workspace.join("gsdv-spec/r001.root.md"),
        "# Requirements\n\n目标分支：main\n",
    )
    .unwrap();
    commit_repo(&workspace);
    offline_nmk_agents(&sandbox);
    let real_git = real_git(&sandbox);
    // A Git that reports a version older than NMK needs; replaced by the real one later.
    sandbox.stub("git", "#!/bin/sh\necho 'git version 2.39.5'\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex"}]
    }));

    let mut gui = sandbox.launch();
    let entry = wait_for(&mut gui, "N:M:K rail entry", 30, |h| {
        find_exact(h, "N:M:K", 0.0..200.0)
    });

    // 1. Old Git: an NMK modal names the version; the rail still offers N:M:K (Agents view).
    click(&mut gui, entry.center());
    wait_for(&mut gui, "NMK entry modal", 20, |h| {
        (find(h, "2.39.5").is_some() && find_exact(h, "NMK", 0.0..1560.0).is_some()).then_some(())
    });
    assert!(
        find_exact(&gui, "Agents", 0.0..200.0).is_none(),
        "the rail switched modes although the Git check failed"
    );
    assert_ne!(
        sandbox.read_store()["workspaces"][0]["nmk"]["enabled"],
        true,
        "an invalid NMK mode was persisted"
    );
    key(&mut gui, Key::Escape);
    wait_for(&mut gui, "entry modal dismissed", 20, |h| {
        find(h, "2.39.5").is_none().then_some(())
    });

    // 2. Supported Git: the canvas opens and NMK Settings opens the model settings dialog.
    std::fs::remove_file(sandbox.bin.join("git")).unwrap();
    std::os::unix::fs::symlink(&real_git, sandbox.bin.join("git")).unwrap();
    click(&mut gui, entry.center());
    let settings = wait_for(&mut gui, "NMK Settings on the canvas", 60, |h| {
        find_exact(h, "NMK Settings", 0.0..1560.0)
    });
    click(&mut gui, settings.center());
    wait_for(&mut gui, "NMK model settings dialog", 20, |h| {
        find(h, "restart this project")
    });
    close(gui);
}

/// The system `git` behind the sandbox's stubs. Example: `/usr/bin/git`.
fn real_git(sandbox: &Sandbox) -> PathBuf {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|dir| *dir != sandbox.bin)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .expect("git on PATH")
}
