# 通用 TUI crate 设计草案

状态：已实施（2026-11-21）。代码见 `crates/termframe/`，性能关卡见 `crates/termframe/tests/perf_gates.rs`。与草案的差异：`PaneGrid` 与 `Menu` 采用"自带数据"的 trait 设计（`GridRow`/`GridColumn`、`MenuEntry`），应用无需转换数据、持久化格式不变；能力检测默认开启（100ms 超时，可关闭）。之后（bf9599e0）pane 网格的数据模型和操作拆成独立 crate `crates/panegrid/`（`GridRow`/`GridColumn`/`GridPos`/`PaneGrid`，可选 `serde`），`termframe::widgets::grid` 只保留按格子的布局计算；Markdown 解析选项、围栏与版面拆到 `crates/markdoc/`。调研依据见 `docs/tui-crate-research.md`。
crate 名称：`termframe`（crates.io 可用）。

## 1. 目标与边界

**目标**：给任何基于 crossterm 的 Rust TUI 提供"写一次就不用再管"的底层能力，包括终端会话、高效差量输出、绘制原语、限帧、交互组件和嵌入子终端。gsdv 是第一个使用者，不是唯一的使用者。

**硬性约束**
- crate 里不能出现 gsdv 的任何概念：workspace、Agent、主题、`AppEvent`、hook、remote web 都不能有。
- 不接管应用的主循环。crate 是**库，不是框架**：应用自己写循环，crate 提供可组合的部件。
- 后台线程不直接修改应用状态，只通过 channel 或回调交出事件（符合 gsdv 的 `AppEvent` 规则，对其他项目也是好习惯）。
- 不引入 Ratatui、tmux、`portable-pty`、`vt100`、`tui-term`（沿用 gsdv 的约束）。
- 许可证 MIT OR Apache-2.0（`alacritty_terminal` 是 Apache-2.0，兼容）。

**不做（v1）**
- 真正的像素图片协议（kitty、Sixel、iTerm2）：只做半块字符画，以及能力检测的接口。原因见调研：用户常用的 mosh 不支持，经过 tmux 需要额外配置。
- 左右边距（`DECSLRM`）单 pane 滚动：在 tmux 里无法使用。
- Windows 传统控制台 conhost 的兼容。

## 1.1 性能原则（硬性要求，任何 API 设计都不能违反）

termframe 的首要目标是**高性能**，明确**不走 ratatui 的模型**。ratatui 的开销来源：每帧所有组件重画进完整缓冲区；缓冲区是 宽×高 个独立 `Cell`；逐格比较 O(宽×高)；没有滚动区域和 ECH；嵌入终端要先转成 Cell 再转回 ANSI。

1. **以行为单位，不以格子为单位**：行 = 底图 + 带缓存宽度的 ANSI overlay；行比较是 `memcmp`，开销与变化的字节数成正比，与屏幕大小无关。
2. **保留模式，不每帧重建**：组件带版本号，状态不变就复用上一帧生成的行，不重新格式化；行内容用 `Arc<str>` 共享；嵌入终端编码好的行零拷贝放进帧。
3. **稳态零分配**：帧缓冲、输出缓冲、差量计划都复用内存；稳态下每帧不产生新的堆分配（用计数分配器测试验证）。
4. **带类型的样式 API 零额外开销**：`Style` 插入时直接编码成 ANSI，不按格子存样式对象。
5. **输出端用足终端能力**：滚动区域、ECH、按重叠关系重画 overlay、同步输出、一帧一次 `write`。
6. **生产端只做必要工作**：按 damage 增量更新；滚动引起的整屏 damage 用按行哈希的编码缓存复用；只在帧到期时拉取。
7. **性能即验收标准**：
   - 基准测试设上限（每帧耗时、字节数、分配次数），超过即测试失败；
   - 每个迁移步骤都用 tmux A/B 脚本对比 gsdv：CPU 和输出字节不得比迁移前差，画面逐格一致；
   - `present()` 返回 `FrameStats`，供应用持续监控。

## 2. crate 结构

建议 v1 做成**单个 crate，用 feature 隔离重依赖**，以后有需要再拆分成多个 crate：

```text
crates/termframe/
  src/
    lib.rs
    caps.rs          能力检测与覆盖（环境变量 + 查询，DA1 哨兵 + 超时）
    session.rs       终端会话：raw mode、alt screen、鼠标、键盘增强、panic 时恢复、信号处理
    frame.rs         Frame / Line / Overlay，带类型的 Style，原始 ANSI 逃生口
    diff.rs          差量编码：行比较、overlay 重叠重画、滚动区域、ECH、同步输出
    text.rs          显示宽度、裁剪、ANSI 宽度、SGR 解析工具
    geom.rs          Rect、weighted_lengths、布局切分
    pacing.rs        FramePacer（限帧、轮询超时）
    input/           按键→PTY 字节（xterm 传统编码 + kitty 协议）、鼠标转发、粘贴、OSC 52
    widgets/         [feature = "widgets"] grid（格子布局；模型在 panegrid crate）、HitMap、Menu、Form、Confirm、TextInput、TextArea、Splitter、NativeSelection、LayerStack
    markdown/        [feature = "markdown"] Markdown → 带样式的行（pulldown-cmark）
    image/           [feature = "image"] 半块字符图片
    term/            [feature = "term"] 嵌入子终端（alacritty_terminal）
  examples/          hello、menu_form、embedded_shell、markdown_view
  benches/           编码与差量基准
```

依赖：核心只依赖 `crossterm`、`unicode-width`、`xxhash-rust`；`term` 额外依赖 `alacritty_terminal`；`markdown` 依赖 `pulldown-cmark`。

## 3. 核心 API 草图

```rust
// 会话：进入时检测能力，Drop / panic / SIGTERM 时恢复终端
let mut session = Session::builder()
    .mouse(true)
    .keyboard_enhancement(true)
    .detect_capabilities(Duration::from_millis(100))
    .enter()?;
let caps = session.capabilities();          // 可由应用覆盖

// 帧：调用方不需要手写 ANSI
let mut frame = Frame::new(session.size());
frame.text(x, y, "Settings", Style::new().fg(Rgb(230, 237, 243)).bg(Rgb(24, 33, 43)).bold());
frame.fill(rect, ' ', style);
frame.draw_box(rect, "Title", border_style);
frame.raw_ansi(x, y, encoded_row);          // 嵌入终端的逃生口

// 输出：差量 + 滚动区域 + 同步输出，选项由能力决定
let stats: FrameStats = session.present(&frame)?;   // bytes, build_time, write_time

// 限帧
let mut pacer = FramePacer::new(fps);
let timeout = pacer.poll_timeout(dirty);
if pacer.frame_due() { /* 拉取子终端更新、绘制 */ }
```

关键设计：
- **Overlay 在插入时就计算并缓存宽度**（`Overlay { x, width, ansi }`）。这直接消除 `ansi_display_width` 热点（ratatui 用同样的办法让 diff 快了 55%）。
- `DiffOptions { scroll_regions, erase_chars, synchronized }` 由 `Capabilities` 推导，应用可以覆盖。同步输出**只在检测到支持时才开启**（gsdv 现在是无条件发送）。
- 退出、panic、SIGINT/SIGTERM、resize 时都保证发送同步输出的结束序列。

## 4. 嵌入子终端（feature `term`）

两层 API，兼顾"新项目一行代码嵌入 shell"和"gsdv 已有自己的 PTY 宿主"：

```rust
// 高层：crate 负责 PTY 启动、读取循环、事件
let term = EmbeddedTerminal::spawn(Command::new("zsh"), size, palette, event_tx)?;
term.update(&mut view_state);               // 基于 damage 的增量行（带编码行缓存）
frame.embed(rect, &term.view());
term.send_key(key_event)?;                  // 按子程序请求的模式编码（DECCKM、kitty 标志）
term.send_mouse(mouse_event, rect)?;        // 按子程序请求的鼠标模式编码
term.paste(text)?;                          // 遵守 bracketed paste

// 低层：应用自带 PTY，crate 只负责渲染
let view = TermRenderer::new(term_arc /* Arc<FairMutex<Term<_>>> */, palette);
```

- **自己拥有 PTY 读取循环**，不使用 alacritty 的 `EventLoop`。这样以后可以在字节进入解析器之前截获图形序列，也能精确控制线程和背压。
- 事件（标题、响铃、退出、OSC 52 剪贴板、工作目录）通过 channel 交给应用，crate 不直接调用应用代码。
- 配色通过 `trait Palette { fn resolve(&self, Color, Flags) -> Rgb }` 注入；gsdv 的主题和 Codex 附件 Cyan 的特例都留在 gsdv 里实现。
- 生产端编码行缓存：alacritty 一滚动就报告整屏 damage，所以按行内容哈希复用已编码的行。
- 鼠标悬停加下划线（`underline_ansi_columns`）作为通用工具；路径和 URL 识别的规则留在应用里。

## 5. 交互组件（feature `widgets`）

全部对应用的动作类型做成泛型，组件只负责状态、绘制和输入路由，不知道业务含义：

| 组件 | 来源 | 泛型化 |
|---|---|---|
| `HitMap<A>` | `HitRegion` / `HitAction` | 动作类型 `A` 由应用定义 |
| `Menu<A>` | `ContextMenu` / `MenuItem` | 支持二级菜单、分隔线、滚动；叶子节点返回 `A` |
| `Form<S>` | `FormDialog` / `FormField` | 文本框、单选；提交时返回 `S` 和各字段的值 |
| `Confirm<A>` | `TuiLayer::Confirm` | 确认后返回 `A` |
| `TextInput` / `TextArea` | `MarkdownWorkbench` 的编辑部分 | 光标、按显示列移动、横向滚动、宽字符 |
| `Splitter<T>` | `SplitterRegion` / `SplitterDrag` | 拖拽目标 `T` 由应用定义 |
| `NativeSelection` | `NativeSelectionState` | 按住 Shift 时暂停输出，方便原生选择文字 |
| `LayerStack<L>` | `TuiLayer` | 模态层的输入优先级和绘制顺序 |

组件的配色统一通过 `Theme` 结构体传入，不写死颜色。

### 5.1 Pane 网格布局 `PaneGrid<T>`

> 现状：数据模型和操作在独立 crate `crates/panegrid/`（前端无关，GUI 与 TUI 共用），`termframe` 的 `widgets` feature 依赖它并只提供 `widgets::grid` 的格子布局。下文是最初的设计草案。

来源：gsdv 的 Agent 布局（`AgentRowViewData` / `AgentColumnViewData`、`compute_pane_layout`、`app_workspace.rs` 里的增删、折叠、平均分配操作，以及分隔条拖拽和折叠恢复条）。**不是** ratatui 那种按约束切分区域的 Layout，而是用户可以操作的行列 pane 网格。

**数据模型（纯数据，不涉及渲染，GUI 和 TUI 都能用）**

```rust
pub struct PaneGrid<T> { pub rows: Vec<GridRow<T>>, pub focus: Option<GridPos> }
pub struct GridRow<T>  { pub columns: Vec<GridColumn<T>>, pub height_weight: f32, pub collapsed: bool }
pub struct GridColumn<T> { pub id: String, pub tabs: Vec<T>, pub active: usize, pub width_weight: f32, pub collapsed: bool }
```

`T` 是 pane 里装的内容标识，由应用定义（gsdv 里是 Agent slot）。

**操作**（全部是纯函数式的状态变换，并维护焦点的合法性）
- 增删：`add_row_after`、`add_column_after`、`remove_row`、`remove_column`（删除后焦点移到相邻的 pane）
- 折叠：`set_row_collapsed`、`set_column_collapsed`、`collapse_other_rows`、`collapse_other_columns`
- 权重：`equalize_rows`、`equalize_columns`、`drag_splitter(target, delta, min_size)`
- tab：`add_tab`、`remove_tab`、`select_tab`、`move_tab`
- 焦点：`focus_move(Direction)`，跳过折叠的行和列
- 聚焦模式：`zoom(pos)`，只显示一个 pane

**布局计算**（按格子，给 TUI 用）

```rust
let layout = grid.layout(rect, GridMetrics { splitter: 1, collapsed_row: 1, collapsed_column: 3, header: 1 });
layout.panes      // Vec<PaneRect { pos, rect, body_rect, column_id }>
layout.splitters  // Vec<SplitterRegion { rect, target }>，直接交给 Splitter 组件
layout.restore    // Vec<RestoreStrip { rect, target }>，折叠后的恢复条
```

可选 feature `serde`（在 `panegrid` crate 上；`termframe` 的 `serde` feature 只是转发）：模型支持序列化。gsdv 的 store 已经持久化了现有字段名（`columns`、`height_weight`、`collapsed`、`id`、`tabs`、`active_slot`、`width_weight`），迁移时必须保证**旧 store 能原样读入**：要么 crate 的字段名用相同的 serde 名称（加 alias），要么 gsdv 保留自己的持久化类型并和 crate 模型互相转换。实施时用现有 store 样本做往返测试来确认。

## 6. Markdown 与图片

- `markdown`：pulldown-cmark → 带样式的行（标题、列表、引用、代码块、分隔线），配色由调用方提供。来源：`workflow.rs` 和 `markdown.rs` 里的渲染部分。
- `image`：半块字符（`▀`）画图，透明像素按背景色合成。来源：`draw_decoded_image`。
- 能力检测里先预留图形协议的字段，v1 不实现像素协议。

## 7. 测试策略

- 迁移现有的 17 个测试和 2 个基准测试。crate 的测试可以独立运行，不受 gsdv 那 5 个编译不过的旧测试模块影响。
- **以终端模拟器作为裁判**：把 `present()` 输出的字节喂给一个 alacritty `Term`，比较模拟器里的网格和期望画面是否逐格一致。这能通用地验证差量、滚动区域、ECH、overlay 层叠都正确，不依赖对具体字节的断言。
- 宽字符专项测试：参照 ratatui #2587 和 #2804，覆盖宽字符被窄字符替换、ECH 擦除宽字符尾格等场景。
- gsdv 集成验证：复用 `/tmp/gsdv-bench` 的 tmux A/B 脚本、逐格比对和交互剧本，迁移前后画面必须逐格一致。

## 8. 实施顺序（全部属于 v1，按依赖顺序推进）

1. 先提交当前未提交的优化（TUI 渲染、GUI 绘制、调研文档），和迁移的 diff 分开。
2. 仓库改为 Cargo workspace，新建 `crates/termframe`，搬入 `geom`、`text`、`frame`、`diff`、`pacing`、`session`、`caps`；gsdv 改为调用 crate。A/B 验证画面一致。
3. 搬入 `input`（先保持现有按键行为），再补全 xterm 传统编码和 kitty 协议，单独提交。
4. 搬入 `term`：先做低层 `TermRenderer` 让 gsdv 使用，再做高层 `EmbeddedTerminal` 和示例。
5. 搬入 `widgets`（包括 `PaneGrid`）、`markdown`、`image`，gsdv 改为通过泛型使用；`PaneGrid` 需要通过 store 往返测试。
6. 文档、示例、基准测试收尾。

## 9. 已确认的决定

- crate 名称：`termframe`。
- 结构：单个 crate，重依赖用 feature 隔离。
- 文档注释：中文，与 gsdv 一致。
- 实施前先分别提交当前的优化和文档。
- 布局体系（`PaneGrid`）纳入 v1。

## 10. 待定问题

1. 能力检测在 `Session::enter` 时默认开启，还是由应用显式调用？检测最多会增加约 100 ms 的启动时间。（建议默认开启，可以关闭。）
