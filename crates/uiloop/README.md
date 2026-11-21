# uiloop

与 UI 框架无关的单线程状态事件循环，只依赖标准库。crossterm/TUI、egui 或任何需要"状态 + 渲染"的程序都能用。

## 模型

- **状态单线程**：应用状态只在循环线程里读写，没有锁、没有竞争。
- **一切变化都是事件**：异步任务、后台线程、键盘鼠标监听、PTY 输出都只通过 `Sender` 投递事件，从不直接改状态。
- **处理函数只改状态**：`Handler::handle` 只能修改内存状态、派发异步工作、请求渲染、安排定时器；不能阻塞、不能 `await`——结果回来时是新的事件。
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
- **外部框架、每次唤醒都必须绘制**（eframe 的 `update`，跳过绘制会闪屏）：`Runtime::with_waker` 在投递后唤醒框架；`update` 里先 `runtime.begin_frame(&mut handler)`——帧已到点只消费积压事件，帧没到点（框架被输入或自身动画提前唤醒）就一边等帧时间一边消费事件，代替 `sleep`——然后绘制，再 `runtime.end_frame(render_again)` 得到下一次唤醒时间交给 `request_repaint_after`。帧时间取开始绘制的时刻；没有 `begin_frame` 的调用（egui multipass 的第二遍）不移动帧时间。
- **外部框架、可以跳过绘制**：`runtime.step(&mut app)`，按 `step.next_wakeup` 安排唤醒。
- **高频信号**：`sender.coalescer(|| Event::Output)` 合并通知，未处理前重复触发只投递一次。
- **定时器**：`ctx.schedule_after(delay, event)` / `ctx.schedule_at(instant, event)`；只需要"到点醒来跑一批"时用 `ctx.wake_at(instant)`，多次调用只保留最早，不会堆积。
- **运行中改参数**：`runtime.set_config(config)`（例如用户改了帧率上限）。
- **测试/只推进状态**：`runtime.drain(&mut handler, budget)` 不等待、不渲染地跑一批。

### egui 的几条内部逻辑（接入时要绕开）

- 零延迟的 `request_repaint_after` 会连画**两帧**（`outstanding = 1`），非零延迟只画一帧：唤醒请求至少 1ms。
- 每帧有输入事件时 egui 自己会再请求一次立即重绘：输入总会多一帧，由 `begin_frame` 的帧上限兜住。
- `request_discard` 让同一帧里 `update` 被调用多遍：只在第一遍（`ctx.output(|o| o.num_completed_passes) == 0`）调用 `begin_frame`。
- 跨线程的重绘请求带 `cumulative_pass_nr`，eframe 收到时若已落后 2 遍以上会丢弃。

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
