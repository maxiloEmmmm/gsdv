# gsdv stable 体验指南（2026-11-24）

这份 stable 版本的重点是**真实使用时好用、稳定**。这一页说明怎么切换、可以试什么、已知限制。用 gsdv 预览本文，
本身就能看到新的报告排版。

## 1. 怎么切换

你已经在用新版本（14:43 编的 master）。stable 只在它之上加了一轮打磨，切换步骤：

1. 等当前各个 agent 会话都空闲。
2. 在 gsdv 里按 **Ctrl+Q** 退出。不要和旧实例同时开着，两个实例会把同一批会话各恢复一遍，还会争着写 store。
3. 重新运行 `make run-tui fps=60`。它会编译 stable 的 release 版本，产物已经编好，所以几秒就能起来。

启动后自动完成的事：

- 6 个 workspace、设置、子 agent 会话（claude / codex 的会话 id）原样恢复。没有会话 id 的子 agent（如 `clearn`）会新开会话。
- `~/.gsdv/hooks/*` 指向新二进制，`gsdv-chart` / `gsdv-panel` 两个 skill 装进 Claude 和 Codex，旧的 `gsdv-image` 会被清掉。
- socket 在用户私有目录（`$TMPDIR/gsdv-<uid>/`，权限 0700/0600），旧进程留下的 socket 会自动清理。

不需要手动改任何配置。

## 2. 可以试什么

:::: row
::: box 报告排版
Markdown 里用 `:::: row` / `::: col 2` / `::: box 标题` 排出多栏报告，窄屏自动竖排。

试：预览 `examples/report-layout.md`，拖窄窗口看它变成竖排。
:::
::: box 外部 spec 与数据
```` ```chart file=charts/latency.json ```` 引用 spec 文件，
`"data": {"type": "fetch", "value": "data/a.csv"}` 引用数据。文件一改，图就带动画刷新。

试：预览 `examples/charts/report.md`，再改一下 `examples/charts/data/latency.csv`。
:::
::::

:::: row
::: box Live Panel：讲解
让 agent 讲解设计、对比方案、汇报结果时，用 `gsdv panel open` 在右侧开面板，放表格、图表、数字卡片和步骤。
skill 里写了这种用法，用不用由 agent 自己判断。

试：对 agent 说「用面板给我讲一下 X 的架构」。
:::
::: box Live Panel：长任务
`gsdv watch -- <命令>` 透明地运行命令，脚本输出的 `::gsdv {json}` 行会变成进度、实时图表和日志。

试：`gsdv watch --id demo -- python3 examples/panel/showcase.py 60`
:::
::::

还有这些改动：

- 图表不再有标题栏和 Copy/Source 按钮，就是一张图。出错时才显示红框，写明哪个文件、什么原因。
- 段落里的换行按标准 Markdown 当空格。连续的 `键: 值` 短行（如 `Phase:` / `Plan:`）仍然保持分行。
- GFM 任务列表 `- [x]` 显示成 ☑ / ☐，TUI 和 GUI 都一样。
- `gsdv --help` 只打印帮助，不会再启动程序。

## 3. 已知限制

| 项 | 现状 |
|---|---|
| 满负载下内存缓慢增长 | 每分钟约 1 MB，原因还没查到，需要更长时间运行观察 |
| 超大 Markdown（几十 MB） | 编辑时每次按键约 300 ms |
| Live Panel 里的图表 | 只能内联 spec，不支持 `file=`（面板没有所在目录） |
| 远程数据或图片 | 不支持，`http(s)://` 会明确报错 |
| Windows | Live Panel 数据流不可用 |
| 一次性 `gsdv panel` 写错 id | 不报错，会开出一个空面板 |
| 轨迹线和文字的渐变、图案 | 显示成代表色 |

## 4. 出问题时

- 先看 gsdv 的 stderr / 日志里有没有报错。
- 图表不显示：用 `~/.gsdv/hooks/chart-check --strict 文件.md --render` 检查 spec。
- 想退回旧版本：`git checkout <旧提交> && make run-tui fps=60`。stable 的提交打了本地标签 `stable-2026-11-24`。store 是兼容的。
