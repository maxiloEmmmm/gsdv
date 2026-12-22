# GUI 事件架构

## 核心规则

GUI 与 TUI 共用同一个事件循环：`crates/uiloop` 的 `Runtime<AppEvent>`。
唯一 `AppEvent` 队列就是它的队列，`app_event_tx` 是它的 `Sender`。

```text
每批：
  batch_start   -> enqueue_update_events（到期检查转成 AppEvent，本批内消费）
  消费事件      -> handle_app_event（唯一 UI 状态修改入口）
  batch_end     -> （TUI）同步派生状态；TUI 自有视图状态并入 ctl.render_dirty；
                   render_dirty 或 terminal_output_pending 时请求出帧；wake_at 下一个业务截止时间
  渲染          -> 有待渲染且帧到点才画；受 max_frame_rate 上限约束
                   （TUI：只有 PTY 提示、可见终端又没有 damage 时跳过这一帧）
```

重绘信号只有一个：`WorkspaceController.render_dirty`。`handle_workspace_event` 处理完每个
workspace 事件就把它置位（纯标记，不再 `request_repaint`：投递时 uiloop 已经唤醒前端）；
只有终端输出（`TerminalRuntime` / NMK 节点终端的 `Output`）例外，只置位
`terminal_output_pending`，表示可见终端可能有 damage。TUI 的 `TuiAction`、画廊移动 / 关闭这类
前端自己处理的事件显式置位 `render_dirty`；TUI 不再用状态摘要（fingerprint）猜测是否需要重绘。

- egui（eframe 0.38，`uiloop::egui`）：`App::logic` 开头重置帧内输入标记，再不等待地消费
  已排队事件（窗口隐藏时 eframe 只调这里）；`App::ui` 第一遍 `begin_ui`（帧没到点时一边等帧
  时间一边消费事件，不 sleep），绘制后 `end_ui` 给出下一次唤醒；multipass 后续遍不等帧。
  `RepaintController` 是同一个 `RepaintGate` 的包装。
- TUI：`Runtime::run` 接管主循环；终端输入由监听线程投递 `AppEvent::TuiInput`，
  可见 terminal 的新输出合并成 `AppEvent::TuiTerminalOutput`；没有空闲轮询。

任何会影响界面可见状态的变化，都必须进入唯一 `AppEvent` 队列。
callback、后台任务、terminal producer 都不能直接修改
`GsdvGuiApp` 的 UI 状态。

`request_repaint` 和 `request_repaint_after` 只是唤醒 egui。它们不能承载业务语义。
如果下一帧渲染应该变化，就必须有事件，或者是当前 UI pass 已经明确修改了自己拥有的内存状态。

## Producer 边界

Producer 可以在投递 `AppEvent` 前自行防抖、合并或丢弃高频信号。
这些策略属于 producer，不属于核心队列。核心队列保持单通道 FIFO，不定义优先级 lane。

典型来源：

- 文件检查：窗口 / 终端重新获得焦点（input 层）、路由变化（batch 结束时比较）、打开文件、
  agent hook（`agent.files`：Claude 写文件）、普通 agent 一轮结束（OSC 7501）、NMK 合入、刷新图标
  投递 `AppEvent::CheckFiles`；后台 stat 完成投递 `FilesChecked`，变了才重读大纲 / workflow /
  文档。没有文件监听，也没有任何周期性 stat
- 后台任务投递 `DocumentLoaded` 这类完成事件
- 外置工具输出投递 `AppEvent::Notification`
- input runtime 投递 `InputUiCommand`、`InputTerminalBytes`；egui 截图回调投递 `ScreenshotCaptured`
- frame-local 到期检查投递 `ProcessAgentBusyWatchdogs` 这类轻量事件

uiloop 的 `Sender::send` 投递时已经经同一个 `RepaintGate` 唤醒 egui，producer 不需要也不应该
再调 `request_repaint`；repaint 只表示“需要再跑一帧”，不表示业务状态。

## Input 边界

egui 原生输入快照不是 UI 状态事件。`App::ui` 第一遍（`process_update_events` ->
`send_input_runtime_request`）只能把 `InputState` 快照交给 input runtime，不能在主 drain 里
解析 keyboard、terminal bytes 或番茄钟输入。

input runtime 负责独立消费原生输入，并只把需要修改 UI 状态或触发 UI 副作用的结果
投回 `AppEvent`：

- 快捷键解析成 `InputUiCommand`
- terminal 输入解析成 `InputTerminalBytes`
- 番茄钟相关输入解析成 `PomodoroInputDetected`

没有产生 UI 状态变化的输入不需要投递事件。

## Drain 边界

事件消费由 uiloop 负责：取事件、交给 `handle_app_event`、检查预算（默认 200ms；
有帧要画且帧到点时更早停下）。预算用完时剩余事件留到下一批，顺序不变。

适配层（`AppEventHandler`、TUI 的 `TuiLoop`）不能判断业务细节，不能做 IO，
不能扫描文件系统，不能解析大 payload，也不能等待后台结果。

业务截止时间（store debounce、fs watch、watchdog、toast 过期、番茄钟等）由
`next_update_delay` 汇总成唤醒点；到点后 `enqueue_update_events` 把到期项转成事件。
到期项只能由事件处理，不能在绘制路径里修改状态（例如 toast 过期走 `ExpireToast(id)`）。

## 工作区导航

App 持有一个 `uiloop::Router<AppRoute>`。每个目的地都标明工作区和页面。侧栏与页签点击投递绑定工作区路径的事件，drain 根据路径找到目标后更新 Router。中心视图读取当前路由，文档随工作区保留状态。

切换工作区会新增历史，切换同一工作区的编辑和预览会替换当前项。鼠标侧键沿历史后退和前进。关闭工作区会移除所有指向它的历史，并修正其它工作区的索引。

终端前端从同一个根路由读取 Agents、Directory、Workflow、Terminal 和 Helix 页面。GUI 和 TUI 的 Spotlight 布局也记录在路由上。终端文件识别完成后，结果事件在 drain 中选择目录或 Helix，绘制和输入随即读取新的目的地。

## 浮层

App 的 `OverlayStack` 记录当前打开的实例，按打开顺序绘制当前工作区和全局浮层。每次打开分配独立的 `OverlayId`。确认、取消和窗口编辑事件携带这个 ID，drain 校验目标后再更新业务状态。窗口上方显示 Toast 时，键盘输入仍交给顶层可交互浮层。Toast 到期也按实例删除。

工作区弹窗与终端抽屉绑定工作区路径。切换标签会保留它们，关闭工作区会移除其浮层。窗口级通知和 Toast 跨工作区可见。Tooltip 跟随控件的悬停响应绘制。

GUI 的 Live Panel 弹窗、图片查看器、翻译提示、番茄钟和按住 Alt 时的操作栏也通过浮层栈呈现。TUI 从同一栈绘制菜单、表单、确认框、图片查看器、Live Panel 和休息界面。键盘交给当前前端可交互的最上层，例如关闭画廊后，下方表单继续持有原草稿。

## Handler 边界

`handle_app_event` 只能做这些事：

- 修改内存中的渲染状态或 UI 状态
- 标记 UI 状态 owner 自己的轻量 dirty flag
- 派发 async/background work
- 把 repaint 当作唤醒请求

这里不能做阻塞 IO、重 CPU、递归目录扫描、子进程等待或同步持久化。
慢工作必须 spawn，完成后再通过新的 `AppEvent` 回来。

## 持久化边界

workspace store 持久化不是 `AppEvent`。UI 状态 owner 在状态需要保存时调用
`mark_workspace_store_dirty`。store writer 负责合并 dirty 标记，并在后台任务中写入克隆出来的快照。

路径是：

```text
UI 状态改变
  -> 标记 dirty
  -> writer 防抖/合并
  -> 后台保存
```

连续 dirty 标记不能变成连续同步写盘。

## Terminal 边界

`GuiTerminalHost` 自己拥有 terminal runtime drainer，用来消费
`alacritty_terminal` 的原始 PTY event。这个 drainer 只处理 terminal 内部协议细节，
例如 color query、clipboard、text area size 和 child exit。

agent 的状态只有一个来源：它自己在终端里发的 Program Status Protocol（OSC 7501）。`status_pty.rs` 在 PTY
读线程上把原始字节交给 `program_status.rs`，没有这个序列的输出只多一次子串查找；状态变了才往下发一条。
进程退出由 drainer 把状态清成“没有进程”。CLI 不发这个序列时只有“在跑 / 没在跑”，不猜。

原始 PTY event 不能进入 app event drain，也不能让 app 循环所有 host 来消费。
如果 terminal runtime 处理后需要影响界面，它只能投递粗粒度 `AppEvent::TerminalRuntime`：

- `Output`：终端有新输出，App 可以更新 agent busy watchdog
- `StateChanged`：退出状态等可见摘要变化
- `Activity`：agent 的状态变了（等用户、忙、空闲、出错、只知道在跑、没有进程）。状态随事件带来，不另外采样，
  所以两次 drain 之间的短轮次也不丢
- `Repaint`：bell、光标闪烁等只需要唤醒重绘

关闭 terminal 时 PTY reader 线程不能先停：它一直读到子进程退出并回收它（`pty_reaper.rs`）。macOS 上
会话首进程退出时，只要还有别的进程开着这个终端，内核就等输出被读完；没人读，它就停在退出途中，
SIGKILL 也没用，等它的一方（退出时的 runtime）会一直卡住。

terminal 绘制路径不能 drain PTY runtime events。绘制路径可以画已经拥有的 terminal grid，
也可以提交 UI-only 的延迟剪贴板状态，但不能消费 terminal 内部队列。

PTY reader 解析时持有模拟器锁，UI 出帧要等它。`status_pty.rs` 让 reader 每 2ms 至少放一次锁，所以这个
等待与一次 `read` 的解析同量级（没有它时，子程序刷 REP 序列能让一帧等 4 秒多）。

gsdv 替用户跑的命令（`--cmd`、外置工具、用户自己的 git / ssh 配置）用 `own_session.rs` 放进自己的会话。
留在 gsdv 的会话里，脚本中的一个交互式 shell 就能抢走终端的前台，gsdv 下一次读键盘会被 SIGTTIN 整个停住。

## 写外层终端（TUI）

UI 线程只编码帧，不写 stdout：`tui/frame_writer.rs` 是 TUI 运行期间唯一的写者，写在 blocking 池上。
同时最多写一帧；没写完时不画也不编码，写完的 `AppEvent::TuiFrameWritten` 再画最新的一帧，所以不排队、不丢状态。
外层终端不读（tmux server 停了、ssh 断了）时画面停住，但事件照常处理，NMK 和 agent 的命令不受影响。

## 卡顿记录

`uiloop::Pulse` 是循环线程的心跳：每个回调（事件名、`batch_start`、`batch_end`）和 `draw` 开始时写两个原子变量，
等事件时标为空闲。GUI、TUI 共用；TUI 写终端另有一个。`gsdv-core/src/stall.rs` 的线程每秒看一次，同一件事超过 5 秒就写
`~/.gsdv/stalls/<时间>-<pid>.txt`（设了 `GSDV_STORE_PATH` 时在那个 store 旁边）：在做什么、多久了、所有线程的栈
（macOS `sample`，Linux `/proc/self/task`），留最近 10 个，不含终端内容。gsdv.log 里开始和结束各一行。
整个进程被停住或饿死时这个线程也不跑，恢复后记一行 “gsdv did not run for N s”。

## 禁止模式

- 在 uiloop `Runtime<AppEvent>` 队列（`app_event_tx` 是它的 `Sender`）之外再加一条顶层 UI 状态 receiver
- 在 `process_update_events` 里直接 drain filesystem、notification、background 或 terminal 状态
- 用 repaint 代替状态事件
- 在绘制路径里修改业务状态（到期清理、计数器推进等必须走事件）
- 在 `App::ui` 里 `sleep` 等帧时间（用 `EguiFrames::begin_ui` 一边等一边消费事件）
- 从 `handle_app_event` 里写磁盘
- 从 terminal runtime drainer 里扫 transcript、递归扫文件或解析大 JSON
- 从 terminal render code 里消费 PTY events
- 从 UI 线程写 stdout（用 `FrameWriter`）
