# Repository Guidelines

## Product Design

`gsdv` is a single-process egui desktop workspace tool for navigating Markdown project files, editing Markdown, previewing rendered Markdown, and running embedded mature terminal surfaces.

The main UI is organized as:

```text
workspace rail | outline panel | active workspace view
```

Workspace entries are vertical on the left. Each workspace has its own root directory, route state, dialog stack, Markdown editor/preview state, agent terminal, and workspace terminal. Closing a workspace switches to the tab on the left if possible, otherwise the right; closing the final workspace exits.

The active workspace view contains an outline tree and a center view. Center modes are Agent, Terminal, Editor, and Preview.

## Technical Architecture

This app must stay free of tmux and legacy TUI dependencies. The architecture is:

- `GsdvGuiApp` 管理 workspace rail、active workspace、dialogs、route state，以及顶层 egui render flow。
- 所有影响 UI 可见状态的变化必须进入唯一 `AppEvent` 队列，并由 app event drain 消费。Producer 可以自行防抖、合并或丢弃高频信号，但不能从 callback、后台任务或独立通道直接修改 app UI 状态。
- `AppEvent` handler 必须保持轻量：只能更新内存中的渲染状态，或派发异步/后台工作；不能做阻塞 IO、重 CPU、递归扫描，或等待后台结果。慢工作完成后再投递新的 `AppEvent`。
- egui 原生输入由 input runtime 独立解析；主 drain 只接收解析后的 UI 命令、terminal 输入字节、截图结果等具体 `AppEvent`。
- Repaint request 只是 egui 唤醒信号，不能承载业务语义；任何影响渲染的状态变化都必须用事件表达。
- 持久化是独立业务副作用。Store 写入由 UI 状态 owner 标记 dirty，再交给持久化 writer 合并处理，不能直接在 `AppEvent` drain 中写盘。
- `WorkspaceViewData` 存储从 `~/.gsdv/store` 和文件系统 outline 加载的 workspace metadata。
- Workspace-level dialog 是只作用于 active workspace 的 egui modal window。
- `GuiTerminalHost` 通过直接 `alacritty_terminal` 集成嵌入子进程；绘制路径只渲染，不消费 PTY runtime events。
- Markdown editing 使用 egui native multiline text edit。
- Markdown preview 使用自研 pulldown-cmark 渲染器（`crates/gsdv-gui/src/workspace/markdown_preview.rs`）；```` ```chart ```` 块的状态、事件与绘制接入点（`paint_chart`）在 `crates/gsdv-gui/src/workspace/markdown_chart.rs`。
- Markdown 公式（`$…$`、`$$…$$`）：`math_service.rs` 的 `texmath` 线程拥有快照（`texbundle`）与引擎，结果经 `AppEvent::MathTypeset` 回到 `markdown_math.rs` 的文档状态；行内公式在排版里是 strut 字符 U+0091（`math_inline.rs`，Lowest 优先级 GlyphRasterizer 给宽度），块公式见 `math_block.rs`，绘制入口 `math_paint::paint_formula`：画 `math_raster.rs` 的纹理（texpaint 覆盖率 -> egui transfer function -> 纹理，blocking 池上光栅，`AppEvent::MathRaster` / `MathRastered`，app 唯一 64 MB LRU），正文颜色层按文字颜色着色。kittest 要像真实窗口一样装 `SystemFontProvider`（`launch_wgpu_system_fonts`）。
- Markdown TikZ（```` ```tikz ````）：哪些围栏是图块、交给 TeX 的源码（完整环境原样，只有内容时包进 `tikzpicture`）、都归 `markdoc::tikz`（TUI 占位见画板一条）；GUI 里一个文件（一个 Live Panel）的图块是一份独立于公式的 TeX 文档，由 `math_service` 的第二个服务（`texmath-tikz` 线程，`texbundle::tikz_snapshot`）排版，结果经 `AppEvent::Tikz` 回到 `MarkdownMath<Picture>`（`tikz_picture.rs`）；`tikz_block::paint_picture` 是图的唯一绘制入口：`texpaint::render_picture` 的预乘 RGBA 在 blocking 池上光栅、上传（`math_raster::rasterize_picture`），纹理与公式共用 app 唯一的 `MathRasters`（64 MB LRU）；图按原作颜色画在白纸卡片上（暗色主题也可读）。
- Markdown Typst（```` ```typst ````）：围栏判定归 `markdoc::typst`。gsdv 本身不链接 Typst：每个块是一份独立的 Typst 文档，由按需启动的侧车进程 `gsdv-typst`（`crates/gsdv-typst`，不在 default-members 里；`World` 只有块体与 `typst-assets` 内嵌字体，无文件、无包下载，`@preview` 导入报清楚的错误；页面默认样式宽高随内容、无边距、透明底、正文 10pt）编译、渲染，协议（stdin/stdout 长度前缀帧：握手、请求、响应）在 `crates/typst-protocol`。GUI 侧 `typst_process.rs` 的 owner 任务是 Typst 进程唯一的控制者（tokio 异步 IO，没有线程）：第一个块时启动、每个请求 5 秒时限（Typst 不能打断：超时杀掉进程，下一块重启）、空闲 60 秒关闭、崩溃时在途块报错；后端接口在 `typst_backend.rs`，常驻侧车实现在 `typst_sidecar.rs`（可执行文件：`GSDV_TYPST_BIN`，否则 `~/.gsdv/components/typst/<protocol_version>/gsdv-typst`；不存在时块显示 “Typst component not installed” 提示加源码）。组件随启动自动下载：`typst_component.rs` 的后台任务（组件状态唯一来源，经 `AppEvent::TypstComponent` 更新块上方的提示 “Typst component downloading N%” / “… unavailable: <原因>”，就绪时重新提交块）检查本地安装，缺了就从 GitHub Release `gsdv-typst-p<protocol_version>`（`.github/workflows/gsdv-typst-release.yml` 构建 5 个目标并签名）下载：`typst_release.rs` 用内嵌的 Ed25519 公钥 `PUBLIC_KEY` 验 `manifest.json.sig`，`typst_install.rs` 流式下载、核对 SHA-256、解包到临时目录后 rename 到位，失败退避重试；已装好时每次启动静默检查同一 tag 的重新发布（带 `manifest.http` 里记下的 ETag / Last-Modified 发条件请求，没变只花一个 304；本机归档 SHA-256 变了才下载替换，旧的继续服务到侧车下次启动，离线时照用旧的）。隔离运行（`GSDV_STORE_PATH`）不联网，除非设了 `GSDV_TYPST_DOWNLOAD_BASE`（测试用本地服务器与 `GSDV_TYPST_PUBLIC_KEY`）；设了 `GSDV_TYPST_BIN` 时不下载。编译只取页尺寸，结果经 `AppEvent::Typst` 回到 `MarkdownMath<TypstDoc>`（`typst_doc.rs`）；纹理像素按缩放与像素比向进程请求（`AppEvent::MathRaster` 的 Typst 分支，`math_raster::upload_typst`，同一个 `MathRasters`）；TikZ 图与 Typst 块共用纸卡片绘制入口 `figure_block::paint_figure`。许可见 `crates/gsdv-typst/THIRD_PARTY.md`。
- Markdown 画板（```` ```svg ````，LLM 用 SVG 随便画、每次给整份）：围栏判定归 `markdoc::svg`；解析、分层、两版之间的步骤、光栅、给浏览器的规范化文档都归 `crates/svgboard`（基准见它的 README），源码、`file=`、图片只从工作区来归 `crates/gsdv-core/src/board.rs`。GUI：`markdown_board.rs`（一个文档或面板的画板）、`board_view.rs`（时间、指针、平移缩放）；解析和光栅在 blocking 池，纹理进唯一的 `MathRasters`，动画只在 GPU 上合成。网页：`workspace/remote_board.rs` 发 `to_svg()` 与步骤，不发源码，`web/src/figures/board.js` 播放，网页不解析。GUI 专属图块（svg、tikz、typst）在 TUI 里都是一行 `markdoc::fence::GUI_ONLY`（按界面语言，中文 `[gui中查看]`），由 `FencedBlockRenderer::gui_only` 给出。
- NMK（N:M:K 调度，v2）：设计定稿见 `docs/nmk-v2.md`（§11 为实施中补定的规则），现行协议见 `docs/nmk-workflow.md`，多仓库见 `docs/nmk-multirepo-design.md`。每个工作区一份台账（`nmk_ledger`，`<store 目录>/nmk/<工作区哈希>/ledger.json`：NS、主对话 / N / M、N–M 绑定、文档归属、变更、K 声明、待确认、信件、谁负责联合验收；做完的变更和问题移到旁边的 `done/`），只由 `workspace/nmk/` 的运行时在 drain 里改、交给 store writer 写盘。gsdv 起的进程只有每个 NS 的主对话、N 和 M；K 是 M 的 subagent，gsdv 只记 M 的声明（`declare`）。只有 M 有信箱：给 M、K 的每条 `gsdv nmk` 回复末尾带「未读 N 条」，M 空闲且有未读时 gsdv 发一句固定的「看看 inbox」（同一时刻最多一条）。文档变更（spec 命令或直接提交）由 gsdv 按归属交给 M；每个变更一个 worktree 和分支 `nmk/<ns>/<change>`；K 交的测试（`verify run --machine`、`result --run`）由 gsdv 排队、占测试机、跑、还，结果来信（`docs/nmk-workflow.md`「测试机排队」：队列在台账里，测试在不随 gsdv 结束的进程里跑），跑过后由 M 读代码验收，按（仓库, 目标分支）车道的合入由 gsdv 做；用户的待确认只在该 NS 的主对话里处理；主对话和 N 要用户定的在自己的对话里问，不进待确认。每份文档（仓库、project、task、step）有自己的 N，用户在 N 标签点开时创建；一份文档属于哪个 NS 只看 `Ledger::ns_of`；能不能开工只看 `Ledger::active`（默认未激活，用户说开始做才激活）。各角色的规则是 `assets/nmk-rules/`（`gsdv nmk rules`）。
- UI 线程不等子进程、PTY reader 或外层终端：TUI 的帧由 `crates/gsdv-tui/src/workspace/tui/frame_writer.rs` 写出；替用户跑的命令经 `crates/gsdv-core/src/own_session.rs` 放进自己的会话。卡住超过 5 秒时 `crates/gsdv-core/src/stall.rs` 把所有线程的栈写到 `~/.gsdv/stalls/`（心跳在 `uiloop::Pulse`）。
- UI 事件循环、store writer、terminal PTY drain 的约束见 `docs/gui-event-architecture.md`。

New UI work should follow the design assets in `docs/design/`: white/light surface system, `#2563EB` primary, shallow borders, 8px spacing rhythm, and dense-but-calm desktop layout.

## Project Structure

- `src/bin/gsdv-gui.rs`: desktop and CLI entrypoint.
- `crates/gsdv-tui/`: terminal frontend library, run as `gsdv tui` (`make run-tui`).
- `crates/gsdv-core/`: shared workspace services, NMK, Git CLI, PTY and workflow.
- `crates/gsdv-core/src/codex_extras.rs`: the switches in Settings for what Codex brings along (plugins, built-in skills, whether the model gets the skill descriptions); kept only in Codex's own `config.toml`, edited key by key.
- `crates/gsdv-core/src/nmk_ledger/`: the NMK v2 ledger of a workspace (NS, agents, bindings, document owners, changes, K declarations, questions, mail, the jobs for the test machines); pure methods, one writer module per field.
- `crates/gsdv-core/src/nmk_cli/`: the `gsdv nmk` command set and its parser; the running gsdv handles each role's commands in `crates/gsdv-core/src/workspace/nmk/cmd/`.
- `crates/gsdv-core/src/workspace/nmk/`: the NMK runtime: agent processes and their lifecycle, the inbox nudge, document change routing, per-change worktrees, the queue for the test machines (`queue.rs`, `queue/`), runs of the delivered tests, review and merge lanes.
- `crates/gsdv-core/src/verify/`: tests gsdv can run again for an NMK delivery: one interface (`verify-list` / `verify-run` / `verify-show` make targets, one JSON object per line, and optionally `verify-prepare`, which builds before a machine is taken and may narrow down the machines: `build.rs`; what a test needs is said by the K that hands it in, `verify-list` only looks names up) with two makers, the workspace's own Makefile (`own.rs`) or gsdv's (`scripts.rs`: scripts of the repository's `tests/e2e/`, or a command); `leases.rs` takes and gives back a test machine, `scene.rs` / `runner.rs` run a queued job in a process of its own that outlives gsdv, `cli.rs` is `gsdv verify`, `client.rs` its part that asks the running gsdv. The interface is described in `docs/nmk-workflow.md` (测试环境).
- `crates/gsdv-core/src/nmk_machines.rs`: the tab 「机器」 of the NMK view: reads the output of a workspace's `lease-list`, and its rows for both front ends; `workspace/nmk/machines.rs` runs it about each second while the tab shows.
- `crates/gsdv-core/src/nmk_overview/`: the overview page's front-end-neutral model (rows, bars, next steps, zoom and pan, words), its past in `nmk_history.rs` from the journal's `phase` rows.
- `assets/nmk-rules/`: NMK role rules (`common.md` shared by all roles, `c.md`, `n.md`, `m.md`, `k.md`), compiled into gsdv and printed by `gsdv nmk rules`; not a skill. NMK docs: `docs/nmk-v2.md` (design), `docs/nmk-workflow.md` (protocol reference), `docs/nmk-multirepo-design.md` (multi-repository).
- `crates/gsdv-gui/src/workspace/app.rs`: app shell, workspace rail, outline, routes, dialogs, editor, preview, terminal surfaces.
- `crates/gsdv-core/src/data.rs`: initial workspace data, store persistence, outline loading.
- `crates/gsdv-gui/src/workspace/terminal_host.rs`: direct `alacritty_terminal` terminal host and renderer.
- `crates/termframe/`: reusable high-performance TUI crate (session, line diff renderer, input encoding, embedded terminal, widgets incl. pane-grid cell layout, Markdown terminal renderer, images). gsdv's TUI renders through it; see `crates/termframe/README.md` and `docs/tui-crate-design.md`. Its `tests/perf_gates.rs` are performance acceptance tests and must keep passing.
- `crates/markdoc/`: front-end-neutral Markdown rules shared by GUI and TUI: `parse::events` (the single parse entry: pulldown-cmark options plus the `$` math rule), fenced block ids (`fence`), event fixes (`events`), references gsdv opens itself (`refs`: `docs/x.md`, `panel:<uuid>`), report layout fenced divs (`layout`), ```` ```tikz ```` picture blocks (`tikz`), ```` ```typst ```` blocks (`typst`), ```` ```svg ```` drawing boards (`svg`).
- `crates/svgboard/`: the drawing board: SVG source → `Scene` (layers by `id`, hints, links, notes), `diff` / `play` between two versions, layer rasters, `to_svg` for the web page. Its README is the baseline of what both front ends draw.
- `crates/panegrid/`: front-end-neutral pane grid model (`GridRow`/`GridColumn` traits, `PaneGrid`, focus, weights, collapse, drag); termframe lays it out into cells.
- `crates/gsdv-typst/`: the `gsdv-typst` sidecar executable (Typst compiler + typst-render + embedded fonts) that gsdv starts on demand for ```` ```typst ```` blocks; a workspace member but not a default member, so plain builds never compile Typst. Build it with `cargo build --profile release-fast --manifest-path crates/gsdv-typst/Cargo.toml --bin gsdv-typst`; the Typst kittests build it themselves (or use `GSDV_TYPST_BIN`). `crates/typst-protocol/` (std only) holds the stdin/stdout protocol both sides use.
- `crates/termchart/`: terminal chart library porting AntV G2 v5 grammar of graphics (spec → prepare → layout → render to a cell `Raster`); optional `termframe` adapter. G2-compatible JSON specs; see `crates/termchart/README.md`, `docs/termchart-design.md`, `crates/termchart/docs/`. Perf gates: `cargo test -p termchart --release --test perf_gates`; G2 example acceptance: `crates/termchart/tools/g2-examples` + `examples/gallery.rs`.
- `crates/uiloop/`: UI-agnostic single-threaded state event loop (event budget, coalesced render requests, internal `max_frame_rate`, timers); std-only. Both the egui GUI (`EguiFrames::logic`/`begin_ui`/`end_ui`) and the TUI (`Runtime::run`) consume the single `AppEvent` queue through it; egui timing regression tests live in `crates/gsdv-gui/src/workspace/event_loop_test.rs`. Benchmarks for crossterm and egui scenarios: `cargo bench -p uiloop`.
- `crates/gsdv-gui/src/workspace/theme.rs`: egui style and design tokens.
- `docs/`: UI and design notes.

## Build, Test, and Run

Use Cargo from the repository root:

```sh
cargo check
cargo test
cargo fmt
cargo run --bin gsdv
```

When running the app to verify a change (tests, demos, worktrees), set `GSDV_STORE_PATH` to a temporary store. That isolates the run: gsdv then skips installing global hooks/skills, which otherwise point `~/.gsdv/hooks/*` at the running binary and break every agent session once that binary is deleted.

`cargo check` verifies compilation. `cargo test` runs unit tests, including workspace and navigation tests. `cargo fmt` applies Rust formatting.

### Build profiles: which one to use

| Need | Command | Output |
|---|---|---|
| Compile check, unit tests while iterating | `cargo check` / `cargo test -p <crate>` (dev/test profile) | — |
| A runnable binary for daily verification (E2E, screenshots, manual runs) | `cargo build --profile release-fast --bin gsdv` | `target/release-fast/gsdv` |
| Publishing, `make build` / `make run`, perf gates | `cargo build --release --bin gsdv`, `cargo test -p <crate> --release --test perf_gates` | `target/release/gsdv` |

- `release-fast` keeps release optimizations but builds workspace crates incrementally in 256 codegen units (dependencies keep release's settings). After a one-line edit in gsdv-core it rebuilds the binary in about a minute; `release` takes about 6 minutes. Its code can run slightly slower than `release`, so perf gates and performance numbers always use `--release`.
- E2E scripts (`tests/e2e/third_party/*.sh`) find their binary by themselves when you pass none: `tests/e2e/fixtures/gsdv_binary.sh` returns a `release-fast` build of the exact working tree from a shared cache (`~/.cache/gsdv-work/e2e-bin`, keyed by source content), and builds it only on a cache miss. Pass a path or set `GSDV_E2E_BINARY` to test another binary, and `GSDV_E2E_PROFILE=release` for a release build. Do not run the script while holding the global cargo slot lock, because it takes that lock itself to build.
- Every profile has its own directory under `target/`, so switching between profiles does not invalidate the others' caches.

## Writing Charts

Markdown files may contain ```` ```chart ```` blocks (one G2 v5 JSON spec each) that gsdv renders as live charts. Before writing one, read `docs/chart-authoring.md` (patterns, expression language, sizes, common mistakes); the spec's JSON Schema is `crates/termchart/schema/spec.schema.json`. Check every block before committing:

```sh
cargo run -q -p termchart --example validate -- --strict path/to/file.md --render   # in this repo (schema + render)
~/.gsdv/hooks/chart-check --strict path/to/file.md --render                          # any repo, installed by gsdv
```

gsdv also installs the guide as the `gsdv-chart` skill (`assets/skills/gsdv-chart/`) for Claude Code and Codex. When changing termchart's spec surface (marks, transforms, options), update the schema, the `termchart::check` name tables and the guide together; `cargo test -p termchart --test schema --test authoring_guide` keeps them in sync.

## codex rust code

if need clone it to /tmp/codex-rs

## Coding Style

Use idiomatic Rust and `rustfmt`. Prefer explicit state structs and small helper modules. Keep UI state transitions centralized in `App` or the relevant route. Avoid hidden file state for UI behavior unless it is unavoidable.

Do not reintroduce tmux, tmux panes, tmux key bindings, pane titles, Ratatui, `portable-pty`, `vt100`, `tui-term`, or `tui-textarea`. Interactive processes should use `GuiTerminalHost`.

## Testing Guidelines

Add focused tests near the code they cover. Use names that describe behavior, for example:

- `workspace_name_uses_last_two_path_segments`
- `preview_mouse_wheel_scrolls_markdown_panel`

Use egui-friendly state/unit tests for UI logic.

End-to-end checks by frontend:

- GUI: egui_kittest tests in `crates/gsdv-gui/tests/*_kittest.rs` run the whole app headless (`gsdv_gui::new_app` in a `Harness`). `tests/common/mod.rs` gives each test an isolated sandbox (HOME, `GSDV_STORE_PATH`, TMPDIR, stub agents on PATH) and finds controls by AccessKit label or by painted text; render through wgpu only when pixels are the subject. One `#[test]` per file, because the sandbox sets process environment variables. Run with `cargo test -p gsdv-gui --test <name>`.
- TUI: tmux E2E scripts `tests/e2e/third_party/tui_*.sh`.
- GUI checks that need a real window and OS mechanism (system clipboard, input method, display scale) live in `tests/e2e/system/`; they are not part of regular runs. Test the UI side of such features with kittest and keep only the OS step there.

## Workflow Notes

When changing shortcuts, routing, dialogs, terminal input, or scrolling, add a regression test when practical.

Never call `Response::request_focus()` every frame to keep focus; use `uiloop::egui::keep_focus`. Since egui 0.37 each focus request interrupts IME composition, so per-frame requests make Chinese pinyin input commit only a space. These areas are easy to break because the app combines egui layout, terminal embedding, and mouse input.

For visible UI changes, include screenshots or a short terminal recording in PRs when practical. Summaries should mention behavior changes, tests run, and any known limitations.
