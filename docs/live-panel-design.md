# Live Panel 设计（草案）

状态：第一版已实现（2026-11-23，TUI 与 GUI）。取代 `gsdv-image` skill。第一版不做回传（§6.4 只预留）；事件行前缀定为 `::gsdv `。

## 1. 要解决的问题

和 LLM 协作时，大量时间花在"等"：等它跑测试、等压测、等迁移、等多个子 agent。终端里滚动的原始输出
不直观，而 agent 想表达的状态（进度、计划、对比、图表、截图）又没有地方放。

Live Panel 给 agent 一个**从外部和 gsdv 通信**的能力：打开一个面板，往里放内容，并**实时更新**。
内容是什么 gsdv 不关心——Markdown、图表、进度、日志、表格、图片，由 agent 决定；gsdv 负责在 TUI 和 GUI
里把它直观地画出来。

## 2. 场景

| 场景 | 谁在更新 | 典型内容 |
|---|---|---|
| 长任务进度（测试、benchmark、迁移） | `gsdv watch` 包住的命令 / 脚本 | 进度条、通过 / 失败数、阶段耗时图、日志尾部 |
| 工作计划同步 | LLM 在两次工具调用之间 | 步骤清单（✅ / ⏳ / ✗）、当前在改的文件 |
| 实时数据监控（压测、资源） | 后台进程，**LLM 不参与** | 每秒刷新的折线图、大号数字 |
| 结果汇报 | LLM 一次性 | 总结、前后对比图表、截图 |
| 多 agent 总览 | 各子 agent | 每个子 agent 一行状态 |
| 普通命令（`cargo test`）不写任何协议 | `gsdv watch` 自动 | 运行时长、滚动日志、结束状态 |

## 3. 总体结构

```text
 agent 终端（gsdv 托管，注入 GSDV_HOOK_ENDPOINT / GSDV_PANEL_SCOPE）
 ┌──────────────────────────────────────────────┐
 │ gsdv watch [opts] -- cmd …                   │   gsdv panel open|set|append|close …
 │   ├─ 运行 cmd，stdout/stderr 原样透传          │   （LLM 两次工具调用之间的单次更新）
 │   ├─ 截下 `::gsdv {json}` 行 / GSDV_PANEL_FD  │
 │   └─ 合并后经 socket 发送面板事件              │
 └───────────────┬──────────────────────────────┘
                 │ hook socket（新 key：panel，长连接流式帧）
                 ▼
 gsdv app：hook 监听 → AppEvent::Panel(op) → drain 里轻量合并到 PanelModel
                 │
                 ▼  渲染（帧率内）
      TUI：termframe 分屏 / 弹窗 + termchart      GUI：egui 分屏 / modal + eguichart
```

## 4. `gsdv watch`

```sh
gsdv watch [--id ID] [--title TITLE] [--layout right|bottom|modal|auto] [--panel [--delay MS]] -- cmd args…
```

- **透明**：退出码 = cmd 的退出码（被信号杀死时按 shell 惯例 128+N）；stdout / stderr 分别原样写回，
  只去掉事件行。stdin 透传。LLM 看到的结果和不用 watch 完全一样。
- **事件来源**（两种都支持）：
  1. **标记行**：stdout 或 stderr 中以 `::gsdv ` 开头的整行，后面是一个 JSON 事件。最适合 LLM 写的脚本，
     `echo` / `print` 一行即可。
  2. **旁路 fd**：watch 打开一个管道，以 `GSDV_PANEL_FD=3`（以及等价的 `GSDV_PANEL_PIPE=/path`）传给子进程，
     写进去的每行一个 JSON 事件，完全不碰 stdout。适合本身输出就很多、或要严格保持 stdout 字节不变的程序。
- **是否开面板由调用者决定**：默认不自动开面板，只有 cmd 自己发出事件时才有面板。gsdv 不替 LLM 判断
  "这个命令值不值得看"。
- **默认面板（可选，`--panel`）**：标题（命令行）、运行时长、最近 N 行合并输出、结束时的状态
  （成功 / 失败 + 退出码）。cmd 再发出 `layout` 时换成脚本的布局（默认块仍可通过 id `_log`、`_status`
  引用）。
- **延迟（可选，`--delay MS`，配合 `--panel`）**：cmd 运行超过 MS 仍未结束才打开默认面板；不给就不延迟。
- **降级**：不在 gsdv 里（没有 `GSDV_HOOK_ENDPOINT`）或 socket 连不上时，照常运行 cmd，事件行照样剥掉，
  不报错。
- **背压**：发送在独立线程；socket 慢时合并同一 id 的 `set`、截断 `append` 积压（保留最新），
  **绝不阻塞子进程的输出**。
- cmd 结束后面板保留（见 §8）；`--id` 让多次运行复用同一面板。

## 5. `gsdv panel`（单次命令）

给 LLM 在两次工具调用之间直接操作面板，不需要常驻进程：

```sh
gsdv panel open  --id plan --title "重构计划" --layout right --md-file plan.md
gsdv panel set   --id plan --block step3 --md "⏳ 正在迁移 storage 层"
gsdv panel append --id bench --block latency --rows '[{"t": 12, "ms": 3.1}]'
gsdv panel close --id plan
gsdv panel send '{"op": "...", ...}'          # 直接发原始事件
```

`send` 不带 JSON 参数（或给 `-`）时读 stdin：stdin 是终端时直接 exit 2（agent 的 PTY 里没人输入，
否则会永远等），管道 10 s 没有新数据也没 EOF 时 exit 2。skill 里的命令都写成 `"${GSDV_BIN:-gsdv}"`：
codex 的 `exec_command` 跑 login shell，会重建 PATH，gsdv 前置的 shim 目录丢失，裸 `gsdv` 可能找不到或
解析到旧安装（旧版本不认识 `panel`，会直接启动整个 app 挂住）；`GSDV_BIN` 环境变量不受影响。

### 5.1 确认回执（单次命令）

`gsdv panel` 等 gsdv 应用完事件再退出，让 agent 知道写错了，而不是静默成功：

- 客户端在 hello 里带 `"ack": true`，发完事件和 bye 后关闭写端，再读回执行（每行一个 JSON）。
- gsdv 的连接任务收到 hello 立即写回 `{"ack":"hello","v":1}`（不经过 UI 线程）；读到 EOF 后随
  `AppEvent::Panel(Disconnected { ack })` 附上一个 oneshot 回执通道。drain 里 `PanelHost` 应用事件时
  按顺序记下每个事件的结果（`WorkspacePanels::apply_checked`，只做内存合并），处理 `Disconnected`
  时把结果交回通道；连接任务（后台）等通道最多 3 s，写回每个事件一行
  `{"i":N,"ok":true}` / `{"i":N,"ok":false,"error":"…","hint":"…"}`，最后 `{"done":true}`。UI 线程
  不做 IO、不等待。
- 视口：done 行带目标面板（hello 的 `panel`）正文的可见尺寸 `"viewport":{"width":W,"height":H,"surface":"terminal"|"desktop"}`
  （spec px，见 §6.1）；CLI 打印到 stdout：`panel ID viewport: WxH px (terminal)` 或 `(desktop)`，agent 据此决定画什么。尺寸由前端按当前窗口与摆放算好，
  只在变化时以 `AppEvent::Panel(PanelAppEvent::Viewports)` 交给 `PanelHost`（不递增 rev、不触发重绘）：
  已有面板用自己的分栏（GUI 的可见面板用上一帧实测），还不存在的面板按它的 `layout` 取默认分栏的估计。
  `gsdv panel viewport --id ID` 不发事件、只取视口。
- 什么算错误（只对请求回执的连接）：
  - `set` / `append` / `insert` / `remove` / `status` / `close` 的面板 id 在本 workspace 不存在：
    **不自动创建**，提示列出现有面板 id（或最接近的一个）和“用 `open` / `layout` 创建”。
    `layout`（`gsdv panel open`）照常创建。
  - 块 id 不存在：提示列出面板的块 id（或最接近的一个，编辑距离 ≤ max(1, len/3)，相邻换位算 1）。
  - 字段 / 类型不对、未知 op、无效 JSON：沿用协议与模型现有的校验消息，不显示在面板上。
  - 同一连接里用户刚关掉的面板：拒绝（墓碑）。
- 退出码：1 = 至少一个事件被拒绝（stderr 每个一行 `gsdv panel: error: …`，有提示时下一行
  `  hint: …`；多事件时前缀 `event N (op): `）；2 = 用法错误或没通过本地校验（不发送）；
  其余 0。
- 兼容：
  - 不在 gsdv 里（没有 `GSDV_HOOK_ENDPOINT`）或连不上：同以前，exit 0、无输出。
  - 旧版 gsdv 不认识 `ack`：不回 hello 行（EOF 或 1 s 超时）→ 视为不支持，exit 0、无输出。
  - 新版 gsdv 收到不带 `ack` 的旧客户端 / `gsdv watch`：不回写、照旧自动创建面板。
- 超时：回了 hello 但 2 s（从发完算起）内没有 `done`（app 忙）→ exit 0，stderr 提示
  “no acknowledgement from gsdv”。不会挂住。
- `gsdv watch` 不请求回执（热路径无延迟），结束时的无效事件行汇总不变。

`--md-file` 让面板绑定一个 Markdown 文件：gsdv 在明确时机（agent 写文件 hook、一轮结束、窗口重新获得焦点、
刷新图标）stat 一次，变了才重读；不监听、不轮询。LLM 用它本来就会的"写文件"工具
更新内容，不受单帧大小限制——这是"工作计划同步"场景最自然的写法。

## 6. 事件协议

每个事件一个 JSON 对象（标记行、旁路 fd、`panel send` 共用）。所有事件可带 `panel`（面板 id，
watch 默认填自己的 id）。

### 6.1 布局

```json
{"op": "layout", "title": "压测", "layout": "right",
 "blocks": [
   {"id": "status", "type": "stat", "label": "吞吐", "value": "—"},
   {"type": "row", "children": [
     {"id": "progress", "type": "progress", "value": 0, "label": "0 / 100"},
     {"id": "eta", "type": "md", "text": "预计 **3 分钟**"}
   ]},
   {"id": "tput", "type": "chart", "height": 200,
    "spec": {"type": "line", "encode": {"x": "t", "y": "mbps", "color": "stream"}},
    "window": 600},
   {"id": "log", "type": "log", "lines": 8}
 ]}
```

- 块按顺序纵向排列（block 布局）；`row` 的子块横向并排（inline 布局），可带 `weights`。
- `col`（显式纵向容器）可嵌套在 `row` 里。
- 正文是双向延伸的画布：任何块可带 `width`（spec px，40–8192，与 chart 同一单位：TUI 8px = 1 列、
  16px = 1 行；GUI 宽 1px = 1pt、高 1px = 1.5pt）。没写 `width` 的块取父级宽度，但不窄于内容的固有宽度：
  段落、表格 min(最长的一行, 320px)（都会折行，不把画布撑宽）、代码块 / 日志按最长行（上限 120 列）、
  chart 按 spec `width`（没有时 320px）、mermaid / g6 320px、stat / steps / progress 按文字。
  GUI 里文字类块（md、table、log、steps）只要 240px（`CanvasMetrics::text_max_px`）：宽的代码、日志在块内自己横向
  滚动，步骤文字折行，正文总按可见宽度折行；TUI 整块随画布滚动，按上面的固有宽度。
  固有宽度在内容变化时由 `gsdv-core/src/panel/measure.rs` 测好缓存在块上（log / table 追加只测新行；md 整篇解析
  派到后台，结果以 `PanelAppEvent::MarkdownMeasured` 写回，回来之前沿用上一次的宽度或按字节数估的下限），排版只读。
  `row` 的最小宽度 = 子块之和 + 间距；写了 `width` 的子块保留宽度，其余先保证各自的固有宽度，多出的宽度按
  `weights` 分配。宽度之和超过可见宽度时画布向右延伸，内容不压缩：
  GUI `ScrollArea::both`，TUI 先画到离屏行再按列贴出可见部分（Shift+滚轮 / 横向滚轮 / modal 里 ← →），
  角落显示 `↔ 起-止/总列`。几何规则在 `gsdv-core/src/panel/canvas.rs`，两端共用。
- `autoFit: true`（G2 同名语义，块级，`set` 不带时保留）：块宽就是父级给的宽度，最小宽度只算 `min_flex`，
  不再按固有宽度把画布撑宽；容器的 `autoFit` 建块 / `set` 时传给全部子块。内容在块内压缩；chart 与 md 本来就
  按块宽排。写了 `width` 时以 `width` 为准。
- 表格（table 块与 Markdown 表格，两端同一套规则，不管有没有 `autoFit`）：编号 / 状态等窄列保持原宽，长列分剩下的
  宽度并折行（行高随之增加，不截断），列太多时逐行列成 `列名: 值`。分宽归 `termframe::table`：TUI 按显示列数，
  GUI 按实际字体的点数（`markdown_preview_table.rs`，每张表按宽度测一次，每帧只排看得见的单元格；高过 960pt 的
  table 块在表头下自己滚动，停在最后一行）。
- GUI 里被切掉的边（宽的代码、超出窗口的图、标签栏、比面板宽的块）渐隐，表示那边还有（`edge_fade.rs`）；图片按可用
  宽度画到原大小为止、最高 720pt，点一下全屏看；粗体用系统里的粗体字（`bold_fonts.rs`），没有中文粗体时叠画加粗。

### 6.2 块类型

| type | 内容字段 | 说明 |
|---|---|---|
| `md` | `text` / `file` | 任意 Markdown，含 ```` ```chart ````、```` ```mermaid ````（流程图 / 时序图）、```` ```g6 ````（关系 / 网络 / 层级图）、表格、图片 |
| `chart` | `spec`，`data` | G2 spec（同 ```` ```chart ````）；`append` 流式追加行，`window` 保留最近 N 行 |
| `progress` | `value`（0–1 或配 `max`），`label` | 进度条；`value: null` 为不定进度 |
| `stat` | `value`，`label`，`delta`，`tone` | 大号数字卡片（`tone`：good / bad / neutral） |
| `log` | `lines`（保留行数） | `append` 追加文本行；保留 ANSI 颜色 |
| `table` | `columns`，`rows`，`max_rows` | `append` 追加行，`set` 整体替换 |
| `steps` | `items: [{text, state}]` | 计划清单：`todo` / `doing` / `done` / `failed` / `skipped` |
| `image` | `path` / `data`（data URL） | 图片（取代 gsdv-image）；TUI 用图片协议或半格降级 |
| `row` / `col` | `children`，`weights` | 容器 |
| 任意 | `width` | 声明宽度（px，见 §6.1）；`set` 给 `null` 恢复按内容自适应 |

### 6.3 更新

```json
{"op": "set",    "id": "progress", "value": 0.42, "label": "42 / 100"}
{"op": "append", "id": "tput", "rows": [{"t": 12, "stream": "#5", "mbps": 940}]}
{"op": "append", "id": "log",  "lines": ["test foo ... ok"]}
{"op": "set",    "id": "steps", "patch": {"2": {"state": "done"}}}
{"op": "remove", "id": "eta"}
{"op": "insert", "after": "status", "block": {"id": "warn", "type": "md", "text": "⚠ 丢包"}}
{"op": "status", "state": "running|ok|failed", "text": "…"}
{"op": "scroll", "block": "d-7"}               // 正文滚到顶层块 d-7 的顶端（前端各应用一次，之后归用户滚动）
{"op": "close"}
```

- `set` 只改给出的字段（浅合并）；`replace: true` 整块替换。
- 未知 id 的更新忽略。流式生产者（`gsdv watch`）没人读回执：面板显示"N 条无效更新"，下一次更新成功就清掉；单次命令只通过回执
  报告给调用方（§5.1）。
- 版本：首个事件可带 `"v": 1`；未来不兼容变更升版本号。

### 6.4 回传（待做：协议与连接方向已预留，暂不实现）

块可声明 `actions: [{"id": "pick-a", "label": "选 A"}]`；用户点击后 gsdv 把
`{"panel", "action"}` 写回 watch 的连接，watch 以 `::gsdv-action {...}` 形式写到子进程 stdin（或旁路 fd 的
反向管道）。协议、连接方向已为此留好。

## 7. 传输

- 复用现有 hook socket（`GSDV_HOOK_ENDPOINT`，每个 gsdv 进程一个 unix socket）。新增 key `panel`。
- 现有 hook 是"一次连接一帧、单帧 ≤ 64KB"。面板流量大且持续，扩展为**长连接**：
  watch / panel 连接一次，之后连续发送长度前缀帧；连接断开 = 生产者结束（watch 异常退出时面板标记为中断）。
- 单帧仍 ≤ 64KB；更大的内容用文件引用（`md.file`、`image.path`），gsdv 在后台读取（`md.file` 只读前
  `max_md_bytes`，默认 512 KB，非 UTF-8 有损解码；FIFO / 设备文件被拒绝）。`chart.data_file`：**未实现（TODO）**，
  图表数据目前只能内联或流式 `append`。
- **Windows：未实现。** 面板长连接只在 unix socket 上实现；Windows 的 named pipe hook 只处理单帧事件，
  `gsdv panel` / `gsdv watch` 在 Windows 上连不上时静默降级（命令照常运行，不显示面板）。
- **归属**：gsdv 给托管终端额外注入 `GSDV_PANEL_SCOPE`（workspace + 终端 id），watch / panel 随连接发送，
  面板挂到发起它的 workspace。没有 scope（外部终端）时挂到当前 active workspace。

## 8. gsdv 端

### 8.1 状态与事件流（遵守 AGENTS.md）

- hook 监听线程只解码帧 → 投递 `AppEvent::Panel { scope, panel, ops }`；**同一连接一批帧合并成一个事件**，
  避免每帧一个事件。
- drain 里只做轻量合并：更新 `PanelModel`（块树 + 每块的有界缓冲：log 最多 N 行、chart 窗口 N 行、
  table 最多 N 行），标记 dirty。文件引用、图片解码、chart prepare 派发到后台，结果再以事件回来。
- 渲染按帧率读取已准备好的状态；chart 用 termchart / eguichart 的缓存（size + state 不变时复用）。
- 高频更新（每秒上百条）在 drain 里合并，渲染频率受 max_frame_rate 限制，不会卡 UI。

### 8.2 布局（TUI 与 GUI 同一模型）

- `right`：工作区右半边（可拖动分隔条，复用 TUI 的 splitter 与 GUI 的分栏）。
- `bottom`：下半边。
- 分屏时面板旁边（上面）的视图总留得下一个 agent：TUI 30 列 / 8 行；N:M:K 视图还要加上左侧列表现在的宽度，放不下
  时先收窄列表，再收窄面板。用户拖到的比例照存，画的时候才按这个收（`placement`），所以存大了的比例会自己恢复。
- `modal`：居中弹窗，适合结果汇报；Esc 收起（不关闭）。
- `auto`：宽屏 `right`，窄屏 `bottom`。
- **用户优先**：用户改过的布局 / 尺寸记在面板上，agent 后续的 `layout` 不再覆盖位置，只更新内容。
- 多个面板：每个 workspace 同时显示一个，其余收成面板栏里的标签（显示标题 + 状态点）；新面板打开或有
  `failed` 状态时自动切到前台（关掉自动切换的设置：**未实现（TODO）**）。

### 8.3 生命周期

- 生产者结束后面板保留，标题栏显示"已结束 · 成功 / 失败 · 用时"，由用户关闭；
  `{"op": "close"}` 或 `gsdv panel close` 主动关闭。
- 只被单次命令（`gsdv panel open/set ...`）写过的面板是**静态**的：不显示"运行中"、不计时、不定时唤醒；
  显式 `status running` 时才计时。
- 用户关掉的面板不会被同一连接之后的事件重新打开（每连接的墓碑）；新的连接（agent 再次 `open`）可以。
- 用户收起（Esc / F3）的面板：单次命令（`gsdv panel`）再改它的内容（`layout` 带 blocks、`set`、`append`、
  `insert`、`remove`）时重新显示并切到前台。用户收起 modal 往往是为了给 agent 打字，agent 的回答应当看得见；
  `gsdv watch` 的流式更新不会让它弹回来。
- 关闭 workspace 时丢弃它的面板与连接、md 文件绑定，释放 data URL 图片。
- 打开着的面板存盘，gsdv 重启后恢复成关之前的样子（内容、标签顺序、前台、收起、位置、宽度）：
  `<store 目录>/workspaces/<key>/panels/`，一个面板一个文件加 `index.json`；变化后最多 2 秒写一次，退出时再写
  一次。用户关闭面板删它的文件，关闭 workspace 删整个目录。还在跑的 `gsdv watch` 恢复成最后的画面，标
  "已中断"。文档要引用的面板另存一份，见 §8.5。`controller/panel_store.rs` 是这些文件唯一的写入者；web 按面板的终端身份读同一份内存，一起恢复。

### 8.4 渲染

| 块 | TUI | GUI |
|---|---|---|
| md | termframe Markdown（含 ```` ```chart ```` 钩子） | 现有 Markdown 预览渲染器 |
| chart | termchart（实时数据走 `set_data` + morph 动画） | eguichart |
| progress / stat / steps / table / log | termframe 组件 | egui 组件，按 docs/design 视觉规范 |
| image | 图片协议 / 半格降级 | 纹理 |

### 8.6 图的全屏

- 正文与面板里的图（chart、g6、mermaid；GUI 另有画板 ```` ```svg ````、块公式、TikZ、Typst）单击就铺满整个窗口，Esc 或 × 回到原处；
  按下后移动算拖动，不打开。`keys` 徽标和小地图上的单击照旧。
- 正文里的单击只做这一件事：图例筛选、选中、折叠、复制源码都在全屏里点。悬停、拖动、滚轮两处相同。
- 全屏是盖在最上面的一个面板（`Panel::full`），内容是只有这一个围栏块的 Markdown（`panel/figure.rs`，引用的文件
  先读进来），所以各种图用的还是原来的渲染器；图按整个窗口取大小并居中。agent 更新别的面板不会关掉它。

### 8.5 文档引用的面板

- 引用写 `panel:<uuid>`（References 条目：`1. panel:<uuid> — 说明`，正文里写 `[1]`），面板在同一仓库的
  `gsdv-spec/.panels/<uuid>.json`；默认没有，用户要求引用时 agent 才执行
  `gsdv panel save --id ID [--repo REPO] [--uuid UUID]`，gsdv 写文件并打印引用。
- 存的是当时的内容：绑定的 md 文件与图片收进文件里，换机器也能看。用同一个 `--uuid` 再存一次就是更新，文档不改。
- NMK 在跑时提交到该仓库的规格分支（`workspace/nmk/panel_save.rs`），否则写进仓库目录由用户提交
  （`controller/panel_ref.rs`）。
- NMK 左侧「文档」标签（和概览）里点一份文档，正文也这样盖在面板上（`controller/panel_doc.rs`），中间的 agent 不动；
  标题下有「编辑」（在中间直接进编辑器）和同仓库另一份文档的按钮，文档重新加载时内容跟着更新。文档里点引用，引用的面板再盖
  一层，关掉回到文档。
- 点引用时，它存自的那个面板（文件里的 `from`）还开着、标题也没变，就切到那个标签，不再盖一份；标题变了说明它已经在讲
  别的（如问题面板换了题），照旧打开文件里的。旧文件没有 `from`，只比标题。
- TUI / GUI 的 Markdown 预览里点引用就打开（面板 id 就是 `panel:<uuid>`），盖在当前面板上面，位置和宽度与它
  相同；它没有标签、不存盘、不占面板数。×、Esc、F3、F6 关掉它，露出原来的面板；agent 更新或打开面板时它让开。
  关闭它不动仓库里的文件。
- 没有文档引用的面板由 `gsdv spec graph` 的 `unused_panels` 列出，不自动删。

## 9. 安全与资源

- 只有本机 unix socket，不开网络端口。socket 在本用户私有的运行时目录里：`$XDG_RUNTIME_DIR/gsdv`，
  没有时 `<temp>/gsdv-<uid>`；目录以 0700 创建并校验属主（别的用户预先创建的目录 / 符号链接被拒绝），
  socket 权限 0600，accept 时校验对端 uid（`SO_PEERCRED` / `getpeereid`）。
- data URL 图片落在同一私有目录（`create_new` + `O_NOFOLLOW`，不跟随符号链接），面板关闭时删除。
- gsdv 启动的终端注入 `GSDV_BIN`，并把私有目录里指向当前可执行文件的 `bin/gsdv` 放到 PATH 最前；
  另装 `~/.gsdv/hooks/gsdv` shim（隔离运行时不装）。
- 每个面板的缓冲有上限；每个 workspace 面板数有上限（默认 8，超出时关闭最旧的已结束面板）。
- 事件里的路径只读不写；`md.file` 只监听用户 / agent 指定的文件。

## 10. Skill：`gsdv-panel`

替换 `gsdv-image`。**只说明能力，不规定用法**：用不用、什么时候用、开不开面板、用什么布局，都由 LLM
自己判断。内容：
- 能做什么：`gsdv watch` 的透传语义与每个可选参数、`gsdv panel` 单次命令、块类型与事件协议速查。
- 几个可复制的示例（bash / python 脚本、计划清单、实时图表、结果汇报），和 ```` ```chart ```` 写法一致
  （链接 gsdv-chart 指南）。
- 事实说明：不在 gsdv 里时 watch 照常运行、事件行被剥掉。

### 10.1 让 agent 自己想到用面板：靠 skill description

实测（codex 0.170，讲解 k8s API server / etcd 架构）：codex 选了另一个 visualize skill，用户追问后才用
gsdv-panel，且面板只有一个 md 块（标题、```text ASCII 流程、表格、列表）。能看到 gsdv skill 的 agent
基本就在 gsdv 里，所以抓手是 skill 的 frontmatter `description`，不在启动命令里注入额外提示：

- description 开头就是触发场景（讲解 / 教学某个东西怎么工作、比较方案、评审计划、汇报结果、任务收尾
  总结），再说在 gsdv 里它显示在回复旁边、讲解时通常比 ASCII 图或别的 visualize / diagram skill 清楚；
  长任务进度放在最后。只描述，不写 “must”。
- 长度：Codex 0.170 每条 description 上限 1024 字符，所有 skill 的列表共享约 2% 上下文窗口的预算
  （`ext/skills/src/render.rs`），超了按比例截断描述尾部；Claude Code 列表里每条（description +
  `when_to_use`）上限 1536 字符，也有总预算。所以关键词放最前，整条控制在 ~500 字符内。
- Progressive disclosure：SKILL.md 只放何时用、2–3 个核心命令（`"${GSDV_BIN:-gsdv}"`）、一个最小示例和
  参考文件列表；细节在同目录：gsdv-panel 的 `explain.md`（多块讲解布局，含 TUI / GUI 验证过的示例）、
  `blocks.md`、`watch.md`、`troubleshooting.md`；gsdv-chart 的 `patterns.md`、`files.md`、`layout.md`、
  `chart-authoring.md`、`spec.schema.json`。
- 安装（`src/bin/gsdv-gui.rs` 的 `BUNDLED_SKILLS`）每次启动写入目录里的全部文件，并在 skill 目录记一个
  `.gsdv-files` manifest；下次安装时删除 manifest 里有、新版本不再带的文件（只删同目录的普通文件名）。
  测试保证 `assets/skills/<name>/` 下每个文件都被打包、SKILL.md 引用了每个参考文件、示例事件都能解析。

## 11. 实现顺序

1. 协议类型 + 解析（独立模块，TUI / GUI / CLI 共用）+ 测试。
2. `gsdv watch`（透传、标记行、旁路 fd、可选默认面板与延迟、降级、背压）+ `gsdv panel`。
3. hook 长连接与 `AppEvent::Panel`、`PanelModel`。
4. TUI 渲染与布局（right / bottom / modal、多面板标签）。
5. GUI 渲染与布局。
6. `gsdv-panel` skill、文档、端到端测试（tmux 驱动 TUI；GUI 截图）。

## 12. 决定与待定

- 回传（§6.4）：**待做**，暂不实现。已有的预留：协议接受 `action` 事件并记为无效更新；hook 连接是双向的。
  实现时要做：块上的 `actions` 渲染成按钮（TUI / GUI）；用户点击 → app 事件 → 写回生产者的连接；
  `gsdv watch` 把动作写到子进程 stdin（`::gsdv-action {...}`）或旁路 fd 的反向管道；`gsdv panel` 增加
  `wait-action` 子命令，让单次命令的 LLM 也能阻塞等待用户选择；超时与面板关闭时的返回值。
- 标记行前缀：`::gsdv `（纯文本；OSC 转义在终端里不可见，但 LLM 读输出时是乱码）。
- 开不开面板、用不用 watch 由 LLM 决定：默认不自动开面板，默认面板与延迟都是可选参数；skill 不规定用法。
- ```` ```mermaid ```` 块（**已完成**，`crates/mermaid` → `crates/diagram` → `crates/termdiagram` / `crates/eguidiagram`，见 `docs/mermaid-design.md`）：Markdown 预览与面板 `md`
  块里渲染 `flowchart` + `sequenceDiagram`，TUI 与 GUI 共用同一个渲染器。```` ```g6 ```` 块（**已完成**，`docs/g6-design.md` §11）
  走同一条路：md 块里的 G6 options，可交互（选中、悬停、折叠）。**不加**单独的 `diagram` / `mermaid`
  块类型：图本身就是 Markdown 围栏块，放进 `md` 块里不需要任何协议改动，还能和表格、说明文字排在一起；
  单独的块类型只会多一份解析、模型与两端渲染，而没有新能力（图没有流式追加的需求）。

## 网页里的图

网页（NMK agent 页的 Panel）自己画图，服务端不出图：TUI 构建里没有矢量渲染器，而三种图的源码本来就是浏览器库的格式。

- `/api/nmk/agent/panel/ws` 的 figure 块带 `kind` 和 `source`：chart 是并入数据行的 G2 spec，g6、mermaid 是围栏正文，image 是文件路径。图片经 `/api/nmk/agent/panel/image` 取，只给该 agent 打开着的 panel 里有的那个文件，且内容须是 png / jpeg / gif / webp。
- `web/src/figures/`：`expression.js` 解释我们的表达式（解析后遍历，不执行 JavaScript）；`spec.js` 把 spec 换成 AntV G2 5 / G6 5 的选项（表达式变函数、ISO 日期、深色主题、`flow` / `breathe` / `ripple`、同两点间的多条边等差别都在这里）；`draw.js` 按需加载库并画。源码变了原地更新，标记移到新值。
- `components/NmkFigure.jsx`：单击铺满整页（图可拖动、缩放），Esc 或 × 返回；拖动不算单击；画不出来时显示原因。
- 不画的：`file=` 引用（画板除外）、公式、TikZ、Typst 仍显示源码。

## 画板 ```` ```svg ````

LLM 用 SVG 随便画，每次给整份；没有单独的 panel 块类型，围栏在文档和 `md` 块里都能用，`file=` 相对文档（面板里相对工作区）。

- **一份解析**：`crates/svgboard` 把源码读成 `Scene`（层、提示、链接、警告）。桌面画它的光栅，网页放它的规范化文档 `Scene::to_svg`，两边是同一张图；网页没有解析器，也拿不到源码。终端只有一行 `[gui中查看]`（英文界面 `[View in the GUI]`，TikZ、Typst 同样）。基准见 `crates/svgboard/README.md`。
- **动**：同一位置来了新版本，`svgboard::diff` 按 `id` 给出每层的一步（移动、渐变换图、出现、消失），450 ms；走到一半又来新的，从当下的位置接着走（`svgboard::play`，网页 `figures/board.js` 是同样的规则）。形状变了大小，边对边伸缩；带字的层只移动、不拉伸。源码没变什么都不做。
- **桌面**：`markdown_board.rs` 是一个文档（一个面板）的画板状态，`board_view.rs` 管时间、指针、平移缩放；各层在 blocking 池上光栅，纹理进 app 唯一的 `MathRasters`，由 GPU 按层合成，动画中不重新光栅。
- **网页**：面板的 socket 发 `type: "board"` 块（`remote_board.rs`）：版本号、文档（同一连接只发一次）、与上一版之间的步骤。文档里没有脚本、事件属性、外部地址；会执行东西的链接（`javascript:` 等）在解析时就去掉。网页上只有网址可以点开。
- **底色**：用了 `currentColor` 的画板直接画在页面上，没写颜色的部分取页面文字颜色；其余画在白纸上。
- **错误**：桌面显示原因、行号和源码，网页显示原因和行号；画不出的部分（如 `<foreignObject>`）在图下小字说明。`chart-check` 同样检查 ```` ```svg ```` 块和 `.svg` 文件。
