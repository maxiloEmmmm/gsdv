//! GUI E2E: the Typst component is downloaded at startup from a release (here a fake one on a local
//! `python3 -m http.server`, signed with a test key by `openssl pkeyutl -rawin` as the CI does),
//! verified (Ed25519 signature over `manifest.json`, then the archive's SHA-256), installed into
//! `~/.gsdv/components/typst/<protocol>/` and used to draw a ```` ```typst ```` block. A tampered
//! archive or a bad signature is rejected: nothing is installed and the block says "unavailable".

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Window x band of the center view.
const CENTER: std::ops::Range<f32> = 340.0..1560.0;

/// The block every run shows.
const BLOCK: &str = "$ e^(i pi) + 1 = 0 $\n";

/// The release's target key for this machine (as `typst_release::target`).
///
/// Example: Apple Silicon -> `aarch64-apple-darwin`.
fn target() -> &'static str {
    match (std::env::consts::ARCH, std::env::consts::OS) {
        ("aarch64", "macos") => "aarch64-apple-darwin",
        ("x86_64", "macos") => "x86_64-apple-darwin",
        ("x86_64", "linux") => "x86_64-unknown-linux-gnu",
        ("aarch64", "linux") => "aarch64-unknown-linux-gnu",
        other => panic!("no release target for {other:?}"),
    }
}

/// Run a command, panic with its stderr when it fails. Example: `run(Command::new("true"))`.
fn run(command: &mut Command) -> Vec<u8> {
    let output = command.output().expect("start command");
    assert!(
        output.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

/// A fresh Ed25519 key (`openssl genpkey`) and its raw public key as hex.
///
/// Example: `keypair(&dir, "test")` -> (`dir/test.pem`, 64 hex chars).
fn keypair(dir: &Path, name: &str) -> (PathBuf, String) {
    let pem = dir.join(format!("{name}.pem"));
    run(Command::new("openssl")
        .args(["genpkey", "-algorithm", "ed25519", "-out"])
        .arg(&pem));
    let der = run(Command::new("openssl")
        .args(["pkey", "-pubout", "-outform", "DER", "-in"])
        .arg(&pem));
    let raw = &der[der.len() - 32..];
    (pem, raw.iter().map(|b| format!("{b:02x}")).collect())
}

/// Write `manifest.json` for `archive` and sign it with `key` (raw 64-byte Ed25519 signature).
///
/// Example: `publish(&release, &archive, &pem)` -> `manifest.json` + `manifest.json.sig`.
fn publish(release: &Path, archive: &Path, key: &Path) {
    let bytes = std::fs::read(archive).unwrap();
    let digest = ring::digest::digest(&ring::digest::SHA256, &bytes);
    let sha256: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let file = archive.file_name().unwrap().to_str().unwrap();
    let manifest = json!({
        "protocol_version": typst_protocol::PROTOCOL_VERSION,
        "typst_version": "0.15.1",
        "assets": {target(): {"file": file, "sha256": sha256, "size": bytes.len()}}
    });
    let path = release.join("manifest.json");
    std::fs::write(&path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    run(Command::new("openssl")
        .args(["pkeyutl", "-sign", "-rawin", "-inkey"])
        .arg(key)
        .arg("-in")
        .arg(&path)
        .arg("-out")
        .arg(release.join("manifest.json.sig")));
}

/// Serve `dir` on a free localhost port with `python3 -m http.server` (request log to `log`;
/// `Last-Modified` / `If-Modified-Since` give the 304 path); returns the server and its base URL
/// once it accepts connections.
///
/// Example: `serve(&release, &log)` -> `http://127.0.0.1:51234`.
fn serve(dir: &Path, log: &Path) -> (Child, String) {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let child = Command::new("python3")
        .args([
            "-m",
            "http.server",
            &port.to_string(),
            "--bind",
            "127.0.0.1",
            "--directory",
        ])
        .arg(dir)
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(log).unwrap())
        .spawn()
        .expect("start python3 -m http.server");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(std::time::Instant::now() < deadline, "http.server listens");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    (child, format!("http://127.0.0.1:{port}"))
}

/// Launch the app on the README and switch the center to the preview.
///
/// Example: `open(&sandbox)` -> the harness showing `Download 7777`.
fn open(sandbox: &Sandbox) -> Harness<'static, Gui> {
    let mut gui = sandbox.launch_wgpu();
    let md = wait_for(&mut gui, "Md button", 30, |h| find_exact(h, "Md", CENTER));
    click(&mut gui, md.center());
    wait_for(&mut gui, "README in the center", 30, |h| {
        find(h, "Download 7777")
    });
    if find_exact(&gui, "# Download 7777", CENTER).is_some() {
        chord(&mut gui, egui::Modifiers::ALT, egui::Key::E);
    }
    gui
}

/// A run against a bad release: the block shows "Typst component unavailable: <why>", no figure,
/// nothing installed, no staging leftovers.
///
/// Example: `rejected(&sandbox, "sha256 does not match")`.
fn rejected(sandbox: &Sandbox, components: &Path, why: &str) {
    let mut gui = open(sandbox);
    wait_for(&mut gui, why, 60, |h| find(h, why));
    assert!(
        find(&gui, "Typst component unavailable").is_some(),
        "the block says the component is unavailable ({why})"
    );
    assert!(gui.query_by_label("Typst figure").is_none(), "no figure");
    let left: Vec<_> = std::fs::read_dir(components)
        .map(|dir| dir.flatten().map(|entry| entry.file_name()).collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "nothing installed or left over: {left:?}");
    close(gui);
}

/// Download at startup, verified and installed, then used:
/// - a tampered archive (one byte flipped) -> "sha256 does not match", nothing installed;
/// - a manifest signed by another key -> "signature does not verify", nothing installed;
/// - the good release A -> the component lands in `~/.gsdv/components/typst/<protocol>/`
///   (executable, with the verified manifest, no quarantine attribute on macOS) and the block is
///   drawn as a figure;
/// - next start, release unchanged -> one conditional manifest request answered 304, no archive
///   download, A keeps serving;
/// - release B re-signed under the same protocol tag with a different binary -> the next start's
///   check installs B in place (the block still draws).
///
/// Example: README with `$ e^(i pi) + 1 = 0 $` -> a figure after the download.
#[test]
fn typst_component_downloads_verifies_and_installs() {
    let built = typst_sidecar();
    let sandbox = Sandbox::new("typstdl");
    // SAFETY: as in `Sandbox::new`: no app or helper thread exists yet.
    unsafe { std::env::remove_var("GSDV_TYPST_BIN") };
    // ~/.gsdv is the sandbox HOME's: the component is installed under it.
    gsdv_core::data::enable_home_store();
    let components = sandbox.home.join(".gsdv/components/typst");

    let keys = sandbox.dir("keys");
    let (good_key, good_public) = keypair(&keys, "release");
    let (other_key, _) = keypair(&keys, "other");
    let stage = sandbox.dir("stage");
    std::fs::copy(&built, stage.join("gsdv-typst")).unwrap();
    std::fs::write(stage.join("THIRD_PARTY.md"), "licenses\n").unwrap();
    let release = sandbox.dir("release");
    let archive = release.join(format!("gsdv-typst-{}.tar.gz", target()));
    run(Command::new("tar")
        .arg("czf")
        .arg(&archive)
        .arg("-C")
        .arg(&stage)
        .args(["gsdv-typst", "THIRD_PARTY.md"]));
    let good = std::fs::read(&archive).unwrap();
    let log = sandbox.root.join("http.log");
    let (mut server, base) = serve(&release, &log);
    // SAFETY: as above.
    unsafe {
        std::env::set_var("GSDV_TYPST_DOWNLOAD_BASE", &base);
        std::env::set_var("GSDV_TYPST_PUBLIC_KEY", &good_public);
    }

    let ws = sandbox.dir("typstdl-ws");
    std::fs::write(
        ws.join("README.md"),
        format!("# Download 7777\n\n```typst\n{BLOCK}```\n\nafter the block 8888\n"),
    )
    .unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": ws, "agent_kind": "codex", "agent_id": "typstdl",
                        "selected_file": "README.md"}]
    }));

    // 1. Tampered archive: signed manifest of the good archive, one byte of the archive flipped.
    publish(&release, &archive, &good_key);
    let mut tampered = good.clone();
    let middle = tampered.len() / 2;
    tampered[middle] ^= 0xff;
    std::fs::write(&archive, &tampered).unwrap();
    rejected(&sandbox, &components, "sha256 does not match");

    // 2. Bad signature: the good archive, its manifest signed by a key gsdv does not trust.
    std::fs::write(&archive, &good).unwrap();
    publish(&release, &archive, &other_key);
    rejected(&sandbox, &components, "signature does not verify");

    // 3. The good release: downloaded, verified, installed, used.
    publish(&release, &archive, &good_key);
    let mut gui = open(&sandbox);
    let started = std::time::Instant::now();
    let figure = wait_for(
        &mut gui,
        "the block drawn by the downloaded component",
        120,
        |h| h.query_by_label("Typst figure").map(|node| node.rect()),
    );
    eprintln!("typst-download: figure after {:?}", started.elapsed());
    assert!(figure.width() > 10.0, "a real figure: {figure:?}");
    let dir = components.join(typst_protocol::PROTOCOL_VERSION.to_string());
    let binary = dir.join("gsdv-typst");
    assert_eq!(
        std::fs::read(&binary).unwrap(),
        std::fs::read(&built).unwrap(),
        "the installed binary is the released one"
    );
    assert_eq!(
        std::fs::read(dir.join("manifest.json")).unwrap(),
        std::fs::read(release.join("manifest.json")).unwrap(),
        "the verified manifest is kept as the install marker"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&binary).unwrap().permissions().mode();
        assert_eq!(mode & 0o755, 0o755, "executable: {mode:o}");
    }
    if cfg!(target_os = "macos") {
        let quarantine = Command::new("xattr")
            .args(["-p", "com.apple.quarantine"])
            .arg(&binary)
            .output()
            .expect("run xattr");
        assert!(
            !quarantine.status.success(),
            "no quarantine attribute on the installed binary"
        );
    }
    let entries: Vec<_> = std::fs::read_dir(&components)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(
        entries,
        [dir.file_name().unwrap()],
        "only the component dir remains"
    );
    assert_eq!(processes_of(&binary), 1, "the installed sidecar runs");
    close(gui);

    // 4. Next start, nothing re-released: one conditional request, 304, no archive download.
    let requests = |log: &Path| std::fs::read_to_string(log).unwrap_or_default();
    let archives_before = requests(&log).matches("GET /gsdv-typst-").count();
    let mut gui = open(&sandbox);
    wait_for(&mut gui, "the 304 for the unchanged manifest", 60, |_| {
        requests(&log)
            .contains("\"GET /manifest.json HTTP/1.1\" 304")
            .then_some(())
    });
    wait_for(
        &mut gui,
        "the block drawn by the installed component",
        60,
        |h| h.query_by_label("Typst figure").map(|_| ()),
    );
    settle(&mut gui, 5);
    assert_eq!(
        requests(&log).matches("GET /gsdv-typst-").count(),
        archives_before,
        "no archive download when the manifest is unchanged"
    );
    assert_eq!(
        std::fs::read(&binary).unwrap(),
        std::fs::read(&built).unwrap(),
        "A still installed"
    );
    close(gui);

    // 5. Release B under the same tag: a different binary, re-signed manifest -> installed.
    let mut b_binary = std::fs::read(&built).unwrap();
    b_binary.extend_from_slice(b"\0gsdv-typst release B\0");
    std::fs::write(stage.join("gsdv-typst"), &b_binary).unwrap();
    run(Command::new("tar")
        .arg("czf")
        .arg(&archive)
        .arg("-C")
        .arg(&stage)
        .args(["gsdv-typst", "THIRD_PARTY.md"]));
    // A newer Last-Modified than the one the client stored (http.server has 1 s resolution).
    std::thread::sleep(std::time::Duration::from_millis(1100));
    publish(&release, &archive, &good_key);
    let mut gui = open(&sandbox);
    wait_for(&mut gui, "release B installed", 120, |_| {
        (std::fs::read(&binary).ok().as_deref() == Some(b_binary.as_slice())).then_some(())
    });
    assert_eq!(
        std::fs::read(dir.join("manifest.json")).unwrap(),
        std::fs::read(release.join("manifest.json")).unwrap(),
        "B's verified manifest is the install marker"
    );
    wait_for(&mut gui, "the block still drawn", 60, |h| {
        h.query_by_label("Typst figure").map(|_| ())
    });
    let entries: Vec<_> = std::fs::read_dir(&components)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(
        entries,
        [dir.file_name().unwrap()],
        "no leftovers after the update"
    );
    close(gui);
    let _ = server.kill();
    let _ = server.wait();
}
