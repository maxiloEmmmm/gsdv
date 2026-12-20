//! Shared helpers for the GUI E2E tests: an isolated sandbox (HOME, store, PATH stubs, TMPDIR)
//! and the whole `GsdvGuiApp` running headless in an egui_kittest `Harness`.
//!
//! Each `*_kittest.rs` file holds one `#[test]`: the sandbox points the process environment at
//! its own directories before the app starts any thread, so tests never share a store.

#![allow(dead_code)]

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape};
use egui_kittest::Harness;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub mod contrast;
pub mod runs;
#[allow(unused_imports)]
pub use runs::{colored_runs, word_in_color};

/// Window size of a fresh desktop session (logical points), as `gsdv_gui::run` opens it.
pub const WINDOW: egui::Vec2 = egui::vec2(1560.0, 980.0);

/// One test's private directories; removed on drop.
pub struct Sandbox {
    /// Root of the sandbox, e.g. `/tmp/gk-esc-4242`.
    pub root: PathBuf,
    /// `HOME` of the app and of every child process.
    pub home: PathBuf,
    /// Directory put first on `PATH` for stub agents (`codex`, `claude`, `git`).
    pub bin: PathBuf,
    /// `GSDV_STORE_PATH`.
    pub store: PathBuf,
}

impl Sandbox {
    /// Create the sandbox and point the process environment at it. A short `/tmp` root keeps the
    /// hook socket path under the Unix socket length limit.
    ///
    /// Example: `Sandbox::new("esc")` -> `/tmp/gk-esc-<pid>/{home,bin}`, `GSDV_STORE_PATH` set.
    pub fn new(tag: &str) -> Self {
        let root = PathBuf::from(format!("/tmp/gk-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        let bin = root.join("bin");
        std::fs::create_dir_all(&home).expect("sandbox home");
        std::fs::create_dir_all(&bin).expect("sandbox bin");
        let store = root.join("store").join("store.json");
        std::fs::create_dir_all(store.parent().unwrap()).expect("sandbox store dir");
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        // SAFETY: called first thing in the file's only test, before the app or any helper
        // thread exists, so no other thread reads the environment concurrently.
        unsafe {
            std::env::set_var("HOME", &home);
            std::env::set_var("GSDV_STORE_PATH", &store);
            std::env::set_var("TMPDIR", &root);
            std::env::set_var("PATH", path);
            std::env::set_var("LANG", "en_US.UTF-8");
            std::env::set_var("TERM", "xterm-256color");
            std::env::remove_var("GSDV_PANEL_SCOPE");
            std::env::remove_var("GSDV_HOOK_ENDPOINT");
            // Without it the hook socket lives under TMPDIR on Linux too (see `hook_endpoint`).
            std::env::remove_var("XDG_RUNTIME_DIR");
        }
        Self {
            root,
            home,
            bin,
            store,
        }
    }

    /// Create a directory under the sandbox. Example: `dir("ws")` -> `/tmp/gk-…/ws`.
    pub fn dir(&self, name: &str) -> PathBuf {
        let dir = self.root.join(name);
        std::fs::create_dir_all(&dir).expect("sandbox dir");
        dir
    }

    /// Write an executable stub on `PATH`. Example: `stub("codex", "#!/bin/sh\nexec cat\n")`.
    pub fn stub(&self, name: &str, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = self.bin.join(name);
        std::fs::write(&path, script).expect("stub");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    }

    /// Write the store the app loads at start. Example: `{"workspaces": [{"path": ws}]}`.
    /// Every workspace with an `nmk` ledger records local-only testing ([`lease_gate_local`]), so
    /// gsdv's test-machine lease question does not hold M and K back.
    pub fn write_store(&self, store: &Value) {
        for workspace in store["workspaces"].as_array().into_iter().flatten() {
            if let (Some(path), Some(_)) = (workspace["path"].as_str(), workspace.get("nmk")) {
                lease_gate_local(Path::new(path));
            }
        }
        std::fs::write(&self.store, store.to_string()).expect("store");
    }

    /// Read the store back (after the app's writer flushed). Example: `["theme_mode"] == "dark"`.
    pub fn read_store(&self) -> Value {
        std::fs::read_to_string(&self.store)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or(Value::Null)
    }

    /// The app's hook socket (`$TMPDIR/gsdv-<uid>/<pid>.sock`), as agents receive it in
    /// `GSDV_HOOK_ENDPOINT`. Example: `/tmp/gk-panel-42/gsdv-501/42.sock`.
    pub fn hook_endpoint(&self) -> PathBuf {
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() };
        self.root
            .join(format!("gsdv-{uid}"))
            .join(format!("{}.sock", std::process::id()))
    }

    /// Start the whole desktop app from the store, at the default window size.
    ///
    /// Example: `sandbox.launch()` -> harness whose first frame painted the workspace rail.
    pub fn launch(&self) -> Harness<'static, Gui> {
        let mut harness = builder().build_eframe(|cc| Gui(gsdv_gui::new_app(cc, 0)));
        harness.step();
        harness
    }

    /// Like [`Sandbox::launch`], but rendering through wgpu so a test can read pixels.
    ///
    /// Example: `sandbox.launch_wgpu().render()` -> the frame as an RGBA image.
    pub fn launch_wgpu(&self) -> Harness<'static, Gui> {
        let mut harness = builder()
            .wgpu()
            .build_eframe(|cc| Gui(gsdv_gui::new_app(cc, 0)));
        harness.step();
        harness
    }

    /// Like [`Sandbox::launch_wgpu`], with eframe's system font fallback installed first, as the
    /// native app has it (`NativeOptions::system_font_fallback`); text layout then resolves
    /// characters missing from the bundled fonts the way the real window does.
    ///
    /// Example: `sandbox.launch_wgpu_system_fonts()` -> `中` laid out with a system CJK font.
    pub fn launch_wgpu_system_fonts(&self) -> Harness<'static, Gui> {
        let mut harness = builder().wgpu().build_eframe(|cc| {
            cc.egui_ctx.add_font_provider(std::sync::Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
            Gui(gsdv_gui::new_app(cc, 0))
        });
        harness.step();
        harness
    }
}

/// Harness settings shared by every launch: the default window size; kittest's accessibility
/// lint is off because the app has unnamed switches (a product gap, not this test's subject).
///
/// Example: `builder().build_eframe(..)` -> a 1560 x 980 window.
fn builder() -> egui_kittest::HarnessBuilder<Gui> {
    Harness::builder()
        .with_size(WINDOW)
        .with_accessibility_check(false)
}

impl Drop for Sandbox {
    /// Remove everything the test created. Example: `/tmp/gk-esc-4242` is gone after the test.
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The desktop app as the harness state (`gsdv_gui::new_app` returns it boxed).
pub struct Gui(pub Box<dyn eframe::App>);

impl eframe::App for Gui {
    /// Forward the event drain. Example: queued AppEvents are applied before `ui`.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.0.logic(ctx, frame);
    }

    /// Forward the render. Example: the rail, outline and center view are painted.
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.0.ui(ui, frame);
    }

    /// Forward the exit flush. Example: the store writer persists pending changes.
    fn on_exit(&mut self) {
        self.0.on_exit();
    }
}

/// Stop the app like a window close: flush the store, then drop it (terminals end their children).
///
/// Example: `close(harness)` -> no stub agent of this test keeps running.
pub fn close(mut harness: Harness<'static, Gui>) {
    eframe::App::on_exit(harness.state_mut());
    drop(harness);
}

/// Text rows painted in the last frame and visible inside their clip rect, with screen rects.
///
/// Example: a Help dialog -> `[("Help", rect), ("Esc closes it", rect), …]`.
pub fn texts(harness: &Harness<'_, Gui>) -> Vec<(String, Rect)> {
    let screen = Rect::from_min_size(Pos2::ZERO, WINDOW);
    let mut out = Vec::new();
    for clipped in &harness.output().shapes {
        let clip = clipped.clip_rect.intersect(screen);
        collect_texts(&clipped.shape, clip, &mut out);
    }
    out
}

/// Walk nested shapes and keep text whose bounds meet the clip rect.
///
/// Example: `Shape::Vec([Text("a")])` clipped to the window -> `[("a", rect)]`.
fn collect_texts(shape: &Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect_texts(shape, clip, out);
            }
        }
        Shape::Text(text) => {
            let mut push = |line: String, rect: Rect| {
                let visible = rect.intersect(clip);
                if visible.width() > 0.5 && visible.height() > 0.5 && !line.trim().is_empty() {
                    out.push((line, rect));
                }
            };
            // One entry per laid-out row (clicks land on a line), plus the whole galley when it
            // wraps (needles that span rows).
            let offset = text.pos.to_vec2();
            for placed in &text.galley.rows {
                push(placed.row.text(), placed.rect().translate(offset));
            }
            if text.galley.rows.len() > 1 {
                push(text.galley.text().to_string(), text.visual_bounding_rect());
            }
        }
        _ => {}
    }
}

/// All visible text of the last frame, one painted run per line (for assertions and failures).
///
/// Example: `screen(&h).contains("Esc closes it")`.
pub fn screen(harness: &Harness<'_, Gui>) -> String {
    texts(harness)
        .into_iter()
        .map(|(text, _)| text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Rect of the first visible painted text containing `needle`.
///
/// Example: `find(&h, "Lemon")` -> `Some(rect)` while the block is on screen.
pub fn find(harness: &Harness<'_, Gui>, needle: &str) -> Option<Rect> {
    texts(harness)
        .into_iter()
        .find(|(text, _)| text.contains(needle))
        .map(|(_, rect)| rect)
}

/// Painted text sections of the last frame with their font family (one entry per format run).
///
/// Example: a preview of `**a**b` -> `[("a", Name("gsdv_markdown_strong")), ("b", Proportional)]`.
pub fn painted_sections(harness: &Harness<'_, Gui>) -> Vec<(String, egui::FontFamily)> {
    let mut out = Vec::new();
    for clipped in &harness.output().shapes {
        collect_sections(&clipped.shape, &mut out);
    }
    out
}

/// Walk nested shapes and keep every text section with its font family.
///
/// Example: `Shape::Vec([Text(job "a")])` -> `[("a", Proportional)]`.
fn collect_sections(shape: &Shape, out: &mut Vec<(String, egui::FontFamily)>) {
    match shape {
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect_sections(shape, out);
            }
        }
        Shape::Text(text) => {
            let job = &text.galley.job;
            for section in &job.sections {
                let range = section.byte_range.start.0..section.byte_range.end.0;
                let run = job.text[range].to_string();
                out.push((run, section.format.font_id.family.clone()));
            }
        }
        _ => {}
    }
}

/// Font family of Markdown strong (bold) text in the preview and Live Panels.
pub const STRONG_FAMILY: &str = "gsdv_markdown_strong";

/// `Some(())` when `strong` is painted in the Markdown bold family, `plain` in another family,
/// and no visible text keeps a literal `**` (the emphasis closed instead of staying source).
///
/// Example: `**TFM（TeX Font Metric）**是一个文件` ->
/// `strong_beside_plain(h, "TFM（TeX Font Metric）", "是一个文件")` -> `Some(())`.
pub fn strong_beside_plain(h: &Harness<'_, Gui>, strong: &str, plain: &str) -> Option<()> {
    let bold = egui::FontFamily::Name(STRONG_FAMILY.into());
    let sections = painted_sections(h);
    let strong_bold = sections
        .iter()
        .any(|(run, family)| run.contains(strong) && *family == bold);
    let plain_regular = sections
        .iter()
        .any(|(run, family)| run.contains(plain) && *family != bold);
    let literal = texts(h).iter().any(|(text, _)| text.contains("**"));
    (strong_bold && plain_regular && !literal).then_some(())
}

/// Step frames (real time passes between them, so PTYs and background tasks progress) until
/// `done` holds; panic with the visible text after `seconds`.
///
/// Example: `wait_for(&mut h, "stub ready", 20, |h| find(h, "READY").is_some())`.
pub fn wait_for<T>(
    harness: &mut Harness<'static, Gui>,
    what: &str,
    seconds: u64,
    mut done: impl FnMut(&mut Harness<'static, Gui>) -> Option<T>,
) -> T {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        harness.step();
        if let Some(value) = done(harness) {
            return value;
        }
        if Instant::now() >= deadline {
            let visible: Vec<String> = texts(harness)
                .into_iter()
                .map(|(text, rect)| {
                    format!("{text:?} @ {:.0},{:.0}", rect.center().x, rect.center().y)
                })
                .collect();
            panic!(
                "timed out waiting for {what}; visible text:\n{}",
                visible.join("\n")
            );
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Step a few frames with a short pause, letting queued app events settle.
///
/// Example: after a key press -> the dialog has closed and the next frame painted.
pub fn settle(harness: &mut Harness<'static, Gui>, frames: usize) {
    for _ in 0..frames {
        harness.step();
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Primary click at a window point (move, press, release; one frame each).
///
/// Example: `click(&mut h, rect.center())` on a painted card.
pub fn click(harness: &mut Harness<'static, Gui>, at: Pos2) {
    click_with(harness, at, PointerButton::Primary);
}

/// Click with any button. Example: `PointerButton::Secondary` opens a context menu.
pub fn click_with(harness: &mut Harness<'static, Gui>, at: Pos2, button: PointerButton) {
    harness.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    harness.step();
}

/// Press and release one key without modifiers. Example: `key(&mut h, Key::Escape)`.
pub fn key(harness: &mut Harness<'static, Gui>, key: Key) {
    harness.key_press(key);
    harness.step();
}

/// Type text as the input method commits it. Example: `type_text(&mut h, "done")`.
pub fn type_text(harness: &mut Harness<'static, Gui>, text: &str) {
    harness.event(Event::Text(text.to_string()));
    harness.step();
}

/// Scroll at a point (points; negative x moves the content left). Example: `wheel(h, p, -800, 0)`.
pub fn wheel(harness: &mut Harness<'static, Gui>, at: Pos2, dx: f32, dy: f32) {
    wheel_with(harness, at, dx, dy, Modifiers::NONE);
}

/// Scroll at a point with modifiers held.
///
/// Example: `wheel_with(h, p, 0, -800, Modifiers::SHIFT)` -> Shift+wheel down (sideways in egui).
pub fn wheel_with(
    harness: &mut Harness<'static, Gui>,
    at: Pos2,
    dx: f32,
    dy: f32,
    modifiers: Modifiers,
) {
    harness.event(Event::PointerMoved(at));
    harness.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(dx, dy),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers,
    });
    harness.step();
}

/// Record 「测试机租约：只在本机测试」 in a fixture workspace's AGENTS.md `## gsdv` (kept when a
/// choice is there) and keep the file out of git status when the workspace is a repository.
/// Example: `lease_gate_local(ws)` -> ws/AGENTS.md "## gsdv\n\n测试机租约：只在本机测试\n".
pub fn lease_gate_local(workspace: &Path) {
    let path = workspace.join("AGENTS.md");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    if !text.contains("测试机租约：") {
        let gap = match text.as_str() {
            "" => "",
            text if text.ends_with('\n') => "\n",
            _ => "\n\n",
        };
        std::fs::write(
            &path,
            format!("{text}{gap}## gsdv\n\n测试机租约：只在本机测试\n"),
        )
        .expect("AGENTS.md");
    }
    let git = workspace.join(".git");
    if git.is_dir() {
        let exclude = git.join("info").join("exclude");
        let lines = std::fs::read_to_string(&exclude).unwrap_or_default();
        if !lines.lines().any(|line| line == "/AGENTS.md") {
            std::fs::create_dir_all(exclude.parent().unwrap()).expect("git info");
            std::fs::write(&exclude, format!("{lines}/AGENTS.md\n")).expect("git exclude");
        }
    }
}

/// Run a git command in `dir`, failing the test on error. Example: `git(ws, &["init", "-q"])`.
pub fn git(dir: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .expect("git");
    assert!(status.success(), "git {args:?} failed in {}", dir.display());
}

/// Commit everything in a fresh repository on `main`. Example: `commit_repo(ws)` -> one commit.
pub fn commit_repo(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.name", "Kit Fixture"]);
    git(dir, &["config", "user.email", "kit@example.invalid"]);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", "fixture"]);
}

/// Rect of the first visible painted row whose text equals `needle` (after trimming), inside the
/// horizontal band `x` (window points). Example: `find_exact(&h, "other.md", 0.0..520.0)`.
pub fn find_exact(
    harness: &Harness<'_, Gui>,
    needle: &str,
    x: std::ops::Range<f32>,
) -> Option<Rect> {
    texts(harness)
        .into_iter()
        .find(|(text, rect)| text.trim() == needle && x.contains(&rect.center().x))
        .map(|(_, rect)| rect)
}

/// Press a key with modifiers (one frame). Example: `chord(&mut h, Modifiers::ALT, Key::E)`.
pub fn chord(harness: &mut Harness<'static, Gui>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.step();
}

/// The window loses focus and gets it back, as when the user returns from another app.
///
/// Example: an editor changed a file meanwhile -> gsdv stats the visible files once.
pub fn refocus_window(harness: &mut Harness<'static, Gui>) {
    harness.event(Event::WindowFocused(false));
    harness.event(Event::WindowFocused(true));
    harness.step();
}

/// Offline `codex` / `claude` for NMK workspaces: the repo's provider fixture
/// (`tests/e2e/fixtures/nmk_provider.rb`) with `GSDV_BIN` pointed at `true`, so a node launch never
/// runs this test binary as `gsdv nmk connect`; the nodes idle unconnected.
///
/// Example: `codex --version` -> `1.0.0`; `codex app-server` answers queue requests.
pub fn offline_nmk_agents(sandbox: &Sandbox) {
    let peers = sandbox.dir("peers");
    let provider =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/e2e/fixtures/nmk_provider.rb");
    let script = format!(
        "#!/bin/sh\nGSDV_BIN=/usr/bin/true NMK_FIXTURE_DIR='{}' exec ruby '{}' \"$@\"\n",
        peers.display(),
        provider.display()
    );
    sandbox.stub("codex", &script);
    sandbox.stub("claude", &script);
}

/// The `gsdv-typst` sidecar executable for Typst tests: `GSDV_TYPST_BIN` when the runner set it,
/// otherwise a `release-fast` build of this tree's `crates/gsdv-typst` (cargo skips it when it is
/// up to date). Call it before [`Sandbox::new`]: cargo needs the real `HOME` and `PATH`.
///
/// Example: `typst_sidecar()` -> `<target>/release-fast/gsdv-typst`.
pub fn typst_sidecar() -> PathBuf {
    if let Some(path) = std::env::var_os("GSDV_TYPST_BIN") {
        return PathBuf::from(path);
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../gsdv-typst/Cargo.toml");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = std::process::Command::new(cargo)
        .args(["build", "--profile", "release-fast", "--bin", "gsdv-typst"])
        .arg("--manifest-path")
        .arg(&manifest)
        .arg("--message-format=json-render-diagnostics")
        .stderr(std::process::Stdio::inherit())
        .output()
        .expect("run cargo build for gsdv-typst");
    assert!(output.status.success(), "gsdv-typst builds");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|message| message["reason"] == "compiler-artifact")
        .find_map(|message| message["executable"].as_str().map(PathBuf::from))
        .expect("cargo reports the gsdv-typst executable")
}

impl Sandbox {
    /// Copy the sidecar into the sandbox (a path only this test's processes have) and point
    /// `GSDV_TYPST_BIN` at it. Call right after [`Sandbox::new`], before the app starts.
    ///
    /// Example: `sandbox.install_typst(&typst_sidecar())` -> `/tmp/gk-typst-42/bin/gsdv-typst`.
    pub fn install_typst(&self, sidecar: &Path) -> PathBuf {
        let path = self.bin.join("gsdv-typst");
        std::fs::copy(sidecar, &path).expect("copy gsdv-typst into the sandbox");
        // SAFETY: as in `Sandbox::new`: no app or helper thread exists yet.
        unsafe { std::env::set_var("GSDV_TYPST_BIN", &path) };
        path
    }
}

/// Number of running processes started from `program` (`pgrep -f`).
///
/// Example: after the sidecar started once -> `1`; after it was killed -> `0`.
pub fn processes_of(program: &Path) -> usize {
    let output = std::process::Command::new("pgrep")
        .arg("-f")
        .arg(program)
        .output()
        .expect("run pgrep");
    String::from_utf8_lossy(&output.stdout).lines().count()
}

/// Ask a fresh sidecar process for block `source` at `scale` x `ppp` (0 = sizes only), straight
/// over the protocol: the reference the app's pixels must equal.
///
/// Example: `typst_answer(&bin, "$x$", 1.5, 2.0)` -> one page with typst-render's RGBA.
pub fn typst_answer(
    sidecar: &Path,
    source: &str,
    scale: f32,
    ppp: f32,
) -> typst_protocol::Response {
    use typst_protocol::frame::{read_frame, write_frame};
    let mut child = std::process::Command::new(sidecar)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("start gsdv-typst");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let handshake = read_frame(&mut stdout).unwrap().expect("handshake");
    typst_protocol::Handshake::decode(&handshake).expect("handshake decodes");
    let request = typst_protocol::Request {
        id: 1,
        source: source.to_string(),
        scale,
        ppp,
    };
    write_frame(&mut stdin, &request.encode()).unwrap();
    let payload = read_frame(&mut stdout).unwrap().expect("response");
    drop(stdin);
    let _ = child.wait();
    typst_protocol::Response::decode(&payload).expect("response decodes")
}
