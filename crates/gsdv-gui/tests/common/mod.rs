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
            // gsdv clicks no seeded 待确认 item by itself, however old it is.
            std::env::set_var("GSDV_NMK_PENDING_CLICK_SECS", "9999999999");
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
    /// Every workspace in N:M:K mode (`nmk_settings`) records how it tests
    /// ([`lease_gate_local`]), so gsdv's question about that does not hold M back.
    pub fn write_store(&self, store: &Value) {
        for workspace in store["workspaces"].as_array().into_iter().flatten() {
            if let (Some(path), Some(_)) =
                (workspace["path"].as_str(), workspace.get("nmk_settings"))
            {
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

/// Record 「测试机租约：只在本机测试」 and 「反复验证：gsdv…」 in a fixture workspace's AGENTS.md
/// `## gsdv` (kept when choices are there), which passes gsdv's gate, and keep the file out of git
/// status when the workspace is a repository. Example: `lease_gate_local(ws)` -> ws/AGENTS.md
/// "## gsdv\n\n测试机租约：只在本机测试\n反复验证：gsdv（…）\n".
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
            format!(
                "{text}{gap}## gsdv\n\n测试机租约：只在本机测试\n\
                 反复验证：gsdv（项目 tests/e2e/ 里的脚本，或一条命令）\n"
            ),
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

/// Keep gsdv's check of `workspace` unanswered: AGENTS.md becomes a pipe its read waits on.
/// Call it before the app starts. Example: `lease_gate_hold(ws)`, then [`lease_gate_pass`].
pub fn lease_gate_hold(workspace: &Path) {
    let path = workspace.join("AGENTS.md");
    let _ = std::fs::remove_file(&path);
    let made = std::process::Command::new("mkfifo").arg(&path).status();
    assert!(made.expect("mkfifo").success(), "mkfifo {}", path.display());
}

/// Let the held check read the choices of [`lease_gate_local`]; AGENTS.md is a plain file with
/// them from now on.
/// Example: `lease_gate_pass(ws)` -> the gate passes.
pub fn lease_gate_pass(workspace: &Path) {
    let path = workspace.join("AGENTS.md");
    let mut pipe = std::fs::File::options()
        .write(true)
        .open(&path)
        .expect("AGENTS.md pipe");
    std::fs::remove_file(&path).expect("remove the pipe");
    lease_gate_local(workspace);
    let text = std::fs::read(&path).expect("AGENTS.md");
    std::io::Write::write_all(&mut pipe, &text).expect("write the pipe");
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

/// The rect of the text `name` when `word` stands at the right end of the same row. Example:
/// ("m1 · alpha", "Running") on tab M -> where m1's name is.
pub fn row_with(harness: &Harness<'_, Gui>, name: &str, word: &str) -> Option<Rect> {
    let row = find(harness, name)?;
    let mut rows = texts(harness).into_iter();
    let same = |rect: &Rect| (rect.center().y - row.center().y).abs() < 4.0;
    rows.any(|(text, rect)| text.trim() == word && same(&rect))
        .then_some(row)
}

/// The control whose accessible name contains `needle`, e.g. a filter of the NMK view by what it does:
/// "Show finished (3)" -> where its chip is.
pub fn labelled(harness: &Harness<'_, Gui>, needle: &str) -> Option<Rect> {
    use egui_kittest::kittest::{NodeT, Queryable};
    let nodes = harness.query_all_by_label_contains(needle);
    nodes
        .filter(|node| node.accesskit_node().role() != egui::accesskit::Role::Tooltip)
        .map(|node| node.rect())
        .next()
}

/// The button at the right end of an NMK row that opens its agent, on the line of `row`. Example: the
/// title of task "work" -> its button.
pub fn opener(harness: &Harness<'_, Gui>, row: Rect) -> Option<Rect> {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    let names = [
        "Open the terminal of its N",
        "Talk about it with an N of its own",
        "Open its terminal",
    ];
    harness
        .query_all_by_role(Role::Button)
        .filter(|node| {
            let label = node.accesskit_node().label();
            label.is_some_and(|label| names.contains(&label.as_str()))
        })
        .map(|node| node.rect())
        .find(|rect| rect.y_range().contains(row.center().y))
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

/// Offline `codex` / `claude` for NMK workspaces: the repo's v2 provider fixture
/// (`tests/e2e/fixtures/nmk_provider_v2.rb`) with `GSDV_BIN` pointed at `true`, so a launch
/// never runs this test binary as `gsdv`; agents idle and record what they get under the
/// returned directory.
///
/// Example: `offline_nmk_agents(&sandbox)` -> `/tmp/gk-…/peers`.
pub fn offline_nmk_agents(sandbox: &Sandbox) -> PathBuf {
    let peers = sandbox.dir("peers");
    let provider =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/e2e/fixtures/nmk_provider_v2.rb");
    let script = format!(
        "#!/bin/sh\nGSDV_BIN=/usr/bin/true NMK_FIXTURE_DIR='{}' exec ruby '{}' \"$@\"\n",
        peers.display(),
        provider.display()
    );
    sandbox.stub("codex", &script);
    sandbox.stub("claude", &script);
    peers
}

/// An NMK v2 workspace for GUI tests: a repository `name` on `main` whose spec task
/// `gsdv-spec/ps/pa01.app/ta01.task-work.md` holds `steps` (Markdown of its steps), the ledger
/// `ledger` in gsdv's NMK dir and a store that opens it in N:M:K mode, in English.
///
/// Example: `nmk_workspace(&sb, "nsws", "## [ ]sa0001 Alpha\n", &json!({}))` ->
/// `/tmp/gk-…/nsws`, its step Alpha the node `nsws#pa01/ta01/sa0001`.
pub fn nmk_workspace(sandbox: &Sandbox, name: &str, steps: &str, ledger: &Value) -> PathBuf {
    let workspace = sandbox.dir(name);
    let write = |path: &Path, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        &workspace.join("gsdv-spec/r001.root.md"),
        &format!("# {name}\n\n目标分支：main\n"),
    );
    write(
        &workspace.join("gsdv-spec/ps/pa01.app/root.md"),
        "# app\n\n项目说明。\n",
    );
    write(
        &workspace.join("gsdv-spec/ps/pa01.app/ta01.task-work.md"),
        &format!("# work\n\n任务说明。\n\n{steps}"),
    );
    commit_repo(&workspace);
    write_nmk_ledger(&workspace, ledger);
    sandbox.write_store(&serde_json::json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex",
                        "nmk_settings": {"mode": "nmk"}}]
    }));
    workspace
}

/// Save the frame as `<GSDV_KITTEST_SHOTS>/<name>.png` for a person to look at; without that
/// variable nothing happens. Example: shot(h, "nmk_ns_12") -> nmk_ns_12.png.
pub fn shot(harness: &mut Harness<'static, Gui>, name: &str) {
    if let Some(dir) = std::env::var_os("GSDV_KITTEST_SHOTS") {
        let image = harness.render().expect("render");
        image
            .save(Path::new(&dir).join(format!("{name}.png")))
            .expect("save the frame");
    }
}

/// Pick `entry` of the panel a right click at `at` opens in the NMK view. Example: (the center,
/// "Role settings") -> the settings dialog.
pub fn nmk_menu(harness: &mut Harness<'static, Gui>, at: Pos2, entry: &str) {
    click_with(harness, at, PointerButton::Secondary);
    // The same words may stand on the page behind the menu ("Confirm resume" in the banner), so
    // the menu has to be there before the nearest one is the entry.
    wait_for(harness, "the menu", 20, |h| find(h, "Quick actions"));
    settle(harness, 2);
    let item = wait_for(harness, entry, 20, |h| {
        let rows = texts(h)
            .into_iter()
            .filter(|(text, _)| text.trim() == entry);
        rows.map(|(_, rect)| rect).min_by(|a, b| {
            let far = |rect: &Rect| rect.center().distance(at);
            far(a).total_cmp(&far(b))
        })
    });
    click(harness, item.center());
    settle(harness, 2);
}

/// Write a workspace's NMK ledger file before the app starts.
///
/// Example: `write_nmk_ledger(ws, &json!({}))` -> `<store dir>/nmk/<hash>/ledger.json`.
pub fn write_nmk_ledger(workspace: &Path, ledger: &Value) {
    // Its documents are being worked on, as the tests need, unless the ledger says otherwise.
    let mut ledger = ledger.clone();
    if ledger.get("doc_active").is_none() {
        let name = workspace.file_name().unwrap_or_default().to_string_lossy();
        ledger["doc_active"] = serde_json::json!({ name: true, "shop": true });
    }
    let ledger = &ledger;
    let path = gsdv_core::nmk_ledger::store::path(workspace).expect("ledger path");
    std::fs::create_dir_all(path.parent().unwrap()).expect("nmk dir");
    std::fs::write(&path, serde_json::to_string_pretty(ledger).unwrap()).expect("ledger");
}

/// The workspace's NMK ledger as the store writer last saved it; Null before any file.
///
/// Example: `read_nmk_ledger(ws)["ns"]["main"]["focus"] == "d1"` after a click on d1.
pub fn read_nmk_ledger(workspace: &Path) -> Value {
    let read = |path: PathBuf| -> Option<Value> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    };
    let Some(path) = gsdv_core::nmk_ledger::store::path(workspace) else {
        return Value::Null;
    };
    let mut ledger = read(path.clone()).unwrap_or(Value::Null);
    // Finished work is in files of its own beside it.
    for records in ["changes", "questions"] {
        for (id, record) in ledger[records].as_object_mut().into_iter().flatten() {
            if record["in_done"] == true
                && let Some(full) = read(path.with_file_name("done").join(format!("{id}.json")))
            {
                *record = full;
            }
        }
    }
    ledger
}

/// The workspace's NMK journal rows (`events.jsonl`) of kind `ev`, oldest first.
///
/// Example: `nmk_events(ws, "pending")` -> `[{"question": "d1", "agent": "c-main", …}]`.
pub fn nmk_events(workspace: &Path, ev: &str) -> Vec<Value> {
    let dir = gsdv_core::nmk_worktree::workspace_dir(workspace).expect("nmk dir");
    std::fs::read_to_string(dir.join("events.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|row| row["ev"] == ev)
        .collect()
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

/// Folded tree rows: (label, a point on its caret), top first. The caret sits just left of
/// the painted label. Example: [("ovws", (402, 318))].
pub fn folded_rows(harness: &Harness<'_, Gui>) -> Vec<(String, Pos2)> {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    let painted = texts(harness);
    let mut rows: Vec<(String, Pos2)> = harness
        .query_all_by_role(Role::TreeItem)
        .filter(|node| node.accesskit_node().data().is_expanded() == Some(false))
        .filter_map(|node| {
            let label = node.accesskit_node().label()?;
            let item = node.rect();
            let text = painted
                .iter()
                .find(|(text, rect)| text.trim() == label && item.contains(rect.center()))?;
            Some((label, egui::pos2(text.1.left() - 8.0, text.1.center().y)))
        })
        .collect();
    rows.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
    rows
}
