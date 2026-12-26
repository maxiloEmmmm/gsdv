# termframe

高性能 crossterm TUI 渲染工具集。**库，不是框架**：不接管主循环，只提供可组合的部件。

## 为什么不是 ratatui 的模型

| | ratatui | termframe |
|---|---|---|
| 帧缓冲 | 宽×高 个 `Cell` | 每行 = 底图 + 带缓存宽度的 ANSI overlay |
| 比较 | 逐格 O(宽×高) | 逐行 `memcmp`，与变化字节数成正比 |
| 重建 | 每帧所有组件重画 | 内存跨帧复用；行内容 `Arc<str>` 零拷贝 |
| 输出 | 逐格写出 | 滚动区域（DECSTBM+SU/SD）、ECH、按重叠关系重画、同步输出、一帧一次写出 |
| 嵌入终端 | 先转 Cell 再转 ANSI | grid 直接编码成 ANSI 行，damage 增量 + 行哈希复用 |

性能是验收标准：`tests/perf_gates.rs` 固化了"稳态零分配"、输出字节上限与耗时上限。

## 模块与 feature

| 模块 | feature | 内容 |
|---|---|---|
| `session` / `caps` | 默认 | raw mode、alt screen、鼠标、kitty 键盘、panic 时恢复；DECRQM/kitty/DA1 能力检测 |
| `frame` / `diff` | 默认 | 帧模型与差量渲染器 `Renderer` |
| `style` / `text` / `geom` / `pacing` | 默认 | 带类型样式、显示宽度、`Rect`、`FramePacer` |
| `input` | 默认 | 按子程序模式编码按键（xterm/DECCKM/kitty）、鼠标、粘贴、OSC 52 |
| `widgets` | `widgets`（默认开） | 网格格子布局 `grid::layout`（行列模型、焦点与权重操作在 `panegrid` crate）、`Menu`、`Form`、`Confirm`、`TextArea`、`HitRegion`、`NativeSelection`、`SplitterDrag`、`LayerStack` |
| `term` | `term` | alacritty grid → ANSI 行（`TermView`/`TermFrame`），`Palette` 注入配色 |
| `embed` | `term`（Unix） | `EmbeddedTerminal`：启动 PTY、读取线程、查询回复、事件回调 |
| `markdown` | `markdown` | Markdown → 带类型的行，`MarkdownCache`；解析选项、围栏块标识、事件修正与报告布局在 `markdoc` crate |
| `table` | `markdown` | 表格列宽分配与单元格折行（窄列保持原宽，长列折成多行，不截断） |
| `image` | `image` | 半块字符图片；kitty / iTerm2 / Sixel 图片协议编码、PNG 编码、按环境与能力选协议 |

## 最小示例

```rust
use termframe::{Frame, FramePacer, Rect, Rgb, Session, Style};

let mut session = Session::enter()?;          // 能力检测默认开启（约 100ms 超时）
let mut frame = Frame::default();
let mut pacer = FramePacer::new(60);
loop {
    if pacer.frame_due() {
        frame.reset(session.size());          // 复用上一帧内存
        frame.draw_box(Rect::new(0, 0, 40, 5), "hello", Style::new().fg(Rgb(120, 160, 230)));
        frame.text(2, 2, "你好 termframe", Style::new().bold());
        session.present(&mut frame, None)?;   // 差量 + 同步输出
        pacer.mark_presented();
    }
    if crossterm::event::poll(pacer.poll_timeout(false))? {
        if let crossterm::event::Event::Key(_) = crossterm::event::read()? { break; }
    }
}
```

更多：`examples/hello.rs`、`examples/embedded_shell.rs`（`--features term`）。

## 测试

```sh
cargo test -p termframe --all-features              # 单元测试 + 模拟器裁判测试
cargo test -p termframe --release --all-features    # 额外运行耗时关卡
cargo test -p termframe --release --all-features -- --ignored --nocapture   # 基准
```

模拟器裁判：差量输出喂给 alacritty 模拟器的累积结果，必须与每帧全量重画逐格一致（随机场景数百帧）。

## 许可证

MIT OR Apache-2.0
