# uiloop

与 UI 框架无关的单线程状态事件循环，核心只依赖标准库。crossterm/TUI、egui 或任何需要"状态 + 渲染"的程序都能用。

框架接入 helper 按 feature 开启，各自绑定当时的最新版本；版本不一致的项目不要开对应 feature，直接用核心 API 自己接：

| feature | 绑定版本 | 模块 | 内容 |
|---|---|---|---|
| `crossterm` | crossterm 0.29 | `uiloop::crossterm` | `spawn_input`：终端输入监听线程，转换后投递事件 |
| `egui` | egui / eframe 0.38 | `uiloop::egui` | `runtime` + `EguiFrames`（`logic` / `begin_ui` / `end_ui`）+ `RepaintGate` |

```toml
# 只用 TUI：不会引入 egui
uiloop = { version = "0.1", features = ["crossterm"] }
```

## 模型

- **状态单线程**：应用状态只在循环线程里读写，没有锁、没有竞争。
- **一切变化都是事件**：异步任务、后台线程、键盘鼠标监听、PTY 输出都只通过 `Sender` 投递事件，从不直接改状态。
- **处理函数只改状态**：`Handler::handle` 只能修改内存状态、派发异步工作、请求渲染、安排定时器；不能阻塞、不能 `await`——结果回来时是新的事件。**这是使用 uiloop 最重要的一条规则，见下面的[处理函数规则](#处理函数规则)。**
- **渲染由处理函数决定**：需要更新画面时调用 `ctx.mark_render_dirty()`；一批里请求再多次也只渲染一次，渲染看到的是这一批处理完之后的状态。
- **内部帧率上限**（`max_frame_rate`，不是显示器刷新率）：有待渲染时，距上一帧满一个帧间隔才渲染；疯狂"事件 + 渲染请求"也最多每秒 `max_frame_rate` 次。没到帧时间就继续处理事件，到点立即渲染。
- **事件预算**（`event_budget`，默认 200ms）：没有渲染需要时，一批最多连续处理多久事件；剩余事件留到下一轮，顺序不变。

```text
loop
    等待：事件 / 最近定时器或唤醒点到点 / （有待渲染时）下一帧到点
    batch_start（到期检查 -> 投递事件，本批内消费）
    在预算内消费事件；队列空了、预算用完、或待渲染且帧到点 就停
    batch_end（整理派生状态、决定是否渲染、wake_at 下一个截止时间）
    待渲染且帧到点：render 一次（render 里 skip_frame 表示没画出东西，不占帧时间片）
```

gsdv 的 GUI 和 TUI 都跑在这个循环上：唯一 `AppEvent` 队列就是 `Runtime` 的队列，
TUI 用 `run`，egui 用 `begin_frame` / `end_frame`（见下）。

这里的 drain 指在循环线程上消费一批事件，逐个调用 `Handler::handle(&mut self, …)` 更新已有的状态字段。事件超过本批预算时，余下的留到后续批次处理。

接入 egui 时，当前路由、弹窗开关等应用状态保存在应用结构体的字段上。按钮点击后投递事件，handler 在 drain 时通过 `&mut self` 原地更新字段，视图绘制时直接读取。禁止用 egui 的临时存储（`get_temp` / `insert_temp`）保存这类状态。

### 根路由

App 可以持有一个 `uiloop::Router<Page>`。应用定义的 `Page` 枚举表达完整目的地，例如 `Page::Document { id, section }`。输入端投递导航事件，drain 里调用 `router.push(page)`。返回和前进分别调用 `router.back()` 和 `router.forward()`。这些方法在目的地变化时返回 `true`，处理器据此调用 `ctx.mark_render_dirty()`。

渲染时由 App 将 `router.current()` 交给根视图。根视图根据 `id` 取文档，再将 `section` 交给文档子视图。草稿和滚动位置由所属文档持有。GUI 和 TUI 可以共享这套路由，分别绘制自己的视图。

使用 `push` 打开可返回的新位置，使用 `replace` 切换当前历史位置上的页面。后退后打开新位置会截断前进分支。业务删除页签时，可用 `retain_mut(fallback, keep)` 遍历并修正历史中的目的地，已删除的当前页将由调用方指定的 `fallback` 接替。

### 浮层栈

App 可同时持有 `Router<Page>` 和 `OverlayStack<Layer>`。根视图先画当前页面，再用 `overlays.iter()` 从底到顶画出当前可见的浮层。GUI 和 TUI 各自决定浮层的外观，层级顺序由同一个栈提供。

例如用户在抽屉上打开确认框，又收到“已保存”提示。drain 依次调用 `overlays.push(layer)`，为每次打开取得独立的 `OverlayId`。Esc 用 `overlays.top_matching(|layer| layer.accepts_escape())` 找到最上面接收 Esc 的层，示例中会越过提示，命中确认框。应用可以在处理器里用 `ctx.schedule_after(delay, Event::Expire(toast_id))` 安排提示到期，再按 ID 调用 `overlays.remove(toast_id)`。手动关闭后迟到的到期事件会得到 `None`，后来打开的提示仍然可见。

## 处理函数规则

`Handler::handle`、`batch_start`、`batch_end` 和 `App::render` 都在循环线程上同步执行。任何一个阻塞，输入、定时器、渲染就一起停住；事件预算只在两个事件之间检查，打断不了正在执行的回调。

**只允许：**

- 读写内存里的状态；
- `ctx.mark_render_dirty()`、`ctx.schedule_after` / `schedule_at` / `wake_at`、`ctx.quit()`；
- 把工作派到后台（线程、线程池、async 运行时），同时把 `ctx.sender()` 交给它。

**禁止**（"平时很快"也不行，慢盘、网络盘、大仓库、对端卡住都会让它变慢）：

- 文件读写、目录扫描，`std::process::Command` 等同步外部调用（git、shell 命令）；
- 阻塞的网络请求、`block_on`，等待 channel / `JoinHandle` / 锁 / 条件变量；
- `thread::sleep`（要延时用 `ctx.schedule_after`）；
- 重 CPU 计算：解析大文件、算 diff、整篇语法高亮等，放后台算好再把结果投递回来。

**标准写法**：处理函数先改状态（例如显示"加载中"），再派发工作；结果作为新事件回来：

```rust
enum Event { Open(PathBuf), Loaded(PathBuf, std::io::Result<String>) }

fn handle(&mut self, event: Event, ctx: &mut Ctx<'_, Event>) {
    match event {
        Event::Open(path) => {
            self.loading = Some(path.clone());
            ctx.mark_render_dirty();
            let tx = ctx.sender();
            std::thread::spawn(move || {
                let text = std::fs::read_to_string(&path); // 阻塞只发生在后台线程
                let _ = tx.send(Event::Loaded(path, text));
            });
        }
        Event::Loaded(path, text) => {
            // 结果可能已经过期（用户又打开了别的文件），对不上就丢弃。
            if self.loading.as_ref() == Some(&path) {
                self.loading = None;
                self.text = text.ok();
                ctx.mark_render_dirty();
            }
        }
    }
}
```

async 运行时同理：在 `tokio::spawn` 之类的任务里 `.await`，完成后 `tx.send(...)`。`Sender` 可克隆、可跨线程；循环退出后 `send` 返回 `Err(Closed)`，后台任务据此结束即可。

**发现违规**：`runtime.stats().slow_handler_calls` 是 `Handler` 回调单次耗时超过 `SLOW_HANDLER_CALL`（16ms，60Hz 的一帧）的次数，`longest_handler_call` 是最长的一次。开发时可以定期打印，或在测试里断言为 0。计时复用了循环本来就要读的时钟，空处理函数下每个事件多约 10ns。

**发现卡死**：`runtime.pulse()` 是循环线程的心跳，别的线程可以随时读：`busy()` 给出正在做的事（`Handler::event_name` 的名字、`batch_start`、`batch_end`、`draw`）和已经多久；等事件时是 `None`。每个回调多两次原子写。

## 用法

```rust
use uiloop::{App, Config, Ctx, Handler, Runtime};

enum Event { Key(crossterm::event::KeyEvent), Output(String), Quit }

struct State { lines: Vec<String> }

impl Handler<Event> for State {
    fn handle(&mut self, event: Event, ctx: &mut Ctx<'_, Event>) {
        match event {
            Event::Output(line) => { self.lines.push(line); ctx.mark_render_dirty(); }
            Event::Key(_) => ctx.mark_render_dirty(),
            Event::Quit => ctx.quit(),
        }
    }
}

impl App<Event> for State {
    fn render(&mut self, _ctx: &mut Ctx<'_, Event>) { /* 读取 self 画一帧 */ }
}

let mut runtime = Runtime::new(Config { event_budget: Duration::from_millis(200), max_frame_rate: 60 });
let input = runtime.sender();
std::thread::spawn(move || loop {
    // 键盘鼠标也是异步监听后投递事件
    if let Ok(crossterm::event::Event::Key(key)) = crossterm::event::read() {
        if input.send(Event::Key(key)).is_err() { break; }
    }
});
runtime.run(&mut State { lines: Vec::new() });
```

- **接管主循环**（crossterm/TUI）：`runtime.run(&mut app)`。
- **eframe 0.38**（feature `egui`）：`let (runtime, frames) = uiloop::egui::runtime(config)`，拿到 Context 后 `frames.attach(ctx)`；`App::logic` 里 `frames.logic(&mut runtime, &mut state)`（只消费、不等待，窗口隐藏时也会调），`App::ui` 开头 `frames.begin_ui(...)`、结尾 `frames.end_ui(...)`。下面几条 egui 内部逻辑都已封装在里面。
- **外部框架、每次唤醒都必须绘制**（自己接 eframe 时，跳过绘制会闪屏）：`Runtime::with_waker` 在投递后唤醒框架；`update` 里先 `runtime.begin_frame(&mut handler)`——帧已到点只消费积压事件，帧没到点（框架被输入或自身动画提前唤醒）就一边等帧时间一边消费事件，代替 `sleep`——然后绘制，再 `runtime.end_frame(render_again)` 得到下一次唤醒时间交给 `request_repaint_after`。帧时间取开始绘制的时刻；没有 `begin_frame` 的调用（egui multipass 的第二遍）不移动帧时间。
- **外部框架、可以跳过绘制**：`runtime.step(&mut app)`，按 `step.next_wakeup` 安排唤醒。
- **高频信号**：`sender.coalescer(|| Event::Output)` 合并通知，未处理前重复触发只投递一次。
- **定时器**：`ctx.schedule_after(delay, event)` / `ctx.schedule_at(instant, event)`；只需要"到点醒来跑一批"时用 `ctx.wake_at(instant)`，多次调用只保留最早，不会堆积。
- **运行中改参数**：`runtime.set_config(config)`（例如用户改了帧率上限）。
- **测试/只推进状态**：`runtime.drain(&mut handler, budget)` 不等待、不渲染地跑一批。

### egui 的几条内部逻辑（`uiloop::egui` 已处理；自己接入时要绕开）

- 零延迟的 `request_repaint_after` 会连画**两帧**（`outstanding = 1`），非零延迟只画一帧：唤醒请求至少 1ms。
- 每帧有输入事件时 egui 自己会再请求一次立即重绘：输入总会多一帧，由 `begin_frame` 的帧上限兜住。
- `request_discard` 让同一帧里 `logic` + `ui` 被调用多遍：只在第一遍（`ctx.current_pass_index() == 0`）调用 `begin_frame`。
- 跨线程的重绘请求带 `cumulative_pass_nr`，eframe 收到时若已落后 2 遍以上会丢弃：每遍的 `logic` 会消费这些事件，`end_ui` 发现仍有积压再补一次请求。
- eframe 0.38 窗口隐藏时只调 `App::logic`：那里只按定时器 / 唤醒点安排唤醒，不能按"待渲染"，否则隐藏时按帧率空转。

## 基准（`cargo bench -p uiloop`，3 秒，输入 100/s、PTY 输出 2 万行/s 且每行请求渲染、任务 20/s）

crossterm 场景（termframe 120×40）：

| 策略 | 渲染 | 主线程忙碌 | 按键→画面 p50 / p99 |
|---|---|---|---|
| uiloop，`max_frame_rate = 60` | 60/s | 0.6% | 8.4 / 16.8 ms |
| uiloop，不限帧率 | 1351/s | 3.8% | 0.04 / 0.15 ms |
| 朴素（每事件渲染） | 20065/s | 31.5% | 0.12 / 0.32 ms |

egui 场景（无头 1280×800，`step()` + 唤醒钩子驱动）：

| 策略 | 渲染 | 主线程忙碌 | 按键→画面 p50 / p99 |
|---|---|---|---|
| uiloop，`max_frame_rate = 60` | 60/s | 3.2% | 9.9 / 17.3 ms |
| uiloop，不限帧率 | 1348/s | 28.4% | 0.21 / 0.44 ms |
| 朴素（每事件渲染） | 10828/s | 99.9% | 1277 / 2545 ms（积压） |

所有策略处理的事件数相同（约 6 万），uiloop 不丢事件。帧率上限下的按键延迟不超过一个帧间隔。

## 许可证

MIT OR Apache-2.0
