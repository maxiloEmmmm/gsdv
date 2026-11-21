# 通用 TUI crate 调研记录

日期：2026-11-21。目的：为从 gsdv 抽出的通用 TUI crate（终端会话、帧差量、绘制、交互组件、嵌入终端、图片）做设计前调研。

标注约定：**[已核实]** 来自源码或本机实测；**[来源]** 来自公开资料（见链接）；**[未完全核实]** 仅来自搜索摘要或推断。

## 1. 本机运行环境（实测）

| 项 | 结果 |
|---|---|
| tmux | 3.8，编译时开启 sixel；`allow-passthrough off`；`set-clipboard external` **[已核实]** |
| tmux 识别的客户端特性 | `bpaste,ccolour,clipboard,cstyle,focus,margins,rectfill,sixel,sync,title` **[已核实]** |
| 连接方式 | 两个 tmux 客户端：一个经 **mosh-server 1.4.0**，一个经 **SSH** **[已核实]** |
| 客户端设备上的终端 | 未知（在服务器侧无法查到） |

含义：
- 对 gsdv 进程来说，"宿主终端"是 tmux。tmux 解析我们的输出，再用自己的差量算法输出给客户端。我们减少字节，首先减少的是 tmux 的解析开销；发送滚动指令很可能让 tmux 对外层终端也发滚动指令（pane 占满全宽时），从而减少网络流量 **[未完全核实，推断]**。
- mosh 自己运行一个终端模拟器，只同步屏幕状态。1.4.0 增加了 truecolor 和 OSC 52 复制；发行说明没有提到 sixel 或 kitty 图形协议，它不认识的序列应当不会到达客户端终端 **[来源 + 推断]**。

## 2. 同类库的帧缓冲与差量

**ratatui** **[来源]**
- 双缓冲、按 cell 比较，输出变化的 cell。`BufferDiff` 的大部分代码在处理宽字符。
- `.width()` 是 diff 的热点：在 cell 里缓存宽度后，200×50 的 diff 从 120 µs 降到 55 µs（PR #1339）。这和我们 `ansi_display_width` 是热点的发现一致。
- 宽字符相关的 bug：被覆盖的宽字符尾格样式残留（#2587）；窄字符替换宽字符后，后一列被错误跳过（#2804）。**教训：我们的 overlay 宽度判断和 ECH 擦除，在"宽字符被替换"的场景下必须有专门的测试。**
- 另一个项目实测：直接比较整行切片，比逐 cell 迭代更快（SuperLightTUI #486）。我们按行比较的思路是对的。

**termwiz（wezterm）** **[来源]**
- `Surface` 加 `Change` 日志，可以计算并应用差量；`Capabilities` 支持能力探测，也支持由应用覆盖。
- 渲染器维护当前和待定的属性，只输出属性差量，和我们的 SGR 差量编码思路相同。
- 对不支持 BCE 的终端，彩色背景的擦除有限制（PR #8124）。**教训：我们的 ECH 和彩色 EL 需要一个能力开关。**
- 没有内置"把 PTY 字节转成 Surface"的功能，需要另配终端模拟器（Discussion #5217）。

## 3. 终端能力兼容性

| 能力 | 结论 |
|---|---|
| DECSTBM + SU/SD 滚动区域 | 通用支持；tmux 会模拟 **[来源]** |
| DECSLRM 左右边距（只滚动一个 pane） | **应用在 tmux 内无法使用**：tmux 会回答"不认识该模式"。tmux 自己往外层终端输出时会用（`margins` 特性）。所以并排 pane 只能整行滚动 **[来源]** |
| 同步输出（mode 2026） | tmux 3.7 以后支持应用发出的 2026（3.8 修复了相关重绘问题）；用 DECRQM 查询 `CSI ? 2026 $ p` **[来源，版本号未完全核实]** |
| 能力检测 | DECRQM / kitty 查询后面紧跟 DA1 作为哨兵，加约 100 ms 超时；超时后迟到的回复会残留在输入流里，需要过滤 **[来源]** |
| 同步输出的安全规则 | 不支持或未知的终端不要发；begin 和 end 必须成对；退出、崩溃、SIGINT/SIGTERM、resize 时都要发 end **[来源]**。**gsdv 现在每帧都无条件发送，crate 要改成按检测结果决定。** |

## 4. 嵌入子终端

**alacritty_terminal 0.25.1** **[已核实：本机源码]**
- 许可证 Apache-2.0，可以用在 MIT/Apache 双许可证的 crate 里。
- **每次滚动都会标记整屏 damage**：`scroll_up_relative` 和 `scroll_down_relative` 末尾都调用 `mark_fully_damaged()`，全文共 13 处调用。所以连续输出时只能整屏重新编码，crate 应该在生产端按行内容缓存已编码的行。
- **不解析任何图形协议**（没有 sixel 或 kitty graphics），未处理的 DCS/APC 会被丢弃。要让子程序显示图片，必须在字节进入解析器之前截获图形序列，并记录当时的光标位置。**所以 crate 应该自己拥有 PTY 的读取循环，不使用 alacritty 自带的 `EventLoop`。**
- 会记录子程序开启了哪些 kitty 键盘协议标志，但**不负责编码按键**，编码器要自己写（crystal 项目 PR #19 就是自己实现了 5 个标志位）**[来源]**。

**按键编码参考** **[来源]**
- Zed 的 `crates/terminal/src/mappings/keys.rs`：传统编码表（例如 F1 = `\x1bOP`、F20 = `\x1b[34~`），按修饰键区分。Zed 的嵌入终端至今不支持 kitty 键盘协议（Discussion #29756）。
- kitty 协议格式：`CSI keycode ; modifiers u`，modifiers 是位掩码加 1（Shift 1、Alt 2、Ctrl 4、Super 8 等）。

**替代模拟器：libghostty-vt** **[来源]**
- 2026 年 11 月发布 1.0，第一个提供稳定 C ABI 的版本；Rust 绑定是社区维护的（`libghostty-vt`、`ghostty-vt-rs` 等），类型是 `!Send`，需要 Zig 构建或使用预编译库。
- 提供 `KeyEncoder` 等组件。是否包含图形协议的解析没有核实 **[未完全核实]**。
- 建议：crate 定义一个模拟器 trait，第一个实现用 alacritty，后续可以接 libghostty-vt。

## 5. 图片与类 GUI 特性

| 协议 | 机制 | 经过 tmux | 经过 mosh |
|---|---|---|---|
| Kitty graphics | 先上传图片并分配 id，之后可以放置、叠层、删除 | 需要 `allow-passthrough on`（tmux 3.3+）加 **Unicode 占位符模式**（图片由 U+10EEEE 文本格子组成，图片 id 编码在前景色里，所以 tmux 会像普通文字一样裁剪、滚动、重绘它）；外层终端必须支持占位符（kitty、Ghostty）**[来源]** | 不支持 **[推断]** |
| Sixel | 像素条带编码 | tmux 3.4+ 编译时开启 sixel 后，由 tmux 存储并重绘；外层需要支持 sixel（foot、Konsole、WezTerm 等）。注意：开启 sixel 编译的 tmux 即使外层不支持也会选择 sixel，结果显示 "SIXEL IMAGE" 占位文字 **[来源]** | 不支持 **[推断]** |
| iTerm2 OSC 1337 | 直接发送整个文件 | 需要 passthrough，tmux 不跟踪，不稳定 | 不支持 **[推断]** |
| 半块 / 盲文字符 | 字符近似（gsdv 现在用的是 `▀`） | 通用 | 通用 |

参考实现 ratatui-image **[来源]**：先看环境变量，再向终端查询，失败时退回半块字符；通过 CSI 查询字体像素尺寸（不依赖 termios）；对 WezTerm、Konsole 有专门的兼容性黑名单。

## 6. crates.io 名字（2026-11-21 查询）

- 可用：`termframe`、`termpaint`、`tuiframe`、`crossframe`、`panekit`、`termweave`、`glyphframe`、`cellframe`、`termlayer`、`termdeck`、`vtframe`、`termsurface`、`paneframe`、`ansi-frame`、`tframe`、`framewire`、`tuiwright`
- 已被占用：`tuikit`、`termkit`、`framekit`、`termdiff`、`termcanvas`、`termstage`、`tessera`

## 来源

- tmux 与 sixel / kitty passthrough：[fancy-cat #124](https://github.com/freref/fancy-cat/pull/124)、[mxt #63](https://github.com/kisepichu/mxt/pull/63)、[gpuix #128](https://github.com/remorses/gpuix/pull/128)、[kitty-graphics.el](https://github.com/gmoben/kitty-graphics.el)
- tmux DECSLRM：[tmux PR #5630](https://github.com/tmux/tmux/pull/5630)、[xmux #893](https://github.com/zer0ken/xmux/pull/893)、[amonhen #426](https://github.com/fukusaka/amonhen/pull/426)、[xterm.js #4285](https://github.com/xtermjs/xterm.js/issues/4285)、[tmux(1)](https://man.openbsd.org/tmux.1)
- 同步输出：[tmux PR #4744](https://github.com/tmux/tmux/pull/4744)、[pixtuoid #1394](https://github.com/IvanWng97/pixtuoid/pull/1394)、[opencode #60584](https://github.com/anomalyco/opencode/issues/60584)
- mosh：[mosh 1.4.0 release](https://github.com/mobile-shell/mosh/releases/tag/mosh-1.4.0)、[mosh.org](https://mosh.org/)
- ratatui：[rendering under the hood](https://ratatui.rs/concepts/rendering/under-the-hood/)、[PR #1339](https://github.com/ratatui/ratatui/pull/1339)、[#2587](https://github.com/ratatui/ratatui/commit/e306ce69df3113d41c00c483e36ba3ecc88f3c79)、[PR #2804](https://github.com/ratatui/ratatui/pull/2804)、[SuperLightTUI #486](https://github.com/subinium/SuperLightTUI/issues/486)
- ratatui-image：[lib.rs](https://github.com/ratatui/ratatui-image/blob/master/src/lib.rs)、[CHANGELOG](https://github.com/ratatui/ratatui-image/blob/master/CHANGELOG.md)
- termwiz：[README](https://github.com/wezterm/wezterm/tree/main/termwiz)、[terminfo.rs](https://docs.rs/termwiz/latest/src/termwiz/render/terminfo.rs.html)、[PR #8124](https://github.com/wezterm/wezterm/pull/8124)、[Discussion #5217](https://github.com/wezterm/wezterm/discussions/5217)
- 按键：[Zed terminal.rs](https://github.com/zed-industries/zed/blob/main/crates/terminal/src/terminal.rs)、[Zed Discussion #29756](https://github.com/zed-industries/zed/discussions/29756)、[crystal PR #19](https://github.com/gabalexander/crystal/pull/19)、[kitty keyboard protocol](https://github.com/kovidgoyal/kitty/blob/2d9e2438/docs/keyboard-protocol.rst)
- libghostty-vt：[ghostty-vt-rs](https://github.com/nklmilojevic/ghostty-vt-rs)、[libghostty-vt on lib.rs](https://lib.rs/crates/libghostty-vt)、[libghostty-rs](https://github.com/aislopware/libghostty-rs)
